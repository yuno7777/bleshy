//! Deterministic visual evaluation foundations, reference-driven CIE Lab/Delta-E 2000
//! colour analysis, golden-image regression utilities, and agent efficiency telemetry.

#![forbid(unsafe_code)]

pub mod color_analysis;
pub mod evaluators;
pub mod multiview;
pub mod refinement;
pub mod telemetry;
pub mod visual;

pub use color_analysis::{
    ColorAnalysisReport, ColorCluster, ReferenceDescriptor, analyze_region_color,
    extract_reference_descriptor,
};
pub use evaluators::{
    ExternalCriticConfig, GuardedCriticAdapter, LocalVisualEmbeddingEvaluator,
    StructuredCriticDefect, VisualEmbedding, hash_image_content, map_tier1_to_dsl_corrections,
    parse_critic_json,
};
pub use multiview::{ViewVisualMetrics, analyze_view_image, paint_view_status_bar, save_rgba_png};
pub use refinement::{
    CriticFeedback, MultimodalCritic, RefinementGoal, RefinementLoop, RefinementProfile,
    RefinementReport, RefinementStepRecord, Tier1Evaluation, VisionEmbeddingEvaluator,
    evaluate_tier1,
};
pub use telemetry::AgentTelemetry;
pub use visual::{
    Bbox2D, ImageStats, VisualCompareReport, VisualRegressionThresholds, assert_visual_regression,
    compare_images, compare_images_with_masks, compute_mask_iou, crop_image,
    extract_silhouette_mask, load_rgba_image, resize_image, save_difference_heatmap,
};
