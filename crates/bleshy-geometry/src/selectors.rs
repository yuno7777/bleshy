//! Semantic geometric selectors (Milestone II Phase 4.5A) — stable, token-efficient feature
//! selection without brittle vertex/face index guessing, with explicit ambiguity reporting.

use bleshy_math::{Aabb, Vec3, triangle_normal};
use bleshy_mesh::RenderMesh;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// High-level semantic selector query usable by agents, DSL pipelines, and MCP tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SemanticSelector {
    /// Faces whose outward normal aligns with `+Y` (`dot >= threshold`).
    Top {
        #[serde(default = "default_dir_threshold")]
        threshold: f32,
    },
    /// Faces whose outward normal aligns with `-Y`.
    Bottom {
        #[serde(default = "default_dir_threshold")]
        threshold: f32,
    },
    /// Faces whose outward normal aligns with `+Z`.
    Front {
        #[serde(default = "default_dir_threshold")]
        threshold: f32,
    },
    /// Faces whose outward normal aligns with `-Z`.
    Rear {
        #[serde(default = "default_dir_threshold")]
        threshold: f32,
    },
    /// Faces whose outward normal aligns with `-X` (character/asset right or viewer left).
    Left {
        #[serde(default = "default_dir_threshold")]
        threshold: f32,
    },
    /// Faces whose outward normal aligns with `+X`.
    Right {
        #[serde(default = "default_dir_threshold")]
        threshold: f32,
    },
    /// Open boundary edges (incident to exactly 1 triangle) and their adjacent faces.
    Boundaries,
    /// Sharp crease edges where adjacent face normals differ by at least `min_angle_deg`.
    SharpEdges {
        #[serde(default = "default_sharp_deg")]
        min_angle_deg: f32,
    },
    /// Coplanar planar patches seeded from a reference normal and angle tolerance.
    CoplanarPatches {
        reference_normal: Vec3,
        #[serde(default = "default_coplanar_deg")]
        tolerance_deg: f32,
    },
    /// Connected topological component by deterministic size-sorted index (`0` = largest).
    ConnectedComponent { index: usize },
    /// All triangles belonging to a specific material slot.
    MaterialSlot { slot: u32 },
    /// All triangles belonging to a named semantic region or anatomy group (case-insensitive substring).
    Region { name: String },
    /// Pairs of vertices/faces symmetric across an axis (`0=X, 1=Y, 2=Z`) within `epsilon`.
    Symmetry {
        axis: u8,
        #[serde(default = "default_sym_eps")]
        epsilon: f32,
    },
    /// Open boundary loops representing holes (with loop edge count <= `max_loop_edges`).
    Holes {
        #[serde(default = "default_hole_edges")]
        max_loop_edges: usize,
    },
    /// Cylindrical / radial curved face patches (constant-radius ring normals perpendicular to an axis).
    Cylinders {
        axis: u8,
        #[serde(default = "default_cyl_tol")]
        radial_tolerance: f32,
    },
    /// Edges suitable for bevelling (manifold sharp edges with dihedral angle in `[min_deg, max_deg]`).
    BevelCandidates {
        #[serde(default = "default_bevel_min")]
        min_angle_deg: f32,
        #[serde(default = "default_bevel_max")]
        max_angle_deg: f32,
    },
    /// High-curvature vertices/faces whose local normal deviation exceeds `min_deviation_deg`.
    HighCurvature {
        #[serde(default = "default_curv_deg")]
        min_deviation_deg: f32,
    },
    /// All triangles whose centroid falls within an axis-aligned spatial box.
    SpatialBounds { min: Vec3, max: Vec3 },
}

fn default_dir_threshold() -> f32 {
    0.707
}
fn default_sharp_deg() -> f32 {
    35.0
}
fn default_coplanar_deg() -> f32 {
    5.0
}
fn default_sym_eps() -> f32 {
    1e-3
}
fn default_hole_edges() -> usize {
    64
}
fn default_cyl_tol() -> f32 {
    0.15
}
fn default_bevel_min() -> f32 {
    30.0
}
fn default_bevel_max() -> f32 {
    150.0
}
fn default_curv_deg() -> f32 {
    25.0
}

/// Deterministic, machine-readable selection output with stable IDs and explicit ambiguity warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionResult {
    /// Stable deterministic selector fingerprint (e.g. `sel:top:0.707`).
    pub selector_id: String,
    pub triangle_indices: Vec<usize>,
    pub edge_pairs: Vec<[u32; 2]>,
    pub vertex_indices: Vec<u32>,
    pub bounds: Aabb,
    /// True if multiple disconnected patches/groups matched (agents should narrow or confirm).
    pub is_ambiguous: bool,
    pub matched_group_count: usize,
    pub warnings: Vec<String>,
}

