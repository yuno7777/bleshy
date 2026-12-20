//! Semantic Construction Knowledge Library, Typed Asset Compiler & Bounded Numerical Constraint Solver.
//!
//! Compensates for weak LLM modelling skills by encoding architectural/anatomical/product
//! construction knowledge, attachment frames, spatial constraints (grounding, contact,
//! symmetry, clearance, non-penetration, proportion), and detail budgets directly inside
//! the Rust engine.

use crate::organic::{
    AnatomicalHeadParams, ClothPanelSpec, HairClumpSpec, HandParams, generate_articulated_hand,
    generate_draped_cloth_panel, generate_hair_clumps, generate_stylised_head,
};
use crate::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use crate::recipes::{RecipePart, RecipeSpec, generate_recipe};
use bleshy_core::{BleshyError, BleshyResult, ResourceBudgets};
use bleshy_math::{Aabb, Mat4, Quat, Transform, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Cardinal surface face used by semantic contact constraints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceSide {
    #[serde(alias = "right", alias = "+x")]
    PosX,
    #[serde(alias = "left", alias = "-x")]
    NegX,
    #[serde(alias = "top", alias = "+y")]
    PosY,
    #[serde(alias = "bottom", alias = "-y")]
    NegY,
    #[serde(alias = "front", alias = "+z")]
    PosZ,
    #[serde(alias = "back", alias = "-z")]
    NegZ,
}

impl SurfaceSide {
    /// Outward unit normal in the reference frame.
    #[must_use]
    pub const fn normal(self) -> Vec3 {
        match self {
            Self::PosX => Vec3::X,
            Self::NegX => Vec3::NEG_X,
            Self::PosY => Vec3::Y,
            Self::NegY => Vec3::NEG_Y,
            Self::PosZ => Vec3::Z,
            Self::NegZ => Vec3::NEG_Z,
        }
    }

    /// Opposite surface side.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::PosX => Self::NegX,
            Self::NegX => Self::PosX,
            Self::PosY => Self::NegY,
            Self::NegY => Self::PosY,
            Self::PosZ => Self::NegZ,
            Self::NegZ => Self::PosZ,
        }
    }

    /// Parse a human/DSL surface side keyword (`pos_z`, `front`, `+z`, etc.).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pos_x" | "right" | "+x" => Some(Self::PosX),
            "neg_x" | "left" | "-x" => Some(Self::NegX),
            "pos_y" | "top" | "+y" => Some(Self::PosY),
            "neg_y" | "bottom" | "-y" => Some(Self::NegY),
            "pos_z" | "front" | "+z" => Some(Self::PosZ),
            "neg_z" | "back" | "-z" => Some(Self::NegZ),
            _ => None,
        }
    }
}

/// Alignment mode for `flush_to` surface-contact constraints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlushAlignment {
    /// Subject's opposing face abuts target's face (adjacent without clipping).
    #[default]
    Against,
    /// Subject's matching face aligns coplanar with target's face.
    Coplanar,
}

/// Reference coordinate frame for evaluating surface normals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactFrame {
    #[default]
    World,
    TargetLocal,
}

/// Semantic contact relation kind exposed through shared commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactRelation {
    RestsOn,
    FlushTo,
}

/// Policy controlling how the contact solver handles detected conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Solve valid non-conflicting components and roll back conflicting objects while reporting diagnostics.
    #[default]
    PreserveConflicting,
    /// Reject the entire solve or triggering edit atomically if any conflict is detected.
    Reject,
}

/// Configurable tolerance, iteration ceiling, auto-resolve toggle, and conflict policy
/// shared by scene-graph contact constraint resolution.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ContactSolverConfig {
    #[serde(default = "default_contact_tolerance")]
    pub tolerance: f32,
    #[serde(default = "default_contact_max_iterations")]
    pub max_iterations: usize,
    #[serde(default = "d_true")]
    pub auto_resolve: bool,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
}

const fn default_contact_tolerance() -> f32 {
    1e-3
}

const fn default_contact_max_iterations() -> usize {
    32
}

impl Default for ContactSolverConfig {
    fn default() -> Self {
        Self {
            tolerance: default_contact_tolerance(),
            max_iterations: default_contact_max_iterations(),
            auto_resolve: true,
            conflict_policy: ConflictPolicy::PreserveConflicting,
        }
    }
}

impl ContactSolverConfig {
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> BleshyResult<()> {
        validate_contact_tolerance(self.tolerance)?;
        if !(1..=128).contains(&self.max_iterations) {
            return Err(BleshyError::invalid_param(
                "max_iterations",
                "contact solver max_iterations must be in 1..=128",
            ));
        }
        Ok(())
    }
}

/// Validate a surface-contact residual tolerance in meters (`1e-6..=1.0`).
pub fn validate_contact_tolerance(tolerance: f32) -> BleshyResult<()> {
    if !tolerance.is_finite() || !(1e-6..=1.0).contains(&tolerance) {
        return Err(BleshyError::invalid_param(
            "tolerance",
            "contact tolerance must be finite and in 1e-6..=1.0 meters",
        ));
    }
    Ok(())
}

