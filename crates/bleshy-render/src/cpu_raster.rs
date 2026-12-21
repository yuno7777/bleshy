//! Pure-Rust multithreaded 32x32 tile-based software rasterizer (`#![forbid(unsafe_code)]`).
//!
//! Designed for laptops without GPUs, headless Linux containers, CI runners, and fast AI-agent
//! iteration loops. NEVER touches `wgpu` or GPU drivers. Supports:
//! - Perspective & orthographic cameras, near-plane clipping, frustum & backface culling
//! - Perspective-correct interpolation of position, normal, UV, vertex color
//! - Bilinear sRGB/linear texture sampling + UV transform
//! - Cook-Torrance GGX PBR + hemisphere IBL + directional/point/spot lights + directional shadow map
//! - Stylised Toon shading with shadow tint & rim light
//! - Alpha blending (back-to-front) & alpha mask cutoff
//! - All 9 `RenderPassKind` passes (including barycentric wireframe & diagnostic passes)

use crate::config::{
    BackgroundMode, MultiAngleReport, RenderConfig, RenderMetadata, RenderPassKind, ToneMapOperator,
};
use crate::renderer::compose_contact_sheet;
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use bleshy_material::{AlphaMode, MaterialDefinition, ShadingModel};
use bleshy_math::{
    LinearColor, Mat3, Mat4, Vec2, Vec3, Vec4, look_at_rh, normalize_safe, orthographic_rh,
};
use bleshy_scene::{InspectionView, LightKind, Scene};
use bleshy_texture::Texture;
use image::{Rgba, RgbaImage};
use rayon::prelude::*;
use std::path::Path;
use std::time::Instant;

const TILE_SIZE: u32 = 32;

/// Pure-Rust CPU software rasterizer (zero GPU dependencies).
#[derive(Debug, Clone)]
pub struct CpuRasterRenderer {
    budgets: ResourceBudgets,
}

impl CpuRasterRenderer {
    #[must_use]
    pub fn new(budgets: ResourceBudgets) -> Self {
        Self { budgets }
    }

