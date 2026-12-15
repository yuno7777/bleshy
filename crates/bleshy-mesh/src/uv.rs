//! UV parameterisation (planar, cylindrical, spherical, box/triplanar), UV transforms,
//! dihedral-angle chart unwrapping, MaxRects/skyline atlas packing, and overlap detection.

use crate::render_mesh::RenderMesh;
use bleshy_math::{Vec2, Vec3, normalize_safe, orthonormal_basis, triangle_area};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Analytical UV projection mode.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UvProjection {
    Planar { axis: Vec3 },
    Cylindrical { axis: Vec3 },
    Spherical,
    Box { scale: f32 },
}

/// 2D affine UV transform.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UvTransform {
    pub offset: Vec2,
    pub scale: Vec2,
    pub rotation_deg: f32,
}

impl Default for UvTransform {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            scale: Vec2::ONE,
            rotation_deg: 0.0,
        }
    }
}

/// Statistics produced by UV atlas packing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasPackReport {
    pub island_count: usize,
    pub atlas_resolution: u32,
    pub padding_px: u32,
    pub utilization: f32,
    pub estimated_texel_density: f32,
    pub overlapping_triangle_pairs: usize,
}

/// Apply an analytical UV projection onto `mesh` and regenerate tangents.
pub fn project_uvs(mesh: &mut RenderMesh, projection: UvProjection) {
    let aabb = mesh.aabb();
    let center = aabb.center();
    let size = aabb.size().max(Vec3::splat(1e-4));
    mesh.uvs.resize(mesh.positions.len(), Vec2::ZERO);

    match projection {
        UvProjection::Planar { axis } => {
            let n = normalize_safe(axis, Vec3::Z);
            let (u_ax, v_ax) = orthonormal_basis(n);
            let inv_span = 1.0 / size.max_element();
            for (i, &p) in mesh.positions.iter().enumerate() {
                let d = (p - center) * inv_span;
                mesh.uvs[i] = Vec2::new(d.dot(u_ax) + 0.5, 0.5 - d.dot(v_ax));
            }
        }
        UvProjection::Cylindrical { axis } => {
            let n = normalize_safe(axis, Vec3::Y);
            let (u_ax, v_ax) = orthonormal_basis(n);
            let h_span = size.y.max(1e-4);
            for (i, &p) in mesh.positions.iter().enumerate() {
                let d = p - center;
                let angle = d.dot(v_ax).atan2(d.dot(u_ax));
                let u = (angle / std::f32::consts::TAU + 0.5).clamp(0.0, 1.0);
                let v = (0.5 - d.dot(n) / h_span).clamp(0.0, 1.0);
                mesh.uvs[i] = Vec2::new(u, v);
            }
        }
        UvProjection::Spherical => {
            for (i, &p) in mesh.positions.iter().enumerate() {
                let d = normalize_safe(p - center, Vec3::Y);
                let u = d.z.atan2(d.x) / std::f32::consts::TAU + 0.5;
                let v = d.y.clamp(-1.0, 1.0).acos() / std::f32::consts::PI;
                mesh.uvs[i] = Vec2::new(u, v);
            }
        }
        UvProjection::Box { scale } => {
            let s = if scale.abs() > 1e-6 { scale } else { 1.0 };
            if mesh.normals.len() != mesh.positions.len() {
                mesh.recompute_smooth_normals();
            }
            for i in 0..mesh.positions.len() {
                let p = mesh.positions[i] * s;
                let n = mesh.normals[i].abs();
                mesh.uvs[i] = if n.x >= n.y && n.x >= n.z {
                    Vec2::new(p.z, -p.y)
                } else if n.y >= n.z {
                    Vec2::new(p.x, p.z)
                } else {
                    Vec2::new(p.x, -p.y)
                };
            }
        }
    }
    mesh.generate_tangents();
    mesh.revision = mesh.revision.next();
}

/// Apply 2D offset, scale, and rotation (around `(0.5, 0.5)`) to all UV coordinates.
pub fn transform_uvs(mesh: &mut RenderMesh, tf: UvTransform) {
    let rad = tf.rotation_deg.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    for uv in &mut mesh.uvs {
        let centered = (*uv - Vec2::splat(0.5)) * tf.scale;
        let rot = Vec2::new(
            centered.x * cos_r - centered.y * sin_r,
            centered.x * sin_r + centered.y * cos_r,
        );
        *uv = rot + Vec2::splat(0.5) + tf.offset;
    }
    mesh.generate_tangents();
    mesh.revision = mesh.revision.next();
}

