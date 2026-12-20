//! A single orbit around a stationary subject. Only the snapshot's camera moves.

use super::{
    BackgroundMode, BleshyError, BleshyResult, CommandEngine, CpuRasterRenderer, ErrorCode,
    InspectionView, RenderBackend, RenderConfig, RenderPassKind, validate_safe_path,
};
use bleshy_core::ResourceBudgets;
use bleshy_math::Aabb;
use bleshy_scene::{Camera, Scene};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::PathBuf,
};

/// Numbered PNG frames in a new directory. The first pose is never repeated at the end.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turntable {
    pub output_dir: PathBuf,
    pub frames: u32,
    #[serde(default = "super::default_render_res")]
    pub width: u32,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub view: Option<InspectionView>,
    #[serde(default)]
    pub backend: RenderBackend,
    #[serde(default)]
    pub pass: RenderPassKind,
    #[serde(default)]
    pub transparent_bg: bool,
}

fn prepare_subject(scene: &mut Scene, budgets: &ResourceBudgets, cpu: bool) -> BleshyResult<Aabb> {
    scene.validate_hierarchy(budgets)?;
    if scene.total_texture_bytes() > budgets.max_scene_texture_bytes {
        return Err(BleshyError::budget_exceeded(
            "Scene textures exceed the turntable budget",
            "Reduce texture sizes",
        ));
    }
    // Both renderers check the mesh node itself. Propagate hidden groups on the snapshot.
    let ids: Vec<_> = scene
        .objects
        .iter()
        .filter(|(_, o)| o.visible && o.mesh.is_some())
        .map(|(&id, _)| id)
        .collect();
    scene.update_world_transforms();
    let mut bounds = Aabb::EMPTY;
    let (mut triangles, mut vertices) = (0usize, 0usize);
    for id in ids {
        let mut ancestor = scene.objects[&id].parent;
        while let Some(parent) = ancestor {
            if !scene.objects[&parent].visible {
                scene.objects.get_mut(&id).unwrap().visible = false;
                break;
            }
            ancestor = scene.objects[&parent].parent;
        }
        if !scene.objects[&id].visible {
            continue;
        }
        // Resolve modified geometry once before measuring it, including after a reload.
        let mesh = scene
            .resolve_object_render_mesh(id, budgets)?
            .ok_or_else(|| BleshyError::not_found("mesh", id))?;
        mesh.validate_basic(budgets)?;
        let node = scene.objects.get_mut(&id).unwrap();
        // Match each renderer's draw list. CPU also draws the base transform for
        // instanced nodes. Include it in both framing and resource accounting.
        let draw_base = cpu || node.instances.is_empty();
        let copies = node.instances.len() + usize::from(draw_base);
        triangles = triangles.saturating_add(mesh.triangle_count().saturating_mul(copies));
        vertices = vertices.saturating_add(mesh.vertex_count().saturating_mul(copies));
        budgets.check_triangles(triangles)?;
        budgets.check_vertices(vertices)?;
        let local = mesh.aabb();
        if draw_base {
            bounds.merge(&local.transformed(node.world_matrix));
        }
        for instance in &node.instances {
            instance.validate()?;
            bounds.merge(&local.transformed(node.world_matrix * instance.to_matrix()));
        }
        node.evaluated_mesh = Some(mesh);
    }
    if triangles == 0 || bounds.is_empty() || !bounds.size().is_finite() {
        return Err(BleshyError::invalid_param(
            "scene",
            "A turntable needs visible geometry",
        ));
    }
    Ok(bounds)
}

impl Turntable {
    fn validate(&self) -> BleshyResult<()> {
        validate_safe_path(&self.output_dir)?;
        if self.output_dir.file_name().is_none() {
            return Err(BleshyError::invalid_param(
                "output_dir",
                "Choose a new folder name",
            ));
        }
        if !(4..=120).contains(&self.frames) {
            return Err(BleshyError::invalid_param(
                "frames",
                "Choose 4 to 120 frames",
            ));
        }
        if matches!(
            self.view,
            Some(InspectionView::Top | InspectionView::Bottom)
        ) {
            return Err(BleshyError::invalid_param(
                "view",
                "Choose a side or three_quarter for a horizontal orbit",
            ));
        }
        let h = self.height.unwrap_or(self.width);
        if !(64..=2048).contains(&self.width) || !(64..=2048).contains(&h) {
            return Err(BleshyError::invalid_param(
                "dimensions",
                "Choose 64 to 2048 pixels per side",
            ));
        }
        if self.frames * self.width * h > 180_000_000 {
            return Err(BleshyError::budget_exceeded(
                "The sequence exceeds 180 million pixels",
                "Reduce the frame count or dimensions",
            ));
        }
        Ok(())
    }

