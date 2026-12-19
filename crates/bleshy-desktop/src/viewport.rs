use super::*;
use bleshy_math::{Quat, Vec3};
use serde_json::Value;
#[derive(Default)]
struct PartMesh {
    targets: Vec<(String, Value, bleshy_math::Transform)>,
    points: Vec<Vec3>,
    normals: Vec<Vec3>,
    faces: Vec<Vec<u32>>,
    color: [u8; 3],
    editable: bool,
}
#[derive(Default)]
pub struct View {
    target: usize,
    tool: usize,
    snap: bool,
    local: bool,
    drag: Option<(usize, egui::Vec2, f32)>,
    pub delta: Option<(usize, usize, f32, bool)>,
    meshes: Vec<PartMesh>,
    center: Vec3,
    radius: f32,
    yaw: f32,
    pitch: f32,
    pan: egui::Vec2,
    zoom: f32,
    pub hidden: std::collections::HashSet<usize>,
    pub locked: std::collections::HashSet<usize>,
    pub mode: usize,
    pub face: usize,
    pub vertices: Vec<u32>,
    pub dirty: bool,
    pub ortho: bool,
    pub grid: bool,
    pub shade: usize,
    pub light: f32,
    pub search: String,
    pub show_stats: bool,
    pub ms: f32,
    tex: Option<TextureHandle>,
    hits: Vec<(usize, usize)>,
    size: [usize; 2],
    proj: Vec<Vec<Vec3>>,
    hover: Option<usize>,
    pub picked: bool,
}
impl View {
    pub fn inherit(&mut self, old: &Self) {
        self.center = old.center;
        self.radius = old.radius;
        self.pan = old.pan;
        self.zoom = old.zoom;
        self.yaw = old.yaw;
        self.pitch = old.pitch;
        self.grid = old.grid;
        self.shade = old.shade;
        self.ortho = old.ortho;
        self.light = old.light;
        self.show_stats = old.show_stats;
        self.snap = old.snap;
        self.local = old.local;
        self.tool = old.tool;
        self.target = old.target;
    }
    pub fn load(&mut self, path: &Path, rev: &Revision) -> Result<()> {
        let mut s = bleshy_io::load_native_scene(path, &worker::limits())?;
        s.update_world_transforms();
        self.meshes.clear();
        self.locked.clear();
        self.hidden.clear();
        self.face = 0;
        self.vertices.clear();
        self.picked = false;
        self.hover = None;
        for (i, part) in rev.parts.iter().enumerate() {
            let id = serde_json::from_value(json!(part.id))?;
            let rm = s
                .resolve_object_render_mesh(id, &worker::limits())?
                .ok_or("Empty object")?;
            let o = &s.objects[&id];
            if o.metadata.contains_key("locked") {
                self.locked.insert(i);
            }
            if !o.visible {
                self.hidden.insert(i);
            }
            let mut mesh = PartMesh::default();
            let mut ancestor = Some(id);
            while let Some(k) = ancestor {
                let node = &s.objects[&k];
                if node.metadata.contains_key("locked") {
                    self.locked.insert(i);
                }
                mesh.targets.push((
                    node.name.rsplit('/').next().unwrap_or("Object").to_string(),
                    json!(k),
                    node.local_transform,
                ));
                ancestor = node.parent;
                if mesh.targets.len() > s.objects.len() {
                    return Err("Cyclic scene".into());
                }
            }
            if let Some(em) = s.meshes[&o.mesh.unwrap()]
                .editable
                .as_ref()
                .filter(|_| o.modifiers.is_empty())
            {
                mesh.points = em
                    .vertices
                    .iter()
                    .map(|v| o.world_matrix.transform_point3(v.position))
                    .collect();
                mesh.faces = em.faces.iter().map(|f| f.vertices.clone()).collect();
                mesh.editable = true;
            } else {
                mesh.points = rm
                    .positions
                    .iter()
                    .map(|p| o.world_matrix.transform_point3(*p))
                    .collect();
                mesh.faces = rm.indices.chunks_exact(3).map(|v| v.to_vec()).collect();
            }
            let normal_matrix = o.world_matrix.inverse().transpose();
            if mesh.editable {
                let em = s.meshes[&o.mesh.unwrap()].editable.as_ref().unwrap();
                mesh.normals = em
                    .vertices
                    .iter()
                    .map(|v| {
                        normal_matrix
                            .transform_vector3(v.normal.unwrap_or_default())
                            .normalize_or_zero()
                    })
                    .collect();
            } else if rm.normals.len() == mesh.points.len() {
                mesh.normals = rm
                    .normals
                    .iter()
                    .map(|v| normal_matrix.transform_vector3(*v).normalize_or_zero())
                    .collect();
            }
            mesh.color = o
                .material_overrides
                .get(&0)
                .and_then(|id| s.materials.resolve(*id).ok())
                .map(|m| {
                    let c = m.base_color.to_srgb_u8();
                    [c.r, c.g, c.b]
                })
                .unwrap_or([190, 194, 202]);
            self.meshes.push(mesh);
        }
        self.yaw = -0.57;
        self.pitch = 0.29;
        self.grid = true;
        self.light = 1.;
        self.frame(None);
        Ok(())
    }
    pub fn benchmark(&mut self, ctx: &egui::Context) -> Vec<f32> {
        self.size = [800, 600];
        let current = self.yaw;
        let mut results = vec![];
        for i in 0..12 {
            self.yaw = current + i as f32 * 0.23;
            self.raster(ctx, 0);
            results.push(self.ms);
        }
        self.yaw = current;
        self.dirty = true;
        results
    }
    pub fn frame(&mut self, only: Option<usize>) {
        let mut a = Vec3::splat(f32::INFINITY);
        let mut b = -a;
        for (i, m) in self.meshes.iter().enumerate() {
            if only.is_some_and(|j| i != j) || self.hidden.contains(&i) {
                continue;
            }
            for &p in &m.points {
                a = a.min(p);
                b = b.max(p);
            }
        }
        if a.is_finite() {
            self.center = (a + b) * 0.5;
            self.radius = (b - a).max_element().max(0.001) * 0.5;
        }
        self.zoom = 1.;
        self.pan = egui::Vec2::ZERO;
        self.dirty = true;
    }
    fn raster(&mut self, ctx: &egui::Context, selected: usize) {
        let start = std::time::Instant::now();
        let [w, h] = self.size;
        let rot = Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
        let mut image = egui::ColorImage::filled([w, h], C::TRANSPARENT);
        self.hits.clear();
        self.hits.resize(w * h, (usize::MAX, 0));
        let mut depth = vec![f32::NEG_INFINITY; w * h];
        self.proj.clear();
        for (i, m) in self.meshes.iter().enumerate() {
            let pts: Vec<_> = m
                .points
                .iter()
                .map(|p| {
                    let v = rot * (*p - self.center) / self.radius;
                    let k = w.min(h) as f32 * 0.33 * self.zoom
                        / if self.ortho {
                            1.
                        } else {
                            (1. - v.z * 0.16).max(0.2)
                        };
                    Vec3::new(
                        w as f32 * 0.5 + v.x * k + self.pan.x,
                        h as f32 * 0.5 - v.y * k + self.pan.y,
                        v.z,
                    )
                })
                .collect();
            if !self.hidden.contains(&i) {
                for (j, f) in m.faces.iter().enumerate() {
                    for t in 2..f.len() {
                        let [a, b, c] = [f[0], f[t - 1], f[t]].map(|v| pts[v as usize]);
                        let l = a.min(b).min(c);
                        let r = a.max(b).max(c);
                        let u = b - a;
                        let v = c - a;
                        let d = u.x * v.y - v.x * u.y;
                        if d.abs() < 0.001 {
                            continue;
                        }
                        let n = rot
                            * ((m.points[f[t - 1] as usize] - m.points[f[0] as usize])
                                .cross(m.points[f[t] as usize] - m.points[f[0] as usize]))
                            .normalize_or_zero();
                        let shades = [f[0], f[t - 1], f[t]].map(|idx| {
                            let normal = m.normals.get(idx as usize).map_or(n, |v| rot * *v);
                            let normal = if normal.length_squared() < 0.5 {
                                n
                            } else {
                                normal
                            };
                            (0.49
                                + 0.49 * normal.dot(Vec3::new(-0.42, 0.68, 0.6)).max(0.)
                                + 0.13 * normal.y
                                + 0.08 * normal.z.abs())
                                * self.light
                        });
                        let base = if self.shade == 1 {
                            [192, 196, 202]
                        } else {
                            m.color
                        };
                        let highlight =
                            self.picked && i == selected && self.mode > 0 && self.face == j;
                        for y in l.y as usize..(r.y.ceil() as usize).min(h) {
                            for x in l.x as usize..(r.x.ceil() as usize).min(w) {
                                let dx = x as f32 + 0.5 - a.x;
                                let dy = y as f32 + 0.5 - a.y;
                                let s = (dx * v.y - dy * v.x) / d;
                                let q = (dy * u.x - dx * u.y) / d;
                                if s < 0. || q < 0. || s + q > 1. {
                                    continue;
                                }
                                let z = a.z + s * u.z + q * v.z;
                                let index = y * w + x;
                                if z > depth[index] {
                                    depth[index] = z;
                                    self.hits[index] = (i, j);
                                    image.pixels_mut()[index] =
                                        if self.shade == 2 && s.min(q).min(1. - s - q) > 0.035 {
                                            C::from_black_alpha(70)
                                        } else if highlight {
                                            ACCENT
                                        } else {
                                            let k = shades[0] * (1. - s - q)
                                                + shades[1] * s
                                                + shades[2] * q;
                                            let [r, g, b] = base.map(|x| (x as f32 * k) as u8);
                                            C::from_rgb(r, g, b)
                                        };
                                }
                            }
                        }
                    }
                }
            }
            self.proj.push(pts);
        }
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let k = y * w + x;
                let id = self.hits[k].0;
                if (self.picked && id == selected || Some(id) == self.hover)
                    && [k - 1, k + 1, k - w, k + w]
                        .iter()
                        .any(|n| self.hits[*n].0 != id)
                {
                    image.pixels_mut()[k] = if id == selected {
                        ACCENT
                    } else {
                        C::LIGHT_GRAY
                    };
                }
            }
        }
        if let Some(tex) = &mut self.tex {
            tex.set(image, Default::default());
        } else {
            self.tex = Some(ctx.load_texture("viewport", image, Default::default()));
        }
        self.dirty = false;
        self.ms = start.elapsed().as_secs_f32() * 1000.;
    }
    pub fn target(&self, selected: usize) -> (Value, bleshy_math::Transform) {
        let v = &self.meshes[selected].targets;
        let (_, id, t) = &v[self.target.min(v.len() - 1)];
        (id.clone(), *t)
    }
    pub fn show(&mut self, ui: &mut Ui, selected: &mut usize) {
        ui.horizontal_wrapped(|ui| {
            for (name, y, p) in [
                ("Orbit", -0.57, 0.29),
                ("Front", 0., 0.),
                ("Side", -std::f32::consts::FRAC_PI_2, 0.),
                ("Rear", std::f32::consts::PI, 0.),
                ("Top", 0., std::f32::consts::FRAC_PI_2),
            ] {
                if ui.small_button(name).clicked() {
                    self.yaw = y;
                    self.pitch = p;
                    self.dirty = true;
                }
            }
            if ui
                .button(if self.ortho { "Ortho" } else { "Perspective" })
                .clicked()
            {
                self.ortho = !self.ortho;
                self.dirty = true;
            }
            if ui.button("Fit").clicked() {
                self.frame(None);
            }
            if ui.button("Focus").clicked() {
                self.frame(Some(*selected));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (i, l) in ["Material", "Solid", "Wire"].iter().enumerate() {
                self.dirty |= ui.selectable_value(&mut self.shade, i, *l).changed();
            }
            ui.checkbox(&mut self.grid, "Grid");
        });
        if self.picked && self.mode == 0 {
            ui.horizontal_wrapped(|ui| {
                let targets = &self.meshes[*selected].targets;
                self.target = self.target.min(targets.len() - 1);
                if targets.len() > 1 {
                    egui::ComboBox::from_id_salt("transform_scope")
                        .width(114.)
                        .selected_text(if self.target == 0 {
                            "Part"
                        } else {
                            &targets[self.target].0
                        })
                        .show_ui(ui, |ui| {
                            for (i, (name, _, _)) in targets.iter().enumerate() {
                                ui.selectable_value(
                                    &mut self.target,
                                    i,
                                    if i == 0 { "Part" } else { name.as_str() },
                                );
                            }
                        })
                        .response
                        .on_hover_text("Transform the part, its group or the whole model");
                }
                for (n, l) in ["Move", "Rotate", "Scale"].iter().enumerate() {
                    ui.selectable_value(&mut self.tool, n, *l);
                }
                ui.checkbox(&mut self.local, "Local axes");
                ui.checkbox(&mut self.snap, "Snap");
            });
        }
        let (rect, response) = ui.allocate_exact_size(
            ui.available_size().max(vec2(4., 4.)),
            egui::Sense::click_and_drag(),
        );
        let size = [
            rect.width().min(1500.) as usize,
            rect.height().min(1200.) as usize,
        ];
        if self.size != size {
            self.size = size;
            self.dirty = true;
        }
        if response.dragged() && self.drag.is_none() {
            let delta = ui.input(|i| i.pointer.delta());
            if response.dragged_by(egui::PointerButton::Secondary)
                || ui.input(|i| i.modifiers.shift)
            {
                self.pan += delta;
            } else {
                self.yaw += delta.x * 0.009;
                self.pitch = (self.pitch + delta.y * 0.009).clamp(-1.57, 1.57);
            }
            self.dirty = true;
        }
        if response.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0. {
                self.zoom = (self.zoom * (d * 0.003).exp()).clamp(0.1, 12.);
                self.dirty = true;
            }
        }
        if self.dirty || self.tex.is_none() {
            self.raster(ui.ctx(), *selected);
        }
        let p = ui.painter_at(rect);
        if self.grid {
            let col = ui.visuals().text_color().gamma_multiply(0.095);
            for i in -30..31 {
                let c = rect.center() + self.pan;
                let offset = i as f32 * 32. * self.zoom.sqrt();
                p.line_segment(
                    [c + vec2(offset, -1200.), c + vec2(offset, 1200.)],
                    (0.7, col),
                );
                p.line_segment(
                    [c + vec2(-1600., offset), c + vec2(1600., offset)],
                    (0.7, col),
                );
            }
        }
        p.image(
            self.tex.as_ref().unwrap().id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            C::WHITE,
        );
        if self.picked
            && self.mode == 0
            && !self.hidden.contains(selected)
            && !self.locked.contains(selected)
        {
            let orientation = self.target(*selected).1.rotation;
            let points = &self.proj[*selected];
            let c = points.iter().copied().sum::<Vec3>() / points.len().max(1) as f32;
            let origin =
                rect.min + vec2(c.x, c.y) * rect.size() / vec2(size[0] as f32, size[1] as f32);
            let rot = Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
            for (i, (axis, col)) in [
                (Vec3::X, C::LIGHT_RED),
                (Vec3::Y, ACCENT),
                (Vec3::Z, C::LIGHT_BLUE),
            ]
            .into_iter()
            .enumerate()
            {
                let v = rot * if self.local { orientation * axis } else { axis };
                let dir = vec2(v.x, -v.y).normalized();
                let tip = origin + dir * 51.;
                p.line_segment([origin, tip], (2.4, col));
                p.circle_filled(tip, 6., col);
                if response.drag_started_by(egui::PointerButton::Primary)
                    && ui
                        .input(|i| i.pointer.press_origin())
                        .is_some_and(|a| a.distance(tip) < 13.)
                {
                    self.drag = Some((i, dir, 0.));
                }
            }
            if let Some((index, dir, amount)) = &mut self.drag {
                *amount += ui.input(|i| i.pointer.delta()).dot(*dir);
                let step = if self.tool == 1 {
                    std::f32::consts::PI / 12.
                } else {
                    0.05
                };
                let mut d = *amount
                    * if self.tool == 0 {
                        self.radius / (size[0].min(size[1]) as f32 * 0.33 * self.zoom)
                    } else {
                        0.01
                    };
                if self.snap {
                    d = (d / step).round() * step;
                }
                p.text(
                    origin + vec2(10., 10.),
                    egui::Align2::LEFT_TOP,
                    format!("{d:.3}"),
                    egui::FontId::monospace(13.),
                    ACCENT,
                );
                if response.drag_stopped() {
                    self.delta = Some((self.tool, *index, d, self.local));
                    self.drag = None;
                }
            }
        }
        let mut hover = None;
        if let Some(pos) = response.hover_pos() {
            let v = (pos - rect.min) / rect.size() * vec2(size[0] as f32, size[1] as f32);
            if let Some(&(i, j)) = self
                .hits
                .get(v.x as usize + size[0] * v.y as usize)
                .filter(|(i, _)| *i != usize::MAX)
            {
                hover = Some(i);
                if response.clicked() {
                    *selected = i;
                    self.target = 0;
                    self.picked = true;
                    self.face = j;
                    self.dirty = true;
                    self.vertices.clear();
                    let m = &self.meshes[i];
                    if m.editable {
                        let f = &m.faces[j];
                        let pt = |k: u32| {
                            let a = self.proj[i][k as usize];
                            vec2(a.x, a.y)
                        };
                        let mut best = f32::INFINITY;
                        for k in 0..f.len() {
                            let a = f[k];
                            let b = f[(k + 1) % f.len()];
                            let ab = pt(b) - pt(a);
                            let d = if self.mode == 2 {
                                (pt(a)
                                    + ab * ((v - pt(a)).dot(ab) / ab.length_sq().max(0.0001))
                                        .clamp(0., 1.)
                                    - v)
                                    .length()
                            } else {
                                (pt(a) - v).length()
                            };
                            if d < best {
                                best = d;
                                self.vertices = match self.mode {
                                    1 => vec![a],
                                    2 => vec![a, b],
                                    3 => f.clone(),
                                    _ => vec![],
                                };
                            }
                        }
                    }
                }
            }
        }
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
            ui.ctx().request_repaint();
        }
        if self.picked && self.mode > 0 {
            for &k in &self.vertices {
                let a = self.proj[*selected][k as usize];
                p.circle_filled(rect.min + vec2(a.x, a.y), 4., ACCENT);
            }
        }
        let origin = rect.right_top() + vec2(-44., 44.);
        let rot = Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
        for (axis, label, color) in [
            (Vec3::X, "X", C::LIGHT_RED),
            (Vec3::Y, "Y", ACCENT),
            (Vec3::Z, "Z", C::LIGHT_BLUE),
        ] {
            let a = rot * axis;
            let end = origin + vec2(a.x, -a.y) * 29.;
            p.line_segment([origin, end], (1.6, color));
            p.text(
                end,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(12.),
                color,
            );
        }
        if self.show_stats {
            p.text(
                rect.left_bottom(),
                egui::Align2::LEFT_BOTTOM,
                format!("{:0.2} ms / redraw", self.ms),
                egui::FontId::monospace(12.),
                ui.visuals().text_color(),
            );
        }
    }
}
