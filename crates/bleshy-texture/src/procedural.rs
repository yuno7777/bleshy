//! 16 deterministic, seamless-tileable procedural texture primitives (Section 50)
//! parallelized with `rayon` and bounded by `ResourceBudgets`.

use crate::texture::{Texture, linear_to_srgb_u8_lut};
use bleshy_core::{BleshyResult, ResourceBudgets, TextureRole};
use bleshy_material::ColorRamp;
use bleshy_math::{LinearColor, Vec2};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// 16 canonical unit-circle gradient directions eliminating per-corner `sin`/`cos` calls in noise.
const GRAD16: [(f32, f32); 16] = [
    (1.0, 0.0),
    (0.923_879_5, 0.382_683_43),
    (0.707_106_77, 0.707_106_77),
    (0.382_683_43, 0.923_879_5),
    (0.0, 1.0),
    (-0.382_683_43, 0.923_879_5),
    (-0.707_106_77, 0.707_106_77),
    (-0.923_879_5, 0.382_683_43),
    (-1.0, 0.0),
    (-0.923_879_5, -0.382_683_43),
    (-0.707_106_77, -0.707_106_77),
    (-0.382_683_43, -0.923_879_5),
    (0.0, -1.0),
    (0.382_683_43, -0.923_879_5),
    (0.707_106_77, -0.707_106_77),
    (0.923_879_5, -0.382_683_43),
];

/// All 16 Section 50 deterministic procedural texture generators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProceduralTextureKind {
    WhiteNoise,
    ValueNoise,
    GradientNoise,
    FractalNoise,
    Voronoi,
    Turbulence,
    Checker,
    Stripes,
    Brick,
    Tile,
    Gradient,
    Marble,
    WoodGrain,
    FabricWeave,
    SurfaceScratches,
    Speckled,
}

/// Parameters controlling procedural texture synthesis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralTextureSpec {
    pub name: String,
    pub kind: ProceduralTextureKind,
    pub role: TextureRole,
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    pub scale: f32,
    pub octaves: u32,
    pub domain_warp: f32,
    pub ramp: Option<ColorRamp>,
}

impl Default for ProceduralTextureSpec {
    fn default() -> Self {
        Self {
            name: "procedural".into(),
            kind: ProceduralTextureKind::FractalNoise,
            role: TextureRole::BaseColor,
            width: 512,
            height: 512,
            seed: 42,
            scale: 8.0,
            octaves: 5,
            domain_warp: 0.0,
            ramp: None,
        }
    }
}