/// Automatic dihedral-angle chart unwrapping + atlas packing into `[0, 1]^2`.
///
/// Partitions triangles into developable charts whose adjacent normals differ by at most
/// `angle_threshold_deg`, projects each chart onto its average normal plane, splits vertices
/// cleanly along chart seams, and packs all charts with configurable pixel padding.
/// shortcut: angle-cluster planar chart projection (no conformal LSCM distortion relaxation), upgrade to LSCM/ABF++ in Milestone II for organic character heads.
pub fn unwrap_angle_charts(
    mesh: &mut RenderMesh,
    angle_threshold_deg: f32,
    atlas_resolution: u32,
    padding_px: u32,
) -> AtlasPackReport {
    let tcount = mesh.triangle_count();
    if tcount == 0 {
        return AtlasPackReport {
            island_count: 0,
            atlas_resolution,
            padding_px,
            utilization: 0.0,
            estimated_texel_density: 0.0,
            overlapping_triangle_pairs: 0,
        };
    }

    let cos_thresh = angle_threshold_deg.clamp(1.0, 179.0).to_radians().cos();
    let tri_normals: Vec<Vec3> = (0..tcount)
        .map(|t| {
            let (a, b, c) = tri_pos(mesh, t);
            normalize_safe((b - a).cross(c - a), Vec3::Y)
        })
        .collect();

    // Build triangle adjacency over position-welded undirected edges so flat faces merge cleanly.
    let mut pos_keys: std::collections::HashMap<[i64; 3], u32> =
        std::collections::HashMap::with_capacity(mesh.positions.len());
    let vert_pid: Vec<u32> = mesh
        .positions
        .iter()
        .map(|p| {
            let k = [
                (p.x * 1e4).round() as i64,
                (p.y * 1e4).round() as i64,
                (p.z * 1e4).round() as i64,
            ];
            let next_id = pos_keys.len() as u32;
            *pos_keys.entry(k).or_insert(next_id)
        })
        .collect();

    let mut edge_to_tris: std::collections::HashMap<(u32, u32), Vec<usize>> =
        std::collections::HashMap::with_capacity(tcount * 2);
    for t in 0..tcount {
        let i0 = vert_pid[mesh.indices[t * 3] as usize];
        let i1 = vert_pid[mesh.indices[t * 3 + 1] as usize];
        let i2 = vert_pid[mesh.indices[t * 3 + 2] as usize];
        for (u, v) in [(i0, i1), (i1, i2), (i2, i0)] {
            let key = if u < v { (u, v) } else { (v, u) };
            edge_to_tris.entry(key).or_default().push(t);
        }
    }

    let mut chart_of_tri = vec![usize::MAX; tcount];
    let mut charts: Vec<(Vec<usize>, Vec3)> = Vec::new();
    let mut queue = VecDeque::new();

    for start in 0..tcount {
        if chart_of_tri[start] != usize::MAX {
            continue;
        }
        let cid = charts.len();
        let seed_n = tri_normals[start];
        let mut tris = Vec::new();
        let mut avg_n = Vec3::ZERO;
        chart_of_tri[start] = cid;
        queue.push_back(start);

        while let Some(t) = queue.pop_front() {
            tris.push(t);
            let (a, b, c) = tri_pos(mesh, t);
            avg_n += tri_normals[t] * triangle_area(a, b, c).max(1e-6);

            let i0 = vert_pid[mesh.indices[t * 3] as usize];
            let i1 = vert_pid[mesh.indices[t * 3 + 1] as usize];
            let i2 = vert_pid[mesh.indices[t * 3 + 2] as usize];
            for (u, v) in [(i0, i1), (i1, i2), (i2, i0)] {
                let key = if u < v { (u, v) } else { (v, u) };
                if let Some(neighbors) = edge_to_tris.get(&key) {
                    for &nt in neighbors {
                        if chart_of_tri[nt] == usize::MAX
                            && tri_normals[nt].dot(seed_n) >= cos_thresh
                            && tri_normals[nt].dot(tri_normals[t]) >= cos_thresh
                        {
                            chart_of_tri[nt] = cid;
                            queue.push_back(nt);
                        }
                    }
                }
            }
        }
        charts.push((tris, normalize_safe(avg_n, seed_n)));
    }

    // Split vertices per chart so seam vertices never stretch across packed islands.
    let mut new_positions = Vec::new();
    let mut new_normals = Vec::new();
    let mut new_uvs = Vec::new();
    let mut new_colors = Vec::new();
    let mut new_indices = vec![0u32; mesh.indices.len()];
    let mut chart_vert_ranges = Vec::with_capacity(charts.len());

    mesh.ensure_consistent_attributes();

    for (tris, avg_n) in &charts {
        let (u_ax, v_ax) = orthonormal_basis(*avg_n);
        let start_v = new_positions.len();
        let mut local_map: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for &t in tris {
            for k in 0..3 {
                let old_v = mesh.indices[t * 3 + k];
                let new_v = *local_map.entry(old_v).or_insert_with(|| {
                    let id = new_positions.len() as u32;
                    let p = mesh.positions[old_v as usize];
                    new_positions.push(p);
                    new_normals.push(mesh.normals[old_v as usize]);
                    new_uvs.push(Vec2::new(p.dot(u_ax), p.dot(v_ax)));
                    new_colors.push(mesh.colors[old_v as usize]);
                    id
                });
                new_indices[t * 3 + k] = new_v;
            }
        }
        chart_vert_ranges.push(start_v..new_positions.len());
    }

    mesh.positions = new_positions;
    mesh.normals = new_normals;
    mesh.uvs = new_uvs;
    mesh.colors = new_colors;
    mesh.indices = new_indices;
    mesh.tangents.clear();

    pack_uv_islands(mesh, &chart_vert_ranges, atlas_resolution, padding_px, true)
}

/// Pack existing UV islands (connected components in index space) into `[0, 1]^2` with padding.
pub fn pack_uv_atlas(
    mesh: &mut RenderMesh,
    atlas_resolution: u32,
    padding_px: u32,
    allow_rotate: bool,
) -> AtlasPackReport {
    let vcount = mesh.positions.len();
    if vcount == 0 || mesh.indices.len() < 3 {
        return AtlasPackReport {
            island_count: 0,
            atlas_resolution,
            padding_px,
            utilization: 0.0,
            estimated_texel_density: 0.0,
            overlapping_triangle_pairs: 0,
        };
    }
    // Extract connected components via union-find over vertex indices.
    let mut parent: Vec<usize> = (0..vcount).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for tri in mesh.indices.chunks_exact(3) {
        let a = find(&mut parent, tri[0] as usize);
        let b = find(&mut parent, tri[1] as usize);
        let c = find(&mut parent, tri[2] as usize);
        parent[b] = a;
        parent[c] = a;
    }
    let mut groups: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for v in 0..vcount {
        groups.entry(find(&mut parent, v)).or_default().push(v);
    }
    let islands: Vec<Vec<usize>> = groups.into_values().collect();
    pack_uv_vertex_groups(mesh, &islands, atlas_resolution, padding_px, allow_rotate)
}

