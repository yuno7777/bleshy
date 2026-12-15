//! Deterministic reference-driven colour & material analysis (Section 60):
//! seeded K-Means++ palette extraction in CIE Lab, colour histograms, gradient estimation,
//! mask-based CIE Delta-E 2000 comparison, and structured agent diagnostics.

use bleshy_math::{LabColor, LinearColor, SrgbColor, delta_e_2000, rgb_to_hsv};
use image::RgbaImage;
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

/// Dominant cluster in a colour palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorCluster {
    pub hex: String,
    pub srgb: [u8; 3],
    pub lab: LabColor,
    pub fraction: f32,
}

/// Cached reusable colour/gradient descriptor for a reference image or region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceDescriptor {
    pub label: String,
    pub palette: Vec<ColorCluster>,
    pub dominant_hex: String,
    /// 8-bin hue histogram across `[0..360)`.
    pub hue_histogram: [f32; 8],
    /// Vertical top-to-bottom lightness shift (`L_bottom - L_top`).
    pub vertical_lightness_gradient: f32,
    pub mean_saturation: f32,
    pub mean_lightness_lab: f32,
}

/// Structured agent-ready regional colour analysis output matching Section 60.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorAnalysisReport {
    pub region: String,
    pub reference_palette: Vec<String>,
    pub observed_palette: Vec<String>,
    pub delta_e_2000_mean: f32,
    pub lightness_delta_lab: f32,
    pub saturation_delta: f32,
    pub observations: Vec<String>,
    pub suggested_operations: Vec<String>,
    pub caveat: String,
}

/// Extract dominant palette (K-Means++ in CIE Lab), hue histogram, and vertical gradient from an image
/// (optionally constrained to a boolean pixel mask).
#[must_use]
pub fn extract_reference_descriptor(
    label: impl Into<String>,
    img: &RgbaImage,
    mask: Option<&[bool]>,
    palette_k: usize,
    seed: u64,
) -> ReferenceDescriptor {
    let (w, h) = img.dimensions();
    let k = palette_k.clamp(1, 8);
    let mut samples: Vec<(SrgbColor, LabColor, f32)> = Vec::new();
    let mut hue_bins = [0u32; 8];
    let mut sat_sum = 0.0_f64;
    let mut l_sum = 0.0_f64;
    let mut top_l = (0.0_f64, 0usize);
    let mut bot_l = (0.0_f64, 0usize);

    // Deterministic stride keeps clustering fast even on 4K images (~16k max samples).
    let stride = (((w * h) as f32 / 16384.0).sqrt().ceil() as u32).max(1);
    for y in (0..h).step_by(stride as usize) {
        for x in (0..w).step_by(stride as usize) {
            let idx = (y * w + x) as usize;
            if let Some(m) = mask
                && !m.get(idx).copied().unwrap_or(false)
            {
                continue;
            }
            let p = img.get_pixel(x, y);
            if p[3] < 20 {
                continue;
            }
            let srgb = SrgbColor {
                r: p[0],
                g: p[1],
                b: p[2],
                a: p[3],
            };
            let lin = srgb.to_linear();
            let lab = lin.to_lab();
            let (hue, sat, _) = rgb_to_hsv(
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
            );
            let bin = ((hue / 45.0).floor() as usize).min(7);
            hue_bins[bin] += 1;
            sat_sum += sat as f64;
            l_sum += lab.l as f64;
            if y < h / 2 {
                top_l.0 += lab.l as f64;
                top_l.1 += 1;
            } else {
                bot_l.0 += lab.l as f64;
                bot_l.1 += 1;
            }
            samples.push((srgb, lab, y as f32 / h.max(1) as f32));
        }
    }

    if samples.is_empty() {
        let zero = ColorCluster {
            hex: "#000000".into(),
            srgb: [0, 0, 0],
            lab: LinearColor::BLACK.to_lab(),
            fraction: 1.0,
        };
        return ReferenceDescriptor {
            label: label.into(),
            palette: vec![zero],
            dominant_hex: "#000000".into(),
            hue_histogram: [0.0; 8],
            vertical_lightness_gradient: 0.0,
            mean_saturation: 0.0,
            mean_lightness_lab: 0.0,
        };
    }

    let n = samples.len();
    let palette = kmeans_lab_palette(&samples, k, seed);
    let dominant_hex = palette
        .first()
        .map(|c| c.hex.clone())
        .unwrap_or_else(|| "#000000".into());

    let mut hue_histogram = [0.0_f32; 8];
    for i in 0..8 {
        hue_histogram[i] = hue_bins[i] as f32 / n as f32;
    }
    let top_avg = if top_l.1 > 0 {
        top_l.0 / top_l.1 as f64
    } else {
        0.0
    };
    let bot_avg = if bot_l.1 > 0 {
        bot_l.0 / bot_l.1 as f64
    } else {
        0.0
    };

    ReferenceDescriptor {
        label: label.into(),
        palette,
        dominant_hex,
        hue_histogram,
        vertical_lightness_gradient: (bot_avg - top_avg) as f32,
        mean_saturation: (sat_sum / n as f64) as f32,
        mean_lightness_lab: (l_sum / n as f64) as f32,
    }
}

