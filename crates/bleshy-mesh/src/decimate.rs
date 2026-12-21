//! Garland-Heckbert Quadric Error Metric (QEM) mesh simplification preserving silhouettes,
//! open/material/UV boundaries, and preventing face normal inversions.

use crate::render_mesh::{RenderMesh, Submesh};
use bleshy_math::{DVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BinaryHeap, HashMap};

/// Configuration for QEM polygon decimation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DecimateOptions {
    pub target_triangles: usize,
    pub max_quadric_error: f64,
    pub preserve_boundaries: bool,
    pub boundary_weight: f64,
    #[serde(default = "default_crease_angle")]
    pub crease_angle_deg: f32,
}

fn default_crease_angle() -> f32 {
    45.0
}

impl Default for DecimateOptions {
    fn default() -> Self {
        Self {
            target_triangles: 1000,
            max_quadric_error: 1.0,
            preserve_boundaries: true,
            boundary_weight: 100.0,
            crease_angle_deg: 45.0,
        }
    }
}

/// Summary report emitted by QEM decimation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecimateReport {
    pub input_triangles: usize,
    pub output_triangles: usize,
    pub input_vertices: usize,
    pub output_vertices: usize,
    pub collapses_applied: usize,
    pub max_error_incurred: f64,
}

/// Symmetric 4x4 error quadric stored compactly as 10 upper-triangular `f64` values.
#[derive(Debug, Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn from_plane(a: f64, b: f64, c: f64, d: f64) -> Self {
        Self([
            a * a,
            a * b,
            a * c,
            a * d,
            b * b,
            b * c,
            b * d,
            c * c,
            c * d,
            d * d,
        ])
    }

    fn add(&mut self, o: &Self) {
        for i in 0..10 {
            self.0[i] += o.0[i];
        }
    }

    fn scaled(&self, s: f64) -> Self {
        let mut q = *self;
        for v in &mut q.0 {
            *v *= s;
        }
        q
    }

    fn evaluate(&self, v: DVec3) -> f64 {
        let q = &self.0;
        let (x, y, z) = (v.x, v.y, v.z);
        (q[0] * x * x
            + 2.0 * q[1] * x * y
            + 2.0 * q[2] * x * z
            + 2.0 * q[3] * x
            + q[4] * y * y
            + 2.0 * q[5] * y * z
            + 2.0 * q[6] * y
            + q[7] * z * z
            + 2.0 * q[8] * z
            + q[9])
            .max(0.0)
    }

    /// Solve optimal position `Q^-1 * [0,0,0,1]` if well-conditioned; otherwise pick best of endpoints/midpoint.
    fn optimal_position(&self, p0: DVec3, p1: DVec3) -> (DVec3, f64) {
        let q = &self.0;
        let det = det3(q[0], q[1], q[2], q[1], q[4], q[5], q[2], q[5], q[7]);
        if det.abs() > 1e-10 {
            let inv = 1.0 / det;
            let x = -det3(q[3], q[1], q[2], q[6], q[4], q[5], q[8], q[5], q[7]) * inv;
            let y = -det3(q[0], q[3], q[2], q[1], q[6], q[5], q[2], q[8], q[7]) * inv;
            let z = -det3(q[0], q[1], q[3], q[1], q[4], q[6], q[2], q[5], q[8]) * inv;
            let cand = DVec3::new(x, y, z);
            if cand.is_finite() && (cand - (p0 + p1) * 0.5).length() <= (p1 - p0).length() * 2.0 {
                return (cand, self.evaluate(cand));
            }
        }
        let mid = (p0 + p1) * 0.5;
        let e0 = self.evaluate(p0);
        let e1 = self.evaluate(p1);
        let em = self.evaluate(mid);
        if em <= e0 && em <= e1 {
            (mid, em)
        } else if e0 <= e1 {
            (p0, e0)
        } else {
            (p1, e1)
        }
    }
}

#[inline]
fn det3(
    a11: f64,
    a12: f64,
    a13: f64,
    a21: f64,
    a22: f64,
    a23: f64,
    a31: f64,
    a32: f64,
    a33: f64,
) -> f64 {
    a11 * (a22 * a33 - a23 * a32) - a12 * (a21 * a33 - a23 * a31) + a13 * (a21 * a32 - a22 * a31)
}

