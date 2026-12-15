//! Mesh representations, half-edge topology analysis, MikkTSpace-compatible tangent space,
//! UV parameterisation & MaxRects atlas packing, QEM decimation, and mesh statistics.

#![forbid(unsafe_code)]

pub mod decimate;
pub mod editable;
pub mod render_mesh;
pub mod uv;

pub use decimate::{DecimateOptions, DecimateReport, decimate_qem};
pub use editable::{
    EdgeClassification, EditFace, EditVertex, EditableMesh, HalfEdge, HalfEdgeTopology,
};
pub use render_mesh::{GpuVertex, MeshStats, RenderMesh, Submesh};
pub use uv::{
    AtlasPackReport, UvProjection, UvTransform, detect_uv_overlaps, pack_uv_atlas, project_uvs,
    transform_uvs, unwrap_angle_charts,
};
