use super::*;
use serde_json::Value;
const TOOLS: [usize; 8] = [0, 4, 1, 8, 2, 9, 7, 10];
fn icon(ui: &mut Ui, n: usize, active: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(36., 36.), egui::Sense::click());
    let p = ui.painter();
    let center = r.center();
    let motion = ui
        .ctx()
        .animate_bool_with_time(response.id, active || response.hovered(), 0.13);
    if motion > 0. {
        p.rect_filled(
            r,
            10.,
            if active {
                if ui.visuals().dark_mode {
                    C::from_rgb(48, 48, 56)
                } else {
                    C::from_rgb(210, 210, 219)
                }
            } else {
                if ui.visuals().dark_mode {
                    C::from_gray(53)
                } else {
                    C::from_gray(217)
                }
                .gamma_multiply(motion)
            },
        );
    }
    let stroke = egui::Stroke::new(
        1.6,
        match (ui.visuals().dark_mode, active) {
            (true, true) => ACCENT,
            (false, true) => RAIL,
            (true, false) => C::from_gray(184),
            _ => C::from_gray(85),
        },
    );
    let path = |v: &[(i8, i8)]| {
        for a in v.windows(2) {
            p.line_segment(
                [a[0], a[1]].map(|(x, y)| center + vec2(x as f32, y as f32)),
                stroke,
            );
        }
    };
    match n {
        0 => {
            path(&[
                (0, -10),
                (3, -3),
                (10, 0),
                (3, 3),
                (0, 10),
                (-3, 3),
                (-10, 0),
                (-3, -3),
                (0, -10),
            ]);
            path(&[(8, -10), (8, -5)]);
            path(&[(5, -8), (11, -8)]);
        }
        1 => {
            path(&[
                (-9, -5),
                (0, -10),
                (9, -5),
                (9, 5),
                (0, 10),
                (-9, 5),
                (-9, -5),
                (0, 0),
                (9, -5),
            ]);
            path(&[(0, 0), (0, 10)]);
        }
        4 => {
            path(&[
                (-9, -6),
                (-7, -8),
                (7, -8),
                (9, -6),
                (9, 4),
                (7, 6),
                (-2, 6),
                (-7, 10),
                (-7, 6),
                (-9, 4),
                (-9, -6),
            ]);
            path(&[(-5, -3), (5, -3)]);
            path(&[(-5, 1), (2, 1)]);
        }
        8 => {
            p.circle_stroke(center, 9., stroke);
            p.circle_filled(center - vec2(3., 3.), 3., stroke.color);
        }
        2 => {
            path(&[
                (-10, -6),
                (-5, -6),
                (-3, -9),
                (3, -9),
                (5, -6),
                (10, -6),
                (10, 7),
                (-10, 7),
                (-10, -6),
            ]);
            p.circle_stroke(center, 4., stroke);
        }
        9 => path(&[
            (-10, -7),
            (-3, -7),
            (0, -4),
            (10, -4),
            (10, 8),
            (-10, 8),
            (-10, -7),
        ]),
        7 => {
            path(&[(-7, -6), (-7, 6), (7, 6), (7, -6)]);
            for x in [-7., 7.] {
                p.circle_stroke(center + vec2(x, -7.), 3., stroke);
            }
        }
        _ => {
            for y in [-7, 0, 7] {
                let x = if y == 0 { 4. } else { -4. };
                path(&[(-10, y), (10, y)]);
                p.circle_filled(center + vec2(x, y as f32), 2.8, stroke.color);
            }
        }
    }
    response.on_hover_text(PAGE[n]).clicked()
}
impl Studio {
    pub(super) fn command(&mut self, v: Value) {
        self.start(Action::Command(v))
    }
    fn part_id(&self) -> Value {
        json!(
            self.rev
                .as_ref()
                .and_then(|r| r.parts.get(self.selected))
                .map(|p| &p.id)
        )
    }
    fn edit_cmd(&self, a: &str) -> Value {
        json!({"op":"edit_region","object_id":self.part_id(),"action":a,"face":self.viewport.face,"vertices":self.viewport.vertices,"amount":self.amount})
    }
    fn import_file(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Scene or model", &["glb", "obj", "json", "stl"])
            .pick_file()
        {
            self.start(Action::Import(p));
        }
    }
    fn export(&mut self, file: &str) {
        if let Some(dir) = &self.dir
            && let Some(path) = rfd::FileDialog::new().set_file_name(file).save_file()
        {
            let result = if file == "model.glb" {
                bleshy_io::copy_glb(&dir.join(file), &path).map_err(|e| e.to_string())
            } else {
                fs::copy(dir.join(file), path)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            };
            self.status = result.err().unwrap_or_else(|| "Saved a copy".into());
        }
    }
    fn travel(&mut self, ctx: &egui::Context, forward: bool) {
        if self.task.is_some() {
            return;
        }
        let stack = if forward {
            &mut self.redo
        } else {
            &mut self.history
        };
        if let Some(dir) = stack.pop() {
            let prev = self.dir.clone();
            match self.open(&dir, ctx, false) {
                Ok(()) => {
                    if let Some(p) = prev {
                        if forward {
                            self.history.push(p)
                        } else {
                            self.redo.push(p)
                        }
                    }
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }
    pub fn shell(&mut self, ui: &mut Ui, sheet: C, canvas: C) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().button_padding = vec2(7., 4.);
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        if ctx.memory(|m| m.focused().is_none()) {
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
                self.travel(&ctx, ctx.input(|i| i.modifiers.shift));
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
                self.export("scene.bscene.json");
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::O)) {
                self.import_file();
            }
        }
        egui::Panel::left("rail")
            .exact_size(52.)
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(if self.light {
                        C::from_rgb(240, 240, 244)
                    } else {
                        RAIL
                    })
                    .inner_margin(8),
            )
            .show(ui, |ui| {
                ui.add_space(4.);
                ui.image((self.brand.id(), vec2(36., 36.)))
                    .on_hover_text("Bleshy Studio");
                ui.add_space(14.);
                for n in TOOLS {
                    if n == 10 {
                        ui.add_space((ui.available_height() - 42.).max(0.));
                    }
                    if icon(ui, n, self.page == n) {
                        self.page = n;
                        self.sidebar = true;
                        self.status.clear();
                    }
                    ui.add_space(3.);
                }
            });
        egui::Panel::top("toolbar")
            .exact_size(42.)
            .frame(Frame::NONE.fill(sheet).inner_margin(7))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.menu_button("File", |ui| {
                        if ui.button("New project").clicked() && self.task.is_none() {
                            if let Some(p) = self.dir.take() {
                                self.history.push(p);
                            }
                            self.chat.reset();
                            self.rev = None;
                            self.preview = None;
                            self.prompt.clear();
                            self.viewport = Default::default();
                            self.viewport_engine.clear_caches();
                            self.redo.clear();
                            self.page = 0;
                            ui.close();
                        }
                        if ui.button("Open model…").clicked() {
                            self.import_file();
                            ui.close();
                        }
                        if ui.button("Save scene as…").clicked() {
                            self.export("scene.bscene.json");
                            ui.close();
                        }
                        if let Some(p) = &self.dir
                            && ui.button("Copy scene path").clicked()
                        {
                            ctx.copy_text(p.join("scene.bscene.json").display().to_string());
                            ui.close();
                        }
                    });
                    ui.menu_button("Edit", |ui| {
                        for (f, label) in [(false, "Undo"), (true, "Redo")] {
                            if ui.button(label).clicked() {
                                self.travel(&ctx, f);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("View", |ui| {
                        ui.checkbox(&mut self.sidebar, "Inspector");
                        if ui.checkbox(&mut self.viewport.grid, "Grid").changed() {
                            self.viewport.dirty = true;
                        }
                        ui.checkbox(&mut self.viewport.show_stats, "Viewport statistics");
                    });
                    ui.menu_button("Scene", |ui| {
                        for n in TOOLS {
                            if ui.button(PAGE[n]).clicked() {
                                self.page = n;
                                self.sidebar = true;
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Render", |ui| {
                        if ui.button("Render settings").clicked() {
                            self.page = 2;
                            self.sidebar = true;
                            ui.close();
                        }
                        if ui.button("Save PNG…").clicked() {
                            self.export("render.png");
                            ui.close();
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(!self.history.is_empty(), Button::new("Undo"))
                        .clicked()
                    {
                        self.travel(&ctx, false);
                    }
                    if ui
                        .add_enabled(!self.redo.is_empty(), Button::new("Redo"))
                        .clicked()
                    {
                        self.travel(&ctx, true);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                self.rev.is_some(),
                                Button::new(Text::new("Export GLB").color(if self.light {
                                    ACCENT
                                } else {
                                    RAIL
                                }))
                                .fill(if self.light {
                                    RAIL
                                } else {
                                    ACCENT
                                }),
                            )
                            .clicked()
                        {
                            self.export("model.glb");
                        }
                        if self.task.is_some() {
                            ui.spinner();
                            if ui.button("Cancel").clicked() {
                                self.task = None;
                                self.chat.sending = false;
                                self.status = "Cancelled".into();
                            }
                        } else if ui.available_width() > 115. {
                            ui.small(if self.dir.is_some() {
                                "Saved locally"
                            } else {
                                "New project"
                            });
                        }
                        if ui.available_width() > 155. {
                            ui.add(
                                egui::Label::new(
                                    Text::new(self.rev.as_ref().map_or("Untitled", |r| &r.label))
                                        .strong()
                                        .size(13.),
                                )
                                .truncate(),
                            );
                        }
                    });
                });
            });
        if self.sidebar {
            egui::Panel::right("inspector")
                .default_size(283.)
                .size_range(230.0..=390.)
                .resizable(true)
                .frame(
                    Frame::NONE
                        .fill(if self.page == 4 {
                            if self.light {
                                C::from_rgb(228, 232, 239)
                            } else {
                                RAIL
                            }
                        } else {
                            sheet
                        })
                        .inner_margin(13),
                )
                .show(ui, |ui| {
                    if self.page == 4 {
                        self.chat_pane(ui);
                        return;
                    }
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.set_min_width((ui.available_width() - 5.).max(180.));
                        if !self.status.is_empty() {
                            ui.label(&self.status);
                            ui.separator();
                        }
                        ui.add_enabled_ui(self.task.is_none() && self.proposal.is_none(), |ui| {
                            self.pane(ui, self.page)
                        });
                    });
                });
        }
        if self.rev.is_some() && ui.available_width() > 670. {
            egui::Panel::left("outliner")
                .default_size(186.)
                .size_range(150.0..=290.)
                .resizable(true)
                .frame(Frame::NONE.fill(sheet).inner_margin(10))
                .show(ui, |ui| self.tree(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(canvas).inner_margin(11))
            .show(ui, |ui| {
                if let Some((path,tex))=&self.proposal{
                    let dir=path.clone();let tex=tex.id();
                    ui.horizontal(|ui|{ui.strong("Proposed revision");
                        if ui.button("Accept").clicked(){
                            let prev=self.dir.clone();
                            match self.open(&dir,&ctx,true).and_then(|_|Ok(fs::write(dir.join("ready"),"")?)){
                                Ok(())=>{self.redo.clear();if let Some(p)=prev{self.history.push(p);}},
                                Err(e)=>self.status=e.to_string()
                            }
                        }
                        if ui.button("Reject").clicked(){self.proposal=None;self.pending=None;}
                    });
                    if self.proposal.is_some(){let side=ui.available_size().min_elem();ui.image((tex,vec2(side,side)));}
                    return;
                }
                if let Some(r) = &self.rev {
                    if self.page == 2 {
                        if let Some(tex) = &self.preview {
                            let side = ui.available_size().min_elem();
                            ui.centered_and_justified(|ui| ui.image((tex.id(), vec2(side, side))));
                        }
                    } else {
                        if self.viewport.show_stats {
                            ui.small(format!(
                                "{} parts   {} triangles",
                                r.parts.len(),
                                r.triangles
                            ));
                        }
                        let old = self.selected;
                        self.viewport.show(
                            ui,
                            &mut self.selected,
                            &mut self.viewport_engine,
                            &mut self.viewport_prefs,
                            &self.root,
                            self.light,
                        );
                        if let Some((tool,axis,d,local))=self.viewport.delta.take(){
                            use bleshy_math::{Vec3,Quat};
                            let (target,mut t)=self.viewport.target(self.selected);
                            {
                                let a=[Vec3::X,Vec3::Y,Vec3::Z][axis];
                                match tool{
                                    0=>t.translation+=if local{t.rotation*a*d}else{a*d},
                                    1=>{let q=Quat::from_axis_angle(a,d);t.rotation=if local{t.rotation*q}else{q*t.rotation};}
                                    _=>t.scale[axis]*=(1.+d).max(0.01)
                                }
                                self.command(json!({"op":"transform_object","object_id":target,"transform":t}));
                            }
                        }
                        if old != self.selected {
                            self.pending = None;
                            self.shift = [0.; 3];
                            self.scale = 1.;
                        }
                    }
                } else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() * 0.38);
                        ui.heading("Start a new scene");
                        ui.label("Describe a model or drop an asset here.");
                        if ui.button("Open model…").clicked() {
                            self.import_file();
                        }
                    });
                }
            });
    }
    fn tree(&mut self, ui: &mut Ui) {
        ui.label(Text::new("Scene").strong());
        ui.add(egui::TextEdit::singleline(&mut self.viewport.search).hint_text("Filter objects"));
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Isolate").clicked() {
                self.viewport.hidden = (0..self.rev.as_ref().unwrap().parts.len())
                    .filter(|i| *i != self.selected)
                    .collect();
                self.viewport.dirty = true;
            }
            if ui.small_button("Reveal all").clicked() {
                self.viewport.hidden.clear();
                self.viewport.dirty = true;
            }
        });
        let query = self.viewport.search.to_lowercase();
        let mut cmd = None;
        egui::ScrollArea::vertical().show(ui,|ui|{let parts=&self.rev.as_ref().unwrap().parts;
let mut sections=std::collections::BTreeMap::new();
for(i,o)in parts.iter().enumerate().filter(|(_,o)|o.name.to_lowercase().contains(&query)){
let path=o.name.rsplit_once('/').map_or("Objects",|(p,_)|p);
sections.entry(path).or_insert_with(Vec::new).push((i,o));
}
for(path,items)in sections{
egui::CollapsingHeader::new(path.strip_prefix("Subject/").unwrap_or(path)).default_open(!query.is_empty()||parts.len()<60||items.iter().any(|(i,_)|*i==self.selected)).show(ui,|ui|{
for (i,o) in items{
 ui.horizontal(|ui|{let mut visible=!self.viewport.hidden.contains(&i);
 if ui.checkbox(&mut visible,"").changed(){if visible{self.viewport.hidden.remove(&i);}else{self.viewport.hidden.insert(i);}self.viewport.dirty=true;}
 let label=o.name.rsplit('/').next().unwrap().replace('_'," ");
 let r=ui.selectable_label(self.selected==i&&self.viewport.picked,if self.viewport.locked.contains(&i){format!("• {label}")}else{label});
 if r.clicked(){self.selected=i;self.viewport.picked=true;self.viewport.dirty=true;self.viewport.vertices.clear();self.viewport.face=0;self.pending=None;self.shift=[0.;3];self.scale=1.;}
 r.context_menu(|ui|{for a in ["duplicate",if self.viewport.locked.contains(&i){"unlock"}else{"lock"}]{if ui.button(a).clicked(){cmd=Some(json!({"op":"edit_region","object_id":o.id,"action":a,"amount":0.1}));ui.close();}}});
 });}
 });}});
        if let Some(v) = cmd {
            self.command(v);
        }
    }

    pub fn model(&mut self, ui: &mut Ui) {
        if self.rev.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, l) in ["Object", "Vertex", "Edge", "Face"].iter().enumerate() {
                if ui
                    .selectable_value(&mut self.viewport.mode, i, *l)
                    .clicked()
                {
                    self.viewport.vertices.clear();
                    self.viewport.dirty = true;
                }
            }
        });
        let id = self.part_id();
        if self.viewport.mode > 0 {
            ui.small("Pick a component in the viewport");
            ui.add(egui::Slider::new(&mut self.amount, 0.001..=0.45).text("Amount"));
            if !self.viewport.vertices.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for a in ["move_x", "move_y", "move_z", "inset", "extrude", "merge"] {
                        if (a == "merge" && self.viewport.mode != 2)
                            || (matches!(a, "inset" | "extrude") && self.viewport.mode != 3)
                        {
                            continue;
                        }
                        if ui.button(a).clicked() {
                            self.command(self.edit_cmd(a));
                        }
                    }
                });
            }
        }
        ui.horizontal_wrapped(|ui| {
            for a in [
                "duplicate",
                "normals",
                if self.viewport.locked.contains(&self.selected) {
                    "unlock"
                } else {
                    "lock"
                },
            ] {
                if ui.button(a).clicked() {
                    self.command(self.edit_cmd(a));
                }
            }
        });
        ui.collapsing("Relationships and booleans",|ui|{
            let parts=&self.rev.as_ref().unwrap().parts;
            egui::ComboBox::from_id_salt("target").selected_text(&parts[self.second].name).show_ui(ui,|ui|{
                for (i,obj) in parts.iter().enumerate(){ui.selectable_value(&mut self.second,i,&obj.name);}
            });
            let target=parts[self.second].id.clone();
            if ui.button("Detach from parent").clicked(){self.command(json!({"op":"set_parent","object_id":id,"parent_id":null}));}
            if self.second!=self.selected{
                if ui.button("Parent to target").clicked(){self.command(json!({"op":"set_parent","object_id":id,"parent_id":target}));}
                ui.horizontal_wrapped(|ui|{for op in ["union","difference","intersection"]{if ui.button(op).clicked(){self.command(json!({"op":"boolean_op","operation":op,"name":"Boolean","lhs_object":id,"rhs_object":target}));}}});
            }
        });
        ui.collapsing("Modifiers", |ui| {
            for (label, m) in [
                ("Bevel", json!({"kind":"bevel","width":0.014,"segments":2})),
                (
                    "Mirror X",
                    json!({"kind":"mirror","axis":"x","merge":false,"weld":false}),
                ),
                (
                    "Array",
                    json!({"kind":"array","count":3,"offset":[0.5,0.,0.]}),
                ),
            ] {
                if ui.button(label).clicked() {
                    self.command(
                        json!({"op":"add_modifier","object_id":id,"name":label,"modifier":m}),
                    );
                }
            }
            if ui.button("Apply stack").clicked() {
                self.command(json!({"op":"apply_modifiers","object_id":id}));
            }
            if ui.button("Subdivide").clicked() {
                self.command(json!({"op":"subdivide","object_id":id,"levels":1}));
            }
        });
        self.region(ui);
        ui.separator();
    }
    pub fn finish(&self) -> Value {
        json!({"op":"finish_part","object_id":self.part_id(),"color":self.tint,"metallic":self.metallic,"roughness":self.roughness,"emission":self.emission,"opacity":self.opacity,"normal":self.normal,"albedo":self.albedo})
    }
    pub fn material(&mut self, ui: &mut Ui) {
        if let Some(r) = &self.rev {
            ui.label(&r.parts[self.selected].name);
        } else {
            ui.label("Select a model first.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (name, c, m, r) in [
                ("Brass", "#CB994D", 0.9, 0.32),
                ("Ceramic", "#EEE8DB", 0., 0.16),
                ("Graphite", "#333940", 0.38, 0.56),
                ("Copper", "#B56142", 0.96, 0.26),
            ] {
                if ui.button(name).clicked() {
                    self.tint = c.into();
                    self.metallic = m;
                    self.roughness = r;
                }
            }
        });
        ui.horizontal(|ui| {
            let mut rgb = egui::Color32::from_hex(&self.tint)
                .unwrap_or(C::GRAY)
                .to_array();
            if ui.color_edit_button_srgba_unmultiplied(&mut rgb).changed() {
                self.tint = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
            }
            ui.text_edit_singleline(&mut self.tint);
        });
        ui.add(egui::Slider::new(&mut self.metallic, 0.0..=1.).text("Metallic"));
        ui.add(egui::Slider::new(&mut self.roughness, 0.02..=1.).text("Roughness"));
        ui.add(egui::Slider::new(&mut self.opacity, 0.0..=1.).text("Opacity"));
        ui.add(egui::Slider::new(&mut self.emission, 0.0..=5.).text("Emission"));
        for (label, slot) in [
            ("Base map", &mut self.albedo),
            ("Normal map", &mut self.normal),
        ] {
            ui.horizontal(|ui| {
                if ui.button(label).clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Image", &["png", "jpg", "jpeg"])
                        .pick_file()
                {
                    *slot = Some(p);
                }
                if let Some(p) = slot {
                    ui.small(p.file_name().unwrap_or_default().to_string_lossy());
                    if ui.small_button("Remove").clicked() {
                        *slot = None;
                    }
                }
            });
        }
        if primary(ui, "Apply to selected part") {
            self.command(self.finish());
        }
        self.region(ui);
    }
    pub fn region(&mut self, ui: &mut Ui) {
        self.quality_override(ui);
        let Some(rev) = &self.rev else {
            return;
        };
        ui.separator();
        ui.strong("Local edit");
        if rev.environment.is_some() {
            ui.label("Scene edits include more space, desk by window, metal furniture or nighttime lighting.");
        }
        ui.label(&rev.parts[self.selected].name);
        if self.viewport.locked.contains(&self.selected) {
            ui.label("Region locked");
            return;
        }
        if ui
            .add(egui::TextEdit::singleline(&mut self.edit).hint_text("Make this brushed brass"))
            .changed()
        {
            self.pending = None;
        }
        if ui.button("Review change").clicked() {
            let s = self.edit.to_lowercase();
            let id = self.part_id();
            self.pending = if rev.environment.is_some()
                && [
                    "spacious",
                    "window",
                    "metal",
                    "night",
                    "day",
                    "clutter",
                    "add ",
                    "larger desk",
                ]
                .iter()
                .any(|k| s.contains(k))
            {
                Some(json!({"op":"refine_scene","root_id":rev.environment,"intent":s}))
            } else if s.contains("brass") {
                Some(
                    json!({"op":"define_and_assign_material","name":"Brushed brass","object_id":id,"base_color_hex":"#CF994E","metallic":0.94,"roughness":0.38}),
                )
            } else if s.contains("thick") || s.contains("larger") {
                let mut t = rev.parts[self.selected].transform.clone();
                for i in [0, 2] {
                    t["scale"][i] = json!(t["scale"][i].as_f64().unwrap_or(1.) * 1.15);
                }
                Some(json!({"op":"transform_object","object_id":id,"transform":t}))
            } else if s.contains("support") || s.contains("leg") {
                Some(self.edit_cmd("supports"))
            } else if s.contains("bevel") {
                Some(
                    json!({"op":"add_modifier","object_id":id,"name":"Edge finish","modifier":{"kind":"bevel","width":0.01,"segments":2}}),
                )
            } else {
                self.status = "Try brass, thicker, bevel or rebuild supports.".into();
                None
            };
        }
        if let Some(v) = self.pending.clone() {
            ui.label(match v["op"].as_str() {
                Some("refine_scene") => "Preview changes to the environment",
                Some("edit_region") => "Infer missing contacts for an upright four-support form",
                Some("transform_object") => "Increase X and Z scale by 15%",
                Some("add_modifier") => "Bevel all edges of selected part",
                _ => "Replace finish with brushed brass",
            });
            ui.horizontal(|ui| {
                if ui.button("Preview").clicked() {
                    self.command(v);
                }
                if ui.button("Reject").clicked() {
                    self.pending = None;
                }
            });
        }
    }
    pub fn assets(&mut self, ui: &mut Ui) {
        if ui.button("Import model…").clicked() {
            self.import_file();
        }
        ui.label("Recent revisions");
        ui.text_edit_singleline(&mut self.viewport.search);
        let mut open = None;
        for dir in self.history.iter().rev().take(40) {
            if let Ok(rev) = worker::read_revision(dir)
                && rev
                    .label
                    .to_lowercase()
                    .contains(&self.viewport.search.to_lowercase())
            {
                if !self.thumbnails.contains_key(dir)
                    && self.thumbnails.len() < 40
                    && let Ok(img) = image::open(dir.join("render.png"))
                {
                    let thumb = img.thumbnail(80, 80).to_rgba8();
                    self.thumbnails.insert(
                        dir.clone(),
                        ui.ctx().load_texture(
                            "thumbnail",
                            egui::ColorImage::from_rgba_unmultiplied(
                                [thumb.width() as usize, thumb.height() as usize],
                                thumb.as_raw(),
                            ),
                            Default::default(),
                        ),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(t) = self.thumbnails.get(dir) {
                        ui.image((t.id(), vec2(48., 48.)));
                    }
                    if ui.button(rev.label).clicked() {
                        open = Some(dir.clone());
                    }
                });
            }
        }
        if let Some(p) = open {
            self.start(Action::Import(p.join("scene.bscene.json")));
        }
    }
    pub fn settings(&mut self, ui: &mut Ui) {
        if ui.checkbox(&mut self.light, "Light appearance").changed() {
            theme(ui.ctx(), self.light);
            self.viewport.dirty = true;
            let path = self.root.join("light");
            if self.light {
                let _ = fs::write(path, "");
            } else {
                let _ = fs::remove_file(path);
            }
        }
        self.viewport.dirty |= ui
            .add(egui::Slider::new(&mut self.viewport.light, 0.45..=1.8).text("Studio light"))
            .changed();
        ui.checkbox(&mut self.viewport.show_stats, "Viewport statistics");
        ui.separator();
        ui.strong("Viewport rendering");
        let mut vp_changed = false;
        ui.horizontal_wrapped(|ui| {
            for preset in viewport::prefs::ViewportQualityPreset::ALL {
                if ui
                    .selectable_label(self.viewport_prefs.preset == preset, preset.label())
                    .on_hover_text(preset.description())
                    .clicked()
                {
                    self.viewport_prefs.apply_preset(preset);
                    vp_changed = true;
                }
            }
        });
        vp_changed |= ui
            .checkbox(&mut self.viewport_prefs.msaa_4x, "4x MSAA antialiasing")
            .changed();
        vp_changed |= ui
            .checkbox(&mut self.viewport_prefs.shadows, "PCF directional shadows")
            .changed();
        ui.add_enabled_ui(self.viewport_prefs.shadows, |ui| {
            vp_changed |= ui
                .checkbox(
                    &mut self.viewport_prefs.ground_shadows,
                    "Studio floor shadow",
                )
                .changed();
        });
        vp_changed |= ui
            .checkbox(&mut self.viewport_prefs.ssao, "Ambient occlusion (SSAO)")
            .changed();
        vp_changed |= ui
            .checkbox(&mut self.viewport_prefs.bloom, "Subtle HDR bloom")
            .changed();
        vp_changed |= ui
            .checkbox(
                &mut self.viewport_prefs.adaptive_resolution,
                "Adaptive resolution while moving",
            )
            .changed();
        ui.horizontal(|ui| {
            ui.label("Backdrop");
            egui::ComboBox::from_id_salt("settings_vp_backdrop")
                .width(134.)
                .selected_text(self.viewport_prefs.backdrop.label())
                .show_ui(ui, |ui| {
                    for style in viewport::prefs::ViewportBackdrop::ALL {
                        vp_changed |= ui
                            .selectable_value(
                                &mut self.viewport_prefs.backdrop,
                                style,
                                style.label(),
                            )
                            .changed();
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("Tone map");
            egui::ComboBox::from_id_salt("settings_vp_tonemap")
                .width(134.)
                .selected_text(self.viewport_prefs.tonemap.label())
                .show_ui(ui, |ui| {
                    for tm in viewport::prefs::ViewportToneMap::ALL {
                        vp_changed |= ui
                            .selectable_value(&mut self.viewport_prefs.tonemap, tm, tm.label())
                            .changed();
                    }
                });
        });
        vp_changed |= ui
            .checkbox(
                &mut self.viewport_prefs.force_cpu,
                "Use CPU viewport fallback",
            )
            .on_hover_text("Disable GPU wgpu viewport rendering and use pure-Rust CPU PBR instead")
            .changed();
        ui.small(format!(
            "Active backend: {} ({})",
            self.viewport_engine.backend_label(),
            self.viewport_engine.adapter_name()
        ));
        if vp_changed {
            self.viewport_prefs.save(&self.root);
            self.viewport.dirty = true;
        }
        ui.separator();
        self.provider_settings(ui);
        ui.separator();
        ui.collapsing("Model packs", |ui| self.pane(ui, 5));
        ui.collapsing("MCP", |ui| self.pane(ui, 6));
    }
}
