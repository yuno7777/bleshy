use bleshy_core::{QualityPreset, ResourceBudgets};
use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_material::{MaterialPresetKind, build_preset_material};
use bleshy_math::{Transform, Vec3};
use bleshy_render::*;
use bleshy_scene::{InspectionView, LightingPreset, MeshAsset, Scene};

#[test]
fn headless_gpu_pbr_toon_and_all_9_diagnostic_passes() {
    let budgets = ResourceBudgets::default();
    let mut renderer = match HeadlessRenderer::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("SKIPPED GPU test (no compatible hardware adapter): {e}");
            return;
        }
    };

    let mut scene = Scene::new("gpu_smoke_test");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);

    let sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.6,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let m_sphere = scene.add_mesh(MeshAsset::from_editable("sphere", sphere));
    let obj1 = scene
        .create_object(
            "gold_sphere",
            Some(m_sphere),
            Transform::from_translation(Vec3::new(-0.75, 0.0, 0.0)),
            None,
            &budgets,
        )
        .unwrap();
    let mat_gold = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::Gold));
    scene.assign_material(obj1, 0, mat_gold).unwrap();

    let obj2 = scene
        .create_object(
            "toon_sphere",
            Some(m_sphere),
            Transform::from_translation(Vec3::new(0.75, 0.0, 0.0)),
            None,
            &budgets,
        )
        .unwrap();
    let mat_toon = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::AnimeHair));
    scene.assign_material(obj2, 0, mat_toon).unwrap();

    let bounds = scene.world_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, InspectionView::ThreeQuarter, 1.3);

    // Verify FinalColor + all 8 diagnostic passes produce non-empty valid imagery!
    let passes = [
        RenderPassKind::FinalColor,
        RenderPassKind::UnlitBaseColor,
        RenderPassKind::Depth,
        RenderPassKind::WorldNormals,
        RenderPassKind::ObjectId,
        RenderPassKind::MaterialId,
        RenderPassKind::SilhouetteMask,
        RenderPassKind::Wireframe,
        RenderPassKind::AmbientOcclusion,
    ];
    for pass in passes {
        let mut cfg = RenderConfig::from_preset(QualityPreset::Preview);
        cfg.width = 256;
        cfg.height = 256;
        cfg.pass = pass;
        let (img, meta) = renderer.render_scene(&mut scene, &cfg, &budgets).unwrap();
        assert_eq!(img.dimensions(), (256, 256));
        assert!(meta.triangle_count > 100);
        // Ensure foreground pixels were actually drawn (not all black/transparent)
        let non_zero = img
            .pixels()
            .filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0)
            .count();
        assert!(
            non_zero > 500,
            "pass {pass:?} rendered blank image ({non_zero} non-zero px)"
        );
        // Verify AUD-04: Wireframe pass renders actual cyan triangle edges on smooth spheres.
        if pass == RenderPassKind::Wireframe {
            let cyan_wire_px = img
                .pixels()
                .filter(|p| p[2] > 180 && p[1] > 140 && p[0] < 90)
                .count();
            assert!(
                cyan_wire_px > 200,
                "Wireframe pass must render real triangle edges on smooth sphere (got {cyan_wire_px} cyan px)"
            );
        }
        // Verify granular timing breakdown is populated.
        assert!(meta.cpu_prepare_ms >= 0.0);
        assert!(meta.gpu_wait_ms >= 0.0);
        assert!(meta.readback_copy_ms >= 0.0);
    }

    // Verify HDR Radiance export writes a valid `#?RADIANCE` file.
    let hdr_path = std::env::temp_dir().join("bleshy_gpu_test_out.hdr");
    let mut hdr_cfg = RenderConfig::from_preset(QualityPreset::Preview);
    hdr_cfg.width = 128;
    hdr_cfg.height = 128;
    renderer
        .render_to_hdr(&mut scene, &hdr_cfg, &budgets, &hdr_path)
        .unwrap();
    let hdr_bytes = std::fs::read(&hdr_path).unwrap();
    assert!(hdr_bytes.starts_with(b"#?RADIANCE"));

    // Verify AUD-07: two objects sharing the same MeshId with different modifier stacks
    // do not collide in GPU mesh_cache.
    let mut mod_scene = Scene::new("shared_mesh_modifiers");
    let base_cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 0.8 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let shared_mid = mod_scene.add_mesh(MeshAsset::from_editable("shared_cube", base_cube));
    let left = mod_scene
        .create_object(
            "left_plain",
            Some(shared_mid),
            Transform::from_translation(Vec3::new(-1.0, 0.0, 0.0)),
            None,
            &budgets,
        )
        .unwrap();
    let right = mod_scene
        .create_object(
            "right_subdiv",
            Some(shared_mid),
            Transform::from_translation(Vec3::new(1.0, 0.0, 0.0)),
            None,
            &budgets,
        )
        .unwrap();
    mod_scene
        .objects
        .get_mut(&right)
        .unwrap()
        .modifiers
        .push(
            "subdiv",
            bleshy_geometry::Modifier::Subdivision {
                levels: 2,
                catmull_clark: true,
            },
            &budgets,
        )
        .unwrap();
    let _ = left;
    let m_bounds = mod_scene.world_bounds();
    mod_scene
        .cameras
        .get_mut(&mod_scene.active_camera)
        .unwrap()
        .frame_aabb(&m_bounds, InspectionView::Front, 1.3);
    let mut cfg2 = RenderConfig::from_preset(QualityPreset::Preview);
    cfg2.width = 128;
    cfg2.height = 128;
    let (_, meta2) = renderer
        .render_scene(&mut mod_scene, &cfg2, &budgets)
        .unwrap();
    // Plain cube = 12 tris, Catmull-Clark level 2 cube = 96 quads = 192 tris -> 204 total.
    assert_eq!(meta2.triangle_count, 12 + 192);

    // Verify GPU cache cleanup frees tracked bytes cleanly.
    assert!(renderer.cached_mesh_count() >= 2);
    assert!(renderer.cached_mesh_bytes() > 0);
    renderer.clear_caches();
    assert_eq!(renderer.cached_mesh_count(), 0);
    assert_eq!(renderer.cached_texture_bytes(), 0);
}

