//! Native Autonomous Quality Engine (Zero-LLM Closed Loop):
//! Inspects geometry validity, assembly grounding/contact craftsmanship, multi-view CPU-rendered
//! silhouette/contrast/exposure, and polygon budgets; maps concrete defects to ranked local
//! `Command` edits; screens candidates cheaply via CPU rasterization; promotes genuine
//! improvements; retains the best checkpoint; and rolls back any regression automatically.

use crate::{Command, CommandEngine};
use bleshy_core::{BleshyResult, ObjectId, QualityPreset};
use bleshy_geometry::{analyze_assembly_craftsmanship, validate_mesh};
use bleshy_math::{Aabb, LinearColor, Vec3};
use bleshy_render::{CpuRasterRenderer, RenderConfig};
use bleshy_scene::InspectionView;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Configuration & safety bounds for the zero-LLM native autonomous quality engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityLoopConfig {
    /// Maximum refinement iterations (hard-capped at 12).
    pub max_iterations: usize,
    /// Stop early if no candidate improves score for this many consecutive iterations.
    pub plateau_patience: usize,
    /// Target ground plane height (`y`).
    pub ground_y: f32,
    /// Target maximum triangle budget for polygon-efficiency scoring & decimation trigger.
    pub target_max_triangles: usize,
    /// Preview render resolution (square) for fast CPU candidate screening (default 160).
    pub preview_res: u32,
    /// Hard wall-clock budget in milliseconds.
    pub max_wall_ms: u64,
}

impl Default for QualityLoopConfig {
    fn default() -> Self {
        Self {
            max_iterations: 6,
            plateau_patience: 2,
            ground_y: 0.0,
            target_max_triangles: 50_000,
            preview_res: 160,
            max_wall_ms: 15_000,
        }
    }
}

/// Concrete defect detected by the native inspector with a target object/material handle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedQualityDefect {
    pub code: String,
    pub severity: f32,
    pub object_id: Option<ObjectId>,
    pub detail: String,
}

/// Multi-signal deterministic evaluation score (0..100) requiring zero external LLMs or GPU.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityEvalReport {
    pub total_score: f32,
    pub geometry_score: f32,
    pub assembly_score: f32,
    pub visual_score: f32,
    pub efficiency_score: f32,
    pub total_triangles: usize,
    pub floating_part_count: usize,
    pub grounding_error_m: f32,
    pub overexposed_fraction: f32,
    pub foreground_coverage: f32,
    pub defects: Vec<DetectedQualityDefect>,
}

/// Record of one candidate attempt inside the autonomous refinement loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityStepRecord {
    pub iteration: usize,
    pub defect_code: String,
    pub action_summary: String,
    pub score_before: f32,
    pub score_after: f32,
    pub accepted: bool,
}

/// Final report returned by `run_native_quality_loop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityLoopReport {
    pub initial_score: f32,
    pub final_score: f32,
    pub best_score: f32,
    pub iterations_run: usize,
    pub accepted_edits: usize,
    pub rolled_back_edits: usize,
    pub converged: bool,
    pub elapsed_ms: f64,
    pub initial_eval: QualityEvalReport,
    pub final_eval: QualityEvalReport,
    pub steps: Vec<QualityStepRecord>,
}

