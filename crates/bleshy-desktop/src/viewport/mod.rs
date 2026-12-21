//! Interactive DPI-aware GPU (`wgpu`) PBR viewport with automatic CPU fallback,
//! 4x MSAA, 3D analytic floor grid + PCF shadow catcher, SSAO, bloom, adaptive
//! interactive resolution, sub-pixel raycast picking, and 3D transform gizmos.

pub mod engine;
pub mod picking;
pub mod prefs;

use super::*;
use bleshy_core::QualityPreset;
use bleshy_math::{Aabb, BoundingSphere, LinearColor, Quat, Vec3};
use bleshy_render::{BackgroundMode, GroundPlaneConfig, RenderConfig, SelectionHighlightConfig};
use bleshy_scene::{Camera, CameraProjection, LightingPreset, Scene};
use engine::ViewportEngine;
use picking::{PickMesh, camera_ray, pick_component, pick_scene, project_point};
use prefs::{
    ViewportBackdrop, ViewportInspectPass, ViewportPrefs, ViewportQualityPreset, ViewportToneMap,
};
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

const SETTLE_DELAY: Duration = Duration::from_millis(85);
const FOV_Y_DEG: f32 = 38.0;

/// Balanced GPU motion starts at the settled pixel dimensions. Two sizes keep
/// render targets reusable, and separate thresholds absorb isolated stalls.
#[derive(Default)]
struct MotionResolution {
    reduced: bool,
    streak: u8,
}

impl MotionResolution {
    fn scale(&self, prefs: &ViewportPrefs, interactive: bool, is_cpu: bool) -> f32 {
        if !interactive
            || (!is_cpu && prefs.preset == ViewportQualityPreset::Balanced && !self.reduced)
        {
            return 1.0;
        }
        prefs.interactive_scale(is_cpu)
    }

    fn dimensions(
        &self,
        [width, height]: [u32; 2],
        prefs: &ViewportPrefs,
        interactive: bool,
        is_cpu: bool,
        hw_max: u32,
    ) -> (u32, u32) {
        let scale = self.scale(prefs, interactive, is_cpu);
        let cap = prefs.max_dimension(is_cpu).min(hw_max);
        let scaled = |n: u32| (n as f32 * scale).round() as u32;
        // On large displays, reducing the window size alone can still hit the
        // settled cap. Reduce the cap too when Balanced requests a cheaper frame.
        let limit = if !is_cpu && prefs.preset == ViewportQualityPreset::Balanced {
            scaled(cap)
        } else {
            cap
        };
        clamp_resolution(scaled(width), scaled(height), limit)
    }

    // Only sample successful, interactive Balanced GPU renders. A settled frame
    // includes MSAA and post-processing and would overestimate the cost of motion.
    fn record(&mut self, ms: f32) {
        const FRAME_MS: f32 = 1000.0 / 60.0;
        let (qualifies, needed) = if self.reduced {
            // Returning from 70% to full size roughly doubles the pixel count.
            (ms < 6.0, 4)
        } else {
            (ms > FRAME_MS, 2)
        };
        self.streak = if qualifies { self.streak + 1 } else { 0 };
        if self.streak >= needed || (!self.reduced && ms > 2.0 * FRAME_MS) {
            self.reduced = !self.reduced;
            self.streak = 0;
        }
    }
}

/// Structured benchmark output for `BLESHY_PROFILE` and viewport performance tracking.
#[derive(Debug, Clone, Serialize)]
pub struct ViewportBenchmark {
    pub backend: String,
    pub adapter: String,
    pub width: u32,
    pub height: u32,
    pub msaa_samples: u32,
    pub settled_ms: Vec<f32>,
    pub interactive_ms: Vec<f32>,
    pub interactive_sizes: Vec<[usize; 2]>,
    pub median_settled_ms: f32,
    pub median_interactive_ms: f32,
}

pub struct View {
    target: usize,
    tool: usize,
    snap: bool,
    local: bool,
    drag: Option<(usize, egui::Vec2, f32, f32)>,
    pub delta: Option<(usize, usize, f32, bool)>,
    scene: Option<Scene>,
    base_light_intensities: Vec<f32>,
    base_env_intensity: f32,
    base_ambient_fill: f32,
    scene_aabb: Aabb,
    is_interior: bool,
    meshes: Vec<PickMesh>,
    center: Vec3,
    radius: f32,
    yaw: f32,
    pitch: f32,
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
    pub inspect: ViewportInspectPass,
    pub light: f32,
    pub search: String,
    pub show_stats: bool,
    pub ms: f32,
    tex: Option<TextureHandle>,
    phys_size: [u32; 2],
    last_dpi: f32,
    last_theme_light: Option<bool>,
    last_msaa: u32,
    last_backend: String,
    last_adapter: String,
    last_interactive: bool,
    motion: MotionResolution,
    last_error: Option<String>,
    refined: bool,
    last_interaction: Option<Instant>,
    hover: Option<usize>,
    pub picked: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            target: 0,
            tool: 0,
            snap: false,
            local: false,
            drag: None,
            delta: None,
            scene: None,
            base_light_intensities: Vec::new(),
            base_env_intensity: 1.0,
            base_ambient_fill: 0.1,
            scene_aabb: Aabb::EMPTY,
            is_interior: false,
            meshes: Vec::new(),
            center: Vec3::ZERO,
            radius: 1.0,
            yaw: -0.57,
            pitch: 0.29,
            zoom: 1.0,
            hidden: Default::default(),
            locked: Default::default(),
            mode: 0,
            face: 0,
            vertices: Vec::new(),
            dirty: true,
            ortho: false,
            grid: true,
            shade: 0,
            inspect: ViewportInspectPass::Shaded,
            light: 1.0,
            search: String::new(),
            show_stats: false,
            ms: 0.0,
            tex: None,
            phys_size: [0, 0],
            last_dpi: 1.0,
            last_theme_light: None,
            last_msaa: 4,
            last_backend: String::new(),
            last_adapter: String::new(),
            last_interactive: false,
            motion: MotionResolution::default(),
            last_error: None,
            refined: false,
            last_interaction: None,
            hover: None,
            picked: false,
        }
    }
}

impl View {
    pub fn inherit(&mut self, old: &Self) {
        self.center = old.center;
        self.radius = old.radius;
        self.zoom = old.zoom;
        self.yaw = old.yaw;
        self.pitch = old.pitch;
        self.grid = old.grid;
        self.shade = old.shade;
        self.inspect = old.inspect;
        self.ortho = old.ortho;
        self.light = old.light;
        self.show_stats = old.show_stats;
        self.snap = old.snap;
        self.local = old.local;
        self.tool = old.tool;
        self.target = old.target;
        self.dirty = true;
        self.refined = false;
    }