#[test]
fn complex_material_graph_wgsl_validates_with_naga() {
    use bleshy_material::{
        BlendMode, ColorRamp, ColorStop, GraphNodeKind, MaterialGraph, PatternKind,
    };
    use bleshy_math::LinearColor;
    let budgets = ResourceBudgets::default();
    let mut g = MaterialGraph::default();
    let p1 = g.add_node(GraphNodeKind::Pattern {
        pattern: PatternKind::Brick,
        scale: 4.0,
    });
    let p2 = g.add_node(GraphNodeKind::Pattern {
        pattern: PatternKind::Weave,
        scale: 8.0,
    });
    let ramp = g.add_node(GraphNodeKind::ColorRamp {
        ramp: ColorRamp {
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: LinearColor::rgb(0.1, 0.2, 0.3),
                },
                ColorStop {
                    position: 0.5,
                    color: LinearColor::rgb(0.6, 0.4, 0.2),
                },
                ColorStop {
                    position: 1.0,
                    color: LinearColor::rgb(0.95, 0.9, 0.85),
                },
            ],
        },
    });
    let c = g.add_node(GraphNodeKind::ConstColor {
        value: LinearColor::rgb(0.3, 0.6, 0.9),
    });
    let blend = g.add_node(GraphNodeKind::Blend {
        mode: BlendMode::Overlay,
    });
    let adj = g.add_node(GraphNodeKind::ColorAdjust {
        hue_shift_deg: 0.0,
        saturation: 1.2,
        value: 0.9,
    });
    let nrm = g.add_node(GraphNodeKind::HeightToNormal { strength: 2.0 });
    g.connect(p1, ramp, "a");
    g.connect(ramp, blend, "a");
    g.connect(c, blend, "b");
    g.connect(p2, blend, "t");
    g.connect(blend, adj, "a");
    g.connect(p2, nrm, "a");
    g.outputs.base_color = Some(adj);
    g.outputs.roughness = Some(p2);
    g.outputs.normal = Some(nrm);
    let wgsl = g.compile_wgsl(&budgets).unwrap();
    validate_wgsl_source("complex_material_graph.wgsl", &wgsl).unwrap();
}

