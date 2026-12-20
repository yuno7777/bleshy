//! Native Rust geometry engine: 21 parametric primitives, curves & surfaces, editable
//! modeling operations, non-destructive modifier stack, Catmull-Clark/Loop/Taubin subdivision
//! & smoothing, SDF + Dual Contouring / Marching Tetrahedra extraction, BSP+SDF CSG booleans,
//! and geometry validation & repair.

#![forbid(unsafe_code)]

pub mod boolean;
pub mod curves;
pub mod grammars;
pub mod modeling;
pub mod modifiers;
pub mod organic;
pub mod primitives;
pub mod recipes;
pub mod sculpt;
pub mod sdf;
pub mod selectors;
pub mod semantic_compiler;
pub mod spatial_reasoning;
pub mod subdivision;
pub mod validation;

pub use boolean::{
    BooleanOp, BooleanOptions, BooleanReport, BooleanTree, execute_boolean, execute_boolean_tree,
};
pub use curves::{
    Curve3D, CurveFrame, extrude_polygon_2d, loft_profiles, parametric_patch, revolve_profile,
    ribbon_along_curve, rotation_minimizing_frames, sweep_profile, tube_along_curve,
};
pub use grammars::{
    ArchStructureSpec, BotanicalTreeOutput, BotanicalTreeSpec, DetailFeatureSpec, DetailPlanReport,
    DetailPlanner, RoofStyle, TerrainPatchSpec, generate_architectural_structure,
    generate_bevelled_panel, generate_botanical_tree, generate_terrain_patch,
};
pub use modeling::*;
pub use modifiers::{Modifier, ModifierEntry, ModifierStack};
pub use organic::{
    AnatomicalHeadParams, BodyColliderEllipsoid, ClothPanelSpec, HairClumpSpec, HandParams,
    HumanoidBodyParams, ScalpHairParams, build_outward_ellipsoid, build_outward_iris_disc,
    count_cloth_body_penetrations, generate_articulated_hand, generate_draped_cloth_panel,
    generate_hair_cards, generate_hair_clumps, generate_scalp_capped_hair,
    generate_skeleton_guided_body, generate_stylised_head, project_outside_ellipsoid,
    resolve_cloth_body_penetrations,
};
pub use primitives::{PrimitiveSpec, generate_primitive};
pub use recipes::{RecipePart, RecipeSpec, generate_recipe};
pub use sculpt::{
    BrushFalloff, FfdLattice, RetopoReport, SculptBrushKind, SculptStroke, SculptUndoDelta,
    adaptive_subdivide_by_curvature, apply_sculpt_stroke, quad_dominant_retopologize,
};
pub use sdf::{
    SdfExtractMethod, SdfExtractOptions, SdfExtractStats, SdfNode, extract_sdf_mesh,
    extract_sdf_mesh_with_stats,
};
pub use selectors::{SelectionResult, SemanticSelector, evaluate_selector};
pub use semantic_compiler::{
    AssetCategory, CompiledSemanticAsset, ConflictPolicy, ConstraintDiagnostic,
    ConstructionKnowledgeEntry, ContactFrame, ContactRelation, ContactSolverConfig,
    DetailQualityTier, FlushAlignment, SemanticAssetSpec, SemanticPartSpec, SpatialConstraint,
    StyleProfile, SurfaceSide, compile_semantic_asset, construction_knowledge_library,
    contact_displacement, solve_spatial_constraints, support_extents, validate_contact_offset,
    validate_contact_tolerance,
};
pub use spatial_reasoning::{
    BoundaryHoleCluster, CraftsmanshipReport, CrossSectionSlice, OrientedBoundingBox,
    PartContactEdge, aabb_signed_clearance, analyze_assembly_craftsmanship,
    build_world_visibility_bvh, compute_cross_section, compute_obb, detect_world_boundary_holes,
    estimate_min_wall_thickness, is_point_occluded_from_camera, meshes_strictly_intersect,
};
pub use subdivision::{
    catmull_clark, loop_subdivide, smooth_feature_aware, smooth_laplacian, smooth_taubin,
};
pub use validation::{
    DefectKind, GeometryCertificate, GeometryDefect, RepairOptions, RepairReport,
    SurfaceErrorReport, SurfaceTopologyClass, ValidationReport, certify_mesh,
    decimate_bounded_surface_error, measure_surface_error, repair_mesh, validate_mesh,
};
