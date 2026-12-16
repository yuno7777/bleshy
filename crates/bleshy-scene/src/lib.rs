//! Scene graph with parent-child hierarchy, dirty world-transform propagation, shared
//! copy-on-write assets, instancing, cameras & inspection viewpoints, lighting presets,
//! and transactional undo/redo/checkpoint history.

#![forbid(unsafe_code)]

pub mod camera;
pub mod history;
pub mod light;
pub mod rig;
pub mod scene;

pub use camera::{Camera, CameraProjection, InspectionView};
pub use history::{HistoryEntry, SceneDelta, SceneHistory};
pub use light::{EnvironmentLight, Light, LightKind, LightingPreset, build_lighting_preset};
pub use rig::{
    AnimationClip, AnimationTrack, Bone, Skeleton, SkinBinding, SkinValidationReport,
    apply_linear_blend_skinning,
};
pub use scene::{MeshAsset, Scene, SceneObject};
