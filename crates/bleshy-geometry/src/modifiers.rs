//! Non-destructive modifier stack with dirty-state propagation, cached intermediate
//! `Arc<EditableMesh>` stages, parameter validation, and 13 procedural modifiers.

use crate::modeling::{Axis, bevel_mesh, linear_array, mirror_mesh, radial_array, transform_mesh};
use crate::subdivision::{catmull_clark, loop_subdivide, smooth_feature_aware, smooth_taubin};
use bleshy_core::{BleshyError, BleshyResult, ResourceBudgets};
use bleshy_math::{Aabb, Quat, Transform, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditableMesh};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// All 13 non-destructive modifiers supported in Milestone I.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Modifier {
    Transform {
        transform: Transform,
    },
    Mirror {
        axis: Axis,
        merge: bool,
        weld: bool,
    },
    Array {
        count: u32,
        offset: Vec3,
    },
    RadialArray {
        count: u32,
        axis: Axis,
        total_angle_deg: f32,
    },
    Bevel {
        width: f32,
        segments: u32,
    },
    Subdivision {
        levels: u32,
        catmull_clark: bool,
    },
    Smooth {
        iterations: u32,
        lambda: f32,
        taubin: bool,
        crease_angle_deg: f32,
    },
    Solidify {
        thickness: f32,
        offset: f32,
    },
    Displace {
        strength: f32,
        frequency: f32,
        seed: u64,
    },
    Twist {
        axis: Axis,
        angle_deg: f32,
    },
    Bend {
        axis: Axis,
        bend_axis: Axis,
        angle_deg: f32,
    },
    Taper {
        axis: Axis,
        factor: f32,
    },
    /// 2×2×2 trilinear FFD control lattice offsets `[x_bit | y_bit<<1 | z_bit<<2]`.
    Lattice {
        corner_offsets: [Vec3; 8],
    },
}

/// Entry inside a `ModifierStack`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModifierEntry {
    pub name: String,
    pub enabled: bool,
    pub modifier: Modifier,
}

/// Ordered non-destructive modifier pipeline with dirty-stage caching.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModifierStack {
    entries: Vec<ModifierEntry>,
    #[serde(skip)]
    cache: Vec<Option<Arc<EditableMesh>>>,
    #[serde(skip)]
    cached_base_revision: Option<u64>,
    #[serde(skip)]
    version: u64,
}

impl ModifierStack {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    #[must_use]
    pub fn entries(&self) -> &[ModifierEntry] {
        &self.entries
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn push(
        &mut self,
        name: impl Into<String>,
        modifier: Modifier,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<usize> {
        if self.entries.len() >= budgets.max_modifiers_per_object {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "modifier count exceeds max_modifiers_per_object ({})",
                    budgets.max_modifiers_per_object
                ),
                "bake/apply modifiers or simplify stack",
            ));
        }
        validate_modifier(&modifier)?;
        self.entries.push(ModifierEntry {
            name: name.into(),
            enabled: true,
            modifier,
        });
        self.cache.push(None);
        self.version = self.version.wrapping_add(1);
        Ok(self.entries.len() - 1)
    }

    pub fn set_enabled(&mut self, index: usize, enabled: bool) -> BleshyResult<()> {
        let entry = self
            .entries
            .get_mut(index)
            .ok_or_else(|| BleshyError::invalid_param("index", "modifier index out of bounds"))?;
        if entry.enabled != enabled {
            entry.enabled = enabled;
            self.invalidate_from(index);
            self.version = self.version.wrapping_add(1);
        }
        Ok(())
    }

    pub fn update_modifier(&mut self, index: usize, modifier: Modifier) -> BleshyResult<()> {
        validate_modifier(&modifier)?;
        let entry = self
            .entries
            .get_mut(index)
            .ok_or_else(|| BleshyError::invalid_param("index", "modifier index out of bounds"))?;
        entry.modifier = modifier;
        self.invalidate_from(index);
        self.version = self.version.wrapping_add(1);
        Ok(())
    }

    pub fn remove(&mut self, index: usize) -> BleshyResult<ModifierEntry> {
        if index >= self.entries.len() {
            return Err(BleshyError::invalid_param(
                "index",
                "modifier index out of bounds",
            ));
        }
        let removed = self.entries.remove(index);
        if index < self.cache.len() {
            self.cache.remove(index);
        }
        self.invalidate_from(index);
        self.version = self.version.wrapping_add(1);
        Ok(removed)
    }

    pub fn invalidate_from(&mut self, index: usize) {
        for slot in self.cache.iter_mut().skip(index) {
            *slot = None;
        }
    }

    pub fn invalidate_all(&mut self) {
        self.cached_base_revision = None;
        self.cache.fill(None);
    }

    /// Evaluate the modifier stack lazily, reusing cached upstream stages when base revision & params are unchanged.
    pub fn evaluate(
        &mut self,
        base: &Arc<EditableMesh>,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<Arc<EditableMesh>> {
        if self.entries.is_empty() {
            return Ok(Arc::clone(base));
        }
        if self.cache.len() != self.entries.len() {
            self.cache.resize(self.entries.len(), None);
        }
        if self.cached_base_revision != Some(base.revision.value()) {
            self.invalidate_all();
            self.cached_base_revision = Some(base.revision.value());
        }

        let mut current = Arc::clone(base);
        for i in 0..self.entries.len() {
            if let Some(cached) = &self.cache[i] {
                current = Arc::clone(cached);
                continue;
            }
            let next = if !self.entries[i].enabled {
                Arc::clone(&current)
            } else {
                Arc::new(apply_modifier(
                    &current,
                    &self.entries[i].modifier,
                    budgets,
                )?)
            };
            self.cache[i] = Some(Arc::clone(&next));
            current = next;
        }
        Ok(current)
    }
}

