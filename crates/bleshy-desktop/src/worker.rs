//! One bounded scene transaction per hidden child. Only the parent publishes revisions.
use bleshy_commands::{CommandEngine, dsl::execute_dsl};
use bleshy_core::ResourceBudgets;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Write;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub fn limits() -> ResourceBudgets {
    ResourceBudgets {
        max_triangles: 300_000,
        max_vertices: 300_000,
        max_import_file_bytes: 128 << 20,
        max_scene_texture_bytes: 256 << 20,
        ..Default::default()
    }
}

#[derive(Serialize, Deserialize)]
pub enum Action {
    Generate(String),
    Command(Value),
    Workflow(String),
    Import(PathBuf),
    Turntable {
        output_dir: PathBuf,
        frames: u32,
        hidden: Vec<String>,
    },
    ExportGodot {
        path: PathBuf,
        object_id: Option<String>,
        collision: bleshy_io::godot::Collision,
        hidden: Vec<String>,
    },
    Edit {
        part: Part,
        hex: Option<String>,
    },
    View,
    Chat(Vec<[String; 2]>),
    Codex {
        messages: Vec<[String; 2]>,
        model: String,
    },
    OpenAi {
        messages: Vec<[String; 2]>,
        key: String,
        model: String,
    },
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub action: Action,
    pub source: Option<PathBuf>,
    pub cpu: bool,
    pub view: String,
    pub size: u32,
    #[serde(default)]
    pub widescreen: bool,
    pub pass: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    #[serde(default)]
    pub region: Option<String>,
    pub id: String,
    pub name: String,
    pub transform: Value,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Revision {
    #[serde(default)]
    pub generated: Option<String>,
    #[serde(default)]
    pub environment: Option<String>,
    pub parts: Vec<Part>,
    pub label: String,
    pub triangles: usize,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Scene(Revision),
    Exported,
    Turntable { output_dir: PathBuf, frames: u32 },
    Message(String),
    Analysis(String),
    Failed(String),
}

fn validate_endpoint(url: &str) -> Result<()> {
    let uri: ureq::http::Uri = url.parse()?;
    let host = uri.host().ok_or("Chat endpoint needs a host.")?;
    if uri.authority().is_some_and(|a| a.as_str().contains('@'))
        || !(uri.scheme_str() == Some("https")
            || (uri.scheme_str() == Some("http")
                && matches!(host, "localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err("Use an HTTPS chat completions endpoint or local loopback.".into());
    }
    Ok(())
}
fn chat(messages: Vec<[String; 2]>, openai: Option<(String, String)>) -> Result<String> {
    let direct = openai.is_some();
    let (endpoint, key, model) = match openai {
        Some((key, model)) => (
            "https://api.openai.com/v1/chat/completions".to_owned(),
            Some(key),
            model,
        ),
        None => (
            std::env::var("BLESHY_CHAT_URL").map_err(|_| "Set BLESHY_CHAT_URL before launch.")?,
            std::env::var("BLESHY_CHAT_KEY").ok(),
            std::env::var("BLESHY_CHAT_MODEL")
                .map_err(|_| "Set BLESHY_CHAT_MODEL before launch.")?,
        ),
    };
    request_chat(&endpoint, key, model, messages, direct)
}
fn request_chat(
    endpoint: &str,
    key: Option<String>,
    model: String,
    messages: Vec<[String; 2]>,
    direct: bool,
) -> Result<String> {
    validate_endpoint(endpoint)?;
    let agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .new_agent();
    let mut req = agent.post(endpoint);
    if let Some(key) = &key {
        req = req.header("Authorization", format!("Bearer {key}"));
    }
    let mut body = vec![json!({"role":"system","content":crate::chat::INSTRUCTIONS})];
    body.extend(
        messages
            .into_iter()
            .map(|[role, content]| json!({"role":role,"content":content})),
    );
    let mut payload = json!({"model":model,"messages":body});
    if direct {
        payload["max_completion_tokens"] = json!(2048);
    } else {
        payload["max_tokens"] = json!(500);
    }
    let response: Value = req
        .send_json(payload)
        .map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403) => {
                "Chat authentication failed. Check your key in Settings."
            }
            ureq::Error::StatusCode(429) => "Chat quota or rate limit reached. Try again later.",
            _ => "Chat request failed. Check the model, connection and endpoint.",
        })?
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_json()?;
    let text = response["choices"][0]["message"]["content"]
        .as_str()
        .ok_or("Expected a chat completion")?;
    if key.is_some_and(|k| !k.is_empty() && text.contains(&k)) {
        return Err("Provider echoed a credential. Reply discarded.".into());
    }
    Ok(text.to_owned())
}