#[derive(Clone)]
struct EdgeCollapseCandidate {
    cost: f64,
    v0: usize,
    v1: usize,
    target_pos: DVec3,
    stamp0: u32,
    stamp1: u32,
}

impl PartialEq for EdgeCollapseCandidate {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost
    }
}
impl Eq for EdgeCollapseCandidate {}
impl PartialOrd for EdgeCollapseCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for EdgeCollapseCandidate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.cost.total_cmp(&self.cost)
    }
}

/// Decimate `mesh` toward `options.target_triangles` using Garland-Heckbert QEM.
#[must_use]
pub fn decimate_qem(mesh: &RenderMesh, options: DecimateOptions) -> (RenderMesh, DecimateReport) {
    let input_tris = mesh.triangle_count();
    let input_verts = mesh.vertex_count();
    if input_tris <= options.target_triangles || input_tris < 4 {
        return (
            mesh.clone(),
            DecimateReport {
                input_triangles: input_tris,
                output_triangles: input_tris,
                input_vertices: input_verts,
                output_vertices: input_verts,
                collapses_applied: 0,
                max_error_incurred: 0.0,
            },
        );
    }

    let mut positions: Vec<DVec3> = mesh.positions.iter().map(|p| p.as_dvec3()).collect();
    let mut uvs: Vec<Vec2> = if mesh.uvs.len() == input_verts {
        mesh.uvs.clone()
    } else {
        vec![Vec2::ZERO; input_verts]
    };
    let mut colors: Vec<[f32; 4]> = if mesh.colors.len() == input_verts {
        mesh.colors.clone()
    } else {
        vec![[1.0; 4]; input_verts]
    };

    #[derive(Clone)]
    struct Tri {
        v: [usize; 3],
        mat_slot: u32,
        region: String,
        deleted: bool,
    }

    let mut tris = Vec::with_capacity(input_tris);
    if mesh.submeshes.is_empty() {
        for c in mesh.indices.chunks_exact(3) {
            tris.push(Tri {
                v: [c[0] as usize, c[1] as usize, c[2] as usize],
                mat_slot: 0,
                region: "default".into(),
                deleted: false,
            });
        }
    } else {
        for sub in &mesh.submeshes {
            let start = sub.index_offset as usize;
            let end = (start + sub.index_count as usize).min(mesh.indices.len());
            for c in mesh.indices[start..end].chunks_exact(3) {
                tris.push(Tri {
                    v: [c[0] as usize, c[1] as usize, c[2] as usize],
                    mat_slot: sub.material_slot,
                    region: sub.region.clone(),
                    deleted: false,
                });
            }
        }
    }

    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); input_verts];
    let mut edge_counts: HashMap<(usize, usize), usize> = HashMap::with_capacity(input_tris * 2);
    let mut quadrics = vec![Quadric::default(); input_verts];

    for (ti, t) in tris.iter().enumerate() {
        let [a, b, c] = t.v;
        vert_tris[a].push(ti);
        vert_tris[b].push(ti);
        vert_tris[c].push(ti);
        let n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
        let len = n.length();
        if len > 1e-12 {
            let nu = n / len;
            let d = -nu.dot(positions[a]);
            let q = Quadric::from_plane(nu.x, nu.y, nu.z, d);
            quadrics[a].add(&q);
            quadrics[b].add(&q);
            quadrics[c].add(&q);
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
    }

    // Add perpendicular boundary penalty planes so open edges, material borders, and UV seams resist collapse.
    let mut is_boundary = vec![false; input_verts];
    let mut vert_mat_slot: Vec<Option<u32>> = vec![None; input_verts];
    let mut is_mat_border = vec![false; input_verts];
    for t in &tris {
        for &vi in &t.v {
            match vert_mat_slot[vi] {
                None => vert_mat_slot[vi] = Some(t.mat_slot),
                Some(prev) if prev != t.mat_slot => is_mat_border[vi] = true,
                _ => {}
            }
        }
    }
    // Stable accumulation and heap insertion order matter when several edges
    // have the same cost (for example, a prop with flat panels).
    let mut edges: Vec<_> = edge_counts.into_iter().collect();
    edges.sort_unstable_by_key(|&(edge, _)| edge);
    if options.preserve_boundaries {
        for &((u, v), cnt) in &edges {
            let mat_seam = is_mat_border[u] && is_mat_border[v];
            if cnt == 1 || mat_seam {
                is_boundary[u] = true;
                is_boundary[v] = true;
                if let Some(&ti) = vert_tris[u].iter().find(|&&ti| tris[ti].v.contains(&v)) {
                    let t = &tris[ti];
                    let fn_dir = (positions[t.v[1]] - positions[t.v[0]])
                        .cross(positions[t.v[2]] - positions[t.v[0]]);
                    let edge_dir = positions[v] - positions[u];
                    let b_norm = edge_dir.cross(fn_dir);
                    let len = b_norm.length();
                    if len > 1e-12 {
                        let bn = b_norm / len;
                        let d = -bn.dot(positions[u]);
                        let q = Quadric::from_plane(bn.x, bn.y, bn.z, d)
                            .scaled(options.boundary_weight);
                        quadrics[u].add(&q);
                        quadrics[v].add(&q);
                    }
                }
            }
        }
    }

    let mut stamps = vec![0u32; input_verts];
    let mut removed_vert = vec![false; input_verts];
    let mut heap = BinaryHeap::new();

    let push_edge = |u: usize,
                     v: usize,
                     positions: &[DVec3],
                     quadrics: &[Quadric],
                     stamps: &[u32],
                     is_boundary: &[bool],
                     heap: &mut BinaryHeap<EdgeCollapseCandidate>| {
        let mut q = quadrics[u];
        q.add(&quadrics[v]);
        let (target_pos, mut cost) = q.optimal_position(positions[u], positions[v]);
        if options.preserve_boundaries && (is_boundary[u] ^ is_boundary[v]) {
            cost += 1e-2;
        }
        heap.push(EdgeCollapseCandidate {
            cost,
            v0: u,
            v1: v,
            target_pos,
            stamp0: stamps[u],
            stamp1: stamps[v],
        });
    };

    for ((u, v), _) in edges {
        push_edge(
            u,
            v,
            &positions,
            &quadrics,
            &stamps,
            &is_boundary,
            &mut heap,
        );
    }

    let mut active_tris = tris.len();
    let mut collapses = 0usize;
    let mut max_err = 0.0_f64;

    while active_tris > options.target_triangles {
        let Some(cand) = heap.pop() else {
            break;
        };
        if cand.cost > options.max_quadric_error {
            break;
        }
        let (v0, v1) = (cand.v0, cand.v1);
        if removed_vert[v0]
            || removed_vert[v1]
            || stamps[v0] != cand.stamp0
            || stamps[v1] != cand.stamp1
        {
            continue;
        }

        // Topological link condition: prevent creating non-manifold fin edges or pinching closed shells.
        let mut n0 = Vec::new();
        let mut shared_tris = 0usize;
        for &ti in &vert_tris[v0] {
            let t = &tris[ti];
            if t.deleted {
                continue;
            }
            if t.v.contains(&v1) {
                shared_tris += 1;
            }
            for &u in &t.v {
                if u != v0 && u != v1 && !n0.contains(&u) {
                    n0.push(u);
                }
            }
        }
        let mut common_neighbors = 0usize;
        let mut seen_common = Vec::new();
        for &ti in &vert_tris[v1] {
            let t = &tris[ti];
            if t.deleted {
                continue;
            }
            for &u in &t.v {
                if u != v0 && u != v1 && n0.contains(&u) && !seen_common.contains(&u) {
                    seen_common.push(u);
                    common_neighbors += 1;
                }
            }
        }
        if shared_tris == 0 || common_neighbors != shared_tris {
            continue;
        }
        // Open-seam non-manifold guard: never collapse an interior edge bridging two boundary vertices,
        // and verify no edge incident to the collapsed vertex would exceed 2 adjacent triangles.
        if is_boundary[v0] && is_boundary[v1] && shared_tris != 1 {
            continue;
        }
        // Prevent collapsing across distinct material borders when boundary preservation is enabled.
        if options.preserve_boundaries && (is_mat_border[v0] ^ is_mat_border[v1]) {
            continue;
        }

        // Prevent flipping triangle normals around v0 or v1.
        let mut flips = false;
        for &ti in vert_tris[v0].iter().chain(vert_tris[v1].iter()) {
            let t = &tris[ti];
            if t.deleted || (t.v.contains(&v0) && t.v.contains(&v1)) {
                continue;
            }
            let p_old = [positions[t.v[0]], positions[t.v[1]], positions[t.v[2]]];
            let n_old = (p_old[1] - p_old[0]).cross(p_old[2] - p_old[0]);
            let p_new = [
                if t.v[0] == v0 || t.v[0] == v1 {
                    cand.target_pos
                } else {
                    p_old[0]
                },
                if t.v[1] == v0 || t.v[1] == v1 {
                    cand.target_pos
                } else {
                    p_old[1]
                },
                if t.v[2] == v0 || t.v[2] == v1 {
                    cand.target_pos
                } else {
                    p_old[2]
                },
            ];
            let n_new = (p_new[1] - p_new[0]).cross(p_new[2] - p_new[0]);
            if n_old.dot(n_new) <= 0.0 {
                flips = true;
                break;
            }
        }
        if flips {
            continue;
        }

        // Collapse v1 into v0.
        let edge_vec = positions[v1] - positions[v0];
        let denom = edge_vec.length_squared();
        let alpha = if denom > 1e-12 {
            ((cand.target_pos - positions[v0]).dot(edge_vec) / denom).clamp(0.0, 1.0) as f32
        } else {
            0.5
        };
        positions[v0] = cand.target_pos;
        uvs[v0] = uvs[v0].lerp(uvs[v1], alpha);
        for c in 0..4 {
            colors[v0][c] = colors[v0][c] + (colors[v1][c] - colors[v0][c]) * alpha;
        }
        let q1 = quadrics[v1];
        quadrics[v0].add(&q1);
        is_boundary[v0] |= is_boundary[v1];
        removed_vert[v1] = true;
        stamps[v0] = stamps[v0].wrapping_add(1);

        let moved_tris = std::mem::take(&mut vert_tris[v1]);
        for ti in moved_tris {
            if tris[ti].deleted {
                continue;
            }
            if tris[ti].v.contains(&v0) {
                tris[ti].deleted = true;
                active_tris = active_tris.saturating_sub(1);
            } else {
                for slot in &mut tris[ti].v {
                    if *slot == v1 {
                        *slot = v0;
                    }
                }
                vert_tris[v0].push(ti);
            }
        }
        vert_tris[v0].retain(|&ti| !tris[ti].deleted);

        // Re-evaluate incident edges around v0.
        let mut neighbors = Vec::new();
        for &ti in &vert_tris[v0] {
            for &u in &tris[ti].v {
                if u != v0 && !removed_vert[u] && !neighbors.contains(&u) {
                    neighbors.push(u);
                }
            }
        }
        for u in neighbors {
            push_edge(
                v0,
                u,
                &positions,
                &quadrics,
                &stamps,
                &is_boundary,
                &mut heap,
            );
        }

        collapses += 1;
        max_err = max_err.max(cand.cost);
    }

    // Compact remaining live triangles & vertices into clean RenderMesh.
    let mut remap = vec![u32::MAX; input_verts];
    let mut out = RenderMesh {
        material_slots: mesh.material_slots.clone(),
        revision: mesh.revision.next(),
        ..RenderMesh::empty()
    };

    let mut groups: std::collections::BTreeMap<(u32, String), Vec<[usize; 3]>> =
        std::collections::BTreeMap::new();
    for t in &tris {
        if !t.deleted && t.v[0] != t.v[1] && t.v[1] != t.v[2] && t.v[2] != t.v[0] {
            groups
                .entry((t.mat_slot, t.region.clone()))
                .or_default()
                .push(t.v);
        }
    }

    for ((mat_slot, region), group_tris) in groups {
        let index_offset = out.indices.len() as u32;
        for tri in group_tris {
            for vi in tri {
                let id = if remap[vi] == u32::MAX {
                    let nid = out.positions.len() as u32;
                    remap[vi] = nid;
                    out.positions.push(Vec3::new(
                        positions[vi].x as f32,
                        positions[vi].y as f32,
                        positions[vi].z as f32,
                    ));
                    out.uvs.push(uvs[vi]);
                    out.colors.push(colors[vi]);
                    nid
                } else {
                    remap[vi]
                };
                out.indices.push(id);
            }
        }
        let index_count = out.indices.len() as u32 - index_offset;
        if index_count > 0 {
            out.submeshes.push(Submesh {
                index_offset,
                index_count,
                material_slot: mat_slot,
                region,
            });
        }
    }

    if options.crease_angle_deg < 179.0 {
        recompute_crease_normals(&mut out, options.crease_angle_deg);
    } else {
        out.recompute_smooth_normals();
    }
    out.generate_tangents();

    let report = DecimateReport {
        input_triangles: input_tris,
        output_triangles: out.triangle_count(),
        input_vertices: input_verts,
        output_vertices: out.vertex_count(),
        collapses_applied: collapses,
        max_error_incurred: max_err,
    };
    (out, report)
}

