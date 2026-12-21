//! Spatial reasoning & craftsmanship diagnostics (Milestone II Phase 4.5A):
//! AABB/OBB estimation, raycast, clearance, collision, planar cross-sections, contact graph,
//! floating-part detection, bilateral symmetry scoring, wall thickness, curvature, and proportions.

use bleshy_math::{Aabb, Mat4, Ray, Vec3, triangle_normal};
use bleshy_mesh::RenderMesh;
use bleshy_spatial::MeshBvh;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet, VecDeque};

/// Oriented Bounding Box (principal axes via 3x3 covariance Jacobi eigendecomposition).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OrientedBoundingBox {
    pub center: Vec3,
    pub axes: [Vec3; 3],
    pub half_extents: Vec3,
}

/// Pairwise contact / clearance / interpenetration edge between two named scene parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartContactEdge {
    pub part_a: String,
    pub part_b: String,
    /// `<= 0` indicates overlap/penetration; `> 0` indicates clearance gap in world units.
    pub signed_clearance: f32,
    pub relationship: String,
}

/// Planar cross-section slice contour through a mesh (`plane_point`, `plane_normal`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossSectionSlice {
    pub plane_point: Vec3,
    pub plane_normal: Vec3,
    pub segment_count: usize,
    pub perimeter: f32,
    pub bounds: Aabb,
    pub segments: Vec<[Vec3; 2]>,
}

/// Actionable spatial craftsmanship report for a single mesh or multi-part assembly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CraftsmanshipReport {
    pub aabb: Aabb,
    pub obb: OrientedBoundingBox,
    /// `[width/height, depth/height, width/depth]` aspect ratios.
    pub proportions: [f32; 3],
    /// Fraction of vertices with a mirrored partner across X=0 within tolerance (`0.0..=1.0`).
    pub bilateral_symmetry_x: f32,
    /// Minimum measured raycast wall thickness (if solid/double-walled).
    pub min_wall_thickness: Option<f32>,
    /// Mean local normal curvature deviation in degrees.
    pub mean_curvature_deg: f32,
    pub floating_parts: Vec<String>,
    pub contact_graph: Vec<PartContactEdge>,
    pub diagnostics: Vec<String>,
}

