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
    BackgroundMode, MultiAngleReport, RenderBackend, RenderConfig, RenderMetadata, RenderPassKind,
    ToneMapOperator,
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
}
