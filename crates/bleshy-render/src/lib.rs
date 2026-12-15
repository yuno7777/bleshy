//! Native `wgpu` + WGSL headless GPU rendering engine: Forward PBR (Cook-Torrance GGX,
//! clearcoat, anisotropy, sheen, subsurface, Fresnel glass), procedural IBL, PCF shadows,
//! depth SSAO, HDR bloom/tonemapping, MSAA/FXAA, stylised toon + outlines, 9 diagnostic passes,
//! multi-angle contact sheets, and CPU-safe `naga` shader validation.

#![forbid(unsafe_code)]

pub mod config;
pub mod context;
pub mod renderer;

pub use config::{
    BackgroundMode, MultiAngleReport, RenderConfig, RenderMetadata, RenderPassKind, ToneMapOperator,
};
pub use context::{AdapterSummary, GpuContext};
pub use renderer::{HeadlessRenderer, compose_contact_sheet};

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
}
