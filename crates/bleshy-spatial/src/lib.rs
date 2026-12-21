//! Binned SAH Bounding Volume Hierarchy (BVH) and spatial queries for triangle meshes:
//! ray-mesh intersection, closest-point, k-nearest/radius, AABB region, broad-phase
//! self-intersection detection, and area-weighted surface sampling.

#![forbid(unsafe_code)]

use bleshy_math::{Aabb, Ray, Vec3, closest_point_on_triangle, triangle_area, triangle_normal};
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::collections::BinaryHeap;

/// Ray-mesh intersection result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BvhRayHit {
    pub t: f32,
    pub point: Vec3,
    pub normal: Vec3,
    pub barycentric: Vec3,
    pub tri_index: usize,
    pub front_facing: bool,
}

/// Closest-point query result on a triangle mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClosestPointHit {
    pub point: Vec3,
    pub distance_sq: f32,
    pub barycentric: Vec3,
    pub tri_index: usize,
}

/// Sampled point on a mesh surface.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SurfaceSample {
    pub position: Vec3,
    pub normal: Vec3,
    pub barycentric: Vec3,
    pub tri_index: usize,
}

#[derive(Debug, Clone, Copy)]
struct BvhNode {
    bounds: Aabb,
    /// If `count > 0`, leaf starting at `left_or_first`; else internal with left child = `left_or_first`, right = `left_or_first + 1`.
    left_or_first: u32,
    count: u32,
}

/// Cache-friendly flat binned-SAH BVH over indexed triangles.
#[derive(Debug, Clone)]
pub struct MeshBvh {
    nodes: Vec<BvhNode>,
    tri_order: Vec<u32>,
    positions: Vec<Vec3>,
    indices: Vec<u32>,
}

