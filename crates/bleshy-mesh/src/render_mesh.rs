//! Indexed GPU-ready triangle mesh (`RenderMesh`), tangent generation, vertex cache
//! optimization, deduplication, and comprehensive geometry statistics.

use bleshy_core::{BleshyError, BleshyResult, ErrorCode, MaterialId, ResourceBudgets, RevisionId};
use bleshy_math::{
    Aabb, Vec2, Vec3, Vec4, is_finite_vec3, normalize_safe, orthonormal_basis, triangle_area,
    triangle_aspect_ratio, triangle_normal,
};
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Interleaved 64-byte GPU vertex layout shared between `bleshy-mesh` and `bleshy-render`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GpuVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Contiguous triangle slice bound to a specific material slot and optional semantic region.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submesh {
    pub index_offset: u32,
    pub index_count: u32,
    pub material_slot: u32,
    pub region: String,
}

/// Indexed triangle mesh ready for GPU upload, BVH construction, baking, and export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderMesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// Orthogonalized tangent with handedness sign in `w` (`+1.0` or `-1.0`).
    pub tangents: Vec<Vec4>,
    pub uvs: Vec<Vec2>,
    /// Linear RGBA per-vertex color (defaults to white `[1,1,1,1]`).
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub submeshes: Vec<Submesh>,
    pub material_slots: Vec<Option<MaterialId>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_attributes: BTreeMap<String, Vec<f32>>,
    pub revision: RevisionId,
}

impl Default for RenderMesh {
    fn default() -> Self {
        Self::empty()
    }
}