fn validate_modifier(m: &Modifier) -> BleshyResult<()> {
    match m {
        Modifier::Transform { transform } => transform.validate(),
        Modifier::Bevel { width, .. } if !width.is_finite() || *width <= 0.0 => Err(
            BleshyError::invalid_param("width", "bevel width must be > 0"),
        ),
        Modifier::Solidify { thickness, .. }
            if !thickness.is_finite() || thickness.abs() < 1e-6 =>
        {
            Err(BleshyError::invalid_param(
                "thickness",
                "solidify thickness must be non-zero",
            ))
        }
        Modifier::Twist { angle_deg, .. } | Modifier::Bend { angle_deg, .. }
            if !angle_deg.is_finite() =>
        {
            Err(BleshyError::invalid_param(
                "angle_deg",
                "angle must be finite",
            ))
        }
        Modifier::Taper { factor, .. } if !factor.is_finite() => Err(BleshyError::invalid_param(
            "factor",
            "taper factor must be finite",
        )),
        _ => Ok(()),
    }
}

fn apply_modifier(
    mesh: &EditableMesh,
    modifier: &Modifier,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    match modifier {
        Modifier::Transform { transform } => {
            let mut m = mesh.clone();
            transform_mesh(&mut m, transform)?;
            Ok(m)
        }
        Modifier::Mirror { axis, merge, weld } => mirror_mesh(mesh, *axis, *merge, *weld),
        Modifier::Array { count, offset } => linear_array(mesh, *count, *offset, budgets),
        Modifier::RadialArray {
            count,
            axis,
            total_angle_deg,
        } => radial_array(mesh, *count, *axis, *total_angle_deg, budgets),
        Modifier::Bevel { width, segments } => bevel_mesh(mesh, *width, *segments, budgets),
        Modifier::Subdivision {
            levels,
            catmull_clark: use_cc,
        } => {
            if *use_cc {
                catmull_clark(mesh, *levels, budgets)
            } else {
                loop_subdivide(mesh, *levels, budgets)
            }
        }
        Modifier::Smooth {
            iterations,
            lambda,
            taubin,
            crease_angle_deg,
        } => {
            let mut m = mesh.clone();
            if *taubin {
                smooth_taubin(&mut m, *iterations, *lambda, lambda * 1.06, true);
            } else {
                smooth_feature_aware(&mut m, *iterations, *lambda, *crease_angle_deg, true);
            }
            Ok(m)
        }
        Modifier::Solidify { thickness, offset } => {
            apply_solidify(mesh, *thickness, *offset, budgets)
        }
        Modifier::Displace {
            strength,
            frequency,
            seed,
        } => Ok(apply_displace(mesh, *strength, *frequency, *seed)),
        Modifier::Twist { axis, angle_deg } => Ok(apply_twist(mesh, *axis, *angle_deg)),
        Modifier::Bend {
            axis,
            bend_axis,
            angle_deg,
        } => Ok(apply_bend(mesh, *axis, *bend_axis, *angle_deg)),
        Modifier::Taper { axis, factor } => Ok(apply_taper(mesh, *axis, *factor)),
        Modifier::Lattice { corner_offsets } => Ok(apply_lattice(mesh, corner_offsets)),
    }
}

fn apply_solidify(
    mesh: &EditableMesh,
    thickness: f32,
    offset: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    budgets.check_vertices(mesh.vertices.len() * 2)?;
    budgets.check_triangles(mesh.faces.len() * 5)?;
    let mut normals = vec![Vec3::ZERO; mesh.vertices.len()];
    for fi in 0..mesh.faces.len() {
        let n = mesh.face_normal(fi);
        for &vi in &mesh.faces[fi].vertices {
            normals[vi as usize] += n;
        }
    }
    let topo = mesh.build_topology();
    let mut out = mesh.clone();
    let base_n = mesh.vertices.len() as u32;
    let outer_shift = thickness * (0.5 + offset * 0.5);
    let inner_shift = outer_shift - thickness;

    for i in 0..mesh.vertices.len() {
        let n = normalize_safe(normals[i], Vec3::Y);
        out.vertices[i].position = mesh.vertices[i].position + n * outer_shift;
        let mut inner = mesh.vertices[i].clone();
        inner.position = mesh.vertices[i].position + n * inner_shift;
        inner.normal = inner.normal.map(|vn| -vn);
        out.add_vertex(inner);
    }

    // Inner flipped shell
    for f in &mesh.faces {
        let mut rev: Vec<u32> = f.vertices.iter().map(|&v| v + base_n).collect();
        rev.reverse();
        out.add_face(EditFace {
            vertices: rev,
            material_slot: f.material_slot,
            region: f.region.clone(),
            smooth_group: f.smooth_group,
        });
    }

    // Rim bridge along boundary half-edges
    for he in &topo.half_edges {
        if he.twin.is_none() {
            let u = he.origin;
            let v = he.target;
            out.add_face(EditFace::new(vec![v, u, u + base_n, v + base_n]).flat());
        }
    }
    out.revision = out.revision.next();
    Ok(out)
}

