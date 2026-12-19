use super::*;
use bleshy_commands::generation::{Allocation, Optimization, Purpose, Style};
use bleshy_core::GenerationProfile as Q;
use serde::{Deserialize, Serialize};
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub quality: Q,
    pub style: Style,
    pub purpose: Purpose,
    pub optimization: Optimization,
    pub detail_allocation: Allocation,
    pub cap: usize,
}
impl Preferences {
    pub fn load(path: &Path) -> Self {
        fs::read(path.join("generation.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default()
    }
    fn save(&self, path: &Path) {
        if fs::create_dir_all(path).is_ok() {
            let _ = fs::write(
                path.join("generation.json"),
                serde_json::to_vec(self).unwrap(),
            );
        }
    }
}
pub fn mark() -> egui::IconData {
    let im = image::load_from_memory(include_bytes!("../assets/bleshy.png"))
        .unwrap()
        .into_rgba8();
    egui::IconData {
        width: im.width(),
        height: im.height(),
        rgba: im.into_raw(),
    }
}
fn select<T: Copy + PartialEq + std::fmt::Debug>(
    ui: &mut Ui,
    title: &str,
    current: &mut T,
    options: &[T],
) {
    ui.horizontal(|ui| {
        ui.add_sized([82., 24.], egui::Label::new(title));
        egui::ComboBox::from_id_salt(title)
            .width((ui.available_width() - 4.).max(85.))
            .selected_text(format!("{current:?}").replace("LowPoly", "Low poly"))
            .show_ui(ui, |ui| {
                for &item in options {
                    ui.selectable_value(
                        current,
                        item,
                        format!("{item:?}").replace("LowPoly", "Low poly"),
                    );
                }
            });
    });
}
fn slider(ui: &mut Ui, q: &mut Q) {
    ui.horizontal(|ui| {
        ui.strong("Quality");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                Text::new(format!("{q:?}"))
                    .strong()
                    .color(if ui.visuals().dark_mode { ACCENT } else { RAIL }),
            )
            .on_hover_text(q.description());
        });
    });
    let (r, mut response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 30.),
        egui::Sense::click_and_drag(),
    );
    let track = r.shrink2(vec2(11., 12.));
    let mut index = *q as usize;
    if let Some(pos) = response.interact_pointer_pos() {
        response.request_focus();
        index = (((pos.x - track.left()) / track.width()).clamp(0., 1.) * 4.).round() as usize;
    }
    if response.has_focus() {
        ui.input_mut(|i| {
            for (key, delta) in [(egui::Key::ArrowLeft, -1), (egui::Key::ArrowRight, 1)] {
                if i.consume_key(egui::Modifiers::NONE, key) {
                    index = (index as i32 + delta).clamp(0, 4) as usize;
                }
            }
        });
    }
    if Q::ALL[index] != *q {
        *q = Q::ALL[index];
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, index as f64, format!("Quality {q:?}")));
    let amount =
        ui.ctx()
            .animate_value_with_time(response.id.with("slide"), index as f32 / 4., 0.14);
    let p = ui.painter();
    let tint = if ui.visuals().dark_mode { ACCENT } else { RAIL };
    p.rect_filled(
        track,
        3.,
        if ui.visuals().dark_mode {
            C::from_gray(70)
        } else {
            C::from_gray(207)
        },
    );
    let at = |x: f32| egui::pos2(track.left() + x * track.width(), r.center().y);
    p.line_segment(
        [at(0.), at(amount)],
        egui::Stroke::new(5., tint.gamma_multiply(0.65)),
    );
    for i in 0..5 {
        p.circle_filled(
            at(i as f32 / 4.),
            3.,
            if i <= index { tint } else { C::from_gray(139) },
        );
    }
    p.circle_filled(at(amount), 9., tint);
    p.circle_filled(
        at(amount),
        3.5,
        if ui.visuals().dark_mode { RAIL } else { ACCENT },
    );
    if response.has_focus() {
        p.circle_stroke(at(amount), 11., egui::Stroke::new(1., tint));
    }
    let hover = response.hover_pos().map_or(index, |pos| {
        (((pos.x - track.left()) / track.width()).clamp(0., 1.) * 4.).round() as usize
    });
    let level = Q::ALL[hover];
    response.on_hover_text(format!("{level:?} · {}", level.description()));
}
impl Studio {
    pub fn quality_controls(&mut self, ui: &mut Ui) {
        let prefs = &mut self.prefs;
        let old = serde_json::to_vec(prefs).unwrap();
        ui.add_space(3.);
        slider(ui, &mut prefs.quality);
        ui.spacing_mut().item_spacing.y = 5.;
        select(
            ui,
            "Style",
            &mut prefs.style,
            &[
                Style::Natural,
                Style::Realistic,
                Style::LowPoly,
                Style::Anime,
                Style::Winter,
                Style::Field,
            ],
        );
        select(
            ui,
            "Purpose",
            &mut prefs.purpose,
            &[
                Purpose::General,
                Purpose::Product,
                Purpose::Game,
                Purpose::Architecture,
            ],
        );
        select(
            ui,
            "Optimize",
            &mut prefs.optimization,
            &[
                Optimization::Balanced,
                Optimization::Speed,
                Optimization::Memory,
                Optimization::Fidelity,
            ],
        );
        ui.collapsing("Advanced", |ui| {
            select(
                ui,
                "Detail",
                &mut prefs.detail_allocation,
                &[Allocation::Auto, Allocation::Uniform],
            );
            ui.horizontal(|ui| {
                ui.label("Triangle limit");
                ui.add(
                    egui::DragValue::new(&mut prefs.cap)
                        .range(0..=300000)
                        .speed(100.)
                        .custom_formatter(|v, _| {
                            if v == 0. {
                                "Auto".into()
                            } else {
                                format!("{v:.0}")
                            }
                        }),
                );
            });
        });
        if serde_json::to_vec(prefs).unwrap() != old {
            prefs.save(&self.root);
        }
    }
    pub fn quality_override(&mut self, ui: &mut Ui) {
        if let Some(rev) = &self.rev {
            let part = &rev.parts[self.selected];
            let id = part.id.clone();
            let region = part.region.clone();
            let mut choice = None;
            ui.collapsing("Change detail", |ui| {
                slider(ui, &mut self.override_quality);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Apply to part").clicked() {
                        choice = Some(id);
                    }
                    if let Some(parent) = region
                        && ui.button("Apply to group").clicked()
                    {
                        choice = Some(parent);
                    }
                });
            });
            if let Some(target) = choice {
                self.command(json!({"op":"set_generation_profile","quality":self.override_quality,"object_id":target}));
            }
        }
    }
}
