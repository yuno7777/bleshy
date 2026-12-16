//! Real Tier 2 local visual descriptor/embedding evaluator (pure-Rust multi-scale HOG +
//! spatial color pyramid + silhouette shape descriptor with content-hashed caching),
//! optional Tier 3 provider-neutral multimodal critic protocol (strictly opt-in), and
//! deterministic defect-to-DSL correction mapping.

use crate::refinement::{
    CriticFeedback, MultimodalCritic, Tier1Evaluation, VisionEmbeddingEvaluator,
};
use crate::visual::{extract_silhouette_mask, resize_image};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// 96-dimensional L2-normalized local visual embedding (64-dim 2x2 HOG + 24-dim spatial color + 8-dim radial silhouette).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualEmbedding {
    pub model_id: String,
    pub content_hash: u64,
    pub vector: Vec<f32>,
}

impl VisualEmbedding {
    /// Cosine similarity mapped to `[0.0, 1.0]`.
    #[must_use]
    pub fn cosine_similarity(&self, other: &Self) -> f64 {
        if self.vector.len() != other.vector.len() || self.vector.is_empty() {
            return 0.0;
        }
        let dot: f64 = self
            .vector
            .iter()
            .zip(other.vector.iter())
            .map(|(&a, &b)| f64::from(a) * f64::from(b))
            .sum();
        ((dot + 1.0) * 0.5).clamp(0.0, 1.0)
    }
}

/// Content-addressed hash for caching reference image features by `(model_id, dims, pixels)`.
#[must_use]
pub fn hash_image_content(model_id: &str, img: &RgbaImage) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    };
    mix(&mut h, model_id.as_bytes());
    mix(&mut h, &img.width().to_le_bytes());
    mix(&mut h, &img.height().to_le_bytes());
    mix(&mut h, img.as_raw());
    h
}

/// Pure-Rust local Tier 2 visual evaluator with content-hashed reference embedding cache.
/// Zero external runtime or GPU required.
#[derive(Debug)]
pub struct LocalVisualEmbeddingEvaluator {
    pub model_id: String,
    cache: Mutex<HashMap<u64, VisualEmbedding>>,
}

impl Default for LocalVisualEmbeddingEvaluator {
    fn default() -> Self {
        Self::new("bleshy-local-hog-color-v1")
    }
}

impl LocalVisualEmbeddingEvaluator {
    #[must_use]
    pub fn new(model_id: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    #[must_use]
    pub fn cache_len(&self) -> usize {
        self.cache.lock().map_or(0, |c| c.len())
    }

    /// Compute or fetch cached 96-dim visual embedding for `img`.
    #[must_use]
    pub fn embed(&self, img: &RgbaImage) -> VisualEmbedding {
        let key = hash_image_content(&self.model_id, img);
        if let Ok(guard) = self.cache.lock()
            && let Some(hit) = guard.get(&key)
        {
            return hit.clone();
        }
        let vec = compute_96d_descriptor(img);
        let emb = VisualEmbedding {
            model_id: self.model_id.clone(),
            content_hash: key,
            vector: vec,
        };
        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(key, emb.clone());
        }
        emb
    }
}

impl VisionEmbeddingEvaluator for LocalVisualEmbeddingEvaluator {
    fn score_similarity(&self, rendered: &RgbaImage, reference: Option<&RgbaImage>) -> (f64, f64) {
        let t0 = Instant::now();
        let Some(ref_img) = reference else {
            return (0.5, t0.elapsed().as_secs_f64() * 1000.0);
        };
        let e_ref = self.embed(ref_img);
        let e_ren = self.embed(rendered);
        let sim = e_ref.cosine_similarity(&e_ren);
        (sim, t0.elapsed().as_secs_f64() * 1000.0)
    }
}

