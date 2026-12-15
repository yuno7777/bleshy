//! Deterministic image comparison, silhouette extraction, bounding-box alignment,
//! IoU, RMSE, PSNR, SSIM, region cropping, and difference heatmap generation (Section 41).

use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use image::{ImageFormat, ImageReader, Limits, Rgba, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// 2D normalized bounding box `[0, 1]^2` of a silhouette mask.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Bbox2D {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Bbox2D {
    #[must_use]
    pub fn width(&self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }
    #[must_use]
    pub fn height(&self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }
    #[must_use]
    pub fn center(&self) -> [f32; 2] {
        [
            0.5 * (self.min_x + self.max_x),
            0.5 * (self.min_y + self.max_y),
        ]
    }
}

/// Summary colour statistics for an RGBA image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageStats {
    pub width: u32,
    pub height: u32,
    pub mean_rgb: [f32; 3],
    pub std_rgb: [f32; 3],
    pub foreground_coverage: f32,
    pub foreground_bbox: Bbox2D,
}

/// Full deterministic comparison between a rendered image and a reference image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualCompareReport {
    pub width: u32,
    pub height: u32,
    pub rmse: f32,
    pub psnr_db: f32,
    pub ssim: f32,
    pub silhouette_iou: f32,
    pub bbox_center_delta: [f32; 2],
    pub bbox_scale_ratio: [f32; 2],
    pub rendered_stats: ImageStats,
    pub reference_stats: ImageStats,
    pub caveats: Vec<String>,
}

/// Configurable thresholds for golden-image visual regression checks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VisualRegressionThresholds {
    pub max_rmse: f32,
    pub min_ssim: f32,
    pub min_silhouette_iou: f32,
}

impl Default for VisualRegressionThresholds {
    fn default() -> Self {
        Self {
            max_rmse: 0.03,
            min_ssim: 0.96,
            min_silhouette_iou: 0.95,
        }
    }
}

/// Load an RGBA8 image safely enforcing `ResourceBudgets`.
pub fn load_rgba_image(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<RgbaImage> {
    let meta = std::fs::metadata(path)?;
    budgets.check_file_size(meta.len() as usize)?;
    let mut reader = ImageReader::open(path)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(budgets.max_texture_dimension);
    limits.max_image_height = Some(budgets.max_texture_dimension);
    limits.max_alloc = Some(budgets.max_texture_bytes as u64);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("decode failed: {e}")))?;
    Ok(img.to_rgba8())
}

#[must_use]
pub fn resize_image(img: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    imageops::resize(
        img,
        width.max(1),
        height.max(1),
        imageops::FilterType::Triangle,
    )
}

#[must_use]
pub fn crop_image(img: &RgbaImage, x: u32, y: u32, width: u32, height: u32) -> RgbaImage {
    let cx = x.min(img.width().saturating_sub(1));
    let cy = y.min(img.height().saturating_sub(1));
    let cw = width.min(img.width() - cx).max(1);
    let ch = height.min(img.height() - cy).max(1);
    imageops::crop_imm(img, cx, cy, cw, ch).to_image()
}

/// Extract binary foreground silhouette mask (`true` = foreground) using alpha threshold
/// or distance from corner background colour when opaque.
#[must_use]
pub fn extract_silhouette_mask(img: &RgbaImage, bg_tolerance: f32) -> Vec<bool> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let has_alpha_cutout = img.pixels().any(|p| p[3] < 245);
    if has_alpha_cutout {
        return img.pixels().map(|p| p[3] > 20).collect();
    }
    // Estimate background color from image corners when alpha is opaque.
    let corners = [
        img.get_pixel(0, 0),
        img.get_pixel(w - 1, 0),
        img.get_pixel(0, h - 1),
        img.get_pixel(w - 1, h - 1),
    ];
    let bg = [
        corners.iter().map(|c| c[0] as f32).sum::<f32>() / (4.0 * 255.0),
        corners.iter().map(|c| c[1] as f32).sum::<f32>() / (4.0 * 255.0),
        corners.iter().map(|c| c[2] as f32).sum::<f32>() / (4.0 * 255.0),
    ];
    let tol_sq = bg_tolerance.max(0.02).powi(2);
    img.pixels()
        .map(|p| {
            let dr = p[0] as f32 / 255.0 - bg[0];
            let dg = p[1] as f32 / 255.0 - bg[1];
            let db = p[2] as f32 / 255.0 - bg[2];
            dr * dr + dg * dg + db * db > tol_sq
        })
        .collect()
}

/// Compute Intersection-over-Union of two equal-length binary masks.
#[must_use]
pub fn compute_mask_iou(a: &[bool], b: &[bool]) -> f32 {
    let mut inter = 0usize;
    let mut union = 0usize;
    for (&ma, &mb) in a.iter().zip(b.iter()) {
        if ma && mb {
            inter += 1;
        }
        if ma || mb {
            union += 1;
        }
    }
    if union == 0 {
        1.0
    } else {
        inter as f32 / union as f32
    }
}

