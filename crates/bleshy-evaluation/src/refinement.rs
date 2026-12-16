//! Closed-loop visual intelligence & checkpoint-guarded iterative refinement engine.
//!
//! Supports both reference-image goals and text-only design specs, with:
//! - **Tier 1 (built-in deterministic Rust, CPU-only compatible):** Silhouette IoU, SSIM,
//!   CIEDE2000 palette distance, bounding-box proportion alignment, and luminance balance.
//! - **Tier 2 (`VisionEmbeddingEvaluator` trait):** Clean optional hook for CLIP/DINOv2 embeddings.
//! - **Tier 3 (`MultimodalCritic` trait):** Clean optional hook for multimodal LLM visual critics.
//! - **Checkpoint acceptance/rollback:** Never keeps a regression; always retains best candidate.
//! - **Honest single-view geometry tracking:** Explicitly marks unobserved angles (e.g. rear/bottom)
//!   as unverified so single-view references are never misrepresented as full 3D verification.

use crate::color_analysis::analyze_region_color;
use crate::visual::{compare_images, extract_silhouette_mask};
use bleshy_math::LinearColor;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Preset controlling refinement budget, resolution, and convergence thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefinementProfile {
    /// Quick CPU-friendly loop (max 3 iterations, 256px preview).
    Fast,
    /// Balanced quality/speed loop (max 6 iterations, 512px preview).
    #[default]
    Balanced,
    /// Thorough refinement loop (max 10 iterations, 768px preview).
    High,
}

impl RefinementProfile {
    #[must_use]
    pub const fn max_iterations(self) -> usize {
        match self {
            Self::Fast => 3,
            Self::Balanced => 6,
            Self::High => 10,
        }
    }

    #[must_use]
    pub const fn preview_resolution(self) -> u32 {
        match self {
            Self::Fast => 256,
            Self::Balanced => 512,
            Self::High => 768,
        }
    }

    #[must_use]
    pub const fn target_score(self) -> f64 {
        match self {
            Self::Fast => 0.85,
            Self::Balanced => 0.92,
            Self::High => 0.96,
        }
    }
}

/// Target goal driving closed-loop evaluation (reference image or text-only design spec).
#[derive(Debug, Clone)]
pub enum RefinementGoal {
    ReferenceImage {
        reference: RgbaImage,
        observed_views: Vec<String>,
        unobserved_views: Vec<String>,
    },
    TextDesignSpec {
        description: String,
        target_palette_hex: Vec<String>,
        target_aspect_ratio: f32,
        target_min_fill_fraction: f32,
    },
}

/// Optional Tier 2 hook for pretrained vision embedding similarity (e.g. CLIP/DINOv2).
pub trait VisionEmbeddingEvaluator {
    fn score_similarity(&self, rendered: &RgbaImage, reference: Option<&RgbaImage>) -> (f64, f64);
}

/// Optional Tier 3 hook for multimodal LLM visual critique.
pub trait MultimodalCritic {
    fn critique(
        &self,
        rendered: &RgbaImage,
        goal_summary: &str,
        tier1_notes: &[String],
    ) -> CriticFeedback;
}

/// Structured output returned by an optional Tier 3 multimodal critic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriticFeedback {
    pub score: f64,
    pub observations: Vec<String>,
    pub suggested_actions: Vec<String>,
    pub estimated_tokens: usize,
    pub latency_ms: f64,
}

/// Deterministic Tier 1 evaluation breakdown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tier1Evaluation {
    pub composite_score: f64,
    pub silhouette_iou: Option<f64>,
    pub ssim: Option<f64>,
    pub delta_e_2000: Option<f64>,
    pub fill_fraction: f64,
    pub observed_aspect_ratio: f64,
    pub observations: Vec<String>,
    pub suggested_actions: Vec<String>,
}

/// Record of one refinement iteration (accepted or rolled back).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefinementStepRecord {
    pub iteration: usize,
    pub label: String,
    pub score: f64,
    pub delta_from_best: f64,
    pub accepted: bool,
    pub rolled_back: bool,
    pub duration_ms: f64,
    pub observations: Vec<String>,
}

/// Complete report emitted by `RefinementLoop`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefinementReport {
    pub profile: RefinementProfile,
    pub baseline_score: f64,
    pub best_score: f64,
    pub best_iteration: usize,
    pub accepted_steps: usize,
    pub rolled_back_steps: usize,
    pub converged: bool,
    pub total_duration_ms: f64,
    pub total_estimated_tokens: usize,
    pub unobserved_views: Vec<String>,
    pub unobserved_geometry_warning: Option<String>,
    pub steps: Vec<RefinementStepRecord>,
}

