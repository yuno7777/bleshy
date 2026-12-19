use bleshy_commands::CommandEngine;
use serde_json::{Value, json};
fn run(e: &mut CommandEngine, v: Value) -> Value {
    let r = e.execute(serde_json::from_value(v).unwrap());
    assert!(r.ok, "{:?}", r.error);
    r.data.unwrap()
}
#[test]
fn inheritance_and_atomic_limits() {
    let mut e = CommandEngine::new("profiles", Default::default());
    assert_eq!(
        run(&mut e, json!({"op":"generation_profiles"}))["profiles"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    for (scope, q) in [("project", "draft"), ("scene", "high")] {
        run(
            &mut e,
            json!({"op":"set_generation_profile","scope":scope,"quality":q}),
        );
    }
    let a = run(&mut e, json!({"op":"generate","intent":"walnut radio"}));
    assert_eq!(a["quality"], "high");
    let b = run(
        &mut e,
        json!({"op":"generate","intent":"walnut radio","quality":"draft","name":"other"}),
    );
    assert!(a["part_count"].as_u64() > b["part_count"].as_u64());
    let n = e.scene.objects.len();
    for key in [
        "max_parts",
        "max_memory_bytes",
        "max_triangles",
        "max_time_ms",
    ] {
        let cmd = json!({"op":"generate","intent":"workshop","name":"limited",(key):0});
        assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
        assert_eq!(n, e.scene.objects.len());
    }
}
#[test]
fn scoped_detail_preserves_siblings() {
    let mut e = CommandEngine::new("profiles", Default::default());
    run(
        &mut e,
        json!({"op":"generate","intent":"modern office","quality":"studio","style":"low_poly","detail_allocation":"auto","region_profiles":{"desk":"high"}}),
    );
    let desk = e
        .scene
        .objects
        .values()
        .find(|o| o.name.ends_with("/desk"))
        .unwrap()
        .id;
    let sibling = e
        .scene
        .objects
        .values()
        .find(|o| o.name.ends_with("/chair"))
        .unwrap()
        .id;
    let before = e.scene.objects[&sibling].children.clone();
    let r = run(
        &mut e,
        json!({"op":"set_generation_profile","object_id":desk,"quality":"draft"}),
    );
    assert!(r["changed"].as_u64().unwrap() > 0);
    assert_eq!(before, e.scene.objects[&sibling].children);
    assert_eq!(
        run(&mut e, json!({"op":"generation_profiles","object_id":desk}))["quality"],
        "draft"
    );
}

#[test]
fn auto_detail_always_keeps_structural_supports() {
    let mut e = CommandEngine::new("street", Default::default());
    run(
        &mut e,
        json!({"op":"generate","intent":"urban alley","quality":"draft"}),
    );
    let mut count = 0;
    for obj in e.scene.objects.values().filter(|o| {
        o.metadata
            .get("region")
            .is_some_and(|r| r.starts_with("streetlight-"))
    }) {
        assert!(
            obj.children
                .iter()
                .any(|id| e.scene.objects[id].name.contains("/post_"))
        );
        count += 1;
    }
    assert!(count > 0);
}