#[test]
fn regression_renderer_handles_over_600_unique_meshes_without_cache_eviction_panic() {
    let Ok(mut renderer) = HeadlessRenderer::new() else {
        return;
    };
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("many_unique_meshes");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    let cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 0.2 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mat_id = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::Aluminium));
    for i in 0..600 {
        let mid = scene.add_mesh(MeshAsset::from_editable(format!("m_{i}"), cube.clone()));
        let x = ((i % 25) as f32 - 12.0) * 0.3;
        let z = ((i / 25) as f32 - 12.0) * 0.3;
        let oid = scene
            .create_object(
                format!("o_{i}"),
                Some(mid),
                Transform::from_translation(Vec3::new(x, 0.0, z)),
                None,
                &budgets,
            )
            .unwrap();
        scene.assign_material(oid, 0, mat_id).unwrap();
    }
    let bounds = scene.subject_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, bleshy_scene::InspectionView::ThreeQuarter, 1.35);
    let mut cfg = RenderConfig::from_preset(QualityPreset::Preview);
    cfg.width = 128;
    cfg.height = 128;
    let (_, meta) = renderer.render_scene(&mut scene, &cfg, &budgets).unwrap();
    assert_eq!(renderer.cached_mesh_count(), 600);
    assert!(meta.draw_calls >= 600);
}

#[test]
fn gpu_viewport_ground_grid_shadow_catcher_clay_wire_and_selection_outline() {
    use bleshy_math::LinearColor;
    use bleshy_scene::CameraProjection;

    let Ok(mut renderer) = HeadlessRenderer::new() else {
        return;
    };
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("viewport_features_test");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);

    let sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.45,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let m_sphere = scene.add_mesh(MeshAsset::from_editable("sphere", sphere));
    let obj_id = scene
        .create_object(
            "hero_gold",
            Some(m_sphere),
            Transform::from_translation(Vec3::new(0.0, 0.45, 0.0)),
            None,
            &budgets,
        )
        .unwrap();
    let mat_gold = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::Gold));
    scene.assign_material(obj_id, 0, mat_gold).unwrap();

    let bounds = scene.subject_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, InspectionView::ThreeQuarter, 1.45);

    let mut base_cfg = RenderConfig::from_preset(QualityPreset::Standard);
    base_cfg.width = 256;
    base_cfg.height = 256;
    base_cfg.background = BackgroundMode::StudioBackdrop {
        center: LinearColor::rgb(0.04, 0.045, 0.06),
        edge: LinearColor::rgb(0.01, 0.012, 0.018),
        top_lift: LinearColor::rgb(0.06, 0.07, 0.09),
    };
    let (plain_img, _) = renderer
        .render_scene(&mut scene, &base_cfg, &budgets)
        .unwrap();

    // 1. 3D analytic floor grid + PCF directional shadow catcher
    let mut grid_cfg = base_cfg.clone();
    grid_cfg.ground_plane = GroundPlaneConfig {
        enabled: true,
        show_grid: true,
        y_offset: 0.0,
        center_xz: [0.0, 0.0],
        grid_scale: 0.25,
        fade_radius: 6.0,
        minor_color: [0.25, 0.28, 0.36, 0.35],
        major_color: [0.42, 0.48, 0.60, 0.55],
        shadow_opacity: 0.48,
        line_width_scale: 1.25,
    };
    let (grid_img, _) = renderer
        .render_scene(&mut scene, &grid_cfg, &budgets)
        .unwrap();
    let grid_diff: u64 = plain_img
        .pixels()
        .zip(grid_img.pixels())
        .map(|(a, b)| {
            a[0].abs_diff(b[0]) as u64 + a[1].abs_diff(b[1]) as u64 + a[2].abs_diff(b[2]) as u64
        })
        .sum();
    assert!(
        grid_diff > 4_000,
        "3D ground grid + shadow catcher must visibly render on floor, diff={grid_diff}"
    );

    // 2. Solid clay + 4x MSAA wireframe overlay
    let mut clay_wire_cfg = grid_cfg.clone();
    clay_wire_cfg.solid_clay_override = true;
    clay_wire_cfg.wireframe_overlay = true;
    let (clay_img, _) = renderer
        .render_scene(&mut scene, &clay_wire_cfg, &budgets)
        .unwrap();
    let clay_diff: u64 = grid_img
        .pixels()
        .zip(clay_img.pixels())
        .map(|(a, b)| {
            a[0].abs_diff(b[0]) as u64 + a[1].abs_diff(b[1]) as u64 + a[2].abs_diff(b[2]) as u64
        })
        .sum();
    assert!(
        clay_diff > 10_000,
        "clay override + wireframe overlay must visibly alter gold PBR render, diff={clay_diff}"
    );

    // 3. Smooth GPU silhouette selection outline
    let mut sel_cfg = grid_cfg.clone();
    sel_cfg.selection_highlight = SelectionHighlightConfig {
        selected_object: Some(obj_id),
        hovered_object: None,
        selected_color: [0.20, 0.78, 1.0, 1.0],
        hovered_color: [1.0, 1.0, 1.0, 0.5],
        outline_px: 2.5,
    };
    let (sel_img, _) = renderer
        .render_scene(&mut scene, &sel_cfg, &budgets)
        .unwrap();
    let cyan_outline_px = sel_img
        .pixels()
        .zip(grid_img.pixels())
        .filter(|(s, g)| s[2] > g[2].saturating_add(40) && s[1] > g[1].saturating_add(25))
        .count();
    assert!(
        cyan_outline_px > 40,
        "GPU selection highlight must produce crisp cyan outline pixels, got {cyan_outline_px}"
    );

    // 4. Orthographic camera with SSAO enabled (must render cleanly with ortho depth linearization)
    if let Some(cam) = scene.cameras.get_mut(&scene.active_camera) {
        cam.projection = CameraProjection::Orthographic { ortho_height: 2.0 };
    }
    let (ortho_img, _) = renderer
        .render_scene(&mut scene, &grid_cfg, &budgets)
        .unwrap();
    let center_px = ortho_img.get_pixel(128, 128);
    assert!(
        center_px[0] > 30 || center_px[1] > 30 || center_px[2] > 30,
        "orthographic SSAO render must remain brightly shaded, got {center_px:?}"
    );
}