/// Compare observed rendered colours against a reference image/mask for a named region.
#[must_use]
pub fn analyze_region_color(
    region: impl Into<String>,
    reference_img: &RgbaImage,
    observed_img: &RgbaImage,
    mask: Option<&[bool]>,
    palette_k: usize,
) -> ColorAnalysisReport {
    let region_str = region.into();
    let ref_desc = extract_reference_descriptor("reference", reference_img, mask, palette_k, 42);
    let obs_desc = extract_reference_descriptor("observed", observed_img, mask, palette_k, 42);

    let ref_hexes: Vec<String> = ref_desc.palette.iter().map(|c| c.hex.clone()).collect();
    let obs_hexes: Vec<String> = obs_desc.palette.iter().map(|c| c.hex.clone()).collect();

    // Weighted nearest-cluster Delta-E 2000 across dominant clusters
    let mut de_sum = 0.0_f32;
    for rc in &ref_desc.palette {
        let best = obs_desc
            .palette
            .iter()
            .map(|oc| delta_e_2000(rc.lab, oc.lab))
            .fold(f32::INFINITY, f32::min);
        de_sum += best * rc.fraction;
    }

    let dl = obs_desc.mean_lightness_lab - ref_desc.mean_lightness_lab;
    let ds = obs_desc.mean_saturation - ref_desc.mean_saturation;
    let mut observations = Vec::new();
    let mut suggested_operations = Vec::new();

    if dl > 4.0 {
        observations.push(format!(
            "Rendered region is lighter than the reference (Delta L* = +{dl:.1})"
        ));
        suggested_operations.push("adjust_base_color".into());
    } else if dl < -4.0 {
        observations.push(format!(
            "Rendered region is darker than the reference (Delta L* = {dl:.1})"
        ));
        suggested_operations.push("adjust_base_color".into());
    }
    if ds > 0.08 {
        observations.push(format!(
            "Rendered region is more saturated than the reference (Delta S = +{ds:.2})"
        ));
        suggested_operations.push("reduce_color_saturation".into());
    } else if ds < -0.08 {
        observations.push(format!(
            "Rendered region is less saturated than the reference (Delta S = {ds:.2})"
        ));
        suggested_operations.push("increase_color_saturation".into());
    }
    if (obs_desc.vertical_lightness_gradient - ref_desc.vertical_lightness_gradient).abs() > 8.0 {
        observations.push("Vertical tonal gradient differs noticeably from the reference".into());
        suggested_operations.push("apply_gradient".into());
    }
    if observations.is_empty() {
        observations.push(format!(
            "Observed region closely matches reference palette (Delta-E2000 = {de_sum:.2})"
        ));
    }

    ColorAnalysisReport {
        region: region_str,
        reference_palette: ref_hexes,
        observed_palette: obs_hexes,
        delta_e_2000_mean: de_sum,
        lightness_delta_lab: dl,
        saturation_delta: ds,
        observations,
        suggested_operations,
        caveat: "Observations measure image-space rendered appearance under active lighting and exposure, not intrinsic single-image albedo recovery.".into(),
    }
}