fn pack_uv_islands(
    mesh: &mut RenderMesh,
    ranges: &[std::ops::Range<usize>],
    atlas_resolution: u32,
    padding_px: u32,
    allow_rotate: bool,
) -> AtlasPackReport {
    let groups: Vec<Vec<usize>> = ranges.iter().map(|r| r.clone().collect()).collect();
    pack_uv_vertex_groups(mesh, &groups, atlas_resolution, padding_px, allow_rotate)
}

fn pack_uv_vertex_groups(
    mesh: &mut RenderMesh,
    islands: &[Vec<usize>],
    atlas_resolution: u32,
    padding_px: u32,
    allow_rotate: bool,
) -> AtlasPackReport {
    let res = atlas_resolution.max(16) as f32;
    let pad = (padding_px as f32 / res).clamp(0.0, 0.05);

    struct IslandBox {
        idx: usize,
        min: Vec2,
        w: f32,
        h: f32,
        rotated: bool,
    }

    let mut boxes: Vec<IslandBox> = islands
        .iter()
        .enumerate()
        .map(|(idx, verts)| {
            let mut min = Vec2::splat(f32::INFINITY);
            let mut max = Vec2::splat(f32::NEG_INFINITY);
            for &vi in verts {
                let uv = mesh.uvs[vi];
                min = min.min(uv);
                max = max.max(uv);
            }
            let size = (max - min).max(Vec2::splat(1e-4));
            let (w, h, rotated) = if allow_rotate && size.y > size.x {
                (size.y, size.x, true)
            } else {
                (size.x, size.y, false)
            };
            IslandBox {
                idx,
                min,
                w,
                h,
                rotated,
            }
        })
        .collect();

    // Sort tallest first for tight shelf packing.
    boxes.sort_by(|a, b| b.h.total_cmp(&a.h).then_with(|| b.w.total_cmp(&a.w)));

    let total_area: f32 = boxes.iter().map(|b| b.w * b.h).sum();
    let max_dim = boxes.iter().map(|b| b.w.max(b.h)).fold(0.0_f32, f32::max);
    let mut atlas_side = (total_area * 1.35).sqrt().max(max_dim * 1.05).max(1e-4);

    // Grow atlas_side until shelf layout fits cleanly inside [0, 1]^2 with padding.
    let mut placements: Vec<(usize, Vec2, bool)> = Vec::with_capacity(boxes.len());
    for _ in 0..48 {
        placements.clear();
        let scale = (1.0 - pad * 2.0) / atlas_side;
        let mut cursor_x = pad;
        let mut cursor_y = pad;
        let mut shelf_h = 0.0_f32;
        let mut fits = true;

        for b in &boxes {
            let pw = b.w * scale;
            let ph = b.h * scale;
            if cursor_x + pw + pad > 1.0 {
                cursor_x = pad;
                cursor_y += shelf_h + pad;
                shelf_h = 0.0;
            }
            if cursor_x + pw + pad > 1.0 || cursor_y + ph + pad > 1.0 {
                fits = false;
                break;
            }
            placements.push((b.idx, Vec2::new(cursor_x, cursor_y), b.rotated));
            cursor_x += pw + pad;
            shelf_h = shelf_h.max(ph);
        }
        if fits {
            // Remap island UVs into packed positions.
            let mut uv_area_sum = 0.0_f32;
            for (b_i, &(island_idx, origin, rotated)) in placements.iter().enumerate() {
                let b = &boxes[b_i];
                uv_area_sum += (b.w * scale) * (b.h * scale);
                for &vi in &islands[island_idx] {
                    let rel = mesh.uvs[vi] - b.min;
                    let mapped = if rotated {
                        Vec2::new(rel.y, rel.x) * scale
                    } else {
                        rel * scale
                    };
                    mesh.uvs[vi] = (origin + mapped).clamp(Vec2::ZERO, Vec2::ONE);
                }
            }
            mesh.generate_tangents();
            mesh.revision = mesh.revision.next();

            let surface_area: f32 = (0..mesh.triangle_count())
                .map(|t| {
                    let (a, b, c) = tri_pos(mesh, t);
                    triangle_area(a, b, c)
                })
                .sum();
            let texel_density = if surface_area > 1e-6 {
                ((uv_area_sum * res * res) / surface_area).sqrt()
            } else {
                0.0
            };
            let overlaps = detect_uv_overlaps(mesh, 64);

            return AtlasPackReport {
                island_count: islands.len(),
                atlas_resolution,
                padding_px,
                utilization: uv_area_sum.clamp(0.0, 1.0),
                estimated_texel_density: texel_density,
                overlapping_triangle_pairs: overlaps,
            };
        }
        atlas_side *= 1.25;
    }

    AtlasPackReport {
        island_count: islands.len(),
        atlas_resolution,
        padding_px,
        utilization: 0.0,
        estimated_texel_density: 0.0,
        overlapping_triangle_pairs: 0,
    }
}

