//! Standardized multi-view generation validation pipeline combining multi-angle visual
//! quality analysis with 3D geometric, contact, intersection, and hidden-defect validation.
//!
//! Evaluates front, rear, left/right side, three-quarter, and underside viewpoints under
//! consistent framing and lighting on CPU-only systems (default) or with optional GPU acceleration.

use bleshy_core::{BleshyError, BleshyResult, ObjectId, QualityPreset, ResourceBudgets};
use bleshy_evaluation::{
    ViewVisualMetrics, analyze_view_image, paint_view_status_bar, save_rgba_png,
};
use bleshy_geometry::{
    aabb_signed_clearance, build_world_visibility_bvh, detect_world_boundary_holes,
    is_point_occluded_from_camera, meshes_strictly_intersect, validate_mesh,
};
use bleshy_io::validate_safe_path;
use bleshy_math::{Aabb, LinearColor, Vec3, normalize_safe};
use bleshy_render::{
    BackgroundMode, CpuRasterRenderer, HeadlessRenderer, RenderBackend, RenderConfig,
    RenderPassKind, UnifiedRenderer, compose_contact_sheet,
};
use bleshy_scene::{
    Camera, CameraProjection, ContactSolveReport, InspectionView, Light, LightKind, LightingPreset,
    Scene,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

/// Canonical 6-view evaluation set: primary three-quarter, front, rear, left/right sides, and underside.
pub const STANDARD_VALIDATION_VIEWS: [InspectionView; 6] = [
    InspectionView::ThreeQuarter,
    InspectionView::Front,
    InspectionView::Back,
    InspectionView::Left,
    InspectionView::Right,
    InspectionView::Bottom,
];

/// Configuration for standardized multi-view generation validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiViewEvalConfig {
    /// Square render resolution per view (`64..=1024`, default `256` for fast CPU turnaround).
    pub resolution: u32,
    /// Execution backend (`cpu_only` default for deterministic zero-GPU evaluation; `auto` or `gpu` for GPU acceleration).
    pub backend: RenderBackend,
    /// Viewpoints to evaluate (defaults to ThreeQuarter, Front, Back, Left, Right, Bottom).
    pub views: Vec<InspectionView>,
    /// Camera framing margin multiplier around subject bounds (`1.05..=2.5`, default `1.32`).
    pub frame_margin: f32,
    /// Apply standardized neutral multi-view lighting + underside bounce on the evaluation clone.
    pub normalize_lighting: bool,
    /// Maximum AABB gap in meters still considered connected in the assembly contact graph (default `0.025` m).
    pub contact_tolerance_m: f32,
    /// Minimum penetration depth in meters before flagging an unintended mesh intersection (default `0.02` m).
    pub intersection_min_depth_m: f32,
    /// Minimum AABB overlap fraction of the smaller mesh before running narrow-phase intersection (default `0.15`).
    pub intersection_min_volume_ratio: f32,
    /// Check lowest subject vertex against `ground_y` when no explicit `rests_on` ground constraint exists.
    pub check_grounding: bool,
    /// Expected ground elevation in meters (default `0.0`).
    pub ground_y: f32,
    /// When `false` (default), open boundary edge loops on solids are reported as unsealed holes.
    pub allow_open_surfaces: bool,
    /// Minimum aggregate score (`0..=100`) required to pass (in addition to zero Critical defects).
    pub pass_threshold: f32,
    /// Optional output directory for per-view PNGs, labeled visual contact sheet, and JSON report.
    pub output_dir: Option<PathBuf>,
    /// File name prefix used when `output_dir` is set (default `"multiview"`).
    pub prefix: Option<String>,
    /// Write a combined labeled 3x2 visual contact sheet PNG when `output_dir` is set.
    pub contact_sheet: bool,
}

impl Default for MultiViewEvalConfig {
    fn default() -> Self {
        Self {
            resolution: 256,
            backend: RenderBackend::CpuOnly,
            views: STANDARD_VALIDATION_VIEWS.to_vec(),
            frame_margin: 1.32,
            normalize_lighting: true,
            contact_tolerance_m: 0.025,
            intersection_min_depth_m: 0.02,
            intersection_min_volume_ratio: 0.15,
            check_grounding: true,
            ground_y: 0.0,
            allow_open_surfaces: false,
            pass_threshold: 75.0,
            output_dir: None,
            prefix: None,
            contact_sheet: true,
        }
    }
}

