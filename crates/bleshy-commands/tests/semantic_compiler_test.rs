use bleshy_commands::mcp::{McpSession, handle_mcp_request};
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{QualityPreset, ResourceBudgets};
use bleshy_geometry::{
    AssetCategory, DetailQualityTier, PrimitiveSpec, SemanticAssetSpec, SemanticPartSpec,
    SpatialConstraint, StyleProfile, construction_knowledge_library,
};
use bleshy_material::{MaterialPresetKind, build_preset_material};
use bleshy_math::{Transform, Vec3};
use bleshy_render::{CpuRasterRenderer, RenderConfig};
use bleshy_scene::{InspectionView, LightingPreset};
use serde_json::json;

#[test]
fn semantic_compiler_solves_ground_attach_and_symmetry_constraints() {
    let mut engine = CommandEngine::new("semantic_test", ResourceBudgets::default());
    let spec = SemanticAssetSpec {
        name: "pedestal_lamp".into(),
        category: AssetCategory::EnvironmentProp,
        style: StyleProfile::RealisticPbr,
        quality: DetailQualityTier::Medium,
        target_height: None,
        max_triangles: Some(12_000),
        seed: 42,
        parts: vec![
            SemanticPartSpec::Primitive {
                name: "base".into(),
                spec: PrimitiveSpec::Cylinder {
                    radius: 0.25,
                    height: 0.12,
                    segments: 20,
                    capped: true,
                },
                // Deliberately floating above ground
                transform: Transform::from_translation(Vec3::new(0.0, 0.85, 0.0)),
                material: "brushed_steel".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "stem".into(),
                spec: PrimitiveSpec::Cylinder {
                    radius: 0.04,
                    height: 0.40,
                    segments: 16,
                    capped: true,
                },
                transform: Transform::from_translation(Vec3::new(0.35, 1.4, -0.2)),
                material: "gold".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "finial_l".into(),
                spec: PrimitiveSpec::UvSphere {
                    radius: 0.05,
                    segments: 12,
                    rings: 8,
                },
                transform: Transform::from_translation(Vec3::new(-0.20, 0.55, 0.0)),
                material: "gold".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "finial_r".into(),
                spec: PrimitiveSpec::UvSphere {
                    radius: 0.05,
                    segments: 12,
                    rings: 8,
                },
                // Deliberately asymmetric
                transform: Transform::from_translation(Vec3::new(0.45, 0.25, 0.12)),
                material: "gold".into(),
                intentional_open_surface: false,
            },
        ],
        constraints: vec![
            SpatialConstraint::GroundContact {
                part: "base".into(),
                ground_y: 0.0,
                hard: true,
            },
            SpatialConstraint::AttachSocket {
                parent: "base".into(),
                child: "stem".into(),
                parent_anchor: [0.0, 1.0, 0.0],
                child_anchor: [0.0, -1.0, 0.0],
                offset: [0.0, 0.0, 0.0],
                hard: true,
            },
            SpatialConstraint::BilateralSymmetry {
                left_part: "finial_l".into(),
                right_part: "finial_r".into(),
                hard: true,
            },
        ],
    };

    let resp = engine.execute(Command::CompileSemanticAsset { spec });
    assert!(resp.ok, "compile failed: {:?}", resp.error);
    let data = resp.data.expect("response data");
    assert_eq!(data["converged"].as_bool(), Some(true));
    assert!(data["max_residual"].as_f64().unwrap() < 0.005);

    engine.scene.update_world_transforms();
    let base_obj = engine
        .scene
        .objects
        .values()
        .find(|o| o.name == "pedestal_lamp_base")
        .expect("base obj");
    let stem_obj = engine
        .scene
        .objects
        .values()
        .find(|o| o.name == "pedestal_lamp_stem")
        .expect("stem obj");
    let fl = engine
        .scene
        .objects
        .values()
        .find(|o| o.name == "pedestal_lamp_finial_l")
        .expect("finial_l");
    let fr = engine
        .scene
        .objects
        .values()
        .find(|o| o.name == "pedestal_lamp_finial_r")
        .expect("finial_r");

    // Base rests on ground (height = 0.12 -> center y ≈ 0.06)
    assert!((base_obj.local_transform.translation.y - 0.06).abs() < 0.01);
    // Stem sits cleanly on top of base (y ≈ 0.12 + 0.20 = 0.32, x ≈ 0, z ≈ 0)
    assert!((stem_obj.local_transform.translation.y - 0.32).abs() < 0.015);
    assert!(stem_obj.local_transform.translation.x.abs() < 0.015);
    // Bilateral symmetry enforced
    assert!((fl.local_transform.translation.x + fr.local_transform.translation.x).abs() < 0.01);
    assert!((fl.local_transform.translation.y - fr.local_transform.translation.y).abs() < 0.01);
}