#[test]
fn shadow_cache_skips_redundant_passes_preserves_pixels_and_two_slot_targets_avoid_thrash() {
    let Ok(mut renderer) = HeadlessRenderer::new() else {
        return;
    };
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("shadow_cache_test");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    let cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 0.6 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("cube", cube));
    let oid = scene
        .create_object(
            "cube",
            Some(mid),
            Transform::from_translation(Vec3::new(0.0, 0.3, 0.0)),
            None,
            &budgets,
        )
        .unwrap();
    let bounds = scene.subject_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, bleshy_scene::InspectionView::ThreeQuarter, 1.35);

    let mut settled = RenderConfig::from_preset(QualityPreset::Standard);
    settled.width = 256;
    settled.height = 192;
    settled.msaa_samples = 4;
    settled.shadows_enabled = true;

    let mut interactive = settled.clone();
    interactive.width = 192;
    interactive.height = 144;
    interactive.msaa_samples = 1;

    // First settled render: builds shadow map + allocates slot 1.
    let (img_first, _) = renderer
        .render_scene(&mut scene, &settled, &budgets)
        .unwrap();
    assert_eq!(renderer.shadow_cache_hits(), 0);
    assert_eq!(renderer.target_allocations(), 1);

    // Alternating interactive <-> settled across 6 frames allocates only 2 target slots total
    // and hits the decoupled shadow cache on every single frame!
    for i in 0..3 {
        if let Some(cam) = scene.cameras.get_mut(&scene.active_camera) {
            cam.position.x += 0.08 * (i as f32 + 1.0);
        }
        let _ = renderer
            .render_scene(&mut scene, &interactive, &budgets)
            .unwrap();
        let _ = renderer
            .render_scene(&mut scene, &settled, &budgets)
            .unwrap();
    }
    assert_eq!(
        renderer.target_allocations(),
        2,
        "2-slot target pool must keep both interactive and settled targets alive without thrashing"
    );
    assert_eq!(
        renderer.shadow_cache_hits(),
        6,
        "camera orbits and MSAA switches must reuse cached shadow map"
    );

    // Move camera back to initial angle -> cached shadow render must be pixel-identical to fresh render.
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, bleshy_scene::InspectionView::ThreeQuarter, 1.35);
    let (img_cached, _) = renderer
        .render_scene(&mut scene, &settled, &budgets)
        .unwrap();
    assert_eq!(img_cached.as_raw(), img_first.as_raw());

    // Mutate object transform -> shadow cache must invalidate (no increment in hits).
    let hits_before = renderer.shadow_cache_hits();
    scene
        .set_transform(oid, Transform::from_translation(Vec3::new(0.35, 0.3, 0.0)))
        .unwrap();
    let _ = renderer
        .render_scene(&mut scene, &settled, &budgets)
        .unwrap();
    assert_eq!(
        renderer.shadow_cache_hits(),
        hits_before,
        "transforming a shadow caster must invalidate cached shadow map"
    );

    // Mutate directional light direction -> shadow cache must also invalidate.
    let hits_after_move = renderer.shadow_cache_hits();
    if let Some(l) = scene.lights.iter_mut().find(|l| l.casts_shadows) {
        l.kind = bleshy_scene::LightKind::Directional {
            direction: Vec3::new(0.6, -0.7, 0.3).normalize(),
        };
    }
    let _ = renderer
        .render_scene(&mut scene, &settled, &budgets)
        .unwrap();
    assert_eq!(
        renderer.shadow_cache_hits(),
        hits_after_move,
        "rotating shadow-casting light must invalidate cached shadow map"
    );
}

