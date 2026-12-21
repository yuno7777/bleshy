//! Native JSON-RPC 2.0 stdio Model Context Protocol (MCP) server for Bleshy.
//!
//! Zero external HTTP/web-framework dependencies. Exposes a compact, token-efficient 8-tool
//! surface built directly on top of `CommandEngine`, pipe DSL, DAG workflows, and offline-safe
//! research/provenance tools:
//! 1. `bleshy_discover`    — search versioned skills, recipes, primitives, and material presets
//! 2. `bleshy_exec`        — run compact pipe DSL or structured JSON `Command` / batch
//! 3. `bleshy_inspect`     — scene summary, mesh stats, semantic selectors, or craftsmanship report
//! 4. `bleshy_transaction` — begin/commit/rollback tx, undo/redo, checkpoint, branch create/switch
//! 5. `bleshy_render`      — headless GPU or zero-GPU CPU-only render across all 9 passes
//! 6. `bleshy_export`      — export GLB, glTF, OBJ, STL, or native `.bscene.json`
//! 7. `bleshy_workflow`    — validate & execute declarative DAG workflow JSON
//! 8. `bleshy_research`    — offline-safe CC0 asset & provenance lookup with URL allowlist guard

use crate::dsl::execute_dsl;
use crate::research::{
    ResearchPolicy, sanitize_untrusted_text, search_offline_catalog, validate_research_url,
};
use crate::skills::search_skills;
use crate::workflow::{WorkflowSpec, execute_workflow};
use crate::{Command, CommandEngine};
use bleshy_core::{CancellationToken, QualityPreset, ResourceBudgets};
use bleshy_geometry::SemanticSelector;
use bleshy_material::list_presets;
use bleshy_render::{RenderBackend, RenderPassKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;

/// Stateful MCP server session wrapping a single `CommandEngine`, workflow registry, and `ResearchPolicy`.
pub struct McpSession {
    pub engine: CommandEngine,
    pub research_policy: ResearchPolicy,
    pub workflows: std::collections::BTreeMap<String, WorkflowSpec>,
    pub last_inspected_scene: Option<bleshy_scene::Scene>,
    pub initialized: bool,
}

impl std::fmt::Debug for McpSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpSession")
            .field("scene", &self.engine.scene.name)
            .field("workflows", &self.workflows.len())
            .field("initialized", &self.initialized)
            .finish()
    }
}

impl McpSession {
    #[must_use]
    pub fn new(budgets: ResourceBudgets) -> Self {
        Self {
            engine: CommandEngine::new("mcp_workspace", budgets),
            research_policy: ResearchPolicy::default(),
            workflows: std::collections::BTreeMap::new(),
            last_inspected_scene: None,
            initialized: false,
        }
    }
}