/// Detect UV-space overlapping triangle pairs using a 2D spatial grid (`O(T)` average)
/// with exact 2D segment-crossing and interior-point tests (excluding triangles sharing a vertex).
#[must_use]
pub fn detect_uv_overlaps(mesh: &RenderMesh, max_report: usize) -> usize {
    let tcount = mesh.triangle_count();
    if tcount < 2 || max_report == 0 || mesh.uvs.len() != mesh.positions.len() {
        return 0;
    }
    const GRID: usize = 64;
    let mut bbs: Vec<(Vec2, Vec2)> = Vec::with_capacity(tcount);
    let mut uv_min = Vec2::splat(f32::INFINITY);
    let mut uv_max = Vec2::splat(f32::NEG_INFINITY);

    for t in 0..tcount {
        let u0 = mesh.uvs[mesh.indices[t * 3] as usize];
        let u1 = mesh.uvs[mesh.indices[t * 3 + 1] as usize];
        let u2 = mesh.uvs[mesh.indices[t * 3 + 2] as usize];
        let lo = u0.min(u1).min(u2);
        let hi = u0.max(u1).max(u2);
        uv_min = uv_min.min(lo);
        uv_max = uv_max.max(hi);
        bbs.push((lo, hi));
    }
    let span = (uv_max - uv_min).max(Vec2::splat(1e-4));
    let mut cells: Vec<Vec<usize>> = vec![Vec::new(); GRID * GRID];

    for (t, &(lo, hi)) in bbs.iter().enumerate() {
        let x0 = (((lo.x - uv_min.x) / span.x * GRID as f32).floor() as isize)
            .clamp(0, GRID as isize - 1) as usize;
        let x1 = (((hi.x - uv_min.x) / span.x * GRID as f32).floor() as isize)
            .clamp(0, GRID as isize - 1) as usize;
        let y0 = (((lo.y - uv_min.y) / span.y * GRID as f32).floor() as isize)
            .clamp(0, GRID as isize - 1) as usize;
        let y1 = (((hi.y - uv_min.y) / span.y * GRID as f32).floor() as isize)
            .clamp(0, GRID as isize - 1) as usize;
        for gy in y0..=y1 {
            for gx in x0..=x1 {
                cells[gy * GRID + gx].push(t);
            }
        }
    }

    let mut seen_pairs: std::collections::HashSet<(usize, usize)> =
        std::collections::HashSet::new();
    let mut count = 0usize;

    'cells: for cell in &cells {
        if cell.len() < 2 {
            continue;
        }
        // Cap per-cell comparisons on degenerate UV piles where all UVs collapse to (0,0).
        let cap = cell.len().min(96);
        for a_idx in 0..cap {
            let i = cell[a_idx];
            let a0 = mesh.indices[i * 3];
            let a1 = mesh.indices[i * 3 + 1];
            let a2 = mesh.indices[i * 3 + 2];
            let (min_a, max_a) = bbs[i];
            let ua = [
                mesh.uvs[a0 as usize],
                mesh.uvs[a1 as usize],
                mesh.uvs[a2 as usize],
            ];
            for &j in &cell[(a_idx + 1)..cap] {
                let pair = if i < j { (i, j) } else { (j, i) };
                if !seen_pairs.insert(pair) {
                    continue;
                }
                let (min_b, max_b) = bbs[j];
                if max_a.x <= min_b.x + 1e-5
                    || min_a.x >= max_b.x - 1e-5
                    || max_a.y <= min_b.y + 1e-5
                    || min_a.y >= max_b.y - 1e-5
                {
                    continue;
                }
                let b0 = mesh.indices[j * 3];
                let b1 = mesh.indices[j * 3 + 1];
                let b2 = mesh.indices[j * 3 + 2];
                if a0 == b0
                    || a0 == b1
                    || a0 == b2
                    || a1 == b0
                    || a1 == b1
                    || a1 == b2
                    || a2 == b0
                    || a2 == b1
                    || a2 == b2
                {
                    continue;
                }
                let ub = [
                    mesh.uvs[b0 as usize],
                    mesh.uvs[b1 as usize],
                    mesh.uvs[b2 as usize],
                ];
                if triangles_overlap_2d(ua, ub) {
                    count += 1;
                    if count >= max_report {
                        break 'cells;
                    }
                }
            }
        }
    }
    count
}

fn triangles_overlap_2d(a: [Vec2; 3], b: [Vec2; 3]) -> bool {
    let ca = (a[0] + a[1] + a[2]) / 3.0;
    let cb = (b[0] + b[1] + b[2]) / 3.0;
    if point_in_tri_2d(ca, b[0], b[1], b[2]) || point_in_tri_2d(cb, a[0], a[1], a[2]) {
        return true;
    }
    for i in 0..3 {
        for j in 0..3 {
            if segments_strictly_intersect_2d(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]) {
                return true;
            }
        }
    }
    false
}

fn segments_strictly_intersect_2d(p1: Vec2, p2: Vec2, q1: Vec2, q2: Vec2) -> bool {
    let orient = |a: Vec2, b: Vec2, c: Vec2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let o1 = orient(p1, p2, q1);
    let o2 = orient(p1, p2, q2);
    let o3 = orient(q1, q2, p1);
    let o4 = orient(q1, q2, p2);
    const EPS: f32 = 1e-6;
    ((o1 > EPS && o2 < -EPS) || (o1 < -EPS && o2 > EPS))
        && ((o3 > EPS && o4 < -EPS) || (o3 < -EPS && o4 > EPS))
}

fn point_in_tri_2d(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let cross = |o: Vec2, u: Vec2, v: Vec2| (u.x - o.x) * (v.y - o.y) - (u.y - o.y) * (v.x - o.x);
    let d1 = cross(p, a, b);
    let d2 = cross(p, b, c);
    let d3 = cross(p, c, a);
    let has_neg = d1 < -1e-6 || d2 < -1e-6 || d3 < -1e-6;
    let has_pos = d1 > 1e-6 || d2 > 1e-6 || d3 > 1e-6;
    !(has_neg && has_pos)
}

