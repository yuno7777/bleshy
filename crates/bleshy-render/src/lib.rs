//! Native `wgpu` + WGSL headless GPU rendering engine: Forward PBR (Cook-Torrance GGX,
//! clearcoat, anisotropy, sheen, subsurface, Fresnel glass), procedural IBL, PCF shadows,
//! depth SSAO, HDR bloom/tonemapping, MSAA/FXAA, stylised toon + outlines, 9 diagnostic passes,
//! multi-angle contact sheets, and CPU-safe `naga` shader validation.

#![forbid(unsafe_code)]

pub mod config;
pub mod context;
pub mod cpu_raster;
pub mod renderer;

pub use config::{
    BackgroundMode, GroundPlaneConfig, MultiAngleReport, RenderBackend, RenderConfig,
    RenderMetadata, RenderPassKind, SelectionHighlightConfig, ToneMapOperator,
};
pub use context::{AdapterSummary, GpuContext};
pub use cpu_raster::CpuRasterRenderer;
pub use renderer::{HeadlessRenderer, compose_contact_sheet};

/// Unified headless renderer dispatching cleanly across GPU (`wgpu`) and pure-Rust CPU tile rasterizer.
/// When constructed with `RenderBackend::CpuOnly`, `wgpu` is NEVER initialized or queried.
pub enum UnifiedRenderer {
    Gpu(Box<HeadlessRenderer>),
    Cpu(CpuRasterRenderer),
}

impl std::fmt::Debug for UnifiedRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gpu(_) => f.write_str("UnifiedRenderer::Gpu(..)"),
            Self::Cpu(c) => f.debug_tuple("UnifiedRenderer::Cpu").field(c).finish(),
        }
    }
}

impl UnifiedRenderer {
    pub fn new(
        backend: RenderBackend,
        budgets: bleshy_core::ResourceBudgets,
    ) -> bleshy_core::BleshyResult<Self> {
        match backend {
            RenderBackend::CpuOnly => Ok(Self::Cpu(CpuRasterRenderer::new(budgets))),
            RenderBackend::Gpu => Ok(Self::Gpu(Box::new(HeadlessRenderer::new()?))),
            RenderBackend::Auto => match HeadlessRenderer::new() {
                Ok(gpu) => Ok(Self::Gpu(Box::new(gpu))),
                Err(_) => Ok(Self::Cpu(CpuRasterRenderer::new(budgets))),
            },
        }
    }

    #[must_use]
    pub fn is_cpu(&self) -> bool {
        matches!(self, Self::Cpu(_))
    }

    #[must_use]
    pub fn backend_label(&self) -> &'static str {
        match self {
            Self::Gpu(_) => "gpu_wgpu",
            Self::Cpu(_) => "cpu_tile_raster",
        }
    }

    #[must_use]
    pub fn adapter_name(&self) -> &str {
        match self {
            Self::Gpu(r) => &r.ctx.adapter_info.name,
            Self::Cpu(r) => r.adapter_name(),
        }
    }

    #[must_use]
    pub fn max_texture_dimension(&self) -> u32 {
        match self {
            Self::Gpu(r) => r.ctx.adapter_info.max_texture_dimension_2d,
            Self::Cpu(_) => 2048,
        }
    }

    pub fn clear_caches(&mut self) {
        if let Self::Gpu(r) = self {
            r.clear_caches();
        }
    }

    #[must_use]
    pub fn shadow_cache_hits(&self) -> u64 {
        match self {
            Self::Gpu(r) => r.shadow_cache_hits(),
            Self::Cpu(_) => 0,
        }
    }

    #[must_use]
    pub fn target_allocations(&self) -> u64 {
        match self {
            Self::Gpu(r) => r.target_allocations(),
            Self::Cpu(_) => 0,
        }
    }

    pub fn render_scene_rgba(
        &mut self,
        scene: &mut bleshy_scene::Scene,
        config: &RenderConfig,
        budgets: &bleshy_core::ResourceBudgets,
    ) -> bleshy_core::BleshyResult<(image::RgbaImage, RenderMetadata)> {
        match self {
            Self::Gpu(r) => r.render_scene(scene, config, budgets),
            Self::Cpu(r) => r.render_scene_rgba(scene, config),
        }
    }

    /// Render `scene` writing tight RGBA8 pixels directly into `out_pixels` (reusing its allocation).
    pub fn render_scene_rgba_into(
        &mut self,
        scene: &mut bleshy_scene::Scene,
        config: &RenderConfig,
        budgets: &bleshy_core::ResourceBudgets,
        out_pixels: &mut Vec<u8>,
    ) -> bleshy_core::BleshyResult<RenderMetadata> {
        match self {
            Self::Gpu(r) => r.render_scene_rgba_into(scene, config, budgets, out_pixels),
            Self::Cpu(r) => {
                let (img, meta) = r.render_scene_rgba(scene, config)?;
                let raw = img.into_raw();
                out_pixels.clear();
                out_pixels.extend_from_slice(&raw);
                Ok(meta)
            }
        }
    }

    pub fn render_to_png(
        &mut self,
        scene: &mut bleshy_scene::Scene,
        config: &RenderConfig,
        budgets: &bleshy_core::ResourceBudgets,
        output_path: impl AsRef<std::path::Path>,
    ) -> bleshy_core::BleshyResult<(image::RgbaImage, RenderMetadata)> {
        match self {
            Self::Gpu(r) => r.render_to_png(scene, config, budgets, output_path.as_ref()),
            Self::Cpu(r) => r.render_to_png(scene, config, output_path),
        }
    }
}