#[test]
fn dsl_and_mcp_expose_knowledge_and_organic_sculpt_commands() {
    assert!(construction_knowledge_library().len() >= 6);
    let mut session = McpSession::new(ResourceBudgets::default());
    let disc = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "bleshy_discover",
                "arguments": { "category": "knowledge", "query": "character" }
            }
        }),
    )
    .expect("discover response");
    let text = disc["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("CharacterBust") || text.contains("character_bust"));

    let dsl_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "bleshy_exec",
                "arguments": {
                    "dsl": "scene \"m4_dsl\"\nhead hero 0.70\nhand glove_r 0.30\ncloth cape 0.5 0.7\nsphere 0.3 as clay | sculpt inflate 0 0 0.3 0.25 0.04 | retopo 25"
                }
            }
        }),
    )
    .expect("dsl response");
    assert_eq!(dsl_resp["result"]["isError"], json!(false));
    assert!(session.engine.scene.objects.len() >= 10);
}

#[test]
fn toon_shader_preserves_tonal_range_without_overexposure() {
    let budgets = ResourceBudgets::default();
    let mut engine = CommandEngine::new("toon_balance", budgets.clone());
    engine.execute(Command::CreatePrimitive {
        name: "toon_sphere".into(),
        spec: PrimitiveSpec::UvSphere {
            radius: 0.5,
            segments: 32,
            rings: 24,
        },
        transform: Transform::IDENTITY,
        smooth: true,
        region: "face".into(),
        parent_id: None,
    });
    let oid = *engine.scene.objects.keys().next().unwrap();
    let mat_id = engine
        .scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::AnimeSkin));
    engine.scene.assign_material(oid, 0, mat_id).unwrap();
    engine
        .scene
        .apply_lighting_preset(LightingPreset::StylisedCharacter);
    engine.execute(Command::FrameCamera {
        view: InspectionView::ThreeQuarter,
        margin: 1.3,
    });

    let cpu = CpuRasterRenderer::new(budgets);
    let mut cfg = RenderConfig::from_preset(QualityPreset::Preview);
    cfg.width = 128;
    cfg.height = 128;
    let (img, _meta) = cpu
        .render_scene_rgba(&mut engine.scene, &cfg)
        .expect("cpu toon render");

    let mut lums = Vec::new();
    let mut blown_out = 0usize;
    for y in 24..104 {
        for x in 24..104 {
            let p = img.get_pixel(x, y);
            let lum = 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
            lums.push(lum);
            if p[0] >= 252 && p[1] >= 252 && p[2] >= 252 {
                blown_out += 1;
            }
        }
    }
    let min_l = lums.iter().copied().fold(f32::INFINITY, f32::min);
    let max_l = lums.iter().copied().fold(0.0_f32, f32::max);
    assert!(
        max_l - min_l > 25.0,
        "expected visible cel-shading tonal separation, got min={min_l:.1} max={max_l:.1}"
    );
    assert!(
        blown_out < lums.len() / 5,
        "toon shading overexposed {blown_out}/{} center pixels to pure white",
        lums.len()
    );
}