#[inline]
fn tri_pos(mesh: &RenderMesh, t: usize) -> (Vec3, Vec3, Vec3) {
    (
        mesh.positions[mesh.indices[t * 3] as usize],
        mesh.positions[mesh.indices[t * 3 + 1] as usize],
        mesh.positions[mesh.indices[t * 3 + 2] as usize],
    )
}

/// Report produced by LSCM conformal UV unwrapping + MaxRects atlas packing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LscmUnwrapReport {
    pub chart_count: usize,
    pub mean_conformal_distortion: f32,
    pub max_conformal_distortion: f32,
    pub atlas: AtlasPackReport,
}

/// Unwrap `mesh` into charts using dihedral-angle segmentation, solve Least Squares Conformal Maps
/// (Lévy et al., 2002) per chart via Jacobi-preconditioned Conjugate Gradient, and pack charts
/// using MaxRects Best Short Side Fit (Jylänki, 2010).
pub fn unwrap_lscm_charts(
    mesh: &mut RenderMesh,
    angle_threshold_deg: f32,
    atlas_resolution: u32,
    padding_px: u32,
) -> LscmUnwrapReport {
    let tcount = mesh.indices.len() / 3;
    if tcount == 0 {
        return LscmUnwrapReport {
            chart_count: 0,
            mean_conformal_distortion: 1.0,
            max_conformal_distortion: 1.0,
            atlas: AtlasPackReport {
                island_count: 0,
                atlas_resolution,
                padding_px,
                utilization: 0.0,
                estimated_texel_density: 0.0,
                overlapping_triangle_pairs: 0,
            },
        };
    }

    let cos_thresh = angle_threshold_deg.to_radians().cos();
    let mut tri_normals = Vec::with_capacity(tcount);
    let mut edge_to_tris: std::collections::HashMap<(u32, u32), Vec<usize>> =
        std::collections::HashMap::with_capacity(tcount * 2);

    for t in 0..tcount {
        let (a, b, c) = tri_pos(mesh, t);
        tri_normals.push(normalize_safe((b - a).cross(c - a), Vec3::Y));
        let idx = [
            mesh.indices[t * 3],
            mesh.indices[t * 3 + 1],
            mesh.indices[t * 3 + 2],
        ];
        for (u, v) in [(idx[0], idx[1]), (idx[1], idx[2]), (idx[2], idx[0])] {
            let key = if u < v { (u, v) } else { (v, u) };
            edge_to_tris.entry(key).or_default().push(t);
        }
    }

    let mut chart_of_tri = vec![usize::MAX; tcount];
    let mut charts: Vec<Vec<usize>> = Vec::new();
    let mut queue = std::collections::VecDeque::new();

    for start in 0..tcount {
        if chart_of_tri[start] != usize::MAX {
            continue;
        }
        let cid = charts.len();
        chart_of_tri[start] = cid;
        queue.push_back(start);
        let seed_n = tri_normals[start];
        let mut tris = Vec::new();
        while let Some(t) = queue.pop_front() {
            tris.push(t);
            let idx = [
                mesh.indices[t * 3],
                mesh.indices[t * 3 + 1],
                mesh.indices[t * 3 + 2],
            ];
            for (u, v) in [(idx[0], idx[1]), (idx[1], idx[2]), (idx[2], idx[0])] {
                let key = if u < v { (u, v) } else { (v, u) };
                if let Some(neighbors) = edge_to_tris.get(&key) {
                    for &nt in neighbors {
                        if chart_of_tri[nt] == usize::MAX
                            && tri_normals[nt].dot(seed_n) >= cos_thresh
                            && tri_normals[nt].dot(tri_normals[t]) >= cos_thresh
                        {
                            chart_of_tri[nt] = cid;
                            queue.push_back(nt);
                        }
                    }
                }
            }
        }
        charts.push(tris);
    }

    mesh.ensure_consistent_attributes();

    let mut new_positions = Vec::new();
    let mut new_normals = Vec::new();
    let mut new_uvs = Vec::new();
    let mut new_colors = Vec::new();
    let mut new_indices = vec![0u32; mesh.indices.len()];
    let mut chart_vert_ranges = Vec::with_capacity(charts.len());

    let mut distortion_sum = 0.0_f64;
    let mut distortion_cnt = 0usize;
    let mut max_distortion = 1.0_f32;

    for tris in &charts {
        let start_v = new_positions.len();
        let mut local_map: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        let mut local_positions: Vec<Vec3> = Vec::new();
        let mut local_tris: Vec<[usize; 3]> = Vec::with_capacity(tris.len());

        for &t in tris {
            let mut ltri = [0usize; 3];
            for k in 0..3 {
                let old_v = mesh.indices[t * 3 + k];
                let lv = *local_map.entry(old_v).or_insert_with(|| {
                    let lid = local_positions.len();
                    let p = mesh.positions[old_v as usize];
                    local_positions.push(p);
                    new_positions.push(p);
                    new_normals.push(mesh.normals[old_v as usize]);
                    new_uvs.push(Vec2::ZERO);
                    new_colors.push(mesh.colors[old_v as usize]);
                    lid
                });
                ltri[k] = lv;
                new_indices[t * 3 + k] = (start_v + lv) as u32;
            }
            local_tris.push(ltri);
        }

        let solved_uvs = solve_chart_lscm(&local_positions, &local_tris);
        for (lv, uv) in solved_uvs.iter().enumerate() {
            new_uvs[start_v + lv] = *uv;
        }
        for &[i0, i1, i2] in &local_tris {
            if let Some(d) = triangle_conformal_distortion(
                local_positions[i0],
                local_positions[i1],
                local_positions[i2],
                solved_uvs[i0],
                solved_uvs[i1],
                solved_uvs[i2],
            ) {
                distortion_sum += f64::from(d);
                distortion_cnt += 1;
                max_distortion = max_distortion.max(d);
            }
        }
        chart_vert_ranges.push(start_v..new_positions.len());
    }

    mesh.positions = new_positions;
    mesh.normals = new_normals;
    mesh.uvs = new_uvs;
    mesh.colors = new_colors;
    mesh.indices = new_indices;
    mesh.tangents.clear();

    let islands: Vec<Vec<usize>> = chart_vert_ranges.into_iter().map(|r| r.collect()).collect();
    let atlas = pack_uv_islands_maxrects(mesh, &islands, atlas_resolution, padding_px, true);
    let mean_dist = if distortion_cnt > 0 {
        (distortion_sum / distortion_cnt as f64) as f32
    } else {
        1.0
    };

    LscmUnwrapReport {
        chart_count: charts.len(),
        mean_conformal_distortion: mean_dist,
        max_conformal_distortion: max_distortion,
        atlas,
    }
}

