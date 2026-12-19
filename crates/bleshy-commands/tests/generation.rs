use bleshy_commands::{Command, CommandEngine};
use serde_json::json;

#[test]
fn semantic_generation_is_bounded_and_reversible() {
    let mut e = CommandEngine::new("test", Default::default());
    for (intent, budget, ok) in [
        ("clockwork sea serpent", 50000, false),
        ("chair", 15, false),
        ("three seat oak sofa", 50000, true),
    ] {
        let cmd: Command = serde_json::from_value(
            json!({"op":"generate_asset","intent":intent,"max_triangles":budget}),
        )
        .unwrap();
        let r = e.execute(cmd);
        assert_eq!(r.ok, ok, "{:?}", r.error);
        if ok {
            assert!(r.data.unwrap()["part_count"].as_u64().unwrap() > 6);
            assert!(e.execute(Command::Undo).ok);
        }
        assert!(e.scene.objects.is_empty() && e.scene.meshes.is_empty());
    }
}
#[test]
fn no_optimistic_gpu_claims() {
    let models = bleshy_commands::neural_worker::audited_neural_candidates();
    assert!(models.iter().any(|m| m.id.contains("TripoSR")));
    assert!(
        models
            .iter()
            .all(|m| !m.id.contains("TripoSG") || (m.min_vram_gb > 8 && !m.commercial_ok))
    );
}

#[test]
fn transformed_z_up_head_with_custom_role() {
    let mut e = CommandEngine::new("source", Default::default());
    let path = format!("fit-{}.bscene.json", std::process::id());
    for v in [
        json!({"op":"create_primitive","name":"Quartz","spec":{"kind":"cube","size":1.0},"transform":{"translation":[3.,4.,6.],"rotation":[0.,0.,0.,1.],"scale":[1.,1.,2.]}}),
        json!({"op":"save_scene","path":path}),
    ] {
        let r = e.execute(serde_json::from_value(v).unwrap());
        assert!(r.ok, "{:?}", r.error);
    }
    let mut target = CommandEngine::new("target", Default::default());
    let cmd = serde_json::from_value(
        json!({"op":"generate_asset","intent":"person","shoulder_ratio":0.24197,"portrait_path":path,
        "head_fit":{"neck":[3.,4.,5.],"crown":[3.,4.,7.],"forward":[0.,1.,0.],"roles":{"Quartz":"skin"}}}),
    );
    let result = cmd.map(|c| target.execute(c));
    std::fs::remove_file(path).unwrap();
    let r = result.unwrap();
    assert!(r.ok, "{:?}", r.error);
    let obj = target
        .scene
        .objects
        .values()
        .find(|o| o.name.starts_with("Subject/Quartz"))
        .unwrap();
    let mesh = target.scene.meshes[&obj.mesh.unwrap()]
        .editable
        .as_ref()
        .unwrap();
    let y = mesh
        .vertices
        .iter()
        .map(|v| v.position.y)
        .fold(f32::INFINITY, f32::min);
    assert!((y - 1.44).abs() < 0.001);
}