/// Deterministic trig-hash value noise displacement along vertex normals.
fn apply_displace(mesh: &EditableMesh, strength: f32, frequency: f32, seed: u64) -> EditableMesh {
    let mut m = mesh.clone();
    let mut normals = vec![Vec3::ZERO; m.vertices.len()];
    for fi in 0..m.faces.len() {
        let n = m.face_normal(fi);
        for &vi in &m.faces[fi].vertices {
            normals[vi as usize] += n;
        }
    }
    let phase = (seed % 1024) as f32 * 0.371;
    for (i, v) in m.vertices.iter_mut().enumerate() {
        let p = v.position * frequency + Vec3::splat(phase);
        let wave =
            (p.x.sin() * p.y.cos() + p.z.sin() * 0.5 + (p.x * 2.1 + p.z * 1.7).cos() * 0.25) / 1.75;
        let n = normalize_safe(normals[i], Vec3::Y);
        v.position += n * (wave * strength);
        v.normal = None;
    }
    m.revision = m.revision.next();
    m
}

fn apply_twist(mesh: &EditableMesh, axis: Axis, angle_deg: f32) -> EditableMesh {
    let mut m = mesh.clone();
    let aabb = Aabb::from_points(m.vertices.iter().map(|v| v.position));
    let idx = axis.index();
    let span = (aabb.max[idx] - aabb.min[idx]).max(1e-5);
    let total_rad = angle_deg.to_radians();
    let ax = axis.unit_vec();
    for v in &mut m.vertices {
        let t = (v.position[idx] - aabb.min[idx]) / span - 0.5;
        let q = Quat::from_axis_angle(ax, t * total_rad);
        v.position = q * v.position;
        v.normal = None;
    }
    m.revision = m.revision.next();
    m
}

fn apply_bend(mesh: &EditableMesh, axis: Axis, bend_axis: Axis, angle_deg: f32) -> EditableMesh {
    let mut m = mesh.clone();
    if angle_deg.abs() < 1e-4 || axis == bend_axis {
        return m;
    }
    let aabb = Aabb::from_points(m.vertices.iter().map(|v| v.position));
    let i_main = axis.index();
    let i_bend = bend_axis.index();
    let span = (aabb.max[i_main] - aabb.min[i_main]).max(1e-5);
    let total_rad = angle_deg.to_radians();
    let radius = span / total_rad;
    let mid = 0.5 * (aabb.min[i_main] + aabb.max[i_main]);

    for v in &mut m.vertices {
        let s = v.position[i_main] - mid;
        let theta = s / radius;
        let r = radius - v.position[i_bend];
        v.position[i_main] = mid + r * theta.sin();
        v.position[i_bend] = radius - r * theta.cos();
        v.normal = None;
    }
    m.revision = m.revision.next();
    m
}

fn apply_taper(mesh: &EditableMesh, axis: Axis, factor: f32) -> EditableMesh {
    let mut m = mesh.clone();
    let aabb = Aabb::from_points(m.vertices.iter().map(|v| v.position));
    let idx = axis.index();
    let span = (aabb.max[idx] - aabb.min[idx]).max(1e-5);
    for v in &mut m.vertices {
        let t = ((v.position[idx] - aabb.min[idx]) / span).clamp(0.0, 1.0);
        let scale = (1.0 + factor * t).max(0.05);
        for k in 0..3 {
            if k != idx {
                v.position[k] *= scale;
            }
        }
        v.normal = None;
    }
    m.revision = m.revision.next();
    m
}

fn apply_lattice(mesh: &EditableMesh, corner_offsets: &[Vec3; 8]) -> EditableMesh {
    let mut m = mesh.clone();
    let aabb = Aabb::from_points(m.vertices.iter().map(|v| v.position));
    let size = aabb.size().max(Vec3::splat(1e-5));
    for v in &mut m.vertices {
        let u = ((v.position - aabb.min) / size).clamp(Vec3::ZERO, Vec3::ONE);
        let mut disp = Vec3::ZERO;
        for bit in 0..8 {
            let wx = if (bit & 1) != 0 { u.x } else { 1.0 - u.x };
            let wy = if (bit & 2) != 0 { u.y } else { 1.0 - u.y };
            let wz = if (bit & 4) != 0 { u.z } else { 1.0 - u.z };
            disp += corner_offsets[bit] * (wx * wy * wz);
        }
        v.position += disp;
        v.normal = None;
    }
    m.revision = m.revision.next();
    m
}