/// Compact MCP tool definitions returned by `tools/list`.
#[must_use]
pub fn mcp_tool_definitions() -> Value {
    json!([
        {
            "name": "bleshy_discover",
            "description": "Search Bleshy skills, recipes, construction knowledge library, primitives, and material presets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Keyword filter (empty returns full index)" },
                    "category": { "type": "string", "enum": ["all", "skills", "recipes", "materials", "knowledge"] }
                }
            }
        },
        {
            "name": "bleshy_exec",
            "description": "Execute compact pipe-style Bleshy DSL (`dsl`) or structured JSON Command (`command` / `commands`). Discover quality and creative presets with generation_profiles (detailed for defaults). Use generate with intent, optional preset, quality and style overrides, then set_generation_profile for a selected object. Browse inspect_regions with query or parent and offset. Replay export_recipe results via generate_variants (v1, source, count 1-8, request, optional validate_only). For a 360-degree PNG loop use render_turntable with a new output_dir and frames (4-120). Maintain assembly contacts with add_contact_constraint (rests_on / flush_to), remove_contact_constraint, list_contact_constraints, configure_contact_solver, solve_contact_constraints, and replace_component. Run standardized 6-view visual + geometric validation with validate_multi_view.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dsl": { "type": "string", "description": "Multi-line pipe DSL script" },
                    "command": { "type": "object", "description": "Single typed Command JSON" },
                    "commands": { "type": "array", "description": "Ordered commands. Stops at first failure (zero-based failed_index). Earlier edits remain." }
                }
            }
        },
        {
            "name": "bleshy_inspect",
            "description": "Inspect a scene or asset. changes gives object IDs and fields since last scene/delta/changes inspection (16 per category). delta lists names. contacts reports surface-contact constraints, residuals and conflicts. multiview evaluates front, rear, side, three-quarter and underside views with geometric, intersection and hidden-defect checks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["scene", "changes", "delta", "mesh", "selector", "craftsmanship", "contacts", "multiview"] },
                    "object_id": { "type": "string" },
                    "selector": { "type": "object" },
                    "contact_tolerance": { "type": "number" },
                    "resolution": { "type": "integer", "default": 192 },
                    "backend": { "type": "string", "enum": ["cpu", "auto", "gpu"], "default": "cpu" },
                    "output_dir": { "type": "string" },
                    "contact_sheet": { "type": "boolean", "default": true },
                    "allow_open_surfaces": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "bleshy_transaction",
            "description": "Manage atomic transactions, undo/redo, checkpoints, and copy-on-write scene branches.",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["begin", "commit", "rollback", "undo", "redo", "checkpoint", "restore", "branch", "switch", "history"] },
                    "label": { "type": "string" },
                    "checkpoint_id": { "type": "string" },
                    "branch": { "type": "string" }
                }
            }
        },
        {
            "name": "bleshy_render",
            "description": "Render current scene headlessly to PNG using cpu (zero-GPU), gpu, or auto backend across all 9 passes.",
            "inputSchema": {
                "type": "object",
                "required": ["output_path"],
                "properties": {
                    "output_path": { "type": "string" },
                    "width": { "type": "integer", "default": 512 },
                    "height": { "type": "integer", "default": 512 },
                    "pass": { "type": "string", "default": "final_color" },
                    "backend": { "type": "string", "enum": ["auto", "gpu", "cpu"], "default": "auto" },
                    "transparent_bg": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "bleshy_export",
            "description": "Export GLB, glTF, native JSON, OBJ or STL. For a static Godot prop set godot_collision (GLB) or godot_lods=true (new folder with prop.tscn and up to 3 GLBs). Both Godot modes accept a subtree object_id.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "object_id": { "type": "string" },
                    "godot_collision": { "enum": ["box", "part_boxes"] },
                    "godot_lods": { "type": "boolean" },
                    "distances": { "type":"array", "minItems":2, "maxItems":2,
                        "items":{"type":"number","exclusiveMinimum":0},
                        "description":"Godot LOD switch distances in increasing world units." }
                }
            }
        },
        {
            "name": "bleshy_workflow",
            "description": "Validate and execute a declarative DAG workflow JSON with retries, loops, conditionals, and rollback.",
            "inputSchema": {
                "type": "object",
                "required": ["workflow"],
                "properties": {
                    "workflow": { "type": "object" }
                }
            }
        },
        {
            "name": "bleshy_research",
            "description": "Offline-safe CC0 asset & provenance search, URL allowlist check, and untrusted text sanitization.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "validate_url": { "type": "string" },
                    "sanitize_text": { "type": "string" }
                }
            }
        }
    ])
}

/// Handle a single JSON-RPC 2.0 MCP request; returns `None` for notifications.
pub fn handle_mcp_request(session: &mut McpSession, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(json!({}));

    // Notifications (no id) require no response
    if method == "notifications/initialized" || id.is_none() {
        if method == "notifications/initialized" {
            session.initialized = true;
        }
        return None;
    }

    let req_id = id.unwrap();
    let result = match method {
        "initialize" => {
            session.initialized = true;
            Ok(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "bleshy-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": mcp_tool_definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match dispatch_tool(session, name, &args) {
                Ok(payload) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into())
                    }],
                    "isError": payload.get("ok").and_then(Value::as_bool) == Some(false)
                })),
                Err(msg) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string(&json!({ "ok": false, "error": msg })).unwrap_or_default()
                    }],
                    "isError": true
                })),
            }
        }
        _ => Err((-32601, format!("unknown JSON-RPC method '{method}'"))),
    };

    match result {
        Ok(res) => Some(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": res
        })),
        Err((code, message)) => Some(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": { "code": code, "message": message }
        })),
    }
}

