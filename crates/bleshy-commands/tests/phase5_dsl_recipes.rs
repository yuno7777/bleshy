use bleshy_commands::dsl::{compile_dsl, execute_dsl};
use bleshy_commands::skills::search_skills;
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::ResourceBudgets;
use bleshy_geometry::{Curve3D, RecipeSpec, SemanticSelector};
use bleshy_math::{Transform, Vec2, Vec3};

#[test]
fn dsl_pipe_compiles_executes_and_renders_cpu_only() {
    let mut engine = CommandEngine::new("dsl_test", ResourceBudgets::default());
    let out_dir = std::env::temp_dir().join("bleshy_phase5_dsl");
    let _ = std::fs::create_dir_all(&out_dir);
    let out_png = out_dir.join("dsl_cpu_preview.png");
    let png_str = out_png.to_string_lossy().replace('\\', "/");

    let script = format!(
        r#"
        # Build a multi-part scene with pipe DSL and render on CPU without GPU
        scene "dsl_demo"
        recipe scifi_helmet
        box 1.2 0.12 1.2 as plinth | move 0 -0.06 0 | bevel 0.02 | uv | material concrete | validate
        sphere 0.15 as orb | move 0.5 0.3 0 | smooth 1 | color #C0392B 0.2 0.35
        lighting studio_product
        frame three_quarter
        render "{png_str}" 128 128 cpu
    "#
    );

    let (responses, bindings) = execute_dsl(&mut engine, &script).unwrap();
    assert!(responses.iter().all(|r| r.ok));
    assert!(bindings.contains_key("plinth"));
    assert!(bindings.contains_key("orb"));
    assert!(out_png.exists());
    let _ = std::fs::remove_file(&out_png);
}

#[test]
fn dsl_reports_structured_line_diagnostics_on_error() {
    let err = compile_dsl("scene \"ok\"\nunknown_op 1 2 3").unwrap_err();
    assert_eq!(err.line, 2);
    assert!(err.message.contains("unknown DSL keyword"));
    assert!(!err.hint.is_empty());
}

#[test]
fn phase5_commands_curves_recipes_selectors_craftsmanship_and_lod() {
    let mut engine = CommandEngine::new("dsl_test", ResourceBudgets::default());

    // 1. Curve tube + Revolve + Recipe
    let r_tube = engine.execute(Command::CreateTube {
        name: "pipe".into(),
        curve: Curve3D::CatmullRom {
            points: vec![
                Vec3::ZERO,
                Vec3::new(0.0, 0.5, 0.2),
                Vec3::new(0.4, 1.0, 0.0),
            ],
            closed: false,
            tension: 0.5,
        },
        radius: 0.05,
        curve_steps: 16,
        radial_segments: 10,
        transform: Transform::IDENTITY,
        parent_id: None,
    });
    assert!(r_tube.ok, "tube failed: {:?}", r_tube.error);

    let r_rev = engine.execute(Command::CreateRevolve {
        name: "chalice".into(),
        profile: vec![
            Vec2::new(0.25, 0.0),
            Vec2::new(0.08, 0.2),
            Vec2::new(0.3, 0.5),
            Vec2::new(0.28, 0.6),
        ],
        segments: 20,
        angle_rad: std::f32::consts::TAU,
        transform: Transform::from_translation(Vec3::new(1.5, 0.0, 0.0)),
        parent_id: None,
    });
    assert!(r_rev.ok, "revolve failed: {:?}", r_rev.error);
    let chalice_id = serde_json::from_value(r_rev.data.unwrap()["object_id"].clone()).unwrap();

    // 2. Semantic selector + LSCM unwrap + LOD generation
    let r_sel = engine.execute(Command::SelectSemantic {
        object_id: chalice_id,
        selector: SemanticSelector::Top { threshold: 0.5 },
    });
    assert!(r_sel.ok);

    let r_uv = engine.execute(Command::UnwrapLscm {
        object_id: chalice_id,
        angle_threshold_deg: 45.0,
        atlas_resolution: 512,
        padding_px: 4,
    });
    assert!(r_uv.ok);

    let r_lod = engine.execute(Command::GenerateLod {
        object_id: chalice_id,
        name: "chalice_lod".into(),
        target_triangles: 80,
        preserve_boundaries: true,
    });
    assert!(r_lod.ok);

    // 3. Craftsmanship analysis across scene
    let r_craft = engine.execute(Command::AnalyzeCraftsmanship {
        contact_tolerance: 0.05,
    });
    assert!(r_craft.ok);

    // 4. All 8 parametric recipes execute cleanly
    let recipes = [
        RecipeSpec::MechanicalEnclosure {
            width: 1.2,
            height: 0.7,
            depth: 0.9,
            corner_radius: 0.06,
            vent_slots: 3,
        },
        RecipeSpec::SciFiHelmet {
            radius: 0.28,
            visor_height: 0.12,
            crest_height: 0.04,
        },
        RecipeSpec::RobotLimb {
            upper_len: 0.5,
            lower_len: 0.45,
            joint_radius: 0.1,
        },
        RecipeSpec::ArchitecturalBay {
            width: 2.2,
            height: 3.0,
            depth: 0.5,
        },
        RecipeSpec::Wristwatch {
            case_radius: 0.2,
            case_thickness: 0.05,
            strap_width: 0.18,
        },
        RecipeSpec::ChairFurniture {
            seat_width: 0.5,
            seat_depth: 0.5,
            seat_height: 0.45,
            back_height: 0.5,
        },
        RecipeSpec::OrganicTree {
            trunk_height: 2.0,
            trunk_radius: 0.16,
            canopy_radius: 1.0,
        },
        RecipeSpec::CharacterBustBase {
            head_height: 0.25,
            neck_height: 0.12,
            shoulder_width: 0.4,
        },
    ];
    for (idx, spec) in recipes.into_iter().enumerate() {
        let r = engine.execute(Command::CreateRecipe {
            prefix: format!("rec_{idx}"),
            spec,
            transform: Transform::IDENTITY,
        });
        assert!(r.ok, "recipe {idx} failed: {:?}", r.error);
    }

    // 5. Skill index retrieval
    assert!(search_skills("").len() >= 8);
    assert!(!search_skills("lscm").is_empty());
    assert!(!search_skills("cpu").is_empty());
}
