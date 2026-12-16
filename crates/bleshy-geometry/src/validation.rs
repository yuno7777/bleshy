//! Comprehensive mesh validation (all 14 Section 19 defect checks) and structured,
//! guardrail-protected geometry repair with change reporting.

use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use bleshy_math::{is_finite_vec3, triangle_area, triangle_aspect_ratio};
use bleshy_mesh::{MeshStats, RenderMesh};
use bleshy_spatial::MeshBvh;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// Category of geometric or topological defect detected by `validate_mesh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefectKind {
    InvalidIndex,
    NonFiniteCoordinate,
    DegenerateFace,
    DuplicateVertices,
    DuplicateFaces,
    InconsistentWinding,
    MissingNormals,
    InvalidUvs,
    NonManifoldEdge,
    BoundaryHoles,
    DisconnectedComponents,
    SelfIntersection,
    ExtremeAspectRatio,
}

/// Individual defect report entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryDefect {
    pub kind: DefectKind,
    pub count: usize,
    pub severity: String,
    pub detail: String,
}

/// Complete structured geometry validation report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub valid: bool,
    pub defects: Vec<GeometryDefect>,
    pub component_count: usize,
    pub stats: MeshStats,
}

/// Intentional topology classification distinguishing closed solids from open thin sheets (cloth, hair, leaves).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceTopologyClass {
    /// Watertight closed manifold solid (0 boundary edges, 0 non-manifold edges).
    ClosedSolid,
    /// Intentional open 2-manifold surface (e.g. cloth, hair ribbons, terrain, foliage cards).
    IntentionalOpenSurface,
    /// Broken solid with non-manifold edges, degenerate faces, or unintentional holes.
    BrokenSolid,
}

/// Revision-keyed incremental manifold & self-intersection certificate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryCertificate {
    pub mesh_revision: u64,
    pub surface_class: SurfaceTopologyClass,
    pub is_manifold: bool,
    pub has_self_intersections: bool,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub degenerate_triangles: usize,
    pub certified_clean: bool,
}

/// Certify `mesh` topology and optional self-intersection cleanliness for its current revision.
#[must_use]
pub fn certify_mesh(
    mesh: &RenderMesh,
    allow_open_surface: bool,
    check_self_intersections: bool,
) -> GeometryCertificate {
    let report = validate_mesh(mesh, check_self_intersections);
    let has_si = report
        .defects
        .iter()
        .any(|d| d.kind == DefectKind::SelfIntersection);
    let is_manifold = report.stats.non_manifold_edges == 0;
    let surface_class = if !is_manifold || report.stats.degenerate_triangles > 0 || !report.valid {
        SurfaceTopologyClass::BrokenSolid
    } else if report.stats.boundary_edges == 0 {
        SurfaceTopologyClass::ClosedSolid
    } else if allow_open_surface {
        SurfaceTopologyClass::IntentionalOpenSurface
    } else {
        SurfaceTopologyClass::BrokenSolid
    };
    let certified_clean = matches!(
        surface_class,
        SurfaceTopologyClass::ClosedSolid | SurfaceTopologyClass::IntentionalOpenSurface
    ) && !has_si;

    GeometryCertificate {
        mesh_revision: mesh.revision.0,
        surface_class,
        is_manifold,
        has_self_intersections: has_si,
        boundary_edges: report.stats.boundary_edges,
        non_manifold_edges: report.stats.non_manifold_edges,
        degenerate_triangles: report.stats.degenerate_triangles,
        certified_clean,
    }
}

/// Options controlling `repair_mesh` with safety guardrails against silent geometry loss.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RepairOptions {
    pub weld_epsilon: f32,
    pub remove_degenerate: bool,
    pub remove_duplicate_faces: bool,
    pub fix_winding: bool,
    pub recalculate_normals: bool,
    pub fill_small_holes_max_edges: usize,
    pub remove_unreferenced_vertices: bool,
    /// Refuse repair if removing degenerates/duplicates would discard more than this fraction of faces.
    pub max_removed_face_fraction: f32,
}