    pub fn load(&mut self, path: &Path, rev: &Revision) -> Result<()> {
        let mut s = bleshy_io::load_native_scene(path, &worker::limits())?;
        s.update_world_transforms();
        if s.lights.is_empty() {
            s.apply_lighting_preset(LightingPreset::StudioProduct);
        }

        self.meshes.clear();
        self.locked.clear();
        self.hidden.clear();
        self.face = 0;
        self.vertices.clear();
        self.picked = false;
        self.hover = None;
        self.motion = MotionResolution::default();
        self.last_error = None;
        self.refined = false;

        let mut scene_aabb = Aabb::EMPTY;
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
            let mut mesh = PickMesh {
                object_id: Some(id),
                ..Default::default()
            };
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
            mesh.recompute_bounds();
            if o.visible && !mesh.aabb.is_empty() {
                scene_aabb.expand_point(mesh.aabb.min);
                scene_aabb.expand_point(mesh.aabb.max);
            }
            self.meshes.push(mesh);
        }

        self.is_interior = s
            .objects
            .values()
            .any(|o| o.metadata.get("view").is_some_and(|v| v == "interior"));
        self.base_light_intensities = s.lights.iter().map(|l| l.intensity).collect();
        self.base_env_intensity = s.environment.intensity;
        self.base_ambient_fill = s.environment.ambient_fill;
        self.scene_aabb = if scene_aabb.is_empty() {
            s.world_bounds()
        } else {
            scene_aabb
        };

        self.grid = true;
        self.light = 1.0;
        self.yaw = -0.57;
        self.pitch = 0.29;
        self.frame(None);

        // Preserve interior camera framing when opening room/environment scenes.
        if self.is_interior
            && let Some(cam) = s.cameras.get(&s.active_camera)
        {
            let offset = cam.position - cam.target;
            let dist = offset.length();
            if dist > 0.05 {
                let dir = offset / dist;
                self.center = cam.target;
                self.yaw = -dir.x.atan2(dir.z);
                self.pitch = dir.y.clamp(-0.98, 0.98).asin();
                let half_fov = (FOV_Y_DEG * 0.5).to_radians();
                self.radius = (dist * half_fov.sin() / 1.18).max(0.15);
                self.zoom = 1.0;
            }
        }