/// Estimate an Oriented Bounding Box via symmetric 3x3 Jacobi eigendecomposition of vertex covariance.
#[must_use]
pub fn compute_obb(positions: &[Vec3]) -> OrientedBoundingBox {
    if positions.is_empty() {
        return OrientedBoundingBox {
            center: Vec3::ZERO,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half_extents: Vec3::ZERO,
        };
    }
    let inv_n = 1.0 / positions.len() as f64;
    let mut mean = [0.0f64; 3];
    for p in positions {
        mean[0] += p.x as f64;
        mean[1] += p.y as f64;
        mean[2] += p.z as f64;
    }
    mean[0] *= inv_n;
    mean[1] *= inv_n;
    mean[2] *= inv_n;

    let mut cov = [[0.0f64; 3]; 3];
    for p in positions {
        let d = [
            p.x as f64 - mean[0],
            p.y as f64 - mean[1],
            p.z as f64 - mean[2],
        ];
        for r in 0..3 {
            for c in 0..3 {
                cov[r][c] += d[r] * d[c];
            }
        }
    }
    // 12 Jacobi rotations diagonalize any 3x3 symmetric covariance matrix to machine precision
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..12 {
        for &(p, q) in &[(0usize, 1usize), (0, 2), (1, 2)] {
            let apq = cov[p][q];
            if apq.abs() < 1e-12 {
                continue;
            }
            let tau = (cov[q][q] - cov[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 {
                1.0 / (tau + (1.0 + tau * tau).sqrt())
            } else {
                -1.0 / (-tau + (1.0 + tau * tau).sqrt())
            };
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;
            for r in 0..3 {
                if r != p && r != q {
                    let arp = cov[r][p];
                    let arq = cov[r][q];
                    cov[r][p] = c * arp - s * arq;
                    cov[p][r] = cov[r][p];
                    cov[r][q] = s * arp + c * arq;
                    cov[q][r] = cov[r][q];
                }
            }
            let app = cov[p][p];
            let aqq = cov[q][q];
            cov[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
            cov[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
            cov[p][q] = 0.0;
            cov[q][p] = 0.0;
            for r in 0..3 {
                let vrp = v[r][p];
                let vrq = v[r][q];
                v[r][p] = c * vrp - s * vrq;
                v[r][q] = s * vrp + c * vrq;
            }
        }
    }

    let axes = [
        Vec3::new(v[0][0] as f32, v[1][0] as f32, v[2][0] as f32).normalize_or_zero(),
        Vec3::new(v[0][1] as f32, v[1][1] as f32, v[2][1] as f32).normalize_or_zero(),
        Vec3::new(v[0][2] as f32, v[1][2] as f32, v[2][2] as f32).normalize_or_zero(),
    ];
    let mut min_p = Vec3::splat(f32::INFINITY);
    let mut max_p = Vec3::splat(f32::NEG_INFINITY);
    for &p in positions {
        let proj = Vec3::new(p.dot(axes[0]), p.dot(axes[1]), p.dot(axes[2]));
        min_p = min_p.min(proj);
        max_p = max_p.max(proj);
    }
    let mid_local = 0.5 * (min_p + max_p);
    let center = axes[0] * mid_local.x + axes[1] * mid_local.y + axes[2] * mid_local.z;
    let half_extents = 0.5 * (max_p - min_p);
    OrientedBoundingBox {
        center,
        axes,
        half_extents,
    }
}

/// Slice `mesh` with a plane `(plane_point, plane_normal)` and return exact intersection segments.
#[must_use]
pub fn compute_cross_section(
    mesh: &RenderMesh,
    plane_point: Vec3,
    plane_normal: Vec3,
) -> CrossSectionSlice {
    let n = plane_normal.normalize_or_zero();
    let mut segments = Vec::new();
    let mut bounds = Aabb::EMPTY;
    let mut perimeter = 0.0f32;
    let tc = mesh.triangle_count();
    for t in 0..tc {
        let p = [
            mesh.positions[mesh.indices[t * 3] as usize],
            mesh.positions[mesh.indices[t * 3 + 1] as usize],
            mesh.positions[mesh.indices[t * 3 + 2] as usize],
        ];
        let d = [
            (p[0] - plane_point).dot(n),
            (p[1] - plane_point).dot(n),
            (p[2] - plane_point).dot(n),
        ];
        let mut pts = Vec::with_capacity(2);
        for &(i, j) in &[(0usize, 1usize), (1, 2), (2, 0)] {
            if (d[i] >= 0.0 && d[j] < 0.0) || (d[i] < 0.0 && d[j] >= 0.0) {
                let frac = d[i] / (d[i] - d[j]);
                pts.push(p[i].lerp(p[j], frac));
            }
        }
        if pts.len() == 2 {
            let len = (pts[1] - pts[0]).length();
            if len > 1e-6 {
                bounds.expand_point(pts[0]);
                bounds.expand_point(pts[1]);
                perimeter += len;
                segments.push([pts[0], pts[1]]);
            }
        }
    }
    CrossSectionSlice {
        plane_point,
        plane_normal: n,
        segment_count: segments.len(),
        perimeter,
        bounds,
        segments,
    }
}

/// Measure minimum inward raycast wall thickness across up to `sample_count` deterministic surface samples.
#[must_use]
pub fn estimate_min_wall_thickness(mesh: &RenderMesh, sample_count: usize) -> Option<f32> {
    if mesh.triangle_count() < 4 {
        return None;
    }
    let bvh = MeshBvh::build(&mesh.positions, &mesh.indices);
    let samples = bvh.sample_surface(sample_count.clamp(16, 256), 9001);
    let mut min_t = f32::INFINITY;
    for s in samples {
        let n = s.normal.normalize_or_zero();
        if n.length_squared() < 0.5 {
            continue;
        }
        let ray = Ray::new(s.position - n * 1e-4, -n);
        if let Some(hit) = bvh.ray_intersect(&ray, 1e-4, 1e3, false) {
            min_t = min_t.min(hit.t);
        }
    }
    if min_t.is_finite() { Some(min_t) } else { None }
}

/// Compute signed AABB clearance between two boxes (`<= 0` overlap, `> 0` gap distance).
#[must_use]
pub fn aabb_signed_clearance(a: &Aabb, b: &Aabb) -> f32 {
    let dx = (a.min.x - b.max.x).max(b.min.x - a.max.x);
    let dy = (a.min.y - b.max.y).max(b.min.y - a.max.y);
    let dz = (a.min.z - b.max.z).max(b.min.z - a.max.z);
    if dx <= 0.0 && dy <= 0.0 && dz <= 0.0 {
        dx.max(dy).max(dz) // negative penetration depth
    } else {
        Vec3::new(dx.max(0.0), dy.max(0.0), dz.max(0.0)).length()
    }
}

/// Analyze a named multi-part assembly for contact graph, floating parts, symmetry, thickness, and proportions.
#[must_use]
pub fn analyze_assembly_craftsmanship(
    parts: &[(String, Aabb)],
    combined_mesh: &RenderMesh,
    contact_tolerance: f32,
) -> CraftsmanshipReport {
    let aabb = combined_mesh.aabb();
    let obb = compute_obb(&combined_mesh.positions);
    let ext = aabb.size().max(Vec3::splat(1e-5));
    let proportions = [ext.x / ext.y, ext.z / ext.y, ext.x / ext.z];

    // Bilateral symmetry score across X = 0
    let sym = crate::selectors::evaluate_selector(
        combined_mesh,
        &crate::selectors::SemanticSelector::Symmetry {
            axis: 0,
            epsilon: (ext.length() * 0.01).clamp(1e-4, 0.02),
        },
    );
    let bilateral_symmetry_x = if combined_mesh.vertex_count() > 0 {
        sym.vertex_indices.len() as f32 / combined_mesh.vertex_count() as f32
    } else {
        1.0
    };

    // Mean local curvature deviation
    let tc = combined_mesh.triangle_count();
    let mut v_norm = vec![Vec3::ZERO; combined_mesh.positions.len()];
    let mut f_norm = Vec::with_capacity(tc);
    for t in 0..tc {
        let i0 = combined_mesh.indices[t * 3] as usize;
        let i1 = combined_mesh.indices[t * 3 + 1] as usize;
        let i2 = combined_mesh.indices[t * 3 + 2] as usize;
        let n = triangle_normal(
            combined_mesh.positions[i0],
            combined_mesh.positions[i1],
            combined_mesh.positions[i2],
        );
        f_norm.push(n);
        v_norm[i0] += n;
        v_norm[i1] += n;
        v_norm[i2] += n;
    }
    for n in &mut v_norm {
        *n = n.normalize_or_zero();
    }
    let mut deg_sum = 0.0f64;
    for (t, &fn_) in f_norm.iter().enumerate() {
        for k in 0..3 {
            let vn = v_norm[combined_mesh.indices[t * 3 + k] as usize];
            deg_sum += fn_.dot(vn).clamp(-1.0, 1.0).acos().to_degrees() as f64;
        }
    }
    let mean_curvature_deg = if tc > 0 {
        (deg_sum / (tc * 3) as f64) as f32
    } else {
        0.0
    };

    let min_wall_thickness = estimate_min_wall_thickness(combined_mesh, 64);

    // Build part contact graph & detect floating parts (parts with zero contacts to any other part)
    let mut contact_graph = Vec::new();
    let mut touching: HashSet<usize> = HashSet::new();
    let tol = contact_tolerance.max(1e-3);
    for i in 0..parts.len() {
        for j in (i + 1)..parts.len() {
            let clr = aabb_signed_clearance(&parts[i].1, &parts[j].1);
            if clr <= tol {
                touching.insert(i);
                touching.insert(j);
                let rel = if clr < -tol {
                    "interpenetrating"
                } else {
                    "contact"
                };
                contact_graph.push(PartContactEdge {
                    part_a: parts[i].0.clone(),
                    part_b: parts[j].0.clone(),
                    signed_clearance: clr,
                    relationship: rel.into(),
                });
            }
        }
    }
    let floating_parts: Vec<String> = if parts.len() > 1 {
        parts
            .iter()
            .enumerate()
            .filter(|(i, _)| !touching.contains(i))
            .map(|(_, (name, _))| name.clone())
            .collect()
    } else {
        Vec::new()
    };

    let mut diagnostics = Vec::new();
    if !floating_parts.is_empty() {
        diagnostics.push(format!(
            "{} floating/disconnected part(s) detected: {}",
            floating_parts.len(),
            floating_parts.join(", ")
        ));
    }
    if let Some(th) = min_wall_thickness
        && th < 0.005
    {
        diagnostics.push(format!(
            "thin wall detected ({th:.4} m); check for pinching or printability/shading issues"
        ));
    }
    if bilateral_symmetry_x < 0.75 && parts.len() > 1 {
        diagnostics.push(format!(
            "low X-symmetry ({:.1}%); verify whether asymmetry is intentional",
            bilateral_symmetry_x * 100.0
        ));
    }
    if diagnostics.is_empty() {
        diagnostics.push("assembly passed spatial contact, symmetry, and thickness checks".into());
    }

    CraftsmanshipReport {
        aabb,
        obb,
        proportions,
        bilateral_symmetry_x,
        min_wall_thickness,
        mean_curvature_deg,
        floating_parts,
        contact_graph,
        diagnostics,
    }
}

/// Connected cluster of open boundary edges (`edge_use_count == 1`) in world space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundaryHoleCluster {
    pub edge_count: usize,
    pub centroid: Vec3,
    pub outward_hint: Vec3,
    pub bounds: Aabb,
}

/// Confirm strict mesh-mesh geometric penetration (crossing triangles or full containment)
/// using binned-SAH BVHs. Touching-only coplanar surfaces return `false`.
#[must_use]
pub fn meshes_strictly_intersect(
    pos_a: &[Vec3],
    idx_a: &[u32],
    pos_b: &[Vec3],
    idx_b: &[u32],
) -> bool {
    if pos_a.is_empty() || idx_a.len() < 3 || pos_b.is_empty() || idx_b.len() < 3 {
        return false;
    }
    let bvh_a = MeshBvh::build(pos_a, idx_a);
    if bvh_a.intersects_mesh(pos_b, idx_b) {
        return true;
    }
    // Check reverse containment (mesh A strictly buried inside mesh B) using actual
    // triangle centroids of mesh A strictly inside B's bounds (avoids concave AABB false positives).
    let bvh_b = MeshBvh::build(pos_b, idx_b);
    let b_bb = bvh_b.bounds();
    let eps = 1e-4_f32;
    let b_min = b_bb.min + Vec3::splat(eps);
    let b_max = b_bb.max - Vec3::splat(eps);
    let mut checked = 0usize;
    for tri in idx_a.chunks_exact(3) {
        let (Some(&a0), Some(&a1), Some(&a2)) = (
            pos_a.get(tri[0] as usize),
            pos_a.get(tri[1] as usize),
            pos_a.get(tri[2] as usize),
        ) else {
            continue;
        };
        let c = (a0 + a1 + a2) * (1.0 / 3.0);
        if c.x > b_min.x
            && c.x < b_max.x
            && c.y > b_min.y
            && c.y < b_max.y
            && c.z > b_min.z
            && c.z < b_max.z
        {
            if bvh_b.contains_point_parity(c) {
                return true;
            }
            checked += 1;
            if checked >= 64 {
                break;
            }
        }
    }
    false
}

/// Detect open boundary-edge loops in world space, returning each loop's edge count, centroid,
/// bounding box, and outward facing direction hint from the mesh center.
#[must_use]
pub fn detect_world_boundary_holes(
    positions: &[Vec3],
    indices: &[u32],
    world_matrix: Mat4,
) -> Vec<BoundaryHoleCluster> {
    if positions.is_empty() || indices.len() < 3 {
        return Vec::new();
    }
    let mut edge_counts: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (tri[0], tri[1], tri[2]);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u == v {
                continue;
            }
            let key = if u < v { (u, v) } else { (v, u) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
    }
    let boundary_edges: Vec<(u32, u32)> = edge_counts
        .into_iter()
        .filter_map(|(edge, cnt)| (cnt == 1).then_some(edge))
        .collect();
    if boundary_edges.is_empty() {
        return Vec::new();
    }

    let mut mesh_bb = Aabb::EMPTY;
    let world_pts: Vec<Vec3> = positions
        .iter()
        .map(|&p| {
            let wp = world_matrix.transform_point3(p);
            mesh_bb.expand_point(wp);
            wp
        })
        .collect();
    let mesh_center = mesh_bb.center();

    // Group boundary edges into connected loops via vertex adjacency.
    let mut vert_to_edges: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (ei, &(u, v)) in boundary_edges.iter().enumerate() {
        vert_to_edges.entry(u).or_default().push(ei);
        vert_to_edges.entry(v).or_default().push(ei);
    }

    let mut visited = vec![false; boundary_edges.len()];
    let mut clusters = Vec::new();
    let mut queue = VecDeque::new();

    for start in 0..boundary_edges.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        queue.push_back(start);
        let mut edge_count = 0usize;
        let mut sum = Vec3::ZERO;
        let mut bb = Aabb::EMPTY;

        while let Some(ei) = queue.pop_front() {
            let (u, v) = boundary_edges[ei];
            edge_count += 1;
            if let (Some(&pu), Some(&pv)) = (world_pts.get(u as usize), world_pts.get(v as usize)) {
                sum += (pu + pv) * 0.5;
                bb.expand_point(pu);
                bb.expand_point(pv);
            }
            for vert in [u, v] {
                if let Some(adj) = vert_to_edges.get(&vert) {
                    for &nei in adj {
                        if !visited[nei] {
                            visited[nei] = true;
                            queue.push_back(nei);
                        }
                    }
                }
            }
        }
        if edge_count > 0 {
            let centroid = sum / edge_count as f32;
            let outward_hint = (centroid - mesh_center).normalize_or_zero();
            clusters.push(BoundaryHoleCluster {
                edge_count,
                centroid,
                outward_hint,
                bounds: bb,
            });
        }
    }
    clusters
}

/// Build a world-space `MeshBvh` for occlusion/visibility queries across combined scene geometry.
#[must_use]
pub fn build_world_visibility_bvh(positions: &[Vec3], indices: &[u32]) -> MeshBvh {
    MeshBvh::build(positions, indices)
}

/// Test whether `target_point` (with optional outward surface direction `outward_hint`)
/// is occluded or back-facing from `cam_pos` against `scene_bvh`.
#[must_use]
pub fn is_point_occluded_from_camera(
    scene_bvh: &MeshBvh,
    cam_pos: Vec3,
    target_point: Vec3,
    outward_hint: Option<Vec3>,
) -> bool {
    let to_cam = cam_pos - target_point;
    let dist = to_cam.length();
    if dist < 1e-4 {
        return false;
    }
    let dir_to_cam = to_cam / dist;
    if let Some(hint) = outward_hint
        && hint.length_squared() > 0.25
        && hint.normalize().dot(dir_to_cam) < 0.08
    {
        return true;
    }
    let ray = Ray::new(cam_pos, -dir_to_cam);
    scene_bvh.ray_occluded(&ray, 1e-3, dist * 0.92)
}