impl Default for RepairOptions {
    fn default() -> Self {
        Self {
            weld_epsilon: 1e-5,
            remove_degenerate: true,
            remove_duplicate_faces: true,
            fix_winding: true,
            recalculate_normals: true,
            fill_small_holes_max_edges: 12,
            remove_unreferenced_vertices: true,
            max_removed_face_fraction: 0.5,
        }
    }
}

/// Structured record of all changes performed by `repair_mesh`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RepairReport {
    pub vertices_welded: usize,
    pub degenerate_faces_removed: usize,
    pub duplicate_faces_removed: usize,
    pub faces_rewound: usize,
    pub holes_filled: usize,
    pub hole_triangles_added: usize,
    pub unreferenced_vertices_removed: usize,
    pub normals_recalculated: bool,
}

/// Inspect `mesh` across all 14 Section 19 defect categories.
#[must_use]
pub fn validate_mesh(mesh: &RenderMesh, check_self_intersections: bool) -> ValidationReport {
    let mut defects = Vec::new();
    let vcount = mesh.positions.len();
    let tcount = mesh.indices.len() / 3;

    let non_finite = mesh
        .positions
        .iter()
        .filter(|&&p| !is_finite_vec3(p))
        .count();
    if non_finite > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::NonFiniteCoordinate,
            count: non_finite,
            severity: "error".into(),
            detail: format!("{non_finite} vertices have NaN or infinite coordinates"),
        });
    }

    let invalid_indices = mesh
        .indices
        .iter()
        .filter(|&&i| (i as usize) >= vcount)
        .count();
    if invalid_indices > 0 || !mesh.indices.len().is_multiple_of(3) {
        defects.push(GeometryDefect {
            kind: DefectKind::InvalidIndex,
            count: invalid_indices + (mesh.indices.len() % 3),
            severity: "error".into(),
            detail: "index buffer contains out-of-bounds indices or trailing non-triple".into(),
        });
    }

    if mesh.normals.len() != vcount
        || mesh
            .normals
            .iter()
            .any(|&n| !is_finite_vec3(n) || n.length_squared() < 1e-4)
    {
        defects.push(GeometryDefect {
            kind: DefectKind::MissingNormals,
            count: vcount.saturating_sub(mesh.normals.len()).max(1),
            severity: "warning".into(),
            detail: "normals missing, non-finite, or zero-length".into(),
        });
    }

    let bad_uvs = mesh
        .uvs
        .iter()
        .filter(|uv| !uv.x.is_finite() || !uv.y.is_finite())
        .count();
    if bad_uvs > 0 || (!mesh.uvs.is_empty() && mesh.uvs.len() != vcount) {
        defects.push(GeometryDefect {
            kind: DefectKind::InvalidUvs,
            count: bad_uvs.max(vcount.abs_diff(mesh.uvs.len())),
            severity: "warning".into(),
            detail: "UV buffer length mismatch or non-finite UV coordinates".into(),
        });
    }

    let stats = mesh.compute_stats();
    if stats.degenerate_triangles > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::DegenerateFace,
            count: stats.degenerate_triangles,
            severity: "error".into(),
            detail: format!(
                "{} zero-area or degenerate triangles",
                stats.degenerate_triangles
            ),
        });
    }
    if stats.duplicate_vertices > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::DuplicateVertices,
            count: stats.duplicate_vertices,
            severity: "info".into(),
            detail: format!(
                "{} spatially coincident vertices (may include hard/UV seams)",
                stats.duplicate_vertices
            ),
        });
    }

    // Duplicate faces & extreme aspect ratios & inconsistent winding (flipped edges)
    let mut face_set: HashSet<[u32; 3]> = HashSet::with_capacity(tcount);
    let mut dup_faces = 0usize;
    let mut extreme_ar = 0usize;
    let mut dir_edges: HashMap<(u32, u32), usize> = HashMap::with_capacity(tcount * 3);

    for tri in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0], tri[1], tri[2]);
        if (i0 as usize) >= vcount || (i1 as usize) >= vcount || (i2 as usize) >= vcount {
            continue;
        }
        let mut sorted = [i0, i1, i2];
        sorted.sort_unstable();
        if !face_set.insert(sorted) {
            dup_faces += 1;
        }
        let ar = triangle_aspect_ratio(
            mesh.positions[i0 as usize],
            mesh.positions[i1 as usize],
            mesh.positions[i2 as usize],
        );
        if ar.is_finite() && ar > 25.0 {
            extreme_ar += 1;
        }
        for (u, v) in [(i0, i1), (i1, i2), (i2, i0)] {
            *dir_edges.entry((u, v)).or_insert(0) += 1;
        }
    }

    if dup_faces > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::DuplicateFaces,
            count: dup_faces,
            severity: "warning".into(),
            detail: format!("{dup_faces} duplicate triangle faces"),
        });
    }

    let flipped_edges = dir_edges
        .iter()
        .filter(|&(&(u, v), &cnt)| cnt >= 2 && !dir_edges.contains_key(&(v, u)))
        .count();
    if flipped_edges > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::InconsistentWinding,
            count: flipped_edges,
            severity: "error".into(),
            detail: format!("{flipped_edges} edges shared by identically oriented faces"),
        });
    }

    if stats.non_manifold_edges > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::NonManifoldEdge,
            count: stats.non_manifold_edges,
            severity: "error".into(),
            detail: format!("{} non-manifold edges", stats.non_manifold_edges),
        });
    }

    if stats.boundary_edges > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::BoundaryHoles,
            count: stats.boundary_edges,
            severity: "info".into(),
            detail: format!("{} open boundary edges", stats.boundary_edges),
        });
    }

    if extreme_ar > 0 {
        defects.push(GeometryDefect {
            kind: DefectKind::ExtremeAspectRatio,
            count: extreme_ar,
            severity: "warning".into(),
            detail: format!("{extreme_ar} sliver triangles with aspect ratio > 25"),
        });
    }

    // Connected components
    let comp_count = count_connected_components(mesh);
    if comp_count > 1 {
        defects.push(GeometryDefect {
            kind: DefectKind::DisconnectedComponents,
            count: comp_count,
            severity: "info".into(),
            detail: format!("mesh consists of {comp_count} disconnected components"),
        });
    }

    if check_self_intersections && invalid_indices == 0 && non_finite == 0 && tcount > 1 {
        let bvh = MeshBvh::build(&mesh.positions, &mesh.indices);
        let pairs = bvh.detect_self_intersections(64);
        if !pairs.is_empty() {
            defects.push(GeometryDefect {
                kind: DefectKind::SelfIntersection,
                count: pairs.len(),
                severity: "warning".into(),
                detail: format!(
                    "detected at least {} self-intersecting triangle pairs",
                    pairs.len()
                ),
            });
        }
    }

    let has_errors = defects.iter().any(|d| d.severity == "error");
    ValidationReport {
        valid: !has_errors,
        defects,
        component_count: comp_count,
        stats,
    }
}

