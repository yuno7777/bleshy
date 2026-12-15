//! Minimal, stable architectural boundaries for post-Milestone-I subsystems
//! (neural 3D workers, multimodal visual critics, semantic modellers, rigging/animation,
//! and workflow nodes). No speculative implementations are included in Milestone I.

use crate::error::BleshyResult;
use crate::ids::ObjectId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Request payload for an isolated out-of-process neural 3D generator worker (Milestone II+).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralGenerationRequest {
    pub provider: String,
    pub prompt: Option<String>,
    pub reference_image: Option<PathBuf>,
    pub target_poly_budget: usize,
    pub seed: u64,
    pub part_decomposition: bool,
}

/// Output artifact metadata produced by an external neural worker before untrusted ingestion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeuralGenerationArtifact {
    pub mesh_path: PathBuf,
    pub format: String,
    pub model_id: String,
    pub license: String,
    pub duration_ms: f64,
}

/// Future trait boundary for replaceable, optional pretrained neural 3D generators.
pub trait NeuralGeneratorProvider: Send + Sync {
    fn provider_id(&self) -> &str;
    fn generate(&self, request: &NeuralGenerationRequest)
    -> BleshyResult<NeuralGenerationArtifact>;
}

/// Critique observation emitted by a future vision encoder or multimodal LLM critic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualCritiqueFinding {
    pub region: String,
    pub severity: String,
    pub summary: String,
    pub suggested_commands: Vec<serde_json::Value>,
}

/// Future trait boundary for external visual critics consuming Bleshy diagnostic passes.
pub trait VisualCriticProvider: Send + Sync {
    fn critic_id(&self) -> &str;
    fn evaluate_images(
        &self,
        rendered_paths: &[PathBuf],
        reference_paths: &[PathBuf],
    ) -> BleshyResult<Vec<VisualCritiqueFinding>>;
}

/// Future trait boundary for high-level semantic modeling recipes emitting typed commands.
pub trait SemanticModellerHook: Send + Sync {
    fn recipe_name(&self) -> &str;
    fn synthesize_commands(
        &self,
        params: &serde_json::Value,
    ) -> BleshyResult<Vec<serde_json::Value>>;
}

/// Future attachment metadata hook for skeletal rigging and animation tracks (Milestone II+).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RiggingExtensionStub {
    pub skeleton_id: Option<String>,
    pub bound_object: Option<ObjectId>,
    pub joint_count: u32,
}

/// Future composable workflow node contract.
pub trait WorkflowNode: Send + Sync {
    fn node_type(&self) -> &str;
    fn execute(&self, input: serde_json::Value) -> BleshyResult<serde_json::Value>;
}
