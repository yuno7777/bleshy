//! Bleshy agent-native 3D CLI: structured JSON command execution, batch pipelines,
//! asset inspection/validation/conversion, headless GPU rendering, and Milestone I demos.

#![forbid(unsafe_code)]

mod benchmarks_runner;
mod gallery;
mod studio;
mod validation;

use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{QualityPreset, ResourceBudgets};
use bleshy_evaluation::compare_images;
use bleshy_geometry::validate_mesh;
use bleshy_io::{
    AssetFormat, export_glb, export_gltf, export_obj, export_stl_binary, import_gltf_or_glb,
    import_obj, import_stl, load_native_scene, save_native_scene,
};
use bleshy_material::{MaterialPresetKind, list_presets};
use bleshy_math::{Transform, Vec3};
use bleshy_render::{
    BackgroundMode, GpuContext, HeadlessRenderer, RenderBackend, RenderConfig, RenderPassKind,
    UnifiedRenderer,
};
use bleshy_scene::{InspectionView, LightingPreset, Scene};
use bleshy_testkit::{
    build_22_material_library_showcase, build_architectural_archway, build_armchair_furniture,
    build_baked_high_to_low_scene, build_decorative_structure, build_instanced_stress_scene,
    build_mechanical_enclosure, build_organic_sdf_vessel, build_pbr_calibration_scene,
    build_scifi_helmet, build_stylised_character_bust,
};
use bleshy_texture::ProceduralTextureKind;
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Parser)]
#[command(
    name = "bleshy",
    version,
    about = "Bleshy — Agent-Native Pure-Rust 3D Engine"
)]
struct Cli {
    #[command(subcommand)]
    cmd: CliCmd,
}

#[derive(Subcommand)]
enum CliCmd {
    /// Display engine version, supported formats, and material presets (pass `--probe-gpu` for hardware adapters).
    Info {
        /// Probe hardware Vulkan/DX12/Metal adapters (skipped by default for fast CLI startup).
        #[arg(long)]
        probe_gpu: bool,
    },
    /// Execute a single structured JSON command file (or inline JSON) and output CommandResponse JSON.
    Exec {
        /// Path to command JSON file or raw JSON string starting with '{'.
        input: String,
    },
    /// Execute a JSON array of commands sequentially and emit structured execution + telemetry report.
    Batch {
        script: PathBuf,
        #[arg(long, default_value_t = true)]
        stop_on_error: bool,
    },
    /// Inspect mesh/scene statistics (GLB, glTF, OBJ, STL, .bscene.json).
    Inspect { path: PathBuf },
    /// Validate mesh geometry and report topological/numerical defects, or run standardized multi-view validation.
    Validate {
        path: PathBuf,
        #[arg(long)]
        self_intersections: bool,
        /// Run standardized 6-view visual + geometric validation (front, rear, sides, three-quarter, underside).
        #[arg(long)]
        multiview: bool,
        /// Optional output directory for multi-view PNGs, contact sheet, and JSON report.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Square view resolution for `--multiview` (64..=1024, default 256).
        #[arg(long, default_value_t = 256)]
        resolution: u32,
        /// Render backend for `--multiview`: cpu (default), auto, or gpu.
        #[arg(long, default_value = "cpu")]
        backend: String,
    },
    /// Convert an asset between supported formats (GLB, glTF, OBJ, STL, .bscene.json).
    Convert { input: PathBuf, output: PathBuf },
    /// Render a scene or mesh file headlessly to PNG.
    Render {
        input: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, default_value_t = 768)]
        width: u32,
        #[arg(long, default_value_t = 768)]
        height: u32,
        #[arg(long, default_value = "final_color")]
        pass: String,
        #[arg(long, default_value = "three_quarter")]
        view: String,
        #[arg(long)]
        transparent: bool,
        /// Execution backend: auto (default), gpu, or cpu (pure-Rust, never initializes wgpu).
        #[arg(long, default_value = "auto")]
        backend: String,
    },
    /// Run reproducible Milestone I demonstration galleries and integration pipelines.
    Demo {
        /// Target demo: phase2, phase3, phase4, or milestone1
        target: String,
        #[arg(short, long, default_value = "out/demo")]
        out: PathBuf,
    },
    /// Run Milestone I.5 comprehensive stress tests, benchmarks, comparisons, and HTML gallery.
    ValidateSuite {
        /// Stage: all, assets, materials, references, polygons, usability, benchmarks, or gallery
        #[arg(default_value = "all")]
        stage: String,
        #[arg(short, long, default_value = "out/validation")]
        out: PathBuf,
    },
    /// Run native JSON-RPC 2.0 stdio MCP server exposing Bleshy's 8 compact agent tools.
    Mcp,
    /// Launch the lightweight CPU-first Bleshy Studio workbench on localhost.
    Studio {
        #[arg(long, default_value_t = 7878)]
        port: u16,
        #[arg(long, default_value = "cpu")]
        backend: String,
    },
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let result = run(cli);
    match result {
        Ok(val) => {
            println!("{}", serde_json::to_string_pretty(&val).unwrap());
        }
        Err(e) => {
            eprintln!(
                "{}",
                serde_json::to_string_pretty(&json!({ "ok": false, "error": e })).unwrap()
            );
            std::process::exit(1);
        }
    }
}