    #[must_use]
    pub fn adapter_name(&self) -> &'static str {
        "Bleshy CPU Tile Rasterizer (pure-Rust/rayon)"
    }

    /// Render `scene` to an in-memory `RgbaImage` + structured `RenderMetadata`.
    pub fn render_scene_rgba(
        &self,
        scene: &mut Scene,
        config: &RenderConfig,
    ) -> BleshyResult<(RgbaImage, RenderMetadata)> {
        scene.update_world_transforms();
        let cam = scene
            .cameras
            .get(&scene.active_camera)
            .cloned()
            .unwrap_or_default();
        self.render_scene_with_camera(scene, &cam, config)
    }

    /// Render `scene` (assuming `update_world_transforms()` has already run) from an explicit
    /// `cam` without mutating or cloning `scene`. Safe to invoke concurrently across views.
    pub fn render_scene_with_camera(
        &self,
        scene: &Scene,
        cam: &bleshy_scene::Camera,
        config: &RenderConfig,
    ) -> BleshyResult<(RgbaImage, RenderMetadata)> {
        let t_total = Instant::now();
        let w = config.width.max(1);
        let h = config.height.max(1);
        self.budgets.check_texture_dimensions(w, h, 4)?;

        let t_prep = Instant::now();
        let aspect = w as f32 / h as f32;
        let view_proj = cam.projection_matrix(aspect) * cam.view_matrix();
        let cam_pos = cam.position;
        let cam_target = cam.target;

        // Collect all light descriptors
        let lights: Vec<CpuLight> = scene
            .lights
            .iter()
            .filter(|l| l.enabled)
            .take(16)
            .map(|l| {
                let color = Vec3::new(l.color.r, l.color.g, l.color.b) * l.intensity;
                match l.kind {
                    LightKind::Directional { direction } => CpuLight {
                        kind: CpuLightKind::Directional,
                        position: Vec3::ZERO,
                        direction: normalize_safe(direction, Vec3::NEG_Y),
                        color,
                        range: 1e6,
                        inner_cos: 1.0,
                        outer_cos: 0.0,
                    },
                    LightKind::Point { position, range } => CpuLight {
                        kind: CpuLightKind::Point,
                        position,
                        direction: Vec3::NEG_Y,
                        color,
                        range: range.max(0.01),
                        inner_cos: 1.0,
                        outer_cos: 0.0,
                    },
                    LightKind::Spot {
                        position,
                        direction,
                        range,
                        inner_cone_deg,
                        outer_cone_deg,
                    } => CpuLight {
                        kind: CpuLightKind::Spot,
                        position,
                        direction: normalize_safe(direction, Vec3::NEG_Y),
                        color,
                        range: range.max(0.01),
                        inner_cos: inner_cone_deg.to_radians().cos(),
                        outer_cos: outer_cone_deg.to_radians().cos(),
                    },
                }
            })
            .collect();

        // Build optional directional shadow map (for FinalColor when enabled)
        let shadow_light = lights
            .iter()
            .find(|l| l.kind == CpuLightKind::Directional)
            .copied();
        let shadow_res = if config.shadows_enabled && config.pass == RenderPassKind::FinalColor {
            config.shadow_resolution.clamp(128, 512)
        } else {
            0
        };

        // Gather all screen-space triangles (opaque & transparent) and optional shadow triangles.
        let mut opaque_tris: Vec<ScreenTri> = Vec::new();
        let mut transparent_tris: Vec<ScreenTri> = Vec::new();
        let mut shadow_world_tris: Vec<[Vec3; 3]> = Vec::new();
        let mut material_table: Vec<CpuMaterial> = Vec::new();
        let mut draw_calls = 0usize;
        let mut total_instances = 0usize;
        let mut total_input_tris = 0usize;
        let mut tex_bytes = 0usize;

        for tex in scene.textures.values() {
            tex_bytes += tex.width as usize * tex.height as usize * 4;
        }

        let mut obj_counter = 1u32;
        let mut scene_bounds = bleshy_math::Aabb::EMPTY;

        for obj in scene.objects.values() {
            if !obj.visible {
                continue;
            }
            let Some(mesh_id) = obj.mesh else {
                continue;
            };
            let Some(mesh_arc) = obj
                .evaluated_mesh
                .as_ref()
                .or_else(|| scene.meshes.get(&mesh_id).map(|m| &m.render))
            else {
                continue;
            };
            let mesh = mesh_arc.as_ref();
            if mesh.indices.len() < 3 || mesh.positions.is_empty() {
                continue;
            }

            let obj_hash = obj_counter;
            obj_counter = obj_counter.wrapping_add(1).max(1);

            let mut transforms: Vec<Mat4> = Vec::with_capacity(obj.instances.len().max(1));
            if obj.instances.is_empty() {
                transforms.push(obj.world_matrix);
            } else {
                for inst in &obj.instances {
                    transforms.push(obj.world_matrix * inst.to_matrix());
                }
            }
            total_instances += transforms.len();

            let submeshes: Vec<(usize, usize, u32)> = if mesh.submeshes.is_empty() {
                vec![(0, mesh.indices.len(), 0)]
            } else {
                mesh.submeshes
                    .iter()
                    .map(|s| {
                        (
                            s.index_offset as usize,
                            (s.index_offset + s.index_count) as usize,
                            s.material_slot,
                        )
                    })
                    .collect()
            };

            for (start_idx, end_idx, slot) in submeshes {
                let end_clamped = end_idx.min(mesh.indices.len());
                if end_clamped < start_idx + 3 {
                    continue;
                }
                draw_calls += 1;

                let mat_id = obj
                    .material_overrides
                    .get(&slot)
                    .copied()
                    .or_else(|| mesh.material_slots.get(slot as usize).and_then(|o| *o));
                let mat_def = if config.solid_clay_override {
                    let mut clay = MaterialDefinition::new("studio_clay");
                    clay.base_color = LinearColor::rgb(0.36, 0.38, 0.41);
                    clay.metallic = 0.0;
                    clay.roughness = 0.48;
                    clay
                } else {
                    mat_id
                        .and_then(|id| scene.materials.resolve(id).ok())
                        .unwrap_or_else(|| MaterialDefinition::new("default"))
                };
                let mat_slot_idx = material_table.len() as u32;
                let base_tex = mat_def
                    .textures
                    .base_color
                    .and_then(|tid| scene.textures.get(&tid).cloned());
                let normal_tex = mat_def
                    .textures
                    .normal
                    .and_then(|tid| scene.textures.get(&tid).cloned());
                let is_transparent =
                    mat_def.alpha_mode == AlphaMode::Blend || mat_def.opacity < 0.999;
                material_table.push(CpuMaterial {
                    def: mat_def,
                    base_tex,
                    normal_tex,
                    mat_hash: mat_slot_idx + 1,
                });
                let mat_ref = &material_table[mat_slot_idx as usize];

                for &model in &transforms {
                    let normal_mat = Mat3::from_mat4(model).inverse().transpose();
                    let mvp = view_proj * model;

                    for tri in mesh.indices[start_idx..end_clamped].chunks_exact(3) {
                        total_input_tris += 1;
                        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                        if i0 >= mesh.positions.len()
                            || i1 >= mesh.positions.len()
                            || i2 >= mesh.positions.len()
                        {
                            continue;
                        }
                        let p0 = mesh.positions[i0];
                        let p1 = mesh.positions[i1];
                        let p2 = mesh.positions[i2];

                        let w0 = (model * p0.extend(1.0)).truncate();
                        let w1 = (model * p1.extend(1.0)).truncate();
                        let w2 = (model * p2.extend(1.0)).truncate();
                        if shadow_res > 0 {
                            scene_bounds.expand_point(w0);
                            scene_bounds.expand_point(w1);
                            scene_bounds.expand_point(w2);
                            shadow_world_tris.push([w0, w1, w2]);
                        }

                        let n0 = normalize_safe(
                            normal_mat * mesh.normals.get(i0).copied().unwrap_or(Vec3::Y),
                            Vec3::Y,
                        );
                        let n1 = normalize_safe(
                            normal_mat * mesh.normals.get(i1).copied().unwrap_or(Vec3::Y),
                            Vec3::Y,
                        );
                        let n2 = normalize_safe(
                            normal_mat * mesh.normals.get(i2).copied().unwrap_or(Vec3::Y),
                            Vec3::Y,
                        );
                        let uv0 = mesh.uvs.get(i0).copied().unwrap_or(Vec2::ZERO);
                        let uv1 = mesh.uvs.get(i1).copied().unwrap_or(Vec2::ZERO);
                        let uv2 = mesh.uvs.get(i2).copied().unwrap_or(Vec2::ZERO);
                        let c0 = mesh.colors.get(i0).copied().unwrap_or([1.0; 4]);
                        let c1 = mesh.colors.get(i1).copied().unwrap_or([1.0; 4]);
                        let c2 = mesh.colors.get(i2).copied().unwrap_or([1.0; 4]);

                        let v0 = ClipVert {
                            clip: mvp * p0.extend(1.0),
                            world: w0,
                            normal: n0,
                            uv: uv0,
                            color: c0,
                        };
                        let v1 = ClipVert {
                            clip: mvp * p1.extend(1.0),
                            world: w1,
                            normal: n1,
                            uv: uv1,
                            color: c1,
                        };
                        let v2 = ClipVert {
                            clip: mvp * p2.extend(1.0),
                            world: w2,
                            normal: n2,
                            uv: uv2,
                            color: c2,
                        };

                        // Clip against near plane (clip.z >= 0.0 and clip.w > 1e-4)
                        let clipped = clip_triangle_near(v0, v1, v2);
                        for k in 1..clipped.len().saturating_sub(1) {
                            let ca = clipped[0];
                            let cb = clipped[k];
                            let cc = clipped[k + 1];
                            if let Some(st) = project_screen_tri(
                                ca,
                                cb,
                                cc,
                                w as f32,
                                h as f32,
                                mat_slot_idx,
                                obj_hash,
                                mat_ref.def.double_sided
                                    || config.pass == RenderPassKind::Wireframe,
                            ) {
                                if is_transparent && config.pass == RenderPassKind::FinalColor {
                                    transparent_tris.push(st);
                                } else {
                                    opaque_tris.push(st);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Optional directional shadow map
        let shadow_map = if shadow_res > 0
            && !shadow_world_tris.is_empty()
            && !scene_bounds.is_empty()
            && let Some(sl) = shadow_light
        {
            Some(build_shadow_map(
                &shadow_world_tris,
                scene_bounds,
                sl.direction,
                shadow_res,
            ))
        } else {
            None
        };

        // Bin triangles into 32x32 screen tiles
        let tiles_x = w.div_ceil(TILE_SIZE);
        let tiles_y = h.div_ceil(TILE_SIZE);
        let tile_count = (tiles_x * tiles_y) as usize;
        let mut opaque_bins: Vec<Vec<u32>> = vec![Vec::new(); tile_count];
        let mut trans_bins: Vec<Vec<u32>> = vec![Vec::new(); tile_count];

        for (ti, st) in opaque_tris.iter().enumerate() {
            let tx0 = (st.min_x.max(0) as u32 / TILE_SIZE).min(tiles_x - 1);
            let tx1 = (st.max_x.max(0) as u32 / TILE_SIZE).min(tiles_x - 1);
            let ty0 = (st.min_y.max(0) as u32 / TILE_SIZE).min(tiles_y - 1);
            let ty1 = (st.max_y.max(0) as u32 / TILE_SIZE).min(tiles_y - 1);
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    opaque_bins[(ty * tiles_x + tx) as usize].push(ti as u32);
                }
            }
        }
        // Sort transparent triangles back-to-front by average depth
        transparent_tris.sort_by(|a, b| b.avg_z.total_cmp(&a.avg_z));
        for (ti, st) in transparent_tris.iter().enumerate() {
            let tx0 = (st.min_x.max(0) as u32 / TILE_SIZE).min(tiles_x - 1);
            let tx1 = (st.max_x.max(0) as u32 / TILE_SIZE).min(tiles_x - 1);
            let ty0 = (st.min_y.max(0) as u32 / TILE_SIZE).min(tiles_y - 1);
            let ty1 = (st.max_y.max(0) as u32 / TILE_SIZE).min(tiles_y - 1);
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    trans_bins[(ty * tiles_x + tx) as usize].push(ti as u32);
                }
            }
        }

        let cpu_prepare_ms = t_prep.elapsed().as_secs_f64() * 1000.0;
        let t_rast = Instant::now();

        let sky_zenith = Vec3::new(
            scene.environment.sky_zenith.r,
            scene.environment.sky_zenith.g,
            scene.environment.sky_zenith.b,
        );
        let sky_horizon = Vec3::new(
            scene.environment.sky_horizon.r,
            scene.environment.sky_horizon.g,
            scene.environment.sky_horizon.b,
        );
        let ground_color = Vec3::new(
            scene.environment.ground_color.r,
            scene.environment.ground_color.g,
            scene.environment.ground_color.b,
        );
        let env_intensity = scene.environment.intensity;
        let env_rotation_rad = scene.environment.rotation_deg.to_radians();
        let env_hdri = scene
            .environment
            .hdr_map
            .and_then(|tid| scene.textures.get(&tid))
            .map(std::convert::AsRef::as_ref);

        let ctx = ShadeContext {
            config,
            cam_pos,
            lights: &lights,
            materials: &material_table,
            shadow_map: shadow_map.as_ref(),
            sky_zenith,
            sky_horizon,
            ground_color,
            env_intensity,
            env_rotation_rad,
            env_hdri,
        };

        // Rasterize all tiles in parallel with rayon!
        let tile_pixels: Vec<(u32, u32, u32, u32, Vec<[u8; 4]>)> = (0..tile_count)
            .into_par_iter()
            .map(|tile_idx| {
                let tx = (tile_idx as u32) % tiles_x;
                let ty = (tile_idx as u32) / tiles_x;
                let x0 = tx * TILE_SIZE;
                let y0 = ty * TILE_SIZE;
                let tw = (w - x0).min(TILE_SIZE);
                let th = (h - y0).min(TILE_SIZE);
                let px_count = (tw * th) as usize;

                let mut color_buf: Vec<[f32; 4]> = Vec::with_capacity(px_count);
                for ly in 0..th {
                    let v_frac = (y0 + ly) as f32 / h as f32;
                    let bg = eval_background(&ctx, v_frac);
                    for _ in 0..tw {
                        color_buf.push(bg);
                    }
                }
                let mut depth_buf = vec![1.0_f32; px_count];

                // Opaque triangles
                for &ti in &opaque_bins[tile_idx] {
                    rasterize_tri_in_tile(
                        &opaque_tris[ti as usize],
                        x0,
                        y0,
                        tw,
                        th,
                        &ctx,
                        &mut color_buf,
                        &mut depth_buf,
                        false,
                    );
                }
                // Transparent triangles (back-to-front, depth test without depth write)
                for &ti in &trans_bins[tile_idx] {
                    rasterize_tri_in_tile(
                        &transparent_tris[ti as usize],
                        x0,
                        y0,
                        tw,
                        th,
                        &ctx,
                        &mut color_buf,
                        &mut depth_buf,
                        true,
                    );
                }

                // Finalize pixel encoding (tonemap + linear->sRGB for FinalColor, direct clamp for diagnostic)
                let out_rgba: Vec<[u8; 4]> = color_buf
                    .into_iter()
                    .map(|c| encode_pixel(c, config))
                    .collect();
                (x0, y0, tw, th, out_rgba)
            })
            .collect();

        let mut img = RgbaImage::new(w, h);
        for (x0, y0, tw, th, buf) in tile_pixels {
            for ly in 0..th {
                let row = (ly * tw) as usize;
                for lx in 0..tw {
                    img.put_pixel(x0 + lx, y0 + ly, Rgba(buf[row + lx as usize]));
                }
            }
        }

        let rast_ms = t_rast.elapsed().as_secs_f64() * 1000.0;
        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;

        let meta = RenderMetadata {
            width: w,
            height: h,
            pass: config.pass,
            quality: config.quality,
            camera_position: cam_pos,
            camera_target: cam_target,
            render_duration_ms: total_ms,
            cpu_prepare_ms,
            gpu_wait_ms: rast_ms,
            readback_copy_ms: 0.0,
            png_encode_ms: 0.0,
            triangle_count: total_input_tris,
            draw_calls,
            instance_count: total_instances,
            texture_memory_bytes: tex_bytes,
            backend: "cpu_tile_raster".into(),
            adapter_name: self.adapter_name().into(),
            output_path: None,
            warnings: Vec::new(),
        };
        Ok((img, meta))
    }

    /// Render `scene` and save directly to PNG.
    pub fn render_to_png(
        &self,
        scene: &mut Scene,
        config: &RenderConfig,
        output_path: impl AsRef<Path>,
    ) -> BleshyResult<(RgbaImage, RenderMetadata)> {
        let out = output_path.as_ref();
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                BleshyError::new(
                    ErrorCode::IoError,
                    format!("failed to create render output directory: {e}"),
                )
            })?;
        }
        let (img, mut meta) = self.render_scene_rgba(scene, config)?;
        let t_png = Instant::now();
        img.save(out).map_err(|e| {
            BleshyError::new(
                ErrorCode::IoError,
                format!("failed to write PNG '{}': {e}", out.display()),
            )
        })?;
        meta.png_encode_ms = t_png.elapsed().as_secs_f64() * 1000.0;
        meta.output_path = Some(out.to_path_buf());
        Ok((img, meta))
    }

    /// Render multiple standard inspection viewpoints and optionally assemble a contact sheet.
    pub fn render_multi_angle(
        &self,
        scene: &mut Scene,
        config: &RenderConfig,
        views: &[InspectionView],
        output_dir: impl AsRef<Path>,
        contact_sheet_name: Option<&str>,
    ) -> BleshyResult<MultiAngleReport> {
        let t0 = Instant::now();
        let dir = output_dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|e| {
            BleshyError::new(
                ErrorCode::IoError,
                format!("failed to create multi-angle directory: {e}"),
            )
        })?;
        let bounds = scene.world_bounds();
        let saved_cam = scene
            .cameras
            .get(&scene.active_camera)
            .cloned()
            .unwrap_or_default();
        let cam_name = scene.active_camera.clone();

        let mut images = Vec::with_capacity(views.len());
        let mut metas = Vec::with_capacity(views.len());
        for &view in views {
            scene
                .cameras
                .entry(cam_name.clone())
                .or_default()
                .frame_aabb(&bounds, view, 1.18);
            let slug = format!("{view:?}").to_lowercase();
            let fname = format!("{slug}.png");
            let fpath = dir.join(&fname);
            let (img, mut meta) = self.render_scene_rgba(scene, config)?;
            let t_png = Instant::now();
            img.save(&fpath).map_err(|e| {
                BleshyError::new(
                    ErrorCode::IoError,
                    format!("failed to write '{}': {e}", fpath.display()),
                )
            })?;
            meta.png_encode_ms = t_png.elapsed().as_secs_f64() * 1000.0;
            meta.output_path = Some(fpath);
            images.push(img);
            metas.push(meta);
        }
        scene.cameras.insert(cam_name, saved_cam);

        let sheet_path = if let Some(sheet_file) = contact_sheet_name {
            let sheet = compose_contact_sheet(&images, 3, 8);
            let p = dir.join(sheet_file);
            sheet.save(&p).map_err(|e| {
                BleshyError::new(
                    ErrorCode::IoError,
                    format!("failed to save contact sheet: {e}"),
                )
            })?;
            Some(p)
        } else {
            None
        };

        Ok(MultiAngleReport {
            view_outputs: metas,
            contact_sheet_path: sheet_path,
            total_duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
        })
    }

    /// Render multiple independent camera viewpoints of `scene` concurrently across CPU cores
    /// without mutating or cloning `scene` (caller must have run `scene.update_world_transforms()`).
    pub fn render_views_parallel(
        &self,
        scene: &Scene,
        cameras: &[(InspectionView, bleshy_scene::Camera)],
        config: &RenderConfig,
    ) -> BleshyResult<Vec<(InspectionView, RgbaImage, f64)>> {
        cameras
            .par_iter()
            .map(|(view, cam)| {
                let t = Instant::now();
                let (img, _meta) = self.render_scene_with_camera(scene, cam, config)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                Ok((*view, img, ms))
            })
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CpuLightKind {
    Directional,
    Point,
    Spot,
}

#[derive(Clone, Copy)]
struct CpuLight {
    kind: CpuLightKind,
    position: Vec3,
    direction: Vec3,
    color: Vec3,
    range: f32,
    inner_cos: f32,
    outer_cos: f32,
}

struct CpuMaterial {
    def: MaterialDefinition,
    base_tex: Option<std::sync::Arc<Texture>>,
    normal_tex: Option<std::sync::Arc<Texture>>,
    mat_hash: u32,
}

#[derive(Clone, Copy)]
struct ClipVert {
    clip: Vec4,
    world: Vec3,
    normal: Vec3,
    uv: Vec2,
    color: [f32; 4],
}

impl ClipVert {
    fn lerp(self, o: Self, t: f32) -> Self {
        Self {
            clip: self.clip.lerp(o.clip, t),
            world: self.world.lerp(o.world, t),
            normal: normalize_safe(self.normal.lerp(o.normal, t), Vec3::Y),
            uv: self.uv.lerp(o.uv, t),
            color: [
                self.color[0] + (o.color[0] - self.color[0]) * t,
                self.color[1] + (o.color[1] - self.color[1]) * t,
                self.color[2] + (o.color[2] - self.color[2]) * t,
                self.color[3] + (o.color[3] - self.color[3]) * t,
            ],
        }
    }
}

/// Clip a single triangle against the near plane (`clip.z >= 0.0` in wgpu [0, 1] depth convention).
fn clip_triangle_near(v0: ClipVert, v1: ClipVert, v2: ClipVert) -> Vec<ClipVert> {
    let input = [v0, v1, v2];
    let mut out = Vec::with_capacity(4);
    for i in 0..3 {
        let a = input[i];
        let b = input[(i + 1) % 3];
        let da = a.clip.z;
        let db = b.clip.z;
        let a_in = da >= 0.0 && a.clip.w > 1e-4;
        let b_in = db >= 0.0 && b.clip.w > 1e-4;
        if a_in {
            out.push(a);
        }
        if a_in != b_in {
            let denom = da - db;
            if denom.abs() > 1e-6 {
                let t = (da / denom).clamp(0.0, 1.0);
                out.push(a.lerp(b, t));
            }
        }
    }
    out
}

#[derive(Clone, Copy)]
struct ScreenTri {
    sx: [f32; 3],
    sy: [f32; 3],
    sz: [f32; 3],
    inv_w: [f32; 3],
    world: [Vec3; 3],
    normal: [Vec3; 3],
    uv: [Vec2; 3],
    color: [[f32; 4]; 3],
    inv_area: f32,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    avg_z: f32,
    mat_idx: u32,
    obj_hash: u32,
}

#[allow(clippy::too_many_arguments)]
fn project_screen_tri(
    a: ClipVert,
    b: ClipVert,
    c: ClipVert,
    width: f32,
    height: f32,
    mat_idx: u32,
    obj_hash: u32,
    double_sided: bool,
) -> Option<ScreenTri> {
    let iw0 = 1.0 / a.clip.w;
    let iw1 = 1.0 / b.clip.w;
    let iw2 = 1.0 / c.clip.w;
    let ndc0 = Vec3::new(a.clip.x * iw0, a.clip.y * iw0, a.clip.z * iw0);
    let ndc1 = Vec3::new(b.clip.x * iw1, b.clip.y * iw1, b.clip.z * iw1);
    let ndc2 = Vec3::new(c.clip.x * iw2, c.clip.y * iw2, c.clip.z * iw2);

    // Quick frustum reject
    if (ndc0.x < -1.0 && ndc1.x < -1.0 && ndc2.x < -1.0)
        || (ndc0.x > 1.0 && ndc1.x > 1.0 && ndc2.x > 1.0)
        || (ndc0.y < -1.0 && ndc1.y < -1.0 && ndc2.y < -1.0)
        || (ndc0.y > 1.0 && ndc1.y > 1.0 && ndc2.y > 1.0)
        || (ndc0.z > 1.0 && ndc1.z > 1.0 && ndc2.z > 1.0)
    {
        return None;
    }

    let sx0 = (ndc0.x * 0.5 + 0.5) * width;
    let sy0 = (0.5 - ndc0.y * 0.5) * height;
    let sx1 = (ndc1.x * 0.5 + 0.5) * width;
    let sy1 = (0.5 - ndc1.y * 0.5) * height;
    let sx2 = (ndc2.x * 0.5 + 0.5) * width;
    let sy2 = (0.5 - ndc2.y * 0.5) * height;

    // Signed screen-space area (Y-down: CCW in NDC -> negative signed area in screen space)
    let mut area = (sx1 - sx0) * (sy2 - sy0) - (sx2 - sx0) * (sy1 - sy0);
    let (v0, v1, v2, sx, sy, sz, inv_w) = if area > 0.0 {
        if !double_sided {
            return None;
        }
        area = -area;
        (
            a,
            c,
            b,
            [sx0, sx2, sx1],
            [sy0, sy2, sy1],
            [ndc0.z, ndc2.z, ndc1.z],
            [iw0, iw2, iw1],
        )
    } else {
        (
            a,
            b,
            c,
            [sx0, sx1, sx2],
            [sy0, sy1, sy2],
            [ndc0.z, ndc1.z, ndc2.z],
            [iw0, iw1, iw2],
        )
    };
    if area.abs() < 1e-4 {
        return None;
    }

    let min_x = sx[0].min(sx[1]).min(sx[2]).floor() as i32;
    let max_x = sx[0].max(sx[1]).max(sx[2]).ceil() as i32;
    let min_y = sy[0].min(sy[1]).min(sy[2]).floor() as i32;
    let max_y = sy[0].max(sy[1]).max(sy[2]).ceil() as i32;
    if max_x < 0 || max_y < 0 || min_x >= width as i32 || min_y >= height as i32 {
        return None;
    }

    Some(ScreenTri {
        sx,
        sy,
        sz,
        inv_w,
        world: [v0.world, v1.world, v2.world],
        normal: [v0.normal, v1.normal, v2.normal],
        uv: [v0.uv, v1.uv, v2.uv],
        color: [v0.color, v1.color, v2.color],
        inv_area: 1.0 / area,
        min_x: min_x.max(0),
        max_x: max_x.min(width as i32 - 1),
        min_y: min_y.max(0),
        max_y: max_y.min(height as i32 - 1),
        avg_z: (sz[0] + sz[1] + sz[2]) / 3.0,
        mat_idx,
        obj_hash,
    })
}

struct ShadowMap {
    res: u32,
    light_vp: Mat4,
    depths: Vec<f32>,
}

impl ShadowMap {
    fn sample_pcf(&self, world_pos: Vec3) -> f32 {
        let clip = self.light_vp * world_pos.extend(1.0);
        if clip.w.abs() < 1e-5 {
            return 1.0;
        }
        let ndc = clip.truncate() / clip.w;
        let u = ndc.x * 0.5 + 0.5;
        let v = 0.5 - ndc.y * 0.5;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) || ndc.z > 1.0 {
            return 1.0;
        }
        let cx = (u * (self.res - 1) as f32).round() as i32;
        let cy = (v * (self.res - 1) as f32).round() as i32;
        let bias = 0.004;
        let mut lit = 0.0_f32;
        let mut taps = 0.0_f32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let sx = (cx + dx).clamp(0, self.res as i32 - 1) as u32;
                let sy = (cy + dy).clamp(0, self.res as i32 - 1) as u32;
                let d = self.depths[(sy * self.res + sx) as usize];
                if ndc.z - bias <= d {
                    lit += 1.0;
                }
                taps += 1.0;
            }
        }
        lit / taps
    }
}

