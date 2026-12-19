use bleshy_commands::mcp::{McpSession, handle_mcp_request, mcp_tool_definitions};
use serde_json::{Value, json};

fn tool(s: &mut McpSession, name: &str, args: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":name,"arguments":args}});
    let response = handle_mcp_request(s, &request).unwrap();
    serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn exec(s: &mut McpSession, cmd: Value) -> Value {
    let r = tool(s, "bleshy_exec", json!({"command":cmd}));
    assert_eq!(r["ok"], true, "{r}");
    r["data"].clone()
}

fn changes(s: &mut McpSession) -> Value {
    tool(s, "bleshy_inspect", json!({"mode":"changes"}))
}

#[test]
fn changes_identify_lock_edits_and_checkpoint_restoration() {
    let mut s = McpSession::new(Default::default());
    let root = exec(&mut s, json!({"op":"generate","intent":"chair"}))["root_id"].clone();
    tool(&mut s, "bleshy_inspect", json!({"mode":"scene"}));
    let cp = exec(&mut s, json!({"op":"create_checkpoint","label":"before"}));
    exec(
        &mut s,
        json!({"op":"edit_region","action":"lock","object_id":root}),
    );
    let result = changes(&mut s);
    assert_eq!(
        result["modified"],
        json!([{"id":root,"fields":["locked"]}]),
        "{result}"
    );
    assert_eq!(changes(&mut s)["total"], 0);
    exec(
        &mut s,
        json!({"op":"restore_checkpoint","checkpoint_id":cp["checkpoint_id"]}),
    );
    assert_eq!(changes(&mut s)["modified"], result["modified"]);
    let legacy = tool(&mut s, "bleshy_inspect", json!({"mode":"delta"}));
    assert_eq!(legacy["delta"]["modified_objects"], json!([]));
}

#[test]
fn reports_net_edits_only_and_invalid_inspection_keeps_baseline() {
    let mut s = McpSession::new(Default::default());
    let root = exec(&mut s, json!({"op":"generate","intent":"chair"}))["root_id"].clone();
    changes(&mut s);
    let lock = json!({"op":"edit_region","object_id":root,"action":"lock"});
    exec(
        &mut s,
        json!({"op":"begin_transaction","label":"temporary"}),
    );
    exec(&mut s, lock.clone());
    exec(&mut s, json!({"op":"rollback_transaction"}));
    assert_eq!(changes(&mut s)["total"], 0);
    let transform = json!({"translation":[1,2,3],"rotation":[0,0,0,1],"scale":[1,1,1]});
    let move_root = json!({"op":"transform_object","object_id":root,"transform":transform});
    exec(&mut s, move_root.clone());
    exec(&mut s, lock);
    assert_eq!(
        tool(&mut s, "bleshy_inspect", json!({"mode":"unknown"}))["ok"],
        false
    );
    let diff = changes(&mut s);
    assert_eq!(diff["total"], 1);
    assert_eq!(
        diff["modified"],
        json!([{"id":root,"fields":["transform","locked"]}])
    );
    assert_eq!(diff["truncated"], false);
    assert_eq!(
        tool(&mut s, "bleshy_exec", json!({"command":move_root}))["ok"],
        false
    );
    assert_eq!(changes(&mut s)["total"], 0);
}

#[test]
fn changes_are_discoverable_and_bounded() {
    let tools = mcp_tool_definitions();
    let inspect = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "bleshy_inspect")
        .unwrap();
    let modes = inspect["inputSchema"]["properties"]["mode"]["enum"]
        .as_array()
        .unwrap();
    for mode in ["delta", "changes"] {
        assert!(modes.contains(&json!(mode)));
    }
    let mut s = McpSession::new(Default::default());
    exec(&mut s, json!({"op":"generate","intent":"bedroom"}));
    let count = s.engine.scene.objects.len();
    let result = changes(&mut s);
    assert_eq!(result["counts"]["added"], count);
    assert_eq!(result["added"].as_array().unwrap().len(), 16);
    assert_eq!(result["truncated"], true);
    exec(&mut s, json!({"op":"undo"}));
    let undo = changes(&mut s);
    assert_eq!(undo["counts"]["removed"], count);
    assert_eq!(undo["removed"], result["added"]);
}
