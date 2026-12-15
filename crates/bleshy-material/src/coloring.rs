//! Detailed colouring system (gradients, palettes, curvature/height/noise/triplanar)
//! and composable layered material evaluation (`MaterialLayerStack`).

use bleshy_math::{LinearColor, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Gradient stop on `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    pub position: f32,
    pub color: LinearColor,
}

/// Multi-stop linear colour ramp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorRamp {
    pub stops: Vec<ColorStop>,
}

impl ColorRamp {
    #[must_use]
    pub fn two_stop(a: LinearColor, b: LinearColor) -> Self {
        Self {
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: a,
                },
                ColorStop {
                    position: 1.0,
                    color: b,
                },
            ],
        }
    }

    #[must_use]
    pub fn sample(&self, t: f32) -> LinearColor {
        if self.stops.is_empty() {
            return LinearColor::WHITE;
        }
        let t = t.clamp(0.0, 1.0);
        if t <= self.stops[0].position {
            return self.stops[0].color;
        }
        for w in self.stops.windows(2) {
            if t <= w[1].position {
                let span = (w[1].position - w[0].position).max(1e-6);
                return w[0].color.lerp(w[1].color, (t - w[0].position) / span);
            }
        }
        self.stops.last().unwrap().color
    }
}

/// Procedural or spatial colour source for materials and layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ColorSource {
    Solid {
        color: LinearColor,
    },
    LinearGradient {
        ramp: ColorRamp,
        angle_deg: f32,
        object_space: bool,
    },
    RadialGradient {
        ramp: ColorRamp,
        center: Vec2,
        radius: f32,
    },
    HeightGradient {
        ramp: ColorRamp,
        min_y: f32,
        max_y: f32,
    },
    CurvatureTint {
        base: LinearColor,
        crevice: LinearColor,
        ridge: LinearColor,
    },
    NoiseVariation {
        color_a: LinearColor,
        color_b: LinearColor,
        frequency: f32,
        seed: u64,
    },
    Palette {
        colors: Vec<LinearColor>,
        frequency: f32,
        seed: u64,
    },
}

impl ColorSource {
    #[must_use]
    pub fn evaluate(&self, ctx: &SurfaceEvalContext) -> LinearColor {
        match self {
            Self::Solid { color } => *color,
            Self::LinearGradient {
                ramp,
                angle_deg,
                object_space,
            } => {
                let (s, c) = angle_deg.to_radians().sin_cos();
                let p = if *object_space {
                    Vec2::new(ctx.object_pos.x * 0.5 + 0.5, ctx.object_pos.y * 0.5 + 0.5)
                } else {
                    ctx.uv
                };
                let t = (p.x * c + p.y * s).clamp(0.0, 1.0);
                ramp.sample(t)
            }
            Self::RadialGradient {
                ramp,
                center,
                radius,
            } => {
                let d = (ctx.uv - *center).length() / radius.max(1e-4);
                ramp.sample(d)
            }
            Self::HeightGradient { ramp, min_y, max_y } => {
                let span = (max_y - min_y).max(1e-4);
                let t = ((ctx.object_pos.y - min_y) / span).clamp(0.0, 1.0);
                ramp.sample(t)
            }
            Self::CurvatureTint {
                base,
                crevice,
                ridge,
            } => {
                let c = ctx.curvature.clamp(-1.0, 1.0);
                if c < 0.0 {
                    base.lerp(*crevice, -c)
                } else {
                    base.lerp(*ridge, c)
                }
            }
            Self::NoiseVariation {
                color_a,
                color_b,
                frequency,
                seed,
            } => {
                let n = hash_fbm3(ctx.object_pos * *frequency, *seed);
                color_a.lerp(*color_b, n)
            }
            Self::Palette {
                colors,
                frequency,
                seed,
            } => {
                if colors.is_empty() {
                    return LinearColor::WHITE;
                }
                let n = hash_fbm3(ctx.object_pos * *frequency, *seed);
                let idx = ((n * colors.len() as f32).floor() as usize).min(colors.len() - 1);
                colors[idx]
            }
        }
    }
}

/// Layer blend operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Add,
    SoftLight,
}

impl BlendMode {
    #[must_use]
    pub fn apply(self, base: LinearColor, over: LinearColor, opacity: f32) -> LinearColor {
        let t = opacity.clamp(0.0, 1.0);
        let ch = |a: f32, b: f32| -> f32 {
            let mixed = match self {
                Self::Normal => b,
                Self::Multiply => a * b,
                Self::Screen => 1.0 - (1.0 - a) * (1.0 - b),
                Self::Overlay => {
                    if a < 0.5 {
                        2.0 * a * b
                    } else {
                        1.0 - 2.0 * (1.0 - a) * (1.0 - b)
                    }
                }
                Self::Add => (a + b).min(4.0),
                Self::SoftLight => (1.0 - 2.0 * b) * a * a + 2.0 * b * a,
            };
            a + (mixed - a) * t
        };
        LinearColor::new(
            ch(base.r, over.r),
            ch(base.g, over.g),
            ch(base.b, over.b),
            base.a,
        )
    }
}

/// Spatial or procedural mask determining where a `MaterialLayer` applies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerMask {
    Constant {
        value: f32,
    },
    HeightRange {
        min_y: f32,
        max_y: f32,
        feather: f32,
    },
    EdgeWear {
        curvature_threshold: f32,
        sharpness: f32,
    },
    CreviceDirt {
        curvature_threshold: f32,
        intensity: f32,
    },
    Noise {
        frequency: f32,
        threshold: f32,
        softness: f32,
        seed: u64,
    },
    Checker {
        scale: f32,
    },
    Stripe {
        scale: f32,
        vertical: bool,
    },
    Region {
        name: String,
    },
}

impl LayerMask {
    #[must_use]
    pub fn evaluate(&self, ctx: &SurfaceEvalContext) -> f32 {
        match self {
            Self::Constant { value } => value.clamp(0.0, 1.0),
            Self::HeightRange {
                min_y,
                max_y,
                feather,
            } => {
                let f = feather.max(1e-4);
                let lo = ((ctx.object_pos.y - min_y) / f).clamp(0.0, 1.0);
                let hi = ((max_y - ctx.object_pos.y) / f).clamp(0.0, 1.0);
                (lo * hi).clamp(0.0, 1.0)
            }
            Self::EdgeWear {
                curvature_threshold,
                sharpness,
            } => ((ctx.curvature - curvature_threshold) * sharpness.max(0.5)).clamp(0.0, 1.0),
            Self::CreviceDirt {
                curvature_threshold,
                intensity,
            } => ((-ctx.curvature - curvature_threshold) * intensity.max(0.5)).clamp(0.0, 1.0),
            Self::Noise {
                frequency,
                threshold,
                softness,
                seed,
            } => {
                let n = hash_fbm3(ctx.object_pos * *frequency, *seed);
                let s = softness.max(1e-3);
                ((n - threshold) / s + 0.5).clamp(0.0, 1.0)
            }
            Self::Checker { scale } => {
                let x = (ctx.uv.x * scale).floor() as i32;
                let y = (ctx.uv.y * scale).floor() as i32;
                if (x + y).rem_euclid(2) == 0 { 1.0 } else { 0.0 }
            }
            Self::Stripe { scale, vertical } => {
                let c = if *vertical { ctx.uv.x } else { ctx.uv.y };
                if ((c * scale).floor() as i32).rem_euclid(2) == 0 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Region { name } => {
                if ctx.region == name.as_str() {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// Composable material layer applied over the base PBR material (dirt, wear, paint, fabric, trims).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialLayer {
    pub name: String,
    pub enabled: bool,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub mask: LayerMask,
    pub color: Option<ColorSource>,
    pub roughness: Option<f32>,
    pub metallic: Option<f32>,
    pub height_bump: f32,
}

/// Ordered stack of independently editable material layers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialLayerStack {
    pub layers: Vec<MaterialLayer>,
}

/// Surface query context passed into colour sources, layer stacks, and material graphs.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceEvalContext<'a> {
    pub uv: Vec2,
    pub object_pos: Vec3,
    pub world_pos: Vec3,
    pub normal: Vec3,
    /// Approximate mean curvature (`< 0` crevice, `> 0` sharp ridge/edge).
    pub curvature: f32,
    pub region: &'a str,
}

/// Resolved PBR surface sample at a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvaluatedSurface {
    pub base_color: LinearColor,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: LinearColor,
    pub ao: f32,
    pub opacity: f32,
    pub height: f32,
}

impl MaterialLayerStack {
    #[must_use]
    pub fn evaluate(
        &self,
        mut surface: EvaluatedSurface,
        ctx: &SurfaceEvalContext<'_>,
    ) -> EvaluatedSurface {
        for layer in &self.layers {
            if !layer.enabled {
                continue;
            }
            let weight = (layer.opacity * layer.mask.evaluate(ctx)).clamp(0.0, 1.0);
            if weight <= 1e-5 {
                continue;
            }
            if let Some(ref src) = layer.color {
                let c = src.evaluate(ctx);
                surface.base_color = layer.blend_mode.apply(surface.base_color, c, weight);
            }
            if let Some(r) = layer.roughness {
                surface.roughness = surface.roughness + (r - surface.roughness) * weight;
            }
            if let Some(m) = layer.metallic {
                surface.metallic = surface.metallic + (m - surface.metallic) * weight;
            }
            surface.height += layer.height_bump * weight;
        }
        surface
    }
}

/// Deterministic 3D value-FBM hash noise in `[0, 1]` shared by coloring and graph evaluation.
#[must_use]
pub fn hash_fbm3(p: Vec3, seed: u64) -> f32 {
    let mut sum = 0.0_f32;
    let mut amp = 0.5_f32;
    let mut freq = 1.0_f32;
    let mut norm = 0.0_f32;
    for oct in 0..4 {
        sum += value_noise3(p * freq, seed.wrapping_add(oct * 131)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    (sum / norm).clamp(0.0, 1.0)
}

fn hash3(x: i32, y: i32, z: i32, seed: u64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (z as u64).wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ seed.wrapping_mul(0x517C_C1B7_2722_0A95);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    ((h >> 40) as f32) / ((1u32 << 24) as f32)
}

fn value_noise3(p: Vec3, seed: u64) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - f * 2.0);
    let (ix, iy, iz) = (i.x as i32, i.y as i32, i.z as i32);
    let c000 = hash3(ix, iy, iz, seed);
    let c100 = hash3(ix + 1, iy, iz, seed);
    let c010 = hash3(ix, iy + 1, iz, seed);
    let c110 = hash3(ix + 1, iy + 1, iz, seed);
    let c001 = hash3(ix, iy, iz + 1, seed);
    let c101 = hash3(ix + 1, iy, iz + 1, seed);
    let c011 = hash3(ix, iy + 1, iz + 1, seed);
    let c111 = hash3(ix + 1, iy + 1, iz + 1, seed);
    let x00 = c000 + (c100 - c000) * u.x;
    let x10 = c010 + (c110 - c010) * u.x;
    let x01 = c001 + (c101 - c001) * u.x;
    let x11 = c011 + (c111 - c011) * u.x;
    let y0 = x00 + (x10 - x00) * u.y;
    let y1 = x01 + (x11 - x01) * u.y;
    y0 + (y1 - y0) * u.z
}