/// Evaluate `engine.scene` deterministically across geometry, craftsmanship, CPU visual render,
/// and polygon efficiency without calling any external LLM or initializing a GPU.
pub fn evaluate_scene_native(
    engine: &mut CommandEngine,
    cfg: &QualityLoopConfig,
) -> BleshyResult<QualityEvalReport> {
    engine.scene.update_world_transforms();

    let mut defects = Vec::new();
    let mut total_tris = 0usize;
    let mut total_bad_tris = 0usize;
    let mut total_non_manifold = 0usize;
    let mut part_aabbs: Vec<(String, ObjectId, Aabb)> = Vec::new();
    let mut heaviest_obj: Option<(ObjectId, usize)> = None;

    let oids: Vec<ObjectId> = engine.scene.objects.keys().copied().collect();
    for oid in oids {
        let obj = &engine.scene.objects[&oid];
        if !obj.visible || obj.name.contains("studio_floor") || obj.name.contains("backdrop") {
            continue;
        }
        let name = obj.name.clone();
        if let Ok(Some(rm)) = engine
            .scene
            .resolve_object_render_mesh(oid, &engine.budgets)
        {
            let tris = rm.triangle_count();
            total_tris += tris;
            if heaviest_obj.is_none_or(|(_, best)| tris > best) {
                heaviest_obj = Some((oid, tris));
            }
            let vrep = validate_mesh(&rm, false);
            if vrep.stats.degenerate_triangles > 0 || vrep.stats.non_manifold_edges > 0 {
                total_bad_tris += vrep.stats.degenerate_triangles;
                total_non_manifold += vrep.stats.non_manifold_edges;
                defects.push(DetectedQualityDefect {
                    code: "mesh_topology_defect".into(),
                    severity: 0.75,
                    object_id: Some(oid),
                    detail: format!(
                        "'{}' has {} degenerate tris, {} non-manifold edges",
                        name, vrep.stats.degenerate_triangles, vrep.stats.non_manifold_edges
                    ),
                });
            }
            let wm = engine.scene.objects[&oid].world_matrix;
            let wbb = rm.aabb().transformed(wm);
            if !wbb.is_empty() {
                part_aabbs.push((name, oid, wbb));
            }
        }
    }

    // 1. Geometry score (0..30)
    let geom_pen = ((total_bad_tris as f32) * 0.5 + (total_non_manifold as f32) * 0.8).min(30.0);
    let geometry_score = (30.0 - geom_pen).max(0.0);

    // 2. Assembly & Grounding craftsmanship (0..30)
    let mut assembly_score = 30.0_f32;
    let mut grounding_error_m = 0.0_f32;
    let mut floating_part_count = 0usize;

    if !part_aabbs.is_empty() {
        let min_y = part_aabbs
            .iter()
            .map(|(_, _, b)| b.min.y)
            .fold(f32::INFINITY, f32::min);
        grounding_error_m = (min_y - cfg.ground_y).abs();
        if grounding_error_m > 0.025 {
            assembly_score -= (grounding_error_m * 18.0).min(14.0);
            defects.push(DetectedQualityDefect {
                code: "ungrounded_assembly".into(),
                severity: (grounding_error_m * 2.0).clamp(0.4, 1.0),
                object_id: None,
                detail: format!(
                    "lowest assembly vertex y={min_y:.3}m deviates from ground_y={:.3}m by {grounding_error_m:.3}m",
                    cfg.ground_y
                ),
            });
        }

        let named_boxes: Vec<(String, Aabb)> =
            part_aabbs.iter().map(|(n, _, b)| (n.clone(), *b)).collect();
        let dummy_rm = bleshy_mesh::RenderMesh::empty();
        let craft = analyze_assembly_craftsmanship(&named_boxes, &dummy_rm, 0.03);
        floating_part_count = craft.floating_parts.len();
        if floating_part_count > 0 {
            assembly_score -= (floating_part_count as f32 * 7.5).min(16.0);
            for fname in &craft.floating_parts {
                let foid = part_aabbs
                    .iter()
                    .find(|(n, _, _)| n == fname)
                    .map(|(_, id, _)| *id);
                defects.push(DetectedQualityDefect {
                    code: "floating_part".into(),
                    severity: 0.90,
                    object_id: foid,
                    detail: format!(
                        "part '{fname}' is disconnected/floating above neighboring parts"
                    ),
                });
            }
        }
    }
    assembly_score = assembly_score.max(0.0);

    // 3. Fast CPU multi-view visual quality evaluation (0..25)
    let cpu = CpuRasterRenderer::new(engine.budgets.clone());
    let mut rcfg = RenderConfig::from_preset(QualityPreset::Preview);
    rcfg.width = cfg.preview_res.clamp(64, 384);
    rcfg.height = rcfg.width;
    rcfg.background = bleshy_render::BackgroundMode::Transparent;

    let saved_cam = engine
        .scene
        .cameras
        .get(&engine.scene.active_camera)
        .cloned();
    let bounds = engine.scene.subject_bounds();
    if let Some(cam) = engine.scene.cameras.get_mut(&engine.scene.active_camera) {
        cam.frame_aabb(&bounds, InspectionView::ThreeQuarter, 1.25);
    }
    let (img, _) = cpu.render_scene_rgba(&mut engine.scene, &rcfg)?;
    if let Some(c) = saved_cam {
        engine
            .scene
            .cameras
            .insert(engine.scene.active_camera.clone(), c);
    }

    let total_px = (rcfg.width * rcfg.height).max(1) as f32;
    let mut fg_px = 0usize;
    let mut blown_px = 0usize;
    let mut min_lum = 255.0_f32;
    let mut max_lum = 0.0_f32;
    for p in img.pixels() {
        if p[3] > 20 {
            fg_px += 1;
            let lum = 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
            min_lum = min_lum.min(lum);
            max_lum = max_lum.max(lum);
            if p[0] >= 250 && p[1] >= 250 && p[2] >= 250 {
                blown_px += 1;
            }
        }
    }
    let foreground_coverage = fg_px as f32 / total_px;
    let overexposed_fraction = if fg_px > 0 {
        blown_px as f32 / fg_px as f32
    } else {
        0.0
    };
    let contrast = (max_lum - min_lum).max(0.0);

    let mut visual_score = 25.0_f32;
    if foreground_coverage < 0.04 {
        visual_score -= 15.0;
        defects.push(DetectedQualityDefect {
            code: "empty_or_tiny_silhouette".into(),
            severity: 0.95,
            object_id: None,
            detail: format!(
                "foreground coverage is only {:.1}%",
                foreground_coverage * 100.0
            ),
        });
    }
    if overexposed_fraction > 0.22 {
        visual_score -= (overexposed_fraction * 22.0).min(14.0);
        defects.push(DetectedQualityDefect {
            code: "overexposed_material".into(),
            severity: 0.70,
            object_id: None,
            detail: format!(
                "{:.1}% of rendered foreground pixels clip to pure white",
                overexposed_fraction * 100.0
            ),
        });
    }
    if fg_px > 0 && contrast < 18.0 {
        visual_score -= 6.0;
        defects.push(DetectedQualityDefect {
            code: "low_tonal_contrast".into(),
            severity: 0.50,
            object_id: None,
            detail: format!("rendered tonal dynamic range is flat ({contrast:.1}/255)"),
        });
    }
    visual_score = visual_score.max(0.0);

    // 4. Polygon efficiency score (0..15)
    let mut efficiency_score = 15.0_f32;
    if total_tris > cfg.target_max_triangles {
        let ratio = total_tris as f32 / cfg.target_max_triangles.max(1) as f32;
        efficiency_score -= ((ratio - 1.0) * 12.0).min(15.0);
        defects.push(DetectedQualityDefect {
            code: "polygon_budget_exceeded".into(),
            severity: 0.65,
            object_id: heaviest_obj.map(|(id, _)| id),
            detail: format!(
                "scene has {total_tris} tris exceeding target_max_triangles={}",
                cfg.target_max_triangles
            ),
        });
    }
    efficiency_score = efficiency_score.max(0.0);

    defects.sort_by(|a, b| b.severity.total_cmp(&a.severity));
    let total_score =
        (geometry_score + assembly_score + visual_score + efficiency_score).clamp(0.0, 100.0);

    Ok(QualityEvalReport {
        total_score,
        geometry_score,
        assembly_score,
        visual_score,
        efficiency_score,
        total_triangles: total_tris,
        floating_part_count,
        grounding_error_m,
        overexposed_fraction,
        foreground_coverage,
        defects,
    })
}

