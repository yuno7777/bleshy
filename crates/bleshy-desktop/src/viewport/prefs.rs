//! Persistent Studio viewport quality preferences (`viewport.json`).

use bleshy_render::{RenderPassKind, ToneMapOperator};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// High-level viewport rendering quality preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportQualityPreset {
    Performance,
    #[default]
    Balanced,
    Ultra,
}

impl ViewportQualityPreset {
    pub const ALL: [Self; 3] = [Self::Performance, Self::Balanced, Self::Ultra];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Balanced => "Balanced",
            Self::Ultra => "Ultra",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Performance => "Fast interactive FXAA with 1024px shadows and no post-FX",
            Self::Balanced => {
                "Native HiDPI with 4x MSAA, 2048px PCF shadows, SSAO, and adaptive drag"
            }
            Self::Ultra => {
                "Maximum native resolution (up to 4K), 4x MSAA, full shadows, SSAO, and bloom"
            }
        }
    }
}

/// Studio viewport backdrop style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportBackdrop {
    #[default]
    Studio,
    Canvas,
    Sky,
}

impl ViewportBackdrop {
    pub const ALL: [Self; 3] = [Self::Studio, Self::Canvas, Self::Sky];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio cyclorama",
            Self::Canvas => "Flat canvas",
            Self::Sky => "Scene sky",
        }
    }
}

/// Viewport HDR tone-mapping curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportToneMap {
    #[default]
    AcesFilmic,
    AgX,
}

impl ViewportToneMap {
    pub const ALL: [Self; 2] = [Self::AcesFilmic, Self::AgX];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AcesFilmic => "ACES Filmic",
            Self::AgX => "AgX",
        }
    }

    #[must_use]
    pub const fn to_operator(self) -> ToneMapOperator {
        match self {
            Self::AcesFilmic => ToneMapOperator::AcesFilmic,
            Self::AgX => ToneMapOperator::AgX,
        }
    }
}

/// Diagnostic inspection pass override in the interactive viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportInspectPass {
    #[default]
    Shaded,
    Normals,
    Depth,
    AmbientOcclusion,
    Unlit,
}

impl ViewportInspectPass {
    pub const ALL: [Self; 5] = [
        Self::Shaded,
        Self::Normals,
        Self::Depth,
        Self::AmbientOcclusion,
        Self::Unlit,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Shaded => "Shaded",
            Self::Normals => "Normals",
            Self::Depth => "Depth",
            Self::AmbientOcclusion => "AO",
            Self::Unlit => "Unlit",
        }
    }

    #[must_use]
    pub const fn render_pass(self) -> RenderPassKind {
        match self {
            Self::Shaded => RenderPassKind::FinalColor,
            Self::Normals => RenderPassKind::WorldNormals,
            Self::Depth => RenderPassKind::Depth,
            Self::AmbientOcclusion => RenderPassKind::AmbientOcclusion,
            Self::Unlit => RenderPassKind::UnlitBaseColor,
        }
    }
}

/// User-configurable viewport quality settings persisted to `viewport.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewportPrefs {
    pub preset: ViewportQualityPreset,
    pub msaa_4x: bool,
    pub shadows: bool,
    pub ground_shadows: bool,
    pub ssao: bool,
    pub bloom: bool,
    pub adaptive_resolution: bool,
    pub backdrop: ViewportBackdrop,
    pub tonemap: ViewportToneMap,
    pub force_cpu: bool,
}

impl Default for ViewportPrefs {
    fn default() -> Self {
        Self::for_preset(ViewportQualityPreset::Balanced)
    }
}

impl ViewportPrefs {
    #[must_use]
    pub fn for_preset(preset: ViewportQualityPreset) -> Self {
        match preset {
            ViewportQualityPreset::Performance => Self {
                preset,
                msaa_4x: false,
                shadows: true,
                ground_shadows: false,
                ssao: false,
                bloom: false,
                adaptive_resolution: true,
                backdrop: ViewportBackdrop::Studio,
                tonemap: ViewportToneMap::AcesFilmic,
                force_cpu: false,
            },
            ViewportQualityPreset::Balanced => Self {
                preset,
                msaa_4x: true,
                shadows: true,
                ground_shadows: true,
                ssao: true,
                bloom: true,
                adaptive_resolution: true,
                backdrop: ViewportBackdrop::Studio,
                tonemap: ViewportToneMap::AcesFilmic,
                force_cpu: false,
            },
            ViewportQualityPreset::Ultra => Self {
                preset,
                msaa_4x: true,
                shadows: true,
                ground_shadows: true,
                ssao: true,
                bloom: true,
                adaptive_resolution: false,
                backdrop: ViewportBackdrop::Studio,
                tonemap: ViewportToneMap::AcesFilmic,
                force_cpu: false,
            },
        }
    }

    pub fn apply_preset(&mut self, preset: ViewportQualityPreset) {
        let keep_cpu = self.force_cpu;
        let keep_backdrop = self.backdrop;
        let keep_tonemap = self.tonemap;
        *self = Self::for_preset(preset);
        self.force_cpu = keep_cpu;
        self.backdrop = keep_backdrop;
        self.tonemap = keep_tonemap;
    }

    /// Physical pixel dimension cap for settled frames.
    #[must_use]
    pub const fn max_dimension(&self, is_cpu: bool) -> u32 {
        if is_cpu {
            match self.preset {
                ViewportQualityPreset::Performance => 960,
                ViewportQualityPreset::Balanced => 1280,
                ViewportQualityPreset::Ultra => 1600,
            }
        } else {
            match self.preset {
                ViewportQualityPreset::Performance => 1920,
                ViewportQualityPreset::Balanced => 2560,
                ViewportQualityPreset::Ultra => 4096,
            }
        }
    }

    /// Resolution scale factor applied while orbiting/panning/zooming when adaptive resolution is active.
    #[must_use]
    pub const fn interactive_scale(&self, is_cpu: bool) -> f32 {
        if !self.adaptive_resolution {
            return 1.0;
        }
        if is_cpu {
            match self.preset {
                ViewportQualityPreset::Performance => 0.45,
                ViewportQualityPreset::Balanced => 0.50,
                ViewportQualityPreset::Ultra => 0.60,
            }
        } else {
            match self.preset {
                ViewportQualityPreset::Performance => 0.60,
                ViewportQualityPreset::Balanced => 0.70,
                ViewportQualityPreset::Ultra => 0.85,
            }
        }
    }

    /// Directional shadow map resolution for settled vs interactive frames.
    #[must_use]
    pub const fn shadow_resolution(&self, interactive: bool, is_cpu: bool) -> u32 {
        if !self.shadows {
            return 512;
        }
        if is_cpu {
            return if interactive { 256 } else { 512 };
        }
        if interactive {
            1024
        } else {
            match self.preset {
                ViewportQualityPreset::Performance => 1024,
                ViewportQualityPreset::Balanced | ViewportQualityPreset::Ultra => 2048,
            }
        }
    }

    #[must_use]
    pub fn load(root: &Path) -> Self {
        fs::read(root.join("viewport.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, root: &Path) {
        if fs::create_dir_all(root).is_ok()
            && let Ok(bytes) = serde_json::to_vec_pretty(self)
        {
            let _ = fs::write(root.join("viewport.json"), bytes);
        }
    }
}