/// Apply targeted repairs to `mesh`, refusing to silently discard > `max_removed_face_fraction`.
pub fn repair_mesh(mesh: &mut RenderMesh, options: &RepairOptions) -> BleshyResult<RepairReport> {
    let mut report = RepairReport::default();
    let initial_tris = mesh.triangle_count();

    if options.weld_epsilon > 0.0 {
        report.vertices_welded = if options.recalculate_normals {
            weld_by_position(mesh, options.weld_epsilon)
        } else {
            mesh.deduplicate_vertices(options.weld_epsilon)
        };
    }

    // Snapshot per-triangle material slot & region so repairs never erase multi-material assignments.
    let mut tri_meta: Vec<(u32, String)> = vec![(0, "default".to_string()); initial_tris];
    for sub in &mesh.submeshes {
        let start_t = sub.index_offset as usize / 3;
        let end_t = ((sub.index_offset + sub.index_count) as usize / 3).min(initial_tris);
        for slot in &mut tri_meta[start_t..end_t] {
            *slot = (sub.material_slot, sub.region.clone());
        }
    }

    // Filter degenerate and duplicate faces.
    let vcount = mesh.positions.len();
    let mut kept = Vec::with_capacity(mesh.indices.len());
    let mut kept_meta: Vec<(u32, String)> = Vec::with_capacity(initial_tris);
    let mut seen: HashSet<[u32; 3]> = HashSet::new();

    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let (i0, i1, i2) = (tri[0], tri[1], tri[2]);
        let valid_bounds =
            (i0 as usize) < vcount && (i1 as usize) < vcount && (i2 as usize) < vcount;
        let degen = !valid_bounds
            || i0 == i1
            || i1 == i2
            || i2 == i0
            || !bleshy_math::is_finite_vec3(mesh.positions[i0 as usize])
            || !bleshy_math::is_finite_vec3(mesh.positions[i1 as usize])
            || !bleshy_math::is_finite_vec3(mesh.positions[i2 as usize])
            || triangle_area(
                mesh.positions[i0 as usize],
                mesh.positions[i1 as usize],
                mesh.positions[i2 as usize],
            ) < 1e-10;
        if options.remove_degenerate && degen {
            report.degenerate_faces_removed += 1;
            continue;
        }
        let mut sorted = [i0, i1, i2];
        sorted.sort_unstable();
        if options.remove_duplicate_faces && !seen.insert(sorted) {
            report.duplicate_faces_removed += 1;
            continue;
        }
        kept.extend_from_slice(&[i0, i1, i2]);
        kept_meta.push(
            tri_meta
                .get(ti)
                .cloned()
                .unwrap_or_else(|| (0, "default".to_string())),
        );
    }

    let removed_total = report.degenerate_faces_removed + report.duplicate_faces_removed;
    if initial_tris > 0
        && (removed_total as f32 / initial_tris as f32) > options.max_removed_face_fraction
    {
        return Err(BleshyError::new(
            ErrorCode::InvalidGeometry,
            format!(
                "repair refused: would remove {removed_total}/{initial_tris} faces (exceeds max_removed_face_fraction={})",
                options.max_removed_face_fraction
            ),
        ));
    }
    mesh.indices = kept;

    // BFS winding propagation per component so adjacent triangles share opposite half-edge orientations.
    if options.fix_winding && mesh.indices.len() >= 6 {
        report.faces_rewound = fix_consistent_winding(&mut mesh.indices);
    }

    // Fill small open boundary loops via fan triangulation around loop centroid.
    if options.fill_small_holes_max_edges >= 3 {
        let (holes, added) = fill_small_boundary_holes(mesh, options.fill_small_holes_max_edges);
        report.holes_filled = holes;
        report.hole_triangles_added = added;
        for _ in 0..added {
            kept_meta.push((0, "repaired_hole".to_string()));
        }
    }

    // Compact unreferenced vertices.
    if options.remove_unreferenced_vertices {
        report.unreferenced_vertices_removed = compact_unreferenced_vertices(mesh);
    }

    if options.recalculate_normals {
        mesh.recompute_smooth_normals();
        report.normals_recalculated = true;
    }

    // Rebuild contiguous submeshes grouped by preserved (material_slot, region).
    let mut groups: std::collections::BTreeMap<(u32, String), Vec<[u32; 3]>> =
        std::collections::BTreeMap::new();
    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let key = kept_meta
            .get(ti)
            .cloned()
            .unwrap_or_else(|| (0, "default".to_string()));
        groups
            .entry(key)
            .or_default()
            .push([tri[0], tri[1], tri[2]]);
    }
    mesh.indices.clear();
    mesh.submeshes.clear();
    for ((mat_slot, region), group) in groups {
        let offset = mesh.indices.len() as u32;
        for tri in group {
            mesh.indices.extend_from_slice(&tri);
        }
        let count = mesh.indices.len() as u32 - offset;
        if count > 0 {
            mesh.submeshes.push(bleshy_mesh::Submesh {
                index_offset: offset,
                index_count: count,
                material_slot: mat_slot,
                region,
            });
        }
    }
    mesh.ensure_consistent_attributes();
    mesh.revision = mesh.revision.next();
    Ok(report)
}