fn build_shadow_map(
    tris: &[[Vec3; 3]],
    bounds: bleshy_math::Aabb,
    light_dir: Vec3,
    res: u32,
) -> ShadowMap {
    let center = bounds.center();
    let radius = bounds.size().length().max(0.5) * 0.65;
    let eye = center - light_dir * (radius * 2.5);
    let up = if light_dir.y.abs() > 0.95 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let view = look_at_rh(eye, center, up);
    let proj = orthographic_rh(-radius, radius, -radius, radius, 0.05, radius * 6.0);
    let light_vp = proj * view;

    let mut depths = vec![1.0_f32; (res * res) as usize];
    let rf = res as f32;

    for &[w0, w1, w2] in tris {
        let c0 = light_vp * w0.extend(1.0);
        let c1 = light_vp * w1.extend(1.0);
        let c2 = light_vp * w2.extend(1.0);
        let s0 = Vec3::new((c0.x * 0.5 + 0.5) * rf, (0.5 - c0.y * 0.5) * rf, c0.z);
        let s1 = Vec3::new((c1.x * 0.5 + 0.5) * rf, (0.5 - c1.y * 0.5) * rf, c1.z);
        let s2 = Vec3::new((c2.x * 0.5 + 0.5) * rf, (0.5 - c2.y * 0.5) * rf, c2.z);

        let area = (s1.x - s0.x) * (s2.y - s0.y) - (s2.x - s0.x) * (s1.y - s0.y);
        if area.abs() < 1e-4 {
            continue;
        }
        let inv_area = 1.0 / area;
        let x0 = s0.x.min(s1.x).min(s2.x).floor().max(0.0) as u32;
        let x1 = s0.x.max(s1.x).max(s2.x).ceil().min(rf - 1.0) as u32;
        let y0 = s0.y.min(s1.y).min(s2.y).floor().max(0.0) as u32;
        let y1 = s0.y.max(s1.y).max(s2.y).ceil().min(rf - 1.0) as u32;

        for y in y0..=y1 {
            let py = y as f32 + 0.5;
            for x in x0..=x1 {
                let px = x as f32 + 0.5;
                let w0b = ((s1.x - px) * (s2.y - py) - (s2.x - px) * (s1.y - py)) * inv_area;
                let w1b = ((s2.x - px) * (s0.y - py) - (s0.x - px) * (s2.y - py)) * inv_area;
                let w2b = 1.0 - w0b - w1b;
                if w0b >= -1e-4 && w1b >= -1e-4 && w2b >= -1e-4 {
                    let z = w0b * s0.z + w1b * s1.z + w2b * s2.z;
                    if z >= 0.0 && z < depths[(y * res + x) as usize] {
                        depths[(y * res + x) as usize] = z;
                    }
                }
            }
        }
    }

    ShadowMap {
        res,
        light_vp,
        depths,
    }
}

