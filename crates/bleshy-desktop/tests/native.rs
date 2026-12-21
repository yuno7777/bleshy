use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

fn child(args: &[&str], input: Value) -> Vec<u8> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_bleshy-desktop"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut p = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(p.stdin.take().unwrap(), &input).unwrap();
    let result = p.wait_with_output().unwrap();
    assert!(result.status.success());
    result.stdout
}
fn worker(dir: &Path, action: Value, source: Option<&Path>) -> Value {
    child(
        &["--worker", dir.to_str().unwrap()],
        json!({"action":action,"source":source,"cpu":true,"view":"front","size":256,"pass":"final_color"}),
    );
    serde_json::from_slice(&fs::read(dir.join("reply.json")).unwrap()).unwrap()
}
#[test]
fn godot_export_reads_a_revision_without_publishing_an_edit() {
    let src = tempfile::tempdir().unwrap();
    let original = worker(src.path(), json!({"Generate":"oak chair"}), None);
    let group = &original["Scene"]["parts"][0]["region"];
    assert!(group.is_string());
    let scene = fs::read(src.path().join("scene.bscene.json")).unwrap();
    let model = fs::read(src.path().join("model.glb")).unwrap();
    let dst = tempfile::tempdir().unwrap();
    let path = dst.path().join("chair.glb");
    let reply = worker(
        dst.path(),
        json!({"ExportGodot":{"object_id":group,"path":path,"collision":"part_boxes",
            "hidden":[original["Scene"]["parts"][0]["id"]]}}),
        Some(src.path()),
    );
    assert_eq!(reply, "Exported");
    let export = fs::read(path).unwrap();
    let size = u32::from_le_bytes(export[12..16].try_into().unwrap()) as usize;
    let glb: Value = serde_json::from_slice(&export[20..20 + size]).unwrap();
    // One hidden part removed and one collision helper added.
    assert_eq!(
        glb["nodes"].as_array().unwrap().len(),
        original["Scene"]["parts"].as_array().unwrap().len()
    );
    let has_proxy = |buf: &[u8]| {
        buf.windows(b"Collision-colonly".len())
            .any(|s| s == b"Collision-colonly")
    };
    assert!(has_proxy(&export));
    assert!(!has_proxy(&model));
    let bundle = dst.path().join("lods");
    let reply = worker(
        dst.path(),
        json!({"ExportGodot":{"object_id":group,"path":bundle,"lods":true,"collision":"part_boxes",
            "hidden":[original["Scene"]["parts"][0]["id"]]}}),
        Some(src.path()),
    );
    let manifest: Value =
        serde_json::from_slice(&fs::read(bundle.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(
        reply["GodotLods"]["levels"],
        manifest["levels"].as_array().unwrap().len()
    );
    assert_eq!(
        manifest["visual_nodes"],
        original["Scene"]["parts"].as_array().unwrap().len() - 1
    );
    assert!(bundle.join("prop.tscn").is_file());
    assert!(!dst.path().join("scene.bscene.json").exists());
    assert_eq!(
        fs::read(src.path().join("scene.bscene.json")).unwrap(),
        scene
    );
    assert_eq!(fs::read(src.path().join("model.glb")).unwrap(), model);
}

#[test]
fn cinema_turntable_is_a_wide_export_not_a_new_revision() {
    let src = tempfile::tempdir().unwrap();
    let revision = worker(src.path(), json!({"Generate":"teal radio"}), None);
    let original = fs::read(src.path().join("scene.bscene.json")).unwrap();
    let dst = tempfile::tempdir().unwrap();
    let dir = dst.path().join("Turntable");
    let hidden = &revision["Scene"]["parts"][0]["id"];
    child(
        &["--worker", dst.path().to_str().unwrap()],
        json!({"action":{"Turntable":{"output_dir":dir,"frames":4,"hidden":[hidden]}},
            "source":src.path(),"cpu":true,"view":"three_quarter","size":384,
            "pass":"final_color","widescreen":true}),
    );
    let reply: Value =
        serde_json::from_slice(&fs::read(dst.path().join("reply.json")).unwrap()).unwrap();
    assert!(reply.get("Turntable").is_some(), "{reply}");
    assert_eq!(
        image::image_dimensions(dir.join("frame_0004.png")).unwrap(),
        (384, 216)
    );
    assert!(!dst.path().join("scene.bscene.json").exists());
    assert_eq!(
        fs::read(src.path().join("scene.bscene.json")).unwrap(),
        original
    );
    let all = revision["Scene"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["id"])
        .collect::<Vec<_>>();
    let empty = dst.path().join("all-hidden");
    let result = worker(
        dst.path(),
        json!({"Turntable":{"output_dir":empty,"frames":4,"hidden":all}}),
        Some(src.path()),
    );
    assert!(result.get("Failed").is_some());
    assert!(!empty.exists());
}

#[test]
fn cinematic_workflow_preserves_lighting_and_frames_wide_stills() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let commands = json!([{"op":"generate","intent":"mint camera","preset":"cinematic"}]);
    child(
        &["--worker", root.to_str().unwrap()],
        json!({"action":{"Workflow":commands.to_string()},"source":null,"cpu":true,
            "view":"front","size":384,"pass":"final_color","widescreen":true}),
    );
    let scene: Value =
        serde_json::from_slice(&fs::read(root.join("scene.bscene.json")).unwrap()).unwrap();
    assert_eq!(scene["lights"][0]["name"], "chiaroscuro_key");
    assert_eq!(
        image::image_dimensions(root.join("render.png")).unwrap(),
        (384, 216)
    );
    assert!(
        fs::read(root.join("model.glb"))
            .unwrap()
            .starts_with(b"glTF")
    );
    let next = tempfile::tempdir().unwrap();
    worker(next.path(), json!("View"), Some(root));
    assert_eq!(
        image::image_dimensions(next.path().join("render.png")).unwrap(),
        (256, 256)
    );
    let loaded: Value =
        serde_json::from_slice(&fs::read(next.path().join("scene.bscene.json")).unwrap()).unwrap();
    assert_eq!(loaded["lights"], scene["lights"]);
}
#[test]
fn mcp_works_over_pipes_without_a_console() {
    let data = child(
        &["--mcp"],
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
    );
    let reply: Value = serde_json::from_slice(&data).unwrap();
    assert!(
        reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == "bleshy_exec")
    );
}
#[test]
fn cpu_revisions_are_editable_and_failed_jobs_preserve_source() {
    let original = tempfile::tempdir().unwrap();
    let src = original.path();
    let reply = worker(src, json!({"Generate":"Teal radio"}), None);
    let mut part = reply["Scene"]["parts"][0].clone();
    assert!(part["id"].is_string(), "{reply}");
    let data = fs::read(src.join("scene.bscene.json")).unwrap();
    assert!(src.join("model.glb").is_file());
    assert!(src.join("render.png").is_file());
    part["transform"]["translation"][0] = json!(0.25);
    let dest = tempfile::tempdir().unwrap();
    let edit = worker(
        dest.path(),
        json!({"Edit":{"part":part,"hex":"#EEAA99"}}),
        Some(src),
    );
    assert_eq!(
        edit["Scene"]["parts"][0]["transform"]["translation"][0],
        0.25
    );
    let failed = tempfile::tempdir().unwrap();
    let result = worker(failed.path(), json!({"Workflow":"x".repeat(8193)}), None);
    assert!(result["Failed"].is_string());
    assert_eq!(data, fs::read(src.join("scene.bscene.json")).unwrap());
}

#[test]
fn reviewed_revision_is_separate_until_published() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path();
    let r = worker(
        src,
        json!({"Command":{"op":"generate_asset","intent":"mint camera"}}),
        None,
    );
    let id = r["Scene"]["parts"][0]["id"].clone();
    assert!(id.is_string());
    let original = fs::read(src.join("scene.bscene.json")).unwrap();
    let proposal = tempfile::tempdir().unwrap();
    let reply = worker(
        proposal.path(),
        json!({"Command":{"op":"finish_part","object_id":id,"color":"#EAAB71","roughness":0.5,"metallic":0.7,"emission":0.1,"opacity":1.0}}),
        Some(src),
    );
    assert!(reply["Scene"].is_object(), "{reply}");
    assert!(proposal.path().join("render.png").is_file());
    assert!(!proposal.path().join("ready").exists());
    assert_eq!(original, fs::read(src.join("scene.bscene.json")).unwrap());
    assert_ne!(
        original,
        fs::read(proposal.path().join("scene.bscene.json")).unwrap()
    );
}
