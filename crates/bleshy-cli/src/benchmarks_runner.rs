//! Milestone I.5 Section 8: Release-Build Performance & Scalability Benchmark Harness.
//!
//! Measures cold vs warm execution across warm-up + repeated iterations reporting
//! median, mean, P95, min, max, iteration count, and any failures/budget stops:
//! - 8.1 Geometry scalability (1k, 10k, 100k, 500k, 1M, 5M tris where budgets permit)
//! - 8.2 Rendering scalability (10k..10M instanced tris × 256²..3840×2160 × quality presets)
//! - 8.3 Instancing scalability (100, 1k, 10k, 50k instances: instanced vs non-instanced)
//! - 8.4 Texture scalability (512², 1K, 2K, 4K, 8K: procedural gen, bake, upload, cache hit)
//! - 8.5 Incremental editing (8 isolated single-edit operations verifying GPU cache reuse)
//! - 8.6 Sustained execution (60-cycle generate/render/edit/undo/checkpoint memory & latency monitor)

use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{QualityPreset, ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    BooleanOp, BooleanOptions, Modifier, PrimitiveSpec, RepairOptions, catmull_clark,
    execute_boolean, generate_primitive, repair_mesh, validate_mesh,
};
use bleshy_io::{
    export_glb, export_obj, export_stl_binary, import_gltf_from_bytes, import_stl_from_bytes,
    load_native_scene_from_bytes, parse_obj_str, save_native_scene,
};
use bleshy_material::{MaterialDefinition, MaterialPresetKind, build_preset_material};
use bleshy_math::{LinearColor, Ray, Transform, Vec3};
use bleshy_mesh::{DecimateOptions, EditableMesh, decimate_qem, unwrap_angle_charts};
use bleshy_render::{HeadlessRenderer, RenderConfig};
use bleshy_scene::{InspectionView, Light, LightKind, LightingPreset, MeshAsset, Scene};
use bleshy_spatial::MeshBvh;
use bleshy_texture::{
    BakeOptions, ProceduralTextureKind, ProceduralTextureSpec, bake_material_maps,
    generate_procedural_texture,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command as SysCommand;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimingStats {
    pub iterations: usize,
    pub cold_ms: f64,
    pub median_ms: f64,
    pub mean_ms: f64,
    pub p95_ms: f64,
    pub min_ms: f64,
    pub max_ms: f64,
}

impl TimingStats {
    pub fn from_samples(cold_ms: f64, mut warm: Vec<f64>) -> Self {
        if warm.is_empty() {
            warm.push(cold_ms);
        }
        warm.sort_by(|a, b| a.total_cmp(b));
        let n = warm.len();
        let mean = warm.iter().sum::<f64>() / n as f64;
        let median = if n % 2 == 1 {
            warm[n / 2]
        } else {
            0.5 * (warm[n / 2 - 1] + warm[n / 2])
        };
        let p95_idx = ((n as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(n - 1);
        Self {
            iterations: n,
            cold_ms: round3(cold_ms),
            median_ms: round3(median),
            mean_ms: round3(mean),
            p95_ms: round3(warm[p95_idx]),
            min_ms: round3(warm[0]),
            max_ms: round3(warm[n - 1]),
        }
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn measure<F: FnMut()>(warm_iters: usize, mut f: F) -> TimingStats {
    let t0 = Instant::now();
    f();
    let cold = t0.elapsed().as_secs_f64() * 1000.0;
    let mut samples = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        let t = Instant::now();
        f();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    TimingStats::from_samples(cold, samples)
}

/// Query current process WorkingSet64 RAM (MiB) honestly via PowerShell (Windows) or `/proc/self/status` (Linux).
pub fn query_process_ram_mib() -> Option<f64> {
    let pid = std::process::id();
    #[cfg(target_os = "windows")]
    {
        let out = SysCommand::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Get-Process -Id {pid}).WorkingSet64"),
            ])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout);
        let bytes: f64 = s.trim().parse().ok()?;
        Some(round3(bytes / (1024.0 * 1024.0)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = pid;
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb: f64 = rest.split_whitespace().next()?.parse().ok()?;
                return Some(round3(kb / 1024.0));
            }
        }
        None
    }
}

/// Query live GPU VRAM used (MiB) via `nvidia-smi` when available; returns `None` rather than fabricating.
pub fn query_gpu_vram_mib() -> Option<(f64, f64)> {
    let out = SysCommand::new("nvidia-smi")
        .args([
            "--query-gpu=memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout);
    let mut parts = line.trim().split(',');
    let used: f64 = parts.next()?.trim().parse().ok()?;
    let total: f64 = parts.next()?.trim().parse().ok()?;
    Some((used, total))
}

/// Collect real detected hardware/OS/GPU environment metadata.
pub fn collect_system_info(renderer: &HeadlessRenderer) -> Value {
    let cpu = SysCommand::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name)",
        ])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let ram_gb = SysCommand::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "[math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 2)",
        ])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        });

    let os_ver = SysCommand::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_OperatingSystem).Caption + ' ' + (Get-CimInstance Win32_OperatingSystem).Version",
        ])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let vram = query_gpu_vram_mib();
    json!({
        "os": os_ver.unwrap_or_else(|| std::env::consts::OS.into()),
        "arch": std::env::consts::ARCH,
        "cpu": cpu.unwrap_or_else(|| "unknown".into()),
        "system_ram_gb": ram_gb,
        "gpu_adapter": renderer.ctx.adapter_info.name,
        "gpu_backend": format!("{:?}", renderer.ctx.adapter_info.backend),
        "gpu_driver": renderer.ctx.adapter_info.driver,
        "gpu_driver_info": renderer.ctx.adapter_info.driver_info,
        "gpu_vram_used_mib": vram.map(|v| v.0),
        "gpu_vram_total_mib": vram.map(|v| v.1),
        "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
    })
}

