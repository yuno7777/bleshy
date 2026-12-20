//! One ephemeral Codex turn over child stdio. Only a successful turn commits text.
use super::{Result, Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::Child,
    sync::{Arc, Mutex, mpsc},
};

const LIMIT: usize = 32_768;
pub(super) struct Stream {
    preview: Arc<Mutex<String>>,
    result: mpsc::Receiver<std::result::Result<String, String>>,
}

impl Stream {
    pub fn start(child: &mut Child, prompt: Vec<u8>, model: String) -> Result<Self> {
        let mut input = child.stdin.take().ok_or("No Codex input")?;
        let output = child.stdout.take().ok_or("No Codex output")?;
        let preview = Arc::new(Mutex::new(String::new()));
        let shared = preview.clone();
        let (tx, result) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let mut reader = BufReader::new(output.take(16 << 20));
            let answer = turn(&mut reader, &mut input, &prompt, &model, |s| {
                if let Ok(mut text) = shared.lock() {
                    text.clear();
                    text.push_str(s);
                }
            });
            let _ = tx.send(answer.map_err(|e| e.to_string()));
        })?;
        Ok(Self { preview, result })
    }
    pub fn partial(&self) -> String {
        self.preview.lock().map(|s| s.clone()).unwrap_or_default()
    }
    pub fn poll(&self) -> Result<Option<String>> {
        match self.result.try_recv() {
            Ok(Ok(text)) => Ok(Some(text)),
            Ok(Err(e)) => Err(e.into()),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(_) => Err("Codex disconnected. Try again.".into()),
        }
    }
}
fn send(w: &mut impl Write, msg: Value) -> Result<()> {
    writeln!(w, "{msg}")?;
    w.flush()?;
    Ok(())
}
fn next(r: &mut impl BufRead) -> Result<Value> {
    let mut line = Vec::new();
    r.take(2 << 20).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err("Codex disconnected or exceeded the event limit.".into());
    }
    let event: Value = serde_json::from_slice(&line)?;
    if event.get("error").is_some() || (event.get("method").is_some() && event.get("id").is_some())
    {
        return Err("Codex rejected the turn or requested an unsupported action. Check sign-in, model and usage limits.".into());
    }
    Ok(event)
}
fn call(
    r: &mut impl BufRead,
    w: &mut impl Write,
    id: u32,
    method: &str,
    params: Value,
) -> Result<Value> {
    send(w, json!({"id":id,"method":method,"params":params}))?;
    loop {
        let mut event = next(r)?;
        if event["id"] == id {
            return Ok(event["result"].take());
        }
    }
}
fn turn(
    r: &mut impl BufRead,
    w: &mut impl Write,
    prompt: &[u8],
    model: &str,
    mut preview: impl FnMut(&str),
) -> Result<String> {
    call(
        r,
        w,
        1,
        "initialize",
        json!({"clientInfo":{"name":"bleshy","version":env!("CARGO_PKG_VERSION")}}),
    )?;
    send(w, json!({"method":"initialized"}))?;
    let account = call(r, w, 2, "account/read", json!({}))?;
    if account["account"]["type"] != "chatgpt" {
        return Err("Sign in with ChatGPT using codex login first.".into());
    }
    let settings = call(r, w, 3, "config/read", json!({}))?;
    if !settings["config"].is_object() {
        return Err("Could not check Codex configuration.".into());
    }
    let mut servers = settings["config"]["mcp_servers"].clone();
    if servers.is_null() {
        servers = json!({});
    }
    for entry in servers
        .as_object_mut()
        .ok_or("Invalid Codex configuration")?
        .values_mut()
    {
        *entry = json!({"enabled":false});
    }
    let params = json!({
        "ephemeral": true,
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "modelProvider": "openai",
        "model": (!model.is_empty()).then_some(model),
        "baseInstructions": crate::chat::INSTRUCTIONS,
        "config": {
            "mcp_servers": servers,
            "web_search": "disabled",
            "features.apps": false,
            "features.shell_tool": false,
            "features.hooks": false,
            "features.multi_agent": false,
            "features.multi_agent_v2": false,
            "features.plugins": false,
            "features.code_mode": false,
        }
    });
    let thread = call(r, w, 4, "thread/start", params)?;
    let tid = thread["thread"]["id"]
        .as_str()
        .ok_or("Missing Codex thread")?;
    let started = call(
        r,
        w,
        5,
        "turn/start",
        json!({"threadId":tid,"input":[{"type":"text","text":std::str::from_utf8(prompt)?}]}),
    )?;
    let id = started["turn"]["id"].as_str().ok_or("Missing Codex turn")?;
    let mut text = String::new();
    let mut item = String::new();
    let mut answer = None;
    loop {
        let event = next(r)?;
        let p = &event["params"];
        if p["threadId"] != tid {
            continue;
        }
        match event["method"].as_str() {
            Some("item/agentMessage/delta") if p["turnId"] == id => {
                let key = p["itemId"].as_str().ok_or("Missing Codex message")?;
                if item != key {
                    item = key.to_owned();
                    text.clear();
                    answer = None;
                }
                text.push_str(p["delta"].as_str().ok_or("Invalid message fragment")?);
                if text.len() > LIMIT {
                    return Err("Oversized Codex response.".into());
                }
                // Material proposals must be validated as a whole before display.
                if !text.trim_start().starts_with(['{', '`']) {
                    preview(&text);
                }
            }
            Some("item/completed") if p["turnId"] == id && p["item"]["type"] == "agentMessage" => {
                let final_text = p["item"]["text"].as_str().ok_or("Missing final message")?;
                if final_text.len() > LIMIT {
                    return Err("Oversized Codex response.".into());
                }
                answer = Some(final_text.to_owned());
            }
            Some("turn/completed") if p["turn"]["id"] == id => {
                if p["turn"]["status"] != "completed" {
                    return Err(
                        "Codex stopped before finishing. Check connection and usage limits.".into(),
                    );
                }
                return answer.ok_or_else(|| "Codex returned no final message.".into());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> String {
        [
            json!({"id":1,"result":{}}),
            json!({"id":2,"result":{"account":{"type":"chatgpt"}}}),
            json!({"id":3,"result":{"config":{"mcp_servers":{"local":{"command":"never-run"}}}}}),
            json!({"id":4,"result":{"thread":{"id":"t"}}}),
            json!({"id":5,"result":{"turn":{"id":"x"}}}),
        ]
        .into_iter()
        .map(|v| format!("{v}\n"))
        .collect()
    }

    fn delta(s: &str) -> String {
        let event = json!({"method":"item/agentMessage/delta","params":{"threadId":"t","turnId":"x","itemId":"a","delta":s}});
        format!("{event}\n")
    }

    fn end(status: &str) -> String {
        let item = json!({"method":"item/completed","params":{"threadId":"t","turnId":"x","item":{"type":"agentMessage","text":"final"}}});
        let done = json!({"method":"turn/completed","params":{"threadId":"t","turn":{"id":"x","status":status}}});
        format!("{item}\n{done}\n")
    }

    #[test]
    fn isolated_preview_and_authoritative_completion() {
        let events = setup()
            + &delta("other").replace("\"x\"", "\"old\"")
            + &delta("Hello ")
            + &delta("\u{2605}")
            + &end("completed");
        let mut output = vec![];
        let mut seen = vec![];
        let text = turn(
            &mut events.as_bytes(),
            &mut output,
            b"question",
            "test-model",
            |s| seen.push(s.to_owned()),
        )
        .unwrap();
        assert_eq!(seen, ["Hello ", "Hello \u{2605}"]);
        assert_eq!(text, "final");
        let requests = String::from_utf8(output).unwrap();
        assert!(!requests.contains("never-run"));
        let params =
            serde_json::from_str::<Value>(requests.lines().nth(4).unwrap()).unwrap()["params"]
                .clone();
        assert_eq!(params["config"]["mcp_servers"]["local"]["enabled"], false);
        assert_eq!(params["approvalPolicy"], "never");
        assert_eq!(params["sandbox"], "read-only");
        assert_eq!(params["ephemeral"], true);
    }

    #[test]
    fn refused_or_incomplete_streams_never_commit() {
        for tail in [
            String::new(),
            end("interrupted"),
            end("failed"),
            delta(&"x".repeat(LIMIT + 1)),
            "bad json\n".into(),
            "{\"id\":99,\"method\":\"approval\"}\n".into(),
        ] {
            let events = setup() + &delta("partial") + &tail;
            assert!(turn(&mut events.as_bytes(), &mut vec![], b"question", "", |_| {}).is_err());
        }
    }

    #[test]
    fn no_prompt_sent_for_api_login_and_no_partial_json_shown() {
        let mut wire = vec![];
        let events = setup().replace("chatgpt", "apiKey");
        assert!(
            turn(
                &mut events.as_bytes(),
                &mut wire,
                b"private prompt",
                "",
                |_| {}
            )
            .is_err()
        );
        assert!(!String::from_utf8(wire).unwrap().contains("private prompt"));
        let proposal = setup() + &delta("  {") + &delta("\"message\"") + &end("completed");
        turn(
            &mut proposal.as_bytes(),
            &mut vec![],
            b"question",
            "",
            |_| panic!("partial proposal"),
        )
        .unwrap();
    }
}
