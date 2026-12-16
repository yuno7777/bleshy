//! Minimal, decoupled, CPU-first Bleshy Studio foundation (`bleshy studio`).
//!
//! Architecture:
//! - `StudioSession` owns all viewport camera orbit/pan/zoom, selection, shading mode,
//!   live DSL editing, undo/redo, and real telemetry — completely decoupled from presentation.
//! - Uses `UnifiedRenderer` defaulting to `RenderBackend::CpuOnly` (zero `wgpu` init required).
//! - Serves a restrained dark/light monochrome local workbench over `127.0.0.1` using only
//!   `std::net::TcpListener` (zero external web/GUI framework bloat).

use bleshy_commands::dsl::execute_dsl;
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ObjectId, QualityPreset, ResourceBudgets};
use bleshy_math::Vec3;
use bleshy_render::{RenderBackend, RenderConfig, RenderPassKind, UnifiedRenderer};
use bleshy_scene::InspectionView;
use image::ImageFormat;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;

/// Live studio telemetry shown in the status bar (all real measured values).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioTelemetry {
    pub backend: String,
    pub render_ms: f64,
    pub triangle_count: usize,
    pub draw_calls: usize,
    pub object_count: usize,
    pub approx_ram_bytes: usize,
    pub pass: RenderPassKind,
    pub selected_object: Option<ObjectId>,
    pub last_error: Option<String>,
}

/// Decoupled interactive studio state controller (works headlessly in tests and interactively in `bleshy studio`).
pub struct StudioSession {
    pub engine: CommandEngine,
    pub renderer: UnifiedRenderer,
    pub backend: RenderBackend,
    pub pass: RenderPassKind,
    pub width: u32,
    pub height: u32,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub selected: Option<ObjectId>,
    pub last_dsl: String,
    pub last_telemetry: StudioTelemetry,
}

impl std::fmt::Debug for StudioSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StudioSession")
            .field("backend", &self.backend)
            .field("pass", &self.pass)
            .field("selected", &self.selected)
            .finish()
    }
}

impl StudioSession {
    pub fn new(backend: RenderBackend, budgets: ResourceBudgets) -> BleshyResult<Self> {
        let renderer = UnifiedRenderer::new(backend, budgets.clone())?;
        let mut engine = CommandEngine::new("studio_scene", budgets);
        let default_dsl = "scene \"studio_workspace\"\nrecipe scifi_helmet\nlighting studio_product\nframe three_quarter";
        let _ = execute_dsl(&mut engine, default_dsl);
        let bounds = engine.scene.subject_bounds();
        let target = bounds.center();
        let distance = (bounds.size().length() * 1.45).max(1.2);
        let backend_label = renderer.backend_label().to_string();

        let mut s = Self {
            engine,
            renderer,
            backend,
            pass: RenderPassKind::FinalColor,
            width: 512,
            height: 512,
            yaw: 0.65,
            pitch: 0.35,
            distance,
            target,
            selected: None,
            last_dsl: default_dsl.to_string(),
            last_telemetry: StudioTelemetry {
                backend: backend_label,
                render_ms: 0.0,
                triangle_count: 0,
                draw_calls: 0,
                object_count: 0,
                approx_ram_bytes: 0,
                pass: RenderPassKind::FinalColor,
                selected_object: None,
                last_error: None,
            },
        };
        s.sync_camera();
        Ok(s)
    }