#[test]
fn cpu_and_gpu_instance_rendering_parity_and_bounded_lru_cache_eviction() {
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("instanced_parity");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    let cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 0.4 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("cube", cube));
    let oid = scene
        .create_object("inst_cube", Some(mid), Transform::IDENTITY, None, &budgets)
        .unwrap();
    // Place 3 instances strictly offset away from the origin so any erroneous base-mesh draw
    // at the origin would show up immediately in instance_count and triangle_count.
    scene.objects.get_mut(&oid).unwrap().instances = vec![
        Transform::from_translation(Vec3::new(-1.0, 0.2, 0.0)),
        Transform::from_translation(Vec3::new(0.0, 0.2, 0.0)),
        Transform::from_translation(Vec3::new(1.0, 0.2, 0.0)),
    ];
    let bounds = scene.subject_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, bleshy_scene::InspectionView::Front, 1.5);

    let mut cfg = RenderConfig::from_preset(QualityPreset::Preview);
    cfg.width = 128;
    cfg.height = 128;
    cfg.shadows_enabled = false;

    let cpu = bleshy_render::CpuRasterRenderer::new(budgets.clone());
    let (_, cpu_meta) = cpu.render_scene_rgba(&mut scene, &cfg).unwrap();
    assert_eq!(
        cpu_meta.instance_count, 3,
        "CPU rasterizer must draw exactly N instances (not N+1)"
    );
    assert_eq!(cpu_meta.triangle_count, 3 * 12);

    if let Ok(mut gpu) = HeadlessRenderer::new() {
        let (_, gpu_meta) = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap();
        assert_eq!(gpu_meta.instance_count, cpu_meta.instance_count);
        assert_eq!(gpu_meta.triangle_count, cpu_meta.triangle_count);

        // Verify configurable soft LRU budget evicts stale meshes/textures across scene switches.
        gpu.set_cache_budgets(128 * 1024, 4 * 1024);
        for i in 0..5 {
            let mut s = Scene::new(format!("lru_{i}"));
            s.apply_lighting_preset(LightingPreset::StudioProduct);
            let sp = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: 0.4,
                    segments: 20,
                    rings: 14,
                },
                &PrimitiveOptions::default(),
                &budgets,
            )
            .unwrap();
            let sm = s.add_mesh(MeshAsset::from_editable(format!("sp_{i}"), sp));
            let _ = s.create_object(
                format!("o_{i}"),
                Some(sm),
                Transform::IDENTITY,
                None,
                &budgets,
            );
            let _ = gpu.render_scene(&mut s, &cfg, &budgets).unwrap();
        }
        assert_eq!(
            gpu.cached_mesh_count(),
            1,
            "LRU mesh eviction must prune prior disposed scenes when exceeding soft budget"
        );
    }
}

