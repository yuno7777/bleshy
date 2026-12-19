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