/// Evaluate a rendered image deterministically on CPU (Tier 1) against `goal`.
#[must_use]
pub fn evaluate_tier1(rendered: &RgbaImage, goal: &RefinementGoal) -> Tier1Evaluation {
    let mask = extract_silhouette_mask(rendered, 0.08);
    let total_px = (rendered.width() as f64 * rendered.height() as f64).max(1.0);
    let fg_px = mask.iter().filter(|&&m| m).count() as f64;
    let fill_fraction = fg_px / total_px;

    // Bounding box aspect ratio of foreground silhouette
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..rendered.height() {
        for x in 0..rendered.width() {
            if mask[(y * rendered.width() + x) as usize] {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let observed_aspect = if max_x >= min_x && max_y >= min_y {
        (max_x - min_x + 1) as f64 / (max_y - min_y + 1) as f64
    } else {
        1.0
    };

    match goal {
        RefinementGoal::ReferenceImage { reference, .. } => {
            let cmp = compare_images(rendered, reference);
            let col = analyze_region_color("subject", reference, rendered, None, 3);
            let color_score = (1.0 - (f64::from(col.delta_e_2000_mean) / 50.0)).clamp(0.0, 1.0);
            let iou = f64::from(cmp.silhouette_iou);
            let ssim = f64::from(cmp.ssim);
            let composite =
                (0.40 * iou + 0.35 * ssim.clamp(0.0, 1.0) + 0.25 * color_score).clamp(0.0, 1.0);

            let mut observations = col.observations;
            let mut suggested_actions = col.suggested_operations;
            if cmp.silhouette_iou < 0.75 {
                observations.push(format!(
                    "Silhouette IoU is low ({:.3}); adjust overall proportions or framing",
                    cmp.silhouette_iou
                ));
                suggested_actions.push("adjust_silhouette_proportions".into());
            }
            if cmp.ssim < 0.75 {
                observations.push(format!(
                    "Structural similarity SSIM is {:.3}; refine surface shading or detail",
                    cmp.ssim
                ));
                suggested_actions.push("refine_surface_detail".into());
            }

            Tier1Evaluation {
                composite_score: composite,
                silhouette_iou: Some(iou),
                ssim: Some(ssim),
                delta_e_2000: Some(f64::from(col.delta_e_2000_mean)),
                fill_fraction,
                observed_aspect_ratio: observed_aspect,
                observations,
                suggested_actions,
            }
        }
        RefinementGoal::TextDesignSpec {
            target_palette_hex,
            target_aspect_ratio,
            target_min_fill_fraction,
            ..
        } => {
            let mut observations = Vec::new();
            let mut suggested_actions = Vec::new();

            let fill_score = if fill_fraction >= f64::from(*target_min_fill_fraction) {
                1.0
            } else {
                (fill_fraction / f64::from(*target_min_fill_fraction).max(1e-4)).clamp(0.0, 1.0)
            };
            if fill_score < 0.85 {
                observations.push(format!(
                    "Subject fills only {:.1}% of frame (target >= {:.1}%)",
                    fill_fraction * 100.0,
                    target_min_fill_fraction * 100.0
                ));
                suggested_actions.push("reframe_or_scale_subject".into());
            }

            let target_ar = f64::from((*target_aspect_ratio).max(0.1));
            let ar_err = ((observed_aspect - target_ar).abs() / target_ar).min(1.0);
            let ar_score = 1.0 - ar_err;
            if ar_score < 0.80 {
                observations.push(format!(
                    "Silhouette aspect ratio {observed_aspect:.2} deviates from target {target_ar:.2}"
                ));
                suggested_actions.push("adjust_aspect_proportions".into());
            }

            // Palette alignment: mean RGB distance of foreground pixels to nearest target palette color
            let targets: Vec<[f64; 3]> = target_palette_hex
                .iter()
                .filter_map(|h| LinearColor::from_hex(h).ok())
                .map(|c| {
                    let s = c.to_srgb_u8();
                    [
                        f64::from(s.r) / 255.0,
                        f64::from(s.g) / 255.0,
                        f64::from(s.b) / 255.0,
                    ]
                })
                .collect();
            let palette_score = if targets.is_empty() || fg_px < 1.0 {
                0.75
            } else {
                let mut dist_sum = 0.0_f64;
                let mut cnt = 0usize;
                for (i, px) in rendered.pixels().enumerate() {
                    if !mask[i] {
                        continue;
                    }
                    let rgb = [
                        f64::from(px[0]) / 255.0,
                        f64::from(px[1]) / 255.0,
                        f64::from(px[2]) / 255.0,
                    ];
                    let best_d = targets
                        .iter()
                        .map(|t| {
                            ((rgb[0] - t[0]).powi(2)
                                + (rgb[1] - t[1]).powi(2)
                                + (rgb[2] - t[2]).powi(2))
                            .sqrt()
                        })
                        .fold(f64::INFINITY, f64::min);
                    dist_sum += best_d;
                    cnt += 1;
                }
                let mean_d = dist_sum / cnt.max(1) as f64;
                (1.0 - mean_d * 1.4).clamp(0.0, 1.0)
            };
            if palette_score < 0.75 {
                observations.push("Observed colors diverge from target design palette".into());
                suggested_actions.push("adjust_material_palette".into());
            }

            let composite =
                (0.35 * fill_score + 0.35 * ar_score + 0.30 * palette_score).clamp(0.0, 1.0);
            Tier1Evaluation {
                composite_score: composite,
                silhouette_iou: None,
                ssim: None,
                delta_e_2000: None,
                fill_fraction,
                observed_aspect_ratio: observed_aspect,
                observations,
                suggested_actions,
            }
        }
    }
}

/// Orchestrates checkpoint-guarded iterative visual refinement across Tier 1 (+ optional Tier 2/3).
pub struct RefinementLoop<'a> {
    pub profile: RefinementProfile,
    pub goal: RefinementGoal,
    pub tier2: Option<&'a dyn VisionEmbeddingEvaluator>,
    pub tier3: Option<&'a dyn MultimodalCritic>,
}

impl<'a> std::fmt::Debug for RefinementLoop<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefinementLoop")
            .field("profile", &self.profile)
            .field("has_tier2", &self.tier2.is_some())
            .field("has_tier3", &self.tier3.is_some())
            .finish()
    }
}

