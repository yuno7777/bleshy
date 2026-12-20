use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn real_subprocess_stdio_mcp_framing_malformed_recovery_workflows_and_eof() {
    let exe = env!("CARGO_BIN_EXE_bleshy");
    let mut child = Command::new(exe)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn bleshy mcp subprocess");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let mut send_recv = |msg: &str| -> Value {
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).expect("valid JSON-RPC response line")
    };

    // 1. Initialize
    let init =
        send_recv(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string());
    assert_eq!(init["result"]["serverInfo"]["name"], "bleshy-mcp");

    // 2. Malformed JSON must return JSON-RPC -32700 parse error without crashing server
    let bad = send_recv("{not valid json!!!");
    assert_eq!(bad["error"]["code"], -32700);

    // 3. Execute parameterized pipe DSL + repair stage
    let dsl_resp = send_recv(
        &json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{
                "name":"bleshy_exec",
                "arguments":{
                    "dsl":"scene \"subproc_test\"\nparam w = 1.6\nbox $w 0.5 0.8 as base | repair | material brushed_steel"
                }
            }
        })
        .to_string(),
    );
    assert_eq!(dsl_resp["result"]["isError"], false);
    let analysis = send_recv(&json!({
        "jsonrpc":"2.0","id":10,"method":"tools/call",
        "params":{"name":"bleshy_exec","arguments":{"command":{"op":"analyze_asset","name":"base"}}}
    }).to_string());
    let payload: Value =
        serde_json::from_str(analysis["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(payload["data"]["components"], 1);
    assert_eq!(payload["data"]["boundary_edges"], 0);
    assert_eq!(payload["data"]["blockout"]["spec"]["height"], 0.5);
    let blockout = send_recv(
        &json!({
            "jsonrpc":"2.0","id":11,"method":"tools/call",
            "params":{"name":"bleshy_exec","arguments":{"command":payload["data"]["blockout"]}}
        })
        .to_string(),
    );
    let generated: Value =
        serde_json::from_str(blockout["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(generated["ok"], true);

    // 4. Revision-keyed delta inspection
    let delta_resp = send_recv(
        &json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"bleshy_inspect","arguments":{"mode":"delta"}}
        })
        .to_string(),
    );
    assert_eq!(delta_resp["result"]["isError"], false);

    // 5. Editable workflow CRUD: create -> list -> run
    let create_wf = send_recv(
        &json!({
            "jsonrpc":"2.0","id":4,"method":"tools/call",
            "params":{
                "name":"bleshy_workflow",
                "arguments":{
                    "action":"create",
                    "workflow":{
                        "id":"quick_orb",
                        "nodes":[{"id":"n1","action":{"kind":"dsl","source":"sphere 0.3 as orb | move 0 0.6 0"}}]
                    }
                }
            }
        })
        .to_string(),
    );
    assert_eq!(create_wf["result"]["isError"], false);

    let run_wf = send_recv(
        &json!({
            "jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{"name":"bleshy_workflow","arguments":{"action":"run","workflow_id":"quick_orb"}}
        })
        .to_string(),
    );
    assert_eq!(run_wf["result"]["isError"], false);

    for (id, arguments) in [
        (
            21,
            json!({"command":{"op":"create_character","name":"Scout","outfit":{"belt":true,"hem":0.23,"stride":0.25}}}),
        ),
        (22, json!({"dsl":"character Guide hoodie"})),
    ] {
        let reply=send_recv(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"bleshy_exec","arguments":arguments}}).to_string());
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    let query = send_recv(&json!({"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"bleshy_exec","arguments":{"command":{"op":"analyze_asset","name":"Guide/folded_hood"}}}}).to_string());
    let result: Value =
        serde_json::from_str(query["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(result["data"]["triangles"].as_u64().unwrap() > 100);

    // 5b. Surface-contact constraints via DSL + MCP inspect mode="contacts" + replace_component
    let contacts_dsl = send_recv(&json!({
        "jsonrpc":"2.0","id":24,"method":"tools/call",
        "params":{"name":"bleshy_exec","arguments":{"dsl":"scene \"contacts_subproc\"\nbox 2.0 0.2 2.0 as floor | move 0 -0.1 0\nbox 2.0 2.0 0.2 as wall | move 0 1.0 -1.0\nbox 1.0 0.7 0.5 as table | move 0 1.4 0 | rests_on floor | flush_to wall front\nbox 0.3 0.3 0.3 as prop | move 0 2.2 0 | rests_on table"}}
    }).to_string());
    assert_eq!(contacts_dsl["result"]["isError"], false, "{contacts_dsl}");
    let contacts_inspect = send_recv(
        &json!({
            "jsonrpc":"2.0","id":25,"method":"tools/call",
            "params":{"name":"bleshy_inspect","arguments":{"mode":"contacts"}}
        })
        .to_string(),
    );
    assert_eq!(
        contacts_inspect["result"]["isError"], false,
        "{contacts_inspect}"
    );
    let contacts_body: Value = serde_json::from_str(
        contacts_inspect["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(contacts_body["data"]["converged"], true);
    assert_eq!(
        contacts_body["data"]["statuses"].as_array().unwrap().len(),
        3
    );

    // 5c. Standardized multi-view validation via MCP inspect mode="multiview"
    let mv_inspect = send_recv(
        &json!({
            "jsonrpc":"2.0","id":26,"method":"tools/call",
            "params":{"name":"bleshy_inspect","arguments":{"mode":"multiview","resolution":96,"backend":"cpu"}}
        })
        .to_string(),
    );
    assert_eq!(mv_inspect["result"]["isError"], false, "{mv_inspect}");
    let mv_body: Value =
        serde_json::from_str(mv_inspect["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mv_body["data"]["views"].as_array().unwrap().len(), 6);
    assert_eq!(mv_body["data"]["backend"], "cpu_tile_raster");

    // 6. Close stdin -> server must exit cleanly with status 0
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "bleshy mcp must exit 0 on clean stdin EOF"
    );
}