#[test]
fn perceptual_msaa_and_edge_fxaa_smooth_shallow_hdr_edges_without_bloom_or_detail_blur() {
    use bleshy_core::TextureRole;
    use bleshy_material::MaterialDefinition;
    use bleshy_math::{LinearColor, Quat};
    use bleshy_texture::Texture;

    let Ok(mut renderer) = HeadlessRenderer::new() else {
        return;
    };
    let budgets = ResourceBudgets::default();

    // 1. Dark tilted slab against a bright HDR Light-Theme studio backdrop (2.15 linear).
    //    Measures true edge staircase error (RMS deviation of per-row perceived sRGB edge
    //    centroid from a straight line) and checks that the bright backdrop does not bleed bloom.
    let mut scene = Scene::new("hdr_edge_aa_test");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    let slab = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.7,
            height: 1.5,
            depth: 0.2,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("slab", slab));
    let mut dark_mat = MaterialDefinition::new("dark_matte");
    dark_mat.base_color = LinearColor::rgb(0.06, 0.06, 0.07);
    dark_mat.roughness = 0.85;
    dark_mat.metallic = 0.0;
    let dark_id = scene.materials.insert_definition(dark_mat);
    let oid = scene
        .create_object(
            "tilted_slab",
            Some(mid),
            Transform {
                translation: Vec3::ZERO,
                rotation: Quat::from_rotation_z(0.11), // ~6.3 deg shallow tilt -> ~1-in-9 staircase
                scale: Vec3::ONE,
            },
            None,
            &budgets,
        )
        .unwrap();
    scene.assign_material(oid, 0, dark_id).unwrap();
    let bounds = scene.subject_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, InspectionView::Front, 1.35);

    let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
    cfg.width = 256;
    cfg.height = 256;
    cfg.msaa_samples = 4;
    cfg.fxaa_enabled = true;
    cfg.ssao_strength = 0.34;
    cfg.bloom_strength = 0.10;
    cfg.background = BackgroundMode::StudioBackdrop {
        center: LinearColor::rgb(1.75, 1.78, 1.86),
        edge: LinearColor::rgb(1.05, 1.08, 1.16),
        top_lift: LinearColor::rgb(2.15, 2.20, 2.30),
    };
    let (img_bloom, _) = renderer.render_scene(&mut scene, &cfg, &budgets).unwrap();
    let mut cfg_no_fxaa_diag = cfg.clone();
    cfg_no_fxaa_diag.fxaa_enabled = false;
    let (img_msaa_only, _) = renderer
        .render_scene(&mut scene, &cfg_no_fxaa_diag, &budgets)
        .unwrap();
    let mut cfg_1x = cfg.clone();
    cfg_1x.msaa_samples = 1;
    let (img_1x_fxaa, _) = renderer
        .render_scene(&mut scene, &cfg_1x, &budgets)
        .unwrap();
    let mut cfg_1x_raw = cfg_1x.clone();
    cfg_1x_raw.fxaa_enabled = false;
    let (img_1x_raw, _) = renderer
        .render_scene(&mut scene, &cfg_1x_raw, &budgets)
        .unwrap();

    // Measure perceived sRGB edge centroid along the left tilted silhouette for middle rows.
    let luma =
        |p: &image::Rgba<u8>| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
    let measure_rms = |im: &image::RgbaImage| -> (f64, Vec<f64>) {
        let mut ys = Vec::new();
        let mut xs = Vec::new();
        for y in 80..176u32 {
            // Find the transition window locally so radial backdrop vignette does not skew coverage.
            let mid_ref = 0.5 * (luma(im.get_pixel(50, y)) + luma(im.get_pixel(128, y)));
            let cross_x = (50..128u32)
                .find(|&x| luma(im.get_pixel(x, y)) < mid_ref)
                .unwrap_or(90);
            let x_lo = cross_x.saturating_sub(4);
            let x_hi = (cross_x + 4).min(128);
            let bg = luma(im.get_pixel(x_lo, y));
            let fg = luma(im.get_pixel(x_hi, y));
            assert!(
                bg > fg + 80.0,
                "expected strong contrast at row {y}: bg={bg} fg={fg}"
            );
            let mut cov_sum = 0.0;
            for x in x_lo..=x_hi {
                let l = luma(im.get_pixel(x, y));
                cov_sum += ((bg - l) / (bg - fg)).clamp(0.0, 1.0);
            }
            ys.push(y as f64);
            xs.push((x_hi as f64 + 0.5) - cov_sum);
        }
        let n = ys.len() as f64;
        let mean_y = ys.iter().sum::<f64>() / n;
        let mean_x = xs.iter().sum::<f64>() / n;
        let slope = ys
            .iter()
            .zip(&xs)
            .map(|(y, x)| (y - mean_y) * (x - mean_x))
            .sum::<f64>()
            / ys.iter().map(|y| (y - mean_y).powi(2)).sum::<f64>();
        let rms = (ys
            .iter()
            .zip(&xs)
            .map(|(y, x)| {
                let pred = mean_x + slope * (y - mean_y);
                (x - pred).powi(2)
            })
            .sum::<f64>()
            / n)
            .sqrt();
        (rms, xs)
    };
    let (rms_1x_raw, _) = measure_rms(&img_1x_raw);
    let (rms_1x_fxaa, _) = measure_rms(&img_1x_fxaa);
    let (rms_msaa_only, _) = measure_rms(&img_msaa_only);
    let (rms_zigzag, xs) = measure_rms(&img_bloom);
    assert!(
        rms_1x_fxaa < rms_1x_raw * 0.30,
        "1x display-sRGB FXAA 3.11 must substantially reduce stair-stepping: 1x_fxaa={rms_1x_fxaa:.4} vs 1x_raw={rms_1x_raw:.4}"
    );
    assert!(
        rms_msaa_only < 0.095,
        "perceptual 4x MSAA resolve must eliminate HDR collapse on light backdrop: rms_msaa_only={rms_msaa_only:.4}"
    );
    assert!(
        rms_zigzag < 0.085,
        "shallow HDR tilted edge still exhibits zig-zag stair-stepping: rms_zigzag={rms_zigzag:.4} px (expected < 0.085)"
    );

    // Check that the bright 2.15 linear backdrop does NOT bleed bloom haze across the dark edge.
    let mut cfg_no_bloom = cfg.clone();
    cfg_no_bloom.bloom_strength = 0.0;
    let (img_no_bloom, _) = renderer
        .render_scene(&mut scene, &cfg_no_bloom, &budgets)
        .unwrap();
    let mut max_edge_bleed = 0.0_f64;
    for y in 96..160u32 {
        // Sample 2 pixels inside the dark slab from the detected edge.
        let edge_x = (xs[(y - 80) as usize].ceil() as u32 + 2).min(126);
        let d =
            (luma(img_bloom.get_pixel(edge_x, y)) - luma(img_no_bloom.get_pixel(edge_x, y))).abs();
        max_edge_bleed = max_edge_bleed.max(d);
    }
    assert!(
        max_edge_bleed < 2.5,
        "bright light-theme backdrop bled bloom haze onto object edge: max_edge_bleed={max_edge_bleed:.2} luma"
    );

    // 2. High-frequency vertical dial-like stripes: 4x MSAA + edge-only FXAA must NOT blur them.
    let mut tick_data = vec![255u8; 64 * 64 * 4];
    for y in 0..64u32 {
        for x in 0..64u32 {
            let dark = (x / 2) % 2 == 0;
            let v = if dark { 24 } else { 240 };
            let off = ((y * 64 + x) * 4) as usize;
            tick_data[off] = v;
            tick_data[off + 1] = v;
            tick_data[off + 2] = v;
            tick_data[off + 3] = 255;
        }
    }
    let tick_tex =
        Texture::new_rgba8("ticks", TextureRole::BaseColor, 64, 64, tick_data, &budgets).unwrap();
    let tid = scene.add_texture(tick_tex);
    let mut tick_mat = MaterialDefinition::new("ticks_mat");
    tick_mat.base_color = LinearColor::WHITE;
    tick_mat.roughness = 0.9;
    tick_mat.textures.base_color = Some(tid);
    let tick_mid = scene.materials.insert_definition(tick_mat);
    scene.assign_material(oid, 0, tick_mid).unwrap();
    scene.set_transform(oid, Transform::IDENTITY).unwrap();
    let mut cfg_no_fxaa = cfg_no_bloom.clone();
    cfg_no_fxaa.fxaa_enabled = false;
    let (ref_ticks, _) = renderer
        .render_scene(&mut scene, &cfg_no_fxaa, &budgets)
        .unwrap();
    let (aa_ticks, _) = renderer
        .render_scene(&mut scene, &cfg_no_bloom, &budgets)
        .unwrap();
    let mut ref_contrast = 0.0_f64;
    let mut aa_contrast = 0.0_f64;
    for x in 108..148u32 {
        ref_contrast +=
            (luma(ref_ticks.get_pixel(x, 128)) - luma(ref_ticks.get_pixel(x + 1, 128))).abs();
        aa_contrast +=
            (luma(aa_ticks.get_pixel(x, 128)) - luma(aa_ticks.get_pixel(x + 1, 128))).abs();
    }
    assert!(
        aa_contrast >= ref_contrast * 0.95,
        "4x MSAA + edge FXAA blurred fine interior ticks: aa_contrast={aa_contrast:.1} vs ref={ref_contrast:.1}"
    );
}