impl<'a> RefinementLoop<'a> {
    #[must_use]
    pub fn new(profile: RefinementProfile, goal: RefinementGoal) -> Self {
        Self {
            profile,
            goal,
            tier2: None,
            tier3: None,
        }
    }

    fn score_image(&self, img: &RgbaImage) -> (f64, Vec<String>, usize) {
        let t1 = evaluate_tier1(img, &self.goal);
        let mut score = t1.composite_score;
        let mut weight_sum = 1.0_f64;
        let mut notes = t1.observations;
        let mut tokens = 0usize;

        let ref_img = match &self.goal {
            RefinementGoal::ReferenceImage { reference, .. } => Some(reference),
            RefinementGoal::TextDesignSpec { .. } => None,
        };
        if let Some(t2) = self.tier2 {
            let (s2, _) = t2.score_similarity(img, ref_img);
            score += s2.clamp(0.0, 1.0) * 0.5;
            weight_sum += 0.5;
        }
        if let Some(t3) = self.tier3 {
            let goal_desc = match &self.goal {
                RefinementGoal::ReferenceImage { .. } => "match reference image",
                RefinementGoal::TextDesignSpec { description, .. } => description.as_str(),
            };
            let fb = t3.critique(img, goal_desc, &notes);
            score += fb.score.clamp(0.0, 1.0) * 0.5;
            weight_sum += 0.5;
            tokens += fb.estimated_tokens;
            notes.extend(fb.observations);
        }
        ((score / weight_sum).clamp(0.0, 1.0), notes, tokens)
    }

