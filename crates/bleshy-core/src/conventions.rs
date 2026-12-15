//! Engine-wide data conventions, color spaces, quality presets, and execution metrics.

use serde::{Deserialize, Serialize};

/// Current native serialization schema version for Bleshy assets and scenes.
pub const FORMAT_VERSION: u32 = 1;

/// Engine coordinate system convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordinateSystem {
    /// Right-handed Y-up, +Z forward (glTF 2.0 & Bleshy default).
    #[default]
    RightHandedYUp,
    /// Right-handed Z-up (CAD / Blender interchange conversion target).
    RightHandedZUp,
}

/// Colour space tagging preventing accidental double gamma or normal-map sRGB decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSpace {
    /// Non-linear IEC 61966-2-1 sRGB (albedo/base color, emissive, display PNGs).
    Srgb,
    /// Linear radiometric light or data values (normals, roughness, metallic, AO, HDR).
    Linear,
}

/// Semantic role of a texture map determining default color space and channel usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureRole {
    BaseColor,
    Normal,
    Roughness,
    Metallic,
    MetallicRoughness,
    Occlusion,
    Emissive,
    Height,
    Mask,
    EnvironmentHdr,
}

impl TextureRole {
    /// Normative color space required for this texture role.
    #[must_use]
    pub const fn expected_color_space(self) -> ColorSpace {
        match self {
            Self::BaseColor | Self::Emissive => ColorSpace::Srgb,
            Self::Normal
            | Self::Roughness
            | Self::Metallic
            | Self::MetallicRoughness
            | Self::Occlusion
            | Self::Height
            | Self::Mask
            | Self::EnvironmentHdr => ColorSpace::Linear,
        }
    }
}

/// Global quality tier governing rendering, shadow, anti-aliasing, and sampling trade-offs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    /// Fast low-resolution preview for tight agent iteration loops.
    Preview,
    /// Balanced consumer GPU preset (reference RTX 4060 Laptop target).
    #[default]
    Standard,
    /// High-resolution showcase quality with 4K shadow maps and full post-processing.
    High,
    /// Uncontaminated deterministic output for diagnostic AI evaluation passes.
    Diagnostic,
}

/// Timing and resource consumption metadata attached to command responses.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionMetrics {
    pub duration_ms: f64,
    pub memory_delta_bytes: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triangles_processed: Option<usize>,
}
