//! Native headless `wgpu` 31 GPU renderer: cached mesh/texture uploads, instanced rendering,
//! frustum culling, shadow mapping, MSAA, SSAO, bloom/tonemapping, stylised outlines,
//! 9 diagnostic passes, PNG & HDR output, and multi-angle contact sheets.

use crate::config::{
    BackgroundMode, MultiAngleReport, RenderConfig, RenderMetadata, RenderPassKind,
};
use crate::context::GpuContext;
use crate::{
    SHADER_FXAA, SHADER_GROUND, SHADER_MASK, SHADER_OUTLINE, SHADER_PBR_MAIN, SHADER_POSTPROCESS,
    SHADER_POSTPROCESS_MSAA, SHADER_SHADOW, SHADER_SKY,
};
use bleshy_core::{
    BleshyError, BleshyResult, ErrorCode, MeshId, ObjectId, ResourceBudgets, RevisionId, TextureId,
};
use bleshy_material::{AlphaMode, MaterialDefinition, ShadingModel};
use bleshy_math::{
    BoundingSphere, LinearColor, Mat3, Mat4, Vec3, look_at_rh, normalize_safe, orthographic_rh,
};
use bleshy_mesh::{GpuVertex, RenderMesh};
use bleshy_scene::{CameraProjection, InspectionView, LightKind, Scene};
use bleshy_texture::Texture;
use bytemuck::{Pod, Zeroable};
use image::{ImageFormat, Rgba, RgbaImage};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct InstanceGpu {
    model: [[f32; 4]; 4],
    norm_0: [f32; 3],
    norm_1: [f32; 3],
    norm_2: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct LightGpu {
    pos_or_dir: [f32; 4],
    spot_dir_range: [f32; 4],
    color_intensity: [f32; 4],
    cones_enabled: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SceneGpu {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    camera_params: [f32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    ground_color: [f32; 4],
    env_extra: [f32; 4],
    lights: [LightGpu; 16],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialGpu {
    base_color: [f32; 4],
    pbr_params: [f32; 4],
    emissive_opacity: [f32; 4],
    mode_clearcoat: [f32; 4],
    ext_params: [f32; 4],
    sheen: [f32; 4],
    subsurface: [f32; 4],
    toon_shadow: [f32; 4],
    toon_rim: [f32; 4],
    toon_spec_flags: [f32; 4],
    uv_transform: [f32; 4],
    ids_and_flags: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowUniformGpu {
    light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OutlineSceneGpu {
    view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OutlineParamsGpu {
    color: [f32; 4],
    width_pad: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SkyUniformGpu {
    inv_view_proj: [[f32; 4]; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    ground_color: [f32; 4],
    bg_mode: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GroundUniformGpu {
    plane: [f32; 4],
    params: [f32; 4],
    minor_color: [f32; 4],
    major_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniformGpu {
    params: [f32; 4],
    effects: [f32; 4],
    white_balance: [f32; 4],
    viewport_fx: [f32; 4],
    sel_color: [f32; 4],
    hov_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FxaaUniformGpu {
    params: [f32; 4],
    flags: [f32; 4],
    sel_color: [f32; 4],
    hov_color: [f32; 4],
}

struct GpuMesh {
    revision: RevisionId,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    wire_ibuf: Option<wgpu::Buffer>,
    index_count: u32,
    wire_index_count: u32,
    bytes: usize,
    last_used_frame: u64,
}

struct GpuTex {
    revision: RevisionId,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    bytes: usize,
    last_used_frame: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TargetKey {
    width: u32,
    height: u32,
    msaa: u32,
}

struct CachedShadowMap {
    resolution: u32,
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    scene_hash: Option<u64>,
}

struct CachedTargets {
    key: TargetKey,
    hdr_tex: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    _msaa_tex: Option<wgpu::Texture>,
    msaa_view: Option<wgpu::TextureView>,
    _depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    _depth_1x_tex: Option<wgpu::Texture>,
    depth_1x_view: Option<wgpu::TextureView>,
    _sel_mask_tex: wgpu::Texture,
    sel_mask_view: wgpu::TextureView,
    _aa_tex: wgpu::Texture,
    aa_view: wgpu::TextureView,
    out_tex: wgpu::Texture,
    out_view: wgpu::TextureView,
    staging: wgpu::Buffer,
    padded_bpr: u32,
}

/// Reusable headless GPU renderer holding compiled pipelines and resource caches.
pub struct HeadlessRenderer {
    pub ctx: GpuContext,
    scene_bgl: wgpu::BindGroupLayout,
    mat_bgl: wgpu::BindGroupLayout,
    shadow_bgl: wgpu::BindGroupLayout,
    outline_scene_bgl: wgpu::BindGroupLayout,
    outline_mat_bgl: wgpu::BindGroupLayout,
    ground_bgl: wgpu::BindGroupLayout,
    sky_bgl: wgpu::BindGroupLayout,
    post_bgl: wgpu::BindGroupLayout,
    post_msaa_bgl: wgpu::BindGroupLayout,
    fxaa_bgl: wgpu::BindGroupLayout,

    pbr_layout: wgpu::PipelineLayout,
    pbr_opaque_1x: wgpu::RenderPipeline,
    pbr_opaque_4x: wgpu::RenderPipeline,
    pbr_double_1x: wgpu::RenderPipeline,
    pbr_double_4x: wgpu::RenderPipeline,
    pbr_blend_1x: wgpu::RenderPipeline,
    pbr_blend_4x: wgpu::RenderPipeline,
    /// Bounded cache of runtime-compiled `MaterialGraph` GPU render pipelines (max 32 entries).
    graph_pipelines: HashMap<u64, wgpu::RenderPipeline>,
    shadow_pipeline: wgpu::RenderPipeline,
    depth_prepass_pipeline: wgpu::RenderPipeline,
    outline_1x: wgpu::RenderPipeline,
    outline_4x: wgpu::RenderPipeline,
    wireframe_1x: wgpu::RenderPipeline,
    wireframe_4x: wgpu::RenderPipeline,
    ground_1x: wgpu::RenderPipeline,
    ground_4x: wgpu::RenderPipeline,
    mask_pipeline: wgpu::RenderPipeline,
    sky_1x: wgpu::RenderPipeline,
    sky_4x: wgpu::RenderPipeline,
    post_pipeline: wgpu::RenderPipeline,
    post_pipeline_4x: wgpu::RenderPipeline,
    fxaa_pipeline: wgpu::RenderPipeline,

    mat_sampler: wgpu::Sampler,
    shadow_sampler: wgpu::Sampler,
    post_sampler: wgpu::Sampler,

    white_tex_view: wgpu::TextureView,
    flat_normal_view: wgpu::TextureView,
    black_tex_view: wgpu::TextureView,

    mesh_cache: HashMap<(MeshId, Option<ObjectId>), GpuMesh>,
    tex_cache: HashMap<TextureId, GpuTex>,
    tex_cache_budget_bytes: usize,
    mesh_cache_budget_bytes: usize,
    frame_counter: u64,
    cached_targets: Vec<CachedTargets>,
    shadow_map: Option<CachedShadowMap>,
    shadow_cache_hits: u64,
    target_allocations: u64,
}

impl std::fmt::Debug for HeadlessRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeadlessRenderer")
            .field("adapter", &self.ctx.adapter_info.name)
            .field("cached_meshes", &self.mesh_cache.len())
            .field("cached_textures", &self.tex_cache.len())
            .finish()
    }
}

impl HeadlessRenderer {
    /// Initialize GPU device and compile all WGSL render pipelines.
    pub fn new() -> BleshyResult<Self> {
        let ctx = GpuContext::new_headless()?;
        let dev = &ctx.device;

        let pbr_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pbr_main"),
            source: wgpu::ShaderSource::Wgsl(SHADER_PBR_MAIN.into()),
        });
        let shadow_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SHADOW.into()),
        });
        let outline_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("outline"),
            source: wgpu::ShaderSource::Wgsl(SHADER_OUTLINE.into()),
        });
        let sky_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SKY.into()),
        });
        let post_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("postprocess"),
            source: wgpu::ShaderSource::Wgsl(SHADER_POSTPROCESS.into()),
        });
        let post_msaa_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("postprocess_msaa"),
            source: wgpu::ShaderSource::Wgsl(SHADER_POSTPROCESS_MSAA.into()),
        });
        let fxaa_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fxaa"),
            source: wgpu::ShaderSource::Wgsl(SHADER_FXAA.into()),
        });
        let ground_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ground"),
            source: wgpu::ShaderSource::Wgsl(SHADER_GROUND.into()),
        });
        let mask_sm = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mask"),
            source: wgpu::ShaderSource::Wgsl(SHADER_MASK.into()),
        });

        let scene_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene_bgl"),
            entries: &[
                bgl_uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                bgl_tex_2d(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let mat_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mat_bgl"),
            entries: &[
                bgl_uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                bgl_tex_2d(1),
                bgl_tex_2d(2),
                bgl_tex_2d(3),
                bgl_tex_2d(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                bgl_tex_2d(6),
            ],
        });

        let shadow_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_bgl"),
            entries: &[bgl_uniform(0, wgpu::ShaderStages::VERTEX)],
        });
        let outline_scene_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline_scene_bgl"),
            entries: &[bgl_uniform(0, wgpu::ShaderStages::VERTEX)],
        });
        let outline_mat_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline_mat_bgl"),
            entries: &[bgl_uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let ground_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground_bgl"),
            entries: &[bgl_uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let sky_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky_bgl"),
            entries: &[bgl_uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let post_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post_bgl"),
            entries: &[
                bgl_uniform(0, wgpu::ShaderStages::FRAGMENT),
                bgl_tex_2d(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                bgl_tex_2d(4),
            ],
        });
        let post_msaa_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post_msaa_bgl"),
            entries: &[
                bgl_uniform(0, wgpu::ShaderStages::FRAGMENT),
                bgl_tex_2d(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                bgl_tex_2d(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
            ],
        });
        let fxaa_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fxaa_bgl"),
            entries: &[
                bgl_uniform(0, wgpu::ShaderStages::FRAGMENT),
                bgl_tex_2d(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                bgl_tex_2d(3),
            ],
        });

        let pbr_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pbr_layout"),
            bind_group_layouts: &[Some(&scene_bgl), Some(&mat_bgl)],
            immediate_size: 0,
        });
        let shadow_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_layout"),
            bind_group_layouts: &[Some(&shadow_bgl)],
            immediate_size: 0,
        });
        let outline_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outline_layout"),
            bind_group_layouts: &[Some(&outline_scene_bgl), Some(&outline_mat_bgl)],
            immediate_size: 0,
        });
        let ground_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ground_layout"),
            bind_group_layouts: &[Some(&scene_bgl), Some(&ground_bgl)],
            immediate_size: 0,
        });
        let sky_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_layout"),
            bind_group_layouts: &[Some(&sky_bgl)],
            immediate_size: 0,
        });
        let post_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post_layout"),
            bind_group_layouts: &[Some(&post_bgl)],
            immediate_size: 0,
        });
        let post_msaa_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post_msaa_layout"),
            bind_group_layouts: &[Some(&post_msaa_bgl)],
            immediate_size: 0,
        });
        let fxaa_layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fxaa_layout"),
            bind_group_layouts: &[Some(&fxaa_bgl)],
            immediate_size: 0,
        });

        let pbr_opaque_1x =
            create_pbr_pipeline(dev, &pbr_layout, &pbr_sm, 1, Some(wgpu::Face::Back), false);
        let pbr_opaque_4x =
            create_pbr_pipeline(dev, &pbr_layout, &pbr_sm, 4, Some(wgpu::Face::Back), false);
        let pbr_double_1x = create_pbr_pipeline(dev, &pbr_layout, &pbr_sm, 1, None, false);
        let pbr_double_4x = create_pbr_pipeline(dev, &pbr_layout, &pbr_sm, 4, None, false);
        let pbr_blend_1x = create_pbr_pipeline(dev, &pbr_layout, &pbr_sm, 1, None, true);
        let pbr_blend_4x = create_pbr_pipeline(dev, &pbr_layout, &pbr_sm, 4, None, true);
        let shadow_pipeline = create_shadow_pipeline(dev, &shadow_layout, &shadow_sm);
        let depth_prepass_pipeline = create_depth_prepass_pipeline(dev, &shadow_layout, &shadow_sm);
        let outline_1x = create_outline_pipeline(dev, &outline_layout, &outline_sm, 1);
        let outline_4x = create_outline_pipeline(dev, &outline_layout, &outline_sm, 4);
        let wireframe_1x = create_wireframe_pipeline(dev, &outline_layout, &outline_sm, 1);
        let wireframe_4x = create_wireframe_pipeline(dev, &outline_layout, &outline_sm, 4);
        let ground_1x = create_ground_pipeline(dev, &ground_layout, &ground_sm, 1);
        let ground_4x = create_ground_pipeline(dev, &ground_layout, &ground_sm, 4);
        let mask_pipeline = create_mask_pipeline(dev, &outline_layout, &mask_sm);
        let sky_1x = create_sky_pipeline(dev, &sky_layout, &sky_sm, 1);
        let sky_4x = create_sky_pipeline(dev, &sky_layout, &sky_sm, 4);
        let post_pipeline = create_post_pipeline(dev, &post_layout, &post_sm, "vs_post", "fs_post");
        let post_pipeline_4x = create_post_pipeline(
            dev,
            &post_msaa_layout,
            &post_msaa_sm,
            "vs_post",
            "fs_post_msaa",
        );
        let fxaa_pipeline = create_post_pipeline(dev, &fxaa_layout, &fxaa_sm, "vs_fxaa", "fs_fxaa");

        let mat_sampler = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mat_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            // Preserve the narrow axis of a texel footprint on oblique surfaces.
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let shadow_sampler = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let post_sampler = dev.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let white_tex = upload_rgba_tex(
            dev,
            &ctx.queue,
            "default_white",
            1,
            1,
            &[255, 255, 255, 255],
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let flat_normal_tex = upload_rgba_tex(
            dev,
            &ctx.queue,
            "default_normal",
            1,
            1,
            &[128, 128, 255, 255],
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let black_tex = upload_rgba_tex(
            dev,
            &ctx.queue,
            "default_black",
            1,
            1,
            &[0, 0, 0, 0],
            wgpu::TextureFormat::Rgba8Unorm,
        );

        Ok(Self {
            ctx,
            scene_bgl,
            mat_bgl,
            shadow_bgl,
            outline_scene_bgl,
            outline_mat_bgl,
            ground_bgl,
            sky_bgl,
            post_bgl,
            post_msaa_bgl,
            fxaa_bgl,
            pbr_layout,
            pbr_opaque_1x,
            pbr_opaque_4x,
            pbr_double_1x,
            pbr_double_4x,
            pbr_blend_1x,
            pbr_blend_4x,
            graph_pipelines: HashMap::new(),
            shadow_pipeline,
            depth_prepass_pipeline,
            outline_1x,
            outline_4x,
            wireframe_1x,
            wireframe_4x,
            ground_1x,
            ground_4x,
            mask_pipeline,
            sky_1x,
            sky_4x,
            post_pipeline,
            post_pipeline_4x,
            fxaa_pipeline,
            mat_sampler,
            shadow_sampler,
            post_sampler,
            white_tex_view: white_tex.create_view(&Default::default()),
            flat_normal_view: flat_normal_tex.create_view(&Default::default()),
            black_tex_view: black_tex.create_view(&Default::default()),
            mesh_cache: HashMap::new(),
            tex_cache: HashMap::new(),
            tex_cache_budget_bytes: 256 * 1024 * 1024,
            mesh_cache_budget_bytes: 256 * 1024 * 1024,
            frame_counter: 0,
            cached_targets: Vec::with_capacity(2),
            shadow_map: None,
            shadow_cache_hits: 0,
            target_allocations: 0,
        })
    }

    /// Configure soft LRU VRAM eviction caps for cached GPU textures and meshes.
    pub fn set_cache_budgets(&mut self, max_tex_bytes: usize, max_mesh_bytes: usize) {
        self.tex_cache_budget_bytes = max_tex_bytes;
        self.mesh_cache_budget_bytes = max_mesh_bytes;
    }

    /// Release all cached GPU meshes, textures, shadow map, and offscreen targets to bound VRAM usage.
    pub fn clear_caches(&mut self) {
        self.mesh_cache.clear();
        self.tex_cache.clear();
        self.graph_pipelines.clear();
        self.cached_targets.clear();
        self.shadow_map = None;
    }

    /// Number of frames where the directional shadow pass was skipped via dirty-keyed caching.
    #[must_use]
    pub fn shadow_cache_hits(&self) -> u64 {
        self.shadow_cache_hits
    }

    /// Total number of offscreen render-target sets allocated over this renderer's lifetime.
    #[must_use]
    pub fn target_allocations(&self) -> u64 {
        self.target_allocations
    }

    /// Number of runtime-compiled `MaterialGraph` GPU pipelines currently cached.
    #[must_use]
    pub fn cached_graph_pipeline_count(&self) -> usize {
        self.graph_pipelines.len()
    }

    /// Compile and cache a dedicated GPU `RenderPipeline` for a `MaterialGraph` (bounded to 32 entries).
    fn get_or_compile_graph_pipeline(
        &mut self,
        graph: &bleshy_material::MaterialGraph,
        msaa: u32,
        double_sided: bool,
        alpha_blend: bool,
        budgets: &ResourceBudgets,
    ) -> Option<u64> {
        let wgsl_snippet = graph.compile_wgsl(budgets).ok()?;
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        wgsl_snippet.hash(&mut h);
        msaa.hash(&mut h);
        double_sided.hash(&mut h);
        alpha_blend.hash(&mut h);
        let key = h.finish();
        if self.graph_pipelines.contains_key(&key) {
            return Some(key);
        }
        if self.graph_pipelines.len() >= 32 {
            self.graph_pipelines.clear();
        }
        let call_glue = "let g_out = eval_material_graph(in.uv, in.world_pos, in.world_pos, n);\n    albedo_rgba = g_out.base_color;\n    metallic = clamp(g_out.metallic, 0.0, 1.0);\n    roughness = clamp(g_out.roughness, 0.04, 1.0);\n    ao = clamp(g_out.ao, 0.0, 1.0);\n    alpha = clamp(g_out.opacity, 0.0, 1.0);";
        let full_wgsl = SHADER_PBR_MAIN
            .replace("// __BLESHY_MATERIAL_GRAPH_DECL__", &wgsl_snippet)
            .replace("// __BLESHY_MATERIAL_GRAPH_CALL__", call_glue);
        let sm = self
            .ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("pbr_material_graph"),
                source: wgpu::ShaderSource::Wgsl(full_wgsl.into()),
            });
        let cull = if double_sided || alpha_blend {
            None
        } else {
            Some(wgpu::Face::Back)
        };
        let pipe = create_pbr_pipeline(
            &self.ctx.device,
            &self.pbr_layout,
            &sm,
            msaa,
            cull,
            alpha_blend,
        );
        self.graph_pipelines.insert(key, pipe);
        Some(key)
    }

    #[must_use]
    pub fn cached_mesh_count(&self) -> usize {
        self.mesh_cache.len()
    }

    #[must_use]
    pub fn cached_mesh_bytes(&self) -> usize {
        self.mesh_cache.values().map(|m| m.bytes).sum()
    }

    #[must_use]
    pub fn cached_texture_bytes(&self) -> usize {
        self.tex_cache.values().map(|t| t.bytes).sum()
    }

    /// Render the active camera of `scene` offscreen and read back an `RgbaImage` + `RenderMetadata`.
    pub fn render_scene(
        &mut self,
        scene: &mut Scene,
        config: &RenderConfig,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<(RgbaImage, RenderMetadata)> {
        let mut pixels = Vec::with_capacity((config.width * config.height * 4) as usize);
        let meta = self.render_scene_rgba_into(scene, config, budgets, &mut pixels)?;
        let img = RgbaImage::from_raw(config.width, config.height, pixels).ok_or_else(|| {
            BleshyError::new(
                ErrorCode::InternalError,
                "failed to construct RgbaImage from GPU buffer",
            )
        })?;
        Ok((img, meta))
    }

    /// Render the active camera of `scene` offscreen and copy tight RGBA8 pixels directly into
    /// `out_pixels` (reusing the caller's heap buffer across frames).
    pub fn render_scene_rgba_into(
        &mut self,
        scene: &mut Scene,
        config: &RenderConfig,
        budgets: &ResourceBudgets,
        out_pixels: &mut Vec<u8>,
    ) -> BleshyResult<RenderMetadata> {
        let t0 = Instant::now();
        budgets.check_texture_dimensions(config.width, config.height, 8)?;
        scene.update_world_transforms();

        let camera = scene
            .cameras
            .get(&scene.active_camera)
            .cloned()
            .unwrap_or_default();
        let aspect = config.width as f32 / config.height.max(1) as f32;
        let view_proj = camera.view_proj(aspect);
        let frustum = camera.frustum(aspect);

        let is_diag = config.pass.is_diagnostic();
        let msaa = if !is_diag && config.msaa_samples >= 4 {
            4
        } else {
            1
        };
        let shadow_res = config.shadow_resolution.clamp(256, 4096);

        // Compute directional shadow light view-projection tightly framing the scene bounds.
        let scene_aabb = scene.subject_bounds();
        let shadow_dir = scene
            .lights
            .iter()
            .find(|l| l.enabled && l.casts_shadows)
            .and_then(|l| match l.kind {
                LightKind::Directional { direction } => {
                    Some(normalize_safe(direction, Vec3::NEG_Y))
                }
                LightKind::Spot { direction, .. } => Some(normalize_safe(direction, Vec3::NEG_Y)),
                _ => None,
            });
        let (light_vp, shadows_active, shadow_normal_off, shadow_depth_bias) = if config
            .shadows_enabled
            && !is_diag
            && let Some(dir) = shadow_dir
        {
            let bs = BoundingSphere::from_aabb(&scene_aabb);
            let r = bs.radius.max(0.2) * 1.45;
            let light_pos = bs.center - dir * (r * 2.5);
            let up = if dir.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
            let lv = look_at_rh(light_pos, bs.center, up);
            let lp = orthographic_rh(-r, r, -r, r, 0.05, r * 6.0);
            let normal_off = (r * 0.004).clamp(0.0006, 0.018);
            (lp * lv, true, normal_off, 0.0014)
        } else {
            (Mat4::IDENTITY, false, 0.012, 0.0018)
        };

        // Prune stale GPU cache entries from previous scenes BEFORE collecting draws
        // so active entries in the current frame are never evicted mid-frame.
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let mesh_cap = self.mesh_cache_budget_bytes;
        if self.mesh_cache.len() > 2048 || self.cached_mesh_bytes() > mesh_cap {
            self.mesh_cache
                .retain(|(mid, _), _| scene.meshes.contains_key(mid));
            while self.cached_mesh_bytes() > mesh_cap && !self.mesh_cache.is_empty() {
                let oldest = self
                    .mesh_cache
                    .iter()
                    .filter(|((mid, _), _)| !scene.meshes.contains_key(mid))
                    .min_by_key(|(_, gm)| gm.last_used_frame)
                    .or_else(|| {
                        self.mesh_cache
                            .iter()
                            .min_by_key(|(_, gm)| gm.last_used_frame)
                    })
                    .map(|(k, _)| *k);
                if let Some(mk) = oldest {
                    self.mesh_cache.remove(&mk);
                } else {
                    break;
                }
            }
        }
        // Bounded soft LRU GPU texture eviction (evicts least-recently-used textures first).
        let soft_cap = budgets
            .max_scene_texture_bytes
            .min(self.tex_cache_budget_bytes);
        if self.cached_texture_bytes() > soft_cap {
            self.tex_cache
                .retain(|tid, _| scene.textures.contains_key(tid));
            while self.cached_texture_bytes() > soft_cap && !self.tex_cache.is_empty() {
                let oldest = self
                    .tex_cache
                    .iter()
                    .min_by_key(|(_, gt)| gt.last_used_frame)
                    .map(|(k, _)| *k);
                if let Some(tid) = oldest {
                    self.tex_cache.remove(&tid);
                } else {
                    break;
                }
            }
        }

        // Collect draw items with frustum culling, uploading/caching meshes & textures.
        struct DrawItem {
            object_id: ObjectId,
            mesh_key: (MeshId, Option<ObjectId>),
            index_offset: u32,
            index_count: u32,
            mat: MaterialDefinition,
            object_slot: u32,
            mat_slot_id: u32,
            instances: Vec<InstanceGpu>,
            distance_sq: f32,
            is_transparent: bool,
        }

        struct ShadowCasterItem {
            mesh_key: (MeshId, Option<ObjectId>),
            mesh_revision: RevisionId,
            index_offset: u32,
            index_count: u32,
            instances: Vec<InstanceGpu>,
        }

        let mut draws: Vec<DrawItem> = Vec::new();
        let mut shadow_casters: Vec<ShadowCasterItem> = Vec::new();
        let mut total_tris = 0usize;
        let mut total_instances = 0usize;
        let need_wireframe = config.pass == RenderPassKind::Wireframe || config.wireframe_overlay;

        let obj_ids: Vec<_> = scene.objects.keys().copied().collect();
        for (obj_idx, oid) in obj_ids.iter().enumerate() {
            let rm_opt = scene.resolve_object_render_mesh(*oid, budgets)?;
            let Some(rm) = rm_opt else { continue };
            let obj = &scene.objects[oid];
            if !obj.visible || rm.indices.is_empty() {
                continue;
            }
            let mesh_id = obj.mesh.unwrap();
            let mesh_key = if obj.modifiers.is_empty() {
                (mesh_id, None)
            } else {
                (mesh_id, Some(*oid))
            };
            self.ensure_gpu_mesh(mesh_key, &rm, need_wireframe);
            let mesh_rev = rm.revision;

            let local_bb = rm.aabb();
            let mut inst_buf = Vec::new();
            let mut shadow_inst_buf = Vec::new();
            let make_inst = |m: Mat4| {
                let m3 = Mat3::from_mat4(m);
                let nm = if m3.determinant().abs() > 1e-10 {
                    m3.inverse().transpose()
                } else {
                    Mat3::IDENTITY
                };
                InstanceGpu {
                    model: m.to_cols_array_2d(),
                    norm_0: nm.x_axis.to_array(),
                    norm_1: nm.y_axis.to_array(),
                    norm_2: nm.z_axis.to_array(),
                }
            };
            let mut push_inst = |m: Mat4| {
                let wb = local_bb.transformed(m);
                let in_frustum = frustum.intersects_aabb(&wb);
                if in_frustum || shadows_active {
                    let ig = make_inst(m);
                    if in_frustum {
                        inst_buf.push(ig);
                    }
                    if shadows_active {
                        shadow_inst_buf.push(ig);
                    }
                }
            };

            if obj.instances.is_empty() {
                push_inst(obj.world_matrix);
            } else {
                for inst_tf in &obj.instances {
                    push_inst(obj.world_matrix * inst_tf.to_matrix());
                }
            }
            if inst_buf.is_empty() && shadow_inst_buf.is_empty() {
                continue;
            }

            let center = local_bb.transformed(obj.world_matrix).center();
            let dist_sq = (center - camera.position).length_squared();

            for sub in &rm.submeshes {
                if sub.index_count == 0 {
                    continue;
                }
                let mat_id = obj
                    .material_overrides
                    .get(&sub.material_slot)
                    .copied()
                    .or_else(|| {
                        rm.material_slots
                            .get(sub.material_slot as usize)
                            .and_then(|m| *m)
                    });
                let mat = if config.solid_clay_override {
                    let mut clay = MaterialDefinition::new("studio_clay");
                    clay.base_color = LinearColor::rgb(0.36, 0.38, 0.41);
                    clay.metallic = 0.0;
                    clay.roughness = 0.48;
                    clay
                } else {
                    mat_id
                        .and_then(|mid| scene.materials.resolve(mid).ok())
                        .unwrap_or_else(|| MaterialDefinition::new("default"))
                };
                let is_transparent = mat.alpha_mode == AlphaMode::Blend || mat.opacity < 0.99;

                if shadows_active && !is_transparent && !shadow_inst_buf.is_empty() {
                    shadow_casters.push(ShadowCasterItem {
                        mesh_key,
                        mesh_revision: mesh_rev,
                        index_offset: sub.index_offset,
                        index_count: sub.index_count,
                        instances: shadow_inst_buf.clone(),
                    });
                }

                if inst_buf.is_empty() {
                    continue;
                }

                // Upload referenced textures if present in scene (including emissive maps + full mipmaps).
                for tid in [
                    mat.textures.base_color,
                    mat.textures.normal,
                    mat.textures.metallic_roughness,
                    mat.textures.occlusion,
                    mat.textures.emissive,
                ]
                .into_iter()
                .flatten()
                {
                    if let Some(tex) = scene.textures.get(&tid) {
                        self.ensure_gpu_texture(tid, tex, budgets);
                    }
                }

                total_tris += (sub.index_count as usize / 3) * inst_buf.len();
                total_instances += inst_buf.len();

                let mat_slot_id = mat_id.map_or(1, |m| {
                    let u = m.as_uuid();
                    let b = u.as_bytes();
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]]).max(1)
                });

                draws.push(DrawItem {
                    object_id: *oid,
                    mesh_key,
                    index_offset: sub.index_offset,
                    index_count: sub.index_count,
                    is_transparent,
                    mat,
                    object_slot: obj_idx as u32 + 1,
                    mat_slot_id,
                    instances: inst_buf.clone(),
                    distance_sq: dist_sq,
                });
            }
        }

        // Compute deterministic shadow-scene hash independent of camera frustum/MSAA/exposure.
        let shadow_hash = if shadows_active {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            let mix = |h: &mut u64, bytes: &[u8]| {
                for &b in bytes {
                    *h ^= u64::from(b);
                    *h = h.wrapping_mul(0x0000_0100_0000_01b3);
                }
            };
            mix(&mut h, &shadow_res.to_le_bytes());
            for f in light_vp.to_cols_array() {
                mix(&mut h, &f.to_bits().to_le_bytes());
            }
            mix(&mut h, &(shadow_casters.len() as u64).to_le_bytes());
            for sc in &shadow_casters {
                mix(&mut h, sc.mesh_key.0.as_uuid().as_bytes());
                if let Some(oid) = sc.mesh_key.1 {
                    mix(&mut h, oid.as_uuid().as_bytes());
                }
                mix(&mut h, &sc.mesh_revision.0.to_le_bytes());
                mix(&mut h, &sc.index_offset.to_le_bytes());
                mix(&mut h, &sc.index_count.to_le_bytes());
                mix(&mut h, bytemuck::cast_slice(&sc.instances));
            }
            Some(h)
        } else {
            None
        };

        // Partition opaque vs transparent (sorted back-to-front per Section 35).
        let (mut transparent_draws, opaque_draws): (Vec<_>, Vec<_>) =
            draws.into_iter().partition(|d| d.is_transparent);
        transparent_draws.sort_by(|a, b| b.distance_sq.total_cmp(&a.distance_sq));

        // Reuse cached offscreen HDR, depth, output, and staging resources across 2-slot LRU targets
        // (holds interactive + settled targets simultaneously) and a decoupled dirty-keyed shadow map.
        let target_key = TargetKey {
            width: config.width,
            height: config.height,
            msaa,
        };
        // Upload optional equirectangular HDRI environment texture and pre-compile any MaterialGraph GPU pipelines.
        let mut has_hdri = false;
        if let Some(hdr_tid) = scene.environment.hdr_map
            && let Some(hdr_tex) = scene.textures.get(&hdr_tid)
        {
            self.ensure_gpu_texture(hdr_tid, hdr_tex, budgets);
            has_hdri = self.tex_cache.contains_key(&hdr_tid);
        }
        let mut draw_graph_keys: Vec<Option<u64>> =
            Vec::with_capacity(opaque_draws.len() + transparent_draws.len());
        for (is_trans, list) in [(false, &opaque_draws), (true, &transparent_draws)] {
            for item in list {
                let gkey = if let Some(ref g) = item.mat.graph {
                    self.get_or_compile_graph_pipeline(
                        g,
                        msaa,
                        item.mat.double_sided,
                        is_trans,
                        budgets,
                    )
                } else {
                    None
                };
                draw_graph_keys.push(gkey);
            }
        }
        let mut gkey_iter = draw_graph_keys.into_iter();

        self.ensure_targets(target_key);
        self.ensure_shadow_map(shadow_res);
        let shadow_needs_render =
            shadows_active && self.shadow_map.as_ref().and_then(|s| s.scene_hash) != shadow_hash;
        if shadows_active && !shadow_needs_render {
            self.shadow_cache_hits += 1;
        }
        let targets = self.cached_targets.last().unwrap();
        let shadow_view_ref = &self.shadow_map.as_ref().unwrap().view;
        let dev = &self.ctx.device;
        let queue = &self.ctx.queue;
        let env_hdri_view = scene
            .environment
            .hdr_map
            .and_then(|t| self.tex_cache.get(&t).map(|gt| &gt.view))
            .unwrap_or(&self.white_tex_view);

        // Prepare SceneUniform (up to 16 lights per ADR-004)
        let mut gpu_lights = [LightGpu::default(); 16];
        let mut lcount = 0usize;
        for light in scene.lights.iter().filter(|l| l.enabled).take(16) {
            let ci = [
                light.color.r * light.intensity,
                light.color.g * light.intensity,
                light.color.b * light.intensity,
                if light.casts_shadows { 1.0 } else { 0.0 },
            ];
            let entry = match light.kind {
                LightKind::Directional { direction } => LightGpu {
                    pos_or_dir: [direction.x, direction.y, direction.z, 0.0],
                    spot_dir_range: [0.0, 0.0, 0.0, 1000.0],
                    color_intensity: ci,
                    cones_enabled: [1.0, 0.0, 1.0, 0.0],
                },
                LightKind::Point { position, range } => LightGpu {
                    pos_or_dir: [position.x, position.y, position.z, 1.0],
                    spot_dir_range: [0.0, 0.0, 0.0, range],
                    color_intensity: ci,
                    cones_enabled: [1.0, 0.0, 1.0, 0.0],
                },
                LightKind::Spot {
                    position,
                    direction,
                    range,
                    inner_cone_deg,
                    outer_cone_deg,
                } => LightGpu {
                    pos_or_dir: [position.x, position.y, position.z, 2.0],
                    spot_dir_range: [direction.x, direction.y, direction.z, range],
                    color_intensity: ci,
                    cones_enabled: [
                        inner_cone_deg.to_radians().cos(),
                        outer_cone_deg.to_radians().cos(),
                        1.0,
                        0.0,
                    ],
                },
            };
            gpu_lights[lcount] = entry;
            lcount += 1;
        }

        let scene_uniform = SceneGpu {
            view_proj: view_proj.to_cols_array_2d(),
            light_view_proj: light_vp.to_cols_array_2d(),
            camera_pos: [
                camera.position.x,
                camera.position.y,
                camera.position.z,
                camera.near,
            ],
            camera_params: [
                camera.far,
                config.pass.shader_mode_id(),
                if shadows_active { 1.0 } else { 0.0 },
                scene.environment.rotation_deg.to_radians(),
            ],
            sky_zenith: [
                scene.environment.sky_zenith.r,
                scene.environment.sky_zenith.g,
                scene.environment.sky_zenith.b,
                scene.environment.intensity,
            ],
            sky_horizon: [
                scene.environment.sky_horizon.r,
                scene.environment.sky_horizon.g,
                scene.environment.sky_horizon.b,
                scene.environment.ambient_fill,
            ],
            ground_color: [
                scene.environment.ground_color.r,
                scene.environment.ground_color.g,
                scene.environment.ground_color.b,
                lcount as f32,
            ],
            env_extra: [
                if has_hdri { 1.0 } else { 0.0 },
                shadow_normal_off,
                shadow_depth_bias,
                0.0,
            ],
            lights: gpu_lights,
        };
        let scene_buf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene_ubo"),
            contents: bytemuck::bytes_of(&scene_uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let scene_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene_bg"),
            layout: &self.scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(shadow_view_ref),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(env_hdri_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.mat_sampler),
                },
            ],
        });

        // Pre-build per-draw instance buffers and material bind groups.
        let mut prepared_opaque = Vec::with_capacity(opaque_draws.len());
        let mut prepared_trans = Vec::with_capacity(transparent_draws.len());
        for (is_trans, list) in [(false, opaque_draws), (true, transparent_draws)] {
            for item in list {
                let ib = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("inst_buf"),
                    contents: bytemuck::cast_slice(&item.instances),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let bc_view = item
                    .mat
                    .textures
                    .base_color
                    .and_then(|t| self.tex_cache.get(&t).map(|gt| &gt.view))
                    .unwrap_or(&self.white_tex_view);
                let has_nm = item
                    .mat
                    .textures
                    .normal
                    .is_some_and(|t| self.tex_cache.contains_key(&t));
                let nm_view = item
                    .mat
                    .textures
                    .normal
                    .and_then(|t| self.tex_cache.get(&t).map(|gt| &gt.view))
                    .unwrap_or(&self.flat_normal_view);
                let has_mr = item
                    .mat
                    .textures
                    .metallic_roughness
                    .is_some_and(|t| self.tex_cache.contains_key(&t));
                let mr_view = item
                    .mat
                    .textures
                    .metallic_roughness
                    .and_then(|t| self.tex_cache.get(&t).map(|gt| &gt.view))
                    .unwrap_or(&self.white_tex_view);
                let has_ao = item
                    .mat
                    .textures
                    .occlusion
                    .is_some_and(|t| self.tex_cache.contains_key(&t));
                let ao_view = item
                    .mat
                    .textures
                    .occlusion
                    .and_then(|t| self.tex_cache.get(&t).map(|gt| &gt.view))
                    .unwrap_or(&self.white_tex_view);
                let has_em = item
                    .mat
                    .textures
                    .emissive
                    .is_some_and(|t| self.tex_cache.contains_key(&t));
                let em_view = item
                    .mat
                    .textures
                    .emissive
                    .and_then(|t| self.tex_cache.get(&t).map(|gt| &gt.view))
                    .unwrap_or(&self.white_tex_view);
                let tex_flags =
                    u32::from(has_mr) | (u32::from(has_ao) << 1) | (u32::from(has_em) << 2);

                let mat_gpu = MaterialGpu {
                    base_color: item.mat.base_color.to_array(),
                    pbr_params: [
                        item.mat.metallic,
                        item.mat.roughness,
                        item.mat.normal_strength,
                        item.mat.ao_strength,
                    ],
                    emissive_opacity: [
                        item.mat.emissive.r * item.mat.emissive_strength,
                        item.mat.emissive.g * item.mat.emissive_strength,
                        item.mat.emissive.b * item.mat.emissive_strength,
                        item.mat.opacity,
                    ],
                    mode_clearcoat: [
                        match item.mat.shading_model {
                            ShadingModel::PbrMetallicRoughness => 0.0,
                            ShadingModel::Toon => 1.0,
                            ShadingModel::Unlit => 2.0,
                        },
                        match item.mat.alpha_mode {
                            AlphaMode::Opaque => 0.0,
                            AlphaMode::Mask => 1.0,
                            AlphaMode::Blend => 2.0,
                        },
                        item.mat.alpha_cutoff,
                        item.mat.extensions.clearcoat,
                    ],
                    ext_params: [
                        item.mat.extensions.clearcoat_roughness,
                        item.mat.extensions.anisotropy,
                        item.mat.extensions.transmission,
                        item.mat.extensions.ior,
                    ],
                    sheen: [
                        item.mat.extensions.sheen_color.r,
                        item.mat.extensions.sheen_color.g,
                        item.mat.extensions.sheen_color.b,
                        item.mat.extensions.sheen_roughness,
                    ],
                    subsurface: [
                        item.mat.extensions.subsurface_color.r,
                        item.mat.extensions.subsurface_color.g,
                        item.mat.extensions.subsurface_color.b,
                        item.mat.extensions.subsurface_strength,
                    ],
                    toon_shadow: [
                        item.mat.toon.shadow_tint.r,
                        item.mat.toon.shadow_tint.g,
                        item.mat.toon.shadow_tint.b,
                        item.mat.toon.bands as f32,
                    ],
                    toon_rim: [
                        item.mat.toon.rim_color.r,
                        item.mat.toon.rim_color.g,
                        item.mat.toon.rim_color.b,
                        item.mat.toon.rim_strength,
                    ],
                    toon_spec_flags: [
                        item.mat.toon.rim_power,
                        item.mat.toon.specular_threshold,
                        item.mat.toon.specular_strength,
                        if has_nm { 1.0 } else { 0.0 },
                    ],
                    uv_transform: [
                        item.mat.uv_scale.x,
                        item.mat.uv_scale.y,
                        item.mat.uv_offset.x,
                        item.mat.uv_offset.y,
                    ],
                    ids_and_flags: [item.object_slot, item.mat_slot_id, tex_flags, 0],
                };
                let m_ubo = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mat_ubo"),
                    contents: bytemuck::bytes_of(&mat_gpu),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let m_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mat_bg"),
                    layout: &self.mat_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: m_ubo.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(bc_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(nm_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(mr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(ao_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&self.mat_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(em_view),
                        },
                    ],
                });

                let outline_bg = if !is_diag
                    && item.mat.shading_model == ShadingModel::Toon
                    && item.mat.toon.outline_width > 1e-4
                {
                    let ou = OutlineParamsGpu {
                        color: item.mat.toon.outline_color.to_array(),
                        width_pad: [item.mat.toon.outline_width, 0.0, 0.0, 0.0],
                    };
                    let obuf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("outline_ubo"),
                        contents: bytemuck::bytes_of(&ou),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    Some(dev.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("outline_mat_bg"),
                        layout: &self.outline_mat_bgl,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: obuf.as_entire_binding(),
                        }],
                    }))
                } else {
                    None
                };

                let gkey = gkey_iter.next().flatten();
                let entry = (
                    item.object_id,
                    item.mesh_key,
                    item.index_offset,
                    item.index_count,
                    item.instances.len() as u32,
                    item.mat.double_sided,
                    ib,
                    m_bg,
                    outline_bg,
                    gkey,
                );
                if is_trans {
                    prepared_trans.push(entry);
                } else {
                    prepared_opaque.push(entry);
                }
            }
        }

        let mut encoder = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("bleshy_frame"),
        });
        let mut draw_calls = 0usize;

        // Pass 1: Directional Shadow Map (skipped automatically when shadow_hash matches cached map)
        if shadow_needs_render {
            let su = ShadowUniformGpu {
                light_view_proj: light_vp.to_cols_array_2d(),
            };
            let sbuf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("shadow_ubo"),
                contents: bytemuck::bytes_of(&su),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let sbg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow_bg"),
                layout: &self.shadow_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: sbuf.as_entire_binding(),
                }],
            });
            let prepared_shadow: Vec<_> = shadow_casters
                .iter()
                .map(|sc| {
                    let ib = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("shadow_inst_buf"),
                        contents: bytemuck::cast_slice(&sc.instances),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    (
                        sc.mesh_key,
                        sc.index_offset,
                        sc.index_count,
                        sc.instances.len() as u32,
                        ib,
                    )
                })
                .collect();
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: shadow_view_ref,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rpass.set_pipeline(&self.shadow_pipeline);
            rpass.set_bind_group(0, &sbg, &[]);
            for (mkey, ioff, icnt, inst_cnt, ibuf) in &prepared_shadow {
                let gm = &self.mesh_cache[mkey];
                rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                rpass.set_vertex_buffer(1, ibuf.slice(..));
                rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                draw_calls += 1;
            }
        }

        let sel_cfg = &config.selection_highlight;
        let selection_mask_active = sel_cfg.outline_px > 0.01
            && (sel_cfg.selected_object.is_some() || sel_cfg.hovered_object.is_some());

        // Pass 1b: Optional 1x Depth prepass for SSAO, foreground-masked bloom, or selection mask when MSAA > 1
        if ((!is_diag && (config.ssao_strength > 0.01 || config.bloom_strength > 0.005))
            || selection_mask_active)
            && let Some(ref d1x_view) = targets.depth_1x_view
        {
            let du = ShadowUniformGpu {
                light_view_proj: view_proj.to_cols_array_2d(),
            };
            let dbuf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("depth1x_ubo"),
                contents: bytemuck::bytes_of(&du),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let dbg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("depth1x_bg"),
                layout: &self.shadow_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dbuf.as_entire_binding(),
                }],
            });
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("depth1x_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: d1x_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rpass.set_pipeline(&self.depth_prepass_pipeline);
            rpass.set_bind_group(0, &dbg, &[]);
            for (_, mkey, ioff, icnt, inst_cnt, _, ibuf, _, _, _) in &prepared_opaque {
                let gm = &self.mesh_cache[mkey];
                rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                rpass.set_vertex_buffer(1, ibuf.slice(..));
                rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                draw_calls += 1;
            }
        }

        // Pass 2: Main HDR Color + Sky + Opaque + Toon Outlines + Ground Plane + Sorted Transparency
        let sky_uniform = {
            let (bg_rgb, mode_id, sky_zenith, sky_horizon, ground_color) = if is_diag {
                let clear = match config.pass {
                    RenderPassKind::Depth => [1.0, 1.0, 1.0],
                    _ => [0.0, 0.0, 0.0],
                };
                (
                    clear,
                    if config.pass == RenderPassKind::SilhouetteMask {
                        2.0
                    } else {
                        1.0
                    },
                    [
                        scene.environment.sky_zenith.r,
                        scene.environment.sky_zenith.g,
                        scene.environment.sky_zenith.b,
                        1.0,
                    ],
                    [
                        scene.environment.sky_horizon.r,
                        scene.environment.sky_horizon.g,
                        scene.environment.sky_horizon.b,
                        1.0,
                    ],
                    [
                        scene.environment.ground_color.r,
                        scene.environment.ground_color.g,
                        scene.environment.ground_color.b,
                        1.0,
                    ],
                )
            } else {
                match config.background {
                    BackgroundMode::SkyGradient => (
                        [0.0, 0.0, 0.0],
                        0.0,
                        [
                            scene.environment.sky_zenith.r,
                            scene.environment.sky_zenith.g,
                            scene.environment.sky_zenith.b,
                            1.0,
                        ],
                        [
                            scene.environment.sky_horizon.r,
                            scene.environment.sky_horizon.g,
                            scene.environment.sky_horizon.b,
                            1.0,
                        ],
                        [
                            scene.environment.ground_color.r,
                            scene.environment.ground_color.g,
                            scene.environment.ground_color.b,
                            1.0,
                        ],
                    ),
                    BackgroundMode::Solid { color } => (
                        [color.r, color.g, color.b],
                        1.0,
                        [0.0, 0.0, 0.0, 1.0],
                        [0.0, 0.0, 0.0, 1.0],
                        [0.0, 0.0, 0.0, 1.0],
                    ),
                    BackgroundMode::Transparent => (
                        [0.0, 0.0, 0.0],
                        2.0,
                        [0.0, 0.0, 0.0, 1.0],
                        [0.0, 0.0, 0.0, 1.0],
                        [0.0, 0.0, 0.0, 1.0],
                    ),
                    BackgroundMode::StudioBackdrop {
                        center,
                        edge,
                        top_lift,
                    } => (
                        [0.0, 0.0, 0.0],
                        3.0,
                        [top_lift.r, top_lift.g, top_lift.b, 1.0],
                        [center.r, center.g, center.b, 1.0],
                        [edge.r, edge.g, edge.b, 1.0],
                    ),
                }
            };
            SkyUniformGpu {
                inv_view_proj: view_proj.inverse().to_cols_array_2d(),
                sky_zenith,
                sky_horizon,
                ground_color,
                bg_mode: [bg_rgb[0], bg_rgb[1], bg_rgb[2], mode_id],
            }
        };
        let sky_buf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sky_ubo"),
            contents: bytemuck::bytes_of(&sky_uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let sky_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky_bg"),
            layout: &self.sky_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: sky_buf.as_entire_binding(),
            }],
        });

        let ground_bg = (config.ground_plane.enabled && !is_diag).then(|| {
            let gp = &config.ground_plane;
            let gu = GroundUniformGpu {
                plane: [
                    gp.center_xz[0],
                    gp.center_xz[1],
                    gp.y_offset,
                    gp.fade_radius.max(1.0),
                ],
                params: [
                    gp.grid_scale.max(1e-3),
                    if gp.show_grid { 1.0 } else { 0.0 },
                    if shadows_active {
                        gp.shadow_opacity.clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                    gp.line_width_scale.clamp(0.5, 4.0),
                ],
                minor_color: gp.minor_color,
                major_color: gp.major_color,
            };
            let gbuf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ground_ubo"),
                contents: bytemuck::bytes_of(&gu),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ground_bg"),
                layout: &self.ground_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: gbuf.as_entire_binding(),
                }],
            })
        });

        let outline_scene_buf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("outline_scene_ubo"),
            contents: bytemuck::bytes_of(&OutlineSceneGpu {
                view_proj: view_proj.to_cols_array_2d(),
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let outline_scene_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("outline_scene_bg"),
            layout: &self.outline_scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: outline_scene_buf.as_entire_binding(),
            }],
        });

        let wire_mat_bg = need_wireframe.then(|| {
            let color = if config.wireframe_overlay && config.pass == RenderPassKind::FinalColor {
                [0.05, 0.10, 0.16, 1.0]
            } else {
                [0.06, 0.78, 0.98, 1.0]
            };
            let wu = OutlineParamsGpu {
                color,
                width_pad: [0.0005, 0.0, 0.0, 0.0],
            };
            let wbuf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("wire_ubo"),
                contents: bytemuck::bytes_of(&wu),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("wire_mat_bg"),
                layout: &self.outline_mat_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wbuf.as_entire_binding(),
                }],
            })
        });

        {
            let color_att = if let Some(ref mv) = targets.msaa_view {
                wgpu::RenderPassColorAttachment {
                    view: mv,
                    depth_slice: None,
                    resolve_target: Some(&targets.hdr_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        // Retain all 4 HDR subsamples for perceptual post-tonemap resolve in Pass 3.
                        store: wgpu::StoreOp::Store,
                    },
                }
            } else {
                wgpu::RenderPassColorAttachment {
                    view: &targets.hdr_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                }
            };

            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_hdr_pass"),
                color_attachments: &[Some(color_att)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });

            // Background sky or studio backdrop fill
            rpass.set_pipeline(if msaa > 1 { &self.sky_4x } else { &self.sky_1x });
            rpass.set_bind_group(0, &sky_bg, &[]);
            rpass.draw(0..3, 0..1);

            // Opaque geometry (selecting runtime-compiled MaterialGraph pipeline when present!)
            for (_, mkey, ioff, icnt, inst_cnt, double_sided, ibuf, mbg, _, gkey) in
                &prepared_opaque
            {
                let pipe = if let Some(k) = gkey
                    && let Some(gp) = self.graph_pipelines.get(k)
                {
                    gp
                } else {
                    match (msaa > 1, *double_sided) {
                        (true, false) => &self.pbr_opaque_4x,
                        (false, false) => &self.pbr_opaque_1x,
                        (true, true) => &self.pbr_double_4x,
                        (false, true) => &self.pbr_double_1x,
                    }
                };
                rpass.set_pipeline(pipe);
                rpass.set_bind_group(0, &scene_bg, &[]);
                rpass.set_bind_group(1, mbg, &[]);
                let gm = &self.mesh_cache[mkey];
                rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                rpass.set_vertex_buffer(1, ibuf.slice(..));
                rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                draw_calls += 1;
            }

            // Inverted-hull toon outlines (final colour pass only)
            if !is_diag {
                let opipe = if msaa > 1 {
                    &self.outline_4x
                } else {
                    &self.outline_1x
                };
                for (_, mkey, ioff, icnt, inst_cnt, _, ibuf, _, outline_opt, _) in &prepared_opaque
                {
                    if let Some(obg) = outline_opt {
                        rpass.set_pipeline(opipe);
                        rpass.set_bind_group(0, &outline_scene_bg, &[]);
                        rpass.set_bind_group(1, obg, &[]);
                        let gm = &self.mesh_cache[mkey];
                        rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                        rpass.set_vertex_buffer(1, ibuf.slice(..));
                        rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                        draw_calls += 1;
                    }
                }
            }

            // 3D studio floor grid + PCF directional shadow catcher (occluded cleanly by opaque objects)
            if let Some(ref gbg) = ground_bg {
                rpass.set_pipeline(if msaa > 1 {
                    &self.ground_4x
                } else {
                    &self.ground_1x
                });
                rpass.set_bind_group(0, &scene_bg, &[]);
                rpass.set_bind_group(1, gbg, &[]);
                rpass.draw(0..6, 0..1);
                draw_calls += 1;
            }

            // Sorted transparent objects
            let tpipe_default = if msaa > 1 {
                &self.pbr_blend_4x
            } else {
                &self.pbr_blend_1x
            };
            for (_, mkey, ioff, icnt, inst_cnt, _, ibuf, mbg, _, gkey) in &prepared_trans {
                let tpipe = gkey
                    .and_then(|k| self.graph_pipelines.get(&k))
                    .unwrap_or(tpipe_default);
                rpass.set_pipeline(tpipe);
                rpass.set_bind_group(0, &scene_bg, &[]);
                rpass.set_bind_group(1, mbg, &[]);
                let gm = &self.mesh_cache[mkey];
                rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                rpass.set_vertex_buffer(1, ibuf.slice(..));
                rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                draw_calls += 1;
            }

            // True triangle-edge LineList wireframe overlay (supports both 1x and 4x MSAA)
            if let Some(ref wbg) = wire_mat_bg {
                rpass.set_pipeline(if msaa > 1 {
                    &self.wireframe_4x
                } else {
                    &self.wireframe_1x
                });
                rpass.set_bind_group(0, &outline_scene_bg, &[]);
                rpass.set_bind_group(1, wbg, &[]);
                for (_, mkey, ioff, icnt, inst_cnt, _, ibuf, _, _, _) in
                    prepared_opaque.iter().chain(prepared_trans.iter())
                {
                    let gm = &self.mesh_cache[mkey];
                    if let Some(ref wib) = gm.wire_ibuf
                        && gm.wire_index_count > 0
                    {
                        let w_start = (*ioff / 3) * 6;
                        let w_end = ((*ioff + *icnt) / 3) * 6;
                        if w_end <= gm.wire_index_count && w_end > w_start {
                            rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                            rpass.set_vertex_buffer(1, ibuf.slice(..));
                            rpass.set_index_buffer(wib.slice(..), wgpu::IndexFormat::Uint32);
                            rpass.draw_indexed(w_start..w_end, 0, 0..*inst_cnt);
                            draw_calls += 1;
                        }
                    }
                }
            }
        }

        // Pass 2b: Optional GPU selection & hover silhouette mask pass (depth-tested cleanly against 1x depth)
        let ssao_depth_ref = targets
            .depth_1x_view
            .as_ref()
            .unwrap_or(&targets.depth_view);
        if selection_mask_active {
            let make_mask_bg = |label: &str, color: [f32; 4]| {
                let u = OutlineParamsGpu {
                    color,
                    width_pad: [0.0; 4],
                };
                let buf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::bytes_of(&u),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                dev.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &self.outline_mat_bgl,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    }],
                })
            };
            let sel_bg = sel_cfg
                .selected_object
                .map(|_| make_mask_bg("sel_mask_bg", [1.0, 0.0, 0.0, 1.0]));
            let hov_bg = sel_cfg
                .hovered_object
                .map(|_| make_mask_bg("hov_mask_bg", [0.0, 1.0, 0.0, 1.0]));

            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("selection_mask_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.sel_mask_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: ssao_depth_ref,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rpass.set_pipeline(&self.mask_pipeline);
            rpass.set_bind_group(0, &outline_scene_bg, &[]);
            for (oid, mkey, ioff, icnt, inst_cnt, _, ibuf, _, _, _) in
                prepared_opaque.iter().chain(prepared_trans.iter())
            {
                let gm = &self.mesh_cache[mkey];
                if let Some(ref bg) = sel_bg
                    && sel_cfg.selected_object == Some(*oid)
                {
                    rpass.set_bind_group(1, bg, &[]);
                    rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                    rpass.set_vertex_buffer(1, ibuf.slice(..));
                    rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                    draw_calls += 1;
                }
                if let Some(ref bg) = hov_bg
                    && sel_cfg.hovered_object == Some(*oid)
                {
                    rpass.set_bind_group(1, bg, &[]);
                    rpass.set_vertex_buffer(0, gm.vbuf.slice(..));
                    rpass.set_vertex_buffer(1, ibuf.slice(..));
                    rpass.set_index_buffer(gm.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    rpass.draw_indexed(*ioff..(*ioff + *icnt), 0, 0..*inst_cnt);
                    draw_calls += 1;
                }
            }
        }

        // Pass 3: Post-Processing (Perceptual 4x MSAA Resolve + SSAO + Foreground-Masked Bloom +
        // Exposure/WhiteBalance + Tonemapping -> sRGB) followed by optional Pass 4 Display-sRGB FXAA 3.11.
        let is_ortho = matches!(camera.projection, CameraProjection::Orthographic { .. });
        let transparent_bg = matches!(config.background, BackgroundMode::Transparent);
        let run_fxaa = !is_diag && config.fxaa_enabled;
        let post_uniform = PostUniformGpu {
            params: [
                config.exposure,
                if is_diag { 1.0 } else { 0.0 },
                config.tonemap.id(),
                if is_diag { 0.0 } else { config.bloom_strength },
            ],
            effects: [
                if is_diag { 0.0 } else { config.ssao_strength },
                if run_fxaa { 1.0 } else { 0.0 },
                camera.near,
                camera.far,
            ],
            white_balance: [
                config.white_balance[0],
                config.white_balance[1],
                config.white_balance[2],
                if transparent_bg { 1.0 } else { 0.0 },
            ],
            viewport_fx: [
                if is_diag {
                    0.0
                } else {
                    config.vignette_strength.clamp(0.0, 1.0)
                },
                if is_ortho { 1.0 } else { 0.0 },
                if selection_mask_active {
                    sel_cfg.outline_px.clamp(0.0, 8.0)
                } else {
                    0.0
                },
                0.0,
            ],
            sel_color: sel_cfg.selected_color,
            hov_color: sel_cfg.hovered_color,
        };
        let post_buf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post_ubo"),
            contents: bytemuck::bytes_of(&post_uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let mask_view_ref = if selection_mask_active {
            &targets.sel_mask_view
        } else {
            &self.black_tex_view
        };
        let post_target_view = if run_fxaa {
            &targets.aa_view
        } else {
            &targets.out_view
        };
        let use_msaa_resolve = !is_diag && msaa > 1 && targets.msaa_view.is_some();

        if use_msaa_resolve {
            let msaa_view_ref = targets.msaa_view.as_ref().unwrap();
            let post_msaa_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post_msaa_bg"),
                layout: &self.post_msaa_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: post_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.hdr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(ssao_depth_ref),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(mask_view_ref),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(msaa_view_ref),
                    },
                ],
            });
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post_msaa_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: post_target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            rpass.set_pipeline(&self.post_pipeline_4x);
            rpass.set_bind_group(0, &post_msaa_bg, &[]);
            rpass.draw(0..3, 0..1);
        } else {
            let post_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post_bg"),
                layout: &self.post_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: post_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.hdr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(ssao_depth_ref),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(mask_view_ref),
                    },
                ],
            });
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: post_target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            rpass.set_pipeline(&self.post_pipeline);
            rpass.set_bind_group(0, &post_bg, &[]);
            rpass.draw(0..3, 0..1);
        }

        // Pass 4: Post-Tonemap Display-sRGB FXAA 3.11 PC Quality + Crisp Outlines
        if run_fxaa {
            let fxaa_uniform = FxaaUniformGpu {
                // On 4x MSAA, subpix=0.0 eliminates shallow-slope edge staircases with zero texture blur.
                // On 1x MSAA, subpix=0.35 provides crisp PC-quality AA without heavy softening.
                params: [
                    if msaa > 1 { 0.0 } else { 0.35 },
                    if msaa > 1 { 0.0833 } else { 0.125 },
                    0.0312,
                    if selection_mask_active {
                        sel_cfg.outline_px.clamp(0.0, 8.0)
                    } else {
                        0.0
                    },
                ],
                flags: [if transparent_bg { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                sel_color: sel_cfg.selected_color,
                hov_color: sel_cfg.hovered_color,
            };
            let fxaa_buf = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fxaa_ubo"),
                contents: bytemuck::bytes_of(&fxaa_uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let fxaa_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fxaa_bg"),
                layout: &self.fxaa_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: fxaa_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.aa_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.post_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(mask_view_ref),
                    },
                ],
            });
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fxaa_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.out_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            rpass.set_pipeline(&self.fxaa_pipeline);
            rpass.set_bind_group(0, &fxaa_bg, &[]);
            rpass.draw(0..3, 0..1);
        }

        // Copy final RGBA8 texture to cached staging buffer with 256-byte row alignment.
        let unpadded_bpr = config.width * 4;
        let padded_bpr = targets.padded_bpr;

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &targets.staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(config.height),
                },
            },
            wgpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
        );

        let cpu_prepare_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t_gpu = Instant::now();
        queue.submit(Some(encoder.finish()));

        let slice = targets.staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = dev.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|_| {
                BleshyError::new(
                    ErrorCode::GpuExecutionFailed,
                    "GPU readback channel dropped",
                )
            })?
            .map_err(|e| {
                BleshyError::new(
                    ErrorCode::GpuExecutionFailed,
                    format!("buffer map failed: {e}"),
                )
            })?;
        let gpu_wait_ms = t_gpu.elapsed().as_secs_f64() * 1000.0;

        let t_copy = Instant::now();
        let mapped = slice.get_mapped_range().map_err(|e| {
            BleshyError::new(
                ErrorCode::GpuExecutionFailed,
                format!("get_mapped_range failed: {e}"),
            )
        })?;
        let total_bytes = (unpadded_bpr * config.height) as usize;
        out_pixels.clear();
        if out_pixels.capacity() < total_bytes {
            out_pixels.reserve(total_bytes - out_pixels.capacity());
        }
        if padded_bpr == unpadded_bpr {
            out_pixels.extend_from_slice(&mapped[..total_bytes]);
        } else {
            for row in 0..config.height as usize {
                let start = row * padded_bpr as usize;
                out_pixels.extend_from_slice(&mapped[start..start + unpadded_bpr as usize]);
            }
        }
        drop(mapped);
        targets.staging.unmap();
        let readback_copy_ms = t_copy.elapsed().as_secs_f64() * 1000.0;

        if shadow_needs_render && let Some(ref mut sm) = self.shadow_map {
            sm.scene_hash = shadow_hash;
        }

        let tex_bytes: usize = self.tex_cache.values().map(|t| t.bytes).sum();
        let meta = RenderMetadata {
            width: config.width,
            height: config.height,
            pass: config.pass,
            quality: config.quality,
            camera_position: camera.position,
            camera_target: camera.target,
            render_duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
            cpu_prepare_ms,
            gpu_wait_ms,
            readback_copy_ms,
            png_encode_ms: 0.0,
            triangle_count: total_tris,
            draw_calls,
            instance_count: total_instances,
            texture_memory_bytes: tex_bytes,
            backend: self.ctx.adapter_info.backend.clone(),
            adapter_name: self.ctx.adapter_info.name.clone(),
            output_path: None,
            warnings: Vec::new(),
        };
        Ok(meta)
    }

    /// Render directly to a PNG file on disk and populate `metadata.output_path` and `png_encode_ms`.
    pub fn render_to_png(
        &mut self,
        scene: &mut Scene,
        config: &RenderConfig,
        budgets: &ResourceBudgets,
        path: &Path,
    ) -> BleshyResult<(RgbaImage, RenderMetadata)> {
        let (img, mut meta) = self.render_scene(scene, config, budgets)?;
        let t_png = Instant::now();
        if let Some(p) = path.parent()
            && !p.as_os_str().is_empty()
        {
            std::fs::create_dir_all(p)?;
        }
        img.save_with_format(path, ImageFormat::Png)
            .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("PNG save failed: {e}")))?;
        meta.png_encode_ms = t_png.elapsed().as_secs_f64() * 1000.0;
        meta.output_path = Some(path.to_path_buf());
        Ok((img, meta))
    }

    /// Render linear HDR radiance directly to a Radiance `.hdr` file (reads back `Rgba16Float` HDR target).
    pub fn render_to_hdr(
        &mut self,
        scene: &mut Scene,
        config: &RenderConfig,
        budgets: &ResourceBudgets,
        path: &Path,
    ) -> BleshyResult<RenderMetadata> {
        let (_, mut meta) = self.render_scene(scene, config, budgets)?;
        let targets = self.cached_targets.last().unwrap();
        let dev = &self.ctx.device;
        let unpadded = config.width * 8; // Rgba16Float = 8 bytes/pixel
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;
        let hdr_staging = dev.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hdr_readback"),
            size: (padded * config.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = dev.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.hdr_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &hdr_staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(config.height),
                },
            },
            wgpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
        );
        self.ctx.queue.submit(Some(enc.finish()));
        let slice = hdr_staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = dev.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|_| BleshyError::new(ErrorCode::GpuExecutionFailed, "HDR readback dropped"))?
            .map_err(|e| {
                BleshyError::new(ErrorCode::GpuExecutionFailed, format!("HDR map: {e}"))
            })?;
        let mapped = slice.get_mapped_range().map_err(|e| {
            BleshyError::new(ErrorCode::GpuExecutionFailed, format!("HDR map range: {e}"))
        })?;
        let mut rgb32: Vec<image::Rgb<f32>> =
            Vec::with_capacity((config.width * config.height) as usize);
        for y in 0..config.height as usize {
            let row = &mapped[y * padded as usize..y * padded as usize + unpadded as usize];
            for px in row.chunks_exact(8) {
                let r = f16_bits_to_f32(u16::from_le_bytes([px[0], px[1]])).max(0.0);
                let g = f16_bits_to_f32(u16::from_le_bytes([px[2], px[3]])).max(0.0);
                let b = f16_bits_to_f32(u16::from_le_bytes([px[4], px[5]])).max(0.0);
                rgb32.push(image::Rgb([r, g, b]));
            }
        }
        drop(mapped);
        hdr_staging.unmap();

        if let Some(p) = path.parent()
            && !p.as_os_str().is_empty()
        {
            std::fs::create_dir_all(p)?;
        }
        let mut file = std::fs::File::create(path)?;
        let encoder = image::codecs::hdr::HdrEncoder::new(&mut file);
        encoder
            .encode(&rgb32, config.width as usize, config.height as usize)
            .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("HDR encode failed: {e}")))?;
        meta.output_path = Some(path.to_path_buf());
        Ok(meta)
    }

    /// Render multiple standard inspection angles, saving individual PNGs and an optional contact sheet.
    pub fn render_multi_angle(
        &mut self,
        scene: &mut Scene,
        views: &[InspectionView],
        config: &RenderConfig,
        budgets: &ResourceBudgets,
        out_dir: &Path,
        prefix: &str,
        save_contact_sheet: bool,
    ) -> BleshyResult<MultiAngleReport> {
        let t0 = Instant::now();
        let bounds = scene.subject_bounds();
        let saved_cam = scene.cameras.get(&scene.active_camera).cloned();
        let mut images = Vec::with_capacity(views.len());
        let mut metas = Vec::with_capacity(views.len());

        for &view in views {
            if let Some(cam) = scene.cameras.get_mut(&scene.active_camera) {
                cam.frame_aabb(&bounds, view, 1.25);
            }
            let view_name = format!("{prefix}_{view:?}.png").to_lowercase();
            let path = out_dir.join(view_name);
            let (img, meta) = self.render_to_png(scene, config, budgets, &path)?;
            images.push(img);
            metas.push(meta);
        }

        if let Some(orig) = saved_cam {
            scene.cameras.insert(scene.active_camera.clone(), orig);
        }

        let sheet_path = if save_contact_sheet && !images.is_empty() {
            let cols = if images.len() <= 2 {
                images.len() as u32
            } else {
                3
            };
            let sheet = compose_contact_sheet(&images, cols, 6);
            let sp = out_dir.join(format!("{prefix}_contact_sheet.png"));
            sheet.save_with_format(&sp, ImageFormat::Png).map_err(|e| {
                BleshyError::new(ErrorCode::IoError, format!("sheet save failed: {e}"))
            })?;
            Some(sp)
        } else {
            None
        };

        Ok(MultiAngleReport {
            view_outputs: metas,
            contact_sheet_path: sheet_path,
            total_duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
        })
    }

    fn ensure_shadow_map(&mut self, resolution: u32) {
        if self
            .shadow_map
            .as_ref()
            .is_some_and(|s| s.resolution == resolution)
        {
            return;
        }
        let dev = &self.ctx.device;
        let shadow_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow_map"),
            size: wgpu::Extent3d {
                width: resolution,
                height: resolution,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = shadow_tex.create_view(&Default::default());
        self.shadow_map = Some(CachedShadowMap {
            resolution,
            _tex: shadow_tex,
            view,
            scene_hash: None,
        });
    }

    fn ensure_targets(&mut self, key: TargetKey) {
        if let Some(pos) = self.cached_targets.iter().position(|t| t.key == key) {
            let last = self.cached_targets.len() - 1;
            if pos != last {
                let item = self.cached_targets.remove(pos);
                self.cached_targets.push(item);
            }
            return;
        }
        if self.cached_targets.len() >= 2 {
            self.cached_targets.remove(0);
        }
        let dev = &self.ctx.device;

        let hdr_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("hdr_color"),
            size: wgpu::Extent3d {
                width: key.width,
                height: key.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let hdr_view = hdr_tex.create_view(&Default::default());

        let msaa_tex = (key.msaa > 1).then(|| {
            dev.create_texture(&wgpu::TextureDescriptor {
                label: Some("hdr_msaa"),
                size: wgpu::Extent3d {
                    width: key.width,
                    height: key.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: key.msaa,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        });
        let msaa_view = msaa_tex
            .as_ref()
            .map(|t| t.create_view(&Default::default()));

        let depth_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("main_depth"),
            size: wgpu::Extent3d {
                width: key.width,
                height: key.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: key.msaa,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_tex.create_view(&Default::default());

        let depth_1x_tex = (key.msaa > 1).then(|| {
            dev.create_texture(&wgpu::TextureDescriptor {
                label: Some("ssao_depth_1x"),
                size: wgpu::Extent3d {
                    width: key.width,
                    height: key.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        });
        let depth_1x_view = depth_1x_tex
            .as_ref()
            .map(|t| t.create_view(&Default::default()));

        let sel_mask_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("selection_mask"),
            size: wgpu::Extent3d {
                width: key.width,
                height: key.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let sel_mask_view = sel_mask_tex.create_view(&Default::default());

        let aa_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("pre_fxaa_srgb"),
            size: wgpu::Extent3d {
                width: key.width,
                height: key.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let aa_view = aa_tex.create_view(&Default::default());

        let out_tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("final_rgba8"),
            size: wgpu::Extent3d {
                width: key.width,
                height: key.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let out_view = out_tex.create_view(&Default::default());

        let unpadded_bpr = key.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let staging = dev.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback_staging"),
            size: (padded_bpr * key.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        self.target_allocations += 1;
        self.cached_targets.push(CachedTargets {
            key,
            hdr_tex,
            hdr_view,
            _msaa_tex: msaa_tex,
            msaa_view,
            _depth_tex: depth_tex,
            depth_view,
            _depth_1x_tex: depth_1x_tex,
            depth_1x_view,
            _sel_mask_tex: sel_mask_tex,
            sel_mask_view,
            _aa_tex: aa_tex,
            aa_view,
            out_tex,
            out_view,
            staging,
            padded_bpr,
        });
    }

    fn ensure_gpu_mesh(
        &mut self,
        key: (MeshId, Option<ObjectId>),
        mesh: &RenderMesh,
        need_wireframe: bool,
    ) {
        if let Some(gm) = self.mesh_cache.get_mut(&key)
            && gm.revision == mesh.revision
            && gm.index_count == mesh.indices.len() as u32
        {
            gm.last_used_frame = self.frame_counter;
            if need_wireframe && gm.wire_ibuf.is_none() {
                let wire_indices = build_wireframe_indices(&mesh.indices);
                gm.wire_index_count = wire_indices.len() as u32;
                gm.wire_ibuf = Some(self.ctx.device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("mesh_wire_ibuf"),
                        contents: bytemuck::cast_slice(&wire_indices),
                        usage: wgpu::BufferUsages::INDEX,
                    },
                ));
            }
            return;
        }
        let verts = mesh.to_gpu_vertices();
        let vbuf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh_vbuf"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let ibuf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh_ibuf"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        let (wire_ibuf, wire_index_count) = if need_wireframe {
            let wi = build_wireframe_indices(&mesh.indices);
            let count = wi.len() as u32;
            let buf = self
                .ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mesh_wire_ibuf"),
                    contents: bytemuck::cast_slice(&wi),
                    usage: wgpu::BufferUsages::INDEX,
                });
            (Some(buf), count)
        } else {
            (None, 0)
        };
        let bytes = verts.len() * std::mem::size_of::<GpuVertex>() + mesh.indices.len() * 4;
        let frame = self.frame_counter;
        self.mesh_cache.insert(
            key,
            GpuMesh {
                revision: mesh.revision,
                vbuf,
                ibuf,
                wire_ibuf,
                index_count: mesh.indices.len() as u32,
                wire_index_count,
                bytes,
                last_used_frame: frame,
            },
        );
    }

    fn ensure_gpu_texture(&mut self, id: TextureId, tex: &Texture, budgets: &ResourceBudgets) {
        if let Some(gt) = self.tex_cache.get_mut(&id)
            && gt.revision == tex.revision
        {
            gt.last_used_frame = self.frame_counter;
            return;
        }
        let _ = budgets;
        let fmt = match tex.color_space {
            bleshy_core::ColorSpace::Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
            bleshy_core::ColorSpace::Linear => wgpu::TextureFormat::Rgba8Unorm,
        };
        let (gpu_tex, total_bytes) =
            upload_rgba_tex_mipmapped(&self.ctx.device, &self.ctx.queue, tex, fmt);
        let view = gpu_tex.create_view(&Default::default());
        self.tex_cache.insert(
            id,
            GpuTex {
                revision: tex.revision,
                _texture: gpu_tex,
                view,
                bytes: total_bytes,
                last_used_frame: self.frame_counter,
            },
        );
    }
}

fn build_wireframe_indices(tri_indices: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(tri_indices.len() * 2);
    for tri in tri_indices.chunks_exact(3) {
        out.extend_from_slice(&[tri[0], tri[1], tri[1], tri[2], tri[2], tri[0]]);
    }
    out
}

/// IEEE 754 binary16 -> binary32 decoder for Rgba16Float HDR readback.
fn f16_bits_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) as u32) << 31;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let mant = (bits & 0x03FF) as u32;
    let f32_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = 127 - 14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            sign | (e << 23) | (m << 13)
        }
    } else if exp == 31 {
        sign | (0xFF << 23) | (mant << 13)
    } else {
        sign | ((exp + (127 - 15)) << 23) | (mant << 13)
    };
    f32::from_bits(f32_bits)
}

fn upload_rgba_tex_mipmapped(
    dev: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &Texture,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, usize) {
    let owned_mips;
    let mips: &[bleshy_texture::texture::MipLevel] = if !tex.mipmaps.is_empty() {
        &tex.mipmaps
    } else if tex.width.max(tex.height) >= 4 {
        let mut copy = tex.clone();
        copy.generate_mipmaps();
        owned_mips = copy.mipmaps;
        &owned_mips
    } else {
        &[]
    };
    let mip_level_count = (1 + mips.len()) as u32;
    let size = wgpu::Extent3d {
        width: tex.width,
        height: tex.height,
        depth_or_array_layers: 1,
    };
    let gpu_tex = dev.create_texture(&wgpu::TextureDescriptor {
        label: Some(&tex.name),
        size,
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &tex.data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(tex.width * 4),
            rows_per_image: Some(tex.height),
        },
        size,
    );
    let mut total_bytes = tex.data.len();
    for (idx, level) in mips.iter().enumerate() {
        total_bytes += level.data.len();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu_tex,
                mip_level: (idx + 1) as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &level.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(level.width * 4),
                rows_per_image: Some(level.height),
            },
            wgpu::Extent3d {
                width: level.width,
                height: level.height,
                depth_or_array_layers: 1,
            },
        );
    }
    (gpu_tex, total_bytes)
}

/// Arrange equal-sized renders into a tidy dark-bordered multi-view contact sheet.
#[must_use]
pub fn compose_contact_sheet(images: &[RgbaImage], cols: u32, gap: u32) -> RgbaImage {
    if images.is_empty() {
        return RgbaImage::new(1, 1);
    }
    let cols = cols.max(1).min(images.len() as u32);
    let rows = (images.len() as u32).div_ceil(cols);
    let cell_w = images[0].width();
    let cell_h = images[0].height();
    let total_w = cols * cell_w + (cols + 1) * gap;
    let total_h = rows * cell_h + (rows + 1) * gap;
    let mut sheet = RgbaImage::from_pixel(total_w, total_h, Rgba([22, 24, 28, 255]));
    for (i, img) in images.iter().enumerate() {
        let r = i as u32 / cols;
        let c = i as u32 % cols;
        let ox = gap + c * (cell_w + gap);
        let oy = gap + r * (cell_h + gap);
        let w = img.width().min(cell_w);
        let h = img.height().min(cell_h);
        for y in 0..h {
            for x in 0..w {
                sheet.put_pixel(ox + x, oy + y, *img.get_pixel(x, y));
            }
        }
    }
    sheet
}

fn upload_rgba_tex(
    dev: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    width: u32,
    height: u32,
    data: &[u8],
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let tex = dev.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
    tex
}

fn bgl_uniform(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bgl_tex_2d(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x4,
        3 => Float32x2,
        4 => Float32x4,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        5 => Float32x4,
        6 => Float32x4,
        7 => Float32x4,
        8 => Float32x4,
        9 => Float32x3,
        10 => Float32x3,
        11 => Float32x3,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<InstanceGpu>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &ATTRS,
    }
}

fn create_pbr_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    msaa: u32,
    cull_mode: Option<wgpu::Face>,
    blend: bool,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("pbr_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_main"),
            buffers: &[Some(vertex_layout()), Some(instance_layout())],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: if blend {
                    Some(wgpu::BlendState::ALPHA_BLENDING)
                } else {
                    Some(wgpu::BlendState::REPLACE)
                },
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(!blend),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_shadow_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shadow_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_shadow"),
            buffers: &[Some(vertex_layout()), Some(instance_layout())],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Front),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 2.0,
                clamp: 0.0,
            },
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_depth_prepass_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("depth_prepass_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_shadow"),
            buffers: &[Some(vertex_layout()), Some(instance_layout())],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_wireframe_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    msaa: u32,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("wireframe_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_outline"),
            buffers: &[Some(vertex_layout()), Some(instance_layout())],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs_outline"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_ground_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    msaa: u32,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ground_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_ground"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs_ground"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_mask_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let max_blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        },
    };
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("selection_mask_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_mask"),
            buffers: &[Some(vertex_layout()), Some(instance_layout())],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs_mask"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(max_blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_outline_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    msaa: u32,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("outline_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_outline"),
            buffers: &[Some(vertex_layout()), Some(instance_layout())],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs_outline"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            // Inverted hull renders back faces extruded outward!
            cull_mode: Some(wgpu::Face::Front),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_sky_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    msaa: u32,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sky_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some("vs_sky"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some("fs_sky"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_post_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    sm: &wgpu::ShaderModule,
    vs_entry: &str,
    fs_entry: &str,
) -> wgpu::RenderPipeline {
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("post_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: sm,
            entry_point: Some(vs_entry),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: sm,
            entry_point: Some(fs_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}
