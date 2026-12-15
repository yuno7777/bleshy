//! Agent efficiency telemetry tracking (Section 6.5): command counts, serialized bytes,
//! estimated token footprint, failure/corrective rates, and execution time.

use serde::{Deserialize, Serialize};

/// Baseline measurements for agent interaction efficiency.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentTelemetry {
    pub total_commands: usize,
    pub failed_commands: usize,
    pub corrective_commands: usize,
    pub total_command_bytes: usize,
    pub total_response_bytes: usize,
    pub total_duration_ms: f64,
    pub geometry_triangles_modified: usize,
}

impl AgentTelemetry {
    pub fn record_command(
        &mut self,
        command_bytes: usize,
        response_bytes: usize,
        duration_ms: f64,
        ok: bool,
        is_corrective: bool,
        triangles_touched: usize,
    ) {
        self.total_commands += 1;
        if !ok {
            self.failed_commands += 1;
        }
        if is_corrective {
            self.corrective_commands += 1;
        }
        self.total_command_bytes += command_bytes;
        self.total_response_bytes += response_bytes;
        self.total_duration_ms += duration_ms;
        self.geometry_triangles_modified += triangles_touched;
    }

    /// Conservative token estimate (`bytes / 4`) for serialized command + response payloads.
    #[must_use]
    pub fn estimated_tokens(&self) -> usize {
        (self.total_command_bytes + self.total_response_bytes).div_ceil(4)
    }

    #[must_use]
    pub fn failure_rate(&self) -> f64 {
        if self.total_commands == 0 {
            0.0
        } else {
            self.failed_commands as f64 / self.total_commands as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::color_analysis::analyze_region_color;
    use crate::visual::compare_images;
    use image::{Rgba, RgbaImage};

    #[test]
    fn color_analysis_detects_lighter_render_and_visual_metrics_work() {
        let ref_img = RgbaImage::from_pixel(64, 64, Rgba([0x24, 0x26, 0x2B, 255]));
        let obs_img = RgbaImage::from_pixel(64, 64, Rgba([0x68, 0x6B, 0x73, 255]));
        let rep = analyze_region_color("jacket", &ref_img, &obs_img, None, 2);
        assert_eq!(rep.region, "jacket");
        assert!(rep.lightness_delta_lab > 20.0);
        assert!(
            rep.suggested_operations
                .contains(&"adjust_base_color".to_string())
        );

        let same = compare_images(&ref_img, &ref_img);
        assert!(same.rmse < 1e-6);
        assert!(same.ssim > 0.999);
        assert!((same.silhouette_iou - 1.0).abs() < 1e-5);
    }
}