impl MeshBvh {
    /// Build a binned-SAH BVH from vertex positions and triangle index triples.
    #[must_use]
    pub fn build(positions: &[Vec3], indices: &[u32]) -> Self {
        let tri_count = indices.len() / 3;
        let mut tri_order: Vec<u32> = (0..tri_count as u32).collect();
        let mut tri_aabbs = Vec::with_capacity(tri_count);
        let mut tri_centroids = Vec::with_capacity(tri_count);

        for t in 0..tri_count {
            let (a, b, c) = tri_verts(positions, indices, t);
            let mut bb = Aabb::EMPTY;
            bb.expand_point(a);
            bb.expand_point(b);
            bb.expand_point(c);
            tri_aabbs.push(bb);
            tri_centroids.push((a + b + c) / 3.0);
        }

        let mut nodes = Vec::with_capacity(tri_count.saturating_mul(2).max(1));
        if tri_count > 0 {
            nodes.push(BvhNode {
                bounds: Aabb::EMPTY,
                left_or_first: 0,
                count: tri_count as u32,
            });
            subdivide(0, &mut nodes, &mut tri_order, &tri_aabbs, &tri_centroids);
        }

        Self {
            nodes,
            tri_order,
            positions: positions.to_vec(),
            indices: indices.to_vec(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use]
    pub fn bounds(&self) -> Aabb {
        self.nodes.first().map_or(Aabb::EMPTY, |n| n.bounds)
    }

    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.tri_order.len()
    }

    #[must_use]
    pub fn memory_bytes(&self) -> usize {
        self.nodes.len() * std::mem::size_of::<BvhNode>()
            + self.tri_order.len() * 4
            + self.positions.len() * 12
            + self.indices.len() * 4
    }

    /// Nearest ray-mesh intersection within `[t_min, t_max]`.
    #[must_use]
    pub fn ray_intersect(
        &self,
        ray: &Ray,
        t_min: f32,
        mut t_max: f32,
        cull_backface: bool,
    ) -> Option<BvhRayHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<BvhRayHit> = None;
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        stack[sp] = 0;
        sp += 1;

        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if node.bounds.intersect_ray(ray, t_min, t_max).is_none() {
                continue;
            }
            if node.count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.count as usize;
                for &tri_idx in &self.tri_order[start..end] {
                    let ti = tri_idx as usize;
                    let (a, b, c) = tri_verts(&self.positions, &self.indices, ti);
                    if let Some(hit) = ray.intersect_triangle(a, b, c, t_min, t_max, cull_backface)
                    {
                        t_max = hit.t;
                        best = Some(BvhRayHit {
                            t: hit.t,
                            point: hit.point,
                            normal: triangle_normal(a, b, c),
                            barycentric: hit.barycentric,
                            tri_index: ti,
                            front_facing: hit.front_facing,
                        });
                    }
                }
            } else {
                let left = node.left_or_first;
                let right = left + 1;
                let hit_l = self.nodes[left as usize]
                    .bounds
                    .intersect_ray(ray, t_min, t_max);
                let hit_r = self.nodes[right as usize]
                    .bounds
                    .intersect_ray(ray, t_min, t_max);
                match (hit_l, hit_r) {
                    (Some((tl, _)), Some((tr, _))) => {
                        // Push farther child first so nearer child pops first.
                        let (first, second) = if tl < tr {
                            (left, right)
                        } else {
                            (right, left)
                        };
                        if sp + 2 <= stack.len() {
                            stack[sp] = second;
                            stack[sp + 1] = first;
                            sp += 2;
                        }
                    }
                    (Some(_), None) if sp < stack.len() => {
                        stack[sp] = left;
                        sp += 1;
                    }
                    (None, Some(_)) if sp < stack.len() => {
                        stack[sp] = right;
                        sp += 1;
                    }
                    _ => {}
                }
            }
        }
        best
    }

    /// Fast boolean occlusion test (exits on first hit within `[t_min, t_max]`).
    #[must_use]
    pub fn ray_occluded(&self, ray: &Ray, t_min: f32, t_max: f32) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if node.bounds.intersect_ray(ray, t_min, t_max).is_none() {
                continue;
            }
            if node.count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.count as usize;
                for &tri_idx in &self.tri_order[start..end] {
                    let (a, b, c) = tri_verts(&self.positions, &self.indices, tri_idx as usize);
                    if ray
                        .intersect_triangle(a, b, c, t_min, t_max, false)
                        .is_some()
                    {
                        return true;
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.left_or_first;
                stack[sp + 1] = node.left_or_first + 1;
                sp += 2;
            }
        }
        false
    }

    /// Closest point on the mesh surface to query point `p`.
    #[must_use]
    pub fn closest_point(&self, p: Vec3) -> Option<ClosestPointHit> {
        if self.nodes.is_empty() {
            return None;
        }
        #[derive(Clone, Copy)]
        struct Entry {
            dist_sq: f32,
            node_idx: u32,
        }
        impl PartialEq for Entry {
            fn eq(&self, other: &Self) -> bool {
                self.dist_sq == other.dist_sq
            }
        }
        impl Eq for Entry {}
        impl PartialOrd for Entry {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for Entry {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                other.dist_sq.total_cmp(&self.dist_sq)
            }
        }

        let mut heap = BinaryHeap::new();
        heap.push(Entry {
            dist_sq: self.nodes[0].bounds.distance_squared_to_point(p),
            node_idx: 0,
        });
        let mut best_sq = f32::INFINITY;
        let mut best: Option<ClosestPointHit> = None;

        while let Some(entry) = heap.pop() {
            if entry.dist_sq > best_sq {
                break;
            }
            let node = &self.nodes[entry.node_idx as usize];
            if node.count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.count as usize;
                for &tri_idx in &self.tri_order[start..end] {
                    let ti = tri_idx as usize;
                    let (a, b, c) = tri_verts(&self.positions, &self.indices, ti);
                    let (cp, bary) = closest_point_on_triangle(p, a, b, c);
                    let d2 = (cp - p).length_squared();
                    if d2 < best_sq {
                        best_sq = d2;
                        best = Some(ClosestPointHit {
                            point: cp,
                            distance_sq: d2,
                            barycentric: bary,
                            tri_index: ti,
                        });
                    }
                }
            } else {
                for child in [node.left_or_first, node.left_or_first + 1] {
                    let d2 = self.nodes[child as usize]
                        .bounds
                        .distance_squared_to_point(p);
                    if d2 <= best_sq {
                        heap.push(Entry {
                            dist_sq: d2,
                            node_idx: child,
                        });
                    }
                }
            }
        }
        best
    }

    /// Return triangle indices whose AABBs overlap `region`.
    #[must_use]
    pub fn query_aabb(&self, region: &Aabb) -> Vec<usize> {
        let mut out = Vec::new();
        if self.nodes.is_empty() || region.is_empty() {
            return out;
        }
        let mut stack = vec![0u32];
        while let Some(idx) = stack.pop() {
            let node = &self.nodes[idx as usize];
            if !node.bounds.intersects_aabb(region) {
                continue;
            }
            if node.count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.count as usize;
                for &ti in &self.tri_order[start..end] {
                    let t = ti as usize;
                    let (a, b, c) = tri_verts(&self.positions, &self.indices, t);
                    let mut bb = Aabb::EMPTY;
                    bb.expand_point(a);
                    bb.expand_point(b);
                    bb.expand_point(c);
                    if bb.intersects_aabb(region) {
                        out.push(t);
                    }
                }
            } else {
                stack.push(node.left_or_first);
                stack.push(node.left_or_first + 1);
            }
        }
        out
    }

    /// Return up to `k` nearest triangles to point `p` sorted by ascending squared distance.
    #[must_use]
    pub fn k_nearest(&self, p: Vec3, k: usize, max_radius: f32) -> Vec<ClosestPointHit> {
        if k == 0 || self.nodes.is_empty() {
            return Vec::new();
        }
        let region = Aabb::new(p - Vec3::splat(max_radius), p + Vec3::splat(max_radius));
        let max_sq = max_radius * max_radius;
        let mut hits: Vec<ClosestPointHit> = self
            .query_aabb(&region)
            .into_iter()
            .filter_map(|ti| {
                let (a, b, c) = tri_verts(&self.positions, &self.indices, ti);
                let (cp, bary) = closest_point_on_triangle(p, a, b, c);
                let d2 = (cp - p).length_squared();
                (d2 <= max_sq).then_some(ClosestPointHit {
                    point: cp,
                    distance_sq: d2,
                    barycentric: bary,
                    tri_index: ti,
                })
            })
            .collect();
        hits.sort_by(|a, b| a.distance_sq.total_cmp(&b.distance_sq));
        hits.truncate(k);
        hits
    }

    /// Detect non-adjacent self-intersecting triangle pairs up to `max_pairs`.
    #[must_use]
    pub fn detect_self_intersections(&self, max_pairs: usize) -> Vec<(usize, usize)> {
        let mut pairs = Vec::new();
        if self.nodes.is_empty() || max_pairs == 0 {
            return pairs;
        }
        let tri_count = self.tri_order.len();
        for t in 0..tri_count {
            if pairs.len() >= max_pairs {
                break;
            }
            let (a0, a1, a2) = tri_verts(&self.positions, &self.indices, t);
            let i0 = self.indices[t * 3];
            let i1 = self.indices[t * 3 + 1];
            let i2 = self.indices[t * 3 + 2];
            let mut bb = Aabb::EMPTY;
            bb.expand_point(a0);
            bb.expand_point(a1);
            bb.expand_point(a2);
            for other in self.query_aabb(&bb) {
                if other <= t {
                    continue;
                }
                let j0 = self.indices[other * 3];
                let j1 = self.indices[other * 3 + 1];
                let j2 = self.indices[other * 3 + 2];
                // Skip triangles sharing any vertex index or coincident vertex position.
                if i0 == j0
                    || i0 == j1
                    || i0 == j2
                    || i1 == j0
                    || i1 == j1
                    || i1 == j2
                    || i2 == j0
                    || i2 == j1
                    || i2 == j2
                {
                    continue;
                }
                let (b0, b1, b2) = tri_verts(&self.positions, &self.indices, other);
                if triangles_strictly_intersect(a0, a1, a2, b0, b1, b2) {
                    pairs.push((t, other));
                    if pairs.len() >= max_pairs {
                        break;
                    }
                }
            }
        }
        pairs
    }

    /// Return `true` if any triangle in `self` strictly crosses any triangle in
    /// `(other_positions, other_indices)` or if a sample point of `other` lies strictly inside `self`.
    /// Touching-only coplanar faces and grazing vertices return `false`.
    #[must_use]
    pub fn intersects_mesh(&self, other_positions: &[Vec3], other_indices: &[u32]) -> bool {
        if self.nodes.is_empty() || other_positions.is_empty() || other_indices.len() < 3 {
            return false;
        }
        let self_bb = self.bounds();
        let other_bb = Aabb::from_points(other_positions.iter().copied());
        if !self_bb.intersects_aabb(&other_bb) {
            return false;
        }
        let other_tris = other_indices.len() / 3;
        let eps = 1e-4_f32;
        let inner_min = self_bb.min + Vec3::splat(eps);
        let inner_max = self_bb.max - Vec3::splat(eps);
        let mut interior_probes: Vec<Vec3> = Vec::new();
        for t in 0..other_tris {
            let (Some(&b0), Some(&b1), Some(&b2)) = (
                other_positions.get(other_indices[t * 3] as usize),
                other_positions.get(other_indices[t * 3 + 1] as usize),
                other_positions.get(other_indices[t * 3 + 2] as usize),
            ) else {
                continue;
            };
            let centroid = (b0 + b1 + b2) * (1.0 / 3.0);
            if interior_probes.len() < 64
                && centroid.x > inner_min.x
                && centroid.x < inner_max.x
                && centroid.y > inner_min.y
                && centroid.y < inner_max.y
                && centroid.z > inner_min.z
                && centroid.z < inner_max.z
            {
                interior_probes.push(centroid);
            }
            let mut tb = Aabb::EMPTY;
            tb.expand_point(b0);
            tb.expand_point(b1);
            tb.expand_point(b2);
            if !self_bb.intersects_aabb(&tb) {
                continue;
            }
            for cand in self.query_aabb(&tb) {
                let (a0, a1, a2) = tri_verts(&self.positions, &self.indices, cand);
                if triangles_strictly_intersect(a0, a1, a2, b0, b1, b2) {
                    return true;
                }
            }
        }
        // Check interior penetration / full containment using actual surface centroids of `other`
        // that lie strictly inside `self`'s bounding box (never `other`'s AABB center, which can
        // fall in empty air for concave meshes, and never boundary-coplanar flush faces).
        interior_probes
            .into_iter()
            .any(|probe| self.contains_point_parity(probe))
    }

    /// Odd-even ray-crossing test for whether `point` lies strictly inside a closed mesh.
    #[must_use]
    pub fn contains_point_parity(&self, point: Vec3) -> bool {
        if self.nodes.is_empty() || !self.bounds().contains_point(point) {
            return false;
        }
        let dir = Vec3::new(0.577_350_3, 0.713_124_1, 0.397_782_2).normalize();
        let ray = Ray::new(point, dir);
        let mut hit_ts: Vec<f32> = Vec::new();
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if node.bounds.intersect_ray(&ray, 1e-4, 1e6).is_none() {
                continue;
            }
            if node.count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.count as usize;
                for &tri_idx in &self.tri_order[start..end] {
                    let (a, b, c) = tri_verts(&self.positions, &self.indices, tri_idx as usize);
                    if let Some(hit) = ray.intersect_triangle(a, b, c, 1e-4, 1e6, false) {
                        hit_ts.push(hit.t);
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.left_or_first;
                stack[sp + 1] = node.left_or_first + 1;
                sp += 2;
            }
        }
        hit_ts.sort_by(|a, b| a.total_cmp(b));
        // Deduplicate shared-edge hits within epsilon.
        let mut unique_hits = 0usize;
        let mut last_t = -1.0_f32;
        for t in hit_ts {
            if (t - last_t).abs() > 1e-4 {
                unique_hits += 1;
                last_t = t;
            }
        }
        unique_hits % 2 == 1
    }

    /// Deterministically sample `count` area-weighted points across the mesh surface.
    #[must_use]
    pub fn sample_surface(&self, count: usize, seed: u64) -> Vec<SurfaceSample> {
        let tri_count = self.indices.len() / 3;
        if count == 0 || tri_count == 0 {
            return Vec::new();
        }
        let mut cdf = Vec::with_capacity(tri_count);
        let mut total = 0.0_f64;
        for t in 0..tri_count {
            let (a, b, c) = tri_verts(&self.positions, &self.indices, t);
            total += triangle_area(a, b, c) as f64;
            cdf.push(total);
        }
        if total <= 1e-12 {
            return Vec::new();
        }
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let r = rng.random::<f64>() * total;
            let ti = cdf.partition_point(|&v| v < r).min(tri_count - 1);
            let (a, b, c) = tri_verts(&self.positions, &self.indices, ti);
            let r1: f32 = rng.random::<f32>().sqrt();
            let r2: f32 = rng.random::<f32>();
            let w = 1.0 - r1;
            let u = r1 * (1.0 - r2);
            let v = r1 * r2;
            out.push(SurfaceSample {
                position: a * w + b * u + c * v,
                normal: triangle_normal(a, b, c),
                barycentric: Vec3::new(w, u, v),
                tri_index: ti,
            });
        }
        out
    }
}