/// Validate a signed surface-contact offset in meters (`-100.0..=100.0`).
pub fn validate_contact_offset(offset: f32) -> BleshyResult<()> {
    if !offset.is_finite() || !(-100.0..=100.0).contains(&offset) {
        return Err(BleshyError::invalid_param(
            "offset",
            "contact offset must be finite and in -100.0..=100.0 meters",
        ));
    }
    Ok(())
}

/// Compute exact `(min_proj, max_proj)` of transformed vertex positions along `unit_axis`.
/// Uses affine linearity `(M * v) · n = v · (M_3x3^T * n) + t · n` so rotated cylinders,
/// spheres, and non-uniformly scaled meshes yield exact surface extents with one dot product per vertex.
#[must_use]
pub fn support_extents(
    positions: &[Vec3],
    world_matrix: Mat4,
    unit_axis: Vec3,
) -> Option<(f32, f32)> {
    if positions.is_empty() || unit_axis.length_squared() < 1e-12 {
        return None;
    }
    let local_axis = Vec3::new(
        world_matrix.x_axis.truncate().dot(unit_axis),
        world_matrix.y_axis.truncate().dot(unit_axis),
        world_matrix.z_axis.truncate().dot(unit_axis),
    );
    let t_proj = world_matrix.w_axis.truncate().dot(unit_axis);
    let mut min_p = f32::INFINITY;
    let mut max_p = f32::NEG_INFINITY;
    for &v in positions {
        let p = v.dot(local_axis) + t_proj;
        if p.is_finite() {
            min_p = min_p.min(p);
            max_p = max_p.max(p);
        }
    }
    if min_p.is_finite() && max_p.is_finite() {
        Some((min_p, max_p))
    } else {
        None
    }
}

/// Compute signed displacement along a unit outward normal to satisfy a surface-contact relation.
#[inline]
#[must_use]
pub fn contact_displacement(
    target_max: f32,
    subject_min: f32,
    subject_max: f32,
    alignment: FlushAlignment,
    offset: f32,
) -> f32 {
    let desired = target_max + offset;
    match alignment {
        FlushAlignment::Against => desired - subject_min,
        FlushAlignment::Coplanar => desired - subject_max,
    }
}

/// High-level asset category guiding construction rules and defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetCategory {
    CharacterBust,
    CharacterFullBody,
    HardSurfaceProduct,
    MechanicalRobot,
    Vehicle,
    Architecture,
    Vegetation,
    OrganicCreature,
    EnvironmentProp,
}

/// Artistic style profile controlling silhouette ratios, surface smoothness, and shading defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleProfile {
    #[default]
    RealisticPbr,
    StylisedAnime,
    StylisedPainterly,
    IndustrialCad,
}

/// Quality / polygon budget tier (drives detail allocation rather than hardcoded triangle counts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailQualityTier {
    Low,
    #[default]
    Medium,
    High,
}

impl DetailQualityTier {
    #[must_use]
    pub const fn default_triangle_budget(self) -> usize {
        match self {
            Self::Low => 4_000,
            Self::Medium => 18_000,
            Self::High => 50_000,
        }
    }

    #[must_use]
    pub const fn detail_rank_threshold(self) -> f32 {
        match self {
            Self::Low => 0.65,
            Self::Medium => 0.35,
            Self::High => 0.10,
        }
    }
}

/// Named spatial constraint enforced by the bounded numerical constraint solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpatialConstraint {
    /// Keep assembly or named part resting cleanly on the ground plane (`y_min == ground_y`).
    GroundContact {
        part: String,
        #[serde(default)]
        ground_y: f32,
        #[serde(default = "d_true")]
        hard: bool,
    },
    /// Attach `child` so its anchor aligns onto `parent`'s local socket offset (with optional clearance).
    AttachSocket {
        parent: String,
        child: String,
        /// Fractional anchor on parent AABB `[-1, 1]^3` (e.g. `[0, 1, 0]` = top center).
        parent_anchor: [f32; 3],
        /// Fractional anchor on child AABB `[-1, 1]^3` (e.g. `[0, -1, 0]` = bottom center).
        child_anchor: [f32; 3],
        #[serde(default)]
        offset: [f32; 3],
        #[serde(default = "d_true")]
        hard: bool,
    },
    /// Enforce non-penetration / minimum clearance between two distinct parts.
    MinClearance {
        part_a: String,
        part_b: String,
        min_gap: f32,
        #[serde(default)]
        hard: bool,
    },
    /// Enforce bilateral symmetry (`left.x == -right.x`, same y/z) for paired parts.
    BilateralSymmetry {
        left_part: String,
        right_part: String,
        #[serde(default = "d_true")]
        hard: bool,
    },
    /// Enforce target aspect ratio `width / height` within tolerance.
    AspectRatio {
        part: String,
        target_w_over_h: f32,
        tolerance: f32,
    },
    /// Maintain vertical resting contact of `part`'s bottom surface onto `support`'s top surface.
    RestsOn {
        part: String,
        support: String,
        #[serde(default)]
        offset: f32,
        #[serde(default)]
        tolerance: Option<f32>,
        #[serde(default = "d_true")]
        hard: bool,
    },
    /// Maintain flush alignment of `part` against or coplanar with `target`'s specified `side`.
    FlushTo {
        part: String,
        target: String,
        side: SurfaceSide,
        #[serde(default)]
        alignment: FlushAlignment,
        #[serde(default)]
        offset: f32,
        #[serde(default)]
        tolerance: Option<f32>,
        #[serde(default = "d_true")]
        hard: bool,
    },
}