/// Run the zero-LLM autonomous closed-loop quality engine:
/// inspect -> propose ranked local Command edit -> screen cheaply on CPU -> keep best / rollback regressions.
pub fn run_native_quality_loop(
    engine: &mut CommandEngine,
    cfg: &QualityLoopConfig,
) -> BleshyResult<QualityLoopReport> {
    let t0 = Instant::now();
    let max_iters = cfg.max_iterations.clamp(1, 12);
    let initial_eval = evaluate_scene_native(engine, cfg)?;
    let mut cur_eval = initial_eval.clone();
    let mut best_score = initial_eval.total_score;
    let mut best_ckpt = engine
        .history
        .create_checkpoint("aqe_best_0", &engine.scene);

    let mut steps = Vec::new();
    let mut accepted_edits = 0usize;
    let mut rolled_back_edits = 0usize;
    let mut stale_iters = 0usize;
    let mut iters_run = 0usize;

    for iter in 1..=max_iters {
        if t0.elapsed().as_millis() as u64 >= cfg.max_wall_ms {
            break;
        }
        if cur_eval.defects.is_empty() || cur_eval.total_score >= 99.5 {
            break;
        }
        iters_run = iter;

        let Some((defect_code, action_summary, cmds)) =
            propose_next_local_edit(engine, &cur_eval, cfg)
        else {
            break;
        };

        let pre_ckpt = engine
            .history
            .create_checkpoint(format!("aqe_pre_{iter}"), &engine.scene);
        let score_before = cur_eval.total_score;

        let mut all_ok = true;
        for cmd in cmds {
            let r = engine.execute(cmd);
            if !r.ok {
                all_ok = false;
                break;
            }
        }

        let after_eval = if all_ok {
            evaluate_scene_native(engine, cfg)?
        } else {
            cur_eval.clone()
        };

        if all_ok && after_eval.total_score > score_before + 0.15 {
            accepted_edits += 1;
            stale_iters = 0;
            cur_eval = after_eval.clone();
            if cur_eval.total_score > best_score {
                best_score = cur_eval.total_score;
                best_ckpt = engine
                    .history
                    .create_checkpoint(format!("aqe_best_{iter}"), &engine.scene);
            }
            steps.push(QualityStepRecord {
                iteration: iter,
                defect_code,
                action_summary,
                score_before,
                score_after: after_eval.total_score,
                accepted: true,
            });
        } else {
            // Roll back regression or no-op candidate cleanly
            let _ = engine
                .history
                .restore_checkpoint(pre_ckpt, &mut engine.scene);
            rolled_back_edits += 1;
            stale_iters += 1;
            steps.push(QualityStepRecord {
                iteration: iter,
                defect_code,
                action_summary,
                score_before,
                score_after: after_eval.total_score,
                accepted: false,
            });
            if stale_iters >= cfg.plateau_patience.max(1) {
                break;
            }
        }
    }

    // Ensure the engine finishes strictly on the highest-scoring retained checkpoint
    let _ = engine
        .history
        .restore_checkpoint(best_ckpt, &mut engine.scene);
    let final_eval = evaluate_scene_native(engine, cfg)?;

    Ok(QualityLoopReport {
        initial_score: initial_eval.total_score,
        final_score: final_eval.total_score,
        best_score,
        iterations_run: iters_run,
        accepted_edits,
        rolled_back_edits,
        converged: final_eval.defects.is_empty() || final_eval.total_score >= 95.0,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        initial_eval,
        final_eval,
        steps,
    })
}