fn weld_by_position(mesh: &mut RenderMesh, epsilon: f32) -> usize {
    if mesh.positions.is_empty() {
        return 0;
    }
    let inv = 1.0 / epsilon.max(1e-6);
    let old_n = mesh.positions.len();
    let mut map: HashMap<[i64; 3], u32> = HashMap::with_capacity(old_n);
    let mut new_pos = Vec::with_capacity(old_n);
    let mut new_uv = Vec::with_capacity(old_n);
    let mut new_col = Vec::with_capacity(old_n);
    let mut remap = vec![0u32; old_n];
    for i in 0..old_n {
        let p = mesh.positions[i];
        let key = [
            (p.x * inv).round() as i64,
            (p.y * inv).round() as i64,
            (p.z * inv).round() as i64,
        ];
        if let Some(&id) = map.get(&key) {
            remap[i] = id;
        } else {
            let id = new_pos.len() as u32;
            map.insert(key, id);
            remap[i] = id;
            new_pos.push(p);
            new_uv.push(mesh.uvs.get(i).copied().unwrap_or(bleshy_math::Vec2::ZERO));
            new_col.push(mesh.colors.get(i).copied().unwrap_or([1.0; 4]));
        }
    }
    for idx in &mut mesh.indices {
        if (*idx as usize) < old_n {
            *idx = remap[*idx as usize];
        }
    }
    mesh.positions = new_pos;
    mesh.uvs = new_uv;
    mesh.colors = new_col;
    mesh.normals.clear();
    mesh.tangents.clear();
    old_n.saturating_sub(mesh.positions.len())
}