/// Compute a 96-dimensional L2-normalized descriptor:
/// - 64 dims: 2x2 spatial grid of 16-bin Sobel HOG (edge/silhouette orientation structure)
/// - 24 dims: 2x2 spatial grid of mean+std RGB color channels
/// - 8 dims: 8-sector radial silhouette distance profile from foreground centroid
fn compute_96d_descriptor(img: &RgbaImage) -> Vec<f32> {
    let small = resize_image(img, 64, 64);
    let w = 64usize;
    let h = 64usize;
    let mut luma = vec![0.0_f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = small.get_pixel(x as u32, y as u32);
            luma[y * w + x] =
                (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]))
                    / 255.0;
        }
    }

    let mut feat = vec![0.0_f32; 96];

    // 1. 2x2 spatial HOG (4 cells x 16 orientation bins = 64 dims)
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let gx = luma[y * w + (x + 1)] - luma[y * w + (x - 1)];
            let gy = luma[(y + 1) * w + x] - luma[(y - 1) * w + x];
            let mag = (gx * gx + gy * gy).sqrt();
            if mag < 1e-4 {
                continue;
            }
            let ang = gy.atan2(gx) + std::f32::consts::PI; // [0, 2PI]
            let bin = ((ang / std::f32::consts::TAU) * 16.0).floor() as usize % 16;
            let cell = (y / 32) * 2 + (x / 32);
            feat[cell * 16 + bin] += mag;
        }
    }

    // 2. 2x2 spatial mean + std RGB (4 cells x 6 = 24 dims at offset 64)
    for cy in 0..2 {
        for cx in 0..2 {
            let mut sum = [0.0_f32; 3];
            let mut sq = [0.0_f32; 3];
            let count = (32 * 32) as f32;
            for y in (cy * 32)..((cy + 1) * 32) {
                for x in (cx * 32)..((cx + 1) * 32) {
                    let p = small.get_pixel(x as u32, y as u32);
                    for c in 0..3 {
                        let v = f32::from(p[c]) / 255.0;
                        sum[c] += v;
                        sq[c] += v * v;
                    }
                }
            }
            let base = 64 + (cy * 2 + cx) * 6;
            for c in 0..3 {
                let mean = sum[c] / count;
                let var = (sq[c] / count - mean * mean).max(0.0);
                feat[base + c] = mean;
                feat[base + 3 + c] = var.sqrt();
            }
        }
    }

    // 3. 8-sector radial silhouette profile (offset 88)
    let mask = extract_silhouette_mask(&small, 0.08);
    let (mut sx, mut sy, mut fg) = (0.0_f32, 0.0_f32, 0.0_f32);
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                sx += x as f32;
                sy += y as f32;
                fg += 1.0;
            }
        }
    }
    if fg > 1.0 {
        let cx = sx / fg;
        let cy = sy / fg;
        for y in 0..h {
            for x in 0..w {
                if !mask[y * w + x] {
                    continue;
                }
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let r = (dx * dx + dy * dy).sqrt() / 32.0;
                let ang = dy.atan2(dx) + std::f32::consts::PI;
                let sec = ((ang / std::f32::consts::TAU) * 8.0).floor() as usize % 8;
                feat[88 + sec] = feat[88 + sec].max(r);
            }
        }
    }

    // L2 normalize each sub-block before concatenating so shape/color/HOG balance cleanly
    normalize_slice(&mut feat[0..64]);
    normalize_slice(&mut feat[64..88]);
    normalize_slice(&mut feat[88..96]);
    normalize_slice(&mut feat);
    feat
}

fn normalize_slice(s: &mut [f32]) {
    let norm = s.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for v in s.iter_mut() {
            *v /= norm;
        }
    }
}

/// Configuration for optional opt-in Tier 3 external provider-neutral multimodal critic.
/// Offline by default (`allow_external_upload = false`) so private references are never sent without consent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalCriticConfig {
    pub provider_name: String,
    pub endpoint_url: String,
    pub model_name: String,
    pub allow_external_upload: bool,
    pub max_crop_px: u32,
}

impl Default for ExternalCriticConfig {
    fn default() -> Self {
        Self {
            provider_name: "openai_compatible".into(),
            endpoint_url: String::new(),
            model_name: String::new(),
            allow_external_upload: false,
            max_crop_px: 512,
        }
    }
}

/// Structured defect item parsed from a Tier 3 multimodal critic response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredCriticDefect {
    pub region: String,
    pub severity: String,
    pub confidence: f32,
    pub issue: String,
    pub suggested_dsl: Option<String>,
}

/// Parse a provider-neutral JSON critic payload into `CriticFeedback`.
pub fn parse_critic_json(
    raw_json: &str,
    estimated_tokens: usize,
    latency_ms: f64,
) -> BleshyResult<CriticFeedback> {
    let val: serde_json::Value = serde_json::from_str(raw_json).map_err(|e| {
        BleshyError::new(
            ErrorCode::SerializationError,
            format!("invalid critic JSON payload: {e}"),
        )
    })?;
    let score = val
        .get("score")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    let observations: Vec<String> = val
        .get("observations")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let suggested_actions: Vec<String> = val
        .get("suggested_actions")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(CriticFeedback {
        score,
        observations,
        suggested_actions,
        estimated_tokens,
        latency_ms,
    })
}

/// Deterministic fallback critic that enforces opt-in privacy policy and generates structured critiques locally.
#[derive(Debug, Clone)]
pub struct GuardedCriticAdapter {
    pub config: ExternalCriticConfig,
}

