//! Color-space-tagged Texture storage, bilinear sampling, linear-correct mipmaps,
//! safe image decoding (with memory & dimension limits), PNG/HDR I/O, and Sobel height-to-normal.

use bleshy_core::{
    BleshyError, BleshyResult, ColorSpace, ErrorCode, ResourceBudgets, RevisionId, TextureId,
    TextureRole,
};
use bleshy_math::{LinearColor, Vec2, Vec3, linear_to_srgb, srgb_to_linear};
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Texture pixel storage format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFormat {
    Rgba8Srgb,
    Rgba8Unorm,
    R8Unorm,
}

impl TextureFormat {
    #[must_use]
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgba8Srgb | Self::Rgba8Unorm => 4,
            Self::R8Unorm => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFilter {
    Nearest,
    #[default]
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureWrap {
    #[default]
    Repeat,
    ClampToEdge,
    MirroredRepeat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MipLevel {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// CPU-resident texture with explicit semantic role, color space, mipmaps, and memory accounting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub id: TextureId,
    pub name: String,
    pub role: TextureRole,
    pub color_space: ColorSpace,
    pub format: TextureFormat,
    pub width: u32,
    pub height: u32,
    /// Base level RGBA8 pixels (4 bytes/pixel regardless of semantic format for uniform GPU upload).
    pub data: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mipmaps: Vec<MipLevel>,
    pub filter: TextureFilter,
    pub wrap: TextureWrap,
    pub revision: RevisionId,
}

impl Texture {
    /// Create a validated RGBA8 texture respecting `budgets`.
    pub fn new_rgba8(
        name: impl Into<String>,
        role: TextureRole,
        width: u32,
        height: u32,
        data: Vec<u8>,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<Self> {
        let expected = budgets.check_texture_dimensions(width, height, 4)?;
        if data.len() != expected {
            return Err(BleshyError::invalid_param(
                "data",
                format!(
                    "expected {expected} bytes for {width}x{height} RGBA8, got {}",
                    data.len()
                ),
            ));
        }
        let color_space = role.expected_color_space();
        let format = match color_space {
            ColorSpace::Srgb => TextureFormat::Rgba8Srgb,
            ColorSpace::Linear => TextureFormat::Rgba8Unorm,
        };
        Ok(Self {
            id: TextureId::new(),
            name: name.into(),
            role,
            color_space,
            format,
            width,
            height,
            data,
            mipmaps: Vec::new(),
            filter: TextureFilter::Linear,
            wrap: TextureWrap::Repeat,
            revision: RevisionId::ZERO,
        })
    }

    /// Create a 1x1 solid color texture (useful as default fallback bindings).
    #[must_use]
    pub fn solid_1x1(name: impl Into<String>, role: TextureRole, rgba: [u8; 4]) -> Self {
        let color_space = role.expected_color_space();
        Self {
            id: TextureId::new(),
            name: name.into(),
            role,
            color_space,
            format: match color_space {
                ColorSpace::Srgb => TextureFormat::Rgba8Srgb,
                ColorSpace::Linear => TextureFormat::Rgba8Unorm,
            },
            width: 1,
            height: 1,
            data: rgba.to_vec(),
            mipmaps: Vec::new(),
            filter: TextureFilter::Linear,
            wrap: TextureWrap::Repeat,
            revision: RevisionId::ZERO,
        }
    }

    /// Total CPU memory consumed including mipmap chain.
    #[must_use]
    pub fn memory_bytes(&self) -> usize {
        self.data.len() + self.mipmaps.iter().map(|m| m.data.len()).sum::<usize>()
    }

    /// Safely load a PNG/JPEG image from disk with explicit dimension & allocation limits.
    pub fn load_file(
        path: &Path,
        role: TextureRole,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<Self> {
        let meta = std::fs::metadata(path)?;
        budgets.check_file_size(meta.len() as usize)?;
        let mut reader = ImageReader::open(path)?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(budgets.max_texture_dimension);
        limits.max_image_height = Some(budgets.max_texture_dimension);
        limits.max_alloc = Some(budgets.max_texture_bytes as u64);
        reader.limits(limits);
        let img = reader.decode().map_err(|e| {
            BleshyError::new(ErrorCode::IoError, format!("image decode failed: {e}"))
        })?;
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("texture")
            .to_string();
        Self::new_rgba8(name, role, w, h, rgba.into_raw(), budgets)
    }

    /// Save base RGBA8 texture to PNG.
    pub fn save_png(&self, path: &Path) -> BleshyResult<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let img =
            RgbaImage::from_raw(self.width, self.height, self.data.clone()).ok_or_else(|| {
                BleshyError::new(
                    ErrorCode::InternalError,
                    "invalid texture buffer dimensions",
                )
            })?;
        img.save_with_format(path, ImageFormat::Png)
            .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("PNG encode failed: {e}")))
    }

    /// Generate full box-filtered mipmap chain (decoding sRGB to linear before averaging for color maps).
    pub fn generate_mipmaps(&mut self) {
        self.mipmaps.clear();
        let mut prev_w = self.width;
        let mut prev_h = self.height;
        let mut prev = self.data.clone();
        let is_srgb = self.color_space == ColorSpace::Srgb;

        while prev_w > 1 || prev_h > 1 {
            let nw = (prev_w / 2).max(1);
            let nh = (prev_h / 2).max(1);
            let mut next = vec![0u8; (nw * nh * 4) as usize];

            for y in 0..nh {
                for x in 0..nw {
                    let sx = (x * 2).min(prev_w - 1);
                    let sy = (y * 2).min(prev_h - 1);
                    let sx1 = (sx + 1).min(prev_w - 1);
                    let sy1 = (sy + 1).min(prev_h - 1);
                    let coords = [(sx, sy), (sx1, sy), (sx, sy1), (sx1, sy1)];
                    let mut acc = [0.0_f32; 4];
                    for (cx, cy) in coords {
                        let off = ((cy * prev_w + cx) * 4) as usize;
                        for c in 0..3 {
                            let v = prev[off + c] as f32 / 255.0;
                            acc[c] += if is_srgb { srgb_to_linear(v) } else { v };
                        }
                        acc[3] += prev[off + 3] as f32 / 255.0;
                    }
                    let dst = ((y * nw + x) * 4) as usize;
                    for c in 0..3 {
                        let avg = acc[c] * 0.25;
                        let out = if is_srgb { linear_to_srgb(avg) } else { avg };
                        next[dst + c] = (out.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    next[dst + 3] = ((acc[3] * 0.25).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }

            self.mipmaps.push(MipLevel {
                width: nw,
                height: nh,
                data: next.clone(),
            });
            prev_w = nw;
            prev_h = nh;
            prev = next;
        }
        self.revision = self.revision.next();
    }

    /// Sample texture in linear RGBA space using configured wrap and filter modes.
    #[must_use]
    pub fn sample(&self, uv: Vec2) -> LinearColor {
        let wrap_coord = |v: f32| -> f32 {
            match self.wrap {
                TextureWrap::Repeat => v.rem_euclid(1.0),
                TextureWrap::ClampToEdge => v.clamp(0.0, 1.0),
                TextureWrap::MirroredRepeat => {
                    let t = v.rem_euclid(2.0);
                    if t <= 1.0 { t } else { 2.0 - t }
                }
            }
        };
        let u = wrap_coord(uv.x);
        let v = wrap_coord(uv.y);
        let fx = u * (self.width.saturating_sub(1)) as f32;
        let fy = v * (self.height.saturating_sub(1)) as f32;
        let x0 = (fx.floor() as u32).min(self.width - 1);
        let y0 = (fy.floor() as u32).min(self.height - 1);

        if self.filter == TextureFilter::Nearest {
            return self.fetch_linear(x0, y0);
        }
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let c00 = self.fetch_linear(x0, y0);
        let c10 = self.fetch_linear(x1, y0);
        let c01 = self.fetch_linear(x0, y1);
        let c11 = self.fetch_linear(x1, y1);
        c00.lerp(c10, tx).lerp(c01.lerp(c11, tx), ty)
    }

    #[inline]
    fn fetch_linear(&self, x: u32, y: u32) -> LinearColor {
        let off = ((y * self.width + x) * 4) as usize;
        let r = self.data[off] as f32 / 255.0;
        let g = self.data[off + 1] as f32 / 255.0;
        let b = self.data[off + 2] as f32 / 255.0;
        let a = self.data[off + 3] as f32 / 255.0;
        if self.color_space == ColorSpace::Srgb {
            LinearColor::from_srgb_f32(r, g, b, a)
        } else {
            LinearColor::new(r, g, b, a)
        }
    }
}

/// Convert a grayscale height texture into a tangent-space OpenGL/glTF (+Y up) normal map via Sobel filter.
pub fn height_to_normal_texture(
    height_tex: &Texture,
    strength: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<Texture> {
    let w = height_tex.width;
    let h = height_tex.height;
    let mut out = vec![0u8; (w * h * 4) as usize];

    let sample_h = |x: i32, y: i32| -> f32 {
        let wx = x.rem_euclid(w as i32) as u32;
        let wy = y.rem_euclid(h as i32) as u32;
        height_tex.data[((wy * w + wx) * 4) as usize] as f32 / 255.0
    };

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let tl = sample_h(x - 1, y - 1);
            let t = sample_h(x, y - 1);
            let tr = sample_h(x + 1, y - 1);
            let l = sample_h(x - 1, y);
            let r = sample_h(x + 1, y);
            let bl = sample_h(x - 1, y + 1);
            let b = sample_h(x, y + 1);
            let br = sample_h(x + 1, y + 1);

            let dx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
            let dy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
            // OpenGL/glTF +Y up normal convention (with top-left UV origin, downward +Y height increase tilts normal -Y).
            let n = Vec3::new(-dx * strength, dy * strength, 1.0).normalize();
            let dst = ((y as u32 * w + x as u32) * 4) as usize;
            out[dst] = ((n.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            out[dst + 1] = ((n.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            out[dst + 2] = ((n.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            out[dst + 3] = 255;
        }
    }

    Texture::new_rgba8(
        format!("{}_normal", height_tex.name),
        TextureRole::Normal,
        w,
        h,
        out,
        budgets,
    )
}
