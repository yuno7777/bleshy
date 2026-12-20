//! Rendering configuration, quality presets, 9 diagnostic render passes, and structured metadata.

use bleshy_core::{ObjectId, QualityPreset};
use bleshy_math::{LinearColor, Vec3};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Explicit execution backend selection.
/// `CpuOnly` guarantees that `wgpu` is never initialized or queried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderBackend {
    /// Prefer GPU when a compatible adapter is available; fall back to pure-Rust CPU rasterizer otherwise.
    #[default]
    Auto,
    /// Require GPU (`wgpu`); fail explicitly if no GPU adapter is available.
    Gpu,
    /// Pure-Rust multithreaded CPU tile rasterizer; NEVER initializes `wgpu`.
    CpuOnly,
}

/// All 9 Section 40 render passes (FinalColor + 8 uncontaminated diagnostic passes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderPassKind {
    #[default]
    FinalColor,
    UnlitBaseColor,
    Depth,
    WorldNormals,
    ObjectId,
    MaterialId,
    SilhouetteMask,
    Wireframe,
    AmbientOcclusion,
}

impl RenderPassKind {
    #[must_use]
    pub const fn shader_mode_id(self) -> f32 {
        match self {
            Self::FinalColor => 0.0,
            Self::UnlitBaseColor => 1.0,
            Self::Depth => 2.0,
            Self::WorldNormals => 3.0,
            Self::ObjectId => 4.0,
            Self::MaterialId => 5.0,
            Self::SilhouetteMask => 6.0,
            Self::Wireframe => 7.0,
            Self::AmbientOcclusion => 8.0,
        }
    }

    #[must_use]
    pub const fn is_diagnostic(self) -> bool {
        !matches!(self, Self::FinalColor)
    }
}

/// HDR-to-display tone mapping operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneMapOperator {
    None,
    #[default]
    AcesFilmic,
    AgX,
    Reinhard,
}

impl ToneMapOperator {
    #[must_use]
    pub const fn id(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::AcesFilmic => 1.0,
            Self::AgX => 2.0,
            Self::Reinhard => 3.0,
        }
    }
}

/// Background fill mode.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum BackgroundMode {
    #[default]
    SkyGradient,
    Solid {
        color: LinearColor,
    },
    Transparent,
    /// Subtle studio cyclorama backdrop gradient (center glow -> outer edge).
    StudioBackdrop {
        center: LinearColor,
        edge: LinearColor,
        top_lift: LinearColor,
    },
}

/// Optional 3D studio ground plane (analytic anti-aliased grid + directional PCF shadow catcher).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroundPlaneConfig {
    /// Master toggle (`false` by default so headless CLI/MCP renders stay unchanged).
    pub enabled: bool,
    /// Render analytic anti-aliased major/minor 3D grid + X/Z world axes.
    pub show_grid: bool,
    /// Vertical world Y offset of the ground plane (typically scene `min.y`).
    pub y_offset: f32,
    /// World horizontal center `(x, z)` where the ground plane and radial fade are centered.
    pub center_xz: [f32; 2],
    /// Minor grid cell spacing in world units (major subdivisions every 5 cells).
    pub grid_scale: f32,
    /// Outer radius of the ground plane and radial fade in world units.
    pub fade_radius: f32,
    /// Linear RGBA color for minor grid lines.
    pub minor_color: [f32; 4],
    /// Linear RGBA color for major grid lines.
    pub major_color: [f32; 4],
    /// Opacity `[0.0..=1.0]` of directional PCF shadows cast onto the floor.
    pub shadow_opacity: f32,
    /// Line width multiplier (e.g. scaled by display DPI).
    pub line_width_scale: f32,
}

impl Default for GroundPlaneConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            show_grid: false,
            y_offset: 0.0,
            center_xz: [0.0, 0.0],
            grid_scale: 0.25,
            fade_radius: 12.0,
            minor_color: [0.22, 0.24, 0.30, 0.28],
            major_color: [0.34, 0.38, 0.46, 0.48],
            shadow_opacity: 0.38,
            line_width_scale: 1.0,
        }
    }
}

/// Optional GPU screen-space silhouette outline for selected and hovered scene objects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionHighlightConfig {
    /// Selected object rendered with crisp accent silhouette outline.
    pub selected_object: Option<ObjectId>,
    /// Hovered object rendered with subtle hover silhouette outline.
    pub hovered_object: Option<ObjectId>,
    /// Display-space sRGB RGBA outline color for the selected object.
    pub selected_color: [f32; 4],
    /// Display-space sRGB RGBA outline color for the hovered object.
    pub hovered_color: [f32; 4],
    /// Outline thickness in physical pixels (set `0.0` to disable).
    pub outline_px: f32,
}

impl Default for SelectionHighlightConfig {
    fn default() -> Self {
        Self {
            selected_object: None,
            hovered_object: None,
            selected_color: [0.22, 0.74, 0.98, 0.96],
            hovered_color: [0.92, 0.95, 1.0, 0.55],
            outline_px: 0.0,
        }
    }
}

