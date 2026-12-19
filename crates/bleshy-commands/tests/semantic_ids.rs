use bleshy_commands::CommandEngine;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn call(e: &mut CommandEngine, cmd: Value) -> Value {
    let result = e.execute(serde_json::from_value(cmd).unwrap());
    assert!(result.ok, "{:?}", result.error);
    result.data.unwrap()
}

#[test]
fn upgrade_matches_renamed_parts_instead_of_display_names() {
    let mut e = CommandEngine::new("identity", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"oscilloscope","quality":"draft"}),
    )["root_id"]
        .clone();
    let part = e
        .scene
        .objects
        .values_mut()
        .find(|o| o.name.ends_with("/housing_1"))
        .unwrap();
    let id = part.id;
    let previous = std::mem::replace(&mut part.name, "My custom part".into());
    let mut transform = part.local_transform;
    transform.translation.x += 0.35;
    e.scene.set_transform(id, transform).unwrap();
    let original = identities(&e);
    let enclosure = e.scene.objects[&id].parent.unwrap();
    e.scene.objects.get_mut(&enclosure).unwrap().name = "Custom group".into();
    let root_id = serde_json::from_value(root.clone()).unwrap();
    e.scene.objects.get_mut(&root_id).unwrap().name = "Custom asset".into();
    call(
        &mut e,
        json!({"op":"set_generation_profile","object_id":root,"quality":"studio"}),
    );
    assert!(
        e.scene.find_object_by_name(&previous).is_none(),
        "recreated {previous}"
    );
    assert_eq!(
        e.scene.objects[&root_id]
            .children
            .iter()
            .filter(|id| e.scene.objects[id]
                .metadata
                .get("region")
                .is_some_and(|s| s == "enclosure"))
            .count(),
        1
    );
    let upgraded = identities(&e);
    assert!(upgraded.len() > original.len());
    for (key, value) in original {
        assert_eq!(upgraded[&key], value);
    }
    assert_eq!(e.scene.objects[&id].name, "My custom part");
    assert_eq!(e.scene.objects[&id].local_transform, transform);
}

fn identities(e: &CommandEngine) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    for o in e.scene.objects.values() {
        let key = match o.metadata.get("semantic_id") {
            Some(key) => {
                assert!(key.starts_with(&format!("{}/", o.parent.unwrap())));
                key.clone()
            }
            None => o.id.to_string(),
        };
        assert!(result.insert(key, o.id.to_string()).is_none());
    }
    result
}

#[test]
fn semantic_lookup_is_scoped_to_the_instance_and_ignores_name_collisions() {
    let mut e = CommandEngine::new("lookup", Default::default());
    for name in ["Left", "Right"] {
        call(
            &mut e,
            json!({"op":"generate","intent":"oscilloscope","name":name,"quality":"draft"}),
        );
    }
    let rows = call(&mut e, json!({"op":"inspect_regions","query":"housing_1"}));
    assert_eq!(rows["total"], 2);
    let key = &rows["items"][0]["semantic_id"];
    assert_ne!(*key, rows["items"][1]["semantic_id"]);
    let other = serde_json::from_value(rows["items"][1]["id"].clone()).unwrap();
    e.scene.objects.get_mut(&other).unwrap().name = key.as_str().unwrap().to_owned();
    let found = call(&mut e, json!({"op":"inspect_regions","query":key}));
    assert_eq!(found["total"], 1);
    assert_eq!(found["items"][0]["id"], rows["items"][0]["id"]);
}

#[test]
fn identity_survives_edit_history_checkpoint_and_native_reload() {
    let mut e = CommandEngine::new("identity", Default::default());
    let root = call(&mut e, json!({"op":"generate","intent":"bedroom"}))["root_id"].clone();
    let row =
        call(&mut e, json!({"op":"inspect_regions","query":"mattress_1"}))["items"][0].clone();
    let id = &row["id"];
    let key = &row["semantic_id"];
    assert!(key.as_str().unwrap().ends_with("/part:mattress_1"));
    let initial = identities(&e);
    let checkpoint = call(&mut e, json!({"op":"create_checkpoint","label":"before"}));
    let mut transform =
        e.scene.objects[&serde_json::from_value(id.clone()).unwrap()].local_transform;
    transform.translation.x += 0.1;
    call(
        &mut e,
        json!({"op":"transform_object","object_id":id,"transform":transform}),
    );
    assert_eq!(identities(&e), initial);
    let copy = call(
        &mut e,
        json!({"op":"edit_region","object_id":id,"action":"duplicate","amount":1.0}),
    );
    assert_ne!(copy["object_id"], *id);
    let edited = identities(&e);
    assert_eq!(edited.len(), initial.len() + 1);
    call(&mut e, json!({"op":"undo"}));
    assert_eq!(identities(&e), initial);
    call(&mut e, json!({"op":"redo"}));
    assert_eq!(identities(&e), edited);
    let path = std::env::temp_dir().join(format!("{}.bscene.json", e.scene.id));
    call(&mut e, json!({"op":"save_scene","path":path}));
    let mut loaded = CommandEngine::new("reload", Default::default());
    call(&mut loaded, json!({"op":"load_scene","path":path}));
    std::fs::remove_file(path).unwrap();
    assert_eq!(identities(&loaded), edited);
    call(
        &mut e,
        json!({"op":"restore_checkpoint","checkpoint_id":checkpoint["checkpoint_id"]}),
    );
    assert_eq!(identities(&e), initial);
    for engine in [&mut e, &mut loaded] {
        let result = call(engine, json!({"op":"inspect_regions","query":key}));
        assert_eq!(result["total"], 1);
        assert_eq!(result["items"][0]["id"], *id);
        assert_eq!(
            call(engine, json!({"op":"inspect_regions","query":root}))["items"][0]["semantic_id"],
            root
        );
    }
}

#[test]
fn legacy_generated_children_upgrade_in_place_and_conflicts_fail_atomically() {
    let mut e = CommandEngine::new("legacy", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"oscilloscope","quality":"draft"}),
    )["root_id"]
        .clone();
    for node in e.scene.objects.values_mut() {
        node.metadata.remove("semantic_id");
    }
    let original: BTreeSet<_> = e.scene.objects.keys().copied().collect();
    call(
        &mut e,
        json!({"op":"set_generation_profile","object_id":root,"quality":"standard"}),
    );
    for id in original {
        let node = &e.scene.objects[&id];
        if node.parent.is_some() {
            assert!(node.metadata.contains_key("semantic_id"));
        }
    }
    let first = e
        .scene
        .find_object_by_name("Subject/enclosure/housing_1")
        .unwrap();
    let second = e
        .scene
        .find_object_by_name("Subject/enclosure/gasket_1")
        .unwrap();
    for bad in [
        "invalid".to_string(),
        e.scene.objects[&first].metadata["semantic_id"].clone(),
    ] {
        e.scene
            .objects
            .get_mut(&second)
            .unwrap()
            .metadata
            .insert("semantic_id".into(), bad);
        let before = serde_json::to_vec(&e.scene).unwrap();
        let history = e.history.entries().len();
        let cmd = json!({"op":"set_generation_profile","object_id":root,"quality":"studio"});
        let result = e.execute(serde_json::from_value(cmd).unwrap());
        assert!(result.error.unwrap().to_string().contains("semantic ID"));
        assert!(serde_json::to_vec(&e.scene).unwrap() == before);
        assert_eq!(history, e.history.entries().len());
    }
}