// Count the entire diff but never assemble an unbounded list of names or IDs.
fn object_changes(before: &bleshy_scene::Scene, after: &bleshy_scene::Scene) -> Value {
    const LIMIT: usize = 16;
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified = Vec::new();
    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut modified_count = 0usize;
    for (id, obj) in &after.objects {
        if let Some(prev) = before.objects.get(id) {
            let mut fields = bleshy_scene::SceneDelta::modified_fields(prev, obj).peekable();
            if fields.peek().is_some() {
                modified_count += 1;
                if modified.len() < LIMIT {
                    modified.push(json!({"id":id,"fields":fields.collect::<Vec<_>>()}));
                }
            }
        } else {
            added_count += 1;
            if added.len() < LIMIT {
                added.push(id);
            }
        }
    }
    for id in before.objects.keys() {
        if !after.objects.contains_key(id) {
            removed_count += 1;
            if removed.len() < LIMIT {
                removed.push(id);
            }
        }
    }
    let total = added_count + removed_count + modified_count;
    json!({
        "ok":true, "mode":"changes",
        "from_revision":before.revision, "to_revision":after.revision,
        "total":total, "truncated":total > added.len() + removed.len() + modified.len(),
        "counts":{"added":added_count,"removed":removed_count,"modified":modified_count},
        "added":added, "removed":removed, "modified":modified
    })
}

