#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! Bleshy desktop. No service process, browser or listening port is needed.
mod worker;
use eframe::egui::{self, Button, Color32 as C, Frame, RichText as Text, TextureHandle, Ui, vec2};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use worker::{Action, Reply, Request, Result, Revision, Task};

const ACCENT: C = C::from_rgb(114, 224, 193);
const RAIL: C = C::from_rgb(18, 21, 27);
const SHEET: C = C::from_rgb(31, 35, 43);
const PAGE: [&str; 8] = [
    "Create",
    "Edit",
    "Render",
    "References",
    "Chat",
    "Models",
    "MCP",
    "Workflows",
];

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
        Some("--mcp") => return Ok(bleshy_commands::mcp::serve_stdio(worker::limits())?),
        _ => {}
    }
    let size = if cfg!(debug_assertions) && std::env::var_os("BLESHY_COMPACT").is_some() {
        [760., 540.]
    } else {
        [1220., 800.]
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([760., 540.]),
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
    task: Option<Task>,
    page: usize,
    preview: Option<TextureHandle>,
    status: String,
    prompt: String,
    reference: String,
    refs: Vec<(String, TextureHandle, String)>,
    view: String,
    pass: String,
    cpu: bool,
    size: u32,
    selected: usize,
    shift: [f32; 3],
    scale: f32,
    tint: String,
    recolor: bool,
    workflow: String,
    import: String,
    question: String,
    conversation: Vec<[String; 2]>,
    light: bool,
    zoom: f32,
    packs: Vec<PathBuf>,
    pack_path: String,
    python: String,
    chat_enabled: bool,
}
impl Studio {
    fn new(ctx: &egui::Context) -> Self {
        let light = cfg!(debug_assertions) && std::env::var_os("BLESHY_LIGHT").is_some();
        ctx.set_visuals(if light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        });
        let root = root();
        let mut s = Self {
            root: root.clone(),
            dir: None,
            history: vec![],
            rev: None,
            task: None,
            page: 0,
            preview: None,
            status: String::new(),
            prompt: "Teal tabletop radio with brass trim".into(),
            reference: String::new(),
            refs: vec![],
            view: "three_quarter".into(),
            pass: "final_color".into(),
            cpu: false,
            size: 768,
            selected: 0,
            shift: [0.; 3],
            scale: 1.,
            tint: "#D3A359".into(),
            recolor: false,
            workflow: "character Guide hoodie".into(),
            import: String::new(),
            question: String::new(),
            conversation: vec![],
            light,
            zoom: 1.,
            packs: vec![],
            pack_path: String::new(),
            python: std::env::var("BLESHY_PYTHON").unwrap_or_default(),
            chat_enabled: std::env::var_os("BLESHY_CHAT_URL").is_some()
                && std::env::var_os("BLESHY_CHAT_MODEL").is_some(),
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
                if s.open(&last, ctx).is_ok() {
                    return s;
                }
            }
        }
        s.generate();
        s
    }
    fn open(&mut self, path: &Path, ctx: &egui::Context) -> Result<()> {
        let rev = worker::read_revision(path)?;
        if rev.parts.is_empty()
            || !path.join("scene.bscene.json").is_file()
            || !path.join("model.glb").is_file()
        {
            return Err("Incomplete revision.".into());
        }
        let (image, _) = load_image(&path.join("render.png"), ctx)?;
        self.prompt = rev.label.clone();
        self.rev = Some(rev);
        self.preview = Some(image);
        self.selected = 0;
        self.dir = Some(path.into());
        self.scale = 1.;
        self.shift = [0.; 3];
        self.zoom = 1.;
        Ok(())
    }
    fn start(&mut self, action: Action) {
        if self.task.is_some() {
            return;
        }
        self.status.clear();
        let source = if matches!(action, Action::View | Action::Edit { .. }) {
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
        };
        match Task::start(&self.root, &req) {
            Ok(task) => self.task = Some(task),
            Err(e) => self.status = e.to_string(),
        }
    }
    fn generate(&mut self) {
        if self.prompt.trim().is_empty() {
            self.status = "Describe a subject first.".into();
            return;
        }
        self.start(Action::Generate(self.prompt.trim().to_owned()))
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.task else { return };
        let dir = t.dir.clone();
        let reply = match t.poll() {
            Ok(None) => {
                ctx.request_repaint_after(Duration::from_millis(65));
                return;
            }
            Ok(Some(reply)) => reply,
            Err(e) => Reply::Failed(e.to_string()),
        };
        self.task = None;
        match reply {
            Reply::Analysis(msg) => {
                if dir.join("depth.png").is_file() {
                    self.reference(&dir.join("depth.png"), ctx);
                } else {
                    let _ = fs::remove_dir(&dir);
                }
                self.status = msg;
            }
            Reply::Failed(msg) => self.status = msg,
            Reply::Message(msg) => {
                self.conversation.push(["assistant".into(), msg]);
                let _ = fs::remove_dir(dir);
            }
            Reply::Scene(_) => {
                let prev = self.dir.clone();
                if let Err(e) = self
                    .open(&dir, ctx)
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
                }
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
    fn pane(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(8., 11.);
        ui.heading(PAGE[self.page]);
        ui.add_space(8.);
        match self.page {
            0 => {
                ui.label("Describe your model");
                ui.add(
                    egui::TextEdit::multiline(&mut self.prompt)
                        .desired_width(f32::INFINITY)
                        .desired_rows(4)
                        .char_limit(500),
                );
                if primary(ui, "Generate model") {
                    self.generate()
                }
                ui.separator();
                ui.label("Try a starting point");
                for text in [
                    "Walnut reading chair",
                    "Coral marsh bird",
                    "Pine grove",
                    "Blue courier with hood",
                    "Yellow city bus",
                ] {
                    if ui.selectable_label(self.prompt == text, text).clicked() {
                        self.prompt = text.into()
                    }
                }
                ui.separator();
                ui.label("Open an asset");
                ui.add(
                    egui::TextEdit::singleline(&mut self.import)
                        .hint_text("GLB, OBJ or scene path"),
                );
                if ui.button("Open model").clicked() {
                    self.start(Action::Import(self.import.trim().into()))
                }
            }
            1 => {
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
                ui.checkbox(&mut self.cpu, "Use CPU renderer");
                if let Some(dir) = &self.dir
                    && ui.button("Copy render path").clicked()
                {
                    ui.ctx()
                        .copy_text(dir.join("render.png").display().to_string());
                    self.status = "Render path copied".into();
                }
                if primary(ui, "Render view") {
                    self.start(Action::View)
                }
            }
            3 => {
                ui.label("Drop a PNG or JPEG on the canvas to sample a finish.");
                ui.text_edit_singleline(&mut self.reference);
                if ui.button("Add reference").clicked() {
                    self.reference(&PathBuf::from(self.reference.trim()), ui.ctx())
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
                    ui.label(name);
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
                }
            }
            4 => {
                if self.chat_enabled {
                    ui.label("Only this conversation is sent to your configured provider.");
                    for [role, msg] in &self.conversation {
                        ui.strong(if role == "user" { "You" } else { "Assistant" });
                        ui.label(msg);
                    }
                    ui.add(
                        egui::TextEdit::multiline(&mut self.question)
                            .desired_rows(3)
                            .char_limit(2000),
                    );
                    if primary(ui, "Send message") && !self.question.trim().is_empty() {
                        self.conversation
                            .push(["user".into(), std::mem::take(&mut self.question)]);
                        if self.conversation.len() > 12 {
                            self.conversation.drain(..2);
                        }
                        self.start(Action::Chat(self.conversation.clone()))
                    }
                    if let Some([role, msg]) = self.conversation.last()
                        && role == "assistant"
                        && ui.button("Use as brief").clicked()
                    {
                        self.prompt = msg.clone();
                        self.page = 0
                    }
                } else {
                    ui.label("No chat provider configured.");
                    ui.label("Set BLESHY_CHAT_URL and BLESHY_CHAT_MODEL before launch. Use BLESHY_CHAT_KEY for a private credential.");
                }
            }
            5 => {
                ui.label("Local model files");
                ui.add(
                    egui::TextEdit::singleline(&mut self.pack_path).hint_text("Model directory"),
                );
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
                ui.text_edit_singleline(&mut self.python);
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
        Button::new(Text::new(label).strong().color(RAIL))
            .fill(ACCENT)
            .corner_radius(8),
    )
    .clicked()
}
impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        #[cfg(debug_assertions)]
        if self.task.is_none()
            && let Some(path) = std::env::var_os("BLESHY_STUDIO_SCREENSHOT")
        {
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
            C::from_rgb(245, 247, 250)
        } else {
            SHEET
        };
        let canvas = if light {
            C::from_rgb(230, 234, 240)
        } else {
            C::from_rgb(24, 28, 35)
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
                self.page = 3;
            }
        }
        egui::Panel::left("rail")
            .exact_size(82.)
            .resizable(false)
            .frame(Frame::NONE.fill(RAIL).inner_margin(7))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(7.);
                    let (rect, _) = ui.allocate_exact_size(vec2(44., 44.), egui::Sense::hover());
                    let p = ui.painter();
                    let c = rect.center();
                    p.rect_filled(rect, 14., ACCENT);
                    let logo = [
                        (-11., -8.),
                        (0., -14.),
                        (11., -8.),
                        (11., 7.),
                        (0., 14.),
                        (-11., 7.),
                        (-11., -8.),
                        (0., -1.),
                        (11., -8.),
                    ];
                    for pair in logo.windows(2) {
                        p.line_segment(
                            [
                                c + vec2(pair[0].0, pair[0].1),
                                c + vec2(pair[1].0, pair[1].1),
                            ],
                            egui::Stroke::new(2., RAIL),
                        );
                    }
                    p.line_segment(
                        [c - vec2(0., 1.), c + vec2(0., 14.)],
                        egui::Stroke::new(2., RAIL),
                    );
                    ui.add_space(17.);
                    for (i, name) in PAGE.iter().enumerate() {
                        let active = self.page == i;
                        let txt = Text::new(*name).size(12.).color(if active {
                            ACCENT
                        } else {
                            C::from_gray(205)
                        });
                        let item = Button::new(txt)
                            .fill(if active {
                                C::from_rgb(38, 62, 61)
                            } else {
                                RAIL
                            })
                            .corner_radius(9);
                        if ui.add_sized([76., 42.], item).clicked() {
                            self.page = i;
                            self.status.clear()
                        }
                        ui.add_space(3.);
                    }
                });
            });
        egui::Panel::top("title")
            .exact_size(53.)
            .frame(Frame::NONE.fill(sheet).inner_margin(13))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(Text::new("Bleshy").size(19.).strong());
                    ui.separator();
                    ui.label("Studio");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(if light { "Dark theme" } else { "Light theme" })
                            .clicked()
                        {
                            self.light = !light;
                            ctx.set_visuals(if self.light {
                                egui::Visuals::light()
                            } else {
                                egui::Visuals::dark()
                            });
                        }
                        if let Some(dir) = &self.dir {
                            if ui.button("Copy GLB path").clicked() {
                                ctx.copy_text(dir.join("model.glb").display().to_string());
                                self.status = "GLB path copied".into();
                            }
                            if ui.button("Copy scene path").clicked() {
                                ctx.copy_text(dir.join("scene.bscene.json").display().to_string());
                                self.status = "Scene path copied".into();
                            }
                        }
                        if !self.history.is_empty()
                            && self.task.is_none()
                            && ui.button("Previous").clicked()
                        {
                            let dir = self.history.pop().unwrap();
                            if let Err(e) = self.open(&dir, &ctx) {
                                self.status = e.to_string()
                            }
                        }
                    });
                });
            });
        let w = (ui.available_width() * 0.28).clamp(255., 328.);
        egui::Panel::right("tools")
            .exact_size(w)
            .resizable(false)
            .frame(Frame::NONE.fill(sheet).inner_margin(18))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 6.).max(120.));
                    ui.add_enabled_ui(self.task.is_none(), |ui| self.pane(ui));
                    if self.task.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Working");
                            if ui.button("Cancel").clicked() {
                                self.task = None;
                                self.status = "Cancelled".into();
                            }
                        });
                    } else if !self.status.is_empty() {
                        ui.separator();
                        ui.label(&self.status);
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(canvas).inner_margin(16))
            .show(ui, |ui| {
                let title = self.rev.as_ref().map_or("Workspace", |r| r.label.as_str());
                ui.label(
                    Text::new(title.chars().take(70).collect::<String>())
                        .strong()
                        .size(17.),
                );
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(self.rev.is_some() && self.task.is_none(), |ui| {
                        for (id, name) in [
                            ("three_quarter", "Studio"),
                            ("front", "Front"),
                            ("left", "Side"),
                            ("back", "Back"),
                            ("top", "Top"),
                        ] {
                            if ui.selectable_label(self.view == id, name).clicked() {
                                self.view = id.to_owned();
                                self.start(Action::View)
                            }
                        }
                    });
                });
                let size = vec2(
                    ui.available_width(),
                    (ui.available_height() - 36.).max(120.),
                );
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
                let paint = ui.painter_at(rect);
                for x in 0..(rect.width() / 28.) as usize {
                    for y in 0..(rect.height() / 28.) as usize {
                        paint.circle_filled(
                            rect.left_top() + vec2(12. + x as f32 * 28., 12. + y as f32 * 28.),
                            0.8,
                            if light {
                                C::from_gray(204)
                            } else {
                                C::from_gray(52)
                            },
                        );
                    }
                }
                if resp.hovered() {
                    self.zoom = (self.zoom
                        * ctx.input(|i| (i.smooth_scroll_delta.y * 0.002).exp()))
                    .clamp(0.5, 3.);
                }
                if let Some(tex) = &self.preview {
                    let area = egui::Rect::from_center_size(
                        rect.center(),
                        egui::Vec2::splat(size.min_elem() * self.zoom),
                    );
                    paint.image(
                        tex.id(),
                        area,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        C::WHITE,
                    );
                } else {
                    paint.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        if self.task.is_some() {
                            "Building preview…"
                        } else {
                            "Generate or drop a model here"
                        },
                        egui::FontId::proportional(18.),
                        ui.visuals().text_color(),
                    );
                }
                ui.horizontal(|ui| {
                    if let Some(rev) = &self.rev {
                        ui.small(format!(
                            "{} parts   /   {} triangles",
                            rev.parts.len(),
                            rev.triangles
                        ));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Fit").clicked() {
                            self.zoom = 1.
                        }
                        ui.add(egui::Slider::new(&mut self.zoom, 0.5..=3.).show_value(false));
                    });
                });
            });
    }
}