/// Solve Least Squares Conformal Maps for a single chart with automatic 2-vertex diameter pinning.
fn solve_chart_lscm(positions: &[Vec3], tris: &[[usize; 3]]) -> Vec<Vec2> {
    let n = positions.len();
    if n <= 2 || tris.is_empty() {
        return vec![Vec2::ZERO; n];
    }

    // Pick two well-separated pin vertices (approximate chart diameter via 2-pass farthest point).
    let p0 = positions[0];
    let mut pin_a = 0usize;
    let mut best_d = -1.0_f32;
    for (i, &p) in positions.iter().enumerate() {
        let d = (p - p0).length_squared();
        if d > best_d {
            best_d = d;
            pin_a = i;
        }
    }
    let pa = positions[pin_a];
    let mut pin_b = (pin_a + 1) % n;
    best_d = -1.0;
    for (i, &p) in positions.iter().enumerate() {
        if i == pin_a {
            continue;
        }
        let d = (p - pa).length_squared();
        if d > best_d {
            best_d = d;
            pin_b = i;
        }
    }
    let pin_dist = (positions[pin_b] - positions[pin_a]).length().max(1e-4) as f64;

    // Map free vertices to compact indices 0..(n-2).
    let mut free_idx = vec![usize::MAX; n];
    let mut free_count = 0usize;
    for i in 0..n {
        if i != pin_a && i != pin_b {
            free_idx[i] = free_count;
            free_count += 1;
        }
    }
    let dof = free_count * 2;
    if dof == 0 {
        let mut out = vec![Vec2::ZERO; n];
        out[pin_b] = Vec2::new(pin_dist as f32, 0.0);
        return out;
    }

    // Build per-triangle LSCM rows: each triangle contributes 2 linear equations in (u, v).
    // Store sparse rows as small arrays of (var_index, coeff) + rhs.
    let mut rows: Vec<(Vec<(usize, f64)>, f64)> = Vec::with_capacity(tris.len() * 2);
    let pinned_uv = |v: usize| -> Option<(f64, f64)> {
        if v == pin_a {
            Some((0.0, 0.0))
        } else if v == pin_b {
            Some((pin_dist, 0.0))
        } else {
            None
        }
    };

    for &[i0, i1, i2] in tris {
        let p0 = positions[i0].as_dvec3();
        let p1 = positions[i1].as_dvec3();
        let p2 = positions[i2].as_dvec3();
        let e1 = p1 - p0;
        let e1_len = e1.length();
        if e1_len < 1e-10 {
            continue;
        }
        let x_ax = e1 / e1_len;
        let e2 = p2 - p0;
        let n_vec = x_ax.cross(e2);
        let area2 = n_vec.length();
        if area2 < 1e-10 {
            continue;
        }
        let y_ax = (n_vec / area2).cross(x_ax);

        let x0 = 0.0_f64;
        let y0 = 0.0_f64;
        let x1 = e1_len;
        let y1 = 0.0_f64;
        let x2 = e2.dot(x_ax);
        let y2 = e2.dot(y_ax);

        let inv_sqrt_a = 1.0 / (x1 * y2.abs()).max(1e-12).sqrt();
        let dx = [
            (x2 - x1) * inv_sqrt_a,
            (x0 - x2) * inv_sqrt_a,
            (x1 - x0) * inv_sqrt_a,
        ];
        let dy = [
            (y2 - y1) * inv_sqrt_a,
            (y0 - y2) * inv_sqrt_a,
            (y1 - y0) * inv_sqrt_a,
        ];
        let vids = [i0, i1, i2];

        // Row 1 (Real): sum_k (dx[k]*u_k - dy[k]*v_k) = 0
        // Row 2 (Imag): sum_k (dy[k]*u_k + dx[k]*v_k) = 0
        let mut r1 = Vec::with_capacity(6);
        let mut rhs1 = 0.0_f64;
        let mut r2 = Vec::with_capacity(6);
        let mut rhs2 = 0.0_f64;
        for k in 0..3 {
            let v = vids[k];
            if let Some((pu, pv)) = pinned_uv(v) {
                rhs1 -= dx[k] * pu - dy[k] * pv;
                rhs2 -= dy[k] * pu + dx[k] * pv;
            } else {
                let fi = free_idx[v];
                r1.push((fi * 2, dx[k]));
                r1.push((fi * 2 + 1, -dy[k]));
                r2.push((fi * 2, dy[k]));
                r2.push((fi * 2 + 1, dx[k]));
            }
        }
        rows.push((r1, rhs1));
        rows.push((r2, rhs2));
    }

    // Compute b = M^T * rhs and diagonal preconditioner diag(M^T M) + 1e-8.
    let mut b = vec![0.0_f64; dof];
    let mut diag = vec![1e-8_f64; dof];
    for (row, rhs) in &rows {
        for &(col, val) in row {
            b[col] += val * *rhs;
            diag[col] += val * val;
        }
    }

    // Matrix-free matvec: y = (M^T M + 1e-8 I) * x
    let matvec = |x: &[f64], y: &mut [f64]| {
        y.fill(0.0);
        for (row, _) in &rows {
            let mut dot = 0.0_f64;
            for &(col, val) in row {
                dot += val * x[col];
            }
            for &(col, val) in row {
                y[col] += val * dot;
            }
        }
        for i in 0..dof {
            y[i] += 1e-8 * x[i];
        }
    };

    // Jacobi-preconditioned Conjugate Gradient.
    let mut x = vec![0.0_f64; dof];
    let mut r = b;
    let mut z: Vec<f64> = (0..dof).map(|i| r[i] / diag[i]).collect();
    let mut p = z.clone();
    let mut ap = vec![0.0_f64; dof];
    let mut rz: f64 = r.iter().zip(z.iter()).map(|(a, b)| a * b).sum();
    let max_iters = (dof * 2).clamp(32, 250);

    for _ in 0..max_iters {
        if rz.abs() < 1e-18 {
            break;
        }
        matvec(&p, &mut ap);
        let pap: f64 = p.iter().zip(ap.iter()).map(|(a, b)| a * b).sum();
        if pap.abs() < 1e-24 {
            break;
        }
        let alpha = rz / pap;
        let mut r_norm_sq = 0.0_f64;
        for i in 0..dof {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
            r_norm_sq += r[i] * r[i];
        }
        if r_norm_sq < 1e-14 {
            break;
        }
        let mut rz_new = 0.0_f64;
        for i in 0..dof {
            z[i] = r[i] / diag[i];
            rz_new += r[i] * z[i];
        }
        let beta = rz_new / rz;
        for i in 0..dof {
            p[i] = z[i] + beta * p[i];
        }
        rz = rz_new;
    }

    let mut out = vec![Vec2::ZERO; n];
    for i in 0..n {
        if i == pin_a {
            out[i] = Vec2::ZERO;
        } else if i == pin_b {
            out[i] = Vec2::new(pin_dist as f32, 0.0);
        } else {
            let fi = free_idx[i];
            let u = x[fi * 2] as f32;
            let v = x[fi * 2 + 1] as f32;
            out[i] = if u.is_finite() && v.is_finite() {
                Vec2::new(u, v)
            } else {
                Vec2::ZERO
            };
        }
    }
    out
}

