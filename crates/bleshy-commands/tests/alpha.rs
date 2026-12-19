use bleshy_commands::CommandEngine;
use serde_json::{Value, json};

fn call(e: &mut CommandEngine, v: Value) -> Value {
    let r = e.execute(serde_json::from_value(v).unwrap());
    assert!(r.ok, "{:?}", r.error);
    r.data.unwrap()
}
#[test]
fn compound_heads_and_functional_interfaces() {
    for (intent, family, part) in [
        (
            "studio bookshelf speaker with a wood cabinet",
            "audio",
            "cone",
        ),
        ("desk lamp with switch", "lighting", "shade"),
        ("office desk", "casework", "top"),
        ("portable medical monitor", "instrument", "pulse"),
        ("workshop oscilloscope", "instrument", "probe"),
        ("research console", "instrument", "keycap"),
        ("field amplifier", "instrument", "jack"),
        ("industrial control panel", "instrument", "stop"),
        ("electronics workshop with a radio", "environment", "desk"),
    ] {
        let mut e = CommandEngine::new("check", Default::default());
        let d = call(&mut e, json!({"op":"generate","intent":intent}));
        assert_eq!(d["family"], family, "{intent}");
        assert!(
            e.scene.objects.values().any(|o| o.name.contains(part)),
            "{intent}: missing {part}"
        );
    }
}

#[test]
fn invalid_opposite_targets_preserve_room_and_history() {
    let mut e = CommandEngine::new("rooms", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"connected interior bedroom"}),
    )["root_id"]
        .clone();
    for part in ["/mattress_", "/desk"] {
        assert!(
            e.scene.objects.values().any(|o| o.name.contains(part)),
            "{part}"
        );
    }
    let before = serde_json::to_vec(&e.scene).unwrap();
    let history = e.history.entries().len();
    for intent in [
        "add television opposite the desk",
        "add television opposite",
        "add television opposite the bed and desk",
        "add television opposite bed opposite bed",
        "add television opposite\tthe desk",
    ] {
        let result = e.execute(
            serde_json::from_value(json!({"op":"refine_scene","root_id":root,"intent":intent}))
                .unwrap(),
        );
        assert!(!result.ok, "{intent}");
        assert!(
            result
                .error
                .unwrap()
                .to_string()
                .contains("opposite the bed")
        );
        assert_eq!(e.history.entries().len(), history);
        assert!(serde_json::to_vec(&e.scene).unwrap() == before);
    }
    call(&mut e, json!({"op":"undo"}));
    assert!(e.scene.objects.is_empty());
    call(&mut e, json!({"op":"redo"}));
    assert!(serde_json::to_vec(&e.scene).unwrap() == before);
}

#[test]
fn opposite_requires_one_recognized_bed() {
    let mut e = CommandEngine::new("rooms", Default::default());
    let root = call(&mut e, json!({"op":"generate","intent":"office"}))["root_id"].clone();
    let add = json!({"op":"refine_scene","root_id":root,"intent":"add television opposite bed"});
    let result = e.execute(serde_json::from_value(add).unwrap());
    assert!(result.error.unwrap().to_string().contains("no bed"));

    let root = call(
        &mut e,
        json!({"op":"generate","intent":"bedroom","name":"Bedroom"}),
    )["root_id"]
        .clone();
    let bed = e
        .scene
        .objects
        .values()
        .find(|o| o.name.contains("/mattress_"))
        .unwrap()
        .clone();
    e.scene
        .create_object(
            format!("{}_copy", bed.name),
            bed.mesh,
            bed.local_transform,
            bed.parent,
            &e.budgets,
        )
        .unwrap();
    let add = json!({"op":"refine_scene","root_id":root,"intent":"add television opposite bed"});
    let result = e.execute(serde_json::from_value(add).unwrap());
    assert!(result.error.unwrap().to_string().contains("multiple beds"));
}

#[test]
fn room_addition_and_navigation() {
    let mut e = CommandEngine::new("rooms", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"connected interior bedroom"}),
    )["root_id"]
        .clone();
    let before = e.scene.objects.len();
    let page = call(
        &mut e,
        json!({"op":"inspect_regions","parent":root,"limit":1}),
    );
    assert_eq!(page["next"], 1);
    assert!(
        e.scene
            .objects
            .values()
            .any(|o| o.name.ends_with("/passage"))
    );
    let d = call(
        &mut e,
        json!({"op":"refine_scene","root_id":root,"intent":"add television opposite the bed"}),
    );
    let id = serde_json::from_value(d["object_id"].clone()).unwrap();
    assert_eq!(e.scene.objects[&id].metadata["subject"], "television");
    assert!(d["position"][2].as_f64().unwrap() > 1.9);
    call(&mut e, json!({"op":"undo"}));
    assert_eq!(e.scene.objects.len(), before);
}

#[test]
fn upgrade_adds_detail_without_moving_existing_components() {
    let mut e = CommandEngine::new("detail", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"oak oscilloscope","quality":"draft"}),
    )["root_id"]
        .clone();
    let before = e.scene.objects.len();
    let id = e
        .scene
        .objects
        .values()
        .find(|o| o.mesh.is_some())
        .unwrap()
        .id;
    let mut tf = e.scene.objects[&id].local_transform;
    tf.translation.x += 0.07;
    e.scene.set_transform(id, tf).unwrap();
    call(
        &mut e,
        json!({"op":"set_generation_profile","object_id":root,"quality":"studio"}),
    );
    assert!(e.scene.objects.len() > before);
    assert_eq!(e.scene.objects[&id].local_transform, tf);
    assert!(!e.scene.textures.is_empty());
    e.scene
        .objects
        .get_mut(&id)
        .unwrap()
        .metadata
        .insert("locked".into(), "true".into());
    assert!(
        !e.execute(
            serde_json::from_value(
                json!({"op":"transform_object","object_id":root,"transform":tf})
            )
            .unwrap()
        )
        .ok
    );
}

#[test]
fn collection_is_atomic_and_replayable() {
    let mut e = CommandEngine::new("set", Default::default());
    let mut recipe = json!({"op":"generate_variants","version":1,"source":"local test","count":3,"request":{"intent":"radio","seed":42},"validate_only":true});
    call(&mut e, recipe.clone());
    assert!(e.scene.objects.is_empty());
    recipe["validate_only"] = json!(false);
    let rows = call(&mut e, recipe.clone())["variants"].clone();
    assert_ne!(rows[0]["parts"], rows[1]["parts"]);
    for label in ["/handle_", "/bracket_"] {
        assert_eq!(
            e.scene
                .objects
                .values()
                .filter(|o| o.name.contains(label))
                .count(),
            if label == "/handle_" { 3 } else { 6 }
        );
    }
    let exported = call(
        &mut e,
        json!({"op":"export_recipe","object_id":rows[0]["root_id"]}),
    );
    assert_eq!(exported["source"], "local test");
    call(&mut e, json!({"op":"undo"}));
    assert!(e.scene.objects.is_empty());
    recipe["request"]["max_parts"] = rows[0]["parts"].clone();
    assert!(!e.execute(serde_json::from_value(recipe).unwrap()).ok);
    assert!(e.scene.objects.is_empty());
    let replay = call(&mut e, exported);
    assert_eq!(replay["variants"][0]["triangles"], rows[0]["triangles"]);
}
