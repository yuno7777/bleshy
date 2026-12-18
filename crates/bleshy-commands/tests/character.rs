use bleshy_commands::{Command, CommandEngine};
use bleshy_core::ResourceBudgets;
use serde_json::json;

#[test]
fn invalid_character_inputs_leave_no_partial_assets() {
    for value in [
        json!({"op":"create_character","name":"A","outfit":{"hem":1.0}}),
        json!({"op":"create_character","name":"A","coat":"aéabc"}),
        json!({"op":"create_character","name":"A","outfit":{"stride":-0.2}}),
    ] {
        let mut engine = CommandEngine::new("guard", ResourceBudgets::default());
        let before = serde_json::to_value(&engine.scene).unwrap();
        let result = engine.execute(serde_json::from_value(value).unwrap());
        assert!(!result.ok);
        assert_eq!(serde_json::to_value(&engine.scene).unwrap(), before);
    }
}

#[test]
fn character_budget_and_undo_are_atomic() {
    for budget in [1000, 100000] {
        let mut engine = CommandEngine::new(
            "guard",
            ResourceBudgets {
                max_triangles: budget,
                ..Default::default()
            },
        );
        let value = json!({"op":"create_character","name":"A","outfit":{"hood":true,"cyber":true,"cargo":true,"stride":0.8}});
        let result = engine.execute(serde_json::from_value(value).unwrap());
        if budget == 1000 {
            assert!(!result.ok);
        } else {
            assert!(result.ok, "{:?}", result.error);
            assert!(engine.scene.find_object_by_name("A/servo_2").is_some());
            assert!(engine.execute(Command::Undo).ok);
        }
        assert!(engine.scene.objects.is_empty() && engine.scene.meshes.is_empty());
    }
}

#[test]
fn missing_portrait_never_falls_back_to_a_native_face() {
    let mut engine = CommandEngine::new("missing", ResourceBudgets::default());
    let spec = json!({"op":"create_character","name":"Study","portrait_path":"out/missing-portrait-fixture.bscene.json"});
    let result = engine.execute(serde_json::from_value(spec).unwrap());
    assert!(!result.ok);
    assert!(engine.scene.objects.is_empty());
}