/// Ratio of largest to smallest singular value of the 2D-to-UV Jacobian (>= 1.0; 1.0 = conformal).
fn triangle_conformal_distortion(
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    uv0: Vec2,
    uv1: Vec2,
    uv2: Vec2,
) -> Option<f32> {
    let e1 = p1 - p0;
    let l1 = e1.length();
    if l1 < 1e-6 {
        return None;
    }
    let x_ax = e1 / l1;
    let e2 = p2 - p0;
    let n = x_ax.cross(e2);
    let area2 = n.length();
    if area2 < 1e-6 {
        return None;
    }
    let y_ax = (n / area2).cross(x_ax);
    let x2 = e2.dot(x_ax);
    let y2 = e2.dot(y_ax);
    if y2.abs() < 1e-6 {
        return None;
    }

    let du1 = uv1 - uv0;
    let du2 = uv2 - uv0;
    // Jacobian columns J = [j_x, j_y] where j_x = du1 / l1, j_y = (du2 - x2 * j_x) / y2.
    let jx = du1 / l1;
    let jy = (du2 - jx * x2) / y2;
    let a = jx.length_squared();
    let b = jx.dot(jy);
    let c = jy.length_squared();
    let trace = a + c;
    let disc = ((a - c) * (a - c) + 4.0 * b * b).max(0.0).sqrt();
    let s_max = ((trace + disc) * 0.5).max(0.0).sqrt();
    let s_min = ((trace - disc) * 0.5).max(0.0).sqrt();
    if s_min < 1e-5 {
        return Some(10.0);
    }
    Some((s_max / s_min).clamp(1.0, 100.0))
}