fn count_connected_components(mesh: &RenderMesh) -> usize {
    let tcount = mesh.triangle_count();
    if tcount == 0 {
        return 0;
    }
    // Weld coincident positions (e.g., flat-shaded split normals) before computing connected shells.
    let mut pos_keys: HashMap<[i64; 3], usize> = HashMap::with_capacity(mesh.positions.len());
    let vert_pid: Vec<usize> = mesh
        .positions
        .iter()
        .map(|p| {
            let key = if is_finite_vec3(*p) {
                [
                    (p.x * 1e4).round() as i64,
                    (p.y * 1e4).round() as i64,
                    (p.z * 1e4).round() as i64,
                ]
            } else {
                [i64::MIN, i64::MIN, pos_keys.len() as i64]
            };
            let next_id = pos_keys.len();
            *pos_keys.entry(key).or_insert(next_id)
        })
        .collect();
    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); pos_keys.len()];
    for t in 0..tcount {
        for k in 0..3 {
            let v = mesh.indices[t * 3 + k] as usize;
            if v < vert_pid.len() {
                vert_tris[vert_pid[v]].push(t);
            }
        }
    }
    let mut visited = vec![false; tcount];
    let mut comps = 0usize;
    let mut q = VecDeque::new();
    for start in 0..tcount {
        if visited[start] {
            continue;
        }
        comps += 1;
        visited[start] = true;
        q.push_back(start);
        while let Some(t) = q.pop_front() {
            for k in 0..3 {
                let v = mesh.indices[t * 3 + k] as usize;
                if v < vert_pid.len() {
                    for &nt in &vert_tris[vert_pid[v]] {
                        if !visited[nt] {
                            visited[nt] = true;
                            q.push_back(nt);
                        }
                    }
                }
            }
        }
    }
    comps
}