struct ShadeContext<'a> {
    config: &'a RenderConfig,
    cam_pos: Vec3,
    lights: &'a [CpuLight],
    materials: &'a [CpuMaterial],
    shadow_map: Option<&'a ShadowMap>,
    sky_zenith: Vec3,
    sky_horizon: Vec3,
    ground_color: Vec3,
    env_intensity: f32,
    env_rotation_rad: f32,
    env_hdri: Option<&'a Texture>,
}

fn eval_background(ctx: &ShadeContext<'_>, v_frac: f32) -> [f32; 4] {
    if ctx.config.pass.is_diagnostic() {
        return match ctx.config.pass {
            RenderPassKind::Depth => [1.0, 1.0, 1.0, 1.0],
            RenderPassKind::SilhouetteMask => [0.0, 0.0, 0.0, 1.0],
            RenderPassKind::Wireframe => [0.07, 0.08, 0.10, 1.0],
            _ => [0.0, 0.0, 0.0, 0.0],
        };
    }
    match ctx.config.background {
        BackgroundMode::Transparent => [0.0, 0.0, 0.0, 0.0],
        BackgroundMode::Solid { color } => [color.r, color.g, color.b, color.a],
        BackgroundMode::StudioBackdrop {
            center,
            edge,
            top_lift,
        } => {
            let t = (1.0 - v_frac).clamp(0.0, 1.0);
            let radial = ((v_frac - 0.5).abs() * 1.9).clamp(0.0, 1.0);
            let c0 = Vec3::new(center.r, center.g, center.b);
            let c1 = Vec3::new(edge.r, edge.g, edge.b);
            let ct = Vec3::new(top_lift.r, top_lift.g, top_lift.b);
            let grad = c0.lerp(c1, radial * radial);
            let c = grad.lerp(ct, t * 0.16 * (1.0 - radial * 0.6));
            [c.x, c.y, c.z, 1.0]
        }
        BackgroundMode::SkyGradient => {
            let t = (1.0 - v_frac).clamp(0.0, 1.0);
            let c = if t >= 0.5 {
                ctx.sky_horizon.lerp(ctx.sky_zenith, (t - 0.5) * 2.0)
            } else {
                ctx.ground_color.lerp(ctx.sky_horizon, t * 2.0)
            };
            [c.x, c.y, c.z, 1.0]
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rasterize_tri_in_tile(
    st: &ScreenTri,
    tile_x0: u32,
    tile_y0: u32,
    tw: u32,
    th: u32,
    ctx: &ShadeContext<'_>,
    color_buf: &mut [[f32; 4]],
    depth_buf: &mut [f32],
    alpha_blend: bool,
) {
    let rx0 = (st.min_x.max(tile_x0 as i32) as u32).min(tile_x0 + tw - 1);
    let rx1 = (st.max_x.min((tile_x0 + tw - 1) as i32) as u32).max(tile_x0);
    let ry0 = (st.min_y.max(tile_y0 as i32) as u32).min(tile_y0 + th - 1);
    let ry1 = (st.max_y.min((tile_y0 + th - 1) as i32) as u32).max(tile_y0);

    let mat = &ctx.materials[st.mat_idx as usize];
    let (x0, x1, x2) = (st.sx[0], st.sx[1], st.sx[2]);
    let (y0, y1, y2) = (st.sy[0], st.sy[1], st.sy[2]);

    for py_i in ry0..=ry1 {
        let py = py_i as f32 + 0.5;
        let row = ((py_i - tile_y0) * tw) as usize;
        for px_i in rx0..=rx1 {
            let px = px_i as f32 + 0.5;
            let b0 = ((x1 - px) * (y2 - py) - (x2 - px) * (y1 - py)) * st.inv_area;
            if b0 < -1e-4 {
                continue;
            }
            let b1 = ((x2 - px) * (y0 - py) - (x0 - px) * (y2 - py)) * st.inv_area;
            if b1 < -1e-4 {
                continue;
            }
            let b2 = 1.0 - b0 - b1;
            if b2 < -1e-4 {
                continue;
            }

            let z = b0 * st.sz[0] + b1 * st.sz[1] + b2 * st.sz[2];
            if !(0.0..=1.0).contains(&z) {
                continue;
            }
            let pidx = row + (px_i - tile_x0) as usize;
            if z >= depth_buf[pidx] {
                continue;
            }

            // Perspective-correct interpolation weights
            let pw0 = b0 * st.inv_w[0];
            let pw1 = b1 * st.inv_w[1];
            let pw2 = b2 * st.inv_w[2];
            let inv_pw = 1.0 / (pw0 + pw1 + pw2).max(1e-8);
            let k0 = pw0 * inv_pw;
            let k1 = pw1 * inv_pw;
            let k2 = pw2 * inv_pw;

            let uv = st.uv[0] * k0 + st.uv[1] * k1 + st.uv[2] * k2;
            let vcol = [
                st.color[0][0] * k0 + st.color[1][0] * k1 + st.color[2][0] * k2,
                st.color[0][1] * k0 + st.color[1][1] * k1 + st.color[2][1] * k2,
                st.color[0][2] * k0 + st.color[1][2] * k1 + st.color[2][2] * k2,
                st.color[0][3] * k0 + st.color[1][3] * k1 + st.color[2][3] * k2,
            ];

            let mut base = Vec3::new(
                mat.def.base_color.r * vcol[0],
                mat.def.base_color.g * vcol[1],
                mat.def.base_color.b * vcol[2],
            );
            let mut alpha = mat.def.opacity * vcol[3];
            if let Some(tex) = &mat.base_tex {
                let tuv = Vec2::new(
                    uv.x * mat.def.uv_scale.x + mat.def.uv_offset.x,
                    uv.y * mat.def.uv_scale.y + mat.def.uv_offset.y,
                );
                let s = tex.sample(tuv);
                base *= Vec3::new(s.r, s.g, s.b);
                alpha *= s.a;
            }

            if mat.def.alpha_mode == AlphaMode::Mask && alpha < mat.def.alpha_cutoff {
                continue;
            }

            let world_pos = st.world[0] * k0 + st.world[1] * k1 + st.world[2] * k2;
            let mut normal = normalize_safe(
                st.normal[0] * k0 + st.normal[1] * k1 + st.normal[2] * k2,
                Vec3::Y,
            );
            // Tangent-space normal mapping on CPU when a normal texture is bound.
            if let Some(ntex) = &mat.normal_tex {
                let tuv = Vec2::new(
                    uv.x * mat.def.uv_scale.x + mat.def.uv_offset.x,
                    uv.y * mat.def.uv_scale.y + mat.def.uv_offset.y,
                );
                let ns = ntex.sample(tuv);
                let ts = Vec3::new(
                    (ns.r * 2.0 - 1.0) * mat.def.normal_strength,
                    (ns.g * 2.0 - 1.0) * mat.def.normal_strength,
                    (ns.b * 2.0 - 1.0).max(0.1),
                );
                let up_ref = if normal.y.abs() > 0.95 {
                    Vec3::X
                } else {
                    Vec3::Y
                };
                let t_vec = normalize_safe(up_ref.cross(normal), Vec3::X);
                let b_vec = normal.cross(t_vec);
                normal = normalize_safe(t_vec * ts.x + b_vec * ts.y + normal * ts.z, normal);
            }

            let mut mat_metallic = mat.def.metallic;
            let mut mat_roughness = mat.def.roughness;
            if let Some(ref g) = mat.def.graph {
                let order: Vec<u32> = g.nodes.iter().map(|n| n.id).collect();
                let gctx = bleshy_material::SurfaceEvalContext {
                    uv,
                    object_pos: world_pos,
                    world_pos,
                    normal,
                    curvature: 0.0,
                    region: "",
                };
                let fallback = bleshy_material::EvaluatedSurface {
                    base_color: LinearColor::new(base.x, base.y, base.z, alpha),
                    metallic: mat_metallic,
                    roughness: mat_roughness,
                    emissive: mat.def.emissive,
                    opacity: alpha,
                    ao: 1.0,
                    height: 0.0,
                };
                let g_out = g.evaluate_cpu(&order, &gctx, fallback);
                base = Vec3::new(g_out.base_color.r, g_out.base_color.g, g_out.base_color.b);
                alpha = g_out.opacity;
                mat_metallic = g_out.metallic;
                mat_roughness = g_out.roughness;
            }

            let shaded = match ctx.config.pass {
                RenderPassKind::FinalColor => shade_pbr_or_toon(
                    ctx,
                    mat,
                    world_pos,
                    normal,
                    base,
                    alpha,
                    mat_metallic,
                    mat_roughness,
                ),
                RenderPassKind::UnlitBaseColor => [base.x, base.y, base.z, 1.0],
                RenderPassKind::Depth => [z, z, z, 1.0],
                RenderPassKind::WorldNormals => [
                    normal.x * 0.5 + 0.5,
                    normal.y * 0.5 + 0.5,
                    normal.z * 0.5 + 0.5,
                    1.0,
                ],
                RenderPassKind::ObjectId => hash_to_color(st.obj_hash),
                RenderPassKind::MaterialId => hash_to_color(mat.mat_hash),
                RenderPassKind::SilhouetteMask => [1.0, 1.0, 1.0, 1.0],
                RenderPassKind::Wireframe => {
                    let edge = b0.min(b1).min(b2);
                    if edge < 0.035 {
                        [0.92, 0.96, 1.0, 1.0]
                    } else {
                        [0.14, 0.16, 0.20, 1.0]
                    }
                }
                RenderPassKind::AmbientOcclusion => {
                    let ao = (0.35 + 0.65 * (normal.y * 0.5 + 0.5)).clamp(0.0, 1.0);
                    [ao, ao, ao, 1.0]
                }
            };

            if alpha_blend {
                let dst = color_buf[pidx];
                let a = shaded[3].clamp(0.0, 1.0);
                color_buf[pidx] = [
                    shaded[0] * a + dst[0] * (1.0 - a),
                    shaded[1] * a + dst[1] * (1.0 - a),
                    shaded[2] * a + dst[2] * (1.0 - a),
                    (a + dst[3] * (1.0 - a)).clamp(0.0, 1.0),
                ];
            } else {
                depth_buf[pidx] = z;
                color_buf[pidx] = shaded;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn shade_pbr_or_toon(
    ctx: &ShadeContext<'_>,
    mat: &CpuMaterial,
    world_pos: Vec3,
    n: Vec3,
    base: Vec3,
    alpha: f32,
    metallic_in: f32,
    roughness_in: f32,
) -> [f32; 4] {
    let v = normalize_safe(ctx.cam_pos - world_pos, Vec3::Z);
    let ndotv = n.dot(v).max(1e-4);
    let metallic = metallic_in.clamp(0.0, 1.0);
    let roughness = roughness_in.clamp(0.04, 1.0);
    let f0 = Vec3::splat(0.04).lerp(base, metallic);

    let shadow = ctx.shadow_map.map_or(1.0, |sm| sm.sample_pcf(world_pos));

    let mut lo = Vec3::ZERO;

    match mat.def.shading_model {
        ShadingModel::Unlit => {
            lo = base;
        }
        ShadingModel::Toon => {
            let toon = &mat.def.toon;
            let bands = toon.bands.max(2) as f32;
            let mut key_ramp = 0.0_f32;
            let mut key_tint = Vec3::ONE;
            let mut fill_lift = Vec3::ZERO;
            let mut spec_total = Vec3::ZERO;
            let mut has_key = false;

            for (li, light) in ctx.lights.iter().enumerate() {
                let (l_dir, atten) = eval_light_dir_atten(light, world_pos);
                let sh = if li == 0 && light.kind == CpuLightKind::Directional {
                    shadow
                } else {
                    1.0
                };
                let l_max = light.color.x.max(light.color.y).max(light.color.z).max(1.0);
                let norm_col = light.color / l_max;
                let raw_ndl = n.dot(l_dir);

                if !has_key {
                    has_key = true;
                    let lit_raw = ((raw_ndl + 0.15) * sh).clamp(0.0, 1.0);
                    let stepped = (lit_raw * bands).floor() / (bands - 1.0).max(1.0);
                    let t = ((lit_raw - 0.18) / (0.34 - 0.18)).clamp(0.0, 1.0);
                    let soft_term = t * t * (3.0 - 2.0 * t);
                    key_ramp = (soft_term * 0.55 + stepped * 0.45).clamp(0.0, 1.0);
                    key_tint = Vec3::ONE.lerp(norm_col, 0.45);
                } else {
                    fill_lift += norm_col * (raw_ndl.max(0.0) * atten * sh * 0.16);
                }

                // Stylised specular
                let h = normalize_safe(l_dir + v, n);
                let spec_amt = n.dot(h).max(0.0).powf(36.0);
                let thresh = toon.specular_threshold.clamp(0.05, 0.99);
                let st = ((spec_amt - (thresh - 0.03)) / 0.06).clamp(0.0, 1.0);
                let spec_band = st * st * (3.0 - 2.0 * st) * toon.specular_strength * sh;
                let w_spec = if li == 0 { 1.0 } else { 0.35 };
                spec_total += norm_col * (spec_band * atten * w_spec);
            }
            let shadow_tint = Vec3::new(toon.shadow_tint.r, toon.shadow_tint.g, toon.shadow_tint.b);
            let cel_base = (base * shadow_tint).lerp(base * key_tint, key_ramp);
            let fill_clamped = fill_lift.min(Vec3::splat(0.24));
            let hemi_t = (n.y * 0.5 + 0.5).clamp(0.0, 1.0);
            let env_fill =
                base * ctx.ground_color.lerp(ctx.sky_zenith, hemi_t) * (ctx.env_intensity * 0.14);
            let rim_mask = 0.35 + 0.65 * key_ramp;
            let rim = (1.0 - ndotv).powf(toon.rim_power.max(1.2)) * toon.rim_strength * rim_mask;
            let rim_col =
                Vec3::new(toon.rim_color.r, toon.rim_color.g, toon.rim_color.b) * (rim * 0.55);
            lo += cel_base * (Vec3::ONE + fill_clamped) + env_fill + spec_total * 0.45 + rim_col;
        }
        ShadingModel::PbrMetallicRoughness => {
            let a = roughness * roughness;
            let a2 = a * a;
            let k = (roughness + 1.0).powi(2) / 8.0;

            for (li, light) in ctx.lights.iter().enumerate() {
                let (l_dir, atten) = eval_light_dir_atten(light, world_pos);
                let ndotl = n.dot(l_dir).max(0.0);
                if ndotl <= 0.0 || atten <= 0.0 {
                    continue;
                }
                let sh = if li == 0 && light.kind == CpuLightKind::Directional {
                    shadow
                } else {
                    1.0
                };
                let h = normalize_safe(v + l_dir, n);
                let ndoth = n.dot(h).max(0.0);
                let hdotv = h.dot(v).max(0.0);

                // GGX NDF
                let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
                let d = a2 / (std::f32::consts::PI * denom * denom).max(1e-6);
                // Smith geometry
                let gv = ndotv / (ndotv * (1.0 - k) + k);
                let gl = ndotl / (ndotl * (1.0 - k) + k);
                let g = gv * gl;
                // Schlick Fresnel
                let fres = f0 + (Vec3::ONE - f0) * (1.0 - hdotv).powi(5);

                let spec = (d * g * fres) / (4.0 * ndotv * ndotl).max(1e-4);
                let kd = (Vec3::ONE - fres) * (1.0 - metallic);
                let diff = kd * base * std::f32::consts::FRAC_1_PI;
                lo += (diff + spec) * light.color * (atten * ndotl * sh);
            }

            // Equirectangular HDRI IBL when bound, otherwise hemisphere procedural IBL ambient
            let r_dir = (-v) - n * (2.0 * (-v).dot(n));
            let (hemi, env_spec) = if let Some(hdri) = ctx.env_hdri {
                let sample_eq = |dir: Vec3| -> Vec3 {
                    let c = ctx.env_rotation_rad.cos();
                    let s = ctx.env_rotation_rad.sin();
                    let d = normalize_safe(
                        Vec3::new(dir.x * c - dir.z * s, dir.y, dir.x * s + dir.z * c),
                        Vec3::Y,
                    );
                    let u = (d.z.atan2(d.x) / std::f32::consts::TAU + 0.5).rem_euclid(1.0);
                    let tv =
                        (d.y.clamp(-1.0, 1.0).acos() / std::f32::consts::PI).clamp(0.002, 0.998);
                    let col = hdri.sample(Vec2::new(u, tv));
                    Vec3::new(col.r, col.g, col.b) * ctx.env_intensity
                };
                (sample_eq(n), sample_eq(r_dir) * (1.0 - roughness * 0.55))
            } else {
                let sky_t = (n.y * 0.5 + 0.5).clamp(0.0, 1.0);
                let h = ctx.ground_color.lerp(ctx.sky_zenith, sky_t) * ctx.env_intensity;
                let refl_t = (r_dir.y * 0.5 + 0.5).clamp(0.0, 1.0);
                let es = ctx
                    .ground_color
                    .lerp(ctx.sky_horizon.lerp(ctx.sky_zenith, refl_t), refl_t)
                    * ctx.env_intensity
                    * (1.0 - roughness * 0.7);
                (h, es)
            };
            let fres_env = f0 + (Vec3::splat(1.0 - roughness).max(f0) - f0) * (1.0 - ndotv).powi(5);
            let kd_env = (Vec3::ONE - fres_env) * (1.0 - metallic);
            lo += (kd_env * base * hemi + fres_env * env_spec) * 0.45;
        }
    }

    // Emissive contribution
    let em = Vec3::new(mat.def.emissive.r, mat.def.emissive.g, mat.def.emissive.b)
        * mat.def.emissive_strength;
    lo += em;
    [lo.x, lo.y, lo.z, alpha]
}

fn eval_light_dir_atten(light: &CpuLight, world_pos: Vec3) -> (Vec3, f32) {
    match light.kind {
        CpuLightKind::Directional => (-light.direction, 1.0),
        CpuLightKind::Point => {
            let d = light.position - world_pos;
            let dist = d.length().max(1e-4);
            let atten =
                ((1.0 - (dist / light.range).powi(4)).max(0.0)).powi(2) / (dist * dist + 1.0);
            (d / dist, atten)
        }
        CpuLightKind::Spot => {
            let d = light.position - world_pos;
            let dist = d.length().max(1e-4);
            let dir = d / dist;
            let cos_theta = (-dir).dot(light.direction);
            let cone = ((cos_theta - light.outer_cos)
                / (light.inner_cos - light.outer_cos).max(1e-4))
            .clamp(0.0, 1.0);
            let atten = ((1.0 - (dist / light.range).powi(4)).max(0.0)).powi(2)
                / (dist * dist + 1.0)
                * cone;
            (dir, atten)
        }
    }
}

fn hash_to_color(id: u32) -> [f32; 4] {
    let mut x = id.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    let r = ((x & 0xFF) as f32) / 255.0;
    let g = (((x >> 8) & 0xFF) as f32) / 255.0;
    let b = (((x >> 16) & 0xFF) as f32) / 255.0;
    [r.max(0.15), g.max(0.15), b.max(0.15), 1.0]
}

fn encode_pixel(c: [f32; 4], config: &RenderConfig) -> [u8; 4] {
    let (r, g, b) = if config.pass == RenderPassKind::FinalColor {
        let mut rgb = Vec3::new(
            c[0] * config.exposure * config.white_balance[0],
            c[1] * config.exposure * config.white_balance[1],
            c[2] * config.exposure * config.white_balance[2],
        )
        .max(Vec3::ZERO);
        rgb = match config.tonemap {
            ToneMapOperator::None => rgb,
            ToneMapOperator::Reinhard => rgb / (rgb + Vec3::ONE),
            ToneMapOperator::AcesFilmic | ToneMapOperator::AgX => {
                let a = 2.51_f32;
                let b = 0.03_f32;
                let cc = 2.43_f32;
                let d = 0.59_f32;
                let e = 0.14_f32;
                ((rgb * (a * rgb + Vec3::splat(b)))
                    / (rgb * (cc * rgb + Vec3::splat(d)) + Vec3::splat(e)))
                .clamp(Vec3::ZERO, Vec3::ONE)
            }
        };
        let srgb = LinearColor::rgb(rgb.x, rgb.y, rgb.z).to_srgb_u8();
        return [
            srgb.r,
            srgb.g,
            srgb.b,
            (c[3].clamp(0.0, 1.0) * 255.0).round() as u8,
        ];
    } else {
        (
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
        )
    };
    [
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
        (c[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}
