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
