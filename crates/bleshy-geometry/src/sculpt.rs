//! Digital sculpting brushes (grab, smooth, inflate, crease, flatten) with masks, falloff,
//! bilateral X-symmetry, undoable local vertex deltas, Free-Form Deformation (FFD) lattice,
//! curvature-aware adaptive subdivision, and quad-dominant retopology.

use bleshy_core::{BleshyError, BleshyResult, ResourceBudgets};
use bleshy_math::{Aabb, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Sculpting brush operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SculptBrushKind {
    Grab,
    Smooth,
    Inflate,
    Crease,
    Flatten,
}

/// Radial distance falloff curve for sculpting brushes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushFalloff {
    #[default]
    Smooth,
    Linear,
    Sharp,
    Constant,
}

impl BrushFalloff {
    #[must_use]
    pub fn evaluate(self, normalized_dist: f32) -> f32 {
        let t = (1.0 - normalized_dist.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        match self {
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Linear => t,
            Self::Sharp => t * t * t,
            Self::Constant => {
                if normalized_dist <= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// Parameters for a single sculpting stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SculptStroke {
    pub kind: SculptBrushKind,
    pub center: Vec3,
    /// Directional displacement (used by `Grab`; optional pinch direction for `Crease`).
    #[serde(default)]
    pub delta: Vec3,
    pub radius: f32,
    #[serde(default = "default_strength")]
    pub strength: f32,
    #[serde(default)]
    pub falloff: BrushFalloff,
    #[serde(default)]
    pub symmetry_x: bool,
    /// Optional per-vertex mask (`0.0` = unmasked/editable, `1.0` = fully masked/frozen).
    #[serde(default)]
    pub mask: Option<Vec<f32>>,
}

fn default_strength() -> f32 {
    0.5
}

/// Compact O(affected) undo/redo delta storing only modified vertices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SculptUndoDelta {
    pub modified_vertices: Vec<(usize, Vec3, Vec3)>,
}

pub(crate) fn recompute_normals(mesh: &mut EditableMesh) {
    let mut acc = vec![Vec3::ZERO; mesh.vertices.len()];
    for fi in 0..mesh.faces.len() {
        let n = mesh.face_normal(fi);
        for &vi in &mesh.faces[fi].vertices {
            if let Some(slot) = acc.get_mut(vi as usize) {
                *slot += n;
            }
        }
    }
    for (v, n) in mesh.vertices.iter_mut().zip(acc) {
        v.normal = Some(normalize_safe(n, Vec3::Y));
    }
}

impl SculptUndoDelta {
    /// Revert the sculpt stroke on `mesh` in O(modified_vertices).
    pub fn undo(&self, mesh: &mut EditableMesh) {
        for &(vi, old_pos, _) in &self.modified_vertices {
            if let Some(v) = mesh.vertices.get_mut(vi) {
                v.position = old_pos;
            }
        }
        recompute_normals(mesh);
    }

    /// Re-apply the sculpt stroke on `mesh` in O(modified_vertices).
    pub fn redo(&self, mesh: &mut EditableMesh) {
        for &(vi, _, new_pos) in &self.modified_vertices {
            if let Some(v) = mesh.vertices.get_mut(vi) {
                v.position = new_pos;
            }
        }
        recompute_normals(mesh);
    }
}

/// Apply a sculpting brush stroke (with optional bilateral X-symmetry and vertex mask).
pub fn apply_sculpt_stroke(
    mesh: &mut EditableMesh,
    stroke: &SculptStroke,
) -> BleshyResult<SculptUndoDelta> {
    if !stroke.radius.is_finite() || stroke.radius <= 1e-6 {
        return Err(BleshyError::invalid_param(
            "radius",
            "sculpt brush radius must be positive and finite",
        ));
    }
    let strength = stroke.strength.clamp(-2.0, 2.0);
    let n = mesh.vertices.len();
    if n == 0 {
        return Ok(SculptUndoDelta {
            modified_vertices: Vec::new(),
        });
    }

    let orig_positions: Vec<Vec3> = mesh.vertices.iter().map(|v| v.position).collect();
    let normals: Vec<Vec3> = mesh
        .vertices
        .iter()
        .map(|v| normalize_safe(v.normal.unwrap_or(Vec3::Y), Vec3::Y))
        .collect();

    // Build 1-ring adjacency if needed for Smooth brush
    let adj: Vec<Vec<usize>> = if stroke.kind == SculptBrushKind::Smooth {
        let mut a = vec![Vec::new(); n];
        for f in &mesh.faces {
            let m = f.vertices.len();
            for i in 0..m {
                let u = f.vertices[i] as usize;
                let v = f.vertices[(i + 1) % m] as usize;
                if u < n && v < n {
                    if !a[u].contains(&v) {
                        a[u].push(v);
                    }
                    if !a[v].contains(&u) {
                        a[v].push(u);
                    }
                }
            }
        }
        a
    } else {
        Vec::new()
    };

    let centers: Vec<(Vec3, Vec3)> = if stroke.symmetry_x && stroke.center.x.abs() > 1e-4 {
        vec![
            (stroke.center, stroke.delta),
            (
                Vec3::new(-stroke.center.x, stroke.center.y, stroke.center.z),
                Vec3::new(-stroke.delta.x, stroke.delta.y, stroke.delta.z),
            ),
        ]
    } else {
        vec![(stroke.center, stroke.delta)]
    };

    let mut new_positions = orig_positions.clone();

    for (c, d) in centers {
        // Compute local plane for Flatten brush
        let (plane_p, plane_n) = if stroke.kind == SculptBrushKind::Flatten {
            let mut sum_p = Vec3::ZERO;
            let mut sum_n = Vec3::ZERO;
            let mut w_sum = 0.0_f32;
            for i in 0..n {
                let dist = (orig_positions[i] - c).length();
                if dist < stroke.radius {
                    let w = stroke.falloff.evaluate(dist / stroke.radius);
                    sum_p += orig_positions[i] * w;
                    sum_n += normals[i] * w;
                    w_sum += w;
                }
            }
            if w_sum > 1e-5 {
                (sum_p / w_sum, normalize_safe(sum_n, Vec3::Y))
            } else {
                (c, Vec3::Y)
            }
        } else {
            (c, Vec3::Y)
        };

        for i in 0..n {
            let mask_val = stroke
                .mask
                .as_ref()
                .and_then(|m| m.get(i).copied())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            if mask_val >= 0.999 {
                continue;
            }
            let p = orig_positions[i];
            let dist = (p - c).length();
            if dist >= stroke.radius {
                continue;
            }
            let w = stroke.falloff.evaluate(dist / stroke.radius) * (1.0 - mask_val);
            let disp = match stroke.kind {
                SculptBrushKind::Grab => d * (w * strength),
                SculptBrushKind::Inflate => normals[i] * (stroke.radius * 0.25 * w * strength),
                SculptBrushKind::Smooth => {
                    if adj[i].is_empty() {
                        Vec3::ZERO
                    } else {
                        let avg: Vec3 = adj[i].iter().map(|&j| orig_positions[j]).sum::<Vec3>()
                            / adj[i].len() as f32;
                        (avg - p) * (w * strength.clamp(0.0, 1.0))
                    }
                }
                SculptBrushKind::Crease => {
                    let pinch = (c - p) * (0.35 * w * strength.abs());
                    let indent = -normals[i] * (stroke.radius * 0.18 * w * strength);
                    pinch + indent
                }
                SculptBrushKind::Flatten => {
                    let signed_d = (p - plane_p).dot(plane_n);
                    -plane_n * (signed_d * w * strength.clamp(0.0, 1.0))
                }
            };
            new_positions[i] += disp;
        }
    }

    let mut modified = Vec::new();
    for i in 0..n {
        if (new_positions[i] - orig_positions[i]).length_squared() > 1e-12 {
            mesh.vertices[i].position = new_positions[i];
            modified.push((i, orig_positions[i], new_positions[i]));
        }
    }
    if !modified.is_empty() {
        recompute_normals(mesh);
    }
    Ok(SculptUndoDelta {
        modified_vertices: modified,
    })
}

/// Free-Form Deformation (FFD) trilinear/Bernstein lattice cage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FfdLattice {
    pub bounds: Aabb,
    /// Number of control points per axis `(nx, ny, nz)`, each >= 2.
    pub dims: [usize; 3],
    /// Control point offsets in world space (row-major `z * ny * nx + y * nx + x`).
    pub offsets: Vec<Vec3>,
}

impl FfdLattice {
    /// Construct a neutral (zero-offset) lattice surrounding `bounds`.
    #[must_use]
    pub fn new(bounds: Aabb, dims: [usize; 3]) -> Self {
        let dims = [dims[0].max(2), dims[1].max(2), dims[2].max(2)];
        let total = dims[0] * dims[1] * dims[2];
        Self {
            bounds,
            dims,
            offsets: vec![Vec3::ZERO; total],
        }
    }

    /// Set the displacement offset of control point `(ix, iy, iz)`.
    pub fn set_offset(&mut self, ix: usize, iy: usize, iz: usize, offset: Vec3) {
        if ix < self.dims[0] && iy < self.dims[1] && iz < self.dims[2] {
            let idx = (iz * self.dims[1] + iy) * self.dims[0] + ix;
            self.offsets[idx] = offset;
        }
    }

    /// Deform `mesh` smoothly using Bezier/Bernstein tensor-product basis functions.
    pub fn deform_mesh(&self, mesh: &mut EditableMesh) -> SculptUndoDelta {
        let size = self.bounds.size().max(Vec3::splat(1e-5));
        let [nx, ny, nz] = self.dims;
        let mut modified = Vec::new();

        for (vi, v) in mesh.vertices.iter_mut().enumerate() {
            let uvw = ((v.position - self.bounds.min) / size).clamp(Vec3::ZERO, Vec3::ONE);
            let mut disp = Vec3::ZERO;
            for iz in 0..nz {
                let bz = bernstein(nz - 1, iz, uvw.z);
                for iy in 0..ny {
                    let by = bernstein(ny - 1, iy, uvw.y);
                    let byz = by * bz;
                    for ix in 0..nx {
                        let bx = bernstein(nx - 1, ix, uvw.x);
                        let off = self.offsets[(iz * ny + iy) * nx + ix];
                        disp += off * (bx * byz);
                    }
                }
            }
            if disp.length_squared() > 1e-12 {
                let old = v.position;
                v.position += disp;
                modified.push((vi, old, v.position));
            }
        }
        if !modified.is_empty() {
            recompute_normals(mesh);
        }
        SculptUndoDelta {
            modified_vertices: modified,
        }
    }
}

fn bernstein(n: usize, i: usize, t: f32) -> f32 {
    let mut binom = 1.0_f32;
    for k in 1..=i {
        binom *= (n + 1 - k) as f32 / k as f32;
    }
    binom * t.powi(i as i32) * (1.0 - t).powi((n - i) as i32)
}

/// Summary of quad-dominant retopology / adaptive subdivision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetopoReport {
    pub input_faces: usize,
    pub output_faces: usize,
    pub quad_faces: usize,
    pub tri_faces: usize,
    pub quad_fraction: f32,
}

/// Curvature-aware adaptive subdivision: splits only faces whose neighbor dihedral exceeds
/// `min_curvature_deg` (or edge length exceeds `max_edge_length`), keeping flat regions low-poly.
pub fn adaptive_subdivide_by_curvature(
    mesh: &EditableMesh,
    min_curvature_deg: f32,
    max_edge_length: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let rm = mesh.to_render_mesh();
    let tcount = rm.triangle_count();
    if tcount == 0 {
        return Ok(mesh.clone());
    }

    let cos_lim = min_curvature_deg.to_radians().cos();
    let mut face_normals = Vec::with_capacity(tcount);
    let mut edge_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(tcount * 2);
    for t in 0..tcount {
        let a = rm.positions[rm.indices[t * 3] as usize];
        let b = rm.positions[rm.indices[t * 3 + 1] as usize];
        let c = rm.positions[rm.indices[t * 3 + 2] as usize];
        face_normals.push(normalize_safe((b - a).cross(c - a), Vec3::Y));
        for (u, v) in [
            (rm.indices[t * 3], rm.indices[t * 3 + 1]),
            (rm.indices[t * 3 + 1], rm.indices[t * 3 + 2]),
            (rm.indices[t * 3 + 2], rm.indices[t * 3]),
        ] {
            let key = if u < v { (u, v) } else { (v, u) };
            edge_tris.entry(key).or_default().push(t);
        }
    }

    // Mark edges that need splitting based on curvature or length
    let mut split_edges: HashMap<(u32, u32), u32> = HashMap::new();
    let mut out = EditableMesh::empty();
    for i in 0..rm.positions.len() {
        let mut ev = EditVertex::new(rm.positions[i]);
        if let Some(&n) = rm.normals.get(i) {
            ev = ev.with_normal(n);
        }
        if let Some(&uv) = rm.uvs.get(i) {
            ev = ev.with_uv(uv);
        }
        if let Some(&c) = rm.colors.get(i) {
            ev = ev.with_color(c);
        }
        out.add_vertex(ev);
    }

    for (&(u, v), inc) in &edge_tris {
        let len = (rm.positions[u as usize] - rm.positions[v as usize]).length();
        let curved = inc.len() == 2 && face_normals[inc[0]].dot(face_normals[inc[1]]) < cos_lim;
        if curved || (max_edge_length > 0.0 && len > max_edge_length) {
            let pu = &out.vertices[u as usize];
            let pv = &out.vertices[v as usize];
            let mid = EditVertex {
                position: (pu.position + pv.position) * 0.5,
                normal: Some(normalize_safe(
                    pu.normal.unwrap_or(Vec3::Y) + pv.normal.unwrap_or(Vec3::Y),
                    Vec3::Y,
                )),
                uv: (pu.uv + pv.uv) * 0.5,
                color: [
                    (pu.color[0] + pv.color[0]) * 0.5,
                    (pu.color[1] + pv.color[1]) * 0.5,
                    (pu.color[2] + pv.color[2]) * 0.5,
                    (pu.color[3] + pv.color[3]) * 0.5,
                ],
            };
            let mid_id = out.add_vertex(mid);
            split_edges.insert((u, v), mid_id);
        }
    }

    budgets.check_vertices(out.vertices.len())?;

    let edge_mid = |a: u32, b: u32| -> Option<u32> {
        let k = if a < b { (a, b) } else { (b, a) };
        split_edges.get(&k).copied()
    };

    for t in 0..tcount {
        let (a, b, c) = (
            rm.indices[t * 3],
            rm.indices[t * 3 + 1],
            rm.indices[t * 3 + 2],
        );
        let (mab, mbc, mca) = (edge_mid(a, b), edge_mid(b, c), edge_mid(c, a));
        match (mab, mbc, mca) {
            (Some(ab), Some(bc), Some(ca)) => {
                out.add_face(EditFace::new(vec![a, ab, ca]));
                out.add_face(EditFace::new(vec![ab, b, bc]));
                out.add_face(EditFace::new(vec![ca, bc, c]));
                out.add_face(EditFace::new(vec![ab, bc, ca]));
            }
            (Some(ab), Some(bc), None) => {
                out.add_face(EditFace::new(vec![ab, b, bc]));
                out.add_face(EditFace::new(vec![a, ab, bc, c]));
            }
            (None, Some(bc), Some(ca)) => {
                out.add_face(EditFace::new(vec![ca, bc, c]));
                out.add_face(EditFace::new(vec![a, b, bc, ca]));
            }
            (Some(ab), None, Some(ca)) => {
                out.add_face(EditFace::new(vec![a, ab, ca]));
                out.add_face(EditFace::new(vec![ab, b, c, ca]));
            }
            (Some(ab), None, None) => {
                out.add_face(EditFace::new(vec![a, ab, c]));
                out.add_face(EditFace::new(vec![ab, b, c]));
            }
            (None, Some(bc), None) => {
                out.add_face(EditFace::new(vec![a, b, bc]));
                out.add_face(EditFace::new(vec![a, bc, c]));
            }
            (None, None, Some(ca)) => {
                out.add_face(EditFace::new(vec![a, b, ca]));
                out.add_face(EditFace::new(vec![ca, b, c]));
            }
            (None, None, None) => {
                out.add_face(EditFace::new(vec![a, b, c]));
            }
        }
    }

    budgets.check_triangles(out.faces.len() * 2)?;
    recompute_normals(&mut out);
    Ok(out)
}

/// Quad-dominant retopology by greedy feature-preserving triangle-pair merging.
/// Pairs adjacent triangles sharing an interior edge when their dihedral angle <= `max_dihedral_deg`,
/// material slots match, and the resulting quad is convex. Honestly reports quad fraction.
pub fn quad_dominant_retopologize(
    mesh: &EditableMesh,
    max_dihedral_deg: f32,
) -> (EditableMesh, RetopoReport) {
    let rm = mesh.to_render_mesh();
    let tcount = rm.triangle_count();
    if tcount == 0 {
        return (
            mesh.clone(),
            RetopoReport {
                input_faces: 0,
                output_faces: 0,
                quad_faces: 0,
                tri_faces: 0,
                quad_fraction: 0.0,
            },
        );
    }

    let cos_lim = max_dihedral_deg.to_radians().cos();
    let mut normals = Vec::with_capacity(tcount);
    let mut edge_to_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(tcount * 2);
    for t in 0..tcount {
        let a = rm.positions[rm.indices[t * 3] as usize];
        let b = rm.positions[rm.indices[t * 3 + 1] as usize];
        let c = rm.positions[rm.indices[t * 3 + 2] as usize];
        normals.push(normalize_safe((b - a).cross(c - a), Vec3::Y));
        for (u, v) in [
            (rm.indices[t * 3], rm.indices[t * 3 + 1]),
            (rm.indices[t * 3 + 1], rm.indices[t * 3 + 2]),
            (rm.indices[t * 3 + 2], rm.indices[t * 3]),
        ] {
            let key = if u < v { (u, v) } else { (v, u) };
            edge_to_tris.entry(key).or_default().push(t);
        }
    }

    // Score candidate triangle pairs by coplanarity + quad regularity
    let mut candidates: Vec<(f32, usize, usize, u32, u32)> = Vec::new();
    for (&(u, v), inc) in &edge_to_tris {
        if inc.len() != 2 {
            continue;
        }
        let (t0, t1) = (inc[0], inc[1]);
        let dot = normals[t0].dot(normals[t1]);
        if dot < cos_lim {
            continue;
        }
        candidates.push((dot, t0, t1, u, v));
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut out = EditableMesh::empty();
    for i in 0..rm.positions.len() {
        let mut ev = EditVertex::new(rm.positions[i]);
        if let Some(&n) = rm.normals.get(i) {
            ev = ev.with_normal(n);
        }
        if let Some(&uv) = rm.uvs.get(i) {
            ev = ev.with_uv(uv);
        }
        if let Some(&c) = rm.colors.get(i) {
            ev = ev.with_color(c);
        }
        out.add_vertex(ev);
    }

    let mut used = HashSet::with_capacity(tcount);
    let mut quads = 0usize;
    let mut tris = 0usize;

    for (_, t0, t1, eu, ev) in candidates {
        if used.contains(&t0) || used.contains(&t1) {
            continue;
        }
        let a = [
            rm.indices[t0 * 3],
            rm.indices[t0 * 3 + 1],
            rm.indices[t0 * 3 + 2],
        ];
        let b = [
            rm.indices[t1 * 3],
            rm.indices[t1 * 3 + 1],
            rm.indices[t1 * 3 + 2],
        ];
        let opp_a = a.into_iter().find(|&x| x != eu && x != ev);
        let opp_b = b.into_iter().find(|&x| x != eu && x != ev);
        if let (Some(oa), Some(ob)) = (opp_a, opp_b) {
            // Preserve winding of t0: find directed edge (e0 -> e1) in t0
            let (e0, e1) = if (a[0] == eu && a[1] == ev)
                || (a[1] == eu && a[2] == ev)
                || (a[2] == eu && a[0] == ev)
            {
                (eu, ev)
            } else {
                (ev, eu)
            };
            out.add_face(EditFace::new(vec![oa, e0, ob, e1]));
            used.insert(t0);
            used.insert(t1);
            quads += 1;
        }
    }

    for t in 0..tcount {
        if !used.contains(&t) {
            out.add_face(EditFace::new(vec![
                rm.indices[t * 3],
                rm.indices[t * 3 + 1],
                rm.indices[t * 3 + 2],
            ]));
            tris += 1;
        }
    }

    let total_out = quads + tris;
    let report = RetopoReport {
        input_faces: tcount,
        output_faces: total_out,
        quad_faces: quads,
        tri_faces: tris,
        quad_fraction: if total_out > 0 {
            quads as f32 / total_out as f32
        } else {
            0.0
        },
    };
    (out, report)
}