        self.scene = Some(s);
        self.dirty = true;
        Ok(())
    }

    pub fn frame(&mut self, only: Option<usize>) {
        let mut bounds = Aabb::EMPTY;
        for (i, m) in self.meshes.iter().enumerate() {
            if only.is_some_and(|j| i != j) || self.hidden.contains(&i) {
                continue;
            }
            if !m.aabb.is_empty() {
                bounds.expand_point(m.aabb.min);
                bounds.expand_point(m.aabb.max);
            }
        }
        if !bounds.is_empty() {
            let bs = BoundingSphere::from_aabb(&bounds);
            self.center = bs.center;
            self.radius = bs.radius.max(0.05);
        }
        self.zoom = 1.0;
        self.dirty = true;
        self.refined = false;
    }

    /// Build the exact right-handed 3D camera shared by GPU rendering, raycast picking, and gizmos.
    #[must_use]
    pub fn build_camera(&self, aspect: f32) -> Camera {
        let aspect = aspect.max(0.1);
        let rot = Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
        let inv_rot = rot.inverse();
        let cam_back = inv_rot * Vec3::Z;
        let cam_up = inv_rot * Vec3::Y;

        let half_fov = (FOV_Y_DEG * 0.5).to_radians();
        let fit_aspect = aspect.clamp(0.35, 1.0);
        let r = self.radius.max(0.05);
        let base_dist = (r * 1.18) / (half_fov.sin() * fit_aspect);

        if self.ortho {
            let ortho_height = ((r * 2.35) / (self.zoom * fit_aspect)).max(0.02);
            let dist = base_dist.max(r * 5.0);
            let near = 0.01;
            let far = (dist + r * 28.0).max(40.0);
            Camera {
                name: "viewport".into(),
                position: self.center + cam_back * dist,
                target: self.center,
                up: cam_up,
                projection: CameraProjection::Orthographic { ortho_height },
                near,
                far,
            }
        } else {
            let dist = (base_dist / self.zoom).max(r * 0.08).max(0.05);
            let near = (dist * 0.015).clamp(0.004, 0.5);
            let far = (dist + r * 28.0).max(near + 20.0);
            Camera {
                name: "viewport".into(),
                position: self.center + cam_back * dist,
                target: self.center,
                up: cam_up,
                projection: CameraProjection::Perspective {
                    fov_y_deg: FOV_Y_DEG,
                },
                near,
                far,
            }
        }
    }

    /// World units corresponding to 1 logical UI point at the current orbit pivot depth.
    #[must_use]
    fn world_units_per_point(&self, rect: egui::Rect) -> f32 {
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let cam = self.build_camera(aspect);
        let visible_h = match cam.projection {
            CameraProjection::Perspective { fov_y_deg } => {
                let dist = (cam.position - cam.target).length().max(0.05);
                2.0 * dist * (fov_y_deg * 0.5).to_radians().tan()
            }
            CameraProjection::Orthographic { ortho_height } => ortho_height,
        };
        visible_h / rect.height().max(1.0)
    }

    fn build_render_config(
        &self,
        width: u32,
        height: u32,
        dpi: f32,
        selected: usize,
        prefs: &ViewportPrefs,
        light_theme: bool,
        interactive: bool,
        is_cpu: bool,
    ) -> RenderConfig {
        let mut cfg = RenderConfig::from_preset(match prefs.preset {
            ViewportQualityPreset::Performance => QualityPreset::Preview,
            ViewportQualityPreset::Balanced => QualityPreset::Standard,
            ViewportQualityPreset::Ultra => QualityPreset::High,
        });
        cfg.width = width;
        cfg.height = height;
        cfg.pass = self.inspect.render_pass();

        let is_shaded = self.inspect == ViewportInspectPass::Shaded;
        cfg.solid_clay_override = is_shaded && (self.shade == 1 || self.shade == 2);
        cfg.wireframe_overlay = is_shaded && self.shade == 2;

        let keep_motion_msaa = prefs.preset == ViewportQualityPreset::Ultra
            || (prefs.preset == ViewportQualityPreset::Balanced && !self.motion.reduced);
        let want_msaa = is_shaded && prefs.msaa_4x && !is_cpu && (!interactive || keep_motion_msaa);
        cfg.msaa_samples = if want_msaa { 4 } else { 1 };
        cfg.fxaa_enabled = is_shaded && !is_cpu;

        cfg.shadows_enabled = is_shaded && prefs.shadows;
        cfg.shadow_resolution = prefs.shadow_resolution(interactive, is_cpu);

        cfg.ssao_strength = if is_shaded && prefs.ssao && !interactive && !is_cpu {
            match prefs.preset {
                ViewportQualityPreset::Performance => 0.0,
                ViewportQualityPreset::Balanced => 0.34,
                ViewportQualityPreset::Ultra => 0.44,
            }
        } else {
            0.0
        };
        cfg.bloom_strength = if is_shaded && prefs.bloom && !interactive && !is_cpu {
            match prefs.preset {
                ViewportQualityPreset::Performance => 0.0,
                ViewportQualityPreset::Balanced => 0.06,
                ViewportQualityPreset::Ultra => 0.08,
            }
        } else {
            0.0
        };
        cfg.tonemap = prefs.tonemap.to_operator();
        cfg.exposure = 1.06;

        cfg.background = match prefs.backdrop {
            ViewportBackdrop::Studio => {
                if light_theme {
                    BackgroundMode::StudioBackdrop {
                        center: LinearColor::rgb(1.75, 1.78, 1.86),
                        edge: LinearColor::rgb(1.05, 1.08, 1.16),
                        top_lift: LinearColor::rgb(2.15, 2.20, 2.30),
                    }
                } else {
                    BackgroundMode::StudioBackdrop {
                        center: LinearColor::rgb(0.036, 0.040, 0.052),
                        edge: LinearColor::rgb(0.008, 0.009, 0.014),
                        top_lift: LinearColor::rgb(0.060, 0.068, 0.092),
                    }
                }
            }
            ViewportBackdrop::Canvas => {
                if light_theme {
                    BackgroundMode::Solid {
                        color: LinearColor::rgb(1.12, 1.12, 1.22),
                    }
                } else {
                    BackgroundMode::Solid {
                        color: LinearColor::rgb(0.011, 0.011, 0.016),
                    }
                }
            }
            ViewportBackdrop::Sky => BackgroundMode::SkyGradient,
        };
        cfg.vignette_strength = if matches!(prefs.backdrop, ViewportBackdrop::Studio) {
            0.14
        } else {
            0.0
        };

        // 3D analytic studio floor grid + PCF shadow catcher anchored under the model.
        let show_ground_shadow =
            is_shaded && prefs.shadows && prefs.ground_shadows && !self.is_interior;
        let show_grid = is_shaded && self.grid;
        if show_grid || show_ground_shadow {
            let bs = BoundingSphere::from_aabb(&self.scene_aabb);
            let scene_r = bs.radius.max(0.2);
            let y_floor = if self.scene_aabb.is_empty() {
                0.0
            } else {
                self.scene_aabb.min.y - (scene_r * 0.001).min(0.002)
            };
            let (minor_color, major_color, shadow_opacity) = if light_theme {
                (
                    [0.16, 0.18, 0.24, 0.22],
                    [0.12, 0.15, 0.21, 0.42],
                    if show_ground_shadow { 0.32 } else { 0.0 },
                )
            } else {
                (
                    [0.24, 0.28, 0.36, 0.24],
                    [0.38, 0.44, 0.56, 0.44],
                    if show_ground_shadow { 0.44 } else { 0.0 },
                )
            };
            cfg.ground_plane = GroundPlaneConfig {
                enabled: true,
                show_grid,
                y_offset: y_floor,
                center_xz: [bs.center.x, bs.center.z],
                grid_scale: nice_grid_step(scene_r),
                fade_radius: (scene_r * 11.0).max(4.0),
                minor_color,
                major_color,
                shadow_opacity,
                line_width_scale: dpi.clamp(1.0, 2.5),
            };
        }

        // Smooth GPU silhouette selection & hover outlines (active in Object mode or when hovering).
        let sel_oid = (self.picked && self.mode == 0)
            .then(|| self.meshes.get(selected).and_then(|m| m.object_id))
            .flatten();
        let hov_oid = self
            .hover
            .and_then(|i| self.meshes.get(i).and_then(|m| m.object_id));
        if sel_oid.is_some() || hov_oid.is_some() {
            let (sel_color, hov_color) = if light_theme {
                ([0.14, 0.42, 0.94, 0.96], [0.10, 0.14, 0.22, 0.42])
            } else {
                ([0.24, 0.76, 0.99, 0.96], [0.92, 0.95, 1.0, 0.46])
            };
            let scale = self.motion.scale(prefs, interactive, is_cpu);
            cfg.selection_highlight = SelectionHighlightConfig {
                selected_object: sel_oid,
                hovered_object: hov_oid,
                selected_color: sel_color,
                hovered_color: hov_color,
                outline_px: (2.0 * dpi * scale).clamp(1.25, 5.0),
            };
        }

        cfg
    }

    fn sync_scene_state(&mut self, aspect: f32) {
        let cam = self.build_camera(aspect);
        let Some(scene) = self.scene.as_mut() else {
            return;
        };
        for (i, m) in self.meshes.iter().enumerate() {
            if let Some(oid) = m.object_id
                && let Some(obj) = scene.objects.get_mut(&oid)
            {
                obj.visible = !self.hidden.contains(&i);
            }
        }
        for (light, &base) in scene.lights.iter_mut().zip(&self.base_light_intensities) {
            light.intensity = base * self.light;
        }
        scene.environment.intensity = self.base_env_intensity * self.light;
        scene.environment.ambient_fill = self.base_ambient_fill * self.light;
        scene.cameras.insert(scene.active_camera.clone(), cam);
    }

    fn render_frame(
        &mut self,
        ctx: &egui::Context,
        selected: usize,
        engine: &mut ViewportEngine,
        prefs: &ViewportPrefs,
        light_theme: bool,
        interactive: bool,
    ) {
        let [phys_w, phys_h] = self.phys_size;
        if phys_w < 8 || phys_h < 8 || self.scene.is_none() {
            return;
        }
        let start = Instant::now();
        let _ = engine.ensure_ready(prefs.force_cpu);
        let is_cpu = engine.is_cpu();
        let (render_w, render_h) = self.motion.dimensions(
            self.phys_size,
            prefs,
            interactive,
            is_cpu,
            engine.max_texture_dimension(),
        );

        let aspect = render_w as f32 / render_h.max(1) as f32;
        self.sync_scene_state(aspect);

        let cfg = self.build_render_config(
            render_w,
            render_h,
            self.last_dpi,
            selected,
            prefs,
            light_theme,
            interactive,
            is_cpu,
        );

        let result = {
            let scene = self.scene.as_mut().expect("scene checked above");
            engine.render(scene, &cfg, prefs.force_cpu)
        };

        match result {
            Ok(frame) => {
                // Exact 1:1 physical-pixel frames use nearest sampling so egui never softens
                // crisp texels; reduced-resolution fallback frames keep smooth linear upscaling.
                let tex_opts = if render_w == phys_w && render_h == phys_h {
                    egui::TextureOptions::NEAREST
                } else {
                    egui::TextureOptions::LINEAR
                };
                if let Some(tex) = &mut self.tex {
                    tex.set(frame.image, tex_opts);
                } else {
                    self.tex = Some(ctx.load_texture("viewport", frame.image, tex_opts));
                }
                self.last_msaa = cfg.msaa_samples;
                self.last_backend = if frame.is_cpu {
                    "CPU".to_owned()
                } else {
                    frame.meta.backend
                };
                self.last_adapter = frame.meta.adapter_name;
                self.last_interactive = interactive;
                self.last_error = None;
                self.ms = start.elapsed().as_secs_f32() * 1000.0;
                if interactive
                    && prefs.adaptive_resolution
                    && !frame.is_cpu
                    && prefs.preset == ViewportQualityPreset::Balanced
                {
                    self.motion.record(self.ms);
                }
                self.dirty = false;
                self.refined = !interactive;
            }
            Err(err) => {
                self.last_error = Some(err);
                self.dirty = false;
                self.refined = true;
            }
        }
    }

    pub fn benchmark(
        &mut self,
        ctx: &egui::Context,
        engine: &mut ViewportEngine,
        prefs: &ViewportPrefs,
        light_theme: bool,
    ) -> ViewportBenchmark {
        self.phys_size = [1280, 960];
        self.last_dpi = ctx.pixels_per_point().max(1.0);
        let saved_yaw = self.yaw;
        let mut settled_ms = Vec::with_capacity(12);
        let mut interactive_ms = Vec::with_capacity(12);
        let mut interactive_sizes = Vec::with_capacity(12);

        // Warm-up frame so pipeline/target allocations are excluded from steady-state timings.
        self.render_frame(ctx, 0, engine, prefs, light_theme, false);

        for i in 0..12 {
            self.yaw = saved_yaw + i as f32 * 0.23;
            self.render_frame(ctx, 0, engine, prefs, light_theme, true);
            interactive_ms.push(self.ms);
            interactive_sizes.push(self.tex.as_ref().map_or([0, 0], TextureHandle::resolution));
            self.render_frame(ctx, 0, engine, prefs, light_theme, false);
            settled_ms.push(self.ms);
        }
        self.yaw = saved_yaw;
        self.dirty = true;
        self.refined = false;

        ViewportBenchmark {
            backend: self.last_backend.clone(),
            adapter: self.last_adapter.clone(),
            width: self.phys_size[0],
            height: self.phys_size[1],
            msaa_samples: self.last_msaa,
            median_settled_ms: median(&settled_ms),
            median_interactive_ms: median(&interactive_ms),
            settled_ms,
            interactive_ms,
            interactive_sizes,
        }
    }

    pub fn target(&self, selected: usize) -> (Value, bleshy_math::Transform) {
        let v = &self.meshes[selected].targets;
        let (_, id, t) = &v[self.target.min(v.len() - 1)];
        (id.clone(), *t)
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        selected: &mut usize,
        engine: &mut ViewportEngine,
        prefs: &mut ViewportPrefs,
        prefs_root: &Path,
        light_theme: bool,
    ) {
        // Row 1: Camera views & framing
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
                    self.refined = false;
                }
            }
            if ui
                .button(if self.ortho { "Ortho" } else { "Perspective" })
                .clicked()
            {
                self.ortho = !self.ortho;
                self.dirty = true;
                self.refined = false;
            }
            if ui.button("Fit").clicked() {
                self.frame(None);
            }
            if ui.button("Focus").clicked() {
                self.frame(Some(*selected));
            }
        });

        // Row 2: Shading modes, Grid, Inspect pass, and compact Quality popover
        let mut prefs_changed = false;
        ui.horizontal_wrapped(|ui| {
            for (i, l) in ["Material", "Solid", "Wire"].iter().enumerate() {
                let active = self.inspect == ViewportInspectPass::Shaded && self.shade == i;
                if ui.selectable_label(active, *l).clicked() {
                    self.shade = i;
                    self.inspect = ViewportInspectPass::Shaded;
                    self.dirty = true;
                    self.refined = false;
                }
            }
            if ui.checkbox(&mut self.grid, "Grid").changed() {
                self.dirty = true;
                self.refined = false;
            }
            egui::ComboBox::from_id_salt("viewport_pass")
                .width(86.)
                .selected_text(self.inspect.label())
                .show_ui(ui, |ui| {
                    for pass in ViewportInspectPass::ALL {
                        if ui
                            .selectable_value(&mut self.inspect, pass, pass.label())
                            .changed()
                        {
                            self.dirty = true;
                            self.refined = false;
                        }
                    }
                })
                .response
                .on_hover_text("Inspect normals, depth, ambient occlusion, or unlit albedo");

            ui.menu_button(format!("Quality: {}", prefs.preset.label()), |ui| {
                ui.set_min_width(210.);
                ui.strong("Viewport quality");
                ui.horizontal(|ui| {
                    for preset in ViewportQualityPreset::ALL {
                        if ui
                            .selectable_label(prefs.preset == preset, preset.label())
                            .on_hover_text(preset.description())
                            .clicked()
                        {
                            prefs.apply_preset(preset);
                            prefs_changed = true;
                        }
                    }
                });
                ui.separator();
                prefs_changed |= ui
                    .checkbox(&mut prefs.msaa_4x, "4x MSAA antialiasing")
                    .changed();
                prefs_changed |= ui.checkbox(&mut prefs.shadows, "PCF shadows").changed();
                ui.add_enabled_ui(prefs.shadows, |ui| {
                    prefs_changed |= ui
                        .checkbox(&mut prefs.ground_shadows, "Studio floor shadow")
                        .changed();
                });
                prefs_changed |= ui
                    .checkbox(&mut prefs.ssao, "Ambient occlusion (SSAO)")
                    .changed();
                prefs_changed |= ui.checkbox(&mut prefs.bloom, "Subtle bloom").changed();
                prefs_changed |= ui
                    .checkbox(
                        &mut prefs.adaptive_resolution,
                        "Adaptive resolution while moving",
                    )
                    .changed();
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Backdrop");
                    egui::ComboBox::from_id_salt("vp_backdrop_menu")
                        .width(126.)
                        .selected_text(prefs.backdrop.label())
                        .show_ui(ui, |ui| {
                            for style in ViewportBackdrop::ALL {
                                prefs_changed |= ui
                                    .selectable_value(&mut prefs.backdrop, style, style.label())
                                    .changed();
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Tone map");
                    egui::ComboBox::from_id_salt("vp_tonemap_menu")
                        .width(126.)
                        .selected_text(prefs.tonemap.label())
                        .show_ui(ui, |ui| {
                            for tm in ViewportToneMap::ALL {
                                prefs_changed |= ui
                                    .selectable_value(&mut prefs.tonemap, tm, tm.label())
                                    .changed();
                            }
                        });
                });
            });
        });

        if prefs_changed {
            self.motion = MotionResolution::default();
            prefs.save(prefs_root);
            self.dirty = true;
            self.refined = false;
        }

        // Row 3: Object transform gizmo controls when a part is selected in Object mode
        if self.picked && self.mode == 0 && *selected < self.meshes.len() {
            ui.horizontal_wrapped(|ui| {
                let targets = &self.meshes[*selected].targets;
                self.target = self.target.min(targets.len().saturating_sub(1));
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

        // Viewport render surface allocation with true physical DPI pixel sizing
        let (rect, response) = ui.allocate_exact_size(
            ui.available_size().max(vec2(16., 16.)),
            egui::Sense::click_and_drag(),
        );
        let dpi = ui.ctx().pixels_per_point().max(1.0);
        let (rect, [phys_w, phys_h]) = viewport_surface(rect, dpi);

        if self.phys_size != [phys_w, phys_h]
            || (self.last_dpi - dpi).abs() > 0.01
            || self.last_theme_light != Some(light_theme)
        {
            self.motion = MotionResolution::default();
            self.phys_size = [phys_w, phys_h];
            self.last_dpi = dpi;
            self.last_theme_light = Some(light_theme);
            self.dirty = true;
            self.refined = false;
        }

        // Interactive orbit, cursor-locked pan, and smooth zoom
        let mut interacting = false;
        if response.dragged() && self.drag.is_none() {
            let delta = ui.input(|i| i.pointer.delta());
            if delta.length_sq() > 0.0 {
                if response.dragged_by(egui::PointerButton::Secondary)
                    || response.dragged_by(egui::PointerButton::Middle)
                    || ui.input(|i| i.modifiers.shift)
                {
                    let rot = Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
                    let inv_rot = rot.inverse();
                    let right = inv_rot * Vec3::X;
                    let up = inv_rot * Vec3::Y;
                    let upp = self.world_units_per_point(rect);
                    self.center += (-right * delta.x + up * delta.y) * upp;
                } else {
                    self.yaw += delta.x * 0.0085;
                    self.pitch = (self.pitch + delta.y * 0.0085).clamp(-1.55, 1.55);
                }
                interacting = true;
                self.dirty = true;
                self.refined = false;
            }
        }
        if response.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                self.zoom = (self.zoom * (d * 0.0028).exp()).clamp(0.15, 18.0);
                interacting = true;
                self.dirty = true;
                self.refined = false;
            }
        }

        let screenshot_mode = std::env::var_os("BLESHY_STUDIO_SCREENSHOT").is_some();
        let use_interactive = interacting && prefs.adaptive_resolution && !screenshot_mode;

        if self.dirty || self.tex.is_none() {
            if use_interactive {
                self.last_interaction = Some(Instant::now());
            } else {
                self.last_interaction = None;
            }
            self.render_frame(
                ui.ctx(),
                *selected,
                engine,
                prefs,
                light_theme,
                use_interactive,
            );
            if use_interactive {
                ui.ctx().request_repaint_after(SETTLE_DELAY);
            }
        } else if !self.refined && !interacting {
            if let Some(t) = self.last_interaction {
                let elapsed = t.elapsed();
                if elapsed >= SETTLE_DELAY {
                    self.last_interaction = None;
                    self.render_frame(ui.ctx(), *selected, engine, prefs, light_theme, false);
                } else {
                    ui.ctx().request_repaint_after(SETTLE_DELAY - elapsed);
                }
            } else {
                self.render_frame(ui.ctx(), *selected, engine, prefs, light_theme, false);
            }
        }

        let p = ui.painter_at(rect);
        if let Some(tex) = &self.tex {
            p.image(
                tex.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                C::WHITE,
            );
        }

        if let Some(err) = &self.last_error {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("Viewport render error: {err}"),
                egui::FontId::proportional(13.),
                ui.visuals().error_fg_color,
            );
        }

        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let cam = self.build_camera(aspect);
        let view_proj = cam.view_proj(aspect);

        // 3D-projected Transform Gizmo
        if self.picked
            && self.mode == 0
            && *selected < self.meshes.len()
            && !self.hidden.contains(selected)
            && !self.locked.contains(selected)
            && let Some(origin) = project_point(view_proj, rect, self.meshes[*selected].center)
        {
            let orientation = self.target(*selected).1.rotation;
            let part_center = self.meshes[*selected].center;
            let upp = self.world_units_per_point(rect);
            let axis_world_len = (54.0 * upp).max(0.01);

            for (i, (axis, col)) in [
                (Vec3::X, C::from_rgb(239, 83, 80)),
                (Vec3::Y, C::from_rgb(76, 209, 128)),
                (Vec3::Z, C::from_rgb(74, 158, 255)),
            ]
            .into_iter()
            .enumerate()
            {
                let world_axis = if self.local { orientation * axis } else { axis };
                let tip_proj =
                    project_point(view_proj, rect, part_center + world_axis * axis_world_len);
                let dir = tip_proj
                    .map(|tp| (tp - origin).normalized())
                    .filter(|d| d.length_sq() > 0.5)
                    .unwrap_or_else(|| {
                        let rot =
                            Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
                        let v = rot * world_axis;
                        vec2(v.x, -v.y).normalized()
                    });
                let tip = origin + dir * 54.;
                p.line_segment([origin, tip], (2.6, col));
                p.circle_filled(tip, 6.2, col);
                p.circle_stroke(tip, 6.2, (1.0, C::from_black_alpha(110)));
                if response.drag_started_by(egui::PointerButton::Primary)
                    && ui
                        .input(|i| i.pointer.press_origin())
                        .is_some_and(|a| a.distance(tip) < 14.)
                {
                    self.drag = Some((i, dir, 0., upp));
                }
            }
            p.circle_filled(origin, 4.0, C::WHITE);
            p.circle_stroke(origin, 4.0, (1.2, C::from_black_alpha(150)));

            if let Some((index, dir, amount, drag_upp)) = &mut self.drag {
                *amount += ui.input(|i| i.pointer.delta()).dot(*dir);
                let step = if self.tool == 1 {
                    std::f32::consts::PI / 12.
                } else {
                    0.05
                };
                let mut d = *amount * if self.tool == 0 { *drag_upp } else { 0.01 };
                if self.snap {
                    d = (d / step).round() * step;
                }
                p.text(
                    origin + vec2(12., 12.),
                    egui::Align2::LEFT_TOP,
                    format!("{d:.3}"),
                    egui::FontId::monospace(13.),
                    if light_theme { RAIL } else { ACCENT },
                );
                if response.drag_stopped() {
                    self.delta = Some((self.tool, *index, d, self.local));
                    self.drag = None;
                }
            }
        }

        // Exact 3D Raycast Hover & Click Picking (skipped while dragging for peak fluidity)
        let mut hover = self.hover;
        if !interacting && self.drag.is_none() {
            hover = None;
            if let Some(pos) = response.hover_pos()
                && rect.contains(pos)
                && let Some((ray_o, ray_d)) = camera_ray(&cam, rect, pos)
                && let Some((part_idx, face_idx, _)) =
                    pick_scene(&self.meshes, &self.hidden, ray_o, ray_d)
            {
                hover = Some(part_idx);
                if response.clicked() {
                    *selected = part_idx;
                    self.target = 0;
                    self.picked = true;
                    self.face = face_idx;
                    self.dirty = true;
                    self.refined = false;
                    self.vertices = pick_component(
                        &self.meshes[part_idx],
                        face_idx,
                        self.mode,
                        view_proj,
                        rect,
                        pos,
                    );
                }
            } else if response.clicked() && response.hover_pos().is_some_and(|p| rect.contains(p)) {
                // Clicking empty studio background clears selection cleanly.
                if self.picked {
                    self.picked = false;
                    self.vertices.clear();
                    self.dirty = true;
                    self.refined = false;
                }
            }
        }
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
            self.refined = false;
            ui.ctx().request_repaint();
        }

        // Component Edit Overlays (Vertex / Edge / Face) projected through exact 3D camera
        if self.picked && self.mode > 0 && *selected < self.meshes.len() {
            let accent_col = if light_theme {
                C::from_rgb(36, 108, 240)
            } else {
                C::from_rgb(62, 194, 252)
            };
            let m = &self.meshes[*selected];
            let projected: Vec<egui::Pos2> = self
                .vertices
                .iter()
                .filter_map(|&k| {
                    m.points
                        .get(k as usize)
                        .and_then(|&w| project_point(view_proj, rect, w))
                })
                .collect();
            if self.mode == 3 && projected.len() >= 3 {
                p.add(egui::Shape::convex_polygon(
                    projected.clone(),
                    accent_col.gamma_multiply(0.24),
                    egui::Stroke::new(2.0, accent_col),
                ));
            } else if self.mode == 2 && projected.len() == 2 {
                p.line_segment([projected[0], projected[1]], (2.6, accent_col));
            }
            for pt in projected {
                p.circle_filled(pt, 4.4, accent_col);
                p.circle_stroke(pt, 4.4, (1.2, C::from_black_alpha(160)));
            }
        }

        // Orientation Triad (top-right corner)
        let triad_origin = rect.right_top() + vec2(-42., 42.);
        let rot = Quat::from_rotation_x(self.pitch) * Quat::from_rotation_y(self.yaw);
        let mut axes = [
            (Vec3::X, "X", C::from_rgb(239, 83, 80)),
            (Vec3::Y, "Y", C::from_rgb(76, 209, 128)),
            (Vec3::Z, "Z", C::from_rgb(74, 158, 255)),
        ];
        // Depth-sort axes back-to-front so front axis draws cleanly over rear axis.
        axes.sort_by(|a, b| (rot * a.0).z.total_cmp(&(rot * b.0).z));
        for (axis, label, color) in axes {
            let a = rot * axis;
            let end = triad_origin + vec2(a.x, -a.y) * 28.;
            p.line_segment([triad_origin, end], (1.8, color));
            p.circle_filled(end, 7.5, color.gamma_multiply(0.22));
            p.text(
                end,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(11.),
                color,
            );
        }

        // Optional Telemetry HUD (shown only when user enables View -> Redraw timing / Viewport statistics)
        if self.show_stats {
            let fps = if self.ms > 0.05 {
                (1000.0 / self.ms).round() as u32
            } else {
                0
            };
            let aa_label = if self.last_msaa >= 4 {
                "4x MSAA"
            } else if self.last_backend == "CPU" {
                "CPU"
            } else {
                "FXAA"
            };
            let mode_tag = if self.last_interactive {
                " · preview"
            } else {
                ""
            };
            let adapter_short: String = self
                .last_adapter
                .trim_start_matches("NVIDIA GeForce ")
                .trim_start_matches("AMD Radeon ")
                .chars()
                .take(36)
                .collect();
            let hud = format!(
                "{} ({}) · {}×{} @{:.2}x · {} · {:.1} ms ({} FPS){}",
                self.last_backend,
                adapter_short,
                self.phys_size[0],
                self.phys_size[1],
                self.last_dpi,
                aa_label,
                self.ms,
                fps,
                mode_tag
            );
            let galley = p.layout_no_wrap(
                hud,
                egui::FontId::monospace(11.5),
                if light_theme {
                    C::from_gray(30)
                } else {
                    C::from_gray(225)
                },
            );
            let bg_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 8., rect.bottom() - galley.size().y - 14.),
                galley.size() + vec2(14., 8.),
            );
            p.rect_filled(
                bg_rect,
                6.0,
                if light_theme {
                    C::from_rgba_unmultiplied(255, 255, 255, 205)
                } else {
                    C::from_rgba_unmultiplied(14, 15, 20, 195)
                },
            );
            p.galley(bg_rect.min + vec2(7., 4.), galley, C::TRANSPARENT);
        }
    }
}

