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
    }
}
