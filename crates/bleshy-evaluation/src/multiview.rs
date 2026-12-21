//! Image-space per-view quality metrics for standardized multi-view generation validation.
//!
//! Goes beyond scalar IoU/PSNR/SSIM by measuring silhouette cohesion (2D connected components),
//! framing clipping, fill compactness, robust tonal contrast (p95 - p05), exposure clipping,
//! and Sobel structural edge density on every rendered viewpoint.

use crate::visual::{Bbox2D, extract_silhouette_mask, image_stats};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::Path;

/// Deterministic image-space visual quality measurements for a single camera viewpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewVisualMetrics {
    pub width: u32,
    pub height: u32,
    pub foreground_coverage: f32,
    pub foreground_bbox: Bbox2D,
    pub framing_clipped: bool,
    pub silhouette_components: usize,
    pub largest_component_fraction: f32,
    pub silhouette_fill_ratio: f32,
    pub mean_luma: f32,
    pub tonal_contrast: f32,
    pub overexposed_fraction: f32,
    pub underexposed_fraction: f32,
    pub edge_density: f32,
    pub visual_score: f32,
}

/// Analyze a single rendered viewpoint image (transparent or opaque background).
#[must_use]
pub fn analyze_view_image(img: &RgbaImage) -> ViewVisualMetrics {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return ViewVisualMetrics {
            width: w,
            height: h,
            foreground_coverage: 0.0,
            foreground_bbox: Bbox2D::default(),
            framing_clipped: false,
            silhouette_components: 0,
            largest_component_fraction: 0.0,
            silhouette_fill_ratio: 0.0,
            mean_luma: 0.0,
            tonal_contrast: 0.0,
            overexposed_fraction: 0.0,
            underexposed_fraction: 0.0,
            edge_density: 0.0,
            visual_score: 0.0,
        };
    }

    let mask = extract_silhouette_mask(img, 0.06);
    let stats = image_stats(img, &mask);
    let wu = w as usize;
    let hu = h as usize;

    // 1. Luminance distribution, exposure clipping & border framing clipping on foreground pixels.
    let mut hist = [0usize; 256];
    let mut fg_count = 0usize;
    let mut luma_sum = 0.0_f64;
    let mut overexposed = 0usize;
    let mut underexposed = 0usize;
    let mut framing_clipped = false;
    let mut luma_buf = vec![0.0_f32; wu * hu];

    for y in 0..hu {
        for x in 0..wu {
            let idx = y * wu + x;
            let p = img.get_pixel(x as u32, y as u32);
            let lum = 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
            luma_buf[idx] = lum / 255.0;
            if mask[idx] {
                fg_count += 1;
                luma_sum += f64::from(lum);
                let bin = (lum.round() as usize).min(255);
                hist[bin] += 1;
                if p[0] >= 250 && p[1] >= 250 && p[2] >= 250 {
                    overexposed += 1;
                }
                if lum < 10.0 {
                    underexposed += 1;
                }
                if x == 0 || y == 0 || x + 1 == wu || y + 1 == hu {
                    framing_clipped = true;
                }
            }
        }
    }

    let mean_luma = if fg_count > 0 {
        (luma_sum / fg_count as f64) as f32
    } else {
        0.0
    };
    let (p05, p95) = if fg_count > 0 {
        (
            histogram_percentile(&hist, fg_count, 0.05),
            histogram_percentile(&hist, fg_count, 0.95),
        )
    } else {
        (0.0, 0.0)
    };
    let tonal_contrast = (p95 - p05).max(0.0);
    let overexposed_fraction = if fg_count > 0 {
        overexposed as f32 / fg_count as f32
    } else {
        0.0
    };
    let underexposed_fraction = if fg_count > 0 {
        underexposed as f32 / fg_count as f32
    } else {
        0.0
    };

    // 2. Foreground Sobel structural edge density (captures shading/geometry definition).
    let mut strong_edges = 0usize;
    if fg_count > 0 && wu >= 3 && hu >= 3 {
        for y in 1..(hu - 1) {
            for x in 1..(wu - 1) {
                let idx = y * wu + x;
                if !mask[idx] {
                    continue;
                }
                let gx = -luma_buf[(y - 1) * wu + (x - 1)] + luma_buf[(y - 1) * wu + (x + 1)]
                    - 2.0 * luma_buf[y * wu + (x - 1)]
                    + 2.0 * luma_buf[y * wu + (x + 1)]
                    - luma_buf[(y + 1) * wu + (x - 1)]
                    + luma_buf[(y + 1) * wu + (x + 1)];
                let gy = -luma_buf[(y - 1) * wu + (x - 1)]
                    - 2.0 * luma_buf[(y - 1) * wu + x]
                    - luma_buf[(y - 1) * wu + (x + 1)]
                    + luma_buf[(y + 1) * wu + (x - 1)]
                    + 2.0 * luma_buf[(y + 1) * wu + x]
                    + luma_buf[(y + 1) * wu + (x + 1)];
                if (gx * gx + gy * gy).sqrt() > 0.14 {
                    strong_edges += 1;
                }
            }
        }
    }
    let edge_density = if fg_count > 0 {
        strong_edges as f32 / fg_count as f32
    } else {
        0.0
    };

    // 3. 4-connected silhouette component analysis (ignores <4px AA speckles).
    let (silhouette_components, largest_component_fraction) =
        count_silhouette_components(&mask, wu, hu, fg_count);

    // 4. Silhouette fill compactness within its 2D bounding box.
    let bbox_area = (stats.foreground_bbox.width() * stats.foreground_bbox.height()).max(0.0);
    let silhouette_fill_ratio = if bbox_area > 1e-5 {
        (stats.foreground_coverage / bbox_area).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // 5. Composite per-view visual quality score (0..100).
    let mut score = 100.0_f32;
    if stats.foreground_coverage < 0.025 {
        score -= 70.0;
    } else if stats.foreground_coverage < 0.07 {
        score -= 22.0;
    } else if stats.foreground_coverage > 0.88 {
        score -= 10.0;
    }
    if framing_clipped {
        score -= 12.0;
    }
    if silhouette_components > 1 && largest_component_fraction < 0.985 {
        let extra = (silhouette_components - 1).min(5) as f32;
        score -= (extra * 7.0 + (1.0 - largest_component_fraction) * 25.0).min(28.0);
    }
    if overexposed_fraction > 0.20 {
        score -= ((overexposed_fraction - 0.20) * 60.0).min(22.0);
    }
    if underexposed_fraction > 0.65 && tonal_contrast < 22.0 {
        score -= ((underexposed_fraction - 0.65) * 55.0).min(22.0);
    }
    if fg_count > 0 && tonal_contrast < 14.0 {
        score -= ((14.0 - tonal_contrast) * 0.9).min(14.0);
    }
    if fg_count > 0 && edge_density < 0.015 {
        score -= 6.0;
    }

    ViewVisualMetrics {
        width: w,
        height: h,
        foreground_coverage: stats.foreground_coverage,
        foreground_bbox: stats.foreground_bbox,
        framing_clipped,
        silhouette_components,
        largest_component_fraction,
        silhouette_fill_ratio,
        mean_luma,
        tonal_contrast,
        overexposed_fraction,
        underexposed_fraction,
        edge_density,
        visual_score: score.clamp(0.0, 100.0),
    }
}