    pub fn orbit(&mut self, dyaw: f32, dpitch: f32) {
        self.yaw += dyaw;
        self.pitch = (self.pitch + dpitch).clamp(-1.45, 1.45);
        self.sync_camera();
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor.clamp(0.2, 5.0)).clamp(0.15, 100.0);
        self.sync_camera();
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
        let up = Vec3::Y;
        self.target += (right * dx + up * dy) * (self.distance * 0.25);
        self.sync_camera();
    }

    pub fn apply_view_preset(&mut self, view: InspectionView) {
        let bounds = self.engine.scene.subject_bounds();
        self.target = bounds.center();
        self.distance = (bounds.size().length() * 1.45).max(1.2);
        match view {
            InspectionView::Front => {
                self.yaw = 0.0;
                self.pitch = 0.05;
            }
            InspectionView::Back => {
                self.yaw = std::f32::consts::PI;
                self.pitch = 0.05;
            }
            InspectionView::Left => {
                self.yaw = -std::f32::consts::FRAC_PI_2;
                self.pitch = 0.05;
            }
            InspectionView::Right => {
                self.yaw = std::f32::consts::FRAC_PI_2;
                self.pitch = 0.05;
            }
            InspectionView::Top => {
                self.yaw = 0.0;
                self.pitch = 1.42;
            }
            InspectionView::Bottom => {
                self.yaw = 0.0;
                self.pitch = -1.42;
            }
            InspectionView::ThreeQuarter => {
                self.yaw = 0.65;
                self.pitch = 0.35;
            }
        }
        self.sync_camera();
    }

    pub fn sync_camera(&mut self) {
        let cp = self.pitch.cos();
        let pos = self.target
            + Vec3::new(
                self.yaw.sin() * cp * self.distance,
                self.pitch.sin() * self.distance,
                self.yaw.cos() * cp * self.distance,
            );
        let cam = self
            .engine
            .scene
            .cameras
            .entry(self.engine.scene.active_camera.clone())
            .or_default();
        cam.position = pos;
        cam.target = self.target;
    }

    pub fn run_dsl(&mut self, source: &str) -> BleshyResult<usize> {
        self.last_dsl = source.to_string();
        match execute_dsl(&mut self.engine, source) {
            Ok((resps, _)) => {
                self.last_telemetry.last_error = None;
                Ok(resps.len())
            }
            Err(e) => {
                self.last_telemetry.last_error = Some(e.to_string());
                Err(e)
            }
        }
    }

    /// Pick the visible scene object under normalized viewport coordinates `(u, v) in [0, 1]^2`
    /// using the engine's deterministic `RenderPassKind::ObjectId` pass.
    pub fn pick_object_at(&mut self, norm_x: f32, norm_y: f32) -> Option<ObjectId> {
        let mut cfg = RenderConfig::from_preset(QualityPreset::Preview);
        cfg.width = self.width;
        cfg.height = self.height;
        cfg.pass = RenderPassKind::ObjectId;
        let budgets = self.engine.budgets.clone();
        let (img, _) = self
            .renderer
            .render_scene_rgba(&mut self.engine.scene, &cfg, &budgets)
            .ok()?;
        let px = ((norm_x.clamp(0.0, 0.999)) * self.width as f32) as u32;
        let py = ((norm_y.clamp(0.0, 0.999)) * self.height as f32) as u32;
        let p = img.get_pixel(px, py);
        if p[3] == 0 || (p[0] == 0 && p[1] == 0 && p[2] == 0) {
            self.selected = None;
            return None;
        }
        // Match against deterministic ObjectId hash colors (supports both CPU and GPU encoders)
        let mut counter = 1u32;
        for obj in self.engine.scene.objects.values() {
            if !obj.visible || obj.mesh.is_none() {
                continue;
            }
            let h = counter;
            counter = counter.wrapping_add(1).max(1);
            // GPU WGSL encoder
            let gr = (((h.wrapping_mul(67).wrapping_add(37)) % 240) + 15) as u8;
            let gg = (((h.wrapping_mul(139).wrapping_add(71)) % 240) + 15) as u8;
            let gb = (((h.wrapping_mul(211).wrapping_add(19)) % 240) + 15) as u8;
            // CPU rasterizer encoder
            let mut x = h.wrapping_mul(0x9E37_79B9);
            x ^= x >> 16;
            let cr = ((((x & 0xFF) as f32 / 255.0).max(0.15)) * 255.0).round() as u8;
            let cg = (((((x >> 8) & 0xFF) as f32 / 255.0).max(0.15)) * 255.0).round() as u8;
            let cb = (((((x >> 16) & 0xFF) as f32 / 255.0).max(0.15)) * 255.0).round() as u8;
            let match_gpu =
                p[0].abs_diff(gr) <= 3 && p[1].abs_diff(gg) <= 3 && p[2].abs_diff(gb) <= 3;
            let match_cpu =
                p[0].abs_diff(cr) <= 3 && p[1].abs_diff(cg) <= 3 && p[2].abs_diff(cb) <= 3;
            if match_gpu || match_cpu {
                self.selected = Some(obj.id);
                self.last_telemetry.selected_object = Some(obj.id);
                return Some(obj.id);
            }
        }
        None
    }

    pub fn render_png_bytes(&mut self) -> BleshyResult<Vec<u8>> {
        let mut cfg = RenderConfig::from_preset(QualityPreset::Preview);
        cfg.width = self.width;
        cfg.height = self.height;
        cfg.pass = self.pass;
        let budgets = self.engine.budgets.clone();
        let (img, meta) =
            self.renderer
                .render_scene_rgba(&mut self.engine.scene, &cfg, &budgets)?;

        let mesh_bytes: usize = self
            .engine
            .scene
            .meshes
            .values()
            .map(|m| m.render.memory_bytes())
            .sum();
        self.last_telemetry = StudioTelemetry {
            backend: meta.backend,
            render_ms: meta.render_duration_ms,
            triangle_count: meta.triangle_count,
            draw_calls: meta.draw_calls,
            object_count: self.engine.scene.objects.len(),
            approx_ram_bytes: mesh_bytes + self.engine.scene.total_texture_bytes(),
            pass: self.pass,
            selected_object: self.selected,
            last_error: self.last_telemetry.last_error.clone(),
        };

        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("PNG encode failed: {e}")))?;
        Ok(png_bytes)
    }

    #[must_use]
    pub fn state_json(&self) -> Value {
        let objects: Vec<Value> = self
            .engine
            .scene
            .objects
            .values()
            .map(|o| {
                json!({
                    "id": o.id,
                    "name": o.name,
                    "visible": o.visible,
                })
            })
            .collect();
        json!({
            "scene": self.engine.scene.name,
            "telemetry": self.last_telemetry,
            "objects": objects,
            "dsl": self.last_dsl,
        })
    }
}