fn exec(e: &mut CommandEngine, cmd: Value) -> Result<()> {
    let r = e.execute(serde_json::from_value(cmd)?);
    if !r.ok {
        return Err(r.error.map_or(r.summary, |e| e.to_string()).into());
    }
    Ok(())
}

pub(super) fn run(dir: &Path, job: Request) -> Result<Reply> {
    let mut e = CommandEngine::new("Bleshy", limits());
    let mut label = String::from("Study");
    if let Some(prev) = job.source {
        label = read_revision(&prev)?.label;
        exec(
            &mut e,
            json!({"op":"load_scene","path":prev.join("scene.bscene.json")}),
        )?;
    }
    let size = job.size.clamp(256, 1536);
    let height = if job.widescreen {
        (size * 9 + 8) / 16
    } else {
        size
    };
    if let Action::Turntable { hidden, .. } | Action::ExportGodot { hidden, .. } = &job.action {
        for id in hidden {
            let id = id.parse::<bleshy_core::ObjectId>()?;
            e.scene
                .objects
                .get_mut(&id)
                .ok_or("Missing hidden part")?
                .visible = false;
        }
    }
    match job.action {
        Action::Turntable {
            output_dir, frames, ..
        } => {
            exec(
                &mut e,
                json!({
                    "op":"render_turntable", "output_dir":output_dir, "frames":frames,
                    "width":size, "height":height, "view":job.view, "pass":job.pass,
                    "backend":if job.cpu {"cpu_only"} else {"auto"}, "transparent_bg":true,
                }),
            )?;
            return Ok(Reply::Turntable { output_dir, frames });
        }
        Action::ExportGodot {
            path,
            object_id,
            collision,
            ..
        } => {
            exec(
                &mut e,
                json!({
                    "op":"export_godot_prop", "object_id":object_id, "path":path, "collision":collision
                }),
            )?;
            return Ok(Reply::Exported);
        }
        Action::Command(value) => {
            if let Some(id) = value["object_id"].as_str() {
                let obj = e
                    .scene
                    .objects
                    .values()
                    .find(|o| json!(o.id) == id)
                    .ok_or("Missing selection")?;
                if obj.metadata.contains_key("locked") && value["action"] != "unlock" {
                    return Err("Unlock this region before editing.".into());
                }
            }
            if value["op"] == "generate_asset" {
                label = value["intent"].as_str().unwrap_or("Study").to_owned();
            }
            exec(&mut e, value)?;
        }
        Action::Chat(messages) => return Ok(Reply::Message(chat(messages, None)?)),
        Action::OpenAi {
            messages,
            key,
            model,
        } => return Ok(Reply::Message(chat(messages, Some((key, model)))?)),
        Action::Codex { .. } => return Err("Codex must run as a managed task.".into()),
        Action::Generate(text) => {
            label = text;
            exec(
                &mut e,
                json!({"op":"generate_asset","intent":label,"name":"Subject","max_triangles":150000}),
            )?;
        }
        Action::Workflow(dsl) => {
            if dsl.len() > 8192 || dsl.lines().count() > 128 {
                return Err("Workflow is too long.".into());
            }
            if dsl.trim_start().starts_with('[') {
                let commands: Vec<Value> = serde_json::from_str(&dsl)?;
                if commands.len() > 128 {
                    return Err("Too many workflow steps".into());
                }
                for v in commands {
                    if !matches!(
                        v["op"].as_str(),
                        Some(
                            "generate"
                                | "generate_asset"
                                | "set_generation_profile"
                                | "generation_profiles"
                                | "generate_variants"
                                | "inspect_regions"
                                | "refine_scene"
                        )
                    ) {
                        return Err("Only generation commands can run in this composer".into());
                    }
                    exec(&mut e, v)?;
                }
            } else {
                let (rows, _) = execute_dsl(&mut e, &dsl)?;
                if let Some(r) = rows.into_iter().find(|r| !r.ok) {
                    return Err(r.summary.into());
                }
            }
            label = "Workflow".into();
        }
        Action::Import(path) => {
            label = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            exec(&mut e, json!({"op":"import_asset","path":path}))?;
        }
        Action::Edit { part, hex } => {
            exec(
                &mut e,
                json!({"op":"transform_object","object_id":part.id,"transform":part.transform}),
            )?;
            if let Some(color) = hex {
                exec(
                    &mut e,
                    json!({"op":"define_and_assign_material","object_id":part.id,"name":"Finish","base_color_hex":color}),
                )?;
            }
        }
        Action::View => {}
    }
    let mut parts = Vec::new();
    let mut triangles = 0;
    for (id, o) in &e.scene.objects {
        if let Some(m) = o.mesh.and_then(|m| e.scene.meshes.get(&m)) {
            triangles += m.render.triangle_count();
            parts.push(Part {
                region: o.parent.map(|p| json!(p).as_str().unwrap().to_string()),
                id: serde_json::from_value(json!(id))?,
                name: o.name.clone(),
                transform: json!(o.local_transform),
            });
        }
    }
    if parts.is_empty() {
        return Err("The scene contains no editable geometry.".into());
    }
    if triangles > 300000 || parts.len() > 1024 {
        return Err("Scene exceeds desktop limits.".into());
    }
    parts.sort_by(|a, b| a.name.cmp(&b.name));
    let environment = e
        .scene
        .objects
        .values()
        .find(|o| o.metadata.get("family").is_some_and(|f| f == "environment"))
        .map(|o| serde_json::from_value(json!(o.id)))
        .transpose()?;
    if e.scene.lights.is_empty() && environment.is_none() {
        exec(
            &mut e,
            json!({"op":"set_lighting_preset","preset":"studio_product"}),
        )?;
    }
    if !e
        .scene
        .objects
        .values()
        .any(|o| o.metadata.get("view").is_some_and(|v| v == "interior"))
    {
        exec(
            &mut e,
            json!({"op":"frame_camera","view":job.view,"margin":1.13}),
        )?;
    }
    exec(
        &mut e,
        json!({"op":"render_view","output_path":dir.join("render.png"),"width":size,"height":height,"pass":job.pass,"transparent_bg":true,"backend":if job.cpu{"cpu_only"}else{"auto"}}),
    )?;
    exec(
        &mut e,
        json!({"op":"save_scene","path":dir.join("scene.bscene.json")}),
    )?;
    exec(
        &mut e,
        json!({"op":"export_asset","path":dir.join("model.glb")}),
    )?;
    let generated = e.scene.objects.values().find_map(|o| {
        Some(format!(
            "{}  /  {} quality",
            o.metadata.get("route")?,
            o.metadata.get("quality")?
        ))
    });
    let revision = Revision {
        generated,
        environment,
        parts,
        label,
        triangles,
    };
    fs::write(dir.join("info.json"), serde_json::to_vec(&revision)?)?;
    Ok(Reply::Scene(revision))
}