/// Embedded WGSL shader sources (stored canonically under workspace `shaders/`).
pub const SHADER_PBR_MAIN: &str = include_str!("../../../shaders/pbr_main.wgsl");
pub const SHADER_SHADOW: &str = include_str!("../../../shaders/shadow.wgsl");
pub const SHADER_OUTLINE: &str = include_str!("../../../shaders/outline.wgsl");
pub const SHADER_SKY: &str = include_str!("../../../shaders/sky.wgsl");
pub const SHADER_POSTPROCESS: &str = include_str!("../../../shaders/postprocess.wgsl");
pub const SHADER_POSTPROCESS_MSAA: &str = include_str!("../../../shaders/postprocess_msaa.wgsl");
pub const SHADER_FXAA: &str = include_str!("../../../shaders/fxaa.wgsl");
pub const SHADER_GROUND: &str = include_str!("../../../shaders/ground.wgsl");
pub const SHADER_MASK: &str = include_str!("../../../shaders/mask.wgsl");

/// Validate any WGSL source string offline on CPU using `naga` (no GPU driver required).
pub fn validate_wgsl_source(name: &str, source: &str) -> bleshy_core::BleshyResult<()> {
    let module = naga::front::wgsl::parse_str(source).map_err(|e| {
        bleshy_core::BleshyError::new(
            bleshy_core::ErrorCode::ShaderCompilationFailed,
            format!(
                "WGSL parse failed in '{name}': {}",
                e.emit_to_string(source)
            ),
        )
    })?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator.validate(&module).map_err(|e| {
        bleshy_core::BleshyError::new(
            bleshy_core::ErrorCode::ShaderCompilationFailed,
            format!("WGSL validation failed in '{name}': {e}"),
        )
    })?;
    Ok(())
}

/// Load an equirectangular environment image (`.hdr`, `.png`, `.jpg`) safely within `budgets`
/// for GPU & CPU Image-Based Lighting (`Scene::environment.hdr_map`).
pub fn load_hdri_environment(
    path: &std::path::Path,
    budgets: &bleshy_core::ResourceBudgets,
) -> bleshy_core::BleshyResult<bleshy_texture::Texture> {
    let meta = std::fs::metadata(path)?;
    let fsize = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    budgets.check_file_size(fsize)?;
    let dyn_img = image::open(path).map_err(|e| {
        bleshy_core::BleshyError::new(
            bleshy_core::ErrorCode::IoError,
            format!("failed to decode environment map '{}': {e}", path.display()),
        )
    })?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    budgets.check_texture_dimensions(w, h, 4)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("env_hdri");
    let mut tex = bleshy_texture::Texture::new_rgba8(
        name,
        bleshy_core::TextureRole::BaseColor,
        w,
        h,
        rgba.into_raw(),
        budgets,
    )?;
    tex.generate_mipmaps();
    Ok(tex)
}