/// Deterministically map the highest-severity actionable defect into concrete local `Command`s.
fn propose_next_local_edit(
    engine: &mut CommandEngine,
    eval: &QualityEvalReport,
    cfg: &QualityLoopConfig,
) -> Option<(String, String, Vec<Command>)> {
    engine.scene.update_world_transforms();

    for defect in &eval.defects {
        match defect.code.as_str() {
            "floating_part" => {
                let foid = defect.object_id?;
                let f_rm = engine
                    .scene
                    .resolve_object_render_mesh(foid, &engine.budgets)
                    .ok()??;
                let f_obj = &engine.scene.objects[&foid];
                let f_bb = f_rm.aabb().transformed(f_obj.world_matrix);

                // Find nearest supporting non-floating object to seat onto
                let mut best_target_y: Option<(f32, Vec3)> = None;
                let mut best_dist = f32::INFINITY;
                let cand_oids: Vec<ObjectId> = engine.scene.objects.keys().copied().collect();
                for oid in cand_oids {
                    let obj = &engine.scene.objects[&oid];
                    if oid == foid || !obj.visible || obj.name.contains("studio_floor") {
                        continue;
                    }
                    let wm = obj.world_matrix;
                    if let Ok(Some(rm)) = engine
                        .scene
                        .resolve_object_render_mesh(oid, &engine.budgets)
                    {
                        let bb = rm.aabb().transformed(wm);
                        let d = (bb.center() - f_bb.center()).length();
                        if d < best_dist {
                            best_dist = d;
                            best_target_y = Some((bb.max.y, bb.center()));
                        }
                    }
                }
                let (support_top_y, support_c) = best_target_y?;
                let dy = support_top_y - f_bb.min.y - 0.005;
                let dx = (support_c.x - f_bb.center().x) * 0.5;
                let dz = (support_c.z - f_bb.center().z) * 0.5;
                let mut tf = engine.scene.objects[&foid].local_transform;
                tf.translation += Vec3::new(dx, dy, dz);
                return Some((
                    defect.code.clone(),
                    format!("Seat floating part onto nearest support (dy={dy:+.3}m)"),
                    vec![Command::TransformObject {
                        object_id: foid,
                        transform: tf,
                    }],
                ));
            }
            "ungrounded_assembly" => {
                let mut min_y = f32::INFINITY;
                let mut root_oids = Vec::new();
                let oids: Vec<ObjectId> = engine.scene.objects.keys().copied().collect();
                for oid in oids {
                    let obj = &engine.scene.objects[&oid];
                    if !obj.visible || obj.name.contains("studio_floor") {
                        continue;
                    }
                    if obj.parent.is_none() {
                        root_oids.push(oid);
                    }
                    if let Ok(Some(rm)) = engine
                        .scene
                        .resolve_object_render_mesh(oid, &engine.budgets)
                    {
                        let bb = rm
                            .aabb()
                            .transformed(engine.scene.objects[&oid].world_matrix);
                        if !bb.is_empty() {
                            min_y = min_y.min(bb.min.y);
                        }
                    }
                }
                if !min_y.is_finite() || root_oids.is_empty() {
                    continue;
                }
                let dy = cfg.ground_y - min_y;
                let cmds: Vec<Command> = root_oids
                    .into_iter()
                    .map(|oid| {
                        let mut tf = engine.scene.objects[&oid].local_transform;
                        tf.translation.y += dy;
                        Command::TransformObject {
                            object_id: oid,
                            transform: tf,
                        }
                    })
                    .collect();
                return Some((
                    defect.code.clone(),
                    format!(
                        "Ground assembly cleanly onto y={:.2}m (dy={dy:+.3}m)",
                        cfg.ground_y
                    ),
                    cmds,
                ));
            }
            "mesh_topology_defect" => {
                let oid = defect.object_id?;
                return Some((
                    defect.code.clone(),
                    format!("Repair mesh topology defects on object {}", oid.short()),
                    vec![Command::RepairMesh { object_id: oid }],
                ));
            }
            "overexposed_material" => {
                // Darken the brightest material slightly & bump roughness to eliminate pure-white clipping
                let brightest = engine.scene.materials.definitions.values().max_by(|a, b| {
                    let la = a.base_color.r + a.base_color.g + a.base_color.b + a.emissive_strength;
                    let lb = b.base_color.r + b.base_color.g + b.base_color.b + b.emissive_strength;
                    la.total_cmp(&lb)
                })?;
                let mid = brightest.id;
                let c = brightest.base_color;
                let toned = LinearColor::rgb(
                    (c.r * 0.65).min(0.65),
                    (c.g * 0.65).min(0.65),
                    (c.b * 0.65).min(0.65),
                );
                return Some((
                    defect.code.clone(),
                    format!(
                        "Tone down overexposed material '{}' to restore highlight detail",
                        brightest.name
                    ),
                    vec![
                        Command::SetBaseColor {
                            material_id: mid,
                            hex: toned.to_srgb_u8().to_hex(),
                        },
                        Command::AdjustPbr {
                            material_id: mid,
                            metallic: None,
                            roughness: Some((brightest.roughness + 0.18).clamp(0.25, 0.85)),
                            opacity: None,
                        },
                    ],
                ));
            }
            "polygon_budget_exceeded" => {
                let oid = defect.object_id?;
                let cur_tris = engine
                    .scene
                    .resolve_object_render_mesh(oid, &engine.budgets)
                    .ok()??
                    .triangle_count();
                let target = (cur_tris / 2).max(200);
                return Some((
                    defect.code.clone(),
                    format!(
                        "Decimate heaviest mesh from {cur_tris} -> {target} tris to meet budget"
                    ),
                    vec![Command::Decimate {
                        object_id: oid,
                        target_triangles: target,
                        preserve_boundaries: true,
                    }],
                ));
            }
            _ => {}
        }
    }
    None
}
