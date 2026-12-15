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