/// Start the minimal local studio server on `127.0.0.1:<port>` (pure Rust `std::net::TcpListener`).
pub fn serve_studio(
    port: u16,
    backend: RenderBackend,
    budgets: ResourceBudgets,
) -> BleshyResult<()> {
    let mut session = StudioSession::new(backend, budgets)?;
    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr)
        .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("bind {addr} failed: {e}")))?;
    eprintln!(
        "Bleshy Studio running at http://{addr} (backend: {}) — press Ctrl+C to stop",
        session.renderer.backend_label()
    );

    for stream in listener.incoming().flatten() {
        handle_http(stream, &mut session);
    }
    Ok(())
}

fn handle_http(mut stream: std::net::TcpStream, session: &mut StudioSession) {
    let mut buf = [0u8; 8192];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let body = req.split("\r\n\r\n").nth(1).unwrap_or("");

    let (status, content_type, payload): (&str, &str, Vec<u8>) = match (method, path) {
        ("GET", "/") => (
            "200 OK",
            "text/html; charset=utf-8",
            STUDIO_HTML.as_bytes().to_vec(),
        ),
        ("GET", p) if p.starts_with("/viewport.png") => match session.render_png_bytes() {
            Ok(bytes) => ("200 OK", "image/png", bytes),
            Err(e) => (
                "500 Internal Server Error",
                "text/plain",
                e.to_string().into_bytes(),
            ),
        },
        ("GET", "/api/state") => (
            "200 OK",
            "application/json",
            serde_json::to_vec(&session.state_json()).unwrap_or_default(),
        ),
        ("POST", "/api/action") => {
            if let Ok(v) = serde_json::from_str::<Value>(body) {
                match v.get("type").and_then(Value::as_str).unwrap_or("") {
                    "orbit" => session.orbit(
                        v["dyaw"].as_f64().unwrap_or(0.0) as f32,
                        v["dpitch"].as_f64().unwrap_or(0.0) as f32,
                    ),
                    "zoom" => session.zoom(v["factor"].as_f64().unwrap_or(1.0) as f32),
                    "pan" => session.pan(
                        v["dx"].as_f64().unwrap_or(0.0) as f32,
                        v["dy"].as_f64().unwrap_or(0.0) as f32,
                    ),
                    "pass" => {
                        if let Some(p) = v.get("pass").and_then(Value::as_str)
                            && let Ok(parsed) = serde_json::from_value::<RenderPassKind>(json!(p))
                        {
                            session.pass = parsed;
                        }
                    }
                    "view" => {
                        let view = match v.get("view").and_then(Value::as_str).unwrap_or("") {
                            "front" => InspectionView::Front,
                            "back" => InspectionView::Back,
                            "left" => InspectionView::Left,
                            "right" => InspectionView::Right,
                            "top" => InspectionView::Top,
                            _ => InspectionView::ThreeQuarter,
                        };
                        session.apply_view_preset(view);
                    }
                    "dsl" => {
                        if let Some(src) = v.get("source").and_then(Value::as_str) {
                            let _ = session.run_dsl(src);
                        }
                    }
                    "undo" => {
                        let _ = session.engine.execute(Command::Undo);
                    }
                    "redo" => {
                        let _ = session.engine.execute(Command::Redo);
                    }
                    "pick" => {
                        let x = v["x"].as_f64().unwrap_or(0.5) as f32;
                        let y = v["y"].as_f64().unwrap_or(0.5) as f32;
                        let _ = session.pick_object_at(x, y);
                    }
                    _ => {}
                }
            }
            (
                "200 OK",
                "application/json",
                serde_json::to_vec(&session.state_json()).unwrap_or_default(),
            )
        }
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    };

    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(&payload);
}