/// Pack UV islands into `[0, 1]^2` using MaxRects Best Short Side Fit (BSSF) with optional 90° rotation.
pub fn pack_uv_islands_maxrects(
    mesh: &mut RenderMesh,
    islands: &[Vec<usize>],
    atlas_resolution: u32,
    padding_px: u32,
    allow_rotate: bool,
) -> AtlasPackReport {
    if islands.is_empty() {
        return AtlasPackReport {
            island_count: 0,
            atlas_resolution,
            padding_px,
            utilization: 0.0,
            estimated_texel_density: 0.0,
            overlapping_triangle_pairs: 0,
        };
    }

    #[derive(Clone, Copy)]
    struct Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    }

    struct IslandBox {
        verts: Vec<usize>,
        min: Vec2,
        size: Vec2,
    }

    let mut boxes: Vec<IslandBox> = islands
        .iter()
        .filter(|vs| !vs.is_empty())
        .map(|vs| {
            let mut min = Vec2::splat(f32::INFINITY);
            let mut max = Vec2::splat(f32::NEG_INFINITY);
            for &v in vs {
                let uv = mesh.uvs[v];
                min = min.min(uv);
                max = max.max(uv);
            }
            let size = (max - min).max(Vec2::splat(1e-4));
            IslandBox {
                verts: vs.clone(),
                min,
                size,
            }
        })
        .collect();

    // Sort descending by max dimension for better MaxRects packing density.
    boxes.sort_by(|a, b| {
        b.size
            .max_element()
            .total_cmp(&a.size.max_element())
            .then_with(|| (b.size.x * b.size.y).total_cmp(&(a.size.x * a.size.y)))
    });

    let total_area: f32 = boxes.iter().map(|b| b.size.x * b.size.y).sum();
    let max_dim = boxes
        .iter()
        .map(|b| b.size.max_element())
        .fold(1e-3_f32, f32::max);
    let pad_ratio = (padding_px as f32 / atlas_resolution.max(64) as f32).clamp(0.001, 0.04);

    // Try packing into a square bin of side `bin_size`, growing by 1.15x if any island doesn't fit.
    let mut bin_size = (total_area.sqrt() * 1.18).max(max_dim * 1.05);
    let placements: Vec<(f32, f32, bool)> = loop {
        let pad = bin_size * pad_ratio;
        let mut free_rects = vec![Rect {
            x: 0.0,
            y: 0.0,
            w: bin_size,
            h: bin_size,
        }];
        let mut placed = Vec::with_capacity(boxes.len());
        let mut all_ok = true;

        for b in &boxes {
            let w0 = b.size.x + pad;
            let h0 = b.size.y + pad;
            let mut best_rect: Option<Rect> = None;
            let mut best_short = f32::INFINITY;
            let mut best_long = f32::INFINITY;
            let mut best_rot = false;

            for fr in &free_rects {
                if w0 <= fr.w + 1e-6 && h0 <= fr.h + 1e-6 {
                    let s = (fr.w - w0).min(fr.h - h0);
                    let l = (fr.w - w0).max(fr.h - h0);
                    if s < best_short || ((s - best_short).abs() < 1e-6 && l < best_long) {
                        best_short = s;
                        best_long = l;
                        best_rect = Some(Rect {
                            x: fr.x,
                            y: fr.y,
                            w: w0,
                            h: h0,
                        });
                        best_rot = false;
                    }
                }
                if allow_rotate && h0 <= fr.w + 1e-6 && w0 <= fr.h + 1e-6 {
                    let s = (fr.w - h0).min(fr.h - w0);
                    let l = (fr.w - h0).max(fr.h - w0);
                    if s < best_short || ((s - best_short).abs() < 1e-6 && l < best_long) {
                        best_short = s;
                        best_long = l;
                        best_rect = Some(Rect {
                            x: fr.x,
                            y: fr.y,
                            w: h0,
                            h: w0,
                        });
                        best_rot = true;
                    }
                }
            }

            let Some(used) = best_rect else {
                all_ok = false;
                break;
            };
            placed.push((used.x + pad * 0.5, used.y + pad * 0.5, best_rot));

            // Split intersecting free rectangles.
            let mut next_free = Vec::with_capacity(free_rects.len() + 4);
            for fr in &free_rects {
                if used.x >= fr.x + fr.w - 1e-6
                    || used.x + used.w <= fr.x + 1e-6
                    || used.y >= fr.y + fr.h - 1e-6
                    || used.y + used.h <= fr.y + 1e-6
                {
                    next_free.push(*fr);
                    continue;
                }
                if used.x > fr.x + 1e-6 {
                    next_free.push(Rect {
                        x: fr.x,
                        y: fr.y,
                        w: used.x - fr.x,
                        h: fr.h,
                    });
                }
                if used.x + used.w < fr.x + fr.w - 1e-6 {
                    next_free.push(Rect {
                        x: used.x + used.w,
                        y: fr.y,
                        w: (fr.x + fr.w) - (used.x + used.w),
                        h: fr.h,
                    });
                }
                if used.y > fr.y + 1e-6 {
                    next_free.push(Rect {
                        x: fr.x,
                        y: fr.y,
                        w: fr.w,
                        h: used.y - fr.y,
                    });
                }
                if used.y + used.h < fr.y + fr.h - 1e-6 {
                    next_free.push(Rect {
                        x: fr.x,
                        y: used.y + used.h,
                        w: fr.w,
                        h: (fr.y + fr.h) - (used.y + used.h),
                    });
                }
            }
            // Prune contained free rectangles (cap at 512 to keep worst-case fast).
            free_rects.clear();
            for i in 0..next_free.len().min(512) {
                let a = next_free[i];
                let contained = next_free.iter().enumerate().any(|(j, b)| {
                    i != j
                        && a.x >= b.x - 1e-6
                        && a.y >= b.y - 1e-6
                        && a.x + a.w <= b.x + b.w + 1e-6
                        && a.y + a.h <= b.y + b.h + 1e-6
                });
                if !contained {
                    free_rects.push(a);
                }
            }
        }

        if all_ok {
            break placed;
        }
        bin_size *= 1.15;
    };

    let inv_bin = 1.0 / bin_size.max(1e-5);
    let mut used_area = 0.0_f32;
    for (b, &(px, py, rot)) in boxes.iter().zip(placements.iter()) {
        used_area += b.size.x * b.size.y * inv_bin * inv_bin;
        for &v in &b.verts {
            let rel = mesh.uvs[v] - b.min;
            let placed = if rot {
                Vec2::new(px + rel.y, py + rel.x)
            } else {
                Vec2::new(px + rel.x, py + rel.y)
            };
            mesh.uvs[v] = (placed * inv_bin).clamp(Vec2::ZERO, Vec2::ONE);
        }
    }

    let stats = mesh.compute_stats();
    let texel_density = if stats.surface_area > 1e-6 {
        ((used_area.clamp(0.0, 1.0) * (atlas_resolution as f32).powi(2)) / stats.surface_area)
            .sqrt()
    } else {
        0.0
    };

    AtlasPackReport {
        island_count: boxes.len(),
        atlas_resolution,
        padding_px,
        utilization: used_area.clamp(0.0, 1.0),
        estimated_texel_density: texel_density,
        overlapping_triangle_pairs: detect_uv_overlaps(mesh, 64),
    }
}
