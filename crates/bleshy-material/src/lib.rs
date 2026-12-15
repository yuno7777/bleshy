//! Decoupled material definitions & instances, detailed colouring, composable material
//! layers, typed procedural `MaterialGraph` (CPU evaluator + WGSL codegen), and 22 presets.

#![forbid(unsafe_code)]

pub mod coloring;
pub mod graph;
pub mod material;
pub mod presets;

pub use coloring::{
    BlendMode, ColorRamp, ColorSource, ColorStop, EvaluatedSurface, LayerMask, MaterialLayer,
    MaterialLayerStack, SurfaceEvalContext,
};
pub use graph::{
    GraphEdge, GraphNode, GraphNodeKind, GraphOutputs, MaterialGraph, PatternKind, PortType,
};
pub use material::{
    AlphaMode, MaterialDefinition, MaterialExtensions, MaterialInstance, MaterialLibrary,
    MaterialOverrides, ShadingModel, TextureSlots, ToonParams,
};
pub use presets::{MaterialPresetKind, PresetInfo, build_preset_material, list_presets};
