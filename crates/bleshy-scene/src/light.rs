//! Light sources (directional, point, spot, environment/IBL) and 6 reusable lighting presets.

use bleshy_core::TextureId;
use bleshy_math::{LinearColor, Vec3, normalize_safe};
use serde::{Deserialize, Serialize};

/// Light emitter geometry and falloff.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LightKind {
    Directional {
        direction: Vec3,
    },
    Point {
        position: Vec3,
        range: f32,
    },
    Spot {
        position: Vec3,
        direction: Vec3,
        range: f32,
        inner_cone_deg: f32,
        outer_cone_deg: f32,
    },
}

/// Scene light source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub name: String,
    pub kind: LightKind,
    pub color: LinearColor,
    pub intensity: f32,
    pub casts_shadows: bool,
    pub enabled: bool,
}

/// Environment & image-based lighting dome configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentLight {
    pub sky_zenith: LinearColor,
    pub sky_horizon: LinearColor,
    pub ground_color: LinearColor,
    pub intensity: f32,
    pub ambient_fill: f32,
    pub rotation_deg: f32,
    pub hdr_map: Option<TextureId>,
}

impl Default for EnvironmentLight {
    fn default() -> Self {
        Self {
            sky_zenith: LinearColor::rgb(0.42, 0.56, 0.78),
            sky_horizon: LinearColor::rgb(0.75, 0.78, 0.84),
            ground_color: LinearColor::rgb(0.16, 0.15, 0.14),
            intensity: 0.85,
            ambient_fill: 0.12,
            rotation_deg: 0.0,
            hdr_map: None,
        }
    }
}

/// Six standard reproducible lighting presets (Section 32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingPreset {
    NeutralInspection,
    StudioProduct,
    SoftPortrait,
    OutdoorDaylight,
    DramaticCinematic,
    StylisedCharacter,
}

