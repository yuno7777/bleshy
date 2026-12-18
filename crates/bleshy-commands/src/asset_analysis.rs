//! Local-space observations. Exact position welding joins split normals and UV seams.
use crate::{Command, PrimitiveSpec, Transform};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, MaterialId, ObjectId, ResourceBudgets};
use bleshy_math::Vec3;
use bleshy_scene::Scene;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Landmark {
    pub name: String,
    pub position: Vec3,
    pub confidence: f32,
}

#[derive(Debug, Serialize)]
pub struct AssetAnalysis {
    object_id: ObjectId,
    parent: Option<ObjectId>,
    dimensions: Vec3,
    triangles: usize,
    components: usize,
    boundary_edges: usize,
    nonmanifold_edges: usize,
    max_valence: u32,
    mean_dihedral_radians: Option<f64>,
    surface_area: f64,
    uv_density: Option<f64>,
    uv_components: Option<usize>,
    x_mirror_match: f32,
    material_slots: usize,
    first_materials: Vec<Option<MaterialId>>,
    skin_influence_histogram: Option<[usize; 5]>,
    landmarks: Vec<Landmark>,
    blockout: Option<Command>,
}

struct Groups(Vec<usize>);

impl Groups {
    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, i: usize, j: usize) {
        let a = self.root(i);
        let b = self.root(j);
        self.0[a] = b;
    }
    fn count(&self) -> usize {
        self.0.iter().enumerate().filter(|(i, j)| *i == **j).count()
    }
}