fn d_true() -> bool {
    true
}

/// Semantic part specification inside a `SemanticAssetSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "builder", rename_all = "snake_case")]
pub enum SemanticPartSpec {
    Primitive {
        name: String,
        spec: PrimitiveSpec,
        #[serde(default)]
        transform: Transform,
        #[serde(default = "d_mat")]
        material: String,
        #[serde(default)]
        intentional_open_surface: bool,
    },
    Recipe {
        prefix: String,
        spec: RecipeSpec,
        #[serde(default)]
        transform: Transform,
    },
    StylisedHead {
        prefix: String,
        #[serde(default)]
        params: AnatomicalHeadParams,
        #[serde(default)]
        transform: Transform,
    },
    ArticulatedHand {
        prefix: String,
        #[serde(default)]
        params: HandParams,
        #[serde(default)]
        transform: Transform,
    },
    HairClumps {
        prefix: String,
        clumps: Vec<HairClumpSpec>,
        #[serde(default)]
        transform: Transform,
    },
    DrapedCloth {
        spec: ClothPanelSpec,
        #[serde(default)]
        transform: Transform,
        #[serde(default = "d_cloth_mat")]
        material: String,
    },
}

fn d_mat() -> String {
    "painted_metal".into()
}
fn d_cloth_mat() -> String {
    "cotton".into()
}

/// Complete typed semantic asset specification compiled into editable parts + solved constraints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticAssetSpec {
    pub name: String,
    pub category: AssetCategory,
    #[serde(default)]
    pub style: StyleProfile,
    #[serde(default)]
    pub quality: DetailQualityTier,
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub target_height: Option<f32>,
    #[serde(default)]
    pub max_triangles: Option<usize>,
    pub parts: Vec<SemanticPartSpec>,
    #[serde(default)]
    pub constraints: Vec<SpatialConstraint>,
}

/// Diagnostic emitted by the bounded constraint solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstraintDiagnostic {
    pub constraint_index: usize,
    pub hard: bool,
    pub satisfied: bool,
    pub residual: f32,
    pub message: String,
    pub suggested_fix: Option<String>,
}

/// Result of compiling and constraint-solving a `SemanticAssetSpec`.
#[derive(Debug, Clone)]
pub struct CompiledSemanticAsset {
    pub name: String,
    pub parts: Vec<RecipePart>,
    pub iterations_used: usize,
    pub converged: bool,
    pub max_residual: f32,
    pub diagnostics: Vec<ConstraintDiagnostic>,
    pub warnings: Vec<String>,
}

/// Construction knowledge template (reusable architectural/anatomical/product prior).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstructionKnowledgeEntry {
    pub id: String,
    pub category: AssetCategory,
    pub summary: String,
    pub default_proportions: BTreeMap<String, f32>,
    pub material_roles: Vec<String>,
    pub attachment_rules: Vec<String>,
    pub common_failure_modes: Vec<String>,
}