    /// Execute the closed-loop refinement cycle.
    /// - `render_baseline`: renders the initial candidate.
    /// - `propose_and_render`: given `(iteration, best_notes)`, applies a candidate edit and returns `(label, rendered_image)`.
    /// - `on_rollback`: invoked whenever a candidate regresses so the caller restores its checkpoint.
    pub fn run<FB, FP, FR>(
        &self,
        mut render_baseline: FB,
        mut propose_and_render: FP,
        mut on_rollback: FR,
    ) -> RefinementReport
    where
        FB: FnMut() -> RgbaImage,
        FP: FnMut(usize, &[String]) -> Option<(String, RgbaImage)>,
        FR: FnMut(usize),
    {
        let t0 = Instant::now();
        let base_img = render_baseline();
        let (baseline_score, mut best_notes, mut total_tokens) = self.score_image(&base_img);
        let mut best_score = baseline_score;
        let mut best_iteration = 0usize;
        let mut accepted_steps = 0usize;
        let mut rolled_back_steps = 0usize;
        let mut steps = Vec::new();

        let mut consecutive_rollbacks = 0usize;
        let max_plateau = 3usize;

        for iter in 1..=self.profile.max_iterations() {
            if best_score >= self.profile.target_score() || consecutive_rollbacks >= max_plateau {
                break;
            }
            let t_step = Instant::now();
            let Some((label, cand_img)) = propose_and_render(iter, &best_notes) else {
                break;
            };
            let (cand_score, notes, toks) = self.score_image(&cand_img);
            total_tokens += toks;
            let delta = cand_score - best_score;
            let accepted = delta > 1e-4;
            if accepted {
                best_score = cand_score;
                best_iteration = iter;
                best_notes = notes.clone();
                accepted_steps += 1;
                consecutive_rollbacks = 0;
            } else {
                on_rollback(iter);
                rolled_back_steps += 1;
                consecutive_rollbacks += 1;
            }
            steps.push(RefinementStepRecord {
                iteration: iter,
                label,
                score: cand_score,
                delta_from_best: delta,
                accepted,
                rolled_back: !accepted,
                duration_ms: t_step.elapsed().as_secs_f64() * 1000.0,
                observations: notes,
            });
        }

        let (unobserved_views, unobserved_geometry_warning) = match &self.goal {
            RefinementGoal::ReferenceImage {
                unobserved_views, ..
            } if !unobserved_views.is_empty() => (
                unobserved_views.clone(),
                Some(format!(
                    "Unobserved views ({}) are inferred and NOT verified by reference comparison",
                    unobserved_views.join(", ")
                )),
            ),
            _ => (Vec::new(), None),
        };

        RefinementReport {
            profile: self.profile,
            baseline_score,
            best_score,
            best_iteration,
            accepted_steps,
            rolled_back_steps,
            converged: best_score >= self.profile.target_score(),
            total_duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
            total_estimated_tokens: total_tokens,
            unobserved_views,
            unobserved_geometry_warning,
            steps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn solid_box_img(w: u32, h: u32, box_w: u32, box_h: u32, color: [u8; 4]) -> RgbaImage {
        let mut img = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
        let x0 = (w - box_w) / 2;
        let y0 = (h - box_h) / 2;
        for y in y0..(y0 + box_h).min(h) {
            for x in x0..(x0 + box_w).min(w) {
                img.put_pixel(x, y, Rgba(color));
            }
        }
        img
    }

    #[test]
    fn refinement_loop_accepts_improvements_and_rolls_back_regressions() {
        let reference = solid_box_img(64, 64, 40, 40, [200, 60, 60, 255]);
        let goal = RefinementGoal::ReferenceImage {
            reference: reference.clone(),
            observed_views: vec!["front".into()],
            unobserved_views: vec!["rear".into(), "bottom".into()],
        };
        let loop_runner = RefinementLoop::new(RefinementProfile::High, goal);
        let mut rollbacks = 0usize;

        let report = loop_runner.run(
            || solid_box_img(64, 64, 24, 24, [120, 120, 120, 255]),
            |iter, _| match iter {
                // Step 1: closer size & color -> should ACCEPT (not yet >= 0.96)
                1 => Some((
                    "resize_and_tint".into(),
                    solid_box_img(64, 64, 32, 32, [175, 85, 85, 255]),
                )),
                // Step 2: deliberate regression -> should ROLLBACK
                2 => Some((
                    "bad_regression".into(),
                    solid_box_img(64, 64, 10, 10, [20, 200, 20, 255]),
                )),
                // Step 3: exact match -> should ACCEPT & converge
                3 => Some(("final_polish".into(), reference.clone())),
                _ => None,
            },
            |_| rollbacks += 1,
        );

        assert!(report.best_score > report.baseline_score);
        assert_eq!(report.accepted_steps, 2);
        assert_eq!(report.rolled_back_steps, 1);
        assert_eq!(rollbacks, 1);
        assert!(report.unobserved_geometry_warning.is_some());
        assert!(report.unobserved_views.contains(&"rear".to_string()));
    }

    #[test]
    fn text_design_spec_refinement_works_without_reference_image() {
        let goal = RefinementGoal::TextDesignSpec {
            description: "Tall crimson monolith".into(),
            target_palette_hex: vec!["#C0392B".into()],
            target_aspect_ratio: 0.5,
            target_min_fill_fraction: 0.25,
        };
        let loop_runner = RefinementLoop::new(RefinementProfile::Fast, goal);
        let report = loop_runner.run(
            || solid_box_img(64, 64, 20, 20, [80, 80, 200, 255]),
            |iter, _| match iter {
                1 => Some((
                    "tall_crimson".into(),
                    solid_box_img(64, 64, 24, 48, [192, 57, 43, 255]),
                )),
                _ => None,
            },
            |_| {},
        );
        assert!(report.best_score > report.baseline_score);
        assert!(report.converged);
    }
}
