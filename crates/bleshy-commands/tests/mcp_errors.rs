use bleshy_commands::mcp::{McpSession, handle_mcp_request};
use serde_json::{Value, json};

fn call(s: &mut McpSession, name: &str, args: Value, failed: bool) -> Value {
    let request = json!({"jsonrpc":"2.0","id":42,"method":"tools/call",
        "params":{"name":name,"arguments":args}});
    let response = handle_mcp_request(s, &request).unwrap();
    assert_eq!(response["id"], 42);
    assert!(response.get("error").is_none());
    let result = &response["result"];
    assert_eq!(result["isError"], failed, "{result}");
    let body: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["ok"], !failed);
    body
}

#[test]
fn failed_transaction_preserves_recovery_guidance_and_session() {
    let mut s = McpSession::new(Default::default());
    let tool = "bleshy_transaction";
    call(
        &mut s,
        tool,
        json!({"action":"begin","label":"edit"}),
        false,
    );
    let failure = call(&mut s, tool, json!({"action":"undo"}), true);
    assert_eq!(failure["error"]["code"], "TRANSACTION_ERROR");
    assert!(
        failure["error"]["remediation"]
            .as_str()
            .unwrap()
            .contains("roll back")
    );
    call(&mut s, tool, json!({"action":"rollback"}), false);
}

#[test]
fn partial_batch_identifies_the_failed_step_and_unexecuted_tail() {
    let mut s = McpSession::new(Default::default());
    let cube = json!({"op":"create_primitive","name":"A","spec":{"kind":"cube","size":1.0}});
    let failed = call(
        &mut s,
        "bleshy_exec",
        json!({"commands":[cube,{"op":"commit_transaction"},cube]}),
        true,
    );
    assert_eq!(failed["failed_index"], 1);
    assert_eq!(failed["skipped"], 1);
    assert_eq!(failed["results"].as_array().unwrap().len(), 2);
    assert_eq!(failed["error"], failed["results"][1]["error"]);
    assert_eq!(failed["error"]["code"], "TRANSACTION_ERROR");
    assert_eq!(s.engine.scene.objects.len(), 1);
    let retry = call(
        &mut s,
        "bleshy_exec",
        json!({"commands":[{"op":"undo"}]}),
        false,
    );
    assert!(retry.get("failed_index").is_none());
    assert!(s.engine.scene.objects.is_empty());
}

#[test]
fn empty_success_and_first_failure_have_unambiguous_counts() {
    let mut s = McpSession::new(Default::default());
    let empty = call(&mut s, "bleshy_exec", json!({"commands":[]}), false);
    assert_eq!(empty, json!({"ok":true,"results":[]}));
    let first = call(
        &mut s,
        "bleshy_exec",
        json!({"commands":[{"op":"undo"}]}),
        true,
    );
    assert_eq!(first["failed_index"], 0);
    assert_eq!(first["skipped"], 0);
    let invalid = call(&mut s, "bleshy_exec", json!({"commands":{}}), true);
    assert!(invalid["error"].as_str().unwrap().contains("array"));
}

#[test]
fn malformed_batch_reports_index_and_executes_nothing() {
    let mut s = McpSession::new(Default::default());
    let failed = call(
        &mut s,
        "bleshy_exec",
        json!({"commands":[
            {"op":"create_scene","name":"should not run"},{"op":"transform_object"}
        ]}),
        true,
    );
    assert!(failed["error"].as_str().unwrap().contains("commands[1]"));
    assert_eq!(s.engine.scene.name, "mcp_workspace");
    let failed = call(
        &mut s,
        "bleshy_exec",
        json!({"command":{"op":"undo"}}),
        true,
    );
    assert_eq!(failed["error"]["code"], "TRANSACTION_ERROR");
    call(
        &mut s,
        "bleshy_exec",
        json!({"command":{"op":"inspect_scene"}}),
        false,
    );
}
