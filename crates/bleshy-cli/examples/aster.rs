//! Run cargo run --release -p bleshy-cli --example aster
use bleshy_commands::CommandEngine;
use bleshy_core::{QualityPreset, ResourceBudgets};
use bleshy_geometry::{organic::build_outward_ellipsoid, validate_mesh};
use bleshy_material::{MaterialPresetKind as Kind, build_preset_material};
use bleshy_math::{LinearColor, Transform, Vec3};
use bleshy_render::{RenderBackend, RenderConfig, UnifiedRenderer};
use bleshy_scene::{CameraProjection, LightingPreset};
use bleshy_testkit::stress_assets::{add_obj, build_tapered_hair_lock};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let b = ResourceBudgets::default();
    let mut engine = CommandEngine::new("Aster", b.clone());
    let result=engine.execute(serde_json::from_value(serde_json::json!({
 "op":"create_character","name":"Aster","stylization":1.0,"hair_length":0.14,"hair":"#29234C","skin":"#FCD1BD","coat":"#275476","outfit":{"build":-0.65,"belt":true,"hem":0.235}
 }))?);
    if !result.ok {
        return Err(format!("{:?}", result.error).into());
    }
    let mut scene = engine.scene;
    scene.apply_lighting_preset(LightingPreset::SoftPortrait);
    let mut mat = |hex| {
        let mut m = build_preset_material(Kind::Cotton);
        m.double_sided = true;
        m.base_color = LinearColor::from_hex(hex).unwrap();
        scene.materials.insert_definition(m)
    };
    let hair = mat("#42366F");
    let ribbon = mat("#D63860");
    let gold = mat("#FFBD43");
    let mut lock = |name: &str, points: Vec<[f32; 3]>, w, d, id| {
        let mesh = build_tapered_hair_lock(
            points.into_iter().map(Vec3::from_array).collect(),
            w,
            d,
            24,
            LinearColor::rgb(0.5, 0.43, 0.67),
            LinearColor::rgb(1.25, 1.08, 1.24),
            name,
        );
        add_obj(&mut scene, name, mesh, Transform::IDENTITY, id, &b);
    };
    for s in [-1., 1.] {
        for i in 0..6 {
            let f = i as f32;
            let x = s * (0.206 + 0.016 * f);
            let y = 1.22 + 0.048 * f;
            let z = -0.09 + 0.026 * f;
            lock(
                &format!("tail_{s}_{i}"),
                vec![
                    [s * 0.11, 1.711, -0.04],
                    [s * 0.19, 1.765, z],
                    [x, 1.62, z + 0.02],
                    [x * 0.91, 1.45 + 0.014 * f, z],
                    [x * 1.19, y, z + 0.067],
                    [x * 1.34, y + 0.044, z + 0.09],
                ],
                0.044,
                0.034,
                hair,
            );
        }
        for i in 0..4 {
            let f = i as f32;
            let x = s * (0.017 + 0.028 * f);
            lock(
                &format!("bang_{s}_{i}"),
                vec![
                    [x * 0.26, 1.773, 0.039],
                    [x * 0.75, 1.757, 0.103 - 0.004 * f],
                    [x, 1.715, 0.146 - 0.006 * f],
                    [
                        x + s * 0.015,
                        1.672 + 0.009 * (f * 2.).sin(),
                        0.15 - 0.007 * f,
                    ],
                ],
                0.028,
                0.018,
                hair,
            );
        }
        lock(
            &format!("temple_{s}"),
            vec![
                [s * 0.075, 1.75, 0.076],
                [s * 0.121, 1.681, 0.091],
                [s * 0.117, 1.561, 0.095],
                [s * 0.145, 1.494, 0.121],
            ],
            0.031,
            0.019,
            hair,
        );
        for j in [-1., 1.] {
            lock(
                &format!("bow_{s}_{j}"),
                vec![
                    [s * 0.151, 1.719, 0.032],
                    [s * (0.166 + j * 0.032), 1.762, 0.041],
                    [s * (0.168 + j * 0.044), 1.789, 0.026],
                    [s * 0.151, 1.723, 0.032],
                ],
                0.026,
                0.015,
                ribbon,
            );
        }
    }
    for s in [-1., 1.] {
        let gem = build_outward_ellipsoid(
            Vec3::new(s * 0.151, 1.722, 0.047),
            Vec3::splat(0.016),
            16,
            10,
            "pin",
            [1.; 4],
        );
        add_obj(
            &mut scene,
            &format!("pin_{s}"),
            gem,
            Transform::IDENTITY,
            gold,
            &b,
        );
    }
    let out = std::path::Path::new("out/aster");
    std::fs::create_dir_all(out)?;
    let mut renderer = UnifiedRenderer::new(RenderBackend::Auto, b.clone())?;
    let cfg = RenderConfig::from_preset(QualityPreset::High);
    for (name, y, dist) in [("portrait", 1.547, 0.987), ("full", 0.9, 3.1)] {
        let cam = scene.cameras.get_mut("main").unwrap();
        cam.target = Vec3::Y * y;
        cam.position = cam.target + Vec3::new(dist * 0.135, 0.038, dist);
        cam.projection = CameraProjection::Perspective { fov_y_deg: 36. };
        renderer.render_to_png(&mut scene, &cfg, &b, out.join(format!("{name}.png")))?;
    }
    for m in scene.meshes.values() {
        assert!(validate_mesh(&m.render, false).valid, "{}", m.name);
    }
    bleshy_io::save_native_scene(&scene, &out.join("aster.bscene.json"))?;
    bleshy_io::export_glb(&mut scene, &out.join("aster.glb"))?;
    Ok(())
}