impl MultiViewEvalConfig {
    pub fn validate(&self) -> BleshyResult<()> {
        if !(64..=1024).contains(&self.resolution) {
            return Err(BleshyError::invalid_param(
                "resolution",
                "multi-view resolution must be in 64..=1024 pixels",
            ));
        }
        if self.views.is_empty() || self.views.len() > 7 {
            return Err(BleshyError::invalid_param(
                "views",
                "views must contain 1..=7 inspection viewpoints",
            ));
        }
        if !self.frame_margin.is_finite() || !(1.05..=2.5).contains(&self.frame_margin) {
            return Err(BleshyError::invalid_param(
                "frame_margin",
                "frame_margin must be finite and in 1.05..=2.5",
            ));
        }
        if !self.contact_tolerance_m.is_finite()
            || !(1e-5..=1.0).contains(&self.contact_tolerance_m)
        {
            return Err(BleshyError::invalid_param(
                "contact_tolerance_m",
                "contact_tolerance_m must be finite and in 1e-5..=1.0",
            ));
        }
        if !self.intersection_min_depth_m.is_finite()
            || !(1e-4..=1.0).contains(&self.intersection_min_depth_m)
        {
            return Err(BleshyError::invalid_param(
                "intersection_min_depth_m",
                "intersection_min_depth_m must be finite and in 1e-4..=1.0",
            ));
        }
        if !self.intersection_min_volume_ratio.is_finite()
            || !(0.0..=1.0).contains(&self.intersection_min_volume_ratio)
        {
            return Err(BleshyError::invalid_param(
                "intersection_min_volume_ratio",
                "intersection_min_volume_ratio must be finite and in 0.0..=1.0",
            ));
        }
        if !self.ground_y.is_finite() {
            return Err(BleshyError::invalid_param(
                "ground_y",
                "ground_y must be finite",
            ));
        }
        if !self.pass_threshold.is_finite() || !(0.0..=100.0).contains(&self.pass_threshold) {
            return Err(BleshyError::invalid_param(
                "pass_threshold",
                "pass_threshold must be finite and in 0.0..=100.0",
            ));
        }
        if let Some(ref dir) = self.output_dir {
            validate_safe_path(dir)?;
        }
        if let Some(ref pfx) = self.prefix
            && (pfx.is_empty()
                || pfx.len() > 64
                || !pfx
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        {
            return Err(BleshyError::invalid_param(
                "prefix",
                "prefix must be 1..=64 ASCII alphanumeric, '_' or '-' characters",
            ));
        }
        Ok(())
    }
}

/// Severity level for individual multi-view validation findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiViewDefectSeverity {
    Critical,
    Warning,
    Info,
}

/// Structured failure diagnostic emitted by the multi-view validator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiViewDefect {
    pub code: String,
    pub severity: MultiViewDefectSeverity,
    pub hidden_from_primary: bool,
    pub views: Vec<InspectionView>,
    pub objects: Vec<ObjectId>,
    pub detail: String,
    pub remediation: String,
}

/// Per-view rendering and visual measurement report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewValidationSummary {
    pub view: InspectionView,
    pub render_ms: f64,
    pub metrics: ViewVisualMetrics,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<PathBuf>,
}

/// Detached component detected by 3D assembly connectivity analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetachedComponentInfo {
    pub object_id: ObjectId,
    pub name: String,
    pub nearest_gap_m: f32,
    pub hidden_from_primary: bool,
    pub revealed_by_views: Vec<InspectionView>,
}

/// Unintended mesh-mesh intersection confirmed via broad-phase AABB + narrow-phase BVH.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnintendedIntersectionInfo {
    pub object_a: ObjectId,
    pub name_a: String,
    pub object_b: ObjectId,
    pub name_b: String,
    pub penetration_depth_m: f32,
    pub overlap_volume_ratio: f32,
    pub hidden_from_primary: bool,
    pub revealed_by_views: Vec<InspectionView>,
}

/// Decomposed quality sub-scores summing to `aggregate_score` (`0..=100`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MultiViewScoreBreakdown {
    /// Visual framing, coverage, cohesion, exposure, contrast & cross-view completeness (`0..=25`).
    pub visual_score: f32,
    /// Mesh topology cleanliness & surface sealing (`0..=25`).
    pub geometry_score: f32,
    /// 3D assembly connectivity / absence of detached floating parts (`0..=20`).
    pub assembly_score: f32,
    /// Absence of deep unintended mesh-mesh intersections (`0..=15`).
    pub intersection_score: f32,
    /// Surface-contact constraint satisfaction & grounding accuracy (`0..=15`).
    pub contact_score: f32,
}

/// Complete multi-view generation validation report combining visual, geometric, contact,
/// intersection, and hidden-defect diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiViewEvalReport {
    pub passed: bool,
    pub aggregate_score: f32,
    pub breakdown: MultiViewScoreBreakdown,
    pub backend: String,
    pub adapter_name: String,
    pub total_objects: usize,
    pub total_triangles: usize,
    pub grounding_error_m: f32,
    pub hidden_defect_count: usize,
    pub elapsed_ms: f64,
    pub views: Vec<ViewValidationSummary>,
    pub detached_components: Vec<DetachedComponentInfo>,
    pub unintended_intersections: Vec<UnintendedIntersectionInfo>,
    pub surface_contacts: ContactSolveReport,
    pub defects: Vec<MultiViewDefect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_sheet_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_path: Option<PathBuf>,
}

struct WorldPart {
    id: ObjectId,
    name: String,
    world_positions: Vec<Vec3>,
    indices: Vec<u32>,
    aabb: Aabb,
}