fn canonical_edge(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

fn tri_positions(mesh: &RenderMesh, ti: usize) -> (Vec3, Vec3, Vec3) {
    let i0 = mesh.indices[ti * 3] as usize;
    let i1 = mesh.indices[ti * 3 + 1] as usize;
    let i2 = mesh.indices[ti * 3 + 2] as usize;
    (mesh.positions[i0], mesh.positions[i1], mesh.positions[i2])
}

/// Evaluate a `SemanticSelector` against a `RenderMesh` deterministically.
#[must_use]
pub fn evaluate_selector(mesh: &RenderMesh, selector: &SemanticSelector) -> SelectionResult {
    let tri_count = mesh.triangle_count();
    let mut tris = Vec::new();
    let mut edges: Vec<[u32; 2]> = Vec::new();
    let mut verts_set: HashSet<u32> = HashSet::new();
    let mut warnings = Vec::new();
    let mut matched_groups = 1usize;

    let selector_id = match selector {
        SemanticSelector::Top { threshold } => format!("sel:top:{threshold:.3}"),
        SemanticSelector::Bottom { threshold } => format!("sel:bottom:{threshold:.3}"),
        SemanticSelector::Front { threshold } => format!("sel:front:{threshold:.3}"),
        SemanticSelector::Rear { threshold } => format!("sel:rear:{threshold:.3}"),
        SemanticSelector::Left { threshold } => format!("sel:left:{threshold:.3}"),
        SemanticSelector::Right { threshold } => format!("sel:right:{threshold:.3}"),
        SemanticSelector::Boundaries => "sel:boundaries".into(),
        SemanticSelector::SharpEdges { min_angle_deg } => {
            format!("sel:sharp_edges:{min_angle_deg:.1}")
        }
        SemanticSelector::CoplanarPatches { tolerance_deg, .. } => {
            format!("sel:coplanar:{tolerance_deg:.1}")
        }
        SemanticSelector::ConnectedComponent { index } => format!("sel:component:{index}"),
        SemanticSelector::MaterialSlot { slot } => format!("sel:material_slot:{slot}"),
        SemanticSelector::Region { name } => format!("sel:region:{}", name.to_lowercase()),
        SemanticSelector::Symmetry { axis, .. } => format!("sel:symmetry:axis{axis}"),
        SemanticSelector::Holes { max_loop_edges } => format!("sel:holes:{max_loop_edges}"),
        SemanticSelector::Cylinders { axis, .. } => format!("sel:cylinders:axis{axis}"),
        SemanticSelector::BevelCandidates {
            min_angle_deg,
            max_angle_deg,
        } => format!("sel:bevel:{min_angle_deg:.0}_{max_angle_deg:.0}"),
        SemanticSelector::HighCurvature { min_deviation_deg } => {
            format!("sel:curvature:{min_deviation_deg:.1}")
        }
        SemanticSelector::SpatialBounds { .. } => "sel:spatial_bounds".into(),
    };

    if tri_count == 0 {
        warnings.push("mesh is empty".into());
        return SelectionResult {
            selector_id,
            triangle_indices: tris,
            edge_pairs: edges,
            vertex_indices: Vec::new(),
            bounds: Aabb::EMPTY,
            is_ambiguous: false,
            matched_group_count: 0,
            warnings,
        };
    }

    // Build edge -> incident triangles map lazily (grouped by quantized 3D position so split-normal
    // hard-surface primitives like Box/Cylinder still expose their true geometric dihedral edges).
    type PosKey = (i64, i64, i64);
    let qpos = |p: Vec3| -> PosKey {
        (
            (p.x * 1e4).round() as i64,
            (p.y * 1e4).round() as i64,
            (p.z * 1e4).round() as i64,
        )
    };
    let build_edge_map = || -> HashMap<(u32, u32), Vec<usize>> {
        let mut by_pos: HashMap<(PosKey, PosKey), ((u32, u32), Vec<usize>)> =
            HashMap::with_capacity(tri_count * 2);
        for t in 0..tri_count {
            let i0 = mesh.indices[t * 3];
            let i1 = mesh.indices[t * 3 + 1];
            let i2 = mesh.indices[t * 3 + 2];
            for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
                let pa = qpos(mesh.positions[a as usize]);
                let pb = qpos(mesh.positions[b as usize]);
                let pkey = if pa <= pb { (pa, pb) } else { (pb, pa) };
                by_pos
                    .entry(pkey)
                    .or_insert_with(|| (canonical_edge(a, b), Vec::new()))
                    .1
                    .push(t);
            }
        }
        by_pos.into_values().collect()
    };

    let face_normals: Vec<Vec3> = (0..tri_count)
        .map(|t| {
            let (a, b, c) = tri_positions(mesh, t);
            triangle_normal(a, b, c)
        })
        .collect();

    match selector {
        SemanticSelector::Top { threshold }
        | SemanticSelector::Bottom { threshold }
        | SemanticSelector::Front { threshold }
        | SemanticSelector::Rear { threshold }
        | SemanticSelector::Left { threshold }
        | SemanticSelector::Right { threshold } => {
            let target_dir = match selector {
                SemanticSelector::Top { .. } => Vec3::Y,
                SemanticSelector::Bottom { .. } => Vec3::NEG_Y,
                SemanticSelector::Front { .. } => Vec3::Z,
                SemanticSelector::Rear { .. } => Vec3::NEG_Z,
                SemanticSelector::Left { .. } => Vec3::NEG_X,
                SemanticSelector::Right { .. } => Vec3::X,
                _ => Vec3::Y,
            };
            for (t, &n) in face_normals.iter().enumerate() {
                if n.dot(target_dir) >= *threshold {
                    tris.push(t);
                }
            }
        }
        SemanticSelector::Boundaries => {
            let emap = build_edge_map();
            let mut tset = HashSet::new();
            for (&(a, b), inc) in &emap {
                if inc.len() == 1 {
                    edges.push([a, b]);
                    tset.insert(inc[0]);
                    verts_set.insert(a);
                    verts_set.insert(b);
                }
            }
            edges.sort_unstable();
            tris = tset.into_iter().collect();
            tris.sort_unstable();
        }
        SemanticSelector::SharpEdges { min_angle_deg } => {
            let cos_lim = min_angle_deg.to_radians().cos();
            let emap = build_edge_map();
            let mut tset = HashSet::new();
            for (&(a, b), inc) in &emap {
                if inc.len() == 2 {
                    let dot = face_normals[inc[0]]
                        .dot(face_normals[inc[1]])
                        .clamp(-1.0, 1.0);
                    if dot <= cos_lim {
                        edges.push([a, b]);
                        tset.insert(inc[0]);
                        tset.insert(inc[1]);
                        verts_set.insert(a);
                        verts_set.insert(b);
                    }
                }
            }
            edges.sort_unstable();
            tris = tset.into_iter().collect();
            tris.sort_unstable();
        }
        SemanticSelector::BevelCandidates {
            min_angle_deg,
            max_angle_deg,
        } => {
            let cos_hi = min_angle_deg.to_radians().cos();
            let cos_lo = max_angle_deg.to_radians().cos();
            let emap = build_edge_map();
            let mut tset = HashSet::new();
            for (&(a, b), inc) in &emap {
                if inc.len() == 2 {
                    let dot = face_normals[inc[0]]
                        .dot(face_normals[inc[1]])
                        .clamp(-1.0, 1.0);
                    if dot <= cos_hi && dot >= cos_lo {
                        edges.push([a, b]);
                        tset.insert(inc[0]);
                        tset.insert(inc[1]);
                        verts_set.insert(a);
                        verts_set.insert(b);
                    }
                }
            }
            edges.sort_unstable();
            tris = tset.into_iter().collect();
            tris.sort_unstable();
        }
        SemanticSelector::CoplanarPatches {
            reference_normal,
            tolerance_deg,
        } => {
            let ref_n = reference_normal.normalize_or_zero();
            let cos_tol = tolerance_deg.to_radians().cos();
            for (t, &n) in face_normals.iter().enumerate() {
                if n.dot(ref_n) >= cos_tol {
                    tris.push(t);
                }
            }
        }
        SemanticSelector::ConnectedComponent { index } => {
            let comps = connected_triangle_components(mesh);
            matched_groups = comps.len();
            if let Some(c) = comps.get(*index) {
                tris = c.clone();
            } else {
                warnings.push(format!(
                    "component index {index} out of range (mesh has {} component(s))",
                    comps.len()
                ));
            }
        }
        SemanticSelector::MaterialSlot { slot } => {
            for sub in &mesh.submeshes {
                if sub.material_slot == *slot {
                    let start = (sub.index_offset / 3) as usize;
                    let cnt = (sub.index_count / 3) as usize;
                    for t in start..(start + cnt).min(tri_count) {
                        tris.push(t);
                    }
                }
            }
        }
        SemanticSelector::Region { name } => {
            let needle = name.to_ascii_lowercase();
            let mut sub_hits = 0usize;
            for sub in &mesh.submeshes {
                if sub.region.to_ascii_lowercase().contains(&needle) {
                    sub_hits += 1;
                    let start = (sub.index_offset / 3) as usize;
                    let cnt = (sub.index_count / 3) as usize;
                    for t in start..(start + cnt).min(tri_count) {
                        tris.push(t);
                    }
                }
            }
            matched_groups = sub_hits;
            if sub_hits > 1 {
                warnings.push(format!(
                    "region substring '{name}' matched {sub_hits} submeshes; narrow the region name if unintended"
                ));
            }
        }
        SemanticSelector::Symmetry { axis, epsilon } => {
            let ax = (*axis).min(2) as usize;
            let eps_sq = epsilon.max(1e-5).powi(2);
            // Quantized spatial hash for O(V) mirror lookup
            let cell = epsilon.max(1e-4);
            let inv = 1.0 / cell;
            let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
            for (vi, &p) in mesh.positions.iter().enumerate() {
                let k = (
                    (p.x * inv).round() as i32,
                    (p.y * inv).round() as i32,
                    (p.z * inv).round() as i32,
                );
                grid.entry(k).or_default().push(vi as u32);
            }
            for (vi, &p) in mesh.positions.iter().enumerate() {
                let mut m = p;
                m[ax] = -m[ax];
                let k = (
                    (m.x * inv).round() as i32,
                    (m.y * inv).round() as i32,
                    (m.z * inv).round() as i32,
                );
                let mut found = false;
                'search: for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            if let Some(cands) = grid.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                                for &c in cands {
                                    if (mesh.positions[c as usize] - m).length_squared() <= eps_sq {
                                        found = true;
                                        break 'search;
                                    }
                                }
                            }
                        }
                    }
                }
                if found {
                    verts_set.insert(vi as u32);
                }
            }
            for t in 0..tri_count {
                let i0 = mesh.indices[t * 3];
                let i1 = mesh.indices[t * 3 + 1];
                let i2 = mesh.indices[t * 3 + 2];
                if verts_set.contains(&i0) && verts_set.contains(&i1) && verts_set.contains(&i2) {
                    tris.push(t);
                }
            }
        }
        SemanticSelector::Holes { max_loop_edges } => {
            let emap = build_edge_map();
            let mut adj: HashMap<u32, Vec<u32>> = HashMap::new();
            for (&(a, b), inc) in &emap {
                if inc.len() == 1 {
                    adj.entry(a).or_default().push(b);
                    adj.entry(b).or_default().push(a);
                }
            }
            let mut visited: HashSet<u32> = HashSet::new();
            let mut hole_loops = 0usize;
            for &start in adj.keys() {
                if visited.contains(&start) {
                    continue;
                }
                let mut loop_verts = Vec::new();
                let mut q = VecDeque::new();
                q.push_back(start);
                visited.insert(start);
                while let Some(u) = q.pop_front() {
                    loop_verts.push(u);
                    if let Some(nbs) = adj.get(&u) {
                        for &nb in nbs {
                            if visited.insert(nb) {
                                q.push_back(nb);
                            }
                        }
                    }
                }
                if loop_verts.len() >= 3 && loop_verts.len() <= *max_loop_edges {
                    hole_loops += 1;
                    for &v in &loop_verts {
                        verts_set.insert(v);
                        if let Some(nbs) = adj.get(&v) {
                            for &nb in nbs {
                                if v < nb {
                                    edges.push([v, nb]);
                                }
                            }
                        }
                    }
                }
            }
            edges.sort_unstable();
            matched_groups = hole_loops;
        }
        SemanticSelector::Cylinders {
            axis,
            radial_tolerance,
        } => {
            let ax_vec = match axis {
                0 => Vec3::X,
                1 => Vec3::Y,
                _ => Vec3::Z,
            };
            let tol = radial_tolerance.clamp(0.01, 0.5);
            for (t, &n) in face_normals.iter().enumerate() {
                // Cylindrical side walls have normals nearly orthogonal to the cylinder axis
                if n.dot(ax_vec).abs() <= tol {
                    tris.push(t);
                }
            }
        }
        SemanticSelector::HighCurvature { min_deviation_deg } => {
            let cos_lim = min_deviation_deg.to_radians().cos();
            let mut v_norm_sum = vec![Vec3::ZERO; mesh.positions.len()];
            for t in 0..tri_count {
                let n = face_normals[t];
                for k in 0..3 {
                    v_norm_sum[mesh.indices[t * 3 + k] as usize] += n;
                }
            }
            for n in &mut v_norm_sum {
                *n = n.normalize_or_zero();
            }
            for t in 0..tri_count {
                let fn_ = face_normals[t];
                let high = (0..3).any(|k| {
                    let vi = mesh.indices[t * 3 + k] as usize;
                    fn_.dot(v_norm_sum[vi]).clamp(-1.0, 1.0) <= cos_lim
                });
                if high {
                    tris.push(t);
                }
            }
        }
        SemanticSelector::SpatialBounds { min, max } => {
            let box_bb = Aabb::new(*min, *max);
            for t in 0..tri_count {
                let (a, b, c) = tri_positions(mesh, t);
                let centroid = (a + b + c) / 3.0;
                if box_bb.contains_point(centroid) {
                    tris.push(t);
                }
            }
        }
    }

    // Collect vertices & bounding box from matched triangles
    let mut bounds = Aabb::EMPTY;
    for &t in &tris {
        for k in 0..3 {
            let vi = mesh.indices[t * 3 + k];
            verts_set.insert(vi);
            bounds.expand_point(mesh.positions[vi as usize]);
        }
    }
    for &vi in &verts_set {
        if let Some(&p) = mesh.positions.get(vi as usize) {
            bounds.expand_point(p);
        }
    }
    let mut vertex_indices: Vec<u32> = verts_set.into_iter().collect();
    vertex_indices.sort_unstable();

    // Check patch ambiguity when selecting face sets (more than 1 disconnected patch)
    if !tris.is_empty()
        && matched_groups == 1
        && !matches!(selector, SemanticSelector::ConnectedComponent { .. })
    {
        matched_groups = count_submesh_patches(mesh, &tris);
    }
    let is_ambiguous = matched_groups > 1;
    if is_ambiguous && warnings.is_empty() {
        warnings.push(format!(
            "selector '{selector_id}' matched {matched_groups} disconnected patches; combine with SpatialBounds or Region if targeting a single feature"
        ));
    }

    SelectionResult {
        selector_id,
        triangle_indices: tris,
        edge_pairs: edges,
        vertex_indices,
        bounds,
        is_ambiguous,
        matched_group_count: matched_groups,
        warnings,
    }
}