/// Paint a crisp 4-pixel top status bar onto a contact-sheet tile (`[R, G, B]`).
pub fn paint_view_status_bar(img: &mut RgbaImage, rgb: [u8; 3]) {
    let w = img.width();
    let bar_h = 4.min(img.height());
    for y in 0..bar_h {
        for x in 0..w {
            img.put_pixel(x, y, Rgba([rgb[0], rgb[1], rgb[2], 255]));
        }
    }
}

/// Save an RGBA image as PNG with structured `BleshyError` reporting.
pub fn save_rgba_png(img: &RgbaImage, path: &Path) -> BleshyResult<()> {
    img.save_with_format(path, ImageFormat::Png).map_err(|e| {
        BleshyError::new(
            ErrorCode::IoError,
            format!("failed saving PNG '{}': {e}", path.display()),
        )
    })
}

fn histogram_percentile(hist: &[usize; 256], total: usize, frac: f32) -> f32 {
    let target = ((total as f32 * frac).ceil() as usize).clamp(1, total);
    let mut acc = 0usize;
    for (bin, &cnt) in hist.iter().enumerate() {
        acc += cnt;
        if acc >= target {
            return bin as f32;
        }
    }
    255.0
}

fn count_silhouette_components(mask: &[bool], w: usize, h: usize, fg_count: usize) -> (usize, f32) {
    if fg_count == 0 {
        return (0, 0.0);
    }
    let min_pixels = 4usize.min(fg_count);
    let mut visited = vec![false; w * h];
    let mut queue = VecDeque::new();
    let mut significant_components = 0usize;
    let mut largest = 0usize;

    for y in 0..h {
        for x in 0..w {
            let start = y * w + x;
            if !mask[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.push_back((x, y));
            let mut size = 0usize;
            while let Some((cx, cy)) = queue.pop_front() {
                size += 1;
                if cx > 0 {
                    let ni = cy * w + (cx - 1);
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        queue.push_back((cx - 1, cy));
                    }
                }
                if cx + 1 < w {
                    let ni = cy * w + (cx + 1);
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        queue.push_back((cx + 1, cy));
                    }
                }
                if cy > 0 {
                    let ni = (cy - 1) * w + cx;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        queue.push_back((cx, cy - 1));
                    }
                }
                if cy + 1 < h {
                    let ni = (cy + 1) * w + cx;
                    if mask[ni] && !visited[ni] {
                        visited[ni] = true;
                        queue.push_back((cx, cy + 1));
                    }
                }
            }
            if size >= min_pixels {
                significant_components += 1;
                largest = largest.max(size);
            }
        }
    }
    if significant_components == 0 && fg_count > 0 {
        significant_components = 1;
        largest = fg_count;
    }
    (significant_components, largest as f32 / fg_count as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_cohesive_vs_fragmented_and_clipped_views() {
        // Cohesive well-lit gradient rectangle centered in frame.
        let mut clean = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 0]));
        for y in 14..50 {
            for x in 14..50 {
                let shade = (70 + (x - 14) * 3 + (y - 14) * 2).min(220) as u8;
                clean.put_pixel(x, y, Rgba([shade, shade.saturating_sub(15), 110, 255]));
            }
        }
        let m_clean = analyze_view_image(&clean);
        assert_eq!(m_clean.silhouette_components, 1);
        assert!(!m_clean.framing_clipped);
        assert!(m_clean.visual_score >= 90.0, "{m_clean:?}");

        // Add a detached floating island in corner -> 2 components, lower score.
        let mut split = clean.clone();
        for y in 4..10 {
            for x in 4..10 {
                split.put_pixel(x, y, Rgba([180, 90, 90, 255]));
            }
        }
        let m_split = analyze_view_image(&split);
        assert_eq!(m_split.silhouette_components, 2);
        assert!(m_split.largest_component_fraction < 0.98);
        assert!(m_split.visual_score < m_clean.visual_score);

        // Blank transparent render scores near 0.
        let blank = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 0]));
        let m_blank = analyze_view_image(&blank);
        assert_eq!(m_blank.silhouette_components, 0);
        assert!(m_blank.visual_score < 35.0);
    }
}