#[inline]
fn tri_verts(positions: &[Vec3], indices: &[u32], tri: usize) -> (Vec3, Vec3, Vec3) {
    let i0 = indices[tri * 3] as usize;
    let i1 = indices[tri * 3 + 1] as usize;
    let i2 = indices[tri * 3 + 2] as usize;
    (positions[i0], positions[i1], positions[i2])
}

fn subdivide(
    node_idx: usize,
    nodes: &mut Vec<BvhNode>,
    tri_order: &mut [u32],
    tri_aabbs: &[Aabb],
    tri_centroids: &[Vec3],
) {
    let first = nodes[node_idx].left_or_first as usize;
    let count = nodes[node_idx].count as usize;

    let mut bounds = Aabb::EMPTY;
    let mut centroid_bounds = Aabb::EMPTY;
    for &ti in &tri_order[first..first + count] {
        bounds.merge(&tri_aabbs[ti as usize]);
        centroid_bounds.expand_point(tri_centroids[ti as usize]);
    }
    nodes[node_idx].bounds = bounds;

    if count <= 4 {
        return;
    }

    const BINS: usize = 12;
    let mut best_cost = bounds.surface_area() * count as f32;
    let mut best_axis = None;
    let mut best_split = 0.0_f32;

    for axis in 0..3 {
        let min_c = centroid_bounds.min[axis];
        let max_c = centroid_bounds.max[axis];
        let extent = max_c - min_c;
        if extent < 1e-6 {
            continue;
        }
        let mut bin_bounds = [Aabb::EMPTY; BINS];
        let mut bin_counts = [0usize; BINS];
        let scale = BINS as f32 / extent;
        for &ti in &tri_order[first..first + count] {
            let b = (((tri_centroids[ti as usize][axis] - min_c) * scale) as usize).min(BINS - 1);
            bin_counts[b] += 1;
            bin_bounds[b].merge(&tri_aabbs[ti as usize]);
        }
        let mut left_area = [0.0_f32; BINS - 1];
        let mut left_count = [0usize; BINS - 1];
        let mut cur_bb = Aabb::EMPTY;
        let mut cur_n = 0usize;
        for i in 0..(BINS - 1) {
            cur_n += bin_counts[i];
            cur_bb.merge(&bin_bounds[i]);
            left_count[i] = cur_n;
            left_area[i] = cur_bb.surface_area();
        }
        cur_bb = Aabb::EMPTY;
        cur_n = 0;
        for i in (1..BINS).rev() {
            cur_n += bin_counts[i];
            cur_bb.merge(&bin_bounds[i]);
            let lc = left_count[i - 1];
            if lc > 0 && cur_n > 0 {
                let cost = left_area[i - 1] * lc as f32 + cur_bb.surface_area() * cur_n as f32;
                if cost < best_cost {
                    best_cost = cost;
                    best_axis = Some(axis);
                    best_split = min_c + extent * (i as f32 / BINS as f32);
                }
            }
        }
    }

    let Some(axis) = best_axis else {
        return;
    };

    // In-place Hoare partition around `best_split`.
    let slice = &mut tri_order[first..first + count];
    let mut mid = 0usize;
    for i in 0..slice.len() {
        if tri_centroids[slice[i] as usize][axis] < best_split {
            slice.swap(i, mid);
            mid += 1;
        }
    }
    if mid == 0 || mid == count {
        return;
    }

    let left_idx = nodes.len() as u32;
    nodes.push(BvhNode {
        bounds: Aabb::EMPTY,
        left_or_first: first as u32,
        count: mid as u32,
    });
    nodes.push(BvhNode {
        bounds: Aabb::EMPTY,
        left_or_first: (first + mid) as u32,
        count: (count - mid) as u32,
    });
    nodes[node_idx].left_or_first = left_idx;
    nodes[node_idx].count = 0;

    subdivide(
        left_idx as usize,
        nodes,
        tri_order,
        tri_aabbs,
        tri_centroids,
    );
    subdivide(
        (left_idx + 1) as usize,
        nodes,
        tri_order,
        tri_aabbs,
        tri_centroids,
    );
}