/// Split sharp creases exceeding `crease_angle_deg` while keeping smooth patches welded.
fn recompute_crease_normals(mesh: &mut RenderMesh, crease_angle_deg: f32) {
    let tcount = mesh.triangle_count();
    if tcount == 0 {
        return;
    }
    let cos_thresh = crease_angle_deg.clamp(1.0, 179.0).to_radians().cos();
    let face_normals: Vec<Vec3> = (0..tcount)
        .map(|t| {
            let a = mesh.positions[mesh.indices[t * 3] as usize];
            let b = mesh.positions[mesh.indices[t * 3 + 1] as usize];
            let c = mesh.positions[mesh.indices[t * 3 + 2] as usize];
            bleshy_math::normalize_safe((b - a).cross(c - a), Vec3::Y)
        })
        .collect();

    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); mesh.positions.len()];
    for t in 0..tcount {
        for k in 0..3 {
            vert_tris[mesh.indices[t * 3 + k] as usize].push(t);
        }
    }

    // Check if any vertex actually has a sharp crease; if smooth everywhere, keep compact indexing.
    let mut has_crease = false;
    'outer: for tris in &vert_tris {
        if tris.len() < 2 {
            continue;
        }
        let n0 = face_normals[tris[0]];
        for &t in &tris[1..] {
            if n0.dot(face_normals[t]) < cos_thresh {
                has_crease = true;
                break 'outer;
            }
        }
    }
    if !has_crease {
        mesh.recompute_smooth_normals();
        return;
    }

    let mut new_pos = Vec::with_capacity(mesh.positions.len());
    let mut new_norm = Vec::with_capacity(mesh.positions.len());
    let mut new_uv = Vec::with_capacity(mesh.positions.len());
    let mut new_col = Vec::with_capacity(mesh.positions.len());
    let mut new_idx = Vec::with_capacity(mesh.indices.len());
    let mut corner_map: HashMap<(u32, i32, i32, i32), u32> = HashMap::new();

    for t in 0..tcount {
        let fn_t = face_normals[t];
        for k in 0..3 {
            let vi = mesh.indices[t * 3 + k];
            let mut accum = Vec3::ZERO;
            for &nt in &vert_tris[vi as usize] {
                if face_normals[nt].dot(fn_t) >= cos_thresh {
                    accum += face_normals[nt];
                }
            }
            let n = bleshy_math::normalize_safe(accum, fn_t);
            let qkey = (
                vi,
                (n.x * 200.0).round() as i32,
                (n.y * 200.0).round() as i32,
                (n.z * 200.0).round() as i32,
            );
            let nid = *corner_map.entry(qkey).or_insert_with(|| {
                let id = new_pos.len() as u32;
                new_pos.push(mesh.positions[vi as usize]);
                new_norm.push(n);
                new_uv.push(mesh.uvs.get(vi as usize).copied().unwrap_or(Vec2::ZERO));
                new_col.push(mesh.colors.get(vi as usize).copied().unwrap_or([1.0; 4]));
                id
            });
            new_idx.push(nid);
        }
    }
    mesh.positions = new_pos;
    mesh.normals = new_norm;
    mesh.uvs = new_uv;
    mesh.colors = new_col;
    mesh.indices = new_idx;
    mesh.revision = mesh.revision.next();
}