/// Generate a deterministic procedural `Texture` respecting `budgets`.
pub fn generate_procedural_texture(
    spec: &ProceduralTextureSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<Texture> {
    budgets.check_texture_dimensions(spec.width, spec.height, 4)?;
    let w = spec.width as usize;
    let h = spec.height as usize;
    let is_srgb = spec.role.expected_color_space() == bleshy_core::ColorSpace::Srgb;
    let scale = spec.scale.max(1.0).round(); // Integer period keeps noise seamless when tiled!
    let octaves = spec.octaves.clamp(1, 8);
    // Leave at least two texels per fibre, including on small preview maps.
    let fibre_repeats = (spec.width / 8).clamp(1, 64) as f32;

    let mut data = vec![0u8; w * h * 4];
    data.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let mut uv = Vec2::new(u, v);
            if spec.domain_warp > 1e-4 {
                let wx = tile_fbm(uv, scale, 3, spec.seed.wrapping_add(17)) - 0.5;
                let wy = tile_fbm(uv, scale, 3, spec.seed.wrapping_add(53)) - 0.5;
                uv = Vec2::new(
                    (uv.x + wx * spec.domain_warp).rem_euclid(1.0),
                    (uv.y + wy * spec.domain_warp).rem_euclid(1.0),
                );
            }
            let val = eval_scalar(spec.kind, uv, scale, octaves, spec.seed, fibre_repeats)
                .clamp(0.0, 1.0);
            let col = if let Some(ref ramp) = spec.ramp {
                ramp.sample(val)
            } else {
                LinearColor::rgb(val, val, val)
            };
            let px = if is_srgb {
                [
                    linear_to_srgb_u8_lut(col.r),
                    linear_to_srgb_u8_lut(col.g),
                    linear_to_srgb_u8_lut(col.b),
                    (col.a.clamp(0.0, 1.0) * 255.0).round() as u8,
                ]
            } else {
                [
                    (col.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                    (col.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                    (col.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                    (col.a.clamp(0.0, 1.0) * 255.0).round() as u8,
                ]
            };
            let off = x * 4;
            row[off..off + 4].copy_from_slice(&px);
        }
    });

    Texture::new_rgba8(
        &spec.name,
        spec.role,
        spec.width,
        spec.height,
        data,
        budgets,
    )
}

fn eval_scalar(
    kind: ProceduralTextureKind,
    uv: Vec2,
    scale: f32,
    octaves: u32,
    seed: u64,
    fibre_repeats: f32,
) -> f32 {
    match kind {
        ProceduralTextureKind::WhiteNoise => {
            hash2((uv.x * 4096.0) as i32, (uv.y * 4096.0) as i32, seed)
        }
        ProceduralTextureKind::ValueNoise => tile_value_noise(uv, scale as i32, seed),
        ProceduralTextureKind::GradientNoise => tile_gradient_noise(uv, scale as i32, seed),
        ProceduralTextureKind::FractalNoise => tile_fbm(uv, scale, octaves, seed),
        ProceduralTextureKind::Voronoi => tile_voronoi(uv, scale as i32, seed),
        ProceduralTextureKind::Turbulence => tile_turbulence(uv, scale, octaves, seed),
        ProceduralTextureKind::Checker => {
            let ix = (uv.x * scale).floor() as i32;
            let iy = (uv.y * scale).floor() as i32;
            if (ix + iy).rem_euclid(2) == 0 {
                0.9
            } else {
                0.1
            }
        }
        ProceduralTextureKind::Stripes => {
            let s = (uv.x * scale * TAU).sin() * 0.5 + 0.5;
            s.powf(0.6)
        }
        ProceduralTextureKind::Brick => {
            let rows = scale.max(2.0);
            let cols = (scale * 0.5).max(1.0);
            let y_id = (uv.y * rows).floor() as i32;
            let stagger = if y_id.rem_euclid(2) == 0 { 0.0 } else { 0.5 };
            let fx = (uv.x * cols + stagger).fract();
            let fy = (uv.y * rows).fract();
            let mortar = 0.06;
            if fx < mortar || fx > 1.0 - mortar || fy < mortar * 1.4 || fy > 1.0 - mortar * 1.4 {
                0.15
            } else {
                let jitter = hash2((uv.x * cols + stagger).floor() as i32, y_id, seed) * 0.25;
                (0.65 + jitter).min(1.0)
            }
        }
        ProceduralTextureKind::Tile => {
            let fx = (uv.x * scale).fract();
            let fy = (uv.y * scale).fract();
            let edge = fx.min(1.0 - fx).min(fy.min(1.0 - fy));
            if edge < 0.04 {
                0.12
            } else if edge < 0.09 {
                0.55 + (edge - 0.04) * 8.0
            } else {
                0.85 + (tile_value_noise(uv, (scale * 2.0) as i32, seed) - 0.5) * 0.1
            }
        }
        ProceduralTextureKind::Gradient => uv.y,
        ProceduralTextureKind::Marble => {
            let turb = tile_turbulence(uv, scale, octaves, seed);
            let vein = ((uv.x * scale * 0.5 + turb * 3.2) * TAU).sin() * 0.5 + 0.5;
            vein.powf(0.55)
        }
        ProceduralTextureKind::WoodGrain => {
            // Growth bands and finer longitudinal fibres follow the same cut.
            // Vary spacing across the board and let it drift slowly along it.
            let bend = tile_gradient_noise(uv, 2, seed) - 0.5;
            let variation = tile_value_noise(uv, 5, seed.wrapping_add(9)) - 0.5;
            let cut = uv.x + bend * 0.14 + variation * 0.034;
            let band = (cut * scale * TAU).sin() * 0.5 + 0.5;
            // Integer periods keep both axes seamless under repeat sampling.
            let fibre = tile_value_noise(
                Vec2::new((cut * fibre_repeats).rem_euclid(1.0), uv.y),
                4,
                seed.wrapping_add(31),
            );
            let latewood = (cut * (scale * 4.).min(fibre_repeats) * TAU).cos() * 0.5 + 0.5;
            0.39 + 0.25 * band + 0.38 * fibre - 0.30 * latewood.powi(4) + 0.12 * variation
        }
        ProceduralTextureKind::FabricWeave => {
            let threads = (scale * 4.0).max(8.0);
            let ix = (uv.x * threads).floor() as i32;
            let iy = (uv.y * threads).floor() as i32;
            let fx = (uv.x * threads).fract();
            let fy = (uv.y * threads).fract();
            let warp_on_top = (ix + iy).rem_euclid(2) == 0;
            let profile = if warp_on_top {
                (fx * PI).sin() * (0.65 + 0.35 * (fy * PI).sin())
            } else {
                (fy * PI).sin() * (0.65 + 0.35 * (fx * PI).sin())
            };
            let fuzz = tile_value_noise(uv, threads as i32, seed) * 0.12;
            (profile * 0.85 + fuzz).clamp(0.0, 1.0)
        }
        ProceduralTextureKind::SurfaceScratches => {
            // Anisotropic brushed micro-scratches layered across 2 subtle angles
            let s1 = tile_value_noise(
                Vec2::new((uv.x * 2.0).fract(), uv.y),
                (scale * 8.0) as i32,
                seed,
            );
            let s2 = tile_value_noise(
                Vec2::new((uv.x * 1.0 + uv.y * 0.1).rem_euclid(1.0), uv.y),
                (scale * 16.0) as i32,
                seed + 31,
            );
            let ridge = ((s1 - 0.5).abs() * 2.0).powf(0.5);
            (0.5 + (ridge - 0.5) * 0.65 + (s2 - 0.5) * 0.35).clamp(0.0, 1.0)
        }
        ProceduralTextureKind::Speckled => {
            let v1 = tile_voronoi(uv, (scale * 2.0) as i32, seed);
            let v2 = tile_value_noise(uv, (scale * 6.0) as i32, seed + 7);
            let dots = if v1 < 0.22 { 0.2 } else { 0.78 };
            (dots * 0.7 + v2 * 0.3).clamp(0.0, 1.0)
        }
    }
}

#[inline]
fn hash2_u64(x: i32, y: i32, seed: u64) -> u64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ seed.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

#[inline]
fn hash2(x: i32, y: i32, seed: u64) -> f32 {
    ((hash2_u64(x, y, seed) >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
}

#[inline]
fn tile_value_noise(uv: Vec2, period: i32, seed: u64) -> f32 {
    let p = period.max(1);
    let x = uv.x * p as f32;
    let y = uv.y * p as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let x0 = ix.rem_euclid(p);
    let y0 = iy.rem_euclid(p);
    let x1 = if x0 + 1 == p { 0 } else { x0 + 1 };
    let y1 = if y0 + 1 == p { 0 } else { y0 + 1 };
    let a = hash2(x0, y0, seed);
    let b = hash2(x1, y0, seed);
    let c = hash2(x0, y1, seed);
    let d = hash2(x1, y1, seed);
    (a + (b - a) * ux) * (1.0 - uy) + (c + (d - c) * ux) * uy
}

#[inline]
fn tile_gradient_noise(uv: Vec2, period: i32, seed: u64) -> f32 {
    let p = period.max(1);
    let x = uv.x * p as f32;
    let y = uv.y * p as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let uy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    let x0 = ix.rem_euclid(p);
    let y0 = iy.rem_euclid(p);
    let x1 = if x0 + 1 == p { 0 } else { x0 + 1 };
    let y1 = if y0 + 1 == p { 0 } else { y0 + 1 };
    #[inline]
    fn grad(gx: i32, gy: i32, dx: f32, dy: f32, seed: u64) -> f32 {
        let (cx, cy) = GRAD16[(hash2_u64(gx, gy, seed) >> 60) as usize];
        cx * dx + cy * dy
    }
    let n00 = grad(x0, y0, fx, fy, seed);
    let n10 = grad(x1, y0, fx - 1.0, fy, seed);
    let n01 = grad(x0, y1, fx, fy - 1.0, seed);
    let n11 = grad(x1, y1, fx - 1.0, fy - 1.0, seed);
    let nx0 = n00 + (n10 - n00) * ux;
    let nx1 = n01 + (n11 - n01) * ux;
    ((nx0 + (nx1 - nx0) * uy) * 0.7 + 0.5).clamp(0.0, 1.0)
}

fn tile_fbm(uv: Vec2, scale: f32, octaves: u32, seed: u64) -> f32 {
    let mut sum = 0.0_f32;
    let mut amp = 0.5_f32;
    let mut norm = 0.0_f32;
    let mut period = scale.max(1.0) as i32;
    for oct in 0..octaves {
        sum += tile_gradient_noise(uv, period, seed.wrapping_add(oct as u64 * 97)) * amp;
        norm += amp;
        amp *= 0.5;
        period = (period * 2).min(2048);
    }
    (sum / norm).clamp(0.0, 1.0)
}

fn tile_turbulence(uv: Vec2, scale: f32, octaves: u32, seed: u64) -> f32 {
    let mut sum = 0.0_f32;
    let mut amp = 0.5_f32;
    let mut norm = 0.0_f32;
    let mut period = scale.max(1.0) as i32;
    for oct in 0..octaves {
        let n =
            (tile_gradient_noise(uv, period, seed.wrapping_add(oct as u64 * 71)) * 2.0 - 1.0).abs();
        sum += n * amp;
        norm += amp;
        amp *= 0.5;
        period = (period * 2).min(2048);
    }
    (sum / norm).clamp(0.0, 1.0)
}

fn tile_voronoi(uv: Vec2, period: i32, seed: u64) -> f32 {
    let p = period.max(1);
    let x = uv.x * p as f32;
    let y = uv.y * p as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let mut min_d = 9.0_f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = ix + dx;
            let cy = iy + dy;
            let wx = cx.rem_euclid(p);
            let wy = cy.rem_euclid(p);
            let px = cx as f32 + hash2(wx, wy, seed);
            let py = cy as f32 + hash2(wx, wy, seed.wrapping_add(199));
            let d = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            min_d = min_d.min(d);
        }
    }
    min_d.clamp(0.0, 1.0)
}