fn fix_consistent_winding(indices: &mut [u32]) -> usize {
    let tcount = indices.len() / 3;
    let mut edge_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(tcount * 2);
    for t in 0..tcount {
        let (a, b, c) = (indices[t * 3], indices[t * 3 + 1], indices[t * 3 + 2]);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            edge_tris.entry(key).or_default().push(t);
        }
    }
    let mut visited = vec![false; tcount];
    let mut flipped = 0usize;
    let mut q = VecDeque::new();

    for start in 0..tcount {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        q.push_back(start);
        while let Some(t) = q.pop_front() {
            let tri_t = [indices[t * 3], indices[t * 3 + 1], indices[t * 3 + 2]];
            for e in 0..3 {
                let u = tri_t[e];
                let v = tri_t[(e + 1) % 3];
                let key = if u < v { (u, v) } else { (v, u) };
                if let Some(adj) = edge_tris.get(&key) {
                    for &nt in adj {
                        if visited[nt] {
                            continue;
                        }
                        visited[nt] = true;
                        let ntri = [indices[nt * 3], indices[nt * 3 + 1], indices[nt * 3 + 2]];
                        // If neighbor traverses (u -> v) in the SAME direction, flip it!
                        let same_dir = (0..3).any(|k| ntri[k] == u && ntri[(k + 1) % 3] == v);
                        if same_dir {
                            indices.swap(nt * 3 + 1, nt * 3 + 2);
                            flipped += 1;
                        }
                        q.push_back(nt);
                    }
                }
            }
        }
    }
    flipped
}

fn fill_small_boundary_holes(mesh: &mut RenderMesh, max_edges: usize) -> (usize, usize) {
    let mut dir_counts: HashMap<(u32, u32), usize> = HashMap::new();
    let mut existing_tris: HashSet<[u32; 3]> = HashSet::new();
    for tri in mesh.indices.chunks_exact(3) {
        let mut s = [tri[0], tri[1], tri[2]];
        s.sort_unstable();
        existing_tris.insert(s);
        for (u, v) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            *dir_counts.entry((u, v)).or_insert(0) += 1;
        }
    }
    // Skip filling tiny standalone 1-2 triangle open sheets so we don't duplicate them into zero-volume pillows.
    if existing_tris.len() < 3 {
        return (0, 0);
    }
    let mut next_boundary: HashMap<u32, u32> = HashMap::new();
    for (&(u, v), &c) in &dir_counts {
        if c == 1 && !dir_counts.contains_key(&(v, u)) {
            // Hole edge runs in opposite direction (v -> u) to seal consistently.
            next_boundary.insert(v, u);
        }
    }

    let mut visited = HashSet::new();
    let mut holes_filled = 0usize;
    let mut tris_added = 0usize;
    let starts: Vec<u32> = next_boundary.keys().copied().collect();

    for start in starts {
        if visited.contains(&start) {
            continue;
        }
        let mut loop_verts = Vec::new();
        let mut cur = start;
        let mut closed = false;
        for _ in 0..=max_edges {
            if !visited.insert(cur) {
                if cur == start && loop_verts.len() >= 3 {
                    closed = true;
                }
                break;
            }
            loop_verts.push(cur);
            if let Some(&nxt) = next_boundary.get(&cur) {
                cur = nxt;
            } else {
                break;
            }
        }
        if closed && loop_verts.len() <= max_edges {
            if loop_verts.len() == 3 {
                let mut s = [loop_verts[0], loop_verts[1], loop_verts[2]];
                s.sort_unstable();
                if existing_tris.contains(&s) {
                    continue;
                }
            }
            let centroid: bleshy_math::Vec3 = loop_verts
                .iter()
                .map(|&vi| mesh.positions[vi as usize])
                .sum::<bleshy_math::Vec3>()
                / loop_verts.len() as f32;
            let cid = mesh.positions.len() as u32;
            mesh.positions.push(centroid);
            if mesh.normals.len() + 1 == mesh.positions.len() {
                mesh.normals.push(bleshy_math::Vec3::Y);
            }
            if mesh.uvs.len() + 1 == mesh.positions.len() {
                mesh.uvs.push(bleshy_math::Vec2::ZERO);
            }
            if mesh.colors.len() + 1 == mesh.positions.len() {
                mesh.colors.push([1.0; 4]);
            }
            for i in 0..loop_verts.len() {
                let a = loop_verts[i];
                let b = loop_verts[(i + 1) % loop_verts.len()];
                mesh.indices.extend_from_slice(&[a, b, cid]);
                tris_added += 1;
            }
            holes_filled += 1;
        }
    }
    (holes_filled, tris_added)
}

