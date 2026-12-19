use bleshy_commands::CommandEngine;
use serde_json::json;
#[test]
fn compose_edit_and_rollback() {
    let mut e = CommandEngine::new("demo", Default::default());
    let q = json!({"op":"generate_asset","intent":"quiet study room with computer desk","seed":91,"density":2,"max_triangles":100000});
    let res = e.execute(serde_json::from_value(q).unwrap());
    assert!(res.ok, "{:?}", res.error);
    let objects = e.scene.objects.len();
    assert!(objects > 35 && e.scene.meshes.len() < objects / 2);
    let desk = e
        .scene
        .objects
        .values()
        .find(|o| o.name.ends_with("/desk"))
        .unwrap()
        .id;
    let original = e.scene.objects[&desk].local_transform;
    let r=e.execute(serde_json::from_value(json!({"op":"refine_scene","root_id":res.data.unwrap()["root_id"],"intent":"move desk closer to window"})).unwrap());
    assert!(r.ok, "{:?}", r.error);
    assert_ne!(e.scene.objects[&desk].local_transform, original);
    assert_eq!(objects, e.scene.objects.len());
    assert!(e.execute(bleshy_commands::Command::Undo).ok);
    assert_eq!(e.scene.objects[&desk].local_transform, original);
}

#[test]
fn refinement_is_scoped_and_rejects_invalid_operations() {
    let mut e = CommandEngine::new("demo", Default::default());
    let mut run = |q| e.execute(serde_json::from_value(q).unwrap());
    let root = run(json!({"op":"generate_asset","intent":"home studio"}))
        .data
        .unwrap()["root_id"]
        .clone();
    for action in [
        "make spacious",
        "add clutter to desk",
        "metal furniture",
        "change to night",
    ] {
        let r = run(json!({"op":"refine_scene","root_id":root,"intent":action}));
        assert!(r.ok, "{:?}", r.error);
    }
    let before = e.scene.objects.len();
    for action in ["add clutter to desk", "unsupported"] {
        assert!(
            !e.execute(
                serde_json::from_value(json!({"op":"refine_scene","root_id":root,"intent":action}))
                    .unwrap()
            )
            .ok
        );
        assert_eq!(before, e.scene.objects.len());
    }
}
#[test]
fn compact_geometry_and_budgets() {
    let mut e = CommandEngine::new("demo", Default::default());
    for description in [
        "warehouse",
        "market street",
        "camp by river",
        "retro terminal",
        "battery",
        "dresser",
    ] {
        let q = json!({"op":"generate_asset","intent":description,"name":description,"max_triangles":4});
        assert!(!e.execute(serde_json::from_value(q).unwrap()).ok);
        assert!(e.scene.objects.is_empty() && e.scene.meshes.is_empty());
    }
    let q = json!({"op":"generate_asset","intent":"low-poly terminal","max_triangles":1600});
    assert!(e.execute(serde_json::from_value(q).unwrap()).ok);
}
