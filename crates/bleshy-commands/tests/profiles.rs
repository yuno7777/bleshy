use bleshy_commands::CommandEngine;
use serde_json::{Value, json};
fn run(e: &mut CommandEngine, v: Value) -> Value {
    let r = e.execute(serde_json::from_value(v).unwrap());
    assert!(r.ok, "{:?}", r.error);
    r.data.unwrap()
}

#[test]
fn generated_textures_fit_the_byte_budget_or_fail_without_partial_edits() {
    let mut e = CommandEngine::new("detail", Default::default());
    let cmd = json!({"op":"generate","intent":"oak chair","quality":"studio"});
    e.budgets.max_texture_bytes = 4 * 128 * 128;
    run(&mut e, cmd.clone());
    assert_eq!(e.scene.textures.values().next().unwrap().width, 128);
    let before = serde_json::to_value(&e.scene).unwrap();
    e.budgets.max_texture_bytes = 4 * 32 * 32 - 1;
    assert!(!e.execute(serde_json::from_value(cmd).unwrap()).ok);
    assert_eq!(serde_json::to_value(&e.scene).unwrap(), before);
}

#[test]
fn generated_material_detail_respects_quality_style_and_limits() {
    for (quality, style, optimization, ceiling, side) in [
        ("standard", "natural", "balanced", 4096, 128),
        ("high", "natural", "balanced", 4096, 256),
        ("studio", "natural", "balanced", 4096, 512),
        ("studio", "natural", "balanced", 128, 128),
        ("studio", "natural", "memory", 4096, 64),
        ("lightweight", "natural", "balanced", 4096, 32),
        ("draft", "natural", "balanced", 4096, 0),
        ("studio", "indie", "balanced", 4096, 0),
        ("studio", "retro", "balanced", 4096, 0),
    ] {
        let mut e = CommandEngine::new("detail", Default::default());
        e.budgets.max_texture_dimension = ceiling;
        run(
            &mut e,
            json!({"op":"generate", "intent":"oak chair", "quality":quality,
            "style":style, "optimization":optimization, "seed":42}),
        );
        let textures = &e.scene.textures;
        if side == 0 {
            assert!(textures.is_empty(), "{style} {quality}");
        } else {
            assert_eq!(textures.len(), 1, "parts should share one grain texture");
            let texture = textures.values().next().unwrap();
            assert_eq!(
                (texture.width, texture.height),
                (side, side),
                "{quality} {optimization}"
            );
        }
    }
}

#[test]
fn creative_presets_are_discoverable_and_respect_explicit_settings() {
    let mut e = CommandEngine::new("looks", Default::default());
    let profiles = run(&mut e, json!({"op":"generation_profiles","detailed":true}));
    let presets = profiles["presets"].as_array().unwrap();
    assert!(presets.iter().any(|p| p["preset"] == "indie_game"));
    for p in presets {
        let mut engine = CommandEngine::new("check", Default::default());
        let out = run(
            &mut engine,
            json!({"op":"generate","intent":"mint camera","preset":p["preset"]}),
        );
        for field in ["style", "purpose", "optimization"] {
            assert_eq!(out[field], p[field]);
        }
        assert_eq!(out["quality"], "standard");
    }
    let out = run(
        &mut e,
        json!({"op":"generate","intent":"mint camera","preset":"indie_game",
        "style":"realistic","quality":"draft","optimization":"memory"}),
    );
    assert_eq!(out["style"], "realistic");
    assert_eq!(out["quality"], "draft");
    assert_eq!(out["purpose"], "game");
    assert_eq!(out["optimization"], "memory");
    let recipe = run(
        &mut e,
        json!({"op":"export_recipe","object_id":out["root_id"]}),
    );
    assert_eq!(recipe["request"]["style"], "realistic");
    assert_eq!(recipe["request"]["purpose"], "game");
    let replay = run(
        &mut CommandEngine::new("replay", Default::default()),
        json!({"op":"generate_variants","version":1,"source":"preset test",
               "count":1,"request":recipe["request"]}),
    );
    assert_eq!(replay["total_triangles"], out["total_triangles"]);
    assert!(
        serde_json::from_value::<bleshy_commands::Command>(
            json!({"op":"generate","intent":"camera","preset":"unknown"})
        )
        .is_err()
    );
    let n = e.scene.objects.len();
    let result = e.execute(
        serde_json::from_value(json!({"op":"generate","intent":"radio",
        "name":"second","preset":"retro_game","max_triangles":1}))
        .unwrap(),
    );
    assert!(!result.ok);
    assert_eq!(e.scene.objects.len(), n);
}

#[test]
fn retro_palette_does_not_turn_a_monitor_into_a_television() {
    let has_part = |intent: &str, part: &str| {
        let mut e = CommandEngine::new("retro", Default::default());
        run(
            &mut e,
            json!({"op":"generate","intent":intent,"preset":"retro_game"}),
        );
        e.scene.objects.values().any(|o| o.name.contains(part))
    };
    assert!(has_part("flat computer monitor", "/neck_"));
    assert!(!has_part("flat computer monitor", "/antenna_"));
    assert!(has_part("retro television", "/antenna_"));
}

#[test]
fn world_scatter_repeats_by_seed_and_respects_density() {
    let layout = |seed: u32, density: u8| {
        let mut e = CommandEngine::new("world", Default::default());
        run(
            &mut e,
            json!({"op":"generate","intent":"forest campsite beside a river",
                   "preset":"world_kit","seed":seed,"density":density}),
        );
        e.scene
            .objects
            .values()
            .filter(|o| o.name.contains("/pine-") && o.mesh.is_none())
            .map(|o| (o.name.clone(), o.local_transform))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let original = layout(42, 2);
    assert!(!original.is_empty());
    assert_eq!(original, layout(42, 2));
    assert_ne!(original, layout(u32::MAX, 2));
    assert!(original.len() > layout(42, 1).len());
}

#[test]
fn adding_a_preset_prop_keeps_existing_scene_lights() {
    let mut e = CommandEngine::new("lights", Default::default());
    run(
        &mut e,
        json!({"op":"generate","intent":"radio","preset":"cinematic"}),
    );
    let lights = json!(e.scene.lights);
    assert!(!e.scene.lights.is_empty());
    run(
        &mut e,
        json!({"op":"generate","name":"camera","intent":"camera","preset":"indie_game"}),
    );
    assert_eq!(json!(e.scene.lights), lights);
}

#[test]
fn looks_change_materials_and_construction_without_changing_quality() {
    let build = |style: &str| {
        let mut e = CommandEngine::new("art", Default::default());
        let out = run(
            &mut e,
            json!({"op":"generate","intent":"teal radio","style":style,"quality":"high"}),
        );
        assert_eq!(out["quality"], "high");
        let toon = e
            .scene
            .objects
            .values()
            .flat_map(|o| o.material_overrides.values())
            .any(|&id| {
                e.scene.materials.resolve(id).unwrap().shading_model
                    == bleshy_material::ShadingModel::Toon
            });
        (
            out["total_triangles"].as_u64().unwrap(),
            toon,
            e.scene.textures.len(),
        )
    };
    let natural = build("natural");
    let indie = build("indie");
    let retro = build("retro");
    let realistic = build("realistic");
    assert!(indie.1 && !natural.1);
    assert!(retro.0 < natural.0);
    assert!(realistic.2 > natural.2);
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
