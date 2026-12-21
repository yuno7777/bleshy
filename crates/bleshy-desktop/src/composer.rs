use super::*;
use bleshy_commands::generation::{Allocation, CreativePreset, Optimization, Purpose, Style};
use bleshy_core::GenerationProfile as Q;
use bleshy_io::godot::Collision;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_preferences_and_layout_changes_preserve_generation_choices() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("generation.json"),
            br#"{"quality":"studio","style":"low_poly","cap":10987}"#,
        )
        .unwrap();
        let mut prefs = Preferences::load(dir.path());
        assert_eq!(prefs.workspace, Workspace::General);
        assert_eq!(prefs.style, Style::LowPoly);
        assert_eq!(prefs.seed, 42);
        prefs.apply(CreativePreset::Cinematic);
        assert_eq!(prefs.workspace, Workspace::Cinema);
        assert!(prefs.widescreen);
        prefs.workspace = Workspace::World;
        prefs.seed = 7;
        prefs.density = 3;
        prefs.save(dir.path());
        let loaded = Preferences::load(dir.path());
        assert_eq!(loaded.quality, Q::Studio);
        assert_eq!(loaded.cap, 10987);
        assert_eq!(loaded.workspace, Workspace::World);
        assert_eq!(
            (loaded.style, loaded.purpose, loaded.optimization),
            CreativePreset::Cinematic.defaults()
        );
        assert_eq!((loaded.seed, loaded.density), (7, 3));
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Workspace {
    #[default]
    General,
    Game,
    Cinema,
    World,
}
impl Workspace {
    pub fn examples(self) -> &'static [&'static str] {
        match self {
            Self::General => &["Mint camera", "Fox", "Desk lamp", "Oak bookshelf"],
            Self::Game => &[
                "Brass radio",
                "Supply crate",
                "Repair drone",
                "Arcade console",
            ],
            Self::Cinema => &[
                "Teal radio",
                "Rainy cyberpunk street",
                "Modern bedroom",
                "Camera",
            ],
            Self::World => &[
                "Forest campsite beside a river",
                "Village marketplace",
                "Industrial street",
            ],
        }
    }
}

fn preset_label(preset: CreativePreset) -> &'static str {
    match preset {
        CreativePreset::IndieGame => "Indie game",
        CreativePreset::RetroGame => "Retro game",
        CreativePreset::LowPolyGame => "Low poly game",
        CreativePreset::Product => "Realistic product",
        CreativePreset::Cinematic => "Cinematic",
        CreativePreset::WorldKit => "World kit",
    }
}

