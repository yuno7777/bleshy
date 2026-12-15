use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{ErrorCode, ResourceBudgets};
use bleshy_geometry::PrimitiveSpec;
use bleshy_material::MaterialPresetKind;
use bleshy_math::{Transform, Vec3};
use std::path::PathBuf;

#[test]
fn command_engine_security_budgets_and_transactions() {
    let mut engine = CommandEngine::new("cmd_test", ResourceBudgets::conservative());

    // Security: reject path traversal
    let trav = engine.execute(Command::SaveScene {
        path: PathBuf::from("../evil.bscene.json"),
    });
    assert!(!trav.ok);
    assert_eq!(trav.error.unwrap().code, ErrorCode::SecurityViolation);

    // Security: reject NaN transform
    let p_resp = engine.execute(Command::CreatePrimitive {
        name: "box1".into(),
        spec: PrimitiveSpec::Cube { size: 1.0 },
        transform: Transform::IDENTITY,
        smooth: true,
        region: "default".into(),
        parent_id: None,
    });
    assert!(p_resp.ok);
    let oid: bleshy_core::ObjectId =
        serde_json::from_value(p_resp.data.unwrap()["object_id"].clone()).unwrap();

    let bad_tf = engine.execute(Command::TransformObject {
        object_id: oid,
        transform: Transform::from_translation(Vec3::new(f32::NAN, 0.0, 0.0)),
    });
    assert!(!bad_tf.ok);
    assert_eq!(bad_tf.error.unwrap().code, ErrorCode::InvalidParameter);

    // Budget: reject runaway subdivision level
    let bad_sub = engine.execute(Command::Subdivide {
        object_id: oid,
        levels: 8,
        catmull_clark: true,
    });
    assert!(!bad_sub.ok);
    assert_eq!(bad_sub.error.unwrap().code, ErrorCode::BudgetExceeded);

    // Material creation + transaction rollback
    let m_resp = engine.execute(Command::CreateMaterialFromPreset {
        name: Some("steel".into()),
        preset: MaterialPresetKind::BrushedSteel,
    });
    assert!(m_resp.ok);
    let mid: bleshy_core::MaterialId =
        serde_json::from_value(m_resp.data.unwrap()["material_id"].clone()).unwrap();
    assert!(
        engine
            .execute(Command::AssignMaterial {
                object_id: oid,
                slot: 0,
                material_id: mid
            })
            .ok
    );

    assert!(
        engine
            .execute(Command::BeginTransaction {
                label: "experiment".into()
            })
            .ok
    );
    assert!(
        engine
            .execute(Command::SetBaseColor {
                material_id: mid,
                hex: "#FF0000".into()
            })
            .ok
    );
    assert!(engine.execute(Command::RollbackTransaction).ok);

    let inspect = engine.execute(Command::InspectMaterial { material_id: mid });
    assert!(inspect.ok);
    assert_ne!(inspect.data.unwrap()["base_color_hex"], "#FF0000");

    assert!(engine.telemetry.total_commands >= 9);
    assert!(engine.telemetry.estimated_tokens() > 0);
}

#[test]
fn example_agent_batch_script_executes_cleanly() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = manifest_dir.join("../../examples/agent_product_batch.json");
    let text = std::fs::read_to_string(script).expect("read example batch");
    let cmds: Vec<Command> = serde_json::from_str(&text).expect("parse example batch");
    let mut engine = CommandEngine::default();
    let resps = engine.execute_batch(cmds, true);
    assert!(
        resps.iter().all(|r| r.ok),
        "example batch failed: {resps:?}"
    );
}
