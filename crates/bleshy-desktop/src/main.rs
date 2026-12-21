#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! Bleshy desktop. No service process, browser or listening port is needed.
mod chat;
mod composer;
mod shell;
mod viewport;
mod worker;
use eframe::egui::{self, Button, Color32 as C, Frame, RichText as Text, TextureHandle, Ui, vec2};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use worker::{Action, Reply, Request, Result, Revision, Task};

const ACCENT: C = C::from_rgb(246, 246, 249);
const RAIL: C = C::from_rgb(11, 11, 14);
const SHEET: C = C::from_rgb(19, 19, 23);
const PAGE: [&str; 11] = [
    "Create",
    "Model",
    "Render",
    "References",
    "Chat",
    "Models",
    "MCP",
    "Workflows",
    "Materials",
    "Assets",
    "Settings",
];

fn theme(ctx: &egui::Context, light: bool) {
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.selection.bg_fill = if light {
        C::from_rgb(216, 216, 225)
    } else {
        C::from_rgb(57, 57, 67)
    };
    v.selection.stroke = egui::Stroke::new(1., if light { RAIL } else { ACCENT });
    v.widgets.inactive.weak_bg_fill = if light {
        C::from_gray(229)
    } else {
        C::from_rgb(38, 38, 45)
    };
    v.widgets.noninteractive.fg_stroke.color = if light {
        C::from_gray(60)
    } else {
        C::from_gray(196)
    };
    v.widgets.inactive.corner_radius = 6.into();
    v.widgets.active.corner_radius = 6.into();
    v.widgets.hovered.corner_radius = 6.into();
    v.window_corner_radius = 10.into();
    v.panel_fill = if light {
        C::from_rgb(251, 251, 253)
    } else {
        SHEET
    };
    v.window_fill = v.panel_fill;
    v.extreme_bg_color = if light { C::WHITE } else { RAIL };
    v.faint_bg_color = if light {
        C::from_gray(239)
    } else {
        C::from_rgb(28, 28, 33)
    };
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(
        1.,
        if light {
            C::from_rgb(216, 216, 223)
        } else {
            C::from_rgb(45, 45, 53)
        },
    );
    v.widgets.hovered.weak_bg_fill = if light {
        C::from_gray(218)
    } else {
        C::from_rgb(50, 50, 59)
    };
    v.widgets.active.weak_bg_fill = v.selection.bg_fill;
    v.hyperlink_color = if light { RAIL } else { ACCENT };
    ctx.set_visuals(v);
}
fn root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Bleshy").join("Studio")
}
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|x| x.to_str()) {
        Some("--worker") => {
            return worker::worker(Path::new(&args.next().ok_or("Missing job directory")?));
        }
        Some("--worker-daemon") => {
            return worker::worker_daemon();
        }
        Some("--mcp") => return Ok(bleshy_commands::mcp::serve_stdio(worker::limits())?),
        _ => {}
    }
    let size = if std::env::var_os("BLESHY_COMPACT").is_some() {
        [760., 540.]
    } else {
        [1220., 800.]
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_icon(composer::mark())
        .with_inner_size(size)
        .with_min_inner_size([760., 540.]);
    if std::env::var_os("BLESHY_STUDIO_SCREENSHOT").is_some() {
        viewport = viewport
            .with_position([-32000.0, -32000.0])
            .with_active(false)
            .with_taskbar(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Bleshy Studio",
        options,
        Box::new(|cc| Ok(Box::new(Studio::new(&cc.egui_ctx)))),
    )?;
    Ok(())
}

fn load_image(path: &Path, ctx: &egui::Context) -> Result<(TextureHandle, String)> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(192 << 20);
    reader.limits(limits);
    let img = reader.decode()?.thumbnail(1536, 1536).into_rgba8();
    let mut sums = [0_u64; 4];
    for p in img
        .pixels()
        .step_by(8)
        .filter(|p| p[3] > 128 && p[0].abs_diff(p[1]).max(p[0].abs_diff(p[2])) > 18)
    {
        for k in 0..3 {
            sums[k] += p[k] as u64
        }
        sums[3] += 1;
    }
    let n = sums[3].max(1);
    let hex = format!("#{:02X}{:02X}{:02X}", sums[0] / n, sums[1] / n, sums[2] / n);
    let data = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    Ok((
        ctx.load_texture(path.to_string_lossy(), data, Default::default()),
        hex,
    ))
}
struct Studio {
    root: PathBuf,
    dir: Option<PathBuf>,
    history: Vec<PathBuf>,
    rev: Option<Revision>,
    capture_requested: bool,
    task: Option<Task>,
    page: usize,
    preview: Option<TextureHandle>,
    status: String,
    prompt: String,
    reference: String,
    refs: Vec<(String, TextureHandle, String)>,
    reference_paths: Vec<PathBuf>,
    foundation: Option<PathBuf>,
    route: usize,
    view: String,
    pass: String,
    cpu: bool,
    size: u32,
    turntable_frames: u32,
    selected: usize,
    shift: [f32; 3],
    scale: f32,
    tint: String,
    recolor: bool,
    workflow: String,
    viewport: viewport::View,
    viewport_engine: viewport::engine::ViewportEngine,
    viewport_prefs: viewport::prefs::ViewportPrefs,
    redo: Vec<PathBuf>,
    opacity: f32,
    emission: f32,
    albedo: Option<PathBuf>,
    normal: Option<PathBuf>,
    metallic: f32,
    roughness: f32,
    edit: String,
    pending: Option<serde_json::Value>,
    proposal: Option<(PathBuf, TextureHandle)>,
    review: bool,
    concept: bool,
    second: usize,
    thumbnails: std::collections::HashMap<PathBuf, TextureHandle>,
    amount: f32,
    palette: bool,
    sidebar: bool,
    prefs: composer::Preferences,
    override_quality: bleshy_core::GenerationProfile,
    brand: TextureHandle,
    chat: chat::Chat,
    light: bool,