pub fn analyze(
    scene: &mut Scene,
    budgets: &ResourceBudgets,
    id: Option<ObjectId>,
    name: Option<String>,
    landmarks: Vec<Landmark>,
) -> BleshyResult<AssetAnalysis> {
    if landmarks.len() > 32
        || landmarks.iter().any(|l| {
            l.name.is_empty()
                || l.name.len() > 64
                || !l.position.is_finite()
                || !(0.0..=1.0).contains(&l.confidence)
        })
    {
        return Err(BleshyError::invalid_param(
            "landmarks",
            "provide up to 32 named points (1-64 bytes) with finite local coordinates and confidence in [0,1]",
        ));
    }
    let object_id = match (id, name) {
        (Some(id), None) => id,
        (None, Some(name)) => {
            let mut matches = scene.objects.values().filter(|o| o.name == name);
            let id = matches
                .next()
                .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "unknown object name"))?
                .id;
            if matches.next().is_some() {
                return Err(BleshyError::invalid_param(
                    "name",
                    "ambiguous name, use object_id",
                ));
            }
            id
        }
        _ => {
            return Err(BleshyError::invalid_param(
                "object_id",
                "supply either object_id or name",
            ));
        }
    };
    let mesh = scene
        .resolve_object_render_mesh(object_id, budgets)?
        .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
    mesh.validate_basic(budgets)?;
    let bounds = mesh.aabb();
    let dimensions = bounds.size();
    if mesh.indices.is_empty() || !dimensions.is_finite() || !bounds.center().is_finite() {
        return Err(BleshyError::new(
            ErrorCode::InvalidGeometry,
            "need triangles with finite bounds",
        ));
    }
    let mut positions = HashMap::new();
    let mut charts = HashMap::new();
    let key = |p: Vec3| p.to_array().map(|x| if x == 0.0 { 0 } else { x.to_bits() });
    let mut welded = Vec::new();
    let mut uv_ids = Vec::new();
    let has_uv = mesh.uvs.len() == mesh.positions.len() && mesh.uvs.iter().all(|v| v.is_finite());
    for (i, &p) in mesh.positions.iter().enumerate() {
        let next = positions.len();
        let id = *positions.entry(key(p)).or_insert(next);
        welded.push(id);
        if has_uv {
            let next = charts.len();
            uv_ids.push(
                *charts
                    .entry((id, key(mesh.uvs[i].extend(0.0))))
                    .or_insert(next),
            );
        }
    }
    let mut parts = Groups((0..positions.len()).collect());
    let mut islands = Groups((0..charts.len()).collect());
    let mut edges = HashMap::new();
    let mut valence = vec![0u32; positions.len()];
    let mut surface_area = 0.0;
    let mut uv_area = 0.0;
    let mut bend = 0.0;
    let mut hinges = 0;
    for tri in mesh.indices.chunks_exact(3) {
        let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [a, b, c] = ids.map(|i| mesh.positions[i].as_dvec3());
        let cross = (b - a).cross(c - a);
        surface_area += cross.length() * 0.5;
        let normal = cross.normalize_or_zero().as_vec3();
        if has_uv {
            let [a, b, c] = ids.map(|i| mesh.uvs[i].as_dvec2());
            uv_area += (b - a).perp_dot(c - a).abs() * 0.5;
        }
        for k in 0..3 {
            let i = ids[k];
            let j = ids[(k + 1) % 3];
            if has_uv {
                islands.join(uv_ids[i], uv_ids[j]);
            }
            let (u, v) = (welded[i], welded[j]);
            if u == v {
                continue;
            }
            let (n, first) = edges.entry((u.min(v), u.max(v))).or_insert((0u32, normal));
            if *n == 0 {
                parts.join(u, v);
                valence[u] += 1;
                valence[v] += 1;
            } else if *n == 1 && *first != Vec3::ZERO && normal != Vec3::ZERO {
                bend += f64::from(first.dot(normal).clamp(-1.0, 1.0).acos());
                hinges += 1;
            }
            *n += 1;
        }
    }
    let scale = dimensions.max_element().max(f32::MIN_POSITIVE);
    let grid = |p: Vec3| {
        (((p - bounds.center()) / scale) * 10000.0)
            .round()
            .as_ivec3()
    };
    let cells: HashSet<_> = mesh.positions.iter().copied().map(grid).collect();
    let matches = cells
        .iter()
        .filter(|p| {
            let mut q = **p;
            q.x = -q.x;
            cells.contains(&q)
        })
        .count();
    let obj = &scene.objects[&object_id];
    let skin_influence_histogram = scene.skins.get(&object_id).map(|(_, skin)| {
        let mut hist = [0usize; 5];
        for w in &skin.joint_weights {
            hist[w.iter().filter(|&&x| x > 0.0).count()] += 1;
        }
        hist
    });
    let blockout = (dimensions.min_element() > 0.0).then(|| Command::CreatePrimitive {
        name: "measured_blockout".into(),
        spec: PrimitiveSpec::Box {
            width: dimensions.x,
            height: dimensions.y,
            depth: dimensions.z,
        },
        transform: Transform {
            translation: bounds.center(),
            ..Transform::IDENTITY
        },
        smooth: false,
        region: "blockout".into(),
        parent_id: None,
    });
    Ok(AssetAnalysis {
        object_id,
        parent: obj.parent,
        dimensions,
        triangles: mesh.triangle_count(),
        components: parts.count(),
        boundary_edges: edges.values().filter(|(n, _)| *n == 1).count(),
        nonmanifold_edges: edges.values().filter(|(n, _)| *n > 2).count(),
        max_valence: valence.into_iter().max().unwrap_or(0),
        mean_dihedral_radians: (hinges > 0).then(|| bend / f64::from(hinges)),
        surface_area,
        uv_density: (uv_area > 0.0 && surface_area > 0.0).then(|| (uv_area / surface_area).sqrt()),
        uv_components: (uv_area > 0.0).then(|| islands.count()),
        x_mirror_match: matches as f32 / cells.len() as f32,
        material_slots: mesh.material_slots.len(),
        first_materials: mesh
            .material_slots
            .iter()
            .enumerate()
            .take(8)
            .map(|(slot, id)| obj.material_overrides.get(&(slot as u32)).copied().or(*id))
            .collect(),
        skin_influence_histogram,
        landmarks,
        blockout,
    })
}