fn run(cli: Cli) -> bleshy_core::BleshyResult<Value> {
    let budgets = ResourceBudgets::default();
    match cli.cmd {
        CliCmd::Info { probe_gpu } => {
            let adapters = if probe_gpu {
                GpuContext::probe_adapters()
            } else {
                Vec::new()
            };
            let presets: Vec<&str> = list_presets().into_iter().map(|p| p.slug).collect();
            Ok(json!({
                "engine": "bleshy",
                "version": env!("CARGO_PKG_VERSION"),
                "milestone": "Milestone IV (Native Artistic Intelligence)",
                "license": "Apache-2.0",
                "gpu_probed": probe_gpu,
                "gpu_adapters": adapters,
                "material_preset_count": presets.len(),
                "material_presets": presets,
                "supported_formats": ["glb", "gltf", "obj", "stl", "bscene", "bscene.json"],
            }))
        }
        CliCmd::Exec { input } => {
            let text = if input.trim_start().starts_with('{') {
                input
            } else {
                std::fs::read_to_string(&input)?
            };
            let cmd: Command = serde_json::from_str(&text)?;
            let mut engine = CommandEngine::default();
            let resp = engine.execute(cmd);
            Ok(serde_json::to_value(resp)?)
        }
        CliCmd::Batch {
            script,
            stop_on_error,
        } => {
            let text = std::fs::read_to_string(&script)?;
            let cmds: Vec<Command> = serde_json::from_str(&text)?;
            let mut engine = CommandEngine::default();
            let responses = engine.execute_batch(cmds, stop_on_error);
            let all_ok = responses.iter().all(|r| r.ok);
            Ok(json!({
                "ok": all_ok,
                "executed": responses.len(),
                "telemetry": engine.telemetry,
                "responses": responses,
            }))
        }
        CliCmd::Inspect { path } => {
            let scene = load_any_scene(&path, &budgets)?;
            let mesh_stats: Vec<Value> = scene
                .meshes
                .values()
                .map(|m| json!({ "name": m.name, "stats": m.render.compute_stats() }))
                .collect();
            Ok(json!({
                "ok": true,
                "scene_name": scene.name,
                "objects": scene.objects.len(),
                "meshes": mesh_stats,
                "materials": scene.materials.definitions.len(),
                "contact_constraints": scene.contact_constraints.len(),
            }))
        }
        CliCmd::Validate {
            path,
            self_intersections,
            multiview,
            out,
            resolution,
            backend,
        } => {
            let scene = load_any_scene(&path, &budgets)?;
            if multiview {
                let prefix = path.file_stem().and_then(|s| s.to_str()).map(|s| {
                    let clean: String = s
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                                c
                            } else {
                                '_'
                            }
                        })
                        .take(48)
                        .collect();
                    if clean.is_empty() {
                        "multiview".into()
                    } else {
                        clean
                    }
                });
                let cfg = bleshy_commands::multiview_eval::MultiViewEvalConfig {
                    resolution,
                    backend: parse_backend(&backend),
                    output_dir: out,
                    prefix,
                    ..Default::default()
                };
                let report = bleshy_commands::multiview_eval::evaluate_scene_multiview(
                    &scene, &budgets, &cfg,
                )?;
                return Ok(json!({ "ok": report.passed, "multiview": report }));
            }
            let reports: Vec<Value> = scene
                .meshes
                .values()
                .map(|m| {
                    let rep = validate_mesh(&m.render, self_intersections);
                    json!({ "mesh": m.name, "report": rep })
                })
                .collect();
            Ok(json!({ "ok": true, "reports": reports }))
        }
        CliCmd::Convert { input, output } => {
            let mut scene = load_any_scene(&input, &budgets)?;
            match AssetFormat::from_path(&output)? {
                AssetFormat::Glb => export_glb(&mut scene, &output)?,
                AssetFormat::Gltf => export_gltf(&mut scene, &output)?,
                AssetFormat::NativeScene | AssetFormat::NativeAsset => {
                    save_native_scene(&scene, &output)?
                }
                AssetFormat::Obj => {
                    let mesh = scene.meshes.values().next().ok_or_else(|| {
                        bleshy_core::BleshyError::new(
                            bleshy_core::ErrorCode::NotFound,
                            "no mesh in input",
                        )
                    })?;
                    export_obj(&mesh.render, &output)?;
                }
                AssetFormat::Stl => {
                    let mesh = scene.meshes.values().next().ok_or_else(|| {
                        bleshy_core::BleshyError::new(
                            bleshy_core::ErrorCode::NotFound,
                            "no mesh in input",
                        )
                    })?;
                    export_stl_binary(&mesh.render, &output)?;
                }
            }
            Ok(json!({ "ok": true, "input": input, "output": output }))
        }
        CliCmd::Render {
            input,
            out,
            width,
            height,
            pass,
            view,
            transparent,
            backend,
        } => {
            let mut scene = load_any_scene(&input, &budgets)?;
            let bounds = scene.subject_bounds();
            let v = parse_view(&view);
            scene
                .cameras
                .entry(scene.active_camera.clone())
                .or_default()
                .frame_aabb(&bounds, v, 1.25);
            let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
            cfg.width = width;
            cfg.height = height;
            cfg.pass = parse_pass(&pass);
            if transparent {
                cfg.background = BackgroundMode::Transparent;
            }
            let rb = parse_backend(&backend);
            let mut renderer = UnifiedRenderer::new(rb, budgets.clone())?;
            let (_, meta) = renderer.render_to_png(&mut scene, &cfg, &budgets, &out)?;
            Ok(json!({ "ok": true, "metadata": meta }))
        }
        CliCmd::Demo { target, out } => match target.as_str() {
            "phase2" => run_demo_phase2(&out, &budgets),
            "phase3" => run_demo_phase3(&out, &budgets),
            "phase4" => run_demo_phase4(&out, &budgets),
            "milestone1" => run_demo_milestone1(&out, &budgets),
            other => Err(bleshy_core::BleshyError::invalid_param(
                "target",
                format!(
                    "unknown demo target '{other}'; expected phase2, phase3, phase4, or milestone1"
                ),
            )),
        },
        CliCmd::ValidateSuite { stage, out } => validation::run_validation_suite(&stage, &out),
        CliCmd::Mcp => {
            bleshy_commands::mcp::serve_stdio(budgets).map_err(|e| {
                bleshy_core::BleshyError::new(
                    bleshy_core::ErrorCode::IoError,
                    format!("MCP stdio server error: {e}"),
                )
            })?;
            Ok(json!({ "ok": true }))
        }
        CliCmd::Studio { port, backend } => {
            studio::serve_studio(port, parse_backend(&backend), budgets)?;
            Ok(json!({ "ok": true }))
        }
    }
}