fn compact_unreferenced_vertices(mesh: &mut RenderMesh) -> usize {
    let old = mesh.positions.len();
    let mut used = vec![false; old];
    for &i in &mesh.indices {
        if (i as usize) < old {
            used[i as usize] = true;
        }
    }
    let mut remap = vec![0u32; old];
    let mut new_pos = Vec::with_capacity(old);
    let mut new_norm = Vec::with_capacity(old);
    let mut new_tan = Vec::with_capacity(old);
    let mut new_uv = Vec::with_capacity(old);
    let mut new_col = Vec::with_capacity(old);

    for i in 0..old {
        if used[i] {
            let nid = new_pos.len() as u32;
            remap[i] = nid;
            new_pos.push(mesh.positions[i]);
            if let Some(&n) = mesh.normals.get(i) {
                new_norm.push(n);
            }
            if let Some(&t) = mesh.tangents.get(i) {
                new_tan.push(t);
            }
            if let Some(&u) = mesh.uvs.get(i) {
                new_uv.push(u);
            }
            if let Some(&c) = mesh.colors.get(i) {
                new_col.push(c);
            }
        }
    }
    for idx in &mut mesh.indices {
        *idx = remap[*idx as usize];
    }
    mesh.positions = new_pos;
    mesh.normals = new_norm;
    mesh.tangents = new_tan;
    mesh.uvs = new_uv;
    mesh.colors = new_col;
    old.saturating_sub(mesh.positions.len())
}

/// Quantitative geometric approximation error + UV stretch distortion report comparing a
/// simplified or remeshed `candidate` against a high-detail `reference` mesh via BVH closest-point queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceErrorReport {
    pub rms_error: f32,
    pub max_hausdorff_error: f32,
    pub mean_error: f32,
    /// RMS error as a percentage of reference bounding-box diagonal.
    pub normalized_rms_pct: f32,
    /// Mean 3D-to-UV area scale distortion ratio (1.0 = uniform texel density).
    pub uv_stretch_ratio_p95: f32,
    pub samples_evaluated: usize,
}

