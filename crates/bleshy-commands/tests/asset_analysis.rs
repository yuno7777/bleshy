use bleshy_commands::CommandEngine;
use serde_json::json;

#[test]
fn compressed_gltf_rejected_before_buffer_access() {
    let payload = br#"{"asset":{"version":"2.0"},"extensionsUsed":["EXT_meshopt_compression"]}"#;
    let error = bleshy_io::import_gltf_from_bytes(payload, None, "compressed", &Default::default())
        .unwrap_err();
    assert!(error.to_string().contains("EXT_meshopt_compression"));
}

#[test]
fn imported_obj_has_local_metrics_and_unknown_uv_density() {
    let mut engine = CommandEngine::new("test", Default::default());
    let file = format!("analysis-{}.obj", std::process::id());
    std::fs::write(&file, "v -1 0 0\nv 1 0 0\nv 0 2 0\nf 1 2 3\n").unwrap();
    let import =
        engine.execute(serde_json::from_value(json!({"op":"import_asset","path":file})).unwrap());
    std::fs::remove_file(file).unwrap();
    let query = json!({"op":"analyze_asset","object_id":import.data.unwrap()["object_id"],"landmarks":[{"name":"tip","position":[0,2,0],"confidence":0.9}]});
    let response = engine.execute(serde_json::from_value(query.clone()).unwrap());
    let data = response.data.unwrap();
    assert_eq!(data["boundary_edges"], 3);
    assert_eq!(data["components"], 1);
    assert_eq!(data["surface_area"], 2.0);
    assert_eq!(data["landmarks"][0]["name"], "tip");
    assert!(data["uv_density"].is_null());
    let mut invalid = query;
    invalid["landmarks"][0]["confidence"] = json!(2.0);
    assert!(!engine.execute(serde_json::from_value(invalid).unwrap()).ok);
}