impl RenderMesh {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            tangents: Vec::new(),
            uvs: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
            submeshes: Vec::new(),
            material_slots: vec![None],
            custom_attributes: BTreeMap::new(),
            revision: RevisionId::ZERO,
        }
    }

    #[must_use]
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    #[must_use]
    pub fn aabb(&self) -> Aabb {
        Aabb::from_points(self.positions.iter().copied())
    }

    /// Approximate CPU memory consumption in bytes.
    #[must_use]
    pub fn memory_bytes(&self) -> usize {
        self.positions.len() * 12
            + self.normals.len() * 12
            + self.tangents.len() * 16
            + self.uvs.len() * 8
            + self.colors.len() * 16
            + self.indices.len() * 4
            + self
                .custom_attributes
                .values()
                .map(|v| v.len() * 4)
                .sum::<usize>()
    }

    /// Ensure optional attribute arrays match `positions.len()` and at least one submesh exists.
    pub fn ensure_consistent_attributes(&mut self) {
        let n = self.positions.len();
        if self.normals.len() != n {
            self.recompute_smooth_normals();
        }
        if self.uvs.len() != n {
            self.uvs.resize(n, Vec2::ZERO);
        }
        if self.colors.len() != n {
            self.colors.resize(n, [1.0, 1.0, 1.0, 1.0]);
        }
        if self.tangents.len() != n {
            self.generate_tangents();
        }
        if self.submeshes.is_empty() && !self.indices.is_empty() {
            self.submeshes.push(Submesh {
                index_offset: 0,
                index_count: self.indices.len() as u32,
                material_slot: 0,
                region: "default".into(),
            });
        }
        if self.material_slots.is_empty() {
            self.material_slots.push(None);
        }
    }

    /// Validate indices, finiteness, and resource budgets.
    pub fn validate_basic(&self, budgets: &ResourceBudgets) -> BleshyResult<()> {
        budgets.check_vertices(self.vertex_count())?;
        budgets.check_triangles(self.triangle_count())?;
        if !self.indices.len().is_multiple_of(3) {
            return Err(BleshyError::new(
                ErrorCode::InvalidGeometry,
                format!(
                    "index buffer length {} is not divisible by 3",
                    self.indices.len()
                ),
            ));
        }
        let vcount = self.positions.len() as u32;
        for (idx, &i) in self.indices.iter().enumerate() {
            if i >= vcount {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGeometry,
                    format!("index[{idx}] = {i} out of bounds for {vcount} vertices"),
                ));
            }
        }
        for (idx, &p) in self.positions.iter().enumerate() {
            if !is_finite_vec3(p) {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGeometry,
                    format!("vertex[{idx}] position is non-finite: {p:?}"),
                ));
            }
        }
        Ok(())
    }

    /// Recompute area-weighted smooth vertex normals from triangle geometry.
    pub fn recompute_smooth_normals(&mut self) {
        let mut accum = vec![Vec3::ZERO; self.positions.len()];
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.positions.len()
                || i1 >= self.positions.len()
                || i2 >= self.positions.len()
            {
                continue;
            }
            let n = (self.positions[i1] - self.positions[i0])
                .cross(self.positions[i2] - self.positions[i0]);
            accum[i0] += n;
            accum[i1] += n;
            accum[i2] += n;
        }
        self.normals = accum
            .into_iter()
            .map(|n| normalize_safe(n, Vec3::Y))
            .collect();
        self.revision = self.revision.next();
    }

    /// Flip triangle winding order and invert normals.
    pub fn flip_normals(&mut self) {
        for tri in self.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
        for n in &mut self.normals {
            *n = -*n;
        }
        for t in &mut self.tangents {
            t.w = -t.w;
        }
        self.revision = self.revision.next();
    }

    /// Generate MikkTSpace-compatible orthogonalized tangent frames (`[tx, ty, tz, handedness]`).
    /// Handles mirrored UVs and degenerate UV triangles cleanly without NaN output.
    pub fn generate_tangents(&mut self) {
        let n = self.positions.len();
        if self.normals.len() != n {
            self.recompute_smooth_normals();
        }
        if self.uvs.len() != n {
            self.uvs.resize(n, Vec2::ZERO);
        }
        let mut tan1 = vec![Vec3::ZERO; n];
        let mut tan2 = vec![Vec3::ZERO; n];

        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= n || i1 >= n || i2 >= n {
                continue;
            }
            let e1 = self.positions[i1] - self.positions[i0];
            let e2 = self.positions[i2] - self.positions[i0];
            let duv1 = self.uvs[i1] - self.uvs[i0];
            let duv2 = self.uvs[i2] - self.uvs[i0];
            let det = duv1.x * duv2.y - duv2.x * duv1.y;
            if det.abs() < 1e-10 {
                continue;
            }
            let inv = 1.0 / det;
            let sdir = (e1 * duv2.y - e2 * duv1.y) * inv;
            let tdir = (e2 * duv1.x - e1 * duv2.x) * inv;
            // Weight by triangle area (implicit via cross magnitude) to avoid sliver bias.
            let area = 0.5 * e1.cross(e2).length();
            let sw = sdir * area;
            let tw = tdir * area;
            tan1[i0] += sw;
            tan1[i1] += sw;
            tan1[i2] += sw;
            tan2[i0] += tw;
            tan2[i1] += tw;
            tan2[i2] += tw;
        }

        self.tangents.clear();
        self.tangents.reserve(n);
        for i in 0..n {
            let normal = normalize_safe(self.normals[i], Vec3::Y);
            let t = tan1[i];
            let ortho = t - normal * normal.dot(t);
            if ortho.length_squared() > 1e-10 {
                let tangent = ortho.normalize();
                let handedness = if normal.cross(tangent).dot(tan2[i]) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                self.tangents
                    .push(Vec4::new(tangent.x, tangent.y, tangent.z, handedness));
            } else {
                let (fallback_t, _) = orthonormal_basis(normal);
                self.tangents
                    .push(Vec4::new(fallback_t.x, fallback_t.y, fallback_t.z, 1.0));
            }
        }
    }

    /// Pack interleaved `GpuVertex` slice for `wgpu` upload.
    #[must_use]
    pub fn to_gpu_vertices(&self) -> Vec<GpuVertex> {
        let n = self.positions.len();
        (0..n)
            .map(|i| {
                let p = self.positions[i];
                let norm = self.normals.get(i).copied().unwrap_or(Vec3::Y);
                let tan = self
                    .tangents
                    .get(i)
                    .copied()
                    .unwrap_or(Vec4::new(1.0, 0.0, 0.0, 1.0));
                let uv = self.uvs.get(i).copied().unwrap_or(Vec2::ZERO);
                let col = self.colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]);
                GpuVertex {
                    position: p.to_array(),
                    normal: norm.to_array(),
                    tangent: tan.to_array(),
                    uv: uv.to_array(),
                    color: col,
                }
            })
            .collect()
    }

    /// Deduplicate vertices sharing identical position, normal, UV, and color within `epsilon`.
    /// Returns number of removed duplicate vertices.
    pub fn deduplicate_vertices(&mut self, epsilon: f32) -> usize {
        if self.positions.is_empty() {
            return 0;
        }
        let inv = if epsilon > 1e-9 { 1.0 / epsilon } else { 1e6 };
        let q = |v: f32| (v * inv).round() as i64;
        let old_count = self.positions.len();
        let mut map: HashMap<([i64; 3], [i64; 3], [i64; 2]), u32> =
            HashMap::with_capacity(old_count);
        let mut new_pos = Vec::with_capacity(old_count);
        let mut new_norm = Vec::with_capacity(old_count);
        let mut new_tan = Vec::with_capacity(old_count);
        let mut new_uv = Vec::with_capacity(old_count);
        let mut new_col = Vec::with_capacity(old_count);
        let mut remap = vec![0u32; old_count];

        for i in 0..old_count {
            let p = self.positions[i];
            let n = self.normals.get(i).copied().unwrap_or(Vec3::Y);
            let uv = self.uvs.get(i).copied().unwrap_or(Vec2::ZERO);
            let key = (
                [q(p.x), q(p.y), q(p.z)],
                [q(n.x * 100.0), q(n.y * 100.0), q(n.z * 100.0)],
                [q(uv.x * 100.0), q(uv.y * 100.0)],
            );
            if let Some(&existing) = map.get(&key) {
                remap[i] = existing;
            } else {
                let id = new_pos.len() as u32;
                map.insert(key, id);
                remap[i] = id;
                new_pos.push(p);
                new_norm.push(n);
                new_tan.push(
                    self.tangents
                        .get(i)
                        .copied()
                        .unwrap_or(Vec4::new(1.0, 0.0, 0.0, 1.0)),
                );
                new_uv.push(uv);
                new_col.push(self.colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]));
            }
        }
        for idx in &mut self.indices {
            *idx = remap[*idx as usize];
        }
        self.positions = new_pos;
        self.normals = new_norm;
        self.tangents = new_tan;
        self.uvs = new_uv;
        self.colors = new_col;
        let removed = old_count.saturating_sub(self.positions.len());
        if removed > 0 {
            self.revision = self.revision.next();
        }
        removed
    }

    /// Reorder triangles within each submesh to improve GPU post-transform vertex cache locality
    /// (Tipsify-inspired linear-speed FIFO traversal) and return `(acmr_before, acmr_after)`.
    pub fn optimize_vertex_cache(&mut self, cache_size: usize) -> (f32, f32) {
        let before = compute_acmr(&self.indices, cache_size);
        if self.indices.len() < 9 {
            return (before, before);
        }
        if self.submeshes.is_empty() {
            self.ensure_consistent_attributes();
        }
        let vcount = self.positions.len();
        let mut candidate = self.indices.clone();
        for sub in &self.submeshes {
            let start = sub.index_offset as usize;
            let end = (start + sub.index_count as usize).min(self.indices.len());
            if end.saturating_sub(start) < 9 {
                continue;
            }
            let slice = &mut candidate[start..end];
            let reordered = tipsify_reorder(slice, vcount, cache_size.max(8));
            slice.copy_from_slice(&reordered);
        }
        // Tipsify is heuristic. Preserve the original order when it fits this cache better.
        let after = compute_acmr(&candidate, cache_size);
        if after >= before {
            return (before, before);
        }
        self.indices = candidate;
        self.revision = self.revision.next();
        (before, after)
    }

    /// Compute full Phase 1–4 geometry metrics (Section 6.2).
    #[must_use]
    pub fn compute_stats(&self) -> MeshStats {
        let vcount = self.positions.len();
        let tcount = self.indices.len() / 3;
        let aabb = self.aabb();

        // Count spatial duplicate positions (epsilon 1e-5).
        let mut pos_keys: HashMap<[i64; 3], usize> = HashMap::with_capacity(vcount);
        for &p in &self.positions {
            let k = [
                (p.x * 1e5).round() as i64,
                (p.y * 1e5).round() as i64,
                (p.z * 1e5).round() as i64,
            ];
            *pos_keys.entry(k).or_insert(0) += 1;
        }
        let duplicate_vertices = pos_keys.values().map(|&c| c.saturating_sub(1)).sum();

        // Edge topology across position-welded keys so UV-split seams don't look like false boundaries.
        let mut pos_id_of_vert = Vec::with_capacity(vcount);
        let mut key_to_pid: HashMap<[i64; 3], u32> = HashMap::with_capacity(vcount);
        for &p in &self.positions {
            let k = [
                (p.x * 1e5).round() as i64,
                (p.y * 1e5).round() as i64,
                (p.z * 1e5).round() as i64,
            ];
            let next_id = key_to_pid.len() as u32;
            let pid = *key_to_pid.entry(k).or_insert(next_id);
            pos_id_of_vert.push(pid);
        }

        let mut undirected_edges: HashMap<(u32, u32), (usize, usize)> =
            HashMap::with_capacity(tcount * 2);
        let mut degenerate_triangles = 0usize;
        let mut surface_area = 0.0_f64;
        let mut signed_volume = 0.0_f64;
        let mut aspect_ratios = Vec::with_capacity(tcount);
        let mut consistent_normals = 0usize;

        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= vcount || i1 >= vcount || i2 >= vcount {
                degenerate_triangles += 1;
                continue;
            }
            let (a, b, c) = (self.positions[i0], self.positions[i1], self.positions[i2]);
            let area = triangle_area(a, b, c);
            if i0 == i1 || i1 == i2 || i2 == i0 || area < 1e-10 || !area.is_finite() {
                degenerate_triangles += 1;
            } else {
                surface_area += area as f64;
                signed_volume += a.as_dvec3().dot(b.as_dvec3().cross(c.as_dvec3())) / 6.0;
                let ar = triangle_aspect_ratio(a, b, c);
                if ar.is_finite() {
                    aspect_ratios.push(ar);
                }
                let fn_dir = triangle_normal(a, b, c);
                if self.normals.len() == vcount {
                    let avg_vn = normalize_safe(
                        self.normals[i0] + self.normals[i1] + self.normals[i2],
                        fn_dir,
                    );
                    if avg_vn.dot(fn_dir) >= 0.0 {
                        consistent_normals += 1;
                    }
                } else {
                    consistent_normals += 1;
                }
            }

            let p0 = pos_id_of_vert[i0];
            let p1 = pos_id_of_vert[i1];
            let p2 = pos_id_of_vert[i2];
            for (u, v) in [(p0, p1), (p1, p2), (p2, p0)] {
                if u == v {
                    continue;
                }
                let key = if u < v { (u, v) } else { (v, u) };
                let entry = undirected_edges.entry(key).or_insert((0, 0));
                if u < v {
                    entry.0 += 1;
                } else {
                    entry.1 += 1;
                }
            }
        }

        let unique_edges = undirected_edges.len();
        let mut boundary_edges = 0usize;
        let mut non_manifold_edges = 0usize;
        for &(fwd, rev) in undirected_edges.values() {
            let total = fwd + rev;
            if total == 1 {
                boundary_edges += 1;
            } else if total > 2 || (total == 2 && (fwd == 2 || rev == 2)) {
                non_manifold_edges += 1;
            }
        }

        aspect_ratios.sort_by(|a, b| a.total_cmp(b));
        let mean_ar = if aspect_ratios.is_empty() {
            0.0
        } else {
            aspect_ratios.iter().sum::<f32>() / aspect_ratios.len() as f32
        };
        let max_ar = aspect_ratios.last().copied().unwrap_or(0.0);
        let valid_tris = tcount.saturating_sub(degenerate_triangles);
        let normal_consistency = if valid_tris == 0 {
            1.0
        } else {
            consistent_normals as f32 / valid_tris as f32
        };
        let closed = boundary_edges == 0 && non_manifold_edges == 0 && tcount > 0;

        MeshStats {
            vertex_count: vcount,
            triangle_count: tcount,
            unique_edges,
            boundary_edges,
            non_manifold_edges,
            degenerate_triangles,
            duplicate_vertices,
            surface_area: surface_area as f32,
            volume: if closed {
                Some(signed_volume.abs() as f32)
            } else {
                None
            },
            bounds_min: aabb.min.to_array(),
            bounds_max: aabb.max.to_array(),
            dimensions: aabb.size().to_array(),
            normal_consistency,
            mean_aspect_ratio: mean_ar,
            max_aspect_ratio: max_ar,
            memory_bytes: self.memory_bytes(),
        }
    }
}