/// Choose a clean 1-2-5 world grid spacing proportional to the framed model radius.
#[must_use]
pub fn nice_grid_step(radius: f32) -> f32 {
    let target = (radius * 0.28).max(0.01);
    let exp = target.log10().floor();
    let base = 10.0_f32.powf(exp);
    let frac = target / base;
    let mult = if frac < 1.5 {
        1.0
    } else if frac < 3.5 {
        2.0
    } else if frac < 7.5 {
        5.0
    } else {
        10.0
    };
    base * mult
}

fn viewport_surface(rect: egui::Rect, dpi: f32) -> (egui::Rect, [u32; 2]) {
    // Snap both edges before sizing the target. Rounding just the width can
    // leave the entire image half a texel off and blend adjacent pixels.
    use egui::emath::GuiRounding as _;
    let rect = rect.round_to_pixels(dpi);
    let phys_w = ((rect.width() * dpi).round() as u32).clamp(32, 4096);
    let phys_h = ((rect.height() * dpi).round() as u32).clamp(32, 4096);
    (rect, [phys_w, phys_h])
}

/// Clamp `(w, h)` proportionally so neither dimension exceeds `max_dim`, while keeping >= 32 px.
#[must_use]
pub fn clamp_resolution(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    let max_dim = max_dim.max(64);
    let w = w.max(32);
    let h = h.max(32);
    let largest = w.max(h);
    if largest <= max_dim {
        return (w, h);
    }
    let ratio = max_dim as f32 / largest as f32;
    (
        ((w as f32 * ratio).round() as u32).max(32),
        ((h as f32 * ratio).round() as u32).max(32),
    )
}

