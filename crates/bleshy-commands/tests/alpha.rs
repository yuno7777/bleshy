use bleshy_commands::CommandEngine;
use serde_json::{Value, json};

fn call(e: &mut CommandEngine, v: Value) -> Value {
    let r = e.execute(serde_json::from_value(v).unwrap());
    assert!(r.ok, "{:?}", r.error);
    r.data.unwrap()
}

#[test]
fn turntable_renders_distinct_quarter_views_without_changing_the_scene() {
    let mut e = CommandEngine::new("cinema", Default::default());
    call(
        &mut e,
        json!({"op":"generate","intent":"mint camera","preset":"cinematic"}),
    );
    let before = serde_json::to_vec(&e.scene).unwrap();
    let dir = std::env::temp_dir().join(format!("orbit-{}", e.scene.id));
    let cmd = json!({"op":"render_turntable","output_dir":dir,"frames":4,"width":192,
        "height":108,"view":"front","backend":"cpu_only","transparent_bg":true});
    let report = call(&mut e, cmd.clone());
    assert_eq!(report["frames"], 4);
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(dir.join("sequence.json")).unwrap()).unwrap();
    assert_eq!(manifest["step_degrees"], 90.);
    let mut images = Vec::new();
    for n in 1..=4 {
        let img = image::open(dir.join(format!("frame_{n:04}.png")))
            .unwrap()
            .into_rgba8();
        assert_eq!(img.dimensions(), (192, 108));
        assert!(img.pixels().any(|p| p[3] > 0));
        assert!(
            img.enumerate_pixels()
                .all(|(x, y, p)| (x > 0 && y > 0 && x < 191 && y < 107) || p[3] == 0)
        );
        assert!(!images.contains(&img), "duplicate view at frame {n}");
        images.push(img);
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 5);
    std::fs::write(dir.join("frame_0001.png"), "keep").unwrap();
    assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
    assert_eq!(std::fs::read(dir.join("frame_0001.png")).unwrap(), b"keep");
    assert_eq!(serde_json::to_vec(&e.scene).unwrap(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn turntable_honors_hidden_groups_and_charges_instances_against_the_frame_budget() {
    let mut e = CommandEngine::new("visibility", Default::default());
    let root = call(&mut e, json!({"op":"generate","intent":"teal radio"}))["root_id"].clone();
    let id = serde_json::from_value(root).unwrap();
    let dir = std::env::temp_dir().join(format!("orbit-{}", e.scene.id));
    let cmd: bleshy_commands::Command = serde_json::from_value(
        json!({"op":"render_turntable","output_dir":dir,"frames":4,"width":96,"backend":"cpu_only"})
    ).unwrap();
    e.scene.objects.get_mut(&id).unwrap().visible = false;
    assert!(
        !e.execute(cmd.clone()).ok,
        "hidden descendants must not appear"
    );
    assert!(!dir.exists());
    e.scene.objects.get_mut(&id).unwrap().visible = true;
    let mut total = 0;
    for obj in e.scene.objects.values_mut() {
        if let Some(mid) = obj.mesh {
            total += e.scene.meshes[&mid].render.triangle_count();
            obj.instances = vec![bleshy_math::Transform::IDENTITY; 2];
        }
    }
    // Both CPU and GPU draw each entry in `instances` (2 copies total); a budget of
    // `2 * total - 1` must therefore reject the shot before writing any frame.
    e.budgets.max_triangles = 2 * total - 1;
    let response = e.execute(cmd);
    if response.ok {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    assert_eq!(
        response.error.unwrap().code,
        bleshy_core::ErrorCode::BudgetExceeded
    );
    assert!(!dir.exists());
}

#[test]
fn turntable_refuses_empty_scenes_bad_orbits_and_excessive_work_before_writing() {
    let mut e = CommandEngine::new("cinema", Default::default());
    let dir = std::env::temp_dir().join(format!("orbit-{}", e.scene.id));
    let cmd = json!({"op":"render_turntable","output_dir":dir,"frames":4,"width":96,"backend":"cpu_only"});
    assert!(!e.execute(serde_json::from_value(cmd.clone()).unwrap()).ok);
    call(&mut e, json!({"op":"generate","intent":"radio"}));
    for edits in [
        json!({"frames":0}),
        json!({"frames":121}),
        json!({"view":"top"}),
        json!({"width":0}),
        json!({"width":4096}),
        json!({"height":0}),
        json!({"frames":120,"width":2048,"height":2048}),
    ] {
        let mut bad = cmd.clone();
        bad.as_object_mut()
            .unwrap()
            .extend(edits.as_object().unwrap().clone());
        assert!(
            !e.execute(serde_json::from_value(bad).unwrap()).ok,
            "{edits}"
        );
        assert!(!dir.exists());
    }
    e.budgets.max_texture_dimension = 64;
    assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
    assert!(!dir.exists());
}

#[test]
fn mcp_lod_options_are_validated_before_writing_and_recover_in_session() {
    use bleshy_commands::mcp::{McpSession, handle_mcp_request};
    let mut session = McpSession::new(Default::default());
    let root = call(
        &mut session.engine,
        json!({"op":"generate","intent":"oak chair"}),
    );
    let dir = std::env::temp_dir().join(format!("lod-mcp-{}", session.engine.scene.id));
    let mut export = |mut options: Value| {
        options["path"] = json!(dir);
        options["object_id"] = root["root_id"].clone();
        handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":"bleshy_export","arguments":options}
            }),
        )
        .unwrap()["result"]
            .clone()
    };
    for invalid in [
        json!({"godot_lods":"true"}),
        json!({"distances":[2,8]}),
        json!({"godot_lods":true,"distances":[4]}),
        json!({"godot_lods":true,"distances":[8,2]}),
    ] {
        assert_eq!(export(invalid)["isError"], true);
        assert!(!dir.exists());
    }
    let result =
        export(json!({"godot_lods":true,"distances":[2,8],"godot_collision":"part_boxes"}));
    assert_eq!(result["isError"], false);
    let data: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(data["data"]["levels"][0]["end"], 2.0);
    assert_eq!(data["data"]["collision"], "part_boxes");
    assert!(dir.join("prop.tscn").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn godot_lods_scope_each_level_and_leave_the_scene_editable() {
    let mut e = CommandEngine::new("lod", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"oak chair","preset":"indie_game"}),
    );
    call(
        &mut e,
        json!({"op":"generate","name":"Other","intent":"oak bookshelf","preset":"product"}),
    );
    let before = serde_json::to_value(&e.scene).unwrap();
    let dir = std::env::temp_dir().join(format!("lod-{}", e.scene.id));
    let cmd = json!({"op":"export_godot_lods","object_id":root["root_id"],"output_dir":dir});
    let result = call(&mut e, cmd.clone());
    assert_eq!(result["visual_nodes"], root["part_count"]);
    assert_eq!(result["collision"], "box");
    let levels = result["levels"].as_array().unwrap();
    assert!(levels.len() > 1);
    let repeat = dir.join("repeat");
    let mut again = cmd.clone();
    again["output_dir"] = json!(repeat);
    call(&mut e, again);
    for level in levels {
        let name = level["file"].as_str().unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap();
        assert!(
            bytes == std::fs::read(repeat.join(name)).unwrap(),
            "non-repeatable {name}"
        );
        let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&bytes[20..20 + size]).unwrap();
        assert!(doc.get("images").is_none());
        assert_eq!(
            doc["nodes"].as_array().unwrap().len() as u64,
            root["part_count"].as_u64().unwrap()
        );
    }
    assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
    assert_eq!(serde_json::to_value(&e.scene).unwrap(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn godot_prop_export_is_scoped_and_preserves_the_source_and_destination_on_error() {
    let mut e = CommandEngine::new("props", Default::default());
    let root = call(
        &mut e,
        json!({"op":"generate","intent":"teal radio","preset":"indie_game"}),
    );
    call(
        &mut e,
        json!({"op":"generate","name":"Other","intent":"oak bookshelf","preset":"product"}),
    );
    assert!(!e.scene.textures.is_empty());
    let path = std::env::temp_dir().join(format!("{}.glb", e.scene.id));
    let before = serde_json::to_value(&e.scene).unwrap();
    let mut cmd = json!({"op":"export_godot_prop","path":path,"object_id":root["root_id"]});
    let result = call(&mut e, cmd.clone());
    assert_eq!(result["visual_nodes"], root["part_count"]);
    assert_eq!(result["collision_triangles"], 12);
    let bytes = std::fs::read(&path).unwrap();
    let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&bytes[20..20 + size]).unwrap();
    assert!(doc.get("images").is_none());
    assert!(doc["materials"].as_array().unwrap().len() < e.scene.materials.definitions.len());
    assert!(!doc.to_string().contains("Other"));
    assert!(
        doc["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["name"] == "Collision-convcolonly")
    );
    assert_eq!(serde_json::to_value(&e.scene).unwrap(), before);
    cmd["collision"] = json!("invalid");
    assert!(serde_json::from_value::<bleshy_commands::Command>(cmd.clone()).is_err());
    cmd["collision"] = json!("part_boxes");
    cmd["object_id"] = json!(bleshy_core::ObjectId::new());
    assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(path).unwrap();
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