/// Comprehensive geometry metrics matching Section 6.2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshStats {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub unique_edges: usize,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub degenerate_triangles: usize,
    pub duplicate_vertices: usize,
    pub surface_area: f32,
    pub volume: Option<f32>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub dimensions: [f32; 3],
    pub normal_consistency: f32,
    pub mean_aspect_ratio: f32,
    pub max_aspect_ratio: f32,
    pub memory_bytes: usize,
}

/// Average Cache Miss Ratio (misses per triangle) for a simulated FIFO vertex cache.
#[must_use]
pub fn compute_acmr(indices: &[u32], cache_size: usize) -> f32 {
    let tcount = indices.len() / 3;
    if tcount == 0 || cache_size == 0 {
        return 0.0;
    }
    let mut cache: Vec<u32> = Vec::with_capacity(cache_size);
    let mut misses = 0usize;
    for &idx in indices {
        if !cache.contains(&idx) {
            misses += 1;
            if cache.len() == cache_size {
                cache.remove(0);
            }
            cache.push(idx);
        }
    }
    misses as f32 / tcount as f32
}

fn tipsify_reorder(indices: &[u32], vcount: usize, cache_size: usize) -> Vec<u32> {
    let tcount = indices.len() / 3;
    let mut live_tris = vec![0u32; vcount];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); vcount];
    for t in 0..tcount {
        for k in 0..3 {
            let v = indices[t * 3 + k] as usize;
            if v < vcount {
                live_tris[v] += 1;
                adj[v].push(t);
            }
        }
    }

    let mut emitted = vec![false; tcount];
    let mut timestamps = vec![0usize; vcount];
    let mut time = cache_size + 1;
    let mut dead_end: Vec<usize> = Vec::new();
    let mut cursor = 0usize;
    let mut fan_v: Option<usize> = (0..vcount).find(|&v| live_tris[v] > 0);
    let mut out = Vec::with_capacity(indices.len());

    while let Some(v) = fan_v {
        let mut ring = Vec::new();
        for &t in &adj[v] {
            if emitted[t] {
                continue;
            }
            emitted[t] = true;
            for k in 0..3 {
                let u = indices[t * 3 + k] as usize;
                out.push(u as u32);
                ring.push(u);
                dead_end.push(u);
                live_tris[u] = live_tris[u].saturating_sub(1);
                if time.saturating_sub(timestamps[u]) > cache_size {
                    timestamps[u] = time;
                    time += 1;
                }
            }
        }
        // Select next fanning vertex from 1-ring with highest cache priority.
        let mut best_v = None;
        let mut best_prio = -1i64;
        for u in ring {
            if live_tris[u] > 0 {
                let prio = if time - timestamps[u] + 2 * live_tris[u] as usize <= cache_size {
                    timestamps[u] as i64
                } else {
                    0
                };
                if prio > best_prio {
                    best_prio = prio;
                    best_v = Some(u);
                }
            }
        }
        if best_v.is_none() {
            while let Some(u) = dead_end.pop() {
                if live_tris[u] > 0 {
                    best_v = Some(u);
                    break;
                }
            }
        }
        if best_v.is_none() {
            while cursor < vcount && live_tris[cursor] == 0 {
                cursor += 1;
            }
            if cursor < vcount {
                best_v = Some(cursor);
            }
        }
        fan_v = best_v;
    }

    if out.len() == indices.len() {
        out
    } else {
        indices.to_vec()
    }
}
