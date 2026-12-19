use bleshy_commands::CommandEngine;
use serde_json::json;
#[test]
fn studio() {
    for intent in [
        "copper desk lamp",
        "mint camera",
        "oak bookcase",
        "fox",
        "lighthouse",
        "round table",
    ] {
        let mut e = CommandEngine::new("Test", Default::default());
        let r = e.execute(
            serde_json::from_value(json!({"op":"generate_asset","intent":intent})).unwrap(),
        );
        assert!(r.ok, "{intent} {:?}", r.error);
    }
    let mut e = CommandEngine::new("Test", Default::default());
    assert!(
        e.execute(
            serde_json::from_value(
                json!({"op":"create_primitive","name":"Block","spec":{"kind":"cube","size":1.0}})
            )
            .unwrap()
        )
        .ok
    );
    let id = *e.scene.objects.keys().next().unwrap();
    for (action, ok) in [
        ("inset", true),
        ("extrude", true),
        ("duplicate", true),
        ("lock", true),
        ("extrude", false),
        ("unlock", true),
        ("normals", true),
    ] {
        let r = e.execute(
            serde_json::from_value(
                json!({"op":"edit_region","object_id":id,"action":action,"face":0,"amount":0.1}),
            )
            .unwrap(),
        );
        assert_eq!(r.ok, ok, "{action} {:?}", r.error);
    }
}

#[test]
fn locked_parts_reject_direct_and_material_edits() {
    let mut e = CommandEngine::new("Test", Default::default());
    assert!(
        e.execute(
            serde_json::from_value(
                json!({"op":"generate_asset","intent":"anime girl with glasses and twin buns"})
            )
            .unwrap()
        )
        .ok
    );
    assert!(e.scene.objects.values().any(|o| o.name.contains("eyewire")));
    assert!(
        e.scene
            .objects
            .values()
            .any(|o| o.name.contains("coiled_bun"))
    );
    let id = e
        .scene
        .objects
        .values()
        .find(|o| o.mesh.is_some())
        .unwrap()
        .id;
    let finish = json!({"op":"finish_part","object_id":id,"color":"#FFAA33","metallic":0.7,"roughness":0.25,"opacity":0.9,"emission":0.1});
    assert!(
        e.execute(serde_json::from_value(finish.clone()).unwrap())
            .ok
    );
    assert!(
        e.execute(
            serde_json::from_value(json!({"op":"edit_region","action":"lock","object_id":id}))
                .unwrap()
        )
        .ok
    );
    for v in [
        finish,
        json!({"op":"delete_object","object_id":id}),
        json!({"op":"subdivide","object_id":id,"levels":1}),
        json!({"op":"define_and_assign_material","object_id":id,"name":"Override"}),
    ] {
        assert!(!e.execute(serde_json::from_value(v).unwrap()).ok);
    }
    assert!(e.scene.objects.contains_key(&id));
}
#[test]
fn invalid_face_is_atomic() {
    let mut e = CommandEngine::new("Test", Default::default());
    assert!(
        e.execute(
            serde_json::from_value(json!({"op":"generate_asset","intent":"red lighthouse"}))
                .unwrap()
        )
        .ok
    );
    let obj = e.scene.objects.values().find(|o| o.mesh.is_some()).unwrap();
    let (id, mesh) = (obj.id, obj.mesh);
    let count = e.scene.meshes.len();
    assert!(!e.execute(serde_json::from_value(json!({"op":"edit_region","action":"extrude","object_id":id,"face":99999999,"amount":0.1})).unwrap()).ok);
    assert_eq!(e.scene.objects[&id].mesh, mesh);
    assert_eq!(e.scene.meshes.len(), count);
}