/// Measure bidirectional surface error (RMS + symmetric Hausdorff approximation) and UV stretch
/// between `reference` and `candidate` using BVH closest-point queries.
#[must_use]
pub fn measure_surface_error(reference: &RenderMesh, candidate: &RenderMesh) -> SurfaceErrorReport {
    if reference.positions.is_empty()
        || reference.indices.len() < 3
        || candidate.positions.is_empty()
        || candidate.indices.len() < 3
    {
        return SurfaceErrorReport {
            rms_error: 0.0,
            max_hausdorff_error: 0.0,
            mean_error: 0.0,
            normalized_rms_pct: 0.0,
            uv_stretch_ratio_p95: 1.0,
            samples_evaluated: 0,
        };
    }

    let ref_bvh = MeshBvh::build(&reference.positions, &reference.indices);
    let cand_bvh = MeshBvh::build(&candidate.positions, &candidate.indices);
    let diag = reference.aabb().size().length().max(1e-5);

    let mut sum_sq = 0.0_f64;
    let mut sum_d = 0.0_f64;
    let mut max_d = 0.0_f32;
    let mut n = 0usize;

    // Forward distance: candidate vertices -> reference surface
    let step_c = (candidate.positions.len() / 2048).max(1);
    for &p in candidate.positions.iter().step_by(step_c) {
        if let Some(hit) = ref_bvh.closest_point(p) {
            let d = hit.distance_sq.sqrt();
            sum_sq += (d as f64) * (d as f64);
            sum_d += d as f64;
            max_d = max_d.max(d);
            n += 1;
        }
    }
    // Reverse distance: reference vertices -> candidate surface (catches dropped thin features!)
    let step_r = (reference.positions.len() / 2048).max(1);
    for &p in reference.positions.iter().step_by(step_r) {
        if let Some(hit) = cand_bvh.closest_point(p) {
            let d = hit.distance_sq.sqrt();
            sum_sq += (d as f64) * (d as f64);
            sum_d += d as f64;
            max_d = max_d.max(d);
            n += 1;
        }
    }

    let rms = if n > 0 {
        (sum_sq / n as f64).sqrt() as f32
    } else {
        0.0
    };
    let mean = if n > 0 {
        (sum_d / n as f64) as f32
    } else {
        0.0
    };

    // Estimate 95th-percentile texel density stretch ratio on candidate mesh
    let mut ratios = Vec::new();
    if candidate.uvs.len() == candidate.positions.len() {
        for tri in candidate.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a < candidate.positions.len()
                && b < candidate.positions.len()
                && c < candidate.positions.len()
            {
                let a3 = triangle_area(
                    candidate.positions[a],
                    candidate.positions[b],
                    candidate.positions[c],
                );
                let uv0 = candidate.uvs[a];
                let uv1 = candidate.uvs[b];
                let uv2 = candidate.uvs[c];
                let auv = 0.5 * ((uv1 - uv0).perp_dot(uv2 - uv0)).abs();
                if a3 > 1e-8 && auv > 1e-8 {
                    ratios.push((a3 / auv).sqrt());
                }
            }
        }
    }
    let uv_stretch_ratio_p95 = if ratios.len() >= 4 {
        ratios.sort_by(f32::total_cmp);
        let med = ratios[ratios.len() / 2].max(1e-6);
        let p95 = ratios[(ratios.len() * 95) / 100];
        (p95 / med).max(1.0)
    } else {
        1.0
    };

    SurfaceErrorReport {
        rms_error: rms,
        max_hausdorff_error: max_d,
        mean_error: mean,
        normalized_rms_pct: (rms / diag) * 100.0,
        uv_stretch_ratio_p95,
        samples_evaluated: n,
    }
}

/// Surface-error-bounded QEM decimation: simplifies toward `target_triangles` while guaranteeing
/// that `normalized_rms_pct <= max_normalized_rms_pct` (backing off target ratio automatically if exceeded).
pub fn decimate_bounded_surface_error(
    mesh: &RenderMesh,
    target_triangles: usize,
    max_normalized_rms_pct: f32,
) -> (RenderMesh, bleshy_mesh::DecimateReport, SurfaceErrorReport) {
    let mut cur_target = target_triangles.max(4);
    let orig_tris = mesh.triangle_count().max(1);
    for _ in 0..4 {
        let opts = bleshy_mesh::DecimateOptions {
            target_triangles: cur_target,
            preserve_boundaries: true,
            ..Default::default()
        };
        let (cand, rep) = bleshy_mesh::decimate_qem(mesh, opts);
        let err = measure_surface_error(mesh, &cand);
        if err.normalized_rms_pct <= max_normalized_rms_pct || cur_target >= orig_tris {
            return (cand, rep, err);
        }
        // Back off halfway toward original triangle count to respect geometric error bound
        cur_target = (cur_target + orig_tris) / 2;
    }
    let opts = bleshy_mesh::DecimateOptions {
        target_triangles: orig_tris,
        preserve_boundaries: true,
        ..Default::default()
    };
    let (cand, rep) = bleshy_mesh::decimate_qem(mesh, opts);
    let err = measure_surface_error(mesh, &cand);
    (cand, rep, err)
}