fn dispatch_tool(session: &mut McpSession, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "bleshy_discover" => {
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            let cat = args
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("all");
            let skills = if cat == "all" || cat == "skills" {
                search_skills(q)
            } else {
                vec![]
            };
            let recipes = if cat == "all" || cat == "recipes" {
                vec![
                    "mechanical_enclosure",
                    "scifi_helmet",
                    "robot_limb",
                    "architectural_bay",
                    "wristwatch",
                    "chair_furniture",
                    "organic_tree",
                    "character_bust_base",
                ]
            } else {
                vec![]
            };
            let materials: Vec<String> = if cat == "all" || cat == "materials" {
                list_presets().iter().map(|p| format!("{p:?}")).collect()
            } else {
                vec![]
            };
            let knowledge: Vec<bleshy_geometry::ConstructionKnowledgeEntry> =
                if cat == "all" || cat == "knowledge" {
                    let ql = q.to_lowercase();
                    bleshy_geometry::construction_knowledge_library()
                        .into_iter()
                        .filter(|e| {
                            ql.is_empty()
                                || format!("{:?}", e.category).to_lowercase().contains(&ql)
                                || e.summary.to_lowercase().contains(&ql)
                        })
                        .collect()
                } else {
                    vec![]
                };
            Ok(json!({
                "ok": true,
                "skills": skills,
                "recipes": recipes,
                "materials": materials,
                "knowledge": knowledge,
            }))
        }
        "bleshy_exec" => {
            if let Some(dsl_src) = args.get("dsl").and_then(Value::as_str) {
                let (resps, bindings) =
                    execute_dsl(&mut session.engine, dsl_src).map_err(|e| e.to_string())?;
                return Ok(json!({
                    "ok": true,
                    "executed": resps.len(),
                    "bindings": bindings,
                    "last_summary": resps.last().map(|r| r.summary.clone()),
                }));
            }
            if let Some(cmd_val) = args.get("command") {
                let cmd: Command = serde_json::from_value(cmd_val.clone())
                    .map_err(|e| format!("invalid Command JSON: {e}"))?;
                let resp = session.engine.execute(cmd);
                return Ok(serde_json::to_value(resp).unwrap_or(Value::Null));
            }
            if let Some(cmds_val) = args.get("commands") {
                // Validate the entire batch before allowing any side effects.
                let items = cmds_val.as_array().ok_or("commands must be an array")?;
                let cmds = items
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        Command::deserialize(value).map_err(|e| {
                            format!("invalid commands[{index}]: {e}. No commands executed.")
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let resps = session.engine.execute_batch(cmds, true);
                if let Some(failure) = resps.last().filter(|r| !r.ok) {
                    return Ok(json!({
                        "ok": false,
                        "failed_index": resps.len() - 1,
                        "skipped": items.len() - resps.len(),
                        "error": failure.error,
                        "results": resps,
                    }));
                }
                return Ok(json!({ "ok": true, "results": resps }));
            }
            Err("bleshy_exec requires one of 'dsl', 'command', or 'commands'".into())
        }
        "bleshy_inspect" => {
            let mode = args.get("mode").and_then(Value::as_str).unwrap_or("scene");
            if matches!(mode, "delta" | "changes") {
                let empty;
                let before = match &session.last_inspected_scene {
                    Some(prev) => prev,
                    None => {
                        empty = bleshy_scene::Scene::new("empty");
                        &empty
                    }
                };
                let result = if mode == "changes" {
                    object_changes(before, &session.engine.scene)
                } else {
                    let delta = bleshy_scene::SceneDelta::compute(before, &session.engine.scene);
                    json!({ "ok": true, "mode": "delta", "delta": delta })
                };
                session.last_inspected_scene = Some(session.engine.scene.clone());
                return Ok(result);
            }
            if mode == "scene" {
                session.last_inspected_scene = Some(session.engine.scene.clone());
                let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
                let mut resp = session.engine.execute(Command::InspectScene);
                if let Some(obj_arr) = resp
                    .data
                    .as_mut()
                    .and_then(|d| d.get_mut("objects"))
                    .and_then(Value::as_array_mut)
                {
                    let total = obj_arr.len();
                    let sliced: Vec<Value> =
                        obj_arr.iter().skip(offset).take(limit).cloned().collect();
                    *obj_arr = sliced;
                    if let Some(map) = resp.data.as_mut().and_then(Value::as_object_mut) {
                        map.insert("total_objects".into(), json!(total));
                        map.insert("offset".into(), json!(offset));
                        map.insert("limit".into(), json!(limit));
                    }
                }
                return Ok(serde_json::to_value(resp).unwrap_or(Value::Null));
            }
            let cmd = match mode {
                "mesh" => {
                    let oid = parse_obj_id(args)?;
                    Command::InspectMesh { object_id: oid }
                }
                "selector" => {
                    let oid = parse_obj_id(args)?;
                    let sel_val = args
                        .get("selector")
                        .cloned()
                        .ok_or_else(|| "missing 'selector' object".to_string())?;
                    let selector: SemanticSelector = serde_json::from_value(sel_val)
                        .map_err(|e| format!("invalid selector: {e}"))?;
                    Command::SelectSemantic {
                        object_id: oid,
                        selector,
                    }
                }
                "craftsmanship" => {
                    let tol = args
                        .get("contact_tolerance")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.02) as f32;
                    Command::AnalyzeCraftsmanship {
                        contact_tolerance: tol,
                    }
                }
                "contacts" => {
                    let oid = args
                        .get("object_id")
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()
                        .map_err(|e| format!("invalid object_id: {e}"))?;
                    Command::ListContactConstraints { object_id: oid }
                }
                "multiview" => {
                    let resolution = match args.get("resolution") {
                        None | Some(Value::Null) => 192u32,
                        Some(v) => {
                            v.as_u64()
                                .and_then(|n| u32::try_from(n).ok())
                                .ok_or_else(|| {
                                    "invalid 'resolution': expected unsigned integer".to_string()
                                })?
                        }
                    };
                    let backend = match args
                        .get("backend")
                        .and_then(Value::as_str)
                        .unwrap_or("cpu")
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "cpu" | "cpu_only" => RenderBackend::CpuOnly,
                        "gpu" => RenderBackend::Gpu,
                        "auto" => RenderBackend::Auto,
                        other => {
                            return Err(format!(
                                "invalid 'backend' '{other}': expected 'cpu', 'gpu', or 'auto'"
                            ));
                        }
                    };
                    let output_dir = args
                        .get("output_dir")
                        .and_then(Value::as_str)
                        .map(PathBuf::from);
                    let contact_sheet = args
                        .get("contact_sheet")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    let allow_open_surfaces = args
                        .get("allow_open_surfaces")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    Command::ValidateMultiView(crate::multiview_eval::MultiViewEvalConfig {
                        resolution,
                        backend,
                        output_dir,
                        contact_sheet,
                        allow_open_surfaces,
                        ..Default::default()
                    })
                }
                other => return Err(format!("unknown inspect mode '{other}'")),
            };
            let resp = session.engine.execute(cmd);
            Ok(serde_json::to_value(resp).unwrap_or(Value::Null))
        }
        "bleshy_transaction" => {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing 'action'".to_string())?;
            let label = args
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("mcp_step")
                .to_string();
            let cmd = match action {
                "begin" => Command::BeginTransaction { label },
                "commit" => Command::CommitTransaction,
                "rollback" => Command::RollbackTransaction,
                "undo" => Command::Undo,
                "redo" => Command::Redo,
                "checkpoint" => Command::CreateCheckpoint { label },
                "restore" => {
                    let cid_val = args
                        .get("checkpoint_id")
                        .cloned()
                        .ok_or_else(|| "missing 'checkpoint_id'".to_string())?;
                    let checkpoint_id = serde_json::from_value(cid_val)
                        .map_err(|e| format!("invalid checkpoint_id: {e}"))?;
                    Command::RestoreCheckpoint { checkpoint_id }
                }
                "branch" => {
                    let name = args
                        .get("branch")
                        .and_then(Value::as_str)
                        .unwrap_or("branch_1")
                        .to_string();
                    Command::CreateBranch { name }
                }
                "switch" => {
                    let name = args
                        .get("branch")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "missing 'branch'".to_string())?
                        .to_string();
                    Command::SwitchBranch { name }
                }
                "history" => Command::ListHistory,
                other => return Err(format!("unknown transaction action '{other}'")),
            };
            let resp = session.engine.execute(cmd);
            Ok(serde_json::to_value(resp).unwrap_or(Value::Null))
        }
        "bleshy_render" => {
            let output_path = args
                .get("output_path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing 'output_path'".to_string())?;
            let width = args.get("width").and_then(Value::as_u64).unwrap_or(512) as u32;
            let height = args
                .get("height")
                .and_then(Value::as_u64)
                .unwrap_or(u64::from(width)) as u32;
            let pass_str = args
                .get("pass")
                .and_then(Value::as_str)
                .unwrap_or("final_color");
            let pass: RenderPassKind =
                serde_json::from_value(json!(pass_str)).unwrap_or(RenderPassKind::FinalColor);
            let backend = match args
                .get("backend")
                .and_then(Value::as_str)
                .unwrap_or("auto")
            {
                "cpu" => RenderBackend::CpuOnly,
                "gpu" => RenderBackend::Gpu,
                _ => RenderBackend::Auto,
            };
            let transparent_bg = args
                .get("transparent_bg")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let resp = session.engine.execute(Command::RenderView {
                output_path: PathBuf::from(output_path),
                width,
                height,
                pass,
                quality: QualityPreset::Preview,
                transparent_bg,
                backend,
            });
            Ok(serde_json::to_value(resp).unwrap_or(Value::Null))
        }
        "bleshy_export" => {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing 'path'".to_string())?;
            let object_id = args
                .get("object_id")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| format!("invalid object_id: {e}"))?;
            let path = PathBuf::from(path);
            let lods = match args.get("godot_lods") {
                Some(Value::Bool(value)) => *value,
                Some(_) => return Err("godot_lods must be a boolean".into()),
                None => false,
            };
            let collision = args
                .get("godot_collision")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| format!("invalid godot_collision: {e}"))?;
            let command = if lods {
                Command::ExportGodotLods {
                    output_dir: path,
                    object_id,
                    collision: collision.unwrap_or_default(),
                    distances: args
                        .get("distances")
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()
                        .map_err(|e| format!("invalid distances: {e}"))?,
                }
            } else if args.get("distances").is_some() {
                return Err("distances requires godot_lods=true".into());
            } else if let Some(collision) = collision {
                Command::ExportGodotProp {
                    path,
                    object_id,
                    collision,
                }
            } else {
                Command::ExportAsset { path, object_id }
            };
            let resp = session.engine.execute(command);
            Ok(serde_json::to_value(resp).unwrap_or(Value::Null))
        }
        "bleshy_workflow" => {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("run");
            match action {
                "list" => {
                    let ids: Vec<Value> = session
                        .workflows
                        .values()
                        .map(|w| json!({ "id": w.id, "version": w.version, "nodes": w.nodes.len(), "description": w.description }))
                        .collect();
                    Ok(json!({ "ok": true, "workflows": ids }))
                }
                "create" | "update" => {
                    let wf_val = args
                        .get("workflow")
                        .cloned()
                        .ok_or_else(|| "missing 'workflow' object".to_string())?;
                    let spec: WorkflowSpec = serde_json::from_value(wf_val)
                        .map_err(|e| format!("invalid workflow JSON: {e}"))?;
                    crate::workflow::topological_order(&spec).map_err(|e| e.to_string())?;
                    let id = spec.id.clone();
                    session.workflows.insert(id.clone(), spec);
                    Ok(json!({ "ok": true, "action": action, "workflow_id": id }))
                }
                "get" => {
                    let id = args
                        .get("workflow_id")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "missing 'workflow_id'".to_string())?;
                    let spec = session
                        .workflows
                        .get(id)
                        .ok_or_else(|| format!("workflow '{id}' not found"))?;
                    Ok(json!({ "ok": true, "workflow": spec }))
                }
                "delete" => {
                    let id = args
                        .get("workflow_id")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "missing 'workflow_id'".to_string())?;
                    let existed = session.workflows.remove(id).is_some();
                    Ok(json!({ "ok": existed, "deleted": id }))
                }
                "validate" => {
                    let wf_val = args
                        .get("workflow")
                        .cloned()
                        .ok_or_else(|| "missing 'workflow' object".to_string())?;
                    let spec: WorkflowSpec = serde_json::from_value(wf_val)
                        .map_err(|e| format!("invalid workflow JSON: {e}"))?;
                    let order =
                        crate::workflow::topological_order(&spec).map_err(|e| e.to_string())?;
                    Ok(json!({ "ok": true, "valid": true, "node_order": order }))
                }
                "run" => {
                    let spec = if let Some(wf_val) = args.get("workflow") {
                        serde_json::from_value::<WorkflowSpec>(wf_val.clone())
                            .map_err(|e| format!("invalid workflow JSON: {e}"))?
                    } else if let Some(id) = args.get("workflow_id").and_then(Value::as_str) {
                        session
                            .workflows
                            .get(id)
                            .cloned()
                            .ok_or_else(|| format!("workflow '{id}' not found"))?
                    } else {
                        return Err("run requires 'workflow' or 'workflow_id'".into());
                    };
                    let report =
                        execute_workflow(&mut session.engine, &spec, &CancellationToken::new())
                            .map_err(|e| e.to_string())?;
                    Ok(serde_json::to_value(report).unwrap_or(Value::Null))
                }
                other => Err(format!("unknown workflow action '{other}'")),
            }
        }
        "bleshy_research" => {
            if let Some(url) = args.get("validate_url").and_then(Value::as_str) {
                let host = validate_research_url(url, &session.research_policy)
                    .map_err(|e| e.to_string())?;
                return Ok(json!({
                    "ok": true,
                    "allowed": true,
                    "host": host,
                    "network_enabled": session.research_policy.allow_network,
                }));
            }
            if let Some(text) = args.get("sanitize_text").and_then(Value::as_str) {
                return Ok(json!({
                    "ok": true,
                    "sanitized": sanitize_untrusted_text(text, 4096),
                }));
            }
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            let results = search_offline_catalog(q, &session.research_policy);
            Ok(json!({
                "ok": true,
                "offline_only": !session.research_policy.allow_network,
                "results": results,
            }))
        }
        _ => Err(format!("unknown MCP tool '{name}'")),
    }
}

fn parse_obj_id(args: &Value) -> Result<bleshy_core::ObjectId, String> {
    let val = args
        .get("object_id")
        .cloned()
        .ok_or_else(|| "missing 'object_id'".to_string())?;
    serde_json::from_value(val).map_err(|e| format!("invalid object_id: {e}"))
}

/// Run the blocking newline-delimited JSON-RPC 2.0 stdio MCP server loop.
pub fn serve_stdio(budgets: ResourceBudgets) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    let mut session = McpSession::new(budgets);

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => handle_mcp_request(&mut session, &req),
            Err(e) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("parse error: {e}") }
            })),
        };
        if let Some(r) = resp {
            writeln!(stdout, "{}", serde_json::to_string(&r).unwrap_or_default())?;
            stdout.flush()?;
        }
    }
    Ok(())
}