const STUDIO_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Bleshy Studio</title>
<style>
:root{--bg:#0d0e11;--panel:#14161b;--border:#262932;--fg:#e6e8ec;--muted:#8a909e;--accent:#ffffff;}
body.light{--bg:#f4f5f7;--panel:#ffffff;--border:#d4d8e0;--fg:#181a20;--muted:#5a6070;--accent:#111318;}
*{box-sizing:border-box;margin:0;padding:0;font-family:system-ui,-apple-system,Segoe UI,sans-serif;}
body{background:var(--bg);color:var(--fg);height:100vh;display:grid;grid-template-columns:48px 280px 1fr;grid-template-rows:1fr 28px;overflow:hidden;}
.rail{background:#090a0d;border-right:1px solid var(--border);display:flex;flex-direction:column;align-items:center;padding:10px 0;gap:10px;}
.rail button{width:34px;height:34px;border:1px solid var(--border);background:var(--panel);color:var(--fg);border-radius:6px;cursor:pointer;font-size:12px;}
.side{background:var(--panel);border-right:1px solid var(--border);display:flex;flex-direction:column;padding:12px;gap:12px;overflow:auto;}
.side h3{font-size:11px;text-transform:uppercase;letter-spacing:.08em;color:var(--muted);}
textarea{width:100%;height:170px;background:#0b0c0f;color:var(--fg);border:1px solid var(--border);border-radius:6px;padding:8px;font:12px/1.45 ui-monospace,Consolas,monospace;resize:vertical;}
.row{display:flex;gap:6px;flex-wrap:wrap;}
button.btn{padding:6px 10px;background:#1d2028;color:var(--fg);border:1px solid var(--border);border-radius:5px;cursor:pointer;font-size:12px;}
button.btn:hover{border-color:#5a6070;}
.vp{position:relative;display:flex;align-items:center;justify-content:center;background:#0a0b0e;user-select:none;}
.vp img{max-width:94%;max-height:94%;border:1px solid var(--border);border-radius:6px;cursor:grab;}
.list{font-size:12px;display:flex;flex-direction:column;gap:4px;max-height:180px;overflow:auto;}
.item{padding:4px 8px;border-radius:4px;background:#101217;border:1px solid var(--border);}
.status{grid-column:1/4;background:#090a0d;border-top:1px solid var(--border);display:flex;align-items:center;gap:18px;padding:0 12px;font-size:11px;color:var(--muted);}
</style>
</head>
<body>
<nav class="rail" aria-label="Studio navigation">
  <button title="Shaded" onclick="act({type:'pass',pass:'final_color'})">S</button>
  <button title="Wireframe" onclick="act({type:'pass',pass:'wireframe'})">W</button>
  <button title="Normals" onclick="act({type:'pass',pass:'world_normals'})">N</button>
  <button title="Depth" onclick="act({type:'pass',pass:'depth'})">D</button>
  <button title="Undo" onclick="act({type:'undo'})">↶</button>
  <button title="Redo" onclick="act({type:'redo'})">↷</button>
  <button title="Toggle Dark/Light Theme" onclick="document.body.classList.toggle('light')">◐</button>
</nav>
<aside class="side">
  <h3>Camera Presets</h3>
  <div class="row">
    <button class="btn" onclick="act({type:'view',view:'three_quarter'})">3/4</button>
    <button class="btn" onclick="act({type:'view',view:'front'})">Front</button>
    <button class="btn" onclick="act({type:'view',view:'right'})">Right</button>
    <button class="btn" onclick="act({type:'view',view:'top'})">Top</button>
  </div>
  <h3>Live Pipe DSL</h3>
  <textarea id="dsl"></textarea>
  <button class="btn" onclick="act({type:'dsl',source:document.getElementById('dsl').value})">Execute DSL</button>
  <h3>Scene Hierarchy</h3>
  <div id="objs" class="list"></div>
</aside>
<main class="vp" id="vp"><img id="frame" src="/viewport.png" alt="Bleshy viewport"></main>
<footer class="status" id="status">Loading Bleshy Studio...</footer>
<script>
let drag=false,lx=0,ly=0;
const img=document.getElementById('frame');
async function refresh(){
  img.src='/viewport.png?t='+Date.now();
  const s=await (await fetch('/api/state')).json();
  if(!document.getElementById('dsl').value) document.getElementById('dsl').value=s.dsl||'';
  document.getElementById('objs').innerHTML=(s.objects||[]).map(o=>`<div class="item">${o.name}</div>`).join('');
  const t=s.telemetry||{};
  document.getElementById('status').textContent=`Backend: ${t.backend} | Render: ${(t.render_ms||0).toFixed(1)} ms | Tris: ${t.triangle_count||0} | Objects: ${t.object_count||0} | RAM: ${((t.approx_ram_bytes||0)/1048576).toFixed(2)} MiB`+(t.last_error?` | ERR: ${t.last_error}`:'');
}
async function act(payload){
  await fetch('/api/action',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(payload)});
  img.ondblclick=e=>{const r=img.getBoundingClientRect();act({type:'pick',x:(e.clientX-r.left)/r.width,y:(e.clientY-r.top)/r.height});};
refresh();
}
img.onmousedown=e=>{drag=true;lx=e.clientX;ly=e.clientY;};
window.onmouseup=()=>drag=false;
window.onmousemove=e=>{if(!drag)return;const dx=(e.clientX-lx)*0.01,dy=(e.clientY-ly)*0.01;lx=e.clientX;ly=e.clientY;act({type:'orbit',dyaw:-dx,dpitch:dy});};
img.onwheel=e=>{e.preventDefault();act({type:'zoom',factor:e.deltaY>0?1.12:0.89});};
img.ondblclick=e=>{const r=img.getBoundingClientRect();act({type:'pick',x:(e.clientX-r.left)/r.width,y:(e.clientY-r.top)/r.height});};
refresh();
</script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_session_cpu_first_orbit_zoom_dsl_and_render() {
        let mut s = StudioSession::new(RenderBackend::CpuOnly, ResourceBudgets::default()).unwrap();
        assert!(s.renderer.is_cpu());
        s.orbit(0.4, 0.1);
        s.zoom(0.9);
        s.pan(0.1, 0.0);
        s.apply_view_preset(InspectionView::Front);
        let png = s.render_png_bytes().unwrap();
        assert!(png.len() > 200);
        assert_eq!(s.last_telemetry.backend, "cpu_tile_raster");
        assert!(s.last_telemetry.triangle_count > 100);
        let picked = s.pick_object_at(0.5, 0.5);
        assert!(
            picked.is_some(),
            "center click should pick a visible helmet part"
        );
        let n = s
            .run_dsl("box 0.4 0.4 0.4 as extra | move 0.5 0.2 0")
            .unwrap();
        assert!(n >= 2);
    }
}
