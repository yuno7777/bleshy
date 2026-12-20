use bleshy_core::{ErrorCode, QualityPreset, ResourceBudgets};
use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_math::{Transform, Vec3};
use bleshy_render::{HeadlessRenderer, RenderConfig, RenderPassKind};
use bleshy_scene::{InspectionView, LightKind, LightingPreset, MeshAsset, Scene};

fn gpu() -> Option<HeadlessRenderer> {
    match HeadlessRenderer::new() {
        Ok(gpu) => Some(gpu),
        Err(e) if e.code == ErrorCode::GpuUnavailable => {
            eprintln!("Skipping shadow test without an adapter: {e}");
            None
        }
        Err(e) => panic!("GPU initialization failed: {e}"),
    }
}

fn setup() -> (Scene, RenderConfig) {
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("shadow test");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    let cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 1. },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mesh = scene.add_mesh(MeshAsset::from_editable("cube", cube));
    for (name, y, scale) in [
        ("caster", 0.75, Vec3::ONE),
        ("floor", -0.1, Vec3::new(6., 0.2, 6.)),
    ] {
        let mut t = Transform::from_translation(Vec3::Y * y);
        t.scale = scale;
        scene
            .create_object(name, Some(mesh), t, None, &budgets)
            .unwrap();
    }
    let bounds = scene.subject_bounds();
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .frame_aabb(&bounds, InspectionView::ThreeQuarter, 2.);
    let mut config = RenderConfig::from_preset(QualityPreset::Preview);
    config.width = 192;
    config.height = 144;
    (scene, config)
}

#[test]
fn orbit_reuses_drag_and_settled_maps_across_target_changes() {
    let Some(mut gpu) = gpu() else { return };
    let budgets = ResourceBudgets::default();
    let (mut scene, drag) = setup();
    let mut settled = drag.clone();
    settled.shadow_resolution = 2048;
    settled.msaa_samples = 4;
    settled.width = 224;
    let (first, cold) = gpu.render_scene(&mut scene, &settled, &budgets).unwrap();
    assert!(!cold.shadow_map_cached);
    let (_, low) = gpu.render_scene(&mut scene, &drag, &budgets).unwrap();
    assert!(!low.shadow_map_cached);
    scene
        .cameras
        .get_mut(&scene.active_camera)
        .unwrap()
        .position
        .x += 0.6;
    let (orbit, warm) = gpu.render_scene(&mut scene, &settled, &budgets).unwrap();
    assert!(warm.shadow_map_cached);
    assert!(first != orbit);
    assert_eq!(warm.draw_calls + 2, cold.draw_calls);
    assert!(
        gpu.render_scene(&mut scene, &drag, &budgets)
            .unwrap()
            .1
            .shadow_map_cached
    );
    gpu.clear_caches();
    let (reference, reset) = gpu.render_scene(&mut scene, &settled, &budgets).unwrap();
    assert!(!reset.shadow_map_cached);
    assert!(orbit == reference, "orbit must match an uncached render");
}

#[test]
fn replaced_mesh_with_same_id_revision_and_bounds_rebuilds_shadows() {
    let Some(mut gpu) = gpu() else { return };
    let budgets = ResourceBudgets::default();
    let (mut scene, config) = setup();
    let (old, _) = gpu.render_scene(&mut scene, &config, &budgets).unwrap();
    let original = scene.clone();
    let mesh = &mut scene.meshes.values_mut().next().unwrap().render;
    for v in &mut std::sync::Arc::make_mut(mesh).positions {
        if v.y > 0. {
            v.x *= 0.5;
        }
    }
    let (new, edited) = gpu.render_scene(&mut scene, &config, &budgets).unwrap();
    assert!(!edited.shadow_map_cached);
    assert!(old != new);
    gpu.clear_caches();
    assert!(new == gpu.render_scene(&mut scene, &config, &budgets).unwrap().0);
    scene = original;
    let (restored, meta) = gpu.render_scene(&mut scene, &config, &budgets).unwrap();
    assert!(!meta.shadow_map_cached);
    assert!(old == restored);
}