fn connected_triangle_components(mesh: &RenderMesh) -> Vec<Vec<usize>> {
    let tc = mesh.triangle_count();
    let mut v_tris: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for t in 0..tc {
        for k in 0..3 {
            let p = mesh.positions[mesh.indices[t * 3 + k] as usize];
            let key = (
                (p.x * 1e4).round() as i64,
                (p.y * 1e4).round() as i64,
                (p.z * 1e4).round() as i64,
            );
            v_tris.entry(key).or_default().push(t);
        }
    }
    let mut visited = vec![false; tc];
    let mut comps = Vec::new();
    for start in 0..tc {
        if visited[start] {
            continue;
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        q.push_back(start);
        visited[start] = true;
        while let Some(t) = q.pop_front() {
            comp.push(t);
            for k in 0..3 {
                let p = mesh.positions[mesh.indices[t * 3 + k] as usize];
                let key = (
                    (p.x * 1e4).round() as i64,
                    (p.y * 1e4).round() as i64,
                    (p.z * 1e4).round() as i64,
                );
                if let Some(nbs) = v_tris.get(&key) {
                    for &nb in nbs {
                        if !visited[nb] {
                            visited[nb] = true;
                            q.push_back(nb);
                        }
                    }
                }
            }
        }
        comp.sort_unstable();
        comps.push(comp);
    }
    comps.sort_by_key(|a| std::cmp::Reverse(a.len()));
    comps
}

fn count_submesh_patches(mesh: &RenderMesh, subset: &[usize]) -> usize {
    if subset.is_empty() {
        return 0;
    }
    let mut v_tris: HashMap<u32, Vec<usize>> = HashMap::new();
    for (local_i, &t) in subset.iter().enumerate() {
        for k in 0..3 {
            v_tris
                .entry(mesh.indices[t * 3 + k])
                .or_default()
                .push(local_i);
        }
    }
    let mut vis = vec![false; subset.len()];
    let mut patches = 0usize;
    for s in 0..subset.len() {
        if vis[s] {
            continue;
        }
        patches += 1;
        let mut q = VecDeque::new();
        q.push_back(s);
        vis[s] = true;
        while let Some(cur) = q.pop_front() {
            let t = subset[cur];
            for k in 0..3 {
                if let Some(nbs) = v_tris.get(&mesh.indices[t * 3 + k]) {
                    for &nb in nbs {
                        if !vis[nb] {
                            vis[nb] = true;
                            q.push_back(nb);
                        }
                    }
                }
            }
        }
    }
    patches
}