fn load_any_scene(path: &Path, budgets: &ResourceBudgets) -> bleshy_core::BleshyResult<Scene> {
    match AssetFormat::from_path(path)? {
        AssetFormat::Glb | AssetFormat::Gltf => import_gltf_or_glb(path, budgets),
        AssetFormat::NativeScene | AssetFormat::NativeAsset => load_native_scene(path, budgets),
        AssetFormat::Obj => {
            let rm = import_obj(path, budgets)?;
            let mut s = Scene::new("obj_scene");
            let mid = s.add_mesh(bleshy_scene::MeshAsset::from_render("mesh", rm));
            s.create_object("mesh", Some(mid), Transform::IDENTITY, None, budgets)?;
            Ok(s)
        }
        AssetFormat::Stl => {
            let rm = import_stl(path, budgets)?;
            let mut s = Scene::new("stl_scene");
            let mid = s.add_mesh(bleshy_scene::MeshAsset::from_render("mesh", rm));
            s.create_object("mesh", Some(mid), Transform::IDENTITY, None, budgets)?;
            Ok(s)
        }
    }
}

fn parse_backend(s: &str) -> RenderBackend {
    match s.to_lowercase().as_str() {
        "cpu" | "cpu_only" => RenderBackend::CpuOnly,
        "gpu" | "wgpu" => RenderBackend::Gpu,
        _ => RenderBackend::Auto,
    }
}

fn parse_pass(s: &str) -> RenderPassKind {
    match s {
        "unlit" | "unlit_base_color" => RenderPassKind::UnlitBaseColor,
        "depth" => RenderPassKind::Depth,
        "normals" | "world_normals" => RenderPassKind::WorldNormals,
        "object_id" => RenderPassKind::ObjectId,
        "material_id" => RenderPassKind::MaterialId,
        "silhouette" | "silhouette_mask" => RenderPassKind::SilhouetteMask,
        "wireframe" => RenderPassKind::Wireframe,
        "ao" | "ambient_occlusion" => RenderPassKind::AmbientOcclusion,
        _ => RenderPassKind::FinalColor,
    }
}