/// Built-in versioned construction knowledge library guiding agents across unseen assets.
#[must_use]
pub fn construction_knowledge_library() -> Vec<ConstructionKnowledgeEntry> {
    vec![
        ConstructionKnowledgeEntry {
            id: "stylised_character_head".into(),
            category: AssetCategory::CharacterBust,
            summary: "Landmark-driven adult stylized head: eye-line at 48-50% height, recessed orbital sockets, multi-layer visible eyes, scalp-capped layered hair.".into(),
            default_proportions: BTreeMap::from([
                ("head_height_m".into(), 0.26),
                ("eye_line_frac".into(), 0.49),
                ("nose_base_frac".into(), 0.35),
                ("lip_line_frac".into(), 0.25),
                ("inter_ocular_eye_widths".into(), 1.0),
            ]),
            material_roles: vec!["anime_skin".into(), "anime_hair".into(), "eye_sclera".into(), "eye_iris".into()],
            attachment_rules: vec![
                "eyes seated forward of orbital floor so sclera/iris never clip behind skin".into(),
                "scalp cap covers crown before layering frontal fringe and back volume clumps".into(),
                "neck joins cranium base smoothly with clavicle flare into shoulders".into(),
            ],
            common_failure_modes: vec![
                "toon skin blowing out to pure white under excessive ambient/rim sum".into(),
                "eyeballs buried behind face surface".into(),
                "bald crown gap when hair lacks a scalp cap".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "hard_surface_enclosure_helmet".into(),
            category: AssetCategory::HardSurfaceProduct,
            summary: "Continuous primary shell with recessed visor/bezel channel, scale-proportional bevels (2-5% of minor dimension), subtle micro-normal strength (0.08-0.25), and seated fasteners.".into(),
            default_proportions: BTreeMap::from([
                ("bevel_ratio".into(), 0.035),
                ("visor_recess_ratio".into(), 0.04),
                ("normal_strength_painted".into(), 0.12),
                ("normal_strength_brushed_metal".into(), 0.25),
            ]),
            material_roles: vec!["painted_metal".into(), "brushed_steel".into(), "glass".into(), "rubber".into()],
            attachment_rules: vec![
                "visor curves proud of inner recess and flush with outer brow/cheek trim".into(),
                "fasteners seat flush on panel normal without floating".into(),
            ],
            common_failure_modes: vec![
                "outer shell occluding recessed visor".into(),
                "normal_strength >= 1.0 turning painted ceramic into noisy stucco".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "modular_architecture_structure".into(),
            category: AssetCategory::Architecture,
            summary: "Grounded stone plinth, load-bearing timber/masonry columns, framed openings (lintel + sill + jambs), overhanging pitched roof with layered eaves.".into(),
            default_proportions: BTreeMap::from([
                ("plinth_height_frac".into(), 0.12),
                ("eave_overhang_m".into(), 0.35),
                ("roof_pitch_deg".into(), 32.0),
            ]),
            material_roles: vec!["stone".into(), "wood".into(), "ceramic".into(), "glass".into()],
            attachment_rules: vec![
                "plinth rests strictly on y=0 ground plane".into(),
                "columns seat on plinth top; beams seat on column tops; roof seats on wall plate".into(),
            ],
            common_failure_modes: vec![
                "floating balconies/stairs/lanterns not attached to facade".into(),
                "z-fighting coplanar trim strips".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "organic_branching_vegetation".into(),
            category: AssetCategory::Vegetation,
            summary: "Tapered flared root trunk, recursive secondary boughs with Fibonacci phyllotaxis angles, and instanced foliage clusters rather than brute-force single-leaf geometry.".into(),
            default_proportions: BTreeMap::from([
                ("branch_radius_ratio".into(), 0.62),
                ("branch_length_ratio".into(), 0.68),
                ("golden_angle_deg".into(), 137.5),
            ]),
            material_roles: vec!["wood".into(), "foliage".into()],
            attachment_rules: vec![
                "child branches originate inside parent radius to avoid floating gaps".into(),
                "canopy clusters anchor to terminal twig tips".into(),
            ],
            common_failure_modes: vec![
                "lollipop single sphere canopy without visible branch structure".into(),
                "polygon explosion from uninstanced leaves".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "humanoid_full_body".into(),
            category: AssetCategory::CharacterFullBody,
            summary: "7.5-head stylized adult proportions, skeleton-guided lofted torso/limbs, articulated 5-finger hands, and body-pushed layered garments.".into(),
            default_proportions: BTreeMap::from([
                ("total_height_m".into(), 1.72),
                ("head_to_body_ratio".into(), 7.4),
                ("shoulder_width_heads".into(), 2.0),
                ("cloth_clearance_m".into(), 0.008),
            ]),
            material_roles: vec!["anime_skin".into(), "anime_hair".into(), "cotton".into(), "leather".into()],
            attachment_rules: vec![
                "soles rest cleanly on y=0 ground plane".into(),
                "garments offset outward from body capsule surface to avoid skin poking through".into(),
                "hands join forearms at wrist socket without floating gaps".into(),
            ],
            common_failure_modes: vec![
                "boxy unshaped shoulders or collar floating over torso".into(),
                "bald crown gap beneath hair strands".into(),
                "coarse weave normal maps making cloth look like concrete".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "organic_quadruped_creature".into(),
            category: AssetCategory::OrganicCreature,
            summary: "Coherent spine-lofted or smooth-blended SDF anatomy with distinct cranium/jaw/snout, glossy seated eyes, horns/claws/teeth, and cylindrical/LSCM UVs.".into(),
            default_proportions: BTreeMap::from([
                ("scale_normal_strength".into(), 0.22),
                ("underbelly_contrast".into(), 0.35),
                ("eye_roughness".into(), 0.08),
            ]),
            material_roles: vec!["reptile_scales".into(), "horn".into(), "eye_iris".into()],
            attachment_rules: vec![
                "claws and feet ground cleanly at y=0".into(),
                "eyes and teeth seat into jaw/orbital recesses with outward normals".into(),
            ],
            common_failure_modes: vec![
                "planar UV projection causing horizontal texture streaking across limbs and snout".into(),
                "low-contrast monochrome scales hiding eyes and facial features".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "mechanical_articulated_robot".into(),
            category: AssetCategory::MechanicalRobot,
            summary: "Dark structural chassis skeleton with rotary joint housings, layered outer bevelled armor plates, instanced fasteners, cables, and subtle emissive accents.".into(),
            default_proportions: BTreeMap::from([
                ("armor_bevel_ratio".into(), 0.03),
                ("joint_clearance_m".into(), 0.006),
            ]),
            material_roles: vec!["brushed_steel".into(), "painted_metal".into(), "rubber".into(), "emissive".into()],
            attachment_rules: vec![
                "armor plates mount over structural frame with recessed dark seam gaps".into(),
                "repeated bolts and pistons reuse instanced geometry".into(),
            ],
            common_failure_modes: vec![
                "floating limbs disconnected from rotary joints".into(),
                "duplicate uninstanced fasteners inflating triangle counts".into(),
            ],
        },
        ConstructionKnowledgeEntry {
            id: "automotive_curved_shell".into(),
            category: AssetCategory::Vehicle,
            summary: "Continuous G1/G2 curved body panels, recessed wheel arches with seated tires resting at y=0, darkened cabin glazing, panel seam grooves, and clearcoat automotive paint.".into(),
            default_proportions: BTreeMap::from([
                ("wheelbase_ratio".into(), 0.60),
                ("clearcoat_strength".into(), 0.90),
                ("paint_roughness".into(), 0.16),
            ]),
            material_roles: vec!["painted_metal".into(), "glass".into(), "rubber".into(), "polished_steel".into()],
            attachment_rules: vec![
                "all four tires contact y=0 ground plane symmetrically".into(),
                "wheels clear wheel-arch lip without clipping fenders".into(),
            ],
            common_failure_modes: vec![
                "negative fractional powers producing NaN vertices on curved glass".into(),
                "disconnected body panels with visible silhouette gaps".into(),
            ],
        },
    ]
}

/// Compile a `SemanticAssetSpec` in coarse-to-fine stages, then run bounded numerical constraint solving.
pub fn compile_semantic_asset(
    spec: &SemanticAssetSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<CompiledSemanticAsset> {
    if spec.parts.is_empty() {
        return Err(BleshyError::invalid_param(
            "parts",
            "SemanticAssetSpec must contain at least one part",
        ));
    }

    let opts = PrimitiveOptions::default();
    let mut parts: Vec<RecipePart> = Vec::new();
    let mut warnings = Vec::new();

    for pspec in &spec.parts {
        match pspec {
            SemanticPartSpec::Primitive {
                name,
                spec: prim,
                transform,
                material,
                ..
            } => {
                let mesh = generate_primitive(prim, &opts, budgets)?;
                parts.push(RecipePart {
                    name: name.clone(),
                    mesh,
                    transform: *transform,
                    suggested_material: material.clone(),
                    region: name.clone(),
                });
            }
            SemanticPartSpec::Recipe {
                prefix,
                spec: rspec,
                transform,
            } => {
                for mut rp in generate_recipe(rspec, budgets)? {
                    rp.name = format!("{prefix}_{}", rp.name);
                    rp.transform = compose_transform(*transform, rp.transform);
                    parts.push(rp);
                }
            }
            SemanticPartSpec::StylisedHead {
                prefix,
                params,
                transform,
            } => {
                for mut rp in generate_stylised_head(params, budgets)? {
                    rp.name = format!("{prefix}_{}", rp.name);
                    rp.transform = compose_transform(*transform, rp.transform);
                    parts.push(rp);
                }
            }
            SemanticPartSpec::ArticulatedHand {
                prefix,
                params,
                transform,
            } => {
                for mut rp in generate_articulated_hand(params, budgets)? {
                    rp.name = format!("{prefix}_{}", rp.name);
                    rp.transform = compose_transform(*transform, rp.transform);
                    parts.push(rp);
                }
            }
            SemanticPartSpec::HairClumps {
                prefix,
                clumps,
                transform,
            } => {
                for mut rp in generate_hair_clumps(clumps, budgets)? {
                    rp.name = format!("{prefix}_{}", rp.name);
                    rp.transform = compose_transform(*transform, rp.transform);
                    parts.push(rp);
                }
            }
            SemanticPartSpec::DrapedCloth {
                spec: cspec,
                transform,
                material,
            } => {
                let mut rp = generate_draped_cloth_panel(cspec, budgets)?;
                rp.transform = compose_transform(*transform, rp.transform);
                rp.suggested_material = material.clone();
                parts.push(rp);
            }
        }
    }

    // Optional uniform target-height normalization before constraint solving
    if let Some(target_h) = spec.target_height
        && target_h > 1e-3
    {
        let mut total_bb = Aabb::EMPTY;
        for p in &parts {
            let bb = part_world_aabb(p);
            if !bb.is_empty() {
                total_bb.expand_point(bb.min);
                total_bb.expand_point(bb.max);
            }
        }
        let cur_h = total_bb.size().y;
        if cur_h > 1e-4 {
            let s = target_h / cur_h;
            for p in &mut parts {
                p.transform.translation *= s;
                p.transform.scale *= s;
            }
        }
    }

    // Bounded numerical constraint solver (projected damped Gauss-Seidel with rollback on divergence)
    let saved_transforms: Vec<Transform> = parts.iter().map(|p| p.transform).collect();
    let (iterations_used, converged, max_residual, diagnostics) =
        solve_spatial_constraints(&mut parts, &spec.constraints, 24, 1e-3);

    if !converged && max_residual > 2.0 {
        // Roll back if constraints are contradictory/divergent
        for (p, tf) in parts.iter_mut().zip(saved_transforms) {
            p.transform = tf;
        }
        warnings.push(format!(
            "Constraint solver diverged (max_residual={max_residual:.3}); rolled back transforms"
        ));
    }

    // Check triangle budget warning
    let budget = spec
        .max_triangles
        .unwrap_or_else(|| spec.quality.default_triangle_budget());
    let total_tris: usize = parts
        .iter()
        .map(|p| p.mesh.to_render_mesh().triangle_count())
        .sum();
    if total_tris > budget {
        warnings.push(format!(
            "Compiled semantic asset '{}' has {total_tris} tris (exceeds {:?} budget of {budget}); consider LOD decimation",
            spec.name, spec.quality
        ));
    }

    Ok(CompiledSemanticAsset {
        name: spec.name.clone(),
        parts,
        iterations_used,
        converged,
        max_residual,
        diagnostics,
        warnings,
    })
}

fn compose_transform(parent: Transform, child: Transform) -> Transform {
    Transform {
        translation: parent.translation + parent.rotation * (parent.scale * child.translation),
        rotation: (parent.rotation * child.rotation).normalize(),
        scale: parent.scale * child.scale,
    }
}

fn part_world_aabb(part: &RecipePart) -> Aabb {
    let m = part.transform.to_matrix();
    let mut bb = Aabb::EMPTY;
    for v in &part.mesh.vertices {
        let wp = (m * v.position.extend(1.0)).truncate();
        bb.expand_point(wp);
    }
    bb
}

fn anchor_point(bb: &Aabb, anchor: [f32; 3]) -> Vec3 {
    let c = bb.center();
    let he = bb.half_extents();
    Vec3::new(
        c.x + he.x * anchor[0],
        c.y + he.y * anchor[1],
        c.z + he.z * anchor[2],
    )
}

/// Projected damped Gauss-Seidel spatial constraint solver with convergence diagnostics.
pub fn solve_spatial_constraints(
    parts: &mut [RecipePart],
    constraints: &[SpatialConstraint],
    max_iters: usize,
    tol: f32,
) -> (usize, bool, f32, Vec<ConstraintDiagnostic>) {
    if constraints.is_empty() {
        return (0, true, 0.0, Vec::new());
    }

    let find_idx = |parts: &[RecipePart], name: &str| -> Option<usize> {
        parts
            .iter()
            .position(|p| p.name == name || p.name.ends_with(&format!("_{name}")))
    };

    let mut iters = 0usize;
    let mut max_res = 0.0_f32;

    for it in 1..=max_iters {
        iters = it;
        max_res = 0.0;

        for c in constraints {
            match c {
                SpatialConstraint::GroundContact { part, ground_y, .. } => {
                    if let Some(i) = find_idx(parts, part) {
                        let bb = part_world_aabb(&parts[i]);
                        let err = *ground_y - bb.min.y;
                        max_res = max_res.max(err.abs());
                        parts[i].transform.translation.y += err;
                    }
                }
                SpatialConstraint::AttachSocket {
                    parent,
                    child,
                    parent_anchor,
                    child_anchor,
                    offset,
                    ..
                } => {
                    if let (Some(pi), Some(ci)) = (find_idx(parts, parent), find_idx(parts, child))
                    {
                        let pbb = part_world_aabb(&parts[pi]);
                        let cbb = part_world_aabb(&parts[ci]);
                        let target = anchor_point(&pbb, *parent_anchor) + Vec3::from_array(*offset);
                        let cur = anchor_point(&cbb, *child_anchor);
                        let delta = target - cur;
                        max_res = max_res.max(delta.length());
                        parts[ci].transform.translation += delta * 0.85;
                    }
                }
                SpatialConstraint::MinClearance {
                    part_a,
                    part_b,
                    min_gap,
                    ..
                } => {
                    if let (Some(ai), Some(bi)) = (find_idx(parts, part_a), find_idx(parts, part_b))
                    {
                        let abb = part_world_aabb(&parts[ai]);
                        let bbb = part_world_aabb(&parts[bi]);
                        let gap = crate::spatial_reasoning::aabb_signed_clearance(&abb, &bbb);
                        if gap < *min_gap {
                            let push = *min_gap - gap;
                            max_res = max_res.max(push);
                            let dir = (bbb.center() - abb.center()).normalize_or_zero();
                            let dir = if dir.length_squared() < 1e-4 {
                                Vec3::Y
                            } else {
                                dir
                            };
                            parts[bi].transform.translation += dir * (push * 0.6);
                        }
                    }
                }
                SpatialConstraint::BilateralSymmetry {
                    left_part,
                    right_part,
                    ..
                } => {
                    if let (Some(li), Some(ri)) =
                        (find_idx(parts, left_part), find_idx(parts, right_part))
                    {
                        let lt = parts[li].transform.translation;
                        let rt = parts[ri].transform.translation;
                        let target_r = Vec3::new(-lt.x, lt.y, lt.z);
                        let delta = target_r - rt;
                        max_res = max_res.max(delta.length());
                        parts[ri].transform.translation += delta * 0.85;
                    }
                }
                SpatialConstraint::AspectRatio {
                    part,
                    target_w_over_h,
                    tolerance,
                } => {
                    if let Some(i) = find_idx(parts, part) {
                        let bb = part_world_aabb(&parts[i]);
                        let sz = bb.size();
                        if sz.y > 1e-4 {
                            let cur_ratio = sz.x / sz.y;
                            let err = (*target_w_over_h - cur_ratio).abs();
                            if err > *tolerance {
                                max_res = max_res.max(err);
                                let factor =
                                    (*target_w_over_h / cur_ratio.max(1e-4)).clamp(0.7, 1.4);
                                parts[i].transform.scale.x *= 1.0 + (factor - 1.0) * 0.5;
                            }
                        }
                    }
                }
                SpatialConstraint::RestsOn {
                    part,
                    support,
                    offset,
                    tolerance,
                    ..
                } => {
                    if let (Some(si), Some(ti)) = (find_idx(parts, part), find_idx(parts, support))
                        && si != ti
                    {
                        let s_ext = part_support_extents(&parts[si], Vec3::Y);
                        let t_ext = part_support_extents(&parts[ti], Vec3::Y);
                        if let (Some((s_min, s_max)), Some((_, t_max))) = (s_ext, t_ext) {
                            let disp = contact_displacement(
                                t_max,
                                s_min,
                                s_max,
                                FlushAlignment::Against,
                                *offset,
                            );
                            let ctol = tolerance.unwrap_or(tol);
                            if disp.abs() > ctol {
                                max_res = max_res.max(disp.abs());
                                parts[si].transform.translation.y += disp;
                            }
                        }
                    }
                }
                SpatialConstraint::FlushTo {
                    part,
                    target,
                    side,
                    alignment,
                    offset,
                    tolerance,
                    ..
                } => {
                    if let (Some(si), Some(ti)) = (find_idx(parts, part), find_idx(parts, target))
                        && si != ti
                    {
                        let normal = (parts[ti].transform.rotation.normalize() * side.normal())
                            .normalize_or_zero();
                        let normal = if normal.length_squared() < 1e-6 {
                            side.normal()
                        } else {
                            normal
                        };
                        let s_ext = part_support_extents(&parts[si], normal);
                        let t_ext = part_support_extents(&parts[ti], normal);
                        if let (Some((s_min, s_max)), Some((_, t_max))) = (s_ext, t_ext) {
                            let disp =
                                contact_displacement(t_max, s_min, s_max, *alignment, *offset);
                            let ctol = tolerance.unwrap_or(tol);
                            if disp.abs() > ctol {
                                max_res = max_res.max(disp.abs());
                                parts[si].transform.translation += normal * disp;
                            }
                        }
                    }
                }
            }
        }
        if max_res <= tol {
            break;
        }
    }

    // Emit structured diagnostics for every constraint
    let mut diagnostics = Vec::with_capacity(constraints.len());
    for (idx, c) in constraints.iter().enumerate() {
        let (hard, residual, msg, fix) = match c {
            SpatialConstraint::GroundContact {
                part,
                ground_y,
                hard,
            } => {
                if let Some(i) = find_idx(parts, part) {
                    let res = (part_world_aabb(&parts[i]).min.y - *ground_y).abs();
                    (
                        *hard,
                        res,
                        format!("GroundContact('{part}'): residual={res:.4}m"),
                        (res > tol).then(|| format!("move {part} vertically to y_min={ground_y}")),
                    )
                } else {
                    (
                        *hard,
                        1.0,
                        format!("GroundContact: part '{part}' not found"),
                        Some("verify semantic part name".into()),
                    )
                }
            }
            SpatialConstraint::AttachSocket {
                parent,
                child,
                parent_anchor,
                child_anchor,
                offset,
                hard,
            } => {
                if let (Some(pi), Some(ci)) = (find_idx(parts, parent), find_idx(parts, child)) {
                    let pbb = part_world_aabb(&parts[pi]);
                    let cbb = part_world_aabb(&parts[ci]);
                    let target = anchor_point(&pbb, *parent_anchor) + Vec3::from_array(*offset);
                    let res = (target - anchor_point(&cbb, *child_anchor)).length();
                    (
                        *hard,
                        res,
                        format!("AttachSocket('{child}' -> '{parent}'): gap={res:.4}m"),
                        (res > tol).then(|| format!("check conflicting constraints on '{child}'")),
                    )
                } else {
                    (
                        *hard,
                        1.0,
                        format!("AttachSocket: missing '{parent}' or '{child}'"),
                        Some("verify parent and child part names".into()),
                    )
                }
            }
            SpatialConstraint::MinClearance {
                part_a,
                part_b,
                min_gap,
                hard,
            } => {
                if let (Some(ai), Some(bi)) = (find_idx(parts, part_a), find_idx(parts, part_b)) {
                    let gap = crate::spatial_reasoning::aabb_signed_clearance(
                        &part_world_aabb(&parts[ai]),
                        &part_world_aabb(&parts[bi]),
                    );
                    let res = (*min_gap - gap).max(0.0);
                    (
                        *hard,
                        res,
                        format!(
                            "MinClearance('{part_a}', '{part_b}'): clearance={gap:.4}m (min={min_gap:.4}m)"
                        ),
                        (res > tol)
                            .then(|| format!("separate '{part_b}' from '{part_a}' by {res:.3}m")),
                    )
                } else {
                    (
                        *hard,
                        1.0,
                        format!("MinClearance: missing '{part_a}' or '{part_b}'"),
                        None,
                    )
                }
            }
            SpatialConstraint::BilateralSymmetry {
                left_part,
                right_part,
                hard,
            } => {
                if let (Some(li), Some(ri)) =
                    (find_idx(parts, left_part), find_idx(parts, right_part))
                {
                    let lt = parts[li].transform.translation;
                    let rt = parts[ri].transform.translation;
                    let res = (Vec3::new(-lt.x, lt.y, lt.z) - rt).length();
                    (
                        *hard,
                        res,
                        format!("BilateralSymmetry('{left_part}', '{right_part}'): err={res:.4}m"),
                        (res > tol).then(|| format!("mirror '{right_part}' across X=0")),
                    )
                } else {
                    (
                        *hard,
                        1.0,
                        format!("BilateralSymmetry: missing '{left_part}' or '{right_part}'"),
                        None,
                    )
                }
            }
            SpatialConstraint::AspectRatio {
                part,
                target_w_over_h,
                tolerance,
            } => {
                if let Some(i) = find_idx(parts, part) {
                    let sz = part_world_aabb(&parts[i]).size();
                    let cur = if sz.y > 1e-4 { sz.x / sz.y } else { 1.0 };
                    let res = ((cur - *target_w_over_h).abs() - *tolerance).max(0.0);
                    (
                        false,
                        res,
                        format!("AspectRatio('{part}'): {cur:.3} vs target {target_w_over_h:.3}"),
                        (res > tol).then(|| format!("rescale X/Y on '{part}'")),
                    )
                } else {
                    (false, 1.0, format!("AspectRatio: missing '{part}'"), None)
                }
            }
            SpatialConstraint::RestsOn {
                part,
                support,
                offset,
                tolerance,
                hard,
            } => {
                let ctol = tolerance.unwrap_or(tol);
                if let (Some(si), Some(ti)) = (find_idx(parts, part), find_idx(parts, support)) {
                    if si == ti {
                        (
                            *hard,
                            1.0,
                            format!("RestsOn('{part}'): self-referential support"),
                            Some("choose a distinct supporting part".into()),
                        )
                    } else if let (Some((s_min, s_max)), Some((_, t_max))) = (
                        part_support_extents(&parts[si], Vec3::Y),
                        part_support_extents(&parts[ti], Vec3::Y),
                    ) {
                        let res = contact_displacement(
                            t_max,
                            s_min,
                            s_max,
                            FlushAlignment::Against,
                            *offset,
                        )
                        .abs();
                        (
                            *hard,
                            res,
                            format!("RestsOn('{part}' -> '{support}'): residual={res:.4}m"),
                            (res > ctol).then(|| {
                                format!("check conflicting vertical constraints on '{part}'")
                            }),
                        )
                    } else {
                        (
                            *hard,
                            1.0,
                            format!("RestsOn('{part}' -> '{support}'): empty geometry"),
                            None,
                        )
                    }
                } else {
                    (
                        *hard,
                        1.0,
                        format!("RestsOn: missing '{part}' or '{support}'"),
                        Some("verify semantic part names".into()),
                    )
                }
            }
            SpatialConstraint::FlushTo {
                part,
                target,
                side,
                alignment,
                offset,
                tolerance,
                hard,
            } => {
                let ctol = tolerance.unwrap_or(tol);
                if let (Some(si), Some(ti)) = (find_idx(parts, part), find_idx(parts, target)) {
                    if si == ti {
                        (
                            *hard,
                            1.0,
                            format!("FlushTo('{part}'): self-referential target"),
                            Some("choose a distinct target part".into()),
                        )
                    } else {
                        let normal = (parts[ti].transform.rotation.normalize() * side.normal())
                            .normalize_or_zero();
                        let normal = if normal.length_squared() < 1e-6 {
                            side.normal()
                        } else {
                            normal
                        };
                        if let (Some((s_min, s_max)), Some((_, t_max))) = (
                            part_support_extents(&parts[si], normal),
                            part_support_extents(&parts[ti], normal),
                        ) {
                            let res =
                                contact_displacement(t_max, s_min, s_max, *alignment, *offset)
                                    .abs();
                            (
                                *hard,
                                res,
                                format!(
                                    "FlushTo('{part}' -> '{target}' {side:?}): residual={res:.4}m"
                                ),
                                (res > ctol)
                                    .then(|| format!("check conflicting constraints on '{part}'")),
                            )
                        } else {
                            (
                                *hard,
                                1.0,
                                format!("FlushTo('{part}' -> '{target}'): empty geometry"),
                                None,
                            )
                        }
                    }
                } else {
                    (
                        *hard,
                        1.0,
                        format!("FlushTo: missing '{part}' or '{target}'"),
                        Some("verify semantic part names".into()),
                    )
                }
            }
        };
        let eff_tol = match c {
            SpatialConstraint::RestsOn { tolerance, .. }
            | SpatialConstraint::FlushTo { tolerance, .. } => tolerance.unwrap_or(tol),
            _ => tol,
        };
        diagnostics.push(ConstraintDiagnostic {
            constraint_index: idx,
            hard,
            satisfied: residual <= eff_tol,
            residual,
            message: msg,
            suggested_fix: fix,
        });
    }

    let converged = diagnostics.iter().filter(|d| d.hard).all(|d| d.satisfied);
    (iters, converged, max_res, diagnostics)
}

fn part_support_extents(part: &RecipePart, unit_axis: Vec3) -> Option<(f32, f32)> {
    let m = part.transform.to_matrix();
    let local_axis = Vec3::new(
        m.x_axis.truncate().dot(unit_axis),
        m.y_axis.truncate().dot(unit_axis),
        m.z_axis.truncate().dot(unit_axis),
    );
    let t_proj = m.w_axis.truncate().dot(unit_axis);
    let mut min_p = f32::INFINITY;
    let mut max_p = f32::NEG_INFINITY;
    for v in &part.mesh.vertices {
        let p = v.position.dot(local_axis) + t_proj;
        if p.is_finite() {
            min_p = min_p.min(p);
            max_p = max_p.max(p);
        }
    }
    if min_p.is_finite() && max_p.is_finite() {
        Some((min_p, max_p))
    } else {
        None
    }
}

/// Helper to create a clean transform with rotation.
#[must_use]
pub fn make_transform(translation: Vec3, rotation: Quat, scale: Vec3) -> Transform {
    Transform {
        translation,
        rotation,
        scale,
    }
}