/// Complete headless render configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderConfig {
    pub width: u32,
    pub height: u32,
    pub pass: RenderPassKind,
    pub quality: QualityPreset,
    pub msaa_samples: u32,
    pub shadow_resolution: u32,
    pub shadows_enabled: bool,
    pub ssao_strength: f32,
    pub bloom_strength: f32,
    pub exposure: f32,
    pub white_balance: [f32; 3],
    pub tonemap: ToneMapOperator,
    pub fxaa_enabled: bool,
    pub background: BackgroundMode,
    #[serde(default)]
    pub ground_plane: GroundPlaneConfig,
    #[serde(default)]
    pub vignette_strength: f32,
    #[serde(default)]
    pub solid_clay_override: bool,
    #[serde(default)]
    pub wireframe_overlay: bool,
    #[serde(default)]
    pub selection_highlight: SelectionHighlightConfig,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self::from_preset(QualityPreset::Standard)
    }
}

impl RenderConfig {
    #[must_use]
    pub fn from_preset(preset: QualityPreset) -> Self {
        match preset {
            QualityPreset::Preview => Self {
                width: 512,
                height: 512,
                pass: RenderPassKind::FinalColor,
                quality: preset,
                msaa_samples: 1,
                shadow_resolution: 1024,
                shadows_enabled: true,
                ssao_strength: 0.0,
                bloom_strength: 0.0,
                exposure: 1.05,
                white_balance: [1.0, 1.0, 1.0],
                tonemap: ToneMapOperator::AcesFilmic,
                fxaa_enabled: true,
                background: BackgroundMode::SkyGradient,
                ground_plane: GroundPlaneConfig::default(),
                vignette_strength: 0.0,
                solid_clay_override: false,
                wireframe_overlay: false,
                selection_highlight: SelectionHighlightConfig::default(),
            },
            QualityPreset::Standard => Self {
                width: 768,
                height: 768,
                pass: RenderPassKind::FinalColor,
                quality: preset,
                msaa_samples: 4,
                shadow_resolution: 2048,
                shadows_enabled: true,
                ssao_strength: 0.35,
                bloom_strength: 0.14,
                exposure: 1.08,
                white_balance: [1.0, 1.0, 1.0],
                tonemap: ToneMapOperator::AcesFilmic,
                fxaa_enabled: false,
                background: BackgroundMode::SkyGradient,
                ground_plane: GroundPlaneConfig::default(),
                vignette_strength: 0.0,
                solid_clay_override: false,
                wireframe_overlay: false,
                selection_highlight: SelectionHighlightConfig::default(),
            },
            QualityPreset::High => Self {
                width: 1280,
                height: 960,
                pass: RenderPassKind::FinalColor,
                quality: preset,
                msaa_samples: 4,
                shadow_resolution: 2048,
                shadows_enabled: true,
                ssao_strength: 0.42,
                bloom_strength: 0.18,
                exposure: 1.08,
                white_balance: [1.0, 1.0, 1.0],
                tonemap: ToneMapOperator::AcesFilmic,
                fxaa_enabled: false,
                background: BackgroundMode::SkyGradient,
                ground_plane: GroundPlaneConfig::default(),
                vignette_strength: 0.0,
                solid_clay_override: false,
                wireframe_overlay: false,
                selection_highlight: SelectionHighlightConfig::default(),
            },
            QualityPreset::Diagnostic => Self {
                width: 512,
                height: 512,
                pass: RenderPassKind::WorldNormals,
                quality: preset,
                msaa_samples: 1,
                shadow_resolution: 512,
                shadows_enabled: false,
                ssao_strength: 0.0,
                bloom_strength: 0.0,
                exposure: 1.0,
                white_balance: [1.0, 1.0, 1.0],
                tonemap: ToneMapOperator::None,
                fxaa_enabled: false,
                background: BackgroundMode::Transparent,
                ground_plane: GroundPlaneConfig::default(),
                vignette_strength: 0.0,
                solid_clay_override: false,
                wireframe_overlay: false,
                selection_highlight: SelectionHighlightConfig::default(),
            },
        }
    }
}

/// Structured render output metadata returned on every headless render (Section 39).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderMetadata {
    pub width: u32,
    pub height: u32,
    pub pass: RenderPassKind,
    pub quality: QualityPreset,
    pub camera_position: Vec3,
    pub camera_target: Vec3,
    pub render_duration_ms: f64,
    #[serde(default)]
    pub cpu_prepare_ms: f64,
    #[serde(default)]
    pub gpu_wait_ms: f64,
    #[serde(default)]
    pub readback_copy_ms: f64,
    #[serde(default)]
    pub png_encode_ms: f64,
    /// True when the GPU reused a directional depth map instead of drawing the shadow pass.
    #[serde(default)]
    pub shadow_map_cached: bool,
    pub triangle_count: usize,
    pub draw_calls: usize,
    pub instance_count: usize,
    pub texture_memory_bytes: usize,
    pub backend: String,
    pub adapter_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<PathBuf>,
    pub warnings: Vec<String>,
}

/// Result summary of a multi-angle turnaround + contact sheet render.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiAngleReport {
    pub view_outputs: Vec<RenderMetadata>,
    pub contact_sheet_path: Option<PathBuf>,
    pub total_duration_ms: f64,
}