/// Generate a deterministic synthetic equirectangular HDRI studio lighting map (warm key softbox
/// + cool rim softbox + dark studio floor) for reproducible offline IBL testing.
pub fn generate_synthetic_studio_hdri(
    width: u32,
    height: u32,
    budgets: &bleshy_core::ResourceBudgets,
) -> bleshy_core::BleshyResult<bleshy_texture::Texture> {
    budgets.check_texture_dimensions(width, height, 4)?;
    let mut data = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        let v = (y as f32 + 0.5) / height as f32;
        let phi = v * std::f32::consts::PI; // 0 = zenith (+Y), PI = nadir (-Y)
        let sp = phi.sin();
        let cp = phi.cos();
        for x in 0..width {
            let u = (x as f32 + 0.5) / width as f32;
            let theta = (u - 0.5) * std::f32::consts::TAU;
            let dir = bleshy_math::Vec3::new(theta.cos() * sp, cp, theta.sin() * sp);

            // Distinct directional studio softboxes (warm amber key on +X/+Y, cool cyan fill on -X/+Y)
            let key = dir
                .dot(bleshy_math::Vec3::new(0.65, 0.55, 0.52).normalize())
                .max(0.0)
                .powf(12.0);
            let fill = dir
                .dot(bleshy_math::Vec3::new(-0.75, 0.35, -0.55).normalize())
                .max(0.0)
                .powf(8.0);
            let sky = (cp * 0.5 + 0.5).clamp(0.0, 1.0);
            let r = (0.08 + 0.14 * sky + key * 2.2 + fill * 0.12).clamp(0.0, 1.0);
            let g = (0.09 + 0.16 * sky + key * 1.4 + fill * 0.65).clamp(0.0, 1.0);
            let b = (0.12 + 0.22 * sky + key * 0.55 + fill * 1.8).clamp(0.0, 1.0);
            let idx = ((y * width + x) * 4) as usize;
            data[idx] = (r.powf(1.0 / 2.2) * 255.0).round() as u8;
            data[idx + 1] = (g.powf(1.0 / 2.2) * 255.0).round() as u8;
            data[idx + 2] = (b.powf(1.0 / 2.2) * 255.0).round() as u8;
            data[idx + 3] = 255;
        }
    }
    let mut tex = bleshy_texture::Texture::new_rgba8(
        "synthetic_studio_hdri",
        bleshy_core::TextureRole::BaseColor,
        width,
        height,
        data,
        budgets,
    )?;
    tex.generate_mipmaps();
    Ok(tex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bleshy_core::ResourceBudgets;
    use bleshy_material::{GraphNodeKind, MaterialGraph};
    use bleshy_math::LinearColor;

    #[test]
    fn all_embedded_wgsl_shaders_validate_with_naga() {
        for (name, src) in [
            ("pbr_main.wgsl", SHADER_PBR_MAIN),
            ("shadow.wgsl", SHADER_SHADOW),
            ("outline.wgsl", SHADER_OUTLINE),
            ("sky.wgsl", SHADER_SKY),
            ("postprocess.wgsl", SHADER_POSTPROCESS),
            ("postprocess_msaa.wgsl", SHADER_POSTPROCESS_MSAA),
            ("fxaa.wgsl", SHADER_FXAA),
            ("ground.wgsl", SHADER_GROUND),
            ("mask.wgsl", SHADER_MASK),
        ] {
            validate_wgsl_source(name, src)
                .unwrap_or_else(|e| panic!("shader {name} failed naga validation: {e}"));
        }
    }

    #[test]
    fn generated_material_graph_wgsl_validates_with_naga() {
        let mut g = MaterialGraph::default();
        let n_noise = g.add_node(GraphNodeKind::Noise {
            frequency: 6.0,
            seed: 42,
        });
        let n_c0 = g.add_node(GraphNodeKind::ConstColor {
            value: LinearColor::rgb(0.2, 0.3, 0.8),
        });
        let n_c1 = g.add_node(GraphNodeKind::ConstColor {
            value: LinearColor::rgb(0.8, 0.4, 0.2),
        });
        let n_mix = g.add_node(GraphNodeKind::Mix);
        g.connect(n_c0, n_mix, "a");
        g.connect(n_c1, n_mix, "b");
        g.connect(n_noise, n_mix, "t");
        g.outputs.base_color = Some(n_mix);
        let wgsl = g.compile_wgsl(&ResourceBudgets::default()).unwrap();
        validate_wgsl_source("generated_graph.wgsl", &wgsl).unwrap();
    }

    #[test]
    fn invalid_wgsl_returns_structured_shader_error() {
        let err = validate_wgsl_source("bad.wgsl", "fn broken( { invalid").unwrap_err();
        assert_eq!(err.code, bleshy_core::ErrorCode::ShaderCompilationFailed);
    }

    #[test]
    fn cpu_only_backend_renders_all_passes_without_gpu_init() {
        use bleshy_geometry::{PrimitiveSpec, generate_primitive, primitives::PrimitiveOptions};
        use bleshy_material::{MaterialDefinition, ShadingModel};
        use bleshy_math::Transform;
        use bleshy_scene::{InspectionView, LightingPreset, MeshAsset, Scene};

        let budgets = ResourceBudgets::default();
        let mut renderer = UnifiedRenderer::new(RenderBackend::CpuOnly, budgets.clone()).unwrap();
        assert!(renderer.is_cpu());
        assert_eq!(renderer.backend_label(), "cpu_tile_raster");

        let mut scene = Scene::new("cpu_test");
        scene.apply_lighting_preset(LightingPreset::StudioProduct);
        let mesh = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: 1.0,
                segments: 24,
                rings: 16,
            },
            &PrimitiveOptions::default(),
            &budgets,
        )
        .unwrap();
        let mid = scene.add_mesh(MeshAsset::from_editable("sphere", mesh));
        let mut mat = MaterialDefinition::new("gold");
        mat.base_color = LinearColor::rgb(0.95, 0.72, 0.25);
        mat.metallic = 0.9;
        mat.roughness = 0.25;
        let mat_id = scene.materials.insert_definition(mat);
        let oid = scene
            .create_object("sphere", Some(mid), Transform::IDENTITY, None, &budgets)
            .unwrap();
        scene.assign_material(oid, 0, mat_id).unwrap();

        let bounds = scene.world_bounds();
        scene
            .cameras
            .entry(scene.active_camera.clone())
            .or_default()
            .frame_aabb(&bounds, InspectionView::ThreeQuarter, 1.25);

        for pass in [
            RenderPassKind::FinalColor,
            RenderPassKind::UnlitBaseColor,
            RenderPassKind::Depth,
            RenderPassKind::WorldNormals,
            RenderPassKind::ObjectId,
            RenderPassKind::MaterialId,
            RenderPassKind::SilhouetteMask,
            RenderPassKind::Wireframe,
            RenderPassKind::AmbientOcclusion,
        ] {
            let mut cfg = RenderConfig::from_preset(bleshy_core::QualityPreset::Preview);
            cfg.width = 128;
            cfg.height = 128;
            cfg.pass = pass;
            let (img, meta) = renderer
                .render_scene_rgba(&mut scene, &cfg, &budgets)
                .unwrap();
            assert_eq!(img.dimensions(), (128, 128));
            assert_eq!(meta.backend, "cpu_tile_raster");
            assert!(meta.triangle_count > 100);
            // Verify non-empty rendered content (center pixel hits the sphere)
            let center = img.get_pixel(64, 64);
            assert!(center[3] > 0, "pass {pass:?} center pixel should be opaque");
        }

        // Also test Toon shading path on CPU
        let mut toon_mat = MaterialDefinition::new("anime_toon");
        toon_mat.shading_model = ShadingModel::Toon;
        toon_mat.base_color = LinearColor::rgb(0.85, 0.45, 0.55);
        let toon_id = scene.materials.insert_definition(toon_mat);
        scene.assign_material(oid, 0, toon_id).unwrap();
        let mut cfg = RenderConfig::from_preset(bleshy_core::QualityPreset::Preview);
        cfg.width = 128;
        cfg.height = 128;
        let (toon_img, _) = renderer
            .render_scene_rgba(&mut scene, &cfg, &budgets)
            .unwrap();
        assert_eq!(toon_img.dimensions(), (128, 128));
    }

    #[test]
    fn runtime_material_graph_and_equirectangular_hdri_ibl_work_on_cpu_and_gpu() {
        use bleshy_geometry::primitives::PrimitiveOptions;
        use bleshy_geometry::{PrimitiveSpec, generate_primitive};
        use bleshy_material::MaterialDefinition;
        use bleshy_math::Transform;
        use bleshy_scene::{InspectionView, LightingPreset, MeshAsset, Scene};

        let budgets = ResourceBudgets::default();
        let mut scene = Scene::new("graph_and_hdri_test");
        scene.apply_lighting_preset(LightingPreset::StudioProduct);
        // Disable direct lights so IBL environment difference is 100% isolated
        for l in &mut scene.lights {
            l.enabled = false;
        }
        let sphere = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: 0.7,
                segments: 24,
                rings: 18,
            },
            &PrimitiveOptions::default(),
            &budgets,
        )
        .unwrap();
        let mid = scene.add_mesh(MeshAsset::from_editable("chrome_ball", sphere));

        // Build a real MaterialGraph producing a green-gold gradient albedo & low roughness
        let mut g = MaterialGraph::default();
        let n_uv = g.add_node(GraphNodeKind::Gradient { angle_deg: 45.0 });
        let n_c0 = g.add_node(GraphNodeKind::ConstColor {
            value: LinearColor::rgb(0.10, 0.85, 0.35),
        });
        let n_c1 = g.add_node(GraphNodeKind::ConstColor {
            value: LinearColor::rgb(0.95, 0.72, 0.18),
        });
        let n_mix = g.add_node(GraphNodeKind::Mix);
        let n_met = g.add_node(GraphNodeKind::ConstScalar { value: 0.90 });
        let n_rgh = g.add_node(GraphNodeKind::ConstScalar { value: 0.14 });
        g.connect(n_c0, n_mix, "a");
        g.connect(n_c1, n_mix, "b");
        g.connect(n_uv, n_mix, "t");
        g.outputs.base_color = Some(n_mix);
        g.outputs.metallic = Some(n_met);
        g.outputs.roughness = Some(n_rgh);

        let mut mat = MaterialDefinition::new("graph_metal");
        mat.base_color = LinearColor::rgb(0.05, 0.05, 0.05); // dark fallback so graph override is unmistakable!
        mat.metallic = 0.0;
        mat.roughness = 0.95;
        mat.graph = Some(g);
        let mat_id = scene.materials.insert_definition(mat);
        let oid = scene
            .create_object(
                "chrome_ball",
                Some(mid),
                Transform::IDENTITY,
                None,
                &budgets,
            )
            .unwrap();
        scene.assign_material(oid, 0, mat_id).unwrap();
        let bounds = scene.world_bounds();
        scene
            .cameras
            .entry(scene.active_camera.clone())
            .or_default()
            .frame_aabb(&bounds, InspectionView::ThreeQuarter, 1.3);

        let mut cfg = RenderConfig::from_preset(bleshy_core::QualityPreset::Preview);
        cfg.width = 96;
        cfg.height = 96;

        // 1. CPU baseline (no HDRI) vs CPU with synthetic equirectangular HDRI
        let cpu = CpuRasterRenderer::new(budgets.clone());
        let (cpu_no_hdri, _) = cpu.render_scene_rgba(&mut scene, &cfg).unwrap();
        let hdri = generate_synthetic_studio_hdri(128, 64, &budgets).unwrap();
        let hdri_id = scene.add_texture(hdri);
        scene.environment.hdr_map = Some(hdri_id);
        let (cpu_with_hdri, _) = cpu.render_scene_rgba(&mut scene, &cfg).unwrap();

        let mut cpu_diff = 0u64;
        for (a, b) in cpu_no_hdri.pixels().zip(cpu_with_hdri.pixels()) {
            cpu_diff += (a[0].abs_diff(b[0]) as u64)
                + (a[1].abs_diff(b[1]) as u64)
                + (a[2].abs_diff(b[2]) as u64);
        }
        assert!(
            cpu_diff > 500,
            "equirectangular HDRI must visibly change CPU IBL reflections, diff={cpu_diff}"
        );

        // 2. GPU runtime MaterialGraph pipeline compilation + HDRI IBL (when a GPU adapter is present)
        if let Ok(mut gpu) = HeadlessRenderer::new() {
            let (gpu_with_hdri, _) = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap();
            assert!(
                gpu.cached_graph_pipeline_count() >= 1,
                "expected runtime-compiled MaterialGraph GPU pipeline in cache"
            );
            scene.environment.hdr_map = None;
            let (gpu_no_hdri, _) = gpu.render_scene(&mut scene, &cfg, &budgets).unwrap();
            let mut gpu_diff = 0u64;
            for (a, b) in gpu_no_hdri.pixels().zip(gpu_with_hdri.pixels()) {
                gpu_diff += (a[0].abs_diff(b[0]) as u64)
                    + (a[1].abs_diff(b[1]) as u64)
                    + (a[2].abs_diff(b[2]) as u64);
            }
            assert!(
                gpu_diff > 500,
                "equirectangular HDRI must visibly change GPU IBL reflections, diff={gpu_diff}"
            );
        }
    }
}