    pub(super) fn render(
        self,
        engine: &mut CommandEngine,
    ) -> BleshyResult<(String, Value, Vec<String>, Option<usize>)> {
        self.validate()?;
        let width = self.width;
        let height = self.height.unwrap_or(width);
        let budgets = engine.budgets.clone();
        budgets.check_texture_dimensions(width, height, 4)?;
        let mut scene = engine.scene.clone();
        // Resolve Auto once. Never switch devices or change shading mid-shot.
        let mut gpu = match self.backend {
            RenderBackend::CpuOnly => None,
            RenderBackend::Gpu => Some(engine.renderer_mut()?),
            RenderBackend::Auto => engine.renderer_mut().ok(),
        };
        if gpu.is_some() {
            budgets.check_texture_dimensions(width, height, 8)?;
        }
        let bounds = prepare_subject(&mut scene, &budgets, gpu.is_none())?;
        let mut start = Camera::default();
        let view = self.view.unwrap_or(InspectionView::ThreeQuarter);
        // Constrain the sphere to the narrower axis, including portrait output.
        start.frame_aabb(&bounds, view, 1.08 * (height as f32 / width as f32).max(1.));
        if !start.position.is_finite() || !start.far.is_finite() {
            return Err(BleshyError::invalid_param(
                "scene",
                "Scene bounds exceed camera range",
            ));
        }
        let mut config = RenderConfig {
            width,
            height,
            pass: self.pass,
            ..Default::default()
        };
        if self.transparent_bg {
            config.background = BackgroundMode::Transparent;
        }
        let cpu = CpuRasterRenderer::new(budgets.clone());
        let dir = &self.output_dir;
        fs::create_dir(dir).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                BleshyError::new(
                    ErrorCode::AlreadyExists,
                    "Turntable folder exists. Choose a new folder.",
                )
            } else {
                BleshyError::new(
                    ErrorCode::IoError,
                    format!("Cannot create turntable folder ({e})"),
                )
            }
        })?;
        let step = 360.0 / self.frames as f32;
        let mut warnings = Vec::new();
        let mut triangles = 0;
        let mut backend = String::new();
        let camera = scene.active_camera.clone();
        for index in 0..self.frames {
            let mut pose = start.clone();
            pose.orbit(step * index as f32, 0.);
            scene.cameras.insert(camera.clone(), pose);
            let (image, meta) = match gpu.as_deref_mut() {
                Some(renderer) => renderer.render_scene(&mut scene, &config, &budgets)?,
                None => cpu.render_scene_rgba(&mut scene, &config)?,
            };
            triangles += meta.triangle_count;
            backend = meta.backend;
            for warning in meta.warnings {
                if !warnings.contains(&warning) {
                    warnings.push(warning);
                }
            }
            let path = dir.join(format!("frame_{:04}.png", index + 1));
            let mut out = BufWriter::new(File::create_new(path)?);
            image
                .write_to(&mut out, image::ImageFormat::Png)
                .map_err(|e| {
                    BleshyError::new(
                        ErrorCode::IoError,
                        format!("Cannot encode frame {} ({e})", index + 1),
                    )
                })?;
            out.flush()?;
        }
        // A cancelled worker may leave recoverable frames. Only a complete loop gets a manifest.
        let report = json!({
            "frames": self.frames, "width": width, "height": height, "backend": backend,
            "view": view, "pass": self.pass, "step_degrees": step,
            "first_frame": "frame_0001.png", "source_revision": scene.revision,
            "camera_position": start.position, "camera_target": start.target,
        });
        File::create_new(dir.join("sequence.json"))?
            .write_all(&serde_json::to_vec_pretty(&report)?)?;
        Ok((
            format!(
                "Rendered {} turntable frames in {}",
                self.frames,
                dir.display()
            ),
            report,
            warnings,
            Some(triangles),
        ))
    }
}
