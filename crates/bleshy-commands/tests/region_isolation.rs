use bleshy_commands::CommandEngine;
use serde_json::{Value, json};

fn call(e: &mut CommandEngine, cmd: Value) -> Value {
    let result = e.execute(serde_json::from_value(cmd).unwrap());
    assert!(result.ok, "{:?}", result.error);
    result.data.unwrap()
}

#[test]
fn inherited_lock_rejects_edits_without_changing_history_or_scene() {
    let mut e = CommandEngine::new("locks", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"oscilloscope","quality":"draft"}),
    )["root_id"]
        .clone();
    let part = e
        .scene
        .find_object_by_name("Subject/enclosure/housing_1")
        .unwrap();
    call(
        &mut e,
        json!({"op":"edit_region","action":"lock","object_id":root}),
    );
    let before = serde_json::to_vec(&e.scene).unwrap();
    let history = e.history.entries().len();
    for cmd in [
        json!({"op":"edit_region","action":"duplicate","object_id":part}),
        json!({"op":"edit_region","action":"normals","object_id":part}),
        json!({"op":"edit_region","action":"unlock","object_id":part}),
        json!({"op":"edit_region","action":"lock","object_id":part}),
        json!({"op":"finish_part","object_id":part,"color":"#ff0000","metallic":0.0,"roughness":0.5,"opacity":1.0,"emission":0.0}),
        json!({"op":"set_parent","object_id":part,"parent_id":null}),
        json!({"op":"delete_object","object_id":part}),
    ] {
        let r = e.execute(serde_json::from_value(cmd.clone()).unwrap());
        assert!(!r.ok, "{cmd}");
        assert!(r.error.unwrap().to_string().contains("locked"));
        assert_eq!(history, e.history.entries().len());
        assert!(before == serde_json::to_vec(&e.scene).unwrap());
    }
    call(
        &mut e,
        json!({"op":"edit_region","action":"unlock","object_id":root}),
    );
    call(
        &mut e,
        json!({"op":"edit_region","action":"duplicate","object_id":part}),
    );
}

#[test]
fn hierarchy_changes_cannot_bypass_a_nested_lock() {
    let mut e = CommandEngine::new("locks", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"oscilloscope","quality":"draft"}),
    )["root_id"]
        .clone();
    let group = e.scene.find_object_by_name("Subject/enclosure").unwrap();
    let sibling = e.scene.find_object_by_name("Subject/interface").unwrap();
    call(
        &mut e,
        json!({"op":"edit_region","action":"lock","object_id":group}),
    );
    let row = call(&mut e, json!({"op":"inspect_regions","query":"housing_1"}));
    assert_eq!(row["items"][0]["locked"], true);
    let before = serde_json::to_vec(&e.scene).unwrap();
    let history = e.history.entries().len();
    for cmd in [
        json!({"op":"set_parent","object_id":sibling,"parent_id":group}),
        json!({"op":"delete_object","object_id":root}),
        json!({"op":"set_parent","object_id":root,"parent_id":null}),
    ] {
        assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
        assert_eq!(history, e.history.entries().len());
        assert!(before == serde_json::to_vec(&e.scene).unwrap());
    }
}

#[test]
fn failed_edit_preserves_other_transaction_edits_and_rollback() {
    let mut e = CommandEngine::new("locks", Default::default());
    call(
        &mut e,
        json!({"op":"generate","intent":"oscilloscope","quality":"draft"}),
    );
    let group = e.scene.find_object_by_name("Subject/enclosure").unwrap();
    let part = e
        .scene
        .find_object_by_name("Subject/enclosure/housing_1")
        .unwrap();
    let sibling = e.scene.find_object_by_name("Subject/interface").unwrap();
    call(
        &mut e,
        json!({"op":"edit_region","action":"lock","object_id":group}),
    );
    let before = serde_json::to_vec(&e.scene).unwrap();
    let history = e.history.entries().len();
    for end in ["rollback_transaction", "commit_transaction"] {
        call(
            &mut e,
            json!({"op":"begin_transaction","label":"edit sibling"}),
        );
        call(
            &mut e,
            json!({"op":"edit_region","object_id":sibling,"action":"duplicate"}),
        );
        let pending = serde_json::to_vec(&e.scene).unwrap();
        let cmd = json!({"op":"edit_region","object_id":part,"action":"duplicate"});
        assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
        assert!(pending == serde_json::to_vec(&e.scene).unwrap());
        call(&mut e, json!({"op":end}));
        if end == "commit_transaction" {
            assert_eq!(e.history.entries().len(), history + 1);
            call(&mut e, json!({"op":"undo"}));
        }
        assert_eq!(e.history.entries().len(), history);
        assert!(before == serde_json::to_vec(&e.scene).unwrap());
    }
}