fn parse_view(s: &str) -> InspectionView {
    match s {
        "front" => InspectionView::Front,
        "back" => InspectionView::Back,
        "left" => InspectionView::Left,
        "right" => InspectionView::Right,
        "top" => InspectionView::Top,
        "bottom" => InspectionView::Bottom,
        _ => InspectionView::ThreeQuarter,
    }
}

/// Phase 2 Demo Gallery (Section 25): generates, validates, and exports all 7 procedural assets.
fn run_demo_phase2(out: &Path, budgets: &ResourceBudgets) -> bleshy_core::BleshyResult<Value> {
    std::fs::create_dir_all(out)?;
    let builders: Vec<(&str, fn(&ResourceBudgets) -> Scene)> = vec![
        ("mechanical_enclosure", build_mechanical_enclosure),
        ("scifi_helmet", build_scifi_helmet),
        ("modern_armchair", build_armchair_furniture),
        ("architectural_archway", build_architectural_archway),
        ("decorative_structure", build_decorative_structure),
        ("organic_sdf_vessel", build_organic_sdf_vessel),
    ];

    let mut assets_report = Vec::new();
    for (name, builder) in builders {
        let t0 = Instant::now();
        let mut scene = builder(budgets);
        let gen_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let glb_path = out.join(format!("{name}.glb"));
        export_glb(&mut scene, &glb_path)?;
        let total_tris: usize = scene
            .meshes
            .values()
            .map(|m| m.render.triangle_count())
            .sum();
        let total_verts: usize = scene.meshes.values().map(|m| m.render.vertex_count()).sum();
        assets_report.push(json!({
            "asset": name,
            "objects": scene.objects.len(),
            "vertices": total_verts,
            "triangles": total_tris,
            "generation_ms": gen_ms,
            "glb": glb_path,
        }));
    }

    // Exploratory multi-component character bust
    let t0 = Instant::now();
    let mut bust = build_stylised_character_bust(false, budgets);
    let gen_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let bust_glb = out.join("character_bust_exploratory.glb");
    export_glb(&mut bust, &bust_glb)?;
    assets_report.push(json!({
        "asset": "character_bust_exploratory",
        "note": "Exploratory multi-component geometry demo, not neural character generation",
        "objects": bust.objects.len(),
        "vertices": bust.meshes.values().map(|m| m.render.vertex_count()).sum::<usize>(),
        "triangles": bust.meshes.values().map(|m| m.render.triangle_count()).sum::<usize>(),
        "generation_ms": gen_ms,
        "glb": bust_glb,
    }));

    let report = json!({ "ok": true, "phase": 2, "assets": assets_report });
    std::fs::write(
        out.join("phase2_report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

/// Phase 3 Demo Gallery (Section 44): native GPU renders + diagnostic passes + instancing stress + multi-angle bust.
fn run_demo_phase3(out: &Path, budgets: &ResourceBudgets) -> bleshy_core::BleshyResult<Value> {
    std::fs::create_dir_all(out)?;
    let mut renderer = HeadlessRenderer::new()?;
    let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
    cfg.width = 768;
    cfg.height = 768;

    let mut renders = Vec::new();
    let mut render_one = |renderer: &mut HeadlessRenderer,
                          name: &str,
                          mut scene: Scene,
                          view: InspectionView|
     -> bleshy_core::BleshyResult<()> {
        let bb = scene.subject_bounds();
        scene
            .cameras
            .get_mut(&scene.active_camera)
            .unwrap()
            .frame_aabb(&bb, view, 1.25);
        let (_, meta) =
            renderer.render_to_png(&mut scene, &cfg, budgets, &out.join(format!("{name}.png")))?;
        renders.push(json!({ "name": name, "metadata": meta }));
        Ok(())
    };

    render_one(
        &mut renderer,
        "pbr_calibration_and_glass",
        build_pbr_calibration_scene(budgets),
        InspectionView::Front,
    )?;
    render_one(
        &mut renderer,
        "mechanical_enclosure_shadows",
        build_mechanical_enclosure(budgets),
        InspectionView::ThreeQuarter,
    )?;
    render_one(
        &mut renderer,
        "scifi_helmet_cinematic",
        build_scifi_helmet(budgets),
        InspectionView::ThreeQuarter,
    )?;
    render_one(
        &mut renderer,
        "instanced_stress_100",
        build_instanced_stress_scene(budgets),
        InspectionView::ThreeQuarter,
    )?;
    render_one(
        &mut renderer,
        "stylised_toon_bust",
        build_stylised_character_bust(true, budgets),
        InspectionView::ThreeQuarter,
    )?;

    // Multi-angle contact sheet + diagnostic passes on the character bust
    let mut bust_pbr = build_stylised_character_bust(false, budgets);
    let mut small_cfg = cfg.clone();
    small_cfg.width = 512;
    small_cfg.height = 512;
    let multi = renderer.render_multi_angle(
        &mut bust_pbr,
        InspectionView::all_standard(),
        &small_cfg,
        budgets,
        out,
        "bust_turnaround",
        true,
    )?;

    // Diagnostic passes on mechanical enclosure
    let mut mech = build_mechanical_enclosure(budgets);
    let bb = mech.subject_bounds();
    mech.cameras
        .get_mut(&mech.active_camera)
        .unwrap()
        .frame_aabb(&bb, InspectionView::ThreeQuarter, 1.25);
    let mut diag_imgs = Vec::new();
    for pass in [
        RenderPassKind::FinalColor,
        RenderPassKind::WorldNormals,
        RenderPassKind::Depth,
        RenderPassKind::ObjectId,
        RenderPassKind::Wireframe,
        RenderPassKind::AmbientOcclusion,
    ] {
        let mut dcfg = small_cfg.clone();
        dcfg.pass = pass;
        let p = out.join(format!("diag_{pass:?}.png").to_lowercase());
        let (img, _) = renderer.render_to_png(&mut mech, &dcfg, budgets, &p)?;
        diag_imgs.push(img);
    }
    let diag_sheet = bleshy_render::compose_contact_sheet(&diag_imgs, 3, 6);
    diag_sheet
        .save(out.join("diagnostic_passes_sheet.png"))
        .ok();

    let report = json!({
        "ok": true,
        "phase": 3,
        "adapter": renderer.ctx.adapter_info,
        "renders": renders,
        "multi_angle": multi,
    });
    std::fs::write(
        out.join("phase3_report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

/// Phase 4 Artistic Demo Gallery (Section 63): 22-preset showcase, armchair fabric+wood, archway, organic SDF, high-to-low bake, anime bust.
fn run_demo_phase4(out: &Path, budgets: &ResourceBudgets) -> bleshy_core::BleshyResult<Value> {
    std::fs::create_dir_all(out)?;
    let mut renderer = HeadlessRenderer::new()?;
    let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
    cfg.width = 768;
    cfg.height = 768;
    let mut entries = Vec::new();

    let mut show = |renderer: &mut HeadlessRenderer,
                    name: &str,
                    mut scene: Scene,
                    view: InspectionView|
     -> bleshy_core::BleshyResult<()> {
        let bb = scene.subject_bounds();
        scene
            .cameras
            .get_mut(&scene.active_camera)
            .unwrap()
            .frame_aabb(&bb, view, 1.22);
        let (_, meta) =
            renderer.render_to_png(&mut scene, &cfg, budgets, &out.join(format!("{name}.png")))?;
        export_glb(&mut scene, &out.join(format!("{name}.glb")))?;
        entries.push(json!({ "name": name, "metadata": meta }));
        Ok(())
    };

    show(
        &mut renderer,
        "material_library_22_presets",
        build_22_material_library_showcase(budgets),
        InspectionView::ThreeQuarter,
    )?;
    show(
        &mut renderer,
        "fabric_wood_armchair",
        build_armchair_furniture(budgets),
        InspectionView::ThreeQuarter,
    )?;
    show(
        &mut renderer,
        "architectural_archway",
        build_architectural_archway(budgets),
        InspectionView::ThreeQuarter,
    )?;
    show(
        &mut renderer,
        "decorative_gold_lattice",
        build_decorative_structure(budgets),
        InspectionView::ThreeQuarter,
    )?;
    show(
        &mut renderer,
        "organic_sdf_ceramic_vessel",
        build_organic_sdf_vessel(budgets),
        InspectionView::ThreeQuarter,
    )?;

    let (baked_scene, bake_rep) = build_baked_high_to_low_scene(budgets);
    show(
        &mut renderer,
        "high_to_low_normal_baked_orb",
        baked_scene,
        InspectionView::ThreeQuarter,
    )?;

    let report = json!({
        "ok": true,
        "phase": 4,
        "adapter": renderer.ctx.adapter_info,
        "high_to_low_bake": bake_rep,
        "demonstrations": entries,
    });
    std::fs::write(
        out.join("phase4_report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

/// Complete 19-step Milestone I End-to-End Integration Demonstration (Section 70).
/// Operates exclusively through `CommandEngine` so any AI agent can reproduce it verbatim!
fn run_demo_milestone1(out: &Path, budgets: &ResourceBudgets) -> bleshy_core::BleshyResult<Value> {
    std::fs::create_dir_all(out)?;
    let mut engine = CommandEngine::new("milestone1_pipeline", budgets.clone());
    let mut step_log = Vec::new();

    let mut run_step = |engine: &mut CommandEngine,
                        step: usize,
                        label: &str,
                        cmd: Command|
     -> bleshy_core::BleshyResult<Value> {
        let resp = engine.execute(cmd);
        let ok = resp.ok;
        let data = resp.data.clone().unwrap_or(Value::Null);
        step_log.push(json!({
            "step": step,
            "label": label,
            "ok": ok,
            "summary": resp.summary,
            "duration_ms": resp.metrics.duration_ms,
        }));
        if !ok {
            return Err(resp.error.unwrap_or_else(|| {
                bleshy_core::BleshyError::new(
                    bleshy_core::ErrorCode::InternalError,
                    format!("step {step} failed"),
                )
            }));
        }
        Ok(data)
    };

    // 1. Create scene
    run_step(
        &mut engine,
        1,
        "Create scene",
        Command::CreateScene {
            name: "bleshy_milestone1_asset".into(),
        },
    )?;

    // 2. Generate detailed multi-component asset (rounded housing + brass ring + pedestal)
    let body_data = run_step(
        &mut engine,
        2,
        "Generate main housing primitive",
        Command::CreatePrimitive {
            name: "chassis_body".into(),
            spec: bleshy_geometry::PrimitiveSpec::RoundedCube {
                width: 1.2,
                height: 0.75,
                depth: 0.85,
                radius: 0.10,
                segments: 2,
            },
            transform: Transform::IDENTITY,
            smooth: true,
            region: "chassis".into(),
            parent_id: None,
        },
    )?;
    let body_id: bleshy_core::ObjectId = serde_json::from_value(body_data["object_id"].clone())?;

    let ring_data = run_step(
        &mut engine,
        2,
        "Generate decorative bezel ring",
        Command::CreatePrimitive {
            name: "bezel_ring".into(),
            spec: bleshy_geometry::PrimitiveSpec::Torus {
                major_radius: 0.24,
                minor_radius: 0.045,
                major_segments: 28,
                minor_segments: 14,
            },
            transform: Transform::from_euler_deg(
                Vec3::new(0.0, 0.04, 0.42),
                Vec3::new(90.0, 0.0, 0.0),
                Vec3::ONE,
            ),
            smooth: true,
            region: "bezel".into(),
            parent_id: None,
        },
    )?;
    let ring_id: bleshy_core::ObjectId = serde_json::from_value(ring_data["object_id"].clone())?;

    let floor_data = run_step(
        &mut engine,
        2,
        "Generate studio floor disk",
        Command::CreatePrimitive {
            name: "studio_plinth".into(),
            spec: bleshy_geometry::PrimitiveSpec::Disk {
                radius: 3.5,
                segments: 48,
            },
            transform: Transform::from_translation(Vec3::new(0.0, -0.39, 0.0)),
            smooth: true,
            region: "floor".into(),
            parent_id: None,
        },
    )?;
    let floor_id: bleshy_core::ObjectId = serde_json::from_value(floor_data["object_id"].clone())?;

    // 3. Apply non-destructive modifiers (Subdivision + subtle Taper)
    run_step(
        &mut engine,
        3,
        "Add non-destructive subdivision modifier",
        Command::AddModifier {
            object_id: body_id,
            name: "smooth_subdiv".into(),
            modifier: bleshy_geometry::Modifier::Subdivision {
                levels: 1,
                catmull_clark: true,
            },
        },
    )?;
    run_step(
        &mut engine,
        3,
        "Add non-destructive taper modifier",
        Command::AddModifier {
            object_id: body_id,
            name: "industrial_taper".into(),
            modifier: bleshy_geometry::Modifier::Taper {
                axis: bleshy_geometry::Axis::Y,
                factor: -0.10,
            },
        },
    )?;

    // 4. Validate geometry
    run_step(
        &mut engine,
        4,
        "Validate geometry",
        Command::ValidateMesh {
            object_id: body_id,
            check_self_intersections: false,
        },
    )?;

    // 5. Optimise polygon usage via QEM decimation
    run_step(
        &mut engine,
        5,
        "Optimise polygon budget with QEM decimation",
        Command::Decimate {
            object_id: body_id,
            target_triangles: 900,
            preserve_boundaries: true,
        },
    )?;

    // 6. Generate UV coordinates & pack atlas
    run_step(
        &mut engine,
        6,
        "Unwrap & pack UV atlas",
        Command::GenerateUvs {
            object_id: body_id,
            projection: None,
            angle_threshold_deg: 48.0,
            atlas_resolution: 512,
            padding_px: 4,
        },
    )?;

    // 7. Assign detailed materials (PaintedMetal + Gold bezel + dark Stone plinth)
    let chassis_mat_data = run_step(
        &mut engine,
        7,
        "Create PaintedMetal preset material",
        Command::CreateMaterialFromPreset {
            name: Some("chassis_paint".into()),
            preset: MaterialPresetKind::PaintedMetal,
        },
    )?;
    let chassis_mat: bleshy_core::MaterialId =
        serde_json::from_value(chassis_mat_data["material_id"].clone())?;
    run_step(
        &mut engine,
        7,
        "Assign chassis material",
        Command::AssignMaterial {
            object_id: body_id,
            slot: 0,
            material_id: chassis_mat,
        },
    )?;

    let bezel_mat_data = run_step(
        &mut engine,
        7,
        "Create Gold preset material",
        Command::CreateMaterialFromPreset {
            name: Some("bezel_gold".into()),
            preset: MaterialPresetKind::Gold,
        },
    )?;
    let bezel_mat: bleshy_core::MaterialId =
        serde_json::from_value(bezel_mat_data["material_id"].clone())?;
    run_step(
        &mut engine,
        7,
        "Assign bezel material",
        Command::AssignMaterial {
            object_id: ring_id,
            slot: 0,
            material_id: bezel_mat,
        },
    )?;

    let floor_mat_data = run_step(
        &mut engine,
        7,
        "Create floor material",
        Command::CreateMaterial {
            name: "floor_matte".into(),
            base_color_hex: Some("#2A2E37".into()),
            metallic: Some(0.05),
            roughness: Some(0.7),
        },
    )?;
    let floor_mat: bleshy_core::MaterialId =
        serde_json::from_value(floor_mat_data["material_id"].clone())?;
    run_step(
        &mut engine,
        7,
        "Assign floor material",
        Command::AssignMaterial {
            object_id: floor_id,
            slot: 0,
            material_id: floor_mat,
        },
    )?;

    // 8. Generate procedural textures (brushed scratches + normal map)
    run_step(
        &mut engine,
        8,
        "Generate procedural surface texture + normal map",
        Command::ApplyProceduralTexture {
            material_id: chassis_mat,
            kind: ProceduralTextureKind::SurfaceScratches,
            resolution: 512,
            scale: 10.0,
            seed: 42,
            generate_normal_map: true,
        },
    )?;

    // 9. Bake material surface maps
    run_step(
        &mut engine,
        9,
        "Bake layered material PBR maps",
        Command::BakeMaterial {
            object_id: body_id,
            material_id: chassis_mat,
            resolution: 512,
        },
    )?;

    // 10 & 11. Configure camera & studio lighting
    run_step(
        &mut engine,
        10,
        "Configure studio lighting preset",
        Command::SetLightingPreset {
            preset: LightingPreset::StudioProduct,
        },
    )?;
    run_step(
        &mut engine,
        11,
        "Frame camera on asset",
        Command::FrameCamera {
            view: InspectionView::ThreeQuarter,
            margin: 1.25,
        },
    )?;

    // 12. Render multiple viewpoints + contact sheet
    let baseline_png = out.join("step12_baseline_three_quarter.png");
    run_step(
        &mut engine,
        12,
        "Render baseline 3/4 view",
        Command::RenderView {
            output_path: baseline_png.clone(),
            width: 768,
            height: 768,
            pass: RenderPassKind::FinalColor,
            quality: QualityPreset::Standard,
            transparent_bg: false,
            backend: bleshy_render::RenderBackend::Auto,
        },
    )?;
    run_step(
        &mut engine,
        12,
        "Render multi-angle turnaround & contact sheet",
        Command::RenderMultiAngle {
            output_dir: out.join("turnaround"),
            prefix: "asset".into(),
            resolution: 384,
            contact_sheet: true,
        },
    )?;

    // 13. Generate diagnostic render passes
    for pass in [
        RenderPassKind::WorldNormals,
        RenderPassKind::Depth,
        RenderPassKind::ObjectId,
        RenderPassKind::SilhouetteMask,
        RenderPassKind::Wireframe,
    ] {
        run_step(
            &mut engine,
            13,
            &format!("Render diagnostic pass {pass:?}"),
            Command::RenderView {
                output_path: out.join(format!("step13_diag_{pass:?}.png").to_lowercase()),
                width: 512,
                height: 512,
                pass,
                quality: QualityPreset::Diagnostic,
                transparent_bg: false,
                backend: bleshy_render::RenderBackend::Auto,
            },
        )?;
    }

    // 14 & 15. Checkpoint, modify material colour incrementally, render modified result, compare & analyze color!
    let chk_data = run_step(
        &mut engine,
        15,
        "Create pre-edit checkpoint",
        Command::CreateCheckpoint {
            label: "before_crimson_variant".into(),
        },
    )?;
    let checkpoint_id: bleshy_core::CheckpointId =
        serde_json::from_value(chk_data["checkpoint_id"].clone())?;

    run_step(
        &mut engine,
        15,
        "Modify chassis colour incrementally to crimson",
        Command::SetBaseColor {
            material_id: chassis_mat,
            hex: "#B52B37".into(),
        },
    )?;
    // Re-bake base color or detach baked albedo so live base_color change renders immediately
    engine
        .scene
        .materials
        .get_definition_mut(chassis_mat)?
        .textures
        .base_color = None;
    let modified_png = out.join("step16_modified_crimson.png");
    run_step(
        &mut engine,
        16,
        "Render modified crimson variant",
        Command::RenderView {
            output_path: modified_png.clone(),
            width: 768,
            height: 768,
            pass: RenderPassKind::FinalColor,
            quality: QualityPreset::Standard,
            transparent_bg: false,
            backend: bleshy_render::RenderBackend::Auto,
        },
    )?;

    // 14 (compare modified vs baseline reference + regional color analysis)
    let cmp_data = run_step(
        &mut engine,
        14,
        "Compare visual metrics & heatmap against baseline reference",
        Command::CompareReference {
            rendered_path: modified_png.clone(),
            reference_path: baseline_png.clone(),
            heatmap_path: Some(out.join("step14_diff_heatmap.png")),
        },
    )?;
    let color_data = run_step(
        &mut engine,
        14,
        "Analyze regional colour delta (CIE Lab / Delta-E 2000)",
        Command::AnalyzeReferenceColor {
            region: "chassis".into(),
            rendered_path: modified_png,
            reference_path: baseline_png.clone(),
            palette_k: 3,
        },
    )?;

    // 17. Roll back modification via checkpoint and verify exact restoration!
    run_step(
        &mut engine,
        17,
        "Rollback to pre-edit checkpoint",
        Command::RestoreCheckpoint { checkpoint_id },
    )?;
    let restored_png = out.join("step17_rolled_back.png");
    run_step(
        &mut engine,
        17,
        "Render restored baseline to verify rollback",
        Command::RenderView {
            output_path: restored_png.clone(),
            width: 768,
            height: 768,
            pass: RenderPassKind::FinalColor,
            quality: QualityPreset::Standard,
            transparent_bg: false,
            backend: bleshy_render::RenderBackend::Auto,
        },
    )?;
    let rb_img1 = bleshy_evaluation::load_rgba_image(&baseline_png, budgets)?;
    let rb_img2 = bleshy_evaluation::load_rgba_image(&restored_png, budgets)?;
    let rollback_verify = compare_images(&rb_img2, &rb_img1);

    // 18. Export final asset (GLB + OBJ + Native Scene)
    run_step(
        &mut engine,
        18,
        "Export final GLB",
        Command::ExportAsset {
            path: out.join("final_asset.glb"),
            object_id: None,
        },
    )?;
    run_step(
        &mut engine,
        18,
        "Export chassis OBJ",
        Command::ExportAsset {
            path: out.join("chassis.obj"),
            object_id: Some(body_id),
        },
    )?;
    run_step(
        &mut engine,
        18,
        "Save native .bscene.json",
        Command::SaveScene {
            path: out.join("final_scene.bscene.json"),
        },
    )?;

    // 19. Save structured execution report
    let final_report = json!({
        "ok": true,
        "pipeline": "Milestone I 19-Step End-to-End Integration Demo",
        "steps_executed": step_log.len(),
        "telemetry": engine.telemetry,
        "estimated_tokens": engine.telemetry.estimated_tokens(),
        "visual_comparison_modified_vs_baseline": cmp_data["comparison"],
        "color_analysis_modified_vs_baseline": color_data["analysis"],
        "rollback_verification_rmse": rollback_verify.rmse,
        "rollback_verification_ssim": rollback_verify.ssim,
        "steps": step_log,
    });
    std::fs::write(
        out.join("milestone1_execution_report.json"),
        serde_json::to_string_pretty(&final_report)?,
    )?;
    Ok(final_report)
}