/// Edge-vs-triangle intersection check for non-adjacent triangle pairs (skipping vertex touches).
fn triangles_strictly_intersect(
    a0: Vec3,
    a1: Vec3,
    a2: Vec3,
    b0: Vec3,
    b1: Vec3,
    b2: Vec3,
) -> bool {
    let edges_a = [(a0, a1), (a1, a2), (a2, a0)];
    let edges_b = [(b0, b1), (b1, b2), (b2, b0)];
    for (p, q) in edges_a {
        if segment_pierces_triangle(p, q, b0, b1, b2) {
            return true;
        }
    }
    for (p, q) in edges_b {
        if segment_pierces_triangle(p, q, a0, a1, a2) {
            return true;
        }
    }
    false
}

fn segment_pierces_triangle(p: Vec3, q: Vec3, t0: Vec3, t1: Vec3, t2: Vec3) -> bool {
    let dir = q - p;
    let len = dir.length();
    if len < 1e-6 {
        return false;
    }
    let ray = Ray::new(p, dir / len);
    let margin = (len * 1e-3).max(1e-5);
    if let Some(hit) = ray.intersect_triangle(t0, t1, t2, margin, len - margin, false) {
        // Require interior intersection (avoid grazing coincident vertices).
        hit.barycentric.x > 1e-4 && hit.barycentric.y > 1e-4 && hit.barycentric.z > 1e-4
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bvh_ray_closest_and_sampling() {
        let positions = vec![
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
        ];
        let indices = vec![0, 1, 2, 0, 2, 3];
        let bvh = MeshBvh::build(&positions, &indices);

        let ray = Ray::new(Vec3::new(0.2, 0.3, 4.0), Vec3::NEG_Z);
        let hit = bvh.ray_intersect(&ray, 0.0, 100.0, false).expect("hit");
        assert!((hit.t - 4.0).abs() < 1e-5);
        assert!(bvh.ray_occluded(&ray, 0.0, 10.0));

        let cp = bvh.closest_point(Vec3::new(0.0, 0.0, 3.0)).expect("cp");
        assert!((cp.distance_sq - 9.0).abs() < 1e-5);

        let samples = bvh.sample_surface(32, 7);
        assert_eq!(samples.len(), 32);
        assert!(samples.iter().all(|s| s.position.z.abs() < 1e-5));
    }

    #[test]
    fn bvh_detects_crossing_triangles() {
        let positions = vec![
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let indices = vec![0, 1, 2, 3, 4, 5];
        let bvh = MeshBvh::build(&positions, &indices);
        let pairs = bvh.detect_self_intersections(8);
        assert_eq!(pairs, vec![(0, 1)]);
    }

    fn unit_cube_mesh(offset: Vec3, scale: f32) -> (Vec<Vec3>, Vec<u32>) {
        let h = 0.5 * scale;
        let pos = vec![
            offset + Vec3::new(-h, -h, -h),
            offset + Vec3::new(h, -h, -h),
            offset + Vec3::new(h, h, -h),
            offset + Vec3::new(-h, h, -h),
            offset + Vec3::new(-h, -h, h),
            offset + Vec3::new(h, -h, h),
            offset + Vec3::new(h, h, h),
            offset + Vec3::new(-h, h, h),
        ];
        let idx = vec![
            4, 5, 6, 4, 6, 7, // front
            1, 0, 3, 1, 3, 2, // back
            5, 1, 2, 5, 2, 6, // right
            0, 4, 7, 0, 7, 3, // left
            3, 7, 6, 3, 6, 2, // top
            0, 1, 5, 0, 5, 4, // bottom
        ];
        (pos, idx)
    }

    #[test]
    fn bvh_intersects_mesh_distinguishes_penetration_containment_and_flush_contact() {
        let (p_a, i_a) = unit_cube_mesh(Vec3::ZERO, 1.0);
        let bvh_a = MeshBvh::build(&p_a, &i_a);

        // Flush touching at x = 0.5 -> must NOT intersect.
        let (p_touch, i_touch) = unit_cube_mesh(Vec3::new(1.0, 0.0, 0.0), 1.0);
        assert!(!bvh_a.intersects_mesh(&p_touch, &i_touch));

        // Overlapping penetration -> must intersect.
        let (p_hit, i_hit) = unit_cube_mesh(Vec3::new(0.4, 0.0, 0.0), 1.0);
        assert!(bvh_a.intersects_mesh(&p_hit, &i_hit));

        // Strictly nested inner cube -> containment must be detected.
        let (p_inner, i_inner) = unit_cube_mesh(Vec3::ZERO, 0.3);
        assert!(bvh_a.intersects_mesh(&p_inner, &i_inner));

        // Concave two-arm mesh whose AABB center (0,0,0) sits inside `bvh_a`, yet all
        // actual geometry sits strictly outside `bvh_a` -> must NOT false-positive!
        let (mut p_arms, mut i_arms) = unit_cube_mesh(Vec3::new(-1.5, 0.0, 0.0), 0.4);
        let (p_arm2, i_arm2) = unit_cube_mesh(Vec3::new(1.5, 0.0, 0.0), 0.4);
        let base = p_arms.len() as u32;
        p_arms.extend(p_arm2);
        i_arms.extend(i_arm2.into_iter().map(|i| base + i));
        assert!(!bvh_a.intersects_mesh(&p_arms, &i_arms));
    }
}
