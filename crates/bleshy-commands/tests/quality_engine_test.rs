use bleshy_commands::quality_engine::{QualityLoopConfig, run_native_quality_loop};
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::ResourceBudgets;
use bleshy_geometry::PrimitiveSpec;
use bleshy_math::{Transform, Vec3};
use bleshy_scene::LightingPreset;

#[test]
fn native_zero_llm_quality_engine_repairs_floating_and_ungrounded_asset() {
    let mut engine = CommandEngine::new("defective_pedestal", ResourceBudgets::default());
    engine.execute(Command::SetLightingPreset {
        preset: LightingPreset::StudioProduct,
    });

    // Deliberately create an ungrounded pedestal (floating at y = 0.75) + a disconnected floating orb (y = 2.0)
    engine.execute(Command::CreatePrimitive {
        name: "pedestal_base".into(),
        spec: PrimitiveSpec::Cylinder {
            radius: 0.35,
            height: 0.40,
            segments: 24,
            capped: true,
        },
        transform: Transform::from_translation(Vec3::new(0.0, 0.95, 0.0)),
        smooth: true,
        region: "base".into(),
        parent_id: None,
    });
    engine.execute(Command::CreatePrimitive {
        name: "floating_finial".into(),
        spec: PrimitiveSpec::UvSphere {
            radius: 0.16,
            segments: 24,
            rings: 18,
        },
        transform: Transform::from_translation(Vec3::new(0.20, 2.05, -0.10)),
        smooth: true,
        region: "finial".into(),
        parent_id: None,
    });

    let cfg = QualityLoopConfig {
        max_iterations: 6,
        plateau_patience: 2,
        ground_y: 0.0,
        target_max_triangles: 10_000,
        preview_res: 128,
        max_wall_ms: 10_000,
    };

    let report = run_native_quality_loop(&mut engine, &cfg).expect("quality loop");
    assert!(
        report.initial_eval.grounding_error_m > 0.5,
        "expected initial grounding error, got {}",
        report.initial_eval.grounding_error_m
    );
    assert!(
        report.initial_eval.floating_part_count >= 1,
        "expected initial floating part detection"
    );
    assert!(
        report.final_score > report.initial_score + 10.0,
        "expected substantial autonomous score improvement: {:.1} -> {:.1}",
        report.initial_score,
        report.final_score
    );
    assert!(report.accepted_edits >= 2);
    assert!(
        report.final_eval.grounding_error_m < 0.03,
        "expected grounded final asset, got {:.4}m",
        report.final_eval.grounding_error_m
    );
    assert_eq!(
        report.final_eval.floating_part_count, 0,
        "expected all floating parts seated cleanly"
    );
}
