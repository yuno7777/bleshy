//! Core foundational types, stable identifiers, resource budgets, error envelopes,
//! cancellation primitives, and future subsystem boundary traits for Bleshy.

#![forbid(unsafe_code)]

pub mod boundaries;
pub mod budgets;
pub mod cancellation;
pub mod conventions;
pub mod error;
pub mod ids;

pub use budgets::ResourceBudgets;
pub use cancellation::CancellationToken;
pub use conventions::{
    ColorSpace, CoordinateSystem, ExecutionMetrics, FORMAT_VERSION, QualityPreset, TextureRole,
};
pub use error::{BleshyError, BleshyResult, ErrorCode};
pub use ids::{
    AssetId, CheckpointId, MaterialId, MeshId, ObjectId, OperationId, RevisionId, SceneId,
    TextureId,
};

pub mod profile;
pub use profile::GenerationProfile;