fn median(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::{Action, Reply, Request, run};
    use std::collections::HashSet;

    #[test]
    fn balanced_motion_recovers_after_load_without_oscillating_on_spikes() {
        let mut motion = MotionResolution::default();
        let prefs = ViewportPrefs::default();
        assert_eq!(motion.scale(&prefs, true, false), 1.0);
        for ms in [20., 5., 19., 12., 21.] {
            motion.record(ms);
            assert_eq!(motion.scale(&prefs, true, false), 1.0);
        }
        motion.record(19.);
        assert_eq!(motion.scale(&prefs, true, false), 0.70);
        assert_eq!(motion.scale(&prefs, false, false), 1.0);
        for ms in [4., 5., 7., 4., 5., 5.] {
            motion.record(ms);
            assert_eq!(motion.scale(&prefs, true, false), 0.70);
        }
        motion.record(5.);
        assert_eq!(motion.scale(&prefs, true, false), 1.0);
    }

    #[test]
    fn overloaded_motion_reduces_even_a_capped_viewport_and_restores_on_settle() {
        let mut motion = MotionResolution::default();
        let prefs = ViewportPrefs::default();
        let screen = [3840, 2160];
        assert_eq!(
            motion.dimensions(screen, &prefs, true, false, 4096),
            (2560, 1440)
        );
        motion.record(40.);
        assert_eq!(
            motion.dimensions(screen, &prefs, true, false, 4096),
            (1792, 1008)
        );
        assert_eq!(
            motion.dimensions(screen, &prefs, false, false, 4096),
            (2560, 1440)
        );
        assert_eq!(
            motion.dimensions(screen, &prefs, true, false, 1280),
            (896, 504)
        );
        assert_eq!(
            motion.dimensions(screen, &prefs, true, true, 4096),
            (1280, 720)
        );
    }

    #[test]
    fn motion_preserves_cpu_performance_and_manual_resolution_limits() {
        let mut motion = MotionResolution::default();
        let mut prefs = ViewportPrefs::default();
        assert_eq!(motion.scale(&prefs, true, true), 0.50);
        assert_eq!(motion.scale(&prefs, false, true), 1.0);
        prefs.apply_preset(ViewportQualityPreset::Performance);
        assert_eq!(motion.scale(&prefs, true, false), 0.60);
        assert_eq!(motion.scale(&prefs, true, true), 0.45);
        prefs.apply_preset(ViewportQualityPreset::Balanced);
        motion.record(40.);
        assert_eq!(motion.scale(&prefs, true, false), 0.70);
        prefs.adaptive_resolution = false;
        assert_eq!(motion.scale(&prefs, true, false), 1.0);
        assert_eq!(motion.scale(&prefs, true, true), 1.0);
        prefs.apply_preset(ViewportQualityPreset::Ultra);
        assert_eq!(motion.scale(&prefs, true, false), 1.0);
    }

    #[test]
    fn viewport_edges_and_texels_match_at_fractional_display_scales() {
        let bounds = egui::Rect::from_min_max(egui::pos2(248.5, 111.25), egui::pos2(925.5, 789.25));
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            let (rect, size) = viewport_surface(bounds, dpi);
            for edge in [rect.min.x, rect.min.y, rect.max.x, rect.max.y] {
                let px = edge * dpi;
                assert!(
                    (px - px.round()).abs() < 0.001,
                    "fractional pixel {px} at {dpi}x"
                );
            }
            assert!((rect.width() * dpi - size[0] as f32).abs() < 0.001);
            assert!((rect.height() * dpi - size[1] as f32).abs() < 0.001);
        }
    }

    #[test]
    fn viewport_prefs_persist_and_apply_presets() {
        let tmp = tempfile::tempdir().unwrap();
        let mut prefs = ViewportPrefs::default();
        assert_eq!(prefs.preset, ViewportQualityPreset::Balanced);
        assert!(prefs.msaa_4x);
        assert!(prefs.shadows);
        assert!(prefs.ssao);
        assert!(prefs.adaptive_resolution);

        prefs.force_cpu = true;
        prefs.backdrop = ViewportBackdrop::Sky;
        prefs.tonemap = ViewportToneMap::AgX;
        prefs.apply_preset(ViewportQualityPreset::Performance);
        assert!(!prefs.msaa_4x);
        assert!(!prefs.ssao);
        assert!(prefs.force_cpu);
        assert_eq!(prefs.backdrop, ViewportBackdrop::Sky);
        assert_eq!(prefs.tonemap, ViewportToneMap::AgX);

        prefs.save(tmp.path());
        let loaded = ViewportPrefs::load(tmp.path());
        assert_eq!(loaded, prefs);
    }

    #[test]
    fn resolution_clamping_and_grid_step_behave_cleanly() {
        assert_eq!(clamp_resolution(1920, 1080, 2560), (1920, 1080));
        assert_eq!(clamp_resolution(3840, 2160, 1920), (1920, 1080));
        assert_eq!(clamp_resolution(10, 10, 2560), (32, 32));

        assert!((nice_grid_step(0.4) - 0.1).abs() < 1e-4);
        assert!((nice_grid_step(1.5) - 0.5).abs() < 1e-4);
        assert!((nice_grid_step(4.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn raycast_picking_handles_perspective_ortho_occlusion_and_components() {
        let make_quad = |z: f32| {
            let mut m = PickMesh {
                points: vec![
                    Vec3::new(-0.5, -0.5, z),
                    Vec3::new(0.5, -0.5, z),
                    Vec3::new(0.5, 0.5, z),
                    Vec3::new(-0.5, 0.5, z),
                ],
                faces: vec![vec![0, 1, 2, 3]],
                editable: true,
                ..Default::default()
            };
            m.recompute_bounds();
            m
        };
        let meshes = vec![make_quad(0.5), make_quad(-0.5)];
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 400.0));
        let mut view = View {
            yaw: 0.0,
            pitch: 0.0,
            center: Vec3::ZERO,
            radius: 1.0,
            zoom: 1.0,
            ..Default::default()
        };

        for ortho in [false, true] {
            view.ortho = ortho;
            let cam = view.build_camera(1.0);
            let vp = cam.view_proj(1.0);

            // Center pixel hits front quad (index 0) before rear quad (index 1).
            let (o, d) = camera_ray(&cam, rect, rect.center()).unwrap();
            let hidden = HashSet::new();
            let hit = pick_scene(&meshes, &hidden, o, d).unwrap();
            assert_eq!(hit.0, 0);
            assert_eq!(hit.1, 0);

            // Hiding front quad reveals rear quad (index 1).
            let hidden_front = HashSet::from([0usize]);
            let hit_back = pick_scene(&meshes, &hidden_front, o, d).unwrap();
            assert_eq!(hit_back.0, 1);

            // Far corner misses both quads.
            let (co, cd) = camera_ray(&cam, rect, egui::pos2(2.0, 2.0)).unwrap();
            assert!(pick_scene(&meshes, &hidden, co, cd).is_none());

            // Projected vertex 2 picks vertex 2 in vertex mode and full face in face mode.
            let v2_screen = project_point(vp, rect, meshes[0].points[2]).unwrap();
            assert_eq!(
                pick_component(&meshes[0], 0, 1, vp, rect, v2_screen),
                vec![2]
            );
            assert_eq!(
                pick_component(&meshes[0], 0, 3, vp, rect, rect.center()),
                vec![0, 1, 2, 3]
            );
        }
    }

    #[test]
    fn viewport_renders_material_solid_wire_and_cpu_fallback_on_real_scene() {
        let dir = tempfile::tempdir().unwrap();
        let Reply::Scene(rev) = run(
            dir.path(),
            Request {
                action: Action::Command(
                    json!({"op":"generate_asset","intent":"teal tabletop radio","quality":"draft"}),
                ),
                source: None,
                cpu: true,
                view: "three_quarter".into(),
                size: 256,
                widescreen: false,
                pass: "final_color".into(),
            },
        )
        .unwrap() else {
            panic!("expected scene")
        };

        let mut view = View::default();
        view.load(&dir.path().join("scene.bscene.json"), &rev)
            .unwrap();
        view.phys_size = [320, 240];
        view.last_dpi = 1.5;

        let mut engine = ViewportEngine::default();
        let mut prefs = ViewportPrefs {
            force_cpu: true,
            ..Default::default()
        };

        // 1. CPU fallback path renders Material and Solid clay distinctly.
        view.shade = 0;
        view.sync_scene_state(320.0 / 240.0);
        let cfg_mat = view.build_render_config(320, 240, 1.5, 0, &prefs, false, false, true);
        let mat_frame = engine
            .render(view.scene.as_mut().unwrap(), &cfg_mat, true)
            .unwrap();
        assert_eq!(mat_frame.image.resolution(), [320, 240]);
        assert!(mat_frame.is_cpu);

        view.shade = 1;
        let cfg_clay = view.build_render_config(320, 240, 1.5, 0, &prefs, false, false, true);
        let clay_frame = engine
            .render(view.scene.as_mut().unwrap(), &cfg_clay, true)
            .unwrap();
        let diff: u64 = mat_frame
            .image
            .pixels()
            .iter()
            .zip(clay_frame.image.pixels().iter())
            .map(|(a, b)| {
                a.r().abs_diff(b.r()) as u64
                    + a.g().abs_diff(b.g()) as u64
                    + a.b().abs_diff(b.b()) as u64
            })
            .sum();
        assert!(
            diff > 5_000,
            "clay override must visibly differ from PBR material"
        );

        // 2. Auto backend (GPU on hardware machines, CPU fallback on headless runners) renders
        //    interactive scale + full settled 4x MSAA + selection outline cleanly.
        prefs.force_cpu = false;
        view.shade = 0;
        view.picked = true;
        let _ = engine.ensure_ready(false);
        let is_cpu = engine.is_cpu();
        // Check what Studio actually presents, including the first drag after loading.
        let ctx = egui::Context::default();
        let native = view.build_render_config(320, 240, 1.5, 0, &prefs, false, true, false);
        assert_eq!(native.selection_highlight.outline_px, 3.0);
        assert_eq!(native.msaa_samples, 4);
        assert!(native.fxaa_enabled);
        view.render_frame(&ctx, 0, &mut engine, &prefs, false, true);
        assert_eq!(
            view.tex.as_ref().unwrap().resolution(),
            if is_cpu { [160, 120] } else { [320, 240] }
        );
        assert!(!view.refined);
        view.render_frame(&ctx, 0, &mut engine, &prefs, false, false);
        assert_eq!(view.tex.as_ref().unwrap().resolution(), [320, 240]);
        assert!(view.refined);

        view.motion.record(40.);
        let cfg_inter = view.build_render_config(224, 168, 1.5, 0, &prefs, false, true, is_cpu);
        assert!(cfg_inter.selection_highlight.outline_px < native.selection_highlight.outline_px);
        assert_eq!(cfg_inter.msaa_samples, 1);
        assert_eq!(cfg_inter.fxaa_enabled, !is_cpu);
        let f_inter = engine
            .render(view.scene.as_mut().unwrap(), &cfg_inter, false)
            .unwrap();
        assert_eq!(f_inter.image.resolution(), [224, 168]);

        let cfg_full = view.build_render_config(320, 240, 1.5, 0, &prefs, false, false, is_cpu);
        if !is_cpu {
            assert_eq!(cfg_full.msaa_samples, 4);
            assert!(cfg_full.ground_plane.enabled);
            assert!(cfg_full.selection_highlight.selected_object.is_some());
        }
        let f_full = engine
            .render(view.scene.as_mut().unwrap(), &cfg_full, false)
            .unwrap();
        assert_eq!(f_full.image.resolution(), [320, 240]);
    }
}