fn kmeans_lab_palette(
    samples: &[(SrgbColor, LabColor, f32)],
    k: usize,
    seed: u64,
) -> Vec<ColorCluster> {
    let n = samples.len();
    let k = k.min(n).max(1);
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut centers: Vec<LabColor> = Vec::with_capacity(k);
    centers.push(samples[rng.random_range(0..n)].1);

    // K-Means++ initialization
    let mut dists = vec![0.0_f64; n];
    while centers.len() < k {
        let mut total = 0.0_f64;
        for (i, &(_, lab, _)) in samples.iter().enumerate() {
            let best = centers
                .iter()
                .map(|&c| lab_dist_sq(lab, c))
                .fold(f64::INFINITY, f64::min);
            dists[i] = best;
            total += best;
        }
        if total <= 1e-9 {
            break;
        }
        let target = rng.random::<f64>() * total;
        let mut acc = 0.0;
        let mut chosen = 0;
        for (i, &d) in dists.iter().enumerate() {
            acc += d;
            if acc >= target {
                chosen = i;
                break;
            }
        }
        centers.push(samples[chosen].1);
    }

    let kk = centers.len();
    let mut assign = vec![0usize; n];
    for _ in 0..10 {
        let mut sums = vec![[0.0_f64; 3]; kk];
        let mut counts = vec![0usize; kk];
        for (i, &(_, lab, _)) in samples.iter().enumerate() {
            let mut best_c = 0;
            let mut best_d = f64::INFINITY;
            for (ci, &c) in centers.iter().enumerate() {
                let d = lab_dist_sq(lab, c);
                if d < best_d {
                    best_d = d;
                    best_c = ci;
                }
            }
            assign[i] = best_c;
            sums[best_c][0] += lab.l as f64;
            sums[best_c][1] += lab.a as f64;
            sums[best_c][2] += lab.b as f64;
            counts[best_c] += 1;
        }
        for ci in 0..kk {
            if counts[ci] > 0 {
                centers[ci] = LabColor {
                    l: (sums[ci][0] / counts[ci] as f64) as f32,
                    a: (sums[ci][1] / counts[ci] as f64) as f32,
                    b: (sums[ci][2] / counts[ci] as f64) as f32,
                };
            }
        }
    }

    // Aggregate average sRGB per cluster and sort by descending population fraction.
    let mut rgb_sums = vec![[0.0_f64; 3]; kk];
    let mut counts = vec![0usize; kk];
    for (i, &(srgb, _, _)) in samples.iter().enumerate() {
        let c = assign[i];
        rgb_sums[c][0] += srgb.r as f64;
        rgb_sums[c][1] += srgb.g as f64;
        rgb_sums[c][2] += srgb.b as f64;
        counts[c] += 1;
    }

    let mut clusters: Vec<ColorCluster> = (0..kk)
        .filter(|&c| counts[c] > 0)
        .map(|c| {
            let r = (rgb_sums[c][0] / counts[c] as f64)
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = (rgb_sums[c][1] / counts[c] as f64)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (rgb_sums[c][2] / counts[c] as f64)
                .round()
                .clamp(0.0, 255.0) as u8;
            ColorCluster {
                hex: SrgbColor { r, g, b, a: 255 }.to_hex(),
                srgb: [r, g, b],
                lab: centers[c],
                fraction: counts[c] as f32 / n as f32,
            }
        })
        .collect();
    clusters.sort_by(|a, b| b.fraction.total_cmp(&a.fraction));
    clusters
}

#[inline]
fn lab_dist_sq(a: LabColor, b: LabColor) -> f64 {
    let dl = (a.l - b.l) as f64;
    let da = (a.a - b.a) as f64;
    let db = (a.b - b.b) as f64;
    dl * dl + da * da + db * db
}