#[test]
fn light_and_instance_changes_invalidate_but_diagnostics_never_report_hits() {
    let Some(mut gpu) = gpu() else { return };
    let (mut scene, mut cfg) = setup();
    let id = scene.find_object_by_name("caster").unwrap();
    let mut hit = |scene: &mut Scene, cfg: &RenderConfig| {
        gpu.render_scene(scene, cfg, &ResourceBudgets::default())
            .unwrap()
            .1
            .shadow_map_cached
    };
    assert!(!hit(&mut scene, &cfg));
    scene.lights[0].intensity *= 0.5;
    assert!(hit(&mut scene, &cfg));
    scene.lights[0].kind = LightKind::Directional {
        direction: Vec3::NEG_Y,
    };
    assert!(!hit(&mut scene, &cfg));
    scene.objects.get_mut(&id).unwrap().instances = [-1., 0., 1.]
        .map(|x| Transform::from_translation(Vec3::X * x))
        .to_vec();
    assert!(!hit(&mut scene, &cfg));
    // The middle instance moves without changing the light projection or scene bounds.
    scene.objects.get_mut(&id).unwrap().instances[1]
        .translation
        .x += 0.2;
    assert!(!hit(&mut scene, &cfg));
    assert!(hit(&mut scene, &cfg));
    cfg.pass = RenderPassKind::Depth;
    assert!(!hit(&mut scene, &cfg));
    cfg.pass = RenderPassKind::FinalColor;
    cfg.shadows_enabled = false;
    assert!(!hit(&mut scene, &cfg));
    cfg.shadows_enabled = true;
    assert!(hit(&mut scene, &cfg));
    cfg.shadow_resolution = 512;
    assert!(!hit(&mut scene, &cfg));
    let mut glass = bleshy_material::MaterialDefinition::new("glass");
    glass.opacity = 0.5;
    let material = scene.materials.insert_definition(glass);
    scene.assign_material(id, 0, material).unwrap();
    assert!(!hit(&mut scene, &cfg));
    assert!(hit(&mut scene, &cfg));
    cfg.solid_clay_override = true;
    assert!(!hit(&mut scene, &cfg));
    scene.objects.get_mut(&id).unwrap().visible = false;
    assert!(!hit(&mut scene, &cfg));
}

#[test]
fn offscreen_caster_still_shadows_the_visible_floor() {
    let Some(mut gpu) = gpu() else { return };
    let budgets = ResourceBudgets::default();
    let (mut scene, mut cfg) = setup();
    // Look straight down at a patch of floor to the left of the cube.
    let camera = scene.cameras.get_mut(&scene.active_camera).unwrap();
    camera.target = -Vec3::X;
    camera.position = camera.target + 4. * Vec3::Y;
    camera.up = Vec3::NEG_Z;
    camera.projection = bleshy_scene::CameraProjection::Orthographic { ortho_height: 0.6 };
    scene.lights[0].kind = LightKind::Directional {
        direction: Vec3::new(-1., -1., 0.).normalize(),
    };
    let (shadow, cold) = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap();
    assert_eq!(cold.instance_count, 1, "only the floor should be in view");
    let (reused, warm) = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap();
    assert!(warm.shadow_map_cached && reused == shadow);
    cfg.shadows_enabled = false;
    let (lit, _) = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap();
    assert!(shadow.get_pixel(96, 72)[0] < lit.get_pixel(96, 72)[0]);
}

#[test]
fn oversized_shadow_buffer_fails_cleanly_and_allows_retry() {
    let Some(mut gpu) = gpu() else { return };
    let (mut scene, cfg) = setup();
    let budgets = ResourceBudgets::default();
    let limit = gpu.ctx.adapter_info.max_buffer_size;
    gpu.ctx.adapter_info.max_buffer_size = 64;
    let err = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap_err();
    assert_eq!(err.code, ErrorCode::BudgetExceeded);
    gpu.ctx.adapter_info.max_buffer_size = limit;
    assert!(
        !gpu.render_scene(&mut scene, &cfg, &budgets)
            .unwrap()
            .1
            .shadow_map_cached
    );
}
