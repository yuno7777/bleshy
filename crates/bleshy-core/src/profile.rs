//! Shared quality levels and per-operation resource ceilings.
use serde::{Deserialize, Serialize};
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationProfile {
    Draft,
    Lightweight,
    #[default]
    Standard,
    High,
    Studio,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProfileLimits {
    pub triangles: usize,
    pub parts: usize,
    pub texture_side: u32,
    pub bevel_segments: u32,
    pub passes: u8,
    pub time_ms: u64,
    pub memory_bytes: usize,
    pub reference_bytes: u64,
}
impl GenerationProfile {
    pub const ALL: [Self; 5] = [
        Self::Draft,
        Self::Lightweight,
        Self::Standard,
        Self::High,
        Self::Studio,
    ];
    pub fn description(self) -> &'static str {
        [
            "Block out scale and placement",
            "Simplify shapes and small details",
            "Balance detail and speed",
            "Add surface detail and refine edges",
            "Use the finest practical surface treatment",
        ][self as usize]
    }
    pub fn limits(self) -> ProfileLimits {
        let i = self as usize;
        ProfileLimits {
            triangles: [12000, 30000, 100000, 180000, 300000][i],
            parts: [320, 512, 768, 896, 1024][i],
            texture_side: [0, 32, 128, 256, 512][i],
            bevel_segments: [0, 1, 2, 3, 4][i],
            passes: [0, 0, 1, 2, 3][i],
            time_ms: [2000, 4000, 8000, 15000, 30000][i],
            memory_bytes: [8, 16, 32, 64, 128][i] * 1024 * 1024,
            reference_bytes: [1, 4, 12, 24, 48][i] * 1024 * 1024,
        }
    }
}