    packs: Vec<PathBuf>,
    pack_path: String,
    python: String,
}
impl Studio {
    fn new(ctx: &egui::Context) -> Self {
        let light = std::env::var_os("BLESHY_LIGHT").is_some() || root().join("light").exists();
        theme(ctx, light);
        let root = root();
        let mut s = Self {
            root: root.clone(),
            dir: None,
            history: vec![],
            rev: None,
            capture_requested: false,
            task: None,
            page: 0,
            preview: None,
            status: String::new(),
            prompt: "Teal tabletop radio with brass trim".into(),
            reference: String::new(),
            refs: vec![],
            reference_paths: vec![],
            foundation: None,
            route: 0,
            view: "three_quarter".into(),
            pass: "final_color".into(),
            cpu: false,
            size: 768,
            turntable_frames: 48,
            selected: 0,
            shift: [0.; 3],
            scale: 1.,
            tint: "#D3A359".into(),
            recolor: false,
            workflow: "character Guide hoodie".into(),
            viewport: Default::default(),
            viewport_engine: Default::default(),
            viewport_prefs: viewport::prefs::ViewportPrefs::load(&root),
            redo: vec![],
            opacity: 1.,
            emission: 0.,
            albedo: None,
            normal: None,
            metallic: 0.,
            roughness: 0.45,
            edit: String::new(),
            pending: None,
            proposal: None,
            review: false,
            concept: false,
            second: 0,
            thumbnails: Default::default(),
            amount: 0.05,
            palette: false,
            sidebar: true,
            prefs: composer::Preferences::load(&root),
            override_quality: Default::default(),
            brand: ctx.load_texture(
                "Bleshy",
                egui::ColorImage::from_rgba_unmultiplied([256, 256], &composer::mark().rgba),
                egui::TextureOptions::LINEAR,
            ),
            chat: chat::Chat::load(&root),
            light,

            packs: vec![],
            pack_path: String::new(),
            python: std::env::var("BLESHY_PYTHON").unwrap_or_default(),
        };
        if let Err(e) = fs::create_dir_all(&root) {
            s.status = e.to_string();
            return s;
        }
        if let Ok(rows) = fs::read_dir(&root) {
            s.history = rows
                .flatten()
                .map(|f| f.path())
                .filter(|d| d.join("ready").is_file())
                .collect();
            s.history.sort();
            while let Some(last) = s.history.pop() {
                if s.open(&last, ctx, false).is_ok() {
                    return s;
                }
            }
        }
        if std::env::var_os("BLESHY_STUDIO_SCREENSHOT").is_some() {
            if let Some(path) = std::env::var_os("BLESHY_REFERENCE") {
                s.reference(Path::new(&path), ctx);
                s.palette = true;
            }
            if let Some(path) = std::env::var_os("BLESHY_IMPORT") {
                s.start(Action::Import(path.into()));
                return s;
            }
        }
        if std::env::var_os("BLESHY_EMPTY").is_none() {
            if let Ok(prompt) = std::env::var("BLESHY_BRIEF") {
                s.prompt = prompt;
            }
            s.generate();
        }
        s
    }
    fn open(&mut self, path: &Path, ctx: &egui::Context, new_revision: bool) -> Result<()> {
        let rev = worker::read_revision(path)?;
        if rev.parts.is_empty()
            || !path.join("scene.bscene.json").is_file()
            || !path.join("model.glb").is_file()
        {
            return Err("Incomplete revision.".into());
        }
        let (image, _) = load_image(&path.join("render.png"), ctx)?;
        let mut viewport = viewport::View::default();
        viewport.load(&path.join("scene.bscene.json"), &rev)?;
        let previous = self
            .rev
            .as_ref()
            .and_then(|r| r.parts.get(self.selected))
            .map(|p| p.id.clone());
        self.selected = rev
            .parts
            .iter()
            .position(|p| Some(&p.id) == previous.as_ref())
            .unwrap_or(0);
        viewport.picked = previous.is_some_and(|id| rev.parts[self.selected].id == id);
        if viewport.picked {
            viewport.inherit(&self.viewport);
        } else {
            viewport.show_stats = self.viewport.show_stats;
            viewport.light = self.viewport.light;
        }
        if std::env::var_os("BLESHY_STUDIO_SCREENSHOT").is_some()
            && let Some(path) = std::env::var_os("BLESHY_PROFILE")
        {
            let bench = viewport.benchmark(
                ctx,
                &mut self.viewport_engine,
                &self.viewport_prefs,
                self.light,
            );
            fs::write(
                path,
                serde_json::to_vec(&json!({
                    "triangles": rev.triangles,
                    "cpu_redraw_ms": bench.settled_ms,
                    "viewport": bench,
                }))?,
            )?;
        }
        if let Err(e) = self.chat.open(path, new_revision) {
            self.chat.reset();
            self.status = format!("Could not load chat: {e}");
        }
        self.viewport = viewport;
        self.pending = None;
        self.proposal = None;
        self.second = 0;
        self.prompt = rev.label.clone();
        self.rev = Some(rev);
        self.preview = Some(image);

        self.dir = Some(path.into());
        self.scale = 1.;
        self.shift = [0.; 3];

        Ok(())
    }
    fn start(&mut self, action: Action) {
        if self.task.is_some() {
            return;
        }
        self.status.clear();
        self.proposal = None;
        self.review = matches!(&action,Action::Command(v) if (v["op"]=="generate_asset" && self.concept)||self.pending.as_ref()==Some(v));
        let source = if matches!(
            action,
            Action::View
                | Action::Edit { .. }
                | Action::ExportGodot { .. }
                | Action::Turntable { .. }
        ) || matches!(&action,Action::Command(v) if v["op"]!="generate_asset" && v["op"]!="import_neural_draft")
        {
            self.dir.clone()
        } else {
            None
        };
        let req = Request {
            action,
            source,
            view: self.view.clone(),
            cpu: self.cpu,
            pass: self.pass.clone(),
            size: self.size,
            widescreen: self.prefs.widescreen,
        };
        match Task::start(&self.root, &req) {
            Ok(task) => {
                if let Action::Turntable { frames, .. } = req.action {
                    self.status = format!("Rendering {frames} turntable frames…");
                }
                self.task = Some(task);
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn generate(&mut self) {
        if self.prompt.trim().is_empty() && self.route != 2 {
            self.status = "Describe a subject first.".into();
            return;
        }

        let color = if self.palette {
            self.reference_paths
                .iter()
                .position(|p| *p == Path::new(&self.reference))
                .map(|i| self.refs[i].2.clone())
        } else {
            None
        };
        if self.route == 2 {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("TripoSR GLB", &["glb"])
                .pick_file()
            {
                self.start(Action::Command(json!({"op":"import_neural_draft","source_model":"stabilityai/TripoSR","path":path,"target_triangles_per_mesh":self.prefs.quality.limits().triangles})));
            }
            return;
        }
        if self.route == 1 && self.foundation.is_none() {
            self.status = "Choose an editable bust first.".into();
            return;
        }
        let portrait = if self.route == 1 {
            self.foundation.clone()
        } else {
            None
        };
        let p = &self.prefs;
        self.start(Action::Command(json!({
            "op":"generate_asset", "intent":self.prompt.trim(),
            "seed":p.seed, "density":(p.density > 0).then_some(p.density.min(4)),
            "quality":p.quality, "style":p.style, "purpose":p.purpose,
            "optimization":p.optimization, "detail_allocation":p.detail_allocation,
            "portrait_path":portrait, "color":color, "max_triangles":(p.cap > 0).then_some(p.cap)
        })))
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.task else { return };
        let dir = t.dir.clone();
        let reply = match t.poll() {
            Ok(None) => {
                ctx.request_repaint_after(Duration::from_millis(8));
                return;
            }
            Ok(Some(reply)) => reply,
            Err(e) => Reply::Failed(e.to_string()),
        };
        self.task = None;
        self.chat.sending = false;
        match reply {
            Reply::Turntable { output_dir, frames } => {
                self.status = format!("Saved {frames} PNGs in {}", output_dir.display());
                let _ = fs::remove_dir(dir);
            }
            Reply::GodotLods { output_dir, levels } => {
                let detail = if levels == 1 {
                    "1 detail level".to_owned()
                } else {
                    format!("{levels} detail levels")
                };
                self.status = format!(
                    "Saved Godot scene with {detail} in {}",
                    output_dir.display()
                );
                let _ = fs::remove_dir(dir);
            }
            Reply::Exported => {
                self.status = "Saved Godot prop with static collision".into();
                let _ = fs::remove_dir(dir);
            }
            Reply::Analysis(msg) => {
                if dir.join("depth.png").is_file() {
                    self.reference(&dir.join("depth.png"), ctx);
                } else {
                    let _ = fs::remove_dir(&dir);
                }
                self.status = msg;
            }
            Reply::Failed(msg) => {
                self.status = if msg.contains("unknown subject") {
                    "Try a camera, lamp, shelf, table, animal, person, vehicle, building, tree or radio.".into()
                } else {
                    msg
                }
            }
            Reply::Message(msg) => {
                if let Err(e) = self.chat.complete(msg) {
                    self.status = e.to_string();
                }
                let _ = fs::remove_dir(dir);
            }
            Reply::Scene(_) if self.review => {
                self.review = false;
                match load_image(&dir.join("render.png"), ctx) {
                    Ok((tex, _)) => self.proposal = Some((dir, tex)),
                    Err(e) => self.status = e.to_string(),
                }
            }
            Reply::Scene(_) => {
                self.redo.clear();
                let prev = self.dir.clone();
                if let Err(e) = self
                    .open(&dir, ctx, true)
                    .and_then(|_| Ok(fs::write(dir.join("ready"), "")?))
                {
                    self.status = e.to_string()
                } else if let Some(p) = prev {
                    self.history.push(p)
                }
            }
        }
    }
    fn reference(&mut self, path: &Path, ctx: &egui::Context) {
        match load_image(path, ctx) {
            Ok((tex, color)) => {
                if self.refs.len() >= 8 {
                    let _ = self.refs.remove(0);
                    self.reference_paths.remove(0);
                }
                self.reference_paths.push(path.to_owned());
                self.reference = path.to_string_lossy().into_owned();
                self.refs.push((
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    tex,
                    color,
                ));
                self.status.clear()
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn pane(&mut self, ui: &mut Ui, page: usize) {
        ui.spacing_mut().item_spacing = vec2(6., 7.);
        if page == 0 {
            self.creative_controls(ui);
        } else {
            ui.label(Text::new(PAGE[page]).strong().size(19.));
            ui.add_space(8.);
        }
        match page {
            0 => {
                egui::ComboBox::from_id_salt("route")
                    .selected_text(
                        [
                            "Native construction",
                            "Character with bust",
                            "Import TripoSR draft",
                        ][self.route],
                    )
                    .show_ui(ui, |ui| {
                        for (i, label) in [
                            "Native construction",
                            "Character with bust",
                            "Import TripoSR draft",
                        ]
                        .iter()
                        .enumerate()
                        {
                            ui.selectable_value(&mut self.route, i, *label);
                        }
                    });
                if self.route == 2 {
                    ui.small(
                        "Use a precomputed TripoSR mesh. This imports and cleans geometry locally.",
                    );
                    if primary(ui, "Choose draft GLB?") {
                        self.generate();
                    }
                    return;
                }
                if self.route == 1 {
                    ui.small("Use a compatible Bleshy portrait and describe a person.");
                    if ui.button("Choose bust scene?").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Native scene", &["json"])
                            .pick_file()
                    {
                        self.foundation = Some(path);
                    }
                    if let Some(path) = &self.foundation {
                        ui.small(path.file_name().unwrap_or_default().to_string_lossy());
                    }
                }
                ui.label("Describe an object or scene");
                ui.add(
                    egui::TextEdit::multiline(&mut self.prompt)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .char_limit(500),
                );
                self.quality_controls(ui);
                if !self.refs.is_empty() {
                    ui.checkbox(&mut self.palette, "Use active reference palette");
                }
                ui.checkbox(&mut self.concept, "Review before replacing scene");
                if primary(ui, "Generate locally") {
                    self.generate();
                }
                ui.horizontal_wrapped(|ui| {
                    for &text in self.prefs.workspace.examples() {
                        if ui.small_button(text).clicked() {
                            self.prompt = text.into();
                        }
                    }
                });
                ui.separator();
                ui.collapsing("References", |ui| self.pane(ui, 3));
                if ui.button("Chat about this scene").clicked() {
                    self.page = 4;
                }
                if let Some(rev) = &self.rev
                    && let Some(info) = &rev.generated
                {
                    ui.small(info);
                }
                self.region(ui);
            }
            1 => {
                self.model(ui);
                if let Some(rev) = &self.rev {
                    let old = self.selected;
                    egui::ComboBox::from_id_salt("part")
                        .width(ui.available_width())
                        .selected_text(&rev.parts[old].name)
                        .show_ui(ui, |ui| {
                            for (i, part) in rev.parts.iter().enumerate() {
                                ui.selectable_value(&mut self.selected, i, &part.name);
                            }
                        });
                    if old != self.selected {
                        self.viewport.picked = true;
                        self.viewport.dirty = true;
                        self.viewport.face = 0;
                        self.viewport.vertices.clear();
                        self.pending = None;
                        self.shift = [0.; 3];
                        self.scale = 1.
                    }
                    ui.label("Offset from current position");
                    for (axis, v) in ["X", "Y", "Z"].into_iter().zip(&mut self.shift) {
                        ui.add(egui::Slider::new(v, -1.0..=1.0).text(axis));
                    }
                    ui.add(egui::Slider::new(&mut self.scale, 0.1..=3.0).text("Scale"));
                    ui.checkbox(&mut self.recolor, "Replace finish");
                    if self.recolor {
                        ui.text_edit_singleline(&mut self.tint);
                    }
                    if primary(ui, "Apply edit") {
                        let mut part = rev.parts[self.selected].clone();
                        for i in 0..3 {
                            let t = &mut part.transform;
                            t["translation"][i] = json!(
                                t["translation"][i].as_f64().unwrap_or(0.) + self.shift[i] as f64
                            );
                            t["scale"][i] =
                                json!(t["scale"][i].as_f64().unwrap_or(1.) * self.scale as f64);
                        }
                        self.start(Action::Edit {
                            part,
                            hex: self.recolor.then(|| self.tint.clone()),
                        });
                    }
                } else {
                    ui.label("Open or generate a model first.");
                }
            }
            2 => {
                ui.label("Render pass");
                for (p, label) in [
                    ("final_color", "Beauty"),
                    ("wireframe", "Wireframe"),
                    ("depth", "Depth"),
                    ("world_normals", "Normals"),
                    ("unlit_base_color", "Unlit"),
                ] {
                    ui.selectable_value(&mut self.pass, p.to_owned(), label);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    for size in [384, 768, 1536] {
                        ui.selectable_value(&mut self.size, size, size.to_string());
                    }
                });
                if ui
                    .checkbox(&mut self.prefs.widescreen, "16:9 frame")
                    .changed()
                {
                    self.prefs.save(&self.root);
                }
                ui.checkbox(&mut self.cpu, "Use CPU renderer");
                ui.horizontal_wrapped(|ui| {
                    for (id, label) in [
                        ("front", "Front"),
                        ("left", "Left"),
                        ("top", "Top"),
                        ("back", "Rear"),
                        ("three_quarter", "Studio"),
                    ] {
                        ui.selectable_value(&mut self.view, id.to_owned(), label);
                    }
                });
                if primary(ui, "Render view") {
                    self.start(Action::View)
                }
            }
            3 => {
                ui.label("Drop a PNG or JPEG on the canvas to sample a finish.");

                if ui.button("Add images").clicked()
                    && let Some(paths) = rfd::FileDialog::new()
                        .add_filter("Image", &["png", "jpg", "jpeg"])
                        .pick_files()
                {
                    for p in paths {
                        self.reference(&p, ui.ctx());
                    }
                }
                ui.collapsing("Local analysis",|ui|{
                    ui.small("Choose a trusted Python 3.11+ executable and a qualified model directory in Models. Analysis uses the path above.");
                    let depth=ui.button("Estimate relative depth").clicked();
                    let compare=ui.add_enabled(self.dir.is_some(),egui::Button::new("Compare with current render")).clicked();
                    if (depth || compare) && self.task.is_none(){
                        let render=if compare {self.dir.as_ref().map(|d|d.join("render.png"))} else {None};
                        match Task::analyze(&self.root,Path::new(self.python.trim()),Path::new(self.pack_path.trim()),Path::new(self.reference.trim()),render){
                            Ok(t)=>{self.status.clear(); self.task=Some(t);}
                            Err(e)=>self.status=e.to_string(),
                        }
                    }
                });
                let mut remove = None;
                for (i, (name, tex, color)) in self.refs.iter().enumerate() {
                    ui.separator();
                    if ui
                        .selectable_label(
                            Path::new(&self.reference) == self.reference_paths[i],
                            name,
                        )
                        .clicked()
                    {
                        self.reference = self.reference_paths[i].display().to_string();
                    }
                    ui.image((
                        tex.id(),
                        tex.resolution_vec2()
                            * (ui.available_width() / tex.resolution_vec2().x).min(0.65),
                    ));
                    ui.horizontal(|ui| {
                        if ui.button(format!("Use {color}")).clicked() {
                            self.tint = color.clone();
                            self.recolor = true;
                            self.page = 1;
                        }
                        if ui.button("Remove").clicked() {
                            remove = Some(i)
                        }
                    });
                }
                if let Some(i) = remove {
                    let _ = self.refs.remove(i);
                    self.reference_paths.remove(i);
                    self.reference = self
                        .reference_paths
                        .last()
                        .map_or_else(String::new, |p| p.display().to_string());
                }
            }
            5 => {
                ui.label("Local model files");
                if ui.button("Choose model directory?").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    self.pack_path = path.display().to_string();
                }
                if !self.pack_path.is_empty() {
                    ui.small(&self.pack_path);
                }
                if ui.button("Scan directory").clicked() {
                    match fs::read_dir(self.pack_path.trim()) {
                        Ok(rows) => {
                            self.packs = rows
                                .flatten()
                                .map(|p| p.path())
                                .filter(|p| {
                                    matches!(
                                        p.extension().and_then(|v| v.to_str()),
                                        Some(
                                            "onnx"
                                                | "safetensors"
                                                | "ckpt"
                                                | "gguf"
                                                | "pt"
                                                | "pth"
                                                | "bin"
                                        )
                                    )
                                })
                                .take(64)
                                .collect();
                            self.status = format!("{} files discovered", self.packs.len())
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
                for path in &self.packs {
                    ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                }
                ui.small("Scanning only lists files. To run DINOv2 Small or Depth Anything V2 Small, select its directory above and open References.");
                ui.label("Trusted Python executable");
                if ui.button("Choose interpreter?").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_file()
                {
                    self.python = path.display().to_string();
                }
                if !self.python.is_empty() {
                    ui.small(&self.python);
                }
                ui.separator();
                ui.label("Research catalog");
                for pack in bleshy_commands::neural_worker::audited_neural_candidates() {
                    ui.strong(pack.id);
                    ui.small(pack.notes);
                }
            }
            6 => {
                ui.label("Connect a local agent");
                ui.label("Paste this stdio configuration into your MCP client. Each client gets an independent engine session.");
                let config = json!({"mcpServers":{"bleshy":{"command":std::env::current_exe().ok(),"args":["--mcp"]}}});
                let code = serde_json::to_string_pretty(&config).unwrap();
                ui.code(&code);
                if primary(ui, "Copy MCP configuration") {
                    ui.ctx().copy_text(code);
                }
                ui.label("Open saved .bscene.json files in Create to exchange scenes.");
            }
            8 => self.material(ui),
            9 => self.assets(ui),
            10 => self.settings(ui),
            _ => {
                ui.label("Bleshy DSL");
                ui.add(
                    egui::TextEdit::multiline(&mut self.workflow)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(10)
                        .char_limit(8192),
                );
                if primary(ui, "Run in a new scene") {
                    self.start(Action::Workflow(self.workflow.clone()))
                }
                ui.small(
                    "Review scripts before running. They execute with your local file permissions.",
                );
            }
        }
    }
}
fn primary(ui: &mut Ui, label: &str) -> bool {
    ui.add_sized(
        [ui.available_width(), 38.],
        Button::new(Text::new(label).strong().color(if ui.visuals().dark_mode {
            RAIL
        } else {
            ACCENT
        }))
        .fill(if ui.visuals().dark_mode { ACCENT } else { RAIL })
        .corner_radius(8),
    )
    .clicked()
}
impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        if std::env::var_os("BLESHY_STUDIO_SCREENSHOT").is_some() {
            if std::env::var_os("BLESHY_EDIT_PREVIEW").is_some()
                && self.task.is_none()
                && self.rev.is_some()
                && self.proposal.is_none()
                && !self.review
            {
                self.pending = Some(self.finish());
                self.start(Action::Command(self.finish()));
            }
            if let Ok(n) = std::env::var("BLESHY_PAGE") {
                self.page = n.parse::<usize>().unwrap_or(0).min(10);
            }
            if std::env::var_os("BLESHY_SELECT").is_some() && self.rev.is_some() {
                self.viewport.picked = true;
                self.viewport.mode = 3;
                self.viewport.dirty = true;
            }
            if std::env::var_os("BLESHY_VP_PICK").is_some() && self.rev.is_some() {
                self.viewport.picked = true;
                self.viewport.mode = 0;
                self.viewport.dirty = true;
            }
            if std::env::var_os("BLESHY_VP_STATS").is_some() {
                self.viewport.show_stats = true;
            }
            if let Ok(shade) = std::env::var("BLESHY_VP_SHADE") {
                let target = match shade.as_str() {
                    "solid" => 1,
                    "wire" => 2,
                    _ => 0,
                };
                if self.viewport.shade != target {
                    self.viewport.shade = target;
                    self.viewport.dirty = true;
                }
            }
        }
        if !self.capture_requested
            && (self.task.is_none() || std::env::var_os("BLESHY_CAPTURE_BUSY").is_some())
            && let Some(path) = std::env::var_os("BLESHY_STUDIO_SCREENSHOT")
        {
            self.capture_requested = true;
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |image| {
                let bytes = image
                    .pixels()
                    .iter()
                    .flat_map(|c| c.to_array())
                    .collect::<Vec<u8>>();
                let _ = image::save_buffer(
                    path,
                    &bytes,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                );
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            });
            ctx.request_repaint();
        }
        let light = self.light;
        let sheet = if light {
            C::from_rgb(251, 251, 253)
        } else {
            SHEET
        };
        let canvas = if light {
            C::from_rgb(234, 234, 240)
        } else {
            C::from_rgb(13, 13, 17)
        };
        for path in ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .take(8)
                .collect::<Vec<_>>()
        }) {
            if matches!(
                path.extension()
                    .and_then(|x| x.to_str())
                    .map(str::to_lowercase)
                    .as_deref(),
                Some("glb" | "obj" | "stl" | "json")
            ) {
                self.start(Action::Import(path));
            } else {
                self.reference(&path, &ctx);
                self.page = 0;
            }
        }
        self.shell(ui, sheet, canvas);
    }
}
