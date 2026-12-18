//! Radiometric & perceptual colour space conversions: IEC 61966-2-1 sRGB <-> Linear RGB,
//! Rec. 709 luminance, HSV, CIE XYZ, CIE L*a*b* (D65), and CIEDE2000 colour difference.

use bleshy_core::{BleshyError, BleshyResult};
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// Linear RGBA colour (`[0, 1]` for albedo; unbounded HDR for emissive/lighting).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Pod, Zeroable)]
pub struct LinearColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for LinearColor {
    fn default() -> Self {
        Self::WHITE
    }
}

impl LinearColor {
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);
    pub const MID_GRAY: Self = Self::rgb(0.18, 0.18, 0.18);

    #[inline]
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    #[must_use]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    #[inline]
    #[must_use]
    pub fn from_srgb_f32(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: srgb_to_linear(r),
            g: srgb_to_linear(g),
            b: srgb_to_linear(b),
            a,
        }
    }

    #[inline]
    #[must_use]
    pub fn from_srgb_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::from_srgb_f32(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }

    /// Parse `#RRGGBB` or `#RRGGBBAA` sRGB hex string into linear color.
    pub fn from_hex(hex: &str) -> BleshyResult<Self> {
        let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        if !s.is_ascii() {
            return Err(BleshyError::invalid_param(
                "hex",
                "expected ASCII hexadecimal digits",
            ));
        }
        let bytes = match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                let g = u8::from_str_radix(&s[2..4], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                let b = u8::from_str_radix(&s[4..6], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                [r, g, b, 255]
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                let g = u8::from_str_radix(&s[2..4], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                let b = u8::from_str_radix(&s[4..6], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                let a = u8::from_str_radix(&s[6..8], 16).map_err(|_| {
                    BleshyError::invalid_param("hex", format!("invalid hex '{hex}'"))
                })?;
                [r, g, b, a]
            }
            _ => {
                return Err(BleshyError::invalid_param(
                    "hex",
                    format!("expected #RRGGBB or #RRGGBBAA, got '{hex}'"),
                ));
            }
        };
        Ok(Self::from_srgb_u8(bytes[0], bytes[1], bytes[2], bytes[3]))
    }

    #[inline]
    #[must_use]
    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    #[inline]
    #[must_use]
    pub fn to_srgb_u8(self) -> SrgbColor {
        SrgbColor {
            r: (linear_to_srgb(self.r).clamp(0.0, 1.0) * 255.0).round() as u8,
            g: (linear_to_srgb(self.g).clamp(0.0, 1.0) * 255.0).round() as u8,
            b: (linear_to_srgb(self.b).clamp(0.0, 1.0) * 255.0).round() as u8,
            a: (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }

    #[inline]
    #[must_use]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    #[inline]
    #[must_use]
    pub fn luminance(self) -> f32 {
        luminance(self.r, self.g, self.b)
    }

    #[inline]
    #[must_use]
    pub fn to_lab(self) -> LabColor {
        linear_rgb_to_lab(self.r, self.g, self.b)
    }
}

/// 8-bit sRGB RGBA display colour.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Pod, Zeroable)]
pub struct SrgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl SrgbColor {
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    #[must_use]
    pub fn to_linear(self) -> LinearColor {
        LinearColor::from_srgb_u8(self.r, self.g, self.b, self.a)
    }
}

/// CIE L*a*b* (D65 illuminant) perceptual colour.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LabColor {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

/// Exact IEC 61966-2-1 sRGB transfer function to linear light.
#[inline]
#[must_use]
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Exact IEC 61966-2-1 linear light to sRGB display encoding.
#[inline]
#[must_use]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Rec. 709 relative luminance for linear RGB.
#[inline]
#[must_use]
pub fn luminance(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Convert linear sRGB `[0,1]` to CIE L*a*b* (D65 reference white).
#[must_use]
pub fn linear_rgb_to_lab(r: f32, g: f32, b: f32) -> LabColor {
    let r = r.max(0.0) as f64;
    let g = g.max(0.0) as f64;
    let b = b.max(0.0) as f64;
    // Linear sRGB -> CIE XYZ (D65)
    let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;

    // D65 reference white
    let xn = 0.95047;
    let yn = 1.00000;
    let zn = 1.08883;

    let f = |t: f64| -> f64 {
        const DELTA: f64 = 6.0 / 29.0;
        const DELTA3: f64 = DELTA * DELTA * DELTA;
        if t > DELTA3 {
            t.cbrt()
        } else {
            t / (3.0 * DELTA * DELTA) + 4.0 / 29.0
        }
    };
    let fx = f(x / xn);
    let fy = f(y / yn);
    let fz = f(z / zn);

    LabColor {
        l: (116.0 * fy - 16.0) as f32,
        a: (500.0 * (fx - fy)) as f32,
        b: (200.0 * (fy - fz)) as f32,
    }
}

/// Full CIEDE2000 perceptual colour difference (`Delta-E 2000`).
/// Values < 1.0 are imperceptible; 1-2 barely perceptible; > 5 clearly distinct.
#[must_use]
pub fn delta_e_2000(c1: LabColor, c2: LabColor) -> f32 {
    let (l1, a1, b1) = (c1.l as f64, c1.a as f64, c1.b as f64);
    let (l2, a2, b2) = (c2.l as f64, c2.a as f64, c2.b as f64);

    let c1_star = (a1 * a1 + b1 * b1).sqrt();
    let c2_star = (a2 * a2 + b2 * b2).sqrt();
    let c_bar = 0.5 * (c1_star + c2_star);
    let c_bar7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0_f64.powi(7))).sqrt());

    let a1_p = (1.0 + g) * a1;
    let a2_p = (1.0 + g) * a2;
    let c1_p = (a1_p * a1_p + b1 * b1).sqrt();
    let c2_p = (a2_p * a2_p + b2 * b2).sqrt();

    let hue = |bp: f64, ap: f64| -> f64 {
        if bp.abs() < 1e-12 && ap.abs() < 1e-12 {
            0.0
        } else {
            let mut h = bp.atan2(ap).to_degrees();
            if h < 0.0 {
                h += 360.0;
            }
            h
        }
    };
    let h1_p = hue(b1, a1_p);
    let h2_p = hue(b2, a2_p);

    let dl_p = l2 - l1;
    let dc_p = c2_p - c1_p;

    let dh_p = if c1_p * c2_p == 0.0 {
        0.0
    } else if (h2_p - h1_p).abs() <= 180.0 {
        h2_p - h1_p
    } else if h2_p - h1_p > 180.0 {
        h2_p - h1_p - 360.0
    } else {
        h2_p - h1_p + 360.0
    };
    let d_big_h_p = 2.0 * (c1_p * c2_p).sqrt() * (dh_p * 0.5).to_radians().sin();

    let l_bar_p = 0.5 * (l1 + l2);
    let c_bar_p = 0.5 * (c1_p + c2_p);
    let h_bar_p = if c1_p * c2_p == 0.0 {
        h1_p + h2_p
    } else if (h1_p - h2_p).abs() <= 180.0 {
        0.5 * (h1_p + h2_p)
    } else if h1_p + h2_p < 360.0 {
        0.5 * (h1_p + h2_p + 360.0)
    } else {
        0.5 * (h1_p + h2_p - 360.0)
    };

    let t = 1.0 - 0.17 * (h_bar_p - 30.0).to_radians().cos()
        + 0.24 * (2.0 * h_bar_p).to_radians().cos()
        + 0.32 * (3.0 * h_bar_p + 6.0).to_radians().cos()
        - 0.20 * (4.0 * h_bar_p - 63.0).to_radians().cos();

    let d_theta = 30.0 * (-(((h_bar_p - 275.0) / 25.0).powi(2))).exp();
    let c_bar_p7 = c_bar_p.powi(7);
    let r_c = 2.0 * (c_bar_p7 / (c_bar_p7 + 25.0_f64.powi(7))).sqrt();
    let l50_sq = (l_bar_p - 50.0).powi(2);
    let s_l = 1.0 + (0.015 * l50_sq) / (20.0 + l50_sq).sqrt();
    let s_c = 1.0 + 0.045 * c_bar_p;
    let s_h = 1.0 + 0.015 * c_bar_p * t;
    let r_t = -(2.0 * d_theta).to_radians().sin() * r_c;

    let term_l = dl_p / s_l;
    let term_c = dc_p / s_c;
    let term_h = d_big_h_p / s_h;
    (term_l * term_l + term_c * term_c + term_h * term_h + r_t * term_c * term_h)
        .max(0.0)
        .sqrt() as f32
}

/// Convert RGB `[0,1]` to HSV `(h_deg [0,360), s [0,1], v [0,1])`.
#[must_use]
pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta < 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() < 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let s = if max < 1e-6 { 0.0 } else { delta / max };
    (h, s, max)
}

/// Convert HSV `(h_deg, s, v)` to RGB `[0,1]`.
#[must_use]
pub fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = h_deg.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (r1 + m, g1 + m, b1 + m)
}