/// Construct lights + environment dome for any of the 6 standard lighting presets.
#[must_use]
pub fn build_lighting_preset(preset: LightingPreset) -> (Vec<Light>, EnvironmentLight) {
    match preset {
        LightingPreset::NeutralInspection => (
            vec![
                Light {
                    name: "key".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(-0.55, -0.75, -0.5), Vec3::NEG_Y),
                    },
                    color: LinearColor::rgb(1.0, 0.99, 0.97),
                    intensity: 2.6,
                    casts_shadows: true,
                    enabled: true,
                },
                Light {
                    name: "fill".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(0.7, -0.3, -0.4), Vec3::NEG_Y),
                    },
                    color: LinearColor::rgb(0.86, 0.91, 1.0),
                    intensity: 1.0,
                    casts_shadows: false,
                    enabled: true,
                },
                Light {
                    name: "rim".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(0.1, -0.35, 0.9), Vec3::Z),
                    },
                    color: LinearColor::rgb(0.95, 0.97, 1.0),
                    intensity: 0.85,
                    casts_shadows: false,
                    enabled: true,
                },
            ],
            EnvironmentLight {
                sky_zenith: LinearColor::rgb(0.55, 0.58, 0.62),
                sky_horizon: LinearColor::rgb(0.78, 0.79, 0.81),
                ground_color: LinearColor::rgb(0.24, 0.24, 0.25),
                intensity: 0.9,
                ambient_fill: 0.14,
                rotation_deg: 0.0,
                hdr_map: None,
            },
        ),
        LightingPreset::StudioProduct => (
            vec![
                Light {
                    name: "softbox_key".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(-0.62, -0.68, -0.42), Vec3::NEG_Y),
                    },
                    color: LinearColor::rgb(1.0, 0.97, 0.93),
                    intensity: 3.4,
                    casts_shadows: true,
                    enabled: true,
                },
                Light {
                    name: "cool_fill".into(),
                    kind: LightKind::Point {
                        position: Vec3::new(-3.2, 1.8, 2.2),
                        range: 14.0,
                    },
                    color: LinearColor::rgb(0.76, 0.88, 1.0),
                    intensity: 14.0,
                    casts_shadows: false,
                    enabled: true,
                },
                Light {
                    name: "warm_rim".into(),
                    kind: LightKind::Spot {
                        position: Vec3::new(2.2, 2.8, -2.6),
                        direction: normalize_safe(Vec3::new(-0.6, -0.6, 0.7), Vec3::NEG_Y),
                        range: 14.0,
                        inner_cone_deg: 22.0,
                        outer_cone_deg: 44.0,
                    },
                    color: LinearColor::rgb(1.0, 0.88, 0.72),
                    intensity: 24.0,
                    casts_shadows: false,
                    enabled: true,
                },
            ],
            EnvironmentLight {
                sky_zenith: LinearColor::rgb(0.65, 0.68, 0.74),
                sky_horizon: LinearColor::rgb(0.95, 0.94, 0.92),
                ground_color: LinearColor::rgb(0.18, 0.19, 0.21),
                intensity: 1.05,
                ambient_fill: 0.12,
                rotation_deg: 25.0,
                hdr_map: None,
            },
        ),
        LightingPreset::SoftPortrait => (
            vec![
                Light {
                    name: "beauty_key".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(-0.4, -0.5, -0.75), Vec3::NEG_Z),
                    },
                    color: LinearColor::rgb(1.0, 0.95, 0.89),
                    intensity: 2.5,
                    casts_shadows: true,
                    enabled: true,
                },
                Light {
                    name: "bounce_fill".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(0.65, 0.25, -0.65), Vec3::Y),
                    },
                    color: LinearColor::rgb(0.92, 0.88, 0.95),
                    intensity: 1.15,
                    casts_shadows: false,
                    enabled: true,
                },
                Light {
                    name: "hair_rim".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(0.3, -0.45, 0.85), Vec3::Z),
                    },
                    color: LinearColor::rgb(1.0, 0.92, 0.82),
                    intensity: 1.35,
                    casts_shadows: false,
                    enabled: true,
                },
            ],
            EnvironmentLight {
                sky_zenith: LinearColor::rgb(0.58, 0.56, 0.62),
                sky_horizon: LinearColor::rgb(0.86, 0.82, 0.80),
                ground_color: LinearColor::rgb(0.32, 0.28, 0.26),
                intensity: 0.95,
                ambient_fill: 0.18,
                rotation_deg: 0.0,
                hdr_map: None,
            },
        ),
        LightingPreset::OutdoorDaylight => (
            vec![
                Light {
                    name: "sun".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(-0.45, -0.82, -0.35), Vec3::NEG_Y),
                    },
                    color: LinearColor::rgb(1.0, 0.96, 0.86),
                    intensity: 4.2,
                    casts_shadows: true,
                    enabled: true,
                },
                Light {
                    name: "sky_bounce".into(),
                    kind: LightKind::Directional {
                        direction: Vec3::new(0.3, 0.85, 0.35).normalize(),
                    },
                    color: LinearColor::rgb(0.55, 0.72, 0.98),
                    intensity: 0.65,
                    casts_shadows: false,
                    enabled: true,
                },
            ],
            EnvironmentLight {
                sky_zenith: LinearColor::rgb(0.20, 0.48, 0.92),
                sky_horizon: LinearColor::rgb(0.76, 0.86, 0.96),
                ground_color: LinearColor::rgb(0.24, 0.22, 0.17),
                intensity: 1.1,
                ambient_fill: 0.16,
                rotation_deg: 0.0,
                hdr_map: None,
            },
        ),
        LightingPreset::DramaticCinematic => (
            vec![
                Light {
                    name: "chiaroscuro_key".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(-0.82, -0.48, -0.32), Vec3::NEG_Y),
                    },
                    color: LinearColor::rgb(1.0, 0.84, 0.64),
                    intensity: 4.5,
                    casts_shadows: true,
                    enabled: true,
                },
                Light {
                    name: "teal_rim".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(0.68, -0.22, 0.70), Vec3::Z),
                    },
                    color: LinearColor::rgb(0.28, 0.68, 0.98),
                    intensity: 2.1,
                    casts_shadows: false,
                    enabled: true,
                },
            ],
            EnvironmentLight {
                sky_zenith: LinearColor::rgb(0.06, 0.09, 0.16),
                sky_horizon: LinearColor::rgb(0.18, 0.22, 0.30),
                ground_color: LinearColor::rgb(0.04, 0.04, 0.05),
                intensity: 0.45,
                ambient_fill: 0.05,
                rotation_deg: 0.0,
                hdr_map: None,
            },
        ),
        LightingPreset::StylisedCharacter => (
            vec![
                Light {
                    name: "cel_sun".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(-0.48, -0.62, -0.62), Vec3::NEG_Y),
                    },
                    color: LinearColor::rgb(1.0, 0.98, 0.95),
                    intensity: 2.8,
                    casts_shadows: true,
                    enabled: true,
                },
                Light {
                    name: "anime_rim".into(),
                    kind: LightKind::Directional {
                        direction: normalize_safe(Vec3::new(0.55, -0.25, 0.78), Vec3::Z),
                    },
                    color: LinearColor::rgb(0.90, 0.95, 1.0),
                    intensity: 1.2,
                    casts_shadows: false,
                    enabled: true,
                },
            ],
            EnvironmentLight {
                sky_zenith: LinearColor::rgb(0.52, 0.68, 0.95),
                sky_horizon: LinearColor::rgb(0.88, 0.92, 0.98),
                ground_color: LinearColor::rgb(0.35, 0.33, 0.40),
                intensity: 0.95,
                ambient_fill: 0.22,
                rotation_deg: 0.0,
                hdr_map: None,
            },
        ),
    }
}