/// Build a sphere mesh with approximately `target_tris` triangles.
fn sphere_for_tris(
    target_tris: usize,
    budgets: &ResourceBudgets,
) -> bleshy_core::BleshyResult<EditableMesh> {
    // UvSphere produces ~2 * segs * (rings - 1) tris. Choose segs = 2*r, rings = r => ~4*r^2 tris.
    let r = (((target_tris as f64) / 4.0).sqrt().round() as u32).max(8);
    let segs = r * 2;
    generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 1.0,
            segments: segs,
            rings: r,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
}

/// Run the full Section 8 Performance & Scalability benchmark suite and write `benchmarks_full.json`.
pub fn run_all_benchmarks(
    renderer: &mut HeadlessRenderer,
    out_dir: &Path,
) -> bleshy_core::BleshyResult<Value> {
    std::fs::create_dir_all(out_dir)?;
    let sys_info = collect_system_info(renderer);
    let default_budgets = ResourceBudgets::default();
    let stress_budgets = ResourceBudgets {
        max_vertices: 3_000_000,
        max_triangles: 6_000_000,
        max_texture_dimension: 8192,
        max_texture_bytes: 512 * 1024 * 1024,
        max_scene_texture_bytes: 2 * 1024 * 1024 * 1024,
        ..ResourceBudgets::default()
    };

    // =========================================================================
    // 8.1 GEOMETRY SCALABILITY (1k, 10k, 100k, 500k, 1M, 5M tris)
    // =========================================================================
    eprintln!("[bench 8.1] Geometry scalability (1k -> 5M tris)...");
    let mut geom_rows = Vec::new();
    for &target in &[1_000usize, 10_000, 100_000, 500_000, 1_000_000, 5_000_000] {
        let iters = if target <= 10_000 {
            7
        } else if target <= 100_000 {
            5
        } else if target <= 1_000_000 {
            3
        } else {
            1
        };
        let default_ok = sphere_for_tris(target, &default_budgets).is_ok();
        let gen_stats = measure(iters, || {
            let _ = sphere_for_tris(target, &stress_budgets);
        });
        let em = match sphere_for_tris(target, &stress_budgets) {
            Ok(m) => m,
            Err(e) => {
                geom_rows.push(json!({ "target_tris": target, "error": e.message }));
                continue;
            }
        };
        let rm = em.to_render_mesh();
        let actual_tris = rm.triangle_count();
        let actual_verts = rm.vertex_count();
        let mem_bytes = rm.memory_bytes();

        // Validation
        let val_stats = measure(iters, || {
            let _ = validate_mesh(&rm, false);
        });

        // Repair (up to 1M to keep wall time reasonable)
        let repair_stats = if target <= 1_000_000 {
            Some(measure(iters.min(3), || {
                let mut clone = rm.clone();
                let _ = repair_mesh(&mut clone, &RepairOptions::default());
            }))
        } else {
            None
        };

        // Subdivision (+1 level Catmull-Clark where 4x fits <= 2M tris)
        let subdiv_stats = if target <= 500_000 {
            Some(measure(iters.min(3), || {
                let _ = catmull_clark(&em, 1, &stress_budgets);
            }))
        } else {
            None
        };

        // Boolean CSG (meaningful for 1k & 10k; documented BSP O(N^2) ceiling above 10k)
        let bool_result = if target <= 10_000 {
            let b_sphere = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: 0.75,
                    segments: if target <= 1_000 { 16 } else { 32 },
                    rings: if target <= 1_000 { 10 } else { 20 },
                },
                &PrimitiveOptions {
                    transform: Transform::from_translation(Vec3::new(0.45, 0.0, 0.0)),
                    ..Default::default()
                },
                &stress_budgets,
            )
            .unwrap();
            let mut used_fb = false;
            let st = measure(3, || {
                if let Ok((_, rep)) = execute_boolean(
                    &em,
                    &b_sphere,
                    BooleanOp::Difference,
                    BooleanOptions::default(),
                    &stress_budgets,
                ) {
                    used_fb = rep.used_fallback;
                }
            });
            json!({ "timing": st, "used_sdf_fallback": used_fb })
        } else {
            json!({ "skipped": "Exact BSP CSG is superlinear above 10k faces; SDF fallback or voxel CSG recommended for high-poly booleans." })
        };

        // BVH build + 10,000 ray intersections
        let mut built_bvh = None;
        let bvh_build_stats = measure(iters.min(3), || {
            built_bvh = Some(MeshBvh::build(&rm.positions, &rm.indices));
        });
        let bvh = built_bvh.unwrap();
        let rays: Vec<Ray> = (0..10_000)
            .map(|i| {
                let a = (i as f32) * 0.017_453;
                let y = ((i % 100) as f32 / 50.0) - 1.0;
                let o = Vec3::new(a.cos() * 2.5, y, a.sin() * 2.5);
                Ray::new(o, -o)
            })
            .collect();
        let ray_10k_stats = measure(5, || {
            let mut hits = 0usize;
            for r in &rays {
                if bvh.ray_intersect(r, 0.0, 100.0, false).is_some() {
                    hits += 1;
                }
            }
            std::hint::black_box(hits);
        });

        // QEM decimation (50% reduction up to 500k tris)
        let decimate_stats = if target <= 500_000 {
            Some(measure(iters.min(3), || {
                let _ = decimate_qem(
                    &rm,
                    DecimateOptions {
                        target_triangles: actual_tris / 2,
                        ..Default::default()
                    },
                );
            }))
        } else {
            None
        };

        // UV angle-chart generation (up to 100k tris)
        let uv_stats = if target <= 100_000 {
            Some(measure(iters.min(3), || {
                let mut r_clone = rm.clone();
                let _ = unwrap_angle_charts(&mut r_clone, 45.0, 1024, 4);
            }))
        } else {
            None
        };

        // Serialization & I/O (GLB, OBJ, STL, Native JSON up to 500k tris)
        let io_metrics = if target <= 500_000 {
            let mut s_io = Scene::new("io_bench");
            let mid = s_io.add_mesh(MeshAsset::from_editable("sph", em.clone()));
            let _ =
                s_io.create_object("sph", Some(mid), Transform::IDENTITY, None, &stress_budgets);
            let tmp_glb = out_dir.join("tmp_bench.glb");
            let tmp_stl = out_dir.join("tmp_bench.stl");
            let tmp_obj = out_dir.join("tmp_bench.obj");
            let tmp_nat = out_dir.join("tmp_bench.bscene.json");
            let glb_exp = measure(iters.min(3), || {
                export_glb(&mut s_io, &tmp_glb).unwrap();
            });
            let glb_bytes = std::fs::read(&tmp_glb).unwrap_or_default();
            let glb_imp = measure(iters.min(3), || {
                let _ = import_gltf_from_bytes(&glb_bytes, None, "bench", &stress_budgets);
            });
            let stl_exp = measure(iters.min(3), || {
                export_stl_binary(&rm, &tmp_stl).unwrap();
            });
            let stl_bytes = std::fs::read(&tmp_stl).unwrap_or_default();
            let stl_imp = measure(iters.min(3), || {
                let _ = import_stl_from_bytes(&stl_bytes, &stress_budgets);
            });
            let obj_exp = if target <= 100_000 {
                Some(measure(iters.min(3), || {
                    export_obj(&rm, &tmp_obj).unwrap();
                }))
            } else {
                None
            };
            let obj_str = if target <= 100_000 {
                std::fs::read_to_string(&tmp_obj).unwrap_or_default()
            } else {
                String::new()
            };
            let obj_imp = if target <= 100_000 {
                Some(measure(iters.min(3), || {
                    let _ = parse_obj_str(&obj_str, &stress_budgets);
                }))
            } else {
                None
            };
            let nat_exp = if target <= 100_000 {
                Some(measure(iters.min(3), || {
                    save_native_scene(&s_io, &tmp_nat).unwrap();
                }))
            } else {
                None
            };
            let nat_bytes = if target <= 100_000 {
                std::fs::read(&tmp_nat).unwrap_or_default()
            } else {
                Vec::new()
            };
            let nat_imp = if target <= 100_000 {
                Some(measure(iters.min(3), || {
                    let _ = load_native_scene_from_bytes(&nat_bytes, &stress_budgets);
                }))
            } else {
                None
            };
            for p in [&tmp_glb, &tmp_stl, &tmp_obj, &tmp_nat] {
                let _ = std::fs::remove_file(p);
            }
            json!({
                "glb_bytes": glb_bytes.len(),
                "glb_export": glb_exp,
                "glb_import": glb_imp,
                "stl_bytes": stl_bytes.len(),
                "stl_export": stl_exp,
                "stl_import": stl_imp,
                "obj_export": obj_exp,
                "obj_import": obj_imp,
                "native_json_bytes": nat_bytes.len(),
                "native_export": nat_exp,
                "native_import": nat_imp,
            })
        } else {
            json!({ "skipped": "I/O serialization benchmarked up to 500k tris to keep suite bounded." })
        };

        geom_rows.push(json!({
            "target_tris": target,
            "actual_tris": actual_tris,
            "actual_verts": actual_verts,
            "render_mesh_memory_bytes": mem_bytes,
            "allowed_under_default_budget": default_ok,
            "primitive_generate": gen_stats,
            "validate_mesh": val_stats,
            "repair_mesh": repair_stats,
            "subdivide_cc_1": subdiv_stats,
            "boolean_diff": bool_result,
            "bvh_build": bvh_build_stats,
            "ray_10k_queries": ray_10k_stats,
            "qem_decimate_50pct": decimate_stats,
            "uv_unwrap_angle_charts": uv_stats,
            "io": io_metrics,
            "process_ram_mib": query_process_ram_mib(),
        }));
    }

    // =========================================================================
    // 8.2 RENDERING SCALABILITY (10k..10M tris × 256²..4K × Quality Presets)
    // =========================================================================
    eprintln!("[bench 8.2] Rendering scalability (tris × resolutions × presets)...");
    let mut render_tri_rows = Vec::new();
    for &(label, inst_count, base_tris) in &[
        ("10k_tris", 1usize, 10_000usize),
        ("100k_tris", 1, 100_000),
        ("500k_tris", 1, 500_000),
        ("1M_tris", 1, 1_000_000),
        ("5M_tris_instanced", 50, 100_000),
        ("10M_tris_instanced", 100, 100_000),
    ] {
        renderer.clear_caches();
        let mut s = Scene::new(label);
        s.apply_lighting_preset(LightingPreset::StudioProduct);
        let mesh = sphere_for_tris(base_tris, &stress_budgets)?;
        let mid = s.add_mesh(MeshAsset::from_editable("bench_sphere", mesh));
        let mat_id = s
            .materials
            .insert_definition(build_preset_material(MaterialPresetKind::BrushedSteel));
        let oid = s.create_object(
            "bench_obj",
            Some(mid),
            Transform::IDENTITY,
            None,
            &stress_budgets,
        )?;
        s.assign_material(oid, 0, mat_id)?;
        if inst_count > 1 {
            let side = (inst_count as f32).sqrt().ceil() as usize;
            let mut tfs = Vec::with_capacity(inst_count);
            for i in 0..inst_count {
                let x = ((i % side) as f32 - side as f32 * 0.5) * 2.3;
                let z = ((i / side) as f32 - side as f32 * 0.5) * 2.3;
                tfs.push(Transform::from_translation(Vec3::new(x, 0.0, z)));
            }
            s.objects.get_mut(&oid).unwrap().instances = tfs;
        }
        let bounds = s.subject_bounds();
        s.cameras.get_mut(&s.active_camera).unwrap().frame_aabb(
            &bounds,
            InspectionView::ThreeQuarter,
            1.25,
        );

        let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
        cfg.width = 1920;
        cfg.height = 1080;

        let (_, cold_meta) = renderer.render_scene(&mut s, &cfg, &stress_budgets)?;
        let mut warm_tot = Vec::new();
        let mut warm_cpu = Vec::new();
        let mut warm_gpu = Vec::new();
        let mut warm_rb = Vec::new();
        let mut last_meta = cold_meta.clone();
        for _ in 0..5 {
            let (_, m) = renderer.render_scene(&mut s, &cfg, &stress_budgets)?;
            warm_tot.push(m.render_duration_ms);
            warm_cpu.push(m.cpu_prepare_ms);
            warm_gpu.push(m.gpu_wait_ms);
            warm_rb.push(m.readback_copy_ms);
            last_meta = m;
        }
        let png_path = out_dir.join(format!("tmp_{label}.png"));
        let (_, png_meta) = renderer.render_to_png(&mut s, &cfg, &stress_budgets, &png_path)?;
        let _ = std::fs::remove_file(&png_path);

        render_tri_rows.push(json!({
            "workload": label,
            "resolution": "1920x1080",
            "preset": "Standard",
            "rendered_triangles": last_meta.triangle_count,
            "draw_calls": last_meta.draw_calls,
            "instances": last_meta.instance_count,
            "total_ms": TimingStats::from_samples(cold_meta.render_duration_ms, warm_tot),
            "cpu_prepare_ms": TimingStats::from_samples(cold_meta.cpu_prepare_ms, warm_cpu),
            "gpu_wait_ms": TimingStats::from_samples(cold_meta.gpu_wait_ms, warm_gpu),
            "readback_copy_ms": TimingStats::from_samples(cold_meta.readback_copy_ms, warm_rb),
            "png_encode_ms": round3(png_meta.png_encode_ms),
            "gpu_cached_mesh_bytes": renderer.cached_mesh_bytes(),
            "gpu_cached_texture_bytes": renderer.cached_texture_bytes(),
            "process_ram_mib": query_process_ram_mib(),
            "gpu_vram_used_mib": query_gpu_vram_mib().map(|v| v.0),
        }));
    }

    // Resolution & Preset matrix on a representative 100k-tri scene
    let mut res_preset_rows = Vec::new();
    {
        renderer.clear_caches();
        let mut s = Scene::new("res_matrix");
        s.apply_lighting_preset(LightingPreset::StudioProduct);
        let mesh = sphere_for_tris(100_000, &stress_budgets)?;
        let mid = s.add_mesh(MeshAsset::from_editable("sph100k", mesh));
        let mat_id = s
            .materials
            .insert_definition(build_preset_material(MaterialPresetKind::Gold));
        let oid = s.create_object("sph", Some(mid), Transform::IDENTITY, None, &stress_budgets)?;
        s.assign_material(oid, 0, mat_id)?;
        let bounds = s.subject_bounds();
        s.cameras.get_mut(&s.active_camera).unwrap().frame_aabb(
            &bounds,
            InspectionView::ThreeQuarter,
            1.25,
        );

        for &(w, h) in &[
            (256u32, 256u32),
            (512, 512),
            (768, 768),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
        ] {
            for &preset in &[
                QualityPreset::Preview,
                QualityPreset::Standard,
                QualityPreset::High,
            ] {
                let mut cfg = RenderConfig::from_preset(preset);
                cfg.width = w;
                cfg.height = h;
                let (_, cold_m) = renderer.render_scene(&mut s, &cfg, &stress_budgets)?;
                let mut tot = Vec::new();
                let mut gpu = Vec::new();
                let mut rb = Vec::new();
                for _ in 0..5 {
                    let (_, m) = renderer.render_scene(&mut s, &cfg, &stress_budgets)?;
                    tot.push(m.render_duration_ms);
                    gpu.push(m.gpu_wait_ms);
                    rb.push(m.readback_copy_ms);
                }
                let png_path = out_dir.join("tmp_res_bench.png");
                let (_, pm) = renderer.render_to_png(&mut s, &cfg, &stress_budgets, &png_path)?;
                let _ = std::fs::remove_file(&png_path);
                res_preset_rows.push(json!({
                    "resolution": format!("{w}x{h}"),
                    "preset": format!("{preset:?}"),
                    "msaa": cfg.msaa_samples,
                    "shadow_res": cfg.shadow_resolution,
                    "total_ms": TimingStats::from_samples(cold_m.render_duration_ms, tot),
                    "gpu_wait_ms": TimingStats::from_samples(cold_m.gpu_wait_ms, gpu),
                    "readback_copy_ms": TimingStats::from_samples(cold_m.readback_copy_ms, rb),
                    "png_encode_ms": round3(pm.png_encode_ms),
                    "end_to_end_with_png_ms": round3(pm.render_duration_ms + pm.png_encode_ms),
                }));
            }
        }
    }

    // =========================================================================
    // 8.3 INSTANCING SCALABILITY (100, 1k, 10k, 50k: instanced vs non-instanced)
    // =========================================================================
    eprintln!("[bench 8.3] Instancing scalability (100 -> 50k instances)...");
    let mut inst_rows = Vec::new();
    let base_cube = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.4,
            height: 0.4,
            depth: 0.4,
            radius: 0.05,
            segments: 1,
        },
        &PrimitiveOptions::default(),
        &default_budgets,
    )?;
    let cube_mem = base_cube.to_render_mesh().memory_bytes();
    for &count in &[100usize, 1_000, 10_000, 50_000] {
        let side = (count as f32).sqrt().ceil() as usize;
        let tfs: Vec<Transform> = (0..count)
            .map(|i| {
                let x = ((i % side) as f32 - side as f32 * 0.5) * 0.7;
                let z = ((i / side) as f32 - side as f32 * 0.5) * 0.7;
                Transform::from_translation(Vec3::new(x, 0.0, z))
            })
            .collect();

        // Instanced scene (1 object, N instance transforms)
        renderer.clear_caches();
        let mut s_inst = Scene::new("instanced");
        s_inst.apply_lighting_preset(LightingPreset::StudioProduct);
        let mid = s_inst.add_mesh(MeshAsset::from_editable("cube", base_cube.clone()));
        let mat_id = s_inst
            .materials
            .insert_definition(build_preset_material(MaterialPresetKind::Aluminium));
        let oid = s_inst.create_object(
            "cubes",
            Some(mid),
            Transform::IDENTITY,
            None,
            &stress_budgets,
        )?;
        s_inst.assign_material(oid, 0, mat_id)?;
        s_inst.objects.get_mut(&oid).unwrap().instances = tfs.clone();
        let bb = s_inst.subject_bounds();
        s_inst
            .cameras
            .get_mut(&s_inst.active_camera)
            .unwrap()
            .frame_aabb(&bb, InspectionView::ThreeQuarter, 1.25);

        let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
        cfg.width = 1280;
        cfg.height = 720;
        let (_, cold_i) = renderer.render_scene(&mut s_inst, &cfg, &stress_budgets)?;
        let mut warm_i = Vec::new();
        for _ in 0..5 {
            let (_, m) = renderer.render_scene(&mut s_inst, &cfg, &stress_budgets)?;
            warm_i.push(m.render_duration_ms);
        }
        let inst_gpu_bytes = renderer.cached_mesh_bytes();

        // Non-instanced comparison (separate SceneObjects sharing mesh up to 10k; skip 50k individual objects to prevent minutes-long O(N) per-object bindgroup allocation)
        let non_inst = if count <= 10_000 {
            renderer.clear_caches();
            let mut s_sep = Scene::new("non_instanced");
            s_sep.apply_lighting_preset(LightingPreset::StudioProduct);
            let mat_id2 = s_sep
                .materials
                .insert_definition(build_preset_material(MaterialPresetKind::Aluminium));
            // Separate unique meshes for realistic non-instanced memory/draw comparison up to 1k; shared mesh unique objects at 10k
            let shared_mid = if count > 1_000 {
                Some(s_sep.add_mesh(MeshAsset::from_editable("cube", base_cube.clone())))
            } else {
                None
            };
            for (i, tf) in tfs.iter().enumerate() {
                let m = match shared_mid {
                    Some(id) => id,
                    None => s_sep.add_mesh(MeshAsset::from_editable(
                        format!("c_{i}"),
                        base_cube.clone(),
                    )),
                };
                let o =
                    s_sep.create_object(format!("obj_{i}"), Some(m), *tf, None, &stress_budgets)?;
                s_sep.assign_material(o, 0, mat_id2)?;
            }
            let bb2 = s_sep.subject_bounds();
            s_sep
                .cameras
                .get_mut(&s_sep.active_camera)
                .unwrap()
                .frame_aabb(&bb2, InspectionView::ThreeQuarter, 1.25);
            let (_, cold_s) = renderer.render_scene(&mut s_sep, &cfg, &stress_budgets)?;
            let mut warm_s = Vec::new();
            for _ in 0..3 {
                let (_, m) = renderer.render_scene(&mut s_sep, &cfg, &stress_budgets)?;
                warm_s.push(m.render_duration_ms);
            }
            json!({
                "draw_calls": cold_s.draw_calls,
                "geometry_cpu_bytes_est": if count <= 1_000 { cube_mem * count } else { cube_mem },
                "gpu_cached_mesh_bytes": renderer.cached_mesh_bytes(),
                "frame_ms": TimingStats::from_samples(cold_s.render_duration_ms, warm_s),
            })
        } else {
            json!({ "skipped": "50,000 individual non-instanced draw calls exceeds interactive bind-group submission budget; demonstrates necessity of instancing." })
        };

        inst_rows.push(json!({
            "instance_count": count,
            "instanced": {
                "draw_calls": cold_i.draw_calls,
                "triangles": cold_i.triangle_count,
                "geometry_cpu_bytes": cube_mem,
                "gpu_cached_mesh_bytes": inst_gpu_bytes,
                "frame_ms": TimingStats::from_samples(cold_i.render_duration_ms, warm_i),
            },
            "non_instanced": non_inst,
        }));
    }

    // =========================================================================
    // 8.4 TEXTURE SCALABILITY (512², 1K, 2K, 4K, 8K)
    // =========================================================================
    eprintln!("[bench 8.4] Texture scalability (512 -> 8K)...");
    let mut tex_rows = Vec::new();
    let tex_quad = generate_primitive(
        &PrimitiveSpec::Box {
            width: 1.5,
            height: 1.5,
            depth: 0.2,
        },
        &PrimitiveOptions::default(),
        &default_budgets,
    )?;
    let tex_rm = tex_quad.to_render_mesh();
    let mut bake_mat = build_preset_material(MaterialPresetKind::BrushedSteel);
    bake_mat.base_color = LinearColor::from_hex("#6E88A8").unwrap();
    for &res in &[512u32, 1024, 2048, 4096, 8192] {
        let iters = if res <= 1024 {
            5
        } else if res <= 4096 {
            3
        } else {
            1
        };
        let spec = ProceduralTextureSpec {
            name: format!("tex_{res}"),
            kind: ProceduralTextureKind::FractalNoise,
            role: TextureRole::BaseColor,
            width: res,
            height: res,
            seed: 42,
            scale: 12.0,
            octaves: 5,
            domain_warp: 0.08,
            ramp: None,
        };
        let default_ok = default_budgets
            .check_texture_dimensions(res, res, 4)
            .is_ok();
        let mut generated = None;
        let proc_gen = measure(iters, || {
            generated = Some(generate_procedural_texture(&spec, &stress_budgets).unwrap());
        });
        let tex = generated.unwrap();
        let tex_bytes = tex.memory_bytes();

        // Bake material maps (up to 2048 to keep CPU raster bake bounded)
        let bake_stats = if res <= 2048 {
            Some(measure(iters.min(3), || {
                let _ = bake_material_maps(
                    &tex_rm,
                    &bake_mat,
                    &BakeOptions {
                        width: res,
                        height: res,
                        ..Default::default()
                    },
                    &stress_budgets,
                    &bleshy_core::CancellationToken::new(),
                );
            }))
        } else {
            None
        };

        // Cold GPU upload + mipmap chain vs warm cached render
        renderer.clear_caches();
        let mut s_tex = Scene::new(format!("tex_{res}"));
        s_tex.apply_lighting_preset(LightingPreset::StudioProduct);
        let tid = s_tex.add_texture(tex);
        let mut m = MaterialDefinition::new("textured");
        m.textures.base_color = Some(tid);
        m.base_color = LinearColor::WHITE;
        let mat_id = s_tex.materials.insert_definition(m);
        let mid = s_tex.add_mesh(MeshAsset::from_editable("quad", tex_quad.clone()));
        let oid = s_tex.create_object(
            "quad",
            Some(mid),
            Transform::IDENTITY,
            None,
            &stress_budgets,
        )?;
        s_tex.assign_material(oid, 0, mat_id)?;
        let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
        cfg.width = 768;
        cfg.height = 768;
        let (_, cold_render) = renderer.render_scene(&mut s_tex, &cfg, &stress_budgets)?;
        let gpu_tex_bytes = renderer.cached_texture_bytes();
        let mut warm_renders = Vec::new();
        for _ in 0..5 {
            let (_, m_r) = renderer.render_scene(&mut s_tex, &cfg, &stress_budgets)?;
            warm_renders.push(m_r.render_duration_ms);
        }

        tex_rows.push(json!({
            "resolution": format!("{res}x{res}"),
            "allowed_under_default_budget": default_ok,
            "cpu_rgba_bytes": tex_bytes,
            "gpu_mipmapped_bytes": gpu_tex_bytes,
            "procedural_gen_ms": proc_gen,
            "material_bake_ms": bake_stats,
            "cold_upload_and_render_ms": round3(cold_render.render_duration_ms),
            "warm_cached_render_ms": TimingStats::from_samples(cold_render.render_duration_ms, warm_renders),
        }));
    }

    // =========================================================================
    // 8.5 INCREMENTAL EDITING (8 isolated operations + cache reuse check)
    // =========================================================================
    eprintln!("[bench 8.5] Incremental editing latency & GPU cache reuse...");
    renderer.clear_caches();
    let (mut inc_scene, _) =
        bleshy_testkit::stress_assets::build_asset_03_advanced_helmet(&default_budgets);
    let mut inc_cfg = RenderConfig::from_preset(QualityPreset::Standard);
    inc_cfg.width = 768;
    inc_cfg.height = 768;
    // Warm up full scene caches
    let (_, warm_baseline) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    let baseline_mesh_bytes = renderer.cached_mesh_bytes();
    let baseline_tex_bytes = renderer.cached_texture_bytes();

    let first_oid = *inc_scene
        .objects
        .keys()
        .find(|id| inc_scene.objects[id].name != "studio_floor")
        .unwrap();
    let first_mat = *inc_scene.objects[&first_oid]
        .material_overrides
        .get(&0)
        .unwrap();
    let mut inc_ops = Vec::new();

    // 1. Change one object's color
    let t = Instant::now();
    inc_scene
        .materials
        .get_definition_mut(first_mat)?
        .base_color = LinearColor::from_hex("#CC3322").unwrap();
    inc_scene
        .materials
        .get_definition_mut(first_mat)?
        .textures
        .base_color = None;
    let edit1_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r1) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "change_object_color", "cpu_edit_ms": round3(edit1_ms), "rerender_ms": round3(r1.render_duration_ms), "mesh_cache_preserved": renderer.cached_mesh_bytes() == baseline_mesh_bytes, "tex_cache_preserved": renderer.cached_texture_bytes() == baseline_tex_bytes }));

    // 2. Change one material parameter (roughness)
    let t = Instant::now();
    inc_scene.materials.get_definition_mut(first_mat)?.roughness = 0.65;
    let edit2_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r2) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "change_material_roughness", "cpu_edit_ms": round3(edit2_ms), "rerender_ms": round3(r2.render_duration_ms), "mesh_cache_preserved": renderer.cached_mesh_bytes() == baseline_mesh_bytes }));

    // 3. Move one object
    let t = Instant::now();
    inc_scene.set_transform(
        first_oid,
        Transform::from_translation(Vec3::new(0.05, 0.0, 0.0)),
    )?;
    let edit3_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r3) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "move_one_object", "cpu_edit_ms": round3(edit3_ms), "rerender_ms": round3(r3.render_duration_ms), "mesh_cache_preserved": renderer.cached_mesh_bytes() == baseline_mesh_bytes }));

    // 4. Update one modifier on one object
    let t = Instant::now();
    inc_scene
        .objects
        .get_mut(&first_oid)
        .unwrap()
        .modifiers
        .push(
            "taper_test",
            Modifier::Taper {
                axis: bleshy_geometry::Axis::Y,
                factor: 0.04,
            },
            &default_budgets,
        )?;
    let edit4_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r4) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "update_one_modifier", "cpu_edit_ms": round3(edit4_ms), "rerender_ms": round3(r4.render_duration_ms) }));

    // 5. Edit small geometry region (displace 20 vertices on one mesh)
    let t = Instant::now();
    let mid = inc_scene.objects[&first_oid].mesh.unwrap();
    if let Some(asset) = inc_scene.meshes.get_mut(&mid)
        && let Some(ed_arc) = asset.editable.as_mut()
    {
        let ed = std::sync::Arc::make_mut(ed_arc);
        for v in ed.vertices.iter_mut().take(20) {
            v.position.y += 0.002;
        }
        ed.revision = bleshy_core::RevisionId(ed.revision.0 + 1);
        asset.render = std::sync::Arc::new(ed.to_render_mesh());
        asset.revision = bleshy_core::RevisionId(asset.revision.0 + 1);
    }
    let edit5_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r5) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "edit_small_geometry_region", "cpu_edit_ms": round3(edit5_ms), "rerender_ms": round3(r5.render_duration_ms) }));

    // 6. Change one light
    let t = Instant::now();
    if let Some(l) = inc_scene.lights.first_mut() {
        l.intensity *= 1.25;
    }
    let edit6_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r6) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "change_one_light", "cpu_edit_ms": round3(edit6_ms), "rerender_ms": round3(r6.render_duration_ms) }));

    // 7. Change camera position
    let t = Instant::now();
    if let Some(cam) = inc_scene.cameras.get_mut(&inc_scene.active_camera) {
        cam.position += Vec3::new(0.15, 0.05, 0.0);
    }
    let edit7_ms = t.elapsed().as_secs_f64() * 1000.0;
    let (_, r7) = renderer.render_scene(&mut inc_scene, &inc_cfg, &default_budgets)?;
    inc_ops.push(json!({ "op": "change_camera_position", "cpu_edit_ms": round3(edit7_ms), "rerender_ms": round3(r7.render_duration_ms) }));

    // 8. Revert via CommandEngine checkpoint rollback
    let mut eng = CommandEngine::new("rb_bench", default_budgets.clone());
    let _ = eng.execute(Command::CreatePrimitive {
        name: "box_rb".into(),
        spec: PrimitiveSpec::RoundedCube {
            width: 1.0,
            height: 1.0,
            depth: 1.0,
            radius: 0.1,
            segments: 2,
        },
        transform: Transform::IDENTITY,
        smooth: true,
        region: "rb".into(),
        parent_id: None,
    });
    let ck = eng.execute(Command::CreateCheckpoint {
        label: "pre_edit".into(),
    });
    let ck_id: bleshy_core::CheckpointId =
        serde_json::from_value(ck.data.unwrap()["checkpoint_id"].clone()).unwrap();
    let _ = eng.execute(Command::AddLight {
        light: Light {
            name: "tmp".into(),
            kind: LightKind::Point {
                position: Vec3::Y,
                range: 4.0,
            },
            color: LinearColor::WHITE,
            intensity: 2.0,
            casts_shadows: false,
            enabled: true,
        },
    });
    let t = Instant::now();
    let _ = eng.execute(Command::RestoreCheckpoint {
        checkpoint_id: ck_id,
    });
    let rb_ms = t.elapsed().as_secs_f64() * 1000.0;
    inc_ops.push(
        json!({ "op": "checkpoint_rollback", "cpu_edit_ms": round3(rb_ms), "rerender_ms": null }),
    );

    // =========================================================================
    // 8.6 SUSTAINED EXECUTION (60 cycles: generate, texture, render, save/load, undo/redo, checkpoints)
    // =========================================================================
    eprintln!("[bench 8.6] Sustained 60-cycle workload (memory & latency drift)...");
    renderer.clear_caches();
    let mut sus_eng = CommandEngine::new("sustained", default_budgets.clone());
    let mut sus_samples = Vec::new();
    let mut sus_cfg = RenderConfig::from_preset(QualityPreset::Preview);
    sus_cfg.width = 512;
    sus_cfg.height = 512;
    let ram_start = query_process_ram_mib();
    let tmp_sus = out_dir.join("tmp_sus.bscene.json");
    for cycle in 0..60usize {
        let tc = Instant::now();
        let _ = sus_eng.execute(Command::CreateScene {
            name: format!("sus_{cycle}"),
        });
        let p = sus_eng.execute(Command::CreatePrimitive {
            name: "part".into(),
            spec: PrimitiveSpec::Torus {
                major_radius: 0.6,
                minor_radius: 0.2,
                major_segments: 28,
                minor_segments: 14,
            },
            transform: Transform::IDENTITY,
            smooth: true,
            region: "torus".into(),
            parent_id: None,
        });
        let oid: bleshy_core::ObjectId =
            serde_json::from_value(p.data.unwrap()["object_id"].clone()).unwrap();
        let m = sus_eng.execute(Command::CreateMaterialFromPreset {
            name: Some("m".into()),
            preset: MaterialPresetKind::Gold,
        });
        let mat_id: bleshy_core::MaterialId =
            serde_json::from_value(m.data.unwrap()["material_id"].clone()).unwrap();
        let _ = sus_eng.execute(Command::AssignMaterial {
            object_id: oid,
            slot: 0,
            material_id: mat_id,
        });
        let _ = sus_eng.execute(Command::ApplyProceduralTexture {
            material_id: mat_id,
            kind: ProceduralTextureKind::SurfaceScratches,
            resolution: 256,
            scale: 10.0,
            seed: cycle as u64,
            generate_normal_map: true,
        });
        let ck = sus_eng.execute(Command::CreateCheckpoint {
            label: format!("c_{cycle}"),
        });
        let ck_id: bleshy_core::CheckpointId =
            serde_json::from_value(ck.data.unwrap()["checkpoint_id"].clone()).unwrap();
        let _ = sus_eng.execute(Command::AdjustPbr {
            material_id: mat_id,
            metallic: None,
            roughness: Some(0.4),
            opacity: None,
        });
        let _ = sus_eng.execute(Command::Undo);
        let _ = sus_eng.execute(Command::Redo);
        let _ = sus_eng.execute(Command::DeleteCheckpoint {
            checkpoint_id: ck_id,
        });
        // Round-trip save/load bytes
        save_native_scene(&sus_eng.scene, &tmp_sus)?;
        let bytes = std::fs::read(&tmp_sus)?;
        let _ = load_native_scene_from_bytes(&bytes, &default_budgets)?;
        // Render frame
        let _ = renderer.render_scene(&mut sus_eng.scene, &sus_cfg, &default_budgets)?;
        if cycle % 10 == 9 {
            let cyc_ms = tc.elapsed().as_secs_f64() * 1000.0;
            sus_samples.push(json!({
                "cycle": cycle + 1,
                "cycle_ms": round3(cyc_ms),
                "process_ram_mib": query_process_ram_mib(),
                "gpu_vram_used_mib": query_gpu_vram_mib().map(|v| v.0),
                "gpu_cached_mesh_bytes": renderer.cached_mesh_bytes(),
                "gpu_cached_texture_bytes": renderer.cached_texture_bytes(),
            }));
        }
    }
    let _ = std::fs::remove_file(&tmp_sus);
    let ram_end = query_process_ram_mib();
    renderer.clear_caches();
    let ram_after_clear = query_process_ram_mib();

    let report = json!({
        "system": sys_info,
        "geometry_scalability": geom_rows,
        "rendering_triangle_scalability": render_tri_rows,
        "rendering_resolution_preset_matrix": res_preset_rows,
        "instancing_scalability": inst_rows,
        "texture_scalability": tex_rows,
        "incremental_editing": {
            "baseline_warm_render_ms": round3(warm_baseline.render_duration_ms),
            "baseline_mesh_cache_bytes": baseline_mesh_bytes,
            "baseline_tex_cache_bytes": baseline_tex_bytes,
            "operations": inc_ops,
        },
        "sustained_execution_60_cycles": {
            "ram_start_mib": ram_start,
            "ram_end_mib": ram_end,
            "ram_after_cache_clear_mib": ram_after_clear,
            "samples": sus_samples,
        }
    });
    std::fs::write(
        out_dir.join("benchmarks_full.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}