/// Run the standardized multi-view generation validation pipeline on a read-only clone of `scene`.
/// Never mutates the caller's live `scene` (cameras, lights, transforms, or undo history).
pub fn evaluate_scene_multiview(
    source_scene: &Scene,
    budgets: &ResourceBudgets,
    config: &MultiViewEvalConfig,
) -> BleshyResult<MultiViewEvalReport> {
    evaluate_scene_multiview_with_gpu(source_scene, budgets, config, None)
}

/// Run the standardized multi-view generation validation pipeline, reusing an already-initialized
/// persistent `HeadlessRenderer` when `config.backend` requests GPU/Auto execution (avoiding
/// ~250ms per-call Vulkan initialization overhead) and rendering all CPU views in parallel via `rayon`.
pub fn evaluate_scene_multiview_with_gpu(
    source_scene: &Scene,
    budgets: &ResourceBudgets,
    config: &MultiViewEvalConfig,
    gpu_renderer: Option<&mut HeadlessRenderer>,
) -> BleshyResult<MultiViewEvalReport> {
    config.validate()?;
    let t_total = Instant::now();

    let mut eval_scene = source_scene.clone();
    eval_scene.update_world_transforms();

    // 1. Collect all foreground visible subject parts in world space (excluding backdrops/floors).
    let mut parts: Vec<WorldPart> = Vec::new();
    let all_ids: Vec<ObjectId> = eval_scene.objects.keys().copied().collect();
    let mut non_backdrop_exists = false;
    for &oid in &all_ids {
        let obj = &eval_scene.objects[&oid];
        if obj.visible && obj.mesh.is_some() && !is_backdrop_object(obj) {
            non_backdrop_exists = true;
            break;
        }
    }

    let mut total_triangles = 0usize;
    let mut subject_bounds = Aabb::EMPTY;
    let mut combined_positions: Vec<Vec3> = Vec::new();
    let mut combined_indices: Vec<u32> = Vec::new();

    // Collect topology defects per object while gathering world parts.
    let mut defects: Vec<MultiViewDefect> = Vec::new();
    let mut total_bad_tris = 0usize;
    let mut total_non_manifold = 0usize;
    let mut unsealed_holes: Vec<(ObjectId, String, bleshy_geometry::BoundaryHoleCluster)> =
        Vec::new();

    for oid in all_ids {
        let (visible, name, is_bg, world_mat, instances) = {
            let obj = &eval_scene.objects[&oid];
            (
                obj.visible,
                obj.name.clone(),
                is_backdrop_object(obj),
                obj.world_matrix,
                obj.instances.clone(),
            )
        };
        if !visible || (non_backdrop_exists && is_bg) {
            continue;
        }
        let Some(rm) = eval_scene.resolve_object_render_mesh(oid, budgets)? else {
            continue;
        };
        if rm.positions.is_empty() || rm.indices.len() < 3 {
            continue;
        }

        let vrep = validate_mesh(&rm, false);
        total_bad_tris += vrep.stats.degenerate_triangles;
        total_non_manifold += vrep.stats.non_manifold_edges;
        if !vrep.valid || vrep.stats.degenerate_triangles > 0 || vrep.stats.non_manifold_edges > 0 {
            defects.push(MultiViewDefect {
                code: "topology_defect".into(),
                severity: MultiViewDefectSeverity::Critical,
                hidden_from_primary: false,
                views: vec![InspectionView::ThreeQuarter],
                objects: vec![oid],
                detail: format!(
                    "'{name}' has {} degenerate triangles and {} non-manifold edges",
                    vrep.stats.degenerate_triangles, vrep.stats.non_manifold_edges
                ),
                remediation: "run repair_mesh or rebuild the component with manifold geometry"
                    .into(),
            });
        }

        let matrices: Vec<bleshy_math::Mat4> = if instances.is_empty() {
            vec![world_mat]
        } else {
            instances
                .iter()
                .map(|inst| world_mat * inst.to_matrix())
                .collect()
        };

        let mut part_world_pos = Vec::with_capacity(rm.positions.len() * matrices.len());
        let mut part_indices = Vec::with_capacity(rm.indices.len() * matrices.len());
        let mut part_aabb = Aabb::EMPTY;

        for m in &matrices {
            let base = part_world_pos.len() as u32;
            let comb_base = combined_positions.len() as u32;
            for &p in &rm.positions {
                let wp = m.transform_point3(p);
                part_world_pos.push(wp);
                combined_positions.push(wp);
                part_aabb.expand_point(wp);
                subject_bounds.expand_point(wp);
            }
            for &idx in &rm.indices {
                part_indices.push(base + idx);
                combined_indices.push(comb_base + idx);
            }
            if !config.allow_open_surfaces && vrep.stats.boundary_edges > 0 {
                for hole in detect_world_boundary_holes(&rm.positions, &rm.indices, *m) {
                    unsealed_holes.push((oid, name.clone(), hole));
                }
            }
        }

        let tris = part_indices.len() / 3;
        total_triangles += tris;
        parts.push(WorldPart {
            id: oid,
            name,
            world_positions: part_world_pos,
            indices: part_indices,
            aabb: part_aabb,
        });
    }

    if parts.is_empty() || subject_bounds.is_empty() {
        return Err(BleshyError::invalid_param(
            "scene",
            "scene contains no visible mesh geometry to validate",
        ));
    }

    // 2. Consistent camera framing for every requested view + combined scene visibility BVH.
    let mut view_cameras: Vec<(InspectionView, Camera)> = Vec::with_capacity(config.views.len());
    for &view in &config.views {
        let mut cam = Camera {
            name: format!("mv_{view:?}"),
            projection: CameraProjection::Perspective { fov_y_deg: 38.0 },
            ..Camera::default()
        };
        cam.frame_aabb(&subject_bounds, view, config.frame_margin);
        view_cameras.push((view, cam));
    }
    let find_cam = |target: InspectionView| -> Option<&Camera> {
        view_cameras
            .iter()
            .find(|(v, _)| *v == target)
            .map(|(_, c)| c)
    };
    let primary_cam_pos = find_cam(InspectionView::ThreeQuarter)
        .or_else(|| find_cam(InspectionView::Front))
        .or_else(|| view_cameras.first().map(|(_, c)| c))
        .map_or(Vec3::new(2.0, 1.5, 2.5), |c| c.position);

    let scene_bvh = build_world_visibility_bvh(&combined_positions, &combined_indices);

    let revealing_views =
        |point: Vec3, outward_hint: Option<Vec3>| -> (bool, Vec<InspectionView>) {
            let hidden =
                is_point_occluded_from_camera(&scene_bvh, primary_cam_pos, point, outward_hint);
            let mut visible_in = Vec::new();
            for &(view, ref cam) in &view_cameras {
                if !is_point_occluded_from_camera(&scene_bvh, cam.position, point, outward_hint) {
                    visible_in.push(view);
                }
            }
            // Fallback by outward normal direction if center ray was self-occluded inside a concave cavity.
            if visible_in.is_empty()
                && let Some(hint) = outward_hint
                && hint.length_squared() > 0.25
            {
                let h = hint.normalize();
                let mut best: Option<(InspectionView, f32)> = None;
                for &view in &config.views {
                    let d = h.dot(view.direction_from_target());
                    if best.is_none_or(|(_, bd)| d > bd) {
                        best = Some((view, d));
                    }
                }
                if let Some((v, d)) = best
                    && d > 0.2
                {
                    visible_in.push(v);
                }
            }
            (hidden, visible_in)
        };

    // 3. Emit unsealed boundary-hole defects with primary-camera hidden classification.
    let mut hidden_hole_penalty = 0.0_f32;
    let mut visible_hole_penalty = 0.0_f32;
    for (oid, name, hole) in &unsealed_holes {
        let hint = (hole.outward_hint.length_squared() > 0.25).then_some(hole.outward_hint);
        let (hidden, views) = revealing_views(hole.centroid, hint);
        if hidden {
            hidden_hole_penalty += 14.0;
        } else {
            visible_hole_penalty += 8.0;
        }
        defects.push(MultiViewDefect {
            code: "unsealed_boundary_hole".into(),
            severity: if hidden || hole.edge_count >= 4 {
                MultiViewDefectSeverity::Critical
            } else {
                MultiViewDefectSeverity::Warning
            },
            hidden_from_primary: hidden,
            views,
            objects: vec![*oid],
            detail: format!(
                "'{name}' has an unsealed boundary opening ({} open edges) around ({:.2}, {:.2}, {:.2})",
                hole.edge_count, hole.centroid.x, hole.centroid.y, hole.centroid.z
            ),
            remediation: "cap the open surface or run repair_mesh to close boundary holes".into(),
        });
    }

    // 4. 3D assembly connectivity & detached-component detection (BFS over part contact graph).
    let mut detached_components: Vec<DetachedComponentInfo> = Vec::new();
    if parts.len() > 1 {
        let n = parts.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut nearest_gap = vec![f32::INFINITY; n];
        for i in 0..n {
            for j in (i + 1)..n {
                let clr = aabb_signed_clearance(&parts[i].aabb, &parts[j].aabb);
                nearest_gap[i] = nearest_gap[i].min(clr);
                nearest_gap[j] = nearest_gap[j].min(clr);
                if clr <= config.contact_tolerance_m {
                    adj[i].push(j);
                    adj[j].push(i);
                }
            }
        }
        let mut visited = vec![false; n];
        let mut comps: Vec<Vec<usize>> = Vec::new();
        let mut q = VecDeque::new();
        for start in 0..n {
            if visited[start] {
                continue;
            }
            visited[start] = true;
            q.push_back(start);
            let mut comp = Vec::new();
            while let Some(u) = q.pop_front() {
                comp.push(u);
                for &v in &adj[u] {
                    if !visited[v] {
                        visited[v] = true;
                        q.push_back(v);
                    }
                }
            }
            comps.push(comp);
        }
        if comps.len() > 1 {
            // Main body = component with largest total volume (tie-break: part count, then index).
            let main_idx = comps
                .iter()
                .enumerate()
                .max_by(|(_, ca), (_, cb)| {
                    let va: f32 = ca.iter().map(|&i| parts[i].aabb.volume()).sum();
                    let vb: f32 = cb.iter().map(|&i| parts[i].aabb.volume()).sum();
                    va.total_cmp(&vb).then_with(|| ca.len().cmp(&cb.len()))
                })
                .map_or(0, |(idx, _)| idx);

            for (ci, comp) in comps.iter().enumerate() {
                if ci == main_idx {
                    continue;
                }
                for &pi in comp {
                    let p = &parts[pi];
                    let gap = nearest_gap[pi].max(0.0);
                    let center = p.aabb.center();
                    let (hidden, views) = revealing_views(center, None);
                    detached_components.push(DetachedComponentInfo {
                        object_id: p.id,
                        name: p.name.clone(),
                        nearest_gap_m: gap,
                        hidden_from_primary: hidden,
                        revealed_by_views: views.clone(),
                    });
                    defects.push(MultiViewDefect {
                        code: "detached_component".into(),
                        severity: MultiViewDefectSeverity::Critical,
                        hidden_from_primary: hidden,
                        views,
                        objects: vec![p.id],
                        detail: format!(
                            "part '{}' is detached/floating {:.3}m from the nearest connected component",
                            p.name, gap
                        ),
                        remediation:
                            "attach with rests_on/flush_to contact constraint or move into contact"
                                .into(),
                    });
                }
            }
        }
    }

    // 5. Unintended mesh-mesh intersection detection (AABB broad phase + BVH narrow phase).
    let mut unintended_intersections: Vec<UnintendedIntersectionInfo> = Vec::new();
    for i in 0..parts.len() {
        for j in (i + 1)..parts.len() {
            let a = &parts[i];
            let b = &parts[j];
            let ox = a.aabb.max.x.min(b.aabb.max.x) - a.aabb.min.x.max(b.aabb.min.x);
            let oy = a.aabb.max.y.min(b.aabb.max.y) - a.aabb.min.y.max(b.aabb.min.y);
            let oz = a.aabb.max.z.min(b.aabb.max.z) - a.aabb.min.z.max(b.aabb.min.z);
            if ox <= config.intersection_min_depth_m
                || oy <= config.intersection_min_depth_m
                || oz <= config.intersection_min_depth_m
            {
                continue;
            }
            let pen_depth = ox.min(oy).min(oz);
            let inter_vol = ox * oy * oz;
            let min_vol = a.aabb.volume().min(b.aabb.volume()).max(1e-9);
            let vol_ratio = (inter_vol / min_vol).clamp(0.0, 1.0);
            if vol_ratio < config.intersection_min_volume_ratio {
                continue;
            }
            // Confirm genuine triangle-level mesh intersection (eliminates concave/hollow AABB false positives).
            if !meshes_strictly_intersect(
                &a.world_positions,
                &a.indices,
                &b.world_positions,
                &b.indices,
            ) {
                continue;
            }
            let inter_center = Vec3::new(
                0.5 * (a.aabb.min.x.max(b.aabb.min.x) + a.aabb.max.x.min(b.aabb.max.x)),
                0.5 * (a.aabb.min.y.max(b.aabb.min.y) + a.aabb.max.y.min(b.aabb.max.y)),
                0.5 * (a.aabb.min.z.max(b.aabb.min.z) + a.aabb.max.z.min(b.aabb.max.z)),
            );
            let (hidden, views) = revealing_views(inter_center, None);
            unintended_intersections.push(UnintendedIntersectionInfo {
                object_a: a.id,
                name_a: a.name.clone(),
                object_b: b.id,
                name_b: b.name.clone(),
                penetration_depth_m: pen_depth,
                overlap_volume_ratio: vol_ratio,
                hidden_from_primary: hidden,
                revealed_by_views: views.clone(),
            });
            defects.push(MultiViewDefect {
                code: "unintended_intersection".into(),
                severity: if vol_ratio >= 0.30 || pen_depth >= 0.08 {
                    MultiViewDefectSeverity::Critical
                } else {
                    MultiViewDefectSeverity::Warning
                },
                hidden_from_primary: hidden,
                views,
                objects: vec![a.id, b.id],
                detail: format!(
                    "'{}' and '{}' penetrate by {:.3}m ({:.0}% of smaller part volume)",
                    a.name,
                    b.name,
                    pen_depth,
                    vol_ratio * 100.0
                ),
                remediation: "separate intersecting components or apply flush_to / rests_on contact constraints".into(),
            });
        }
    }

    // 6. Surface-contact validation (reusing P0 scene-graph contact constraint evaluator) + grounding.
    let surface_contacts = eval_scene.evaluate_contact_constraints(budgets, None)?;
    let mut contact_violations = 0usize;
    for st in &surface_contacts.statuses {
        if !st.satisfied {
            contact_violations += 1;
            let pos = eval_scene
                .objects
                .get(&st.subject)
                .map_or(subject_bounds.center(), |o| {
                    o.world_matrix.w_axis.truncate()
                });
            let (hidden, views) = revealing_views(pos, None);
            defects.push(MultiViewDefect {
                code: "surface_contact_violation".into(),
                severity: MultiViewDefectSeverity::Critical,
                hidden_from_primary: hidden,
                views,
                objects: vec![st.subject],
                detail: format!(
                    "surface-contact constraint '{}' is violated (residual={:.4}m > tol={:.4}m)",
                    st.constraint_id,
                    st.residual.unwrap_or(0.0),
                    st.tolerance
                ),
                remediation: "run solve_contact_constraints to restore surface contact".into(),
            });
        }
    }
    for cf in &surface_contacts.conflicts {
        contact_violations += 1;
        defects.push(MultiViewDefect {
            code: "surface_contact_conflict".into(),
            severity: MultiViewDefectSeverity::Critical,
            hidden_from_primary: false,
            views: vec![InspectionView::ThreeQuarter],
            objects: cf.objects.clone(),
            detail: cf.message.clone(),
            remediation: cf
                .remediation
                .clone()
                .unwrap_or_else(|| "resolve conflicting surface-contact constraints".into()),
        });
    }

    let grounding_error_m = (subject_bounds.min.y - config.ground_y).abs();
    if config.check_grounding && grounding_error_m > config.contact_tolerance_m {
        let ground_pt = Vec3::new(
            subject_bounds.center().x,
            subject_bounds.min.y,
            subject_bounds.center().z,
        );
        let (hidden, views) = revealing_views(ground_pt, Some(Vec3::NEG_Y));
        defects.push(MultiViewDefect {
            code: "ungrounded_assembly".into(),
            severity: if grounding_error_m > 0.10 {
                MultiViewDefectSeverity::Critical
            } else {
                MultiViewDefectSeverity::Warning
            },
            hidden_from_primary: hidden,
            views: if views.is_empty() {
                vec![InspectionView::Front, InspectionView::Bottom]
            } else {
                views
            },
            objects: Vec::new(),
            detail: format!(
                "assembly lowest surface y={:.3}m deviates from ground_y={:.3}m by {:.3}m",
                subject_bounds.min.y, config.ground_y, grounding_error_m
            ),
            remediation: "ground the base component with rests_on ground_y=0.0".into(),
        });
    }

    // 7. Standardized multi-view rendering (parallel CPU-first default, or persistent GPU pool).
    if config.normalize_lighting {
        apply_multiview_inspection_lighting(&mut eval_scene);
    }

    let mut rcfg = RenderConfig::from_preset(QualityPreset::Preview);
    rcfg.width = config.resolution;
    rcfg.height = config.resolution;
    rcfg.pass = RenderPassKind::FinalColor;
    rcfg.background = BackgroundMode::Transparent;

    let (backend_label, adapter_name, rendered_views) = match config.backend {
        RenderBackend::CpuOnly => {
            let cpu = CpuRasterRenderer::new(budgets.clone());
            let raw_views = cpu.render_views_parallel(&eval_scene, &view_cameras, &rcfg)?;
            let views: Vec<_> = raw_views
                .into_iter()
                .map(|(view, img, render_ms)| {
                    let metrics = analyze_view_image(&img);
                    (view, img, metrics, render_ms)
                })
                .collect();
            (
                "cpu_tile_raster".to_string(),
                cpu.adapter_name().to_string(),
                views,
            )
        }
        RenderBackend::Gpu | RenderBackend::Auto => {
            if let Some(gpu) = gpu_renderer {
                let mut views = Vec::with_capacity(config.views.len());
                for &(view, ref cam) in &view_cameras {
                    eval_scene
                        .cameras
                        .insert(eval_scene.active_camera.clone(), cam.clone());
                    let t_view = Instant::now();
                    let (img, _meta) = gpu.render_scene(&mut eval_scene, &rcfg, budgets)?;
                    let metrics = analyze_view_image(&img);
                    let render_ms = t_view.elapsed().as_secs_f64() * 1000.0;
                    views.push((view, img, metrics, render_ms));
                }
                (
                    "gpu_wgpu".to_string(),
                    gpu.ctx.adapter_info.name.clone(),
                    views,
                )
            } else {
                let mut renderer = UnifiedRenderer::new(config.backend, budgets.clone())?;
                let label = renderer.backend_label().to_string();
                let adapter = renderer.adapter_name().to_string();
                let mut views = Vec::with_capacity(config.views.len());
                for &(view, ref cam) in &view_cameras {
                    eval_scene
                        .cameras
                        .insert(eval_scene.active_camera.clone(), cam.clone());
                    let t_view = Instant::now();
                    let (img, _meta) =
                        renderer.render_scene_rgba(&mut eval_scene, &rcfg, budgets)?;
                    let metrics = analyze_view_image(&img);
                    let render_ms = t_view.elapsed().as_secs_f64() * 1000.0;
                    views.push((view, img, metrics, render_ms));
                }
                (label, adapter, views)
            }
        }
    };

    // 8. Cross-view visual consistency & hidden visual defect diagnostics.
    let front_cov = rendered_views
        .iter()
        .find(|(v, _, _, _)| *v == InspectionView::Front)
        .map(|(_, _, m, _)| m.foreground_coverage);
    let primary_components = rendered_views
        .iter()
        .find(|(v, _, _, _)| *v == InspectionView::ThreeQuarter)
        .or_else(|| {
            rendered_views
                .iter()
                .find(|(v, _, _, _)| *v == InspectionView::Front)
        })
        .map_or(1, |(_, _, m, _)| m.silhouette_components);

    let mut cross_view_penalty = 0.0_f32;
    for &(view, _, ref m, _) in &rendered_views {
        let is_non_primary = !matches!(view, InspectionView::ThreeQuarter | InspectionView::Front);
        if m.foreground_coverage < 0.025 {
            cross_view_penalty += 12.0;
            defects.push(MultiViewDefect {
                code: "incomplete_view_surface".into(),
                severity: MultiViewDefectSeverity::Critical,
                hidden_from_primary: is_non_primary,
                views: vec![view],
                objects: Vec::new(),
                detail: format!(
                    "{view:?} view has near-empty visible geometry ({:.1}% foreground coverage)",
                    m.foreground_coverage * 100.0
                ),
                remediation: "verify outward face winding and cap missing rear/underside panels"
                    .into(),
            });
        } else if view == InspectionView::Back
            && let Some(fc) = front_cov
            && fc > 0.08
            && m.foreground_coverage < fc * 0.45
        {
            cross_view_penalty += 10.0;
            defects.push(MultiViewDefect {
                code: "incomplete_view_surface".into(),
                severity: MultiViewDefectSeverity::Critical,
                hidden_from_primary: true,
                views: vec![InspectionView::Back],
                objects: Vec::new(),
                detail: format!(
                    "rear view covers only {:.1}% vs {:.1}% on front (incomplete or hollow back)",
                    m.foreground_coverage * 100.0,
                    fc * 100.0
                ),
                remediation: "close rear faces with outward normals so the back is solid".into(),
            });
        }
        if m.framing_clipped {
            defects.push(MultiViewDefect {
                code: "framing_clipped".into(),
                severity: MultiViewDefectSeverity::Warning,
                hidden_from_primary: is_non_primary,
                views: vec![view],
                objects: Vec::new(),
                detail: format!("{view:?} view silhouette clips against the frame boundary"),
                remediation: "increase frame_margin or inspect outlier vertices".into(),
            });
        }
        if is_non_primary
            && m.silhouette_components > primary_components.max(1)
            && m.largest_component_fraction < 0.96
            && detached_components.is_empty()
        {
            cross_view_penalty += 4.0;
            defects.push(MultiViewDefect {
                code: "fragmented_silhouette".into(),
                severity: MultiViewDefectSeverity::Warning,
                hidden_from_primary: true,
                views: vec![view],
                objects: Vec::new(),
                detail: format!(
                    "{view:?} view reveals {} disconnected silhouette islands (primary showed {})",
                    m.silhouette_components, primary_components
                ),
                remediation: "inspect thin or disconnected features visible from this angle".into(),
            });
        }
        if m.overexposed_fraction > 0.25 {
            defects.push(MultiViewDefect {
                code: "overexposed_view".into(),
                severity: MultiViewDefectSeverity::Warning,
                hidden_from_primary: is_non_primary,
                views: vec![view],
                objects: Vec::new(),
                detail: format!(
                    "{view:?} view has {:.1}% overexposed foreground pixels",
                    m.overexposed_fraction * 100.0
                ),
                remediation: "reduce material albedo brightness, emission, or light intensity"
                    .into(),
            });
        }
    }

    // 9. Compute decomposed aggregate quality scores (0..=100).
    let mean_view_visual = if rendered_views.is_empty() {
        0.0
    } else {
        rendered_views
            .iter()
            .map(|(_, _, m, _)| m.visual_score)
            .sum::<f32>()
            / rendered_views.len() as f32
    };
    let visual_score = ((mean_view_visual * 0.25) - cross_view_penalty).clamp(0.0, 25.0);

    let geom_pen = (total_bad_tris as f32 * 0.6
        + total_non_manifold as f32 * 0.9
        + hidden_hole_penalty
        + visible_hole_penalty)
        .min(25.0);
    let geometry_score = (25.0 - geom_pen).clamp(0.0, 25.0);

    let assembly_pen = (detached_components.len() as f32 * 10.0).min(20.0);
    let assembly_score = (20.0 - assembly_pen).clamp(0.0, 20.0);

    let inter_pen: f32 = unintended_intersections
        .iter()
        .map(|i| 6.0 + i.overlap_volume_ratio * 9.0)
        .sum::<f32>()
        .min(15.0);
    let intersection_score = (15.0 - inter_pen).clamp(0.0, 15.0);

    let mut contact_pen = (contact_violations as f32 * 7.5).min(15.0);
    if config.check_grounding && grounding_error_m > config.contact_tolerance_m {
        contact_pen = (contact_pen + (grounding_error_m * 15.0).min(8.0)).min(15.0);
    }
    let contact_score = (15.0 - contact_pen).clamp(0.0, 15.0);

    let breakdown = MultiViewScoreBreakdown {
        visual_score,
        geometry_score,
        assembly_score,
        intersection_score,
        contact_score,
    };
    let aggregate_score =
        (visual_score + geometry_score + assembly_score + intersection_score + contact_score)
            .clamp(0.0, 100.0);

    defects.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.hidden_from_primary.cmp(&a.hidden_from_primary))
            .then_with(|| a.code.cmp(&b.code))
    });

    let hidden_defect_count = defects.iter().filter(|d| d.hidden_from_primary).count();
    let has_critical = defects
        .iter()
        .any(|d| d.severity == MultiViewDefectSeverity::Critical);
    let passed = !has_critical && aggregate_score >= config.pass_threshold;

    // 10. Optionally save individual view PNGs, status-annotated contact sheet, and JSON report.
    let mut view_summaries = Vec::with_capacity(rendered_views.len());
    let mut contact_sheet_path = None;
    let mut report_path = None;

    if let Some(ref out_dir) = config.output_dir {
        std::fs::create_dir_all(out_dir)?;
        let prefix = config.prefix.as_deref().unwrap_or("multiview");
        let mut sheet_tiles = Vec::with_capacity(rendered_views.len());

        for (view, mut img, metrics, render_ms) in rendered_views {
            let slug = view_slug(view);
            let p = out_dir.join(format!("{prefix}_{slug}.png"));
            save_rgba_png(&img, &p)?;

            // Annotate tile copy for the contact sheet with green/amber/red status bar.
            let view_has_crit = defects.iter().any(|d| {
                d.severity == MultiViewDefectSeverity::Critical && d.views.contains(&view)
            });
            let view_has_warn = defects
                .iter()
                .any(|d| d.severity == MultiViewDefectSeverity::Warning && d.views.contains(&view));
            let bar_rgb = if view_has_crit {
                [220, 62, 62]
            } else if view_has_warn {
                [235, 168, 52]
            } else {
                [56, 186, 114]
            };
            paint_view_status_bar(&mut img, bar_rgb);
            sheet_tiles.push(img);

            view_summaries.push(ViewValidationSummary {
                view,
                render_ms,
                metrics,
                output_path: Some(p),
            });
        }

        if config.contact_sheet && !sheet_tiles.is_empty() {
            let cols = if sheet_tiles.len() <= 2 {
                sheet_tiles.len() as u32
            } else {
                3
            };
            let sheet = compose_contact_sheet(&sheet_tiles, cols, 8);
            let sp = out_dir.join(format!("{prefix}_contact_sheet.png"));
            save_rgba_png(&sheet, &sp)?;
            contact_sheet_path = Some(sp);
        }
        report_path = Some(out_dir.join(format!("{prefix}_report.json")));
    } else {
        for (view, _, metrics, render_ms) in rendered_views {
            view_summaries.push(ViewValidationSummary {
                view,
                render_ms,
                metrics,
                output_path: None,
            });
        }
    }

    let report = MultiViewEvalReport {
        passed,
        aggregate_score,
        breakdown,
        backend: backend_label,
        adapter_name,
        total_objects: parts.len(),
        total_triangles,
        grounding_error_m,
        hidden_defect_count,
        elapsed_ms: t_total.elapsed().as_secs_f64() * 1000.0,
        views: view_summaries,
        detached_components,
        unintended_intersections,
        surface_contacts,
        defects,
        contact_sheet_path,
        report_path: report_path.clone(),
    };

    if let Some(ref rp) = report_path {
        std::fs::write(rp, serde_json::to_string_pretty(&report)?)?;
    }

    Ok(report)
}