pub fn read_revision(dir: &Path) -> Result<Revision> {
    Ok(serde_json::from_slice(&fs::read(dir.join("info.json"))?)?)
}

pub fn worker(dir: &Path) -> Result<()> {
    let job: Request = serde_json::from_reader(std::io::stdin().lock())?;
    let reply = run(dir, job).unwrap_or_else(|e| Reply::Failed(e.to_string()));
    fs::write(dir.join("reply.json"), serde_json::to_vec(&reply)?)?;
    Ok(())
}

fn codex_command() -> Result<Command> {
    let binary = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .map(|p| p.join(if cfg!(windows) { "codex.exe" } else { "codex" }))
        .find(|p| p.is_file())
        .ok_or("Install Codex CLI on PATH and run codex login.")?;
    let mut cmd = Command::new(binary);
    for key in [
        "BLESHY_CHAT_KEY",
        "BLESHY_CHAT_API_KEY",
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_BASE_URL",
    ] {
        cmd.env_remove(key);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}

pub fn codex_login() -> Result<()> {
    let output = codex_command()?.args(["login", "status"]).output()?;
    if !output.status.success()
        || ![output.stderr, output.stdout].iter().any(|buf| {
            String::from_utf8_lossy(buf)
                .lines()
                .any(|l| l.trim() == "Logged in using ChatGPT")
        })
    {
        return Err("ChatGPT sign-in required. Run codex login, then check again.".into());
    }
    Ok(())
}

mod stream;
pub struct Task {
    stream: Option<stream::Stream>,
    child: Child,
    pub dir: PathBuf,
    started: Instant,
}
impl Task {
    pub fn preview(&self) -> String {
        self.stream
            .as_ref()
            .map(stream::Stream::partial)
            .unwrap_or_default()
    }
    pub fn start(root: &Path, job: &Request) -> Result<Self> {
        if let Action::Codex { messages, model } = &job.action {
            if !model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                || model.starts_with('-')
            {
                return Err("Check the Codex model ID in Settings.".into());
            }
            return Self::launch(root, None, serde_json::to_vec(messages)?, Some(model));
        }
        Self::launch(root, None, serde_json::to_vec(job)?, None)
    }
    pub fn analyze(
        root: &Path,
        python: &Path,
        pack: &Path,
        reference: &Path,
        render: Option<PathBuf>,
    ) -> Result<Self> {
        if !python.is_absolute() || !python.is_file() || !pack.is_dir() || !reference.is_file() {
            return Err(
                "Choose an absolute Python executable, model directory and reference.".into(),
            );
        }
        let data = json!({"reference":reference,"render":render,"pack":pack});
        Self::launch(root, Some(python), serde_json::to_vec(&data)?, None)
    }
    fn launch(
        root: &Path,
        python: Option<&Path>,
        bytes: Vec<u8>,
        codex_model: Option<&str>,
    ) -> Result<Self> {
        let codex = codex_model.is_some();
        let dir = root.join(format!(
            "{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos(),
            std::process::id()
        ));
        fs::create_dir(&dir)?;
        let mut cmd = if codex {
            let mut cmd = codex_command()?;
            cmd.current_dir(&dir).args([
                "app-server",
                "--listen",
                "stdio://",
                "--disable",
                "hooks",
                "--disable",
                "shell_tool",
                "--disable",
                "multi_agent",
                "--disable",
                "plugins",
            ]);
            cmd
        } else if let Some(interpreter) = python {
            let mut cmd = Command::new(interpreter);
            cmd.args(["-I", "-c", include_str!("perception.py")]);
            cmd.env_remove("BLESHY_CHAT_KEY")
                .env_remove("BLESHY_CHAT_API_KEY");
            cmd
        } else {
            let mut cmd = Command::new(std::env::current_exe()?);
            cmd.arg("--worker");
            cmd
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if !codex {
            cmd.arg(&dir);
        }
        let child = cmd
            .env("RAYON_NUM_THREADS", "4")
            .stdin(Stdio::piped())
            .stdout(if codex { Stdio::piped() } else { Stdio::null() })
            .stderr(Stdio::null())
            .spawn()?;
        let mut task = Self {
            stream: None,
            child,
            dir,
            started: Instant::now(),
        };
        if let Some(model) = codex_model {
            task.stream = Some(stream::Stream::start(
                &mut task.child,
                bytes,
                model.to_owned(),
            )?);
        } else {
            task.child
                .stdin
                .take()
                .ok_or("No worker input")?
                .write_all(&bytes)?;
        }
        Ok(task)
    }
    pub fn poll(&mut self) -> Result<Option<Reply>> {
        if self.started.elapsed() > Duration::from_secs(120) {
            return Err("Worker timed out.".into());
        }
        if let Some(stream) = &self.stream {
            return Ok(stream.poll()?.map(Reply::Message));
        }
        let Some(status) = self.child.try_wait()? else {
            return Ok(None);
        };
        if !status.success() {
            return Err("Worker stopped. Previous revision retained. Try CPU rendering.".into());
        }
        let file = self.dir.join("reply.json");
        let reply = serde_json::from_slice(&fs::read(&file)?)?;
        fs::remove_file(file)?;
        Ok(Some(reply))
    }
}
impl Drop for Task {
    fn drop(&mut self) {
        // Windows venv launchers can spawn a second Python process. Reap the
        // entire active worker tree before releasing the original process handle.
        #[cfg(windows)]
        if matches!(self.child.try_wait(), Ok(None))
            && let Some(system_root) = std::env::var_os("SystemRoot")
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new(PathBuf::from(system_root).join("System32/taskkill.exe"))
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.stream.is_some() {
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn api_key_is_header_only_and_echoes_are_rejected() {
        use std::io::{BufRead, BufReader, Read};
        for echo in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = format!(
                "http://{}/v1/chat/completions",
                listener.local_addr().unwrap()
            );
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut len = 0;
                let mut authorized = false;
                for line in reader.by_ref().lines() {
                    let line = line.unwrap().to_ascii_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(n) = line.strip_prefix("content-length: ") {
                        len = n.parse().unwrap();
                    }
                    authorized |= line == "authorization: bearer test-sentinel";
                }
                assert!(authorized);
                let mut buf = vec![0; len];
                reader.read_exact(&mut buf).unwrap();
                let body: Value = serde_json::from_slice(&buf).unwrap();
                assert_eq!(body["model"], "test-model");
                assert!(body["max_completion_tokens"].is_number());
                assert!(!body.to_string().contains("test-sentinel"));
                let reply = if echo { "test-sentinel" } else { "Try brass" };
                let response = json!({"choices":[{"message":{"content":reply}}]}).to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
            });
            let response = request_chat(
                &endpoint,
                Some("test-sentinel".into()),
                "test-model".into(),
                vec![["user".into(), "Suggest a finish".into()]],
                true,
            );
            server.join().unwrap();
            if echo {
                assert!(response.is_err());
            } else {
                assert_eq!(response.unwrap(), "Try brass");
            }
        }
    }

    #[test]
    fn only_encrypted_or_loopback_chat() {
        for url in [
            "https://example.com/completions",
            "http://127.0.0.1:8080/v1/chat/completions",
        ] {
            assert!(validate_endpoint(url).is_ok());
        }
        for url in [
            "http://example.com",
            "http://localhost:1@elsewhere.invalid",
            "file:///data",
        ] {
            assert!(validate_endpoint(url).is_err());
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the optional offline CPU lab"]
fn isolated_reference_workers() -> Result<()> {
    let lab = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../out/m6")
        .canonicalize()?;
    let root = tempfile::tempdir()?;
    let python = lab.join(if cfg!(windows) {
        "lab/Scripts/python.exe"
    } else {
        "lab/bin/python"
    });
    let image = lab.join("baseline/11/front.png");
    for name in ["depth", "dino"] {
        let mut task = Task::analyze(
            root.path(),
            &python,
            &lab.join(name),
            &image,
            (name == "dino").then(|| image.clone()),
        )?;
        loop {
            if let Some(reply) = task.poll()? {
                let Reply::Analysis(text) = reply else {
                    panic!("{reply:?}")
                };
                if name == "depth" {
                    assert!(task.dir.join("depth.png").is_file());
                } else {
                    assert!(text.contains("1.000"), "{text}");
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let task = Task::analyze(root.path(), &python, &lab.join("depth"), &image, None)?;
    let path = task.dir.clone();
    std::thread::sleep(Duration::from_millis(500));
    drop(task);
    assert!(!path.join("reply.json").exists());
    Ok(())
}