impl GuardedCriticAdapter {
    pub fn check_upload_permission(&self) -> BleshyResult<()> {
        if !self.config.allow_external_upload {
            return Err(BleshyError::security(
                "external multimodal critic upload is disabled (allow_external_upload=false)",
            )
            .with_remediation("explicitly set allow_external_upload=true to send reference crops to an external provider"));
        }
        if !self.config.endpoint_url.starts_with("https://") {
            return Err(BleshyError::security(
                "external critic endpoint must use https://",
            ));
        }
        Ok(())
    }
}

impl MultimodalCritic for GuardedCriticAdapter {
    fn critique(
        &self,
        _rendered: &RgbaImage,
        goal_summary: &str,
        tier1_notes: &[String],
    ) -> CriticFeedback {
        let mut obs = tier1_notes.to_vec();
        if !self.config.allow_external_upload {
            obs.push(format!(
                "Offline guarded critic active for '{goal_summary}' (external upload disabled by policy)"
            ));
        }
        let suggested = map_notes_to_dsl_hints(tier1_notes);
        CriticFeedback {
            score: if tier1_notes.is_empty() { 0.90 } else { 0.65 },
            observations: obs,
            suggested_actions: suggested,
            estimated_tokens: 0,
            latency_ms: 0.1,
        }
    }
}

/// Deterministically map Tier 1 evaluation findings into executable Bleshy DSL / command hints.
#[must_use]
pub fn map_tier1_to_dsl_corrections(eval: &Tier1Evaluation, target_alias: &str) -> Vec<String> {
    let mut dsl_steps = Vec::new();
    for action in &eval.suggested_actions {
        match action.as_str() {
            "reframe_or_scale_subject" => {
                dsl_steps.push("frame three_quarter".into());
            }
            "adjust_aspect_proportions" => {
                if eval.observed_aspect_ratio > 1.15 {
                    dsl_steps.push(format!("{target_alias} | scale 0.88 1.12 1.0"));
                } else {
                    dsl_steps.push(format!("{target_alias} | scale 1.12 0.88 1.0"));
                }
            }
            "adjust_base_color" | "adjust_material_palette" => {
                dsl_steps.push(format!("{target_alias} | color #7A828E"));
            }
            "refine_surface_detail" => {
                dsl_steps.push(format!("{target_alias} | subdivide 1 | smooth 1"));
            }
            _ => {}
        }
    }
    dsl_steps
}

fn map_notes_to_dsl_hints(notes: &[String]) -> Vec<String> {
    let mut hints = Vec::new();
    for n in notes {
        let low = n.to_lowercase();
        if low.contains("lighter") {
            hints.push("darken_base_color".into());
        } else if low.contains("darker") {
            hints.push("brighten_base_color".into());
        } else if low.contains("silhouette") || low.contains("aspect") {
            hints.push("adjust_silhouette_scale".into());
        }
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn rect_img(w: u32, h: u32, rw: u32, rh: u32, col: [u8; 4]) -> RgbaImage {
        let mut img = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
        let x0 = (w - rw) / 2;
        let y0 = (h - rh) / 2;
        for y in y0..(y0 + rh).min(h) {
            for x in x0..(x0 + rw).min(w) {
                img.put_pixel(x, y, Rgba(col));
            }
        }
        img
    }

    #[test]
    fn local_tier2_embedding_ranks_closer_image_higher_and_caches() {
        let eval = LocalVisualEmbeddingEvaluator::default();
        let ref_img = rect_img(64, 64, 40, 24, [200, 60, 60, 255]);
        let close_img = rect_img(64, 64, 38, 24, [190, 70, 65, 255]);
        let far_img = rect_img(64, 64, 16, 48, [30, 180, 220, 255]);

        let (sim_close, _) = eval.score_similarity(&close_img, Some(&ref_img));
        let (sim_far, _) = eval.score_similarity(&far_img, Some(&ref_img));
        assert!(
            sim_close > sim_far + 0.08,
            "closer render ({sim_close:.3}) must score meaningfully above far render ({sim_far:.3})"
        );
        assert_eq!(eval.cache_len(), 3);
        // Second call hits cache without adding entries
        let _ = eval.score_similarity(&close_img, Some(&ref_img));
        assert_eq!(eval.cache_len(), 3);
    }

    #[test]
    fn guarded_critic_blocks_upload_by_default_and_parses_structured_json() {
        let adapter = GuardedCriticAdapter {
            config: ExternalCriticConfig::default(),
        };
        assert!(adapter.check_upload_permission().is_err());

        let parsed = parse_critic_json(
            r#"{"score":0.82,"observations":["Jacket slightly too bright"],"suggested_actions":["adjust_base_color"]}"#,
            320,
            45.0,
        )
        .unwrap();
        assert!((parsed.score - 0.82).abs() < 1e-6);
        assert_eq!(parsed.estimated_tokens, 320);
        assert_eq!(parsed.suggested_actions, vec!["adjust_base_color"]);
    }
}