const fn default_seed() -> u32 {
    42
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub quality: Q,
    pub style: Style,
    pub purpose: Purpose,
    pub optimization: Optimization,
    pub detail_allocation: Allocation,
    pub cap: usize,
    pub workspace: Workspace,
    #[serde(default = "default_seed")]
    pub seed: u32,
    pub density: u8,
    pub widescreen: bool,
    pub godot_collision: Collision,
    pub godot_lods: bool,
}
impl Preferences {
    fn apply(&mut self, preset: CreativePreset) {
        (self.style, self.purpose, self.optimization) = preset.defaults();
        self.workspace = match self.purpose {
            Purpose::Game => Workspace::Game,
            Purpose::Cinema => Workspace::Cinema,
            Purpose::World => Workspace::World,
            _ => Workspace::General,
        };
        self.widescreen = self.workspace == Workspace::Cinema;
    }
    pub fn load(path: &Path) -> Self {
        fs::read(path.join("generation.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_else(|| Self {
                seed: default_seed(),
                ..Default::default()
            })
    }
    pub(super) fn save(&self, path: &Path) {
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
fn purpose_controls(ui: &mut Ui, prefs: &mut Preferences) {
    select(
        ui,
        "Purpose",
        &mut prefs.purpose,
        &[
            Purpose::General,
            Purpose::Product,
            Purpose::Game,
            Purpose::Architecture,
            Purpose::Cinema,
            Purpose::World,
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
}

fn world_controls(ui: &mut Ui, prefs: &mut Preferences) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Seed");
        ui.add(egui::DragValue::new(&mut prefs.seed).range(0..=u32::MAX));
        if ui.small_button("Next seed").clicked() {
            prefs.seed = prefs.seed.wrapping_add(1);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Density");
        for (i, label) in ["Auto", "1", "2", "3", "4"].into_iter().enumerate() {
            ui.selectable_value(&mut prefs.density, i as u8, label);
        }
    })
    .response
    .on_hover_text("Controls scatter in supported outdoor scenes. Auto follows quality.");
}

fn triangle_limit(ui: &mut Ui, prefs: &mut Preferences) {
    ui.horizontal_wrapped(|ui| {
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
}

impl Studio {
    pub fn creative_controls(&mut self, ui: &mut Ui) {
        let prefs = &mut self.prefs;
        let old = prefs.clone();
        let current = CreativePreset::ALL.into_iter().find(|preset| {
            let mut candidate = prefs.clone();
            candidate.apply(*preset);
            &candidate == prefs
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(Text::new("Create").strong().size(19.));
            egui::ComboBox::from_id_salt("creative_presets")
                .width((ui.available_width() - 4.).clamp(123., 184.))
                .selected_text(current.map_or("Creative presets", preset_label))
                .show_ui(ui, |ui| {
                    for preset in CreativePreset::ALL {
                        if ui
                            .selectable_label(current == Some(preset), preset_label(preset))
                            .clicked()
                        {
                            prefs.apply(preset);
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text("Choose a look and workspace. Keeps your quality and limits.");
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for w in [
                Workspace::General,
                Workspace::Game,
                Workspace::Cinema,
                Workspace::World,
            ] {
                ui.selectable_value(&mut prefs.workspace, w, format!("{w:?}"))
                    .on_hover_text("Change tools without changing the look or regenerating.");
            }
        });
        if *prefs != old {
            prefs.save(&self.root);
        }
        ui.separator();
    }

    pub fn quality_controls(&mut self, ui: &mut Ui) {
        let prefs = &mut self.prefs;
        let old = prefs.clone();
        let mut export = None;
        let mut turntable = false;
        ui.add_space(4.);
        slider(ui, &mut prefs.quality);
        ui.spacing_mut().item_spacing.y = 4.;
        select(
            ui,
            "Style",
            &mut prefs.style,
            &[
                Style::Natural,
                Style::Realistic,
                Style::Indie,
                Style::Retro,
                Style::LowPoly,
                Style::Anime,
                Style::Winter,
                Style::Field,
            ],
        );
        match prefs.workspace {
            Workspace::General => purpose_controls(ui, prefs),
            Workspace::Game => {
                triangle_limit(ui, prefs);
                if let Some(rev) = &self.rev {
                    ui.horizontal_wrapped(|ui| {
                        ui.small(format!("{} triangles", rev.triangles));
                        if ui.small_button("Edit parts").clicked() {
                            self.page = 1;
                        }
                    });
                    ui.menu_button("Export for Godot", |ui| {
                        ui.strong("Static collision");
                        ui.radio_value(&mut prefs.godot_collision, Collision::Box, "One box")
                            .on_hover_text("For solid props such as crates. Fills all gaps.");
                        ui.radio_value(
                            &mut prefs.godot_collision,
                            Collision::PartBoxes,
                            "Box per part",
                        )
                        .on_hover_text("Keeps gaps between parts. Up to 256 visible mesh nodes.");
                        ui.separator();
                        ui.checkbox(&mut prefs.godot_lods, "Distance-based detail")
                            .on_hover_text("Save a Godot scene with up to three detail levels and shared collision in a new folder.");
                        ui.separator();
                        if ui.button("Export visible scene").clicked() {
                            export = Some(None);
                            ui.close();
                        }
                        if let Some(part) = rev.parts.get(self.selected) {
                            if let Some(group) = &part.region
                                && ui.button("Export selected group").clicked()
                            {
                                export = Some(Some(group.clone()));
                                ui.close();
                            }
                            if ui.button("Export selected part").clicked() {
                                export = Some(Some(part.id.clone()));
                                ui.close();
                            }
                        }
                    });
                }
            }
            Workspace::Cinema => {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut prefs.widescreen, "16:9 frame");
                    if ui.small_button("Render settings").clicked() {
                        self.page = 2;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (view, label) in [
                        ("three_quarter", "Studio"),
                        ("front", "Front"),
                        ("left", "Side"),
                        ("top", "Top"),
                    ] {
                        ui.selectable_value(&mut self.view, view.to_owned(), label);
                    }
                });
                if self.rev.as_ref().is_some_and(|r| r.environment.is_some()) {
                    ui.small(
                        "Use Render settings for stills. Turntables are for standalone assets.",
                    );
                } else if self.rev.is_some() {
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("360° turntable");
                        for count in [24, 48, 72] {
                            ui.selectable_value(
                                &mut self.turntable_frames,
                                count,
                                count.to_string(),
                            )
                            .on_hover_text(format!("{count} PNG frames per loop"));
                        }
                    });
                    if self.view == "top" {
                        ui.small("Choose Studio, Front or Side to orbit the model.");
                    } else {
                        let frames = self.turntable_frames;
                        turntable = ui.button(format!("Export {frames} PNG frames…"))
                            .on_hover_text("Choose a folder. Uses the current render pass, size and visible parts.")
                            .clicked();
                    }
                } else {
                    ui.small("Generate or open an asset to export a 360° turntable.");
                }
            }
            Workspace::World => world_controls(ui, prefs),
        }
        ui.collapsing("Advanced", |ui| {
            if prefs.workspace != Workspace::General {
                purpose_controls(ui, prefs);
            }
            select(
                ui,
                "Detail",
                &mut prefs.detail_allocation,
                &[Allocation::Auto, Allocation::Uniform],
            );
            if prefs.workspace != Workspace::Game {
                triangle_limit(ui, prefs);
            }
            if prefs.workspace != Workspace::World {
                world_controls(ui, prefs);
            }
        });
        if *prefs != old {
            prefs.save(&self.root);
        }
        let Some(rev) = &self.rev else { return };
        let hidden = || {
            self.viewport
                .hidden
                .iter()
                .filter_map(|&i| rev.parts.get(i).map(|part| part.id.clone()))
                .collect()
        };
        if turntable && let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let Some(output_dir) = (1..=100)
                .map(|i| folder.join(format!("Turntable {i:02}")))
                .find(|p| !p.exists())
            else {
                self.status = "Choose a folder with fewer turntables.".into();
                return;
            };
            self.start(Action::Turntable {
                output_dir,
                frames: self.turntable_frames,
                hidden: hidden(),
            });
        } else if let Some(object_id) = export {
            let dialog = rfd::FileDialog::new();
            let path = if prefs.godot_lods {
                let Some(folder) = dialog
                    .set_title("Choose where to save the Godot prop folder")
                    .pick_folder()
                else {
                    return;
                };
                let Some(path) = (1..=100)
                    .map(|i| folder.join(format!("Godot prop {i:02}")))
                    .find(|p| !p.exists())
                else {
                    self.status = "Choose a folder with fewer Godot props.".into();
                    return;
                };
                path
            } else {
                let Some(path) = dialog
                    .add_filter("Godot prop", &["glb"])
                    .set_file_name("prop.glb")
                    .save_file()
                else {
                    return;
                };
                path
            };
            let action = Action::ExportGodot {
                path,
                object_id,
                collision: prefs.godot_collision,
                lods: prefs.godot_lods,
                hidden: hidden(),
            };
            self.start(action);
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