/// Compute mean/std RGB and silhouette bounding box of an image.
#[must_use]
pub fn image_stats(img: &RgbaImage, mask: &[bool]) -> ImageStats {
    let (w, h) = img.dimensions();
    let total = (w * h).max(1) as f32;
    let mut sum = [0.0_f64; 3];
    let mut sum_sq = [0.0_f64; 3];
    let mut fg_cnt = 0usize;
    let (mut min_x, mut min_y) = (w, h);
    let (mut max_x, mut max_y) = (0u32, 0u32);

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let p = img.get_pixel(x, y);
            for c in 0..3 {
                let v = p[c] as f64 / 255.0;
                sum[c] += v;
                sum_sq[c] += v * v;
            }
            if mask.get(idx).copied().unwrap_or(false) {
                fg_cnt += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let mean = [
        (sum[0] / total as f64) as f32,
        (sum[1] / total as f64) as f32,
        (sum[2] / total as f64) as f32,
    ];
    let std = [
        ((sum_sq[0] / total as f64 - (mean[0] as f64).powi(2))
            .max(0.0)
            .sqrt()) as f32,
        ((sum_sq[1] / total as f64 - (mean[1] as f64).powi(2))
            .max(0.0)
            .sqrt()) as f32,
        ((sum_sq[2] / total as f64 - (mean[2] as f64).powi(2))
            .max(0.0)
            .sqrt()) as f32,
    ];
    let bbox = if fg_cnt > 0 {
        Bbox2D {
            min_x: min_x as f32 / w as f32,
            min_y: min_y as f32 / h as f32,
            max_x: (max_x + 1) as f32 / w as f32,
            max_y: (max_y + 1) as f32 / h as f32,
        }
    } else {
        Bbox2D::default()
    };
    ImageStats {
        width: w,
        height: h,
        mean_rgb: mean,
        std_rgb: std,
        foreground_coverage: fg_cnt as f32 / total,
        foreground_bbox: bbox,
    }
}

/// Compare `rendered` against `reference` (resizing `reference` if dimensions differ)
/// using windowed 8×8 local-patch SSIM, RMSE, PSNR, and silhouette mask IoU.
#[must_use]
pub fn compare_images(rendered: &RgbaImage, reference: &RgbaImage) -> VisualCompareReport {
    let (w, h) = rendered.dimensions();
    let ref_aligned = if reference.dimensions() == (w, h) {
        reference.clone()
    } else {
        resize_image(reference, w, h)
    };
    let mask_r = extract_silhouette_mask(rendered, 0.06);
    let mask_ref = extract_silhouette_mask(&ref_aligned, 0.06);
    compare_images_with_masks(rendered, &ref_aligned, &mask_r, &mask_ref)
}

/// Compare `rendered` against `reference` using explicit binary foreground silhouette masks
/// (recommended whenever renders use opaque gradient backgrounds).
#[must_use]
pub fn compare_images_with_masks(
    rendered: &RgbaImage,
    reference: &RgbaImage,
    mask_r: &[bool],
    mask_ref: &[bool],
) -> VisualCompareReport {
    let (w, h) = rendered.dimensions();
    let ref_aligned = if reference.dimensions() == (w, h) {
        reference.clone()
    } else {
        resize_image(reference, w, h)
    };

    let iou = compute_mask_iou(mask_r, mask_ref);
    let stats_r = image_stats(rendered, mask_r);
    let stats_ref = image_stats(&ref_aligned, mask_ref);

    // Per-pixel MSE & luminance buffers for windowed 8x8 SSIM.
    let mut mse_sum = 0.0_f64;
    let total_px = (w * h).max(1) as usize;
    let mut lum_r = Vec::with_capacity(total_px);
    let mut lum_f = Vec::with_capacity(total_px);

    for (pr, pf) in rendered.pixels().zip(ref_aligned.pixels()) {
        for c in 0..3 {
            let d = (pr[c] as f64 - pf[c] as f64) / 255.0;
            mse_sum += d * d;
        }
        lum_r.push((0.299 * pr[0] as f64 + 0.587 * pr[1] as f64 + 0.114 * pr[2] as f64) / 255.0);
        lum_f.push((0.299 * pf[0] as f64 + 0.587 * pf[1] as f64 + 0.114 * pf[2] as f64) / 255.0);
    }
    let mse = (mse_sum / (total_px as f64 * 3.0)).max(0.0);
    let rmse = mse.sqrt() as f32;
    let psnr_db = if mse < 1e-10 {
        99.9
    } else {
        (10.0 * (1.0 / mse).log10()) as f32
    };

    let ssim = compute_windowed_ssim(&lum_r, &lum_f, w as usize, h as usize, 8);

    let cr = stats_r.foreground_bbox.center();
    let cf = stats_ref.foreground_bbox.center();
    let scale_ratio = [
        stats_r.foreground_bbox.width() / stats_ref.foreground_bbox.width().max(1e-4),
        stats_r.foreground_bbox.height() / stats_ref.foreground_bbox.height().max(1e-4),
    ];

    VisualCompareReport {
        width: w,
        height: h,
        rmse,
        psnr_db,
        ssim,
        silhouette_iou: iou,
        bbox_center_delta: [cr[0] - cf[0], cr[1] - cf[1]],
        bbox_scale_ratio: scale_ratio,
        rendered_stats: stats_r,
        reference_stats: stats_ref,
        caveats: vec![
            "Deterministic image-space comparison (windowed 8x8 SSIM); requires aligned camera pose and lighting for reliable 3D interpretation.".into(),
        ],
    }
}

/// True local-patch windowed SSIM averaged over non-overlapping `win x win` blocks.
fn compute_windowed_ssim(x: &[f64], y: &[f64], w: usize, h: usize, win: usize) -> f32 {
    if w == 0 || h == 0 || x.len() != y.len() {
        return 0.0;
    }
    const C1: f64 = 0.01 * 0.01;
    const C2: f64 = 0.03 * 0.03;
    let step = win.max(1);
    let mut ssim_sum = 0.0_f64;
    let mut blocks = 0usize;

    let mut by = 0;
    while by < h {
        let y_end = (by + step).min(h);
        let mut bx = 0;
        while bx < w {
            let x_end = (bx + step).min(w);
            let mut n = 0.0_f64;
            let mut sx = 0.0_f64;
            let mut sy = 0.0_f64;
            for py in by..y_end {
                let row = py * w;
                for px in bx..x_end {
                    let i = row + px;
                    sx += x[i];
                    sy += y[i];
                    n += 1.0;
                }
            }
            let mu_x = sx / n;
            let mu_y = sy / n;
            let mut vx = 0.0_f64;
            let mut vy = 0.0_f64;
            let mut cxy = 0.0_f64;
            for py in by..y_end {
                let row = py * w;
                for px in bx..x_end {
                    let i = row + px;
                    let dx = x[i] - mu_x;
                    let dy = y[i] - mu_y;
                    vx += dx * dx;
                    vy += dy * dy;
                    cxy += dx * dy;
                }
            }
            vx /= n;
            vy /= n;
            cxy /= n;
            let block_ssim = ((2.0 * mu_x * mu_y + C1) * (2.0 * cxy + C2))
                / ((mu_x * mu_x + mu_y * mu_y + C1) * (vx + vy + C2));
            ssim_sum += block_ssim.clamp(-1.0, 1.0);
            blocks += 1;
            bx += step;
        }
        by += step;
    }
    if blocks == 0 {
        0.0
    } else {
        (ssim_sum / blocks as f64) as f32
    }
}

/// Write a false-color per-pixel difference heatmap PNG highlighting visual error hotspots.
pub fn save_difference_heatmap(
    rendered: &RgbaImage,
    reference: &RgbaImage,
    path: &Path,
) -> BleshyResult<()> {
    let (w, h) = rendered.dimensions();
    let ref_aligned = if reference.dimensions() == (w, h) {
        reference.clone()
    } else {
        resize_image(reference, w, h)
    };
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let a = rendered.get_pixel(x, y);
            let b = ref_aligned.get_pixel(x, y);
            let diff = (((a[0] as f32 - b[0] as f32).abs()
                + (a[1] as f32 - b[1] as f32).abs()
                + (a[2] as f32 - b[2] as f32).abs())
                / (3.0 * 255.0)
                * 3.0)
                .clamp(0.0, 1.0);
            // Blue (0) -> Green (0.5) -> Red (1.0) heatmap
            let r = ((diff * 2.0 - 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            let g = ((1.0 - (diff * 2.0 - 1.0).abs()).clamp(0.0, 1.0) * 255.0) as u8;
            let bl = ((1.0 - diff * 2.0).clamp(0.0, 1.0) * 255.0) as u8;
            out.put_pixel(x, y, Rgba([r, g, bl, 255]));
        }
    }
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    out.save_with_format(path, ImageFormat::Png)
        .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("heatmap save failed: {e}")))
}

/// Validate a rendered image against a golden baseline with documented driver tolerances.
pub fn assert_visual_regression(
    report: &VisualCompareReport,
    thresholds: &VisualRegressionThresholds,
) -> BleshyResult<()> {
    if report.rmse > thresholds.max_rmse
        || report.ssim < thresholds.min_ssim
        || report.silhouette_iou < thresholds.min_silhouette_iou
    {
        return Err(BleshyError::new(
            ErrorCode::InvalidParameter,
            format!(
                "visual regression exceeded thresholds: rmse={:.4} (max {:.4}), ssim={:.4} (min {:.4}), iou={:.4} (min {:.4})",
                report.rmse,
                thresholds.max_rmse,
                report.ssim,
                thresholds.min_ssim,
                report.silhouette_iou,
                thresholds.min_silhouette_iou
            ),
        ));
    }
    Ok(())
}