fn apply_multiview_inspection_lighting(scene: &mut Scene) {
    scene.apply_lighting_preset(LightingPreset::NeutralInspection);
    // Add soft upward bounce light so the underside (`Bottom`) view is evenly readable
    // without distorting upper-hemisphere shading or casting harsh shadows.
    scene.lights.push(Light {
        name: "underside_bounce".into(),
        kind: LightKind::Directional {
            direction: normalize_safe(Vec3::new(0.22, 0.92, 0.32), Vec3::Y),
        },
        color: LinearColor::rgb(0.92, 0.94, 0.98),
        intensity: 1.05,
        casts_shadows: false,
        enabled: true,
    });
}

fn is_backdrop_object(obj: &bleshy_scene::SceneObject) -> bool {
    let low = obj.name.to_ascii_lowercase();
    low.contains("studio_floor")
        || low.contains("backdrop")
        || obj.metadata.get("role").is_some_and(|r| r == "backdrop")
}

fn view_slug(view: InspectionView) -> &'static str {
    match view {
        InspectionView::Front => "front",
        InspectionView::Back => "back",
        InspectionView::Left => "left",
        InspectionView::Right => "right",
        InspectionView::Top => "top",
        InspectionView::Bottom => "bottom",
        InspectionView::ThreeQuarter => "three_quarter",
    }
}
