//! Typed, MCP-ready agent command architecture (`Command`, `CommandResponse`, `CommandEngine`)
//! returning compact machine-readable summaries, stable IDs, execution timing, and transactional rollback.

#![forbid(unsafe_code)]

pub mod asset_analysis;
pub mod character;
pub mod dsl;
pub mod generation;
pub mod mcp;
pub mod multiview_eval;
pub mod neural_worker;
pub mod quality_engine;
mod region;
pub mod research;
pub mod skills;
pub mod turntable;
pub mod workflow;

use bleshy_core::{
    BleshyError, BleshyResult, CancellationToken, CheckpointId, ErrorCode, ExecutionMetrics,
    MaterialId, ObjectId, OperationId, QualityPreset, ResourceBudgets, RevisionId, TextureRole,
};
use bleshy_evaluation::{AgentTelemetry, analyze_region_color, compare_images, load_rgba_image};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    AnatomicalHeadParams, BooleanOp, BooleanOptions, ClothPanelSpec, ConflictPolicy, ContactFrame,
    ContactRelation, Curve3D, FfdLattice, FlushAlignment, HairClumpSpec, HandParams, Modifier,
    PrimitiveSpec, RecipeSpec, RepairOptions, SculptStroke, SdfExtractOptions, SdfNode,
    SemanticAssetSpec, SemanticSelector, SurfaceSide, adaptive_subdivide_by_curvature,
    analyze_assembly_craftsmanship, apply_sculpt_stroke, catmull_clark, certify_mesh,
    compile_semantic_asset, evaluate_selector, execute_boolean, extract_sdf_mesh,
    generate_articulated_hand, generate_draped_cloth_panel, generate_hair_clumps,
    generate_primitive, generate_recipe, generate_stylised_head, loft_profiles, loop_subdivide,
    quad_dominant_retopologize, repair_mesh, revolve_profile, smooth_taubin, tube_along_curve,
    validate_mesh,
};
use bleshy_io::{
    AssetFormat, export_glb, export_gltf, export_obj, export_stl_binary, import_gltf_or_glb,
    import_obj, import_stl, load_native_scene, save_native_scene, validate_safe_path,
};
use bleshy_material::{
    ColorRamp, ColorSource, ColorStop, MaterialDefinition, MaterialLayer, MaterialPresetKind,
    build_preset_material,
};
use bleshy_math::{LinearColor, Transform, Vec2, Vec3};
use bleshy_mesh::{
    DecimateOptions, EditableMesh, UvProjection, decimate_qem, pack_uv_atlas, project_uvs,
    unwrap_angle_charts, unwrap_lscm_charts,
};
use bleshy_render::{
    BackgroundMode, CpuRasterRenderer, HeadlessRenderer, RenderBackend, RenderConfig,
    RenderPassKind,
};
use bleshy_scene::{
    ContactConstraintKind, ContactTarget, InspectionView, Light, LightingPreset, MeshAsset, Scene,
    SceneHistory, SurfaceContactConstraint, conflict_error, next_constraint_id,
};
use bleshy_texture::{
    BakeOptions, ProceduralTextureKind, ProceduralTextureSpec, bake_ambient_occlusion,
    bake_high_to_low_normal, bake_material_maps, generate_procedural_texture,
    height_to_normal_texture,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// Discriminated agent command covering geometry, materials, rendering, evaluation, IO, and transactions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    // Scene lifecycle
    CreateScene {
        name: String,
    },
    InspectScene,
    InspectRegions {
        parent: Option<ObjectId>,
        query: Option<String>,
        offset: Option<usize>,
        limit: Option<usize>,
    },
    ImportNeuralDraft {
        path: PathBuf,
        source_model: String,
        target_triangles_per_mesh: usize,
    },
    FinishPart {
        object_id: ObjectId,
        color: String,
        metallic: f32,
        roughness: f32,
        opacity: f32,
        emission: f32,
        albedo: Option<PathBuf>,
        normal: Option<PathBuf>,
    },
    EditRegion {
        object_id: ObjectId,
        action: String,
        #[serde(default)]
        face: usize,
        #[serde(default)]
        amount: f32,
        #[serde(default)]
        vertices: Vec<u32>,
    },
    RefineScene {
        root_id: ObjectId,
        intent: String,
    },
    GenerationProfiles {
        object_id: Option<ObjectId>,
        #[serde(default)]
        detailed: bool,
    },
    SetGenerationProfile {
        scope: Option<generation::Scope>,
        object_id: Option<ObjectId>,
        quality: bleshy_core::GenerationProfile,
    },
    GenerateVariants {
        version: u8,
        source: String,
        count: u8,
        request: Box<generation::Request>,
        #[serde(default)]
        validate_only: bool,
    },
    ExportRecipe {
        object_id: ObjectId,
    },
    #[serde(alias = "generate")]
    GenerateAsset {
        #[serde(flatten)]
        request: generation::Request,
    },
    CreateCharacter {
        name: String,
        #[serde(flatten)]
        spec: character::CharacterSpec,
    },
    AnalyzeAsset {
        object_id: Option<ObjectId>,
        name: Option<String>,
        #[serde(default)]
        landmarks: Vec<asset_analysis::Landmark>,
    },
    SaveScene {
        path: PathBuf,
    },
    LoadScene {
        path: PathBuf,
    },

    // Geometry & Modeling
    CreatePrimitive {
        name: String,
        spec: PrimitiveSpec,
        #[serde(default)]
        transform: Transform,
        #[serde(default = "default_true")]
        smooth: bool,
        #[serde(default = "default_region")]
        region: String,
        #[serde(default)]
        parent_id: Option<ObjectId>,
    },
    CreateSdfMesh {
        name: String,
        sdf: SdfNode,
        #[serde(default)]
        options: SdfExtractOptions,
    },
    CreateTube {
        name: String,
        curve: Curve3D,
        radius: f32,
        #[serde(default = "default_tube_steps")]
        curve_steps: u32,
        #[serde(default = "default_tube_radial")]
        radial_segments: u32,
        #[serde(default)]
        transform: Transform,
        #[serde(default)]
        parent_id: Option<ObjectId>,
    },
    CreateRevolve {
        name: String,
        profile: Vec<Vec2>,
        #[serde(default = "default_revolve_segs")]
        segments: u32,
        #[serde(default = "default_tau")]
        angle_rad: f32,
        #[serde(default)]
        transform: Transform,
        #[serde(default)]
        parent_id: Option<ObjectId>,
    },
    CreateLoft {
        name: String,
        profiles: Vec<Vec<Vec3>>,
        #[serde(default = "default_true")]
        closed_ring: bool,
        #[serde(default)]
        transform: Transform,
        #[serde(default)]
        parent_id: Option<ObjectId>,
    },
    CreateRecipe {
        prefix: String,
        spec: RecipeSpec,
        #[serde(default)]
        transform: Transform,
    },
    SelectSemantic {
        object_id: ObjectId,
        selector: SemanticSelector,
    },
    AnalyzeCraftsmanship {
        #[serde(default = "default_contact_tol")]
        contact_tolerance: f32,
    },
    UnwrapLscm {
        object_id: ObjectId,
        #[serde(default = "default_angle")]
        angle_threshold_deg: f32,
        #[serde(default = "default_tex_res")]
        atlas_resolution: u32,
        #[serde(default = "default_pad")]
        padding_px: u32,
    },
    GenerateLod {
        object_id: ObjectId,
        name: String,
        target_triangles: usize,
        #[serde(default = "default_true")]
        preserve_boundaries: bool,
    },
    DefineAndAssignMaterial {
        object_id: ObjectId,
        #[serde(default)]
        slot: u32,
        name: String,
        #[serde(default)]
        preset: Option<MaterialPresetKind>,
        #[serde(default)]
        base_color_hex: Option<String>,
        #[serde(default)]
        metallic: Option<f32>,
        #[serde(default)]
        roughness: Option<f32>,
    },
    CreateBranch {
        name: String,
    },
    SwitchBranch {
        name: String,
    },
    ExecuteDsl {
        source: String,
    },
    CompileSemanticAsset {
        spec: SemanticAssetSpec,
    },
    RunAutonomousQualityLoop {
        #[serde(default)]
        config: quality_engine::QualityLoopConfig,
    },
    SculptMesh {
        object_id: ObjectId,
        stroke: SculptStroke,
    },
    DeformLattice {
        object_id: ObjectId,
        lattice: FfdLattice,
    },
    AdaptiveSubdivide {
        object_id: ObjectId,
        #[serde(default = "default_curv_deg")]
        min_curvature_deg: f32,
        #[serde(default)]
        max_edge_length: f32,
    },
    RetopologizeQuad {
        object_id: ObjectId,
        #[serde(default = "default_retopo_deg")]
        max_dihedral_deg: f32,
    },
    CreateStylisedHead {
        prefix: String,
        #[serde(default)]
        params: AnatomicalHeadParams,
        #[serde(default)]
        transform: Transform,
    },
    CreateArticulatedHand {
        prefix: String,
        #[serde(default)]
        params: HandParams,
        #[serde(default)]
        transform: Transform,
    },
    CreateHairClumps {
        prefix: String,
        clumps: Vec<HairClumpSpec>,
        #[serde(default)]
        transform: Transform,
    },
    CreateDrapedCloth {
        spec: ClothPanelSpec,
        #[serde(default)]
        transform: Transform,
    },
    TransformObject {
        object_id: ObjectId,
        transform: Transform,
    },
    SetParent {
        object_id: ObjectId,
        parent_id: Option<ObjectId>,
    },
    SetInstances {
        object_id: ObjectId,
        transforms: Vec<Transform>,
    },
    DeleteObject {
        object_id: ObjectId,
    },
    ReplaceComponent {
        object_id: ObjectId,
        spec: PrimitiveSpec,
        #[serde(default)]
        transform: Option<Transform>,
        #[serde(default = "default_true")]
        smooth: bool,
        #[serde(default)]
        region: Option<String>,
        #[serde(default = "default_true")]
        preserve_contacts: bool,
    },
    AddContactConstraint {
        #[serde(default)]
        id: Option<String>,
        subject: ObjectId,
        #[serde(default)]
        target: Option<ObjectId>,
        #[serde(default)]
        ground_y: Option<f32>,
        relation: ContactRelation,
        #[serde(default)]
        side: Option<SurfaceSide>,
        #[serde(default)]
        alignment: FlushAlignment,
        #[serde(default)]
        frame: Option<ContactFrame>,
        #[serde(default)]
        offset: f32,
        #[serde(default)]
        tolerance: Option<f32>,
        #[serde(default = "default_true")]
        resolve: bool,
    },
    RemoveContactConstraint {
        constraint_id: String,
    },
    ListContactConstraints {
        #[serde(default)]
        object_id: Option<ObjectId>,
    },
    ConfigureContactSolver {
        #[serde(default)]
        tolerance: Option<f32>,
        #[serde(default)]
        max_iterations: Option<usize>,
        #[serde(default)]
        auto_resolve: Option<bool>,
        #[serde(default)]
        conflict_policy: Option<ConflictPolicy>,
    },
    SolveContactConstraints {
        #[serde(default)]
        tolerance: Option<f32>,
        #[serde(default)]
        max_iterations: Option<usize>,
        #[serde(default)]
        fail_on_conflict: bool,
    },
    AddModifier {
        object_id: ObjectId,
        name: String,
        modifier: Modifier,
    },
    ApplyModifiers {
        object_id: ObjectId,
    },
    BooleanOp {
        name: String,
        lhs_object: ObjectId,
        rhs_object: ObjectId,
        operation: BooleanOp,
        #[serde(default)]
        allow_sdf_fallback: bool,
    },
    Subdivide {
        object_id: ObjectId,
        levels: u32,
        #[serde(default = "default_true")]
        catmull_clark: bool,
    },
    Smooth {
        object_id: ObjectId,
        iterations: u32,
        #[serde(default = "default_lambda")]
        lambda: f32,
    },
    Decimate {
        object_id: ObjectId,
        target_triangles: usize,
        #[serde(default = "default_true")]
        preserve_boundaries: bool,
    },
    GenerateUvs {
        object_id: ObjectId,
        #[serde(default)]
        projection: Option<UvProjection>,
        #[serde(default = "default_angle")]
        angle_threshold_deg: f32,
        #[serde(default = "default_tex_res")]
        atlas_resolution: u32,
        #[serde(default = "default_pad")]
        padding_px: u32,
    },
    PackUvs {
        object_id: ObjectId,
        #[serde(default = "default_tex_res")]
        atlas_resolution: u32,
        #[serde(default = "default_pad")]
        padding_px: u32,
    },
    InspectMesh {
        object_id: ObjectId,
    },
    ValidateMesh {
        object_id: ObjectId,
        #[serde(default)]
        check_self_intersections: bool,
    },
    RepairMesh {
        object_id: ObjectId,
    },

    // Materials & Textures (Section 61)
    CreateMaterial {
        name: String,
        #[serde(default)]
        base_color_hex: Option<String>,
        #[serde(default)]
        metallic: Option<f32>,
        #[serde(default)]
        roughness: Option<f32>,
    },
    CreateMaterialFromPreset {
        name: Option<String>,
        preset: MaterialPresetKind,
    },
    AssignMaterial {
        object_id: ObjectId,
        #[serde(default)]
        slot: u32,
        material_id: MaterialId,
    },
    SetBaseColor {
        material_id: MaterialId,
        hex: String,
    },
    AdjustPbr {
        material_id: MaterialId,
        metallic: Option<f32>,
        roughness: Option<f32>,
        opacity: Option<f32>,
    },
    AddMaterialLayer {
        material_id: MaterialId,
        layer: MaterialLayer,
    },
    ApplyGradient {
        material_id: MaterialId,
        from_hex: String,
        to_hex: String,
        #[serde(default = "default_grad_angle")]
        angle_deg: f32,
    },
    ApplyProceduralTexture {
        material_id: MaterialId,
        kind: ProceduralTextureKind,
        #[serde(default = "default_tex_res")]
        resolution: u32,
        #[serde(default = "default_scale")]
        scale: f32,
        #[serde(default = "default_seed")]
        seed: u64,
        #[serde(default)]
        generate_normal_map: bool,
    },
    BakeMaterial {
        object_id: ObjectId,
        material_id: MaterialId,
        #[serde(default = "default_tex_res")]
        resolution: u32,
    },
    BakeHighToLowNormal {
        low_object_id: ObjectId,
        high_object_id: ObjectId,
        material_id: MaterialId,
        #[serde(default = "default_tex_res")]
        resolution: u32,
    },
    BakeAmbientOcclusion {
        object_id: ObjectId,
        material_id: MaterialId,
        #[serde(default = "default_tex_res")]
        resolution: u32,
        #[serde(default = "default_ao_samples")]
        samples: u32,
    },
    InspectMaterial {
        material_id: MaterialId,
    },
    ExportMaterial {
        material_id: MaterialId,
        path: PathBuf,
    },

    // Camera, Lighting & Headless Rendering
    SetCamera {
        position: Vec3,
        target: Vec3,
        #[serde(default = "default_fov")]
        fov_y_deg: f32,
    },
    FrameCamera {
        view: InspectionView,
        #[serde(default = "default_margin")]
        margin: f32,
    },
    SetLightingPreset {
        preset: LightingPreset,
    },
    AddLight {
        light: Light,
    },
    RenderView {
        output_path: PathBuf,
        #[serde(default = "default_render_res")]
        width: u32,
        #[serde(default = "default_render_res")]
        height: u32,
        #[serde(default)]
        pass: RenderPassKind,
        #[serde(default)]
        quality: QualityPreset,
        #[serde(default)]
        transparent_bg: bool,
        #[serde(default)]
        backend: RenderBackend,
    },
    RenderTurntable(turntable::Turntable),
    RenderMultiAngle {
        output_dir: PathBuf,
        prefix: String,
        #[serde(default = "default_tex_res")]
        resolution: u32,
        #[serde(default = "default_true")]
        contact_sheet: bool,
    },
    #[serde(alias = "validate_multiview")]
    ValidateMultiView(multiview_eval::MultiViewEvalConfig),
    CompareReference {
        rendered_path: PathBuf,
        reference_path: PathBuf,
        #[serde(default)]
        heatmap_path: Option<PathBuf>,
    },
    AnalyzeReferenceColor {
        region: String,
        rendered_path: PathBuf,
        reference_path: PathBuf,
        #[serde(default = "default_palette_k")]
        palette_k: usize,
    },

    // Transactions & History
    BeginTransaction {
        label: String,
    },
    CommitTransaction,
    RollbackTransaction,
    Undo,
    Redo,
    CreateCheckpoint {
        label: String,
    },
    RestoreCheckpoint {
        checkpoint_id: CheckpointId,
    },
    DeleteCheckpoint {
        checkpoint_id: CheckpointId,
    },
    ListHistory,

    // Asset I/O
    ExportGodotLods {
        output_dir: PathBuf,
        object_id: Option<ObjectId>,
        #[serde(default)]
        collision: bleshy_io::godot::Collision,
        distances: Option<[f32; 2]>,
    },
    ExportGodotProp {
        path: PathBuf,
        object_id: Option<ObjectId>,
        #[serde(default)]
        collision: bleshy_io::godot::Collision,
    },
    ExportAsset {
        path: PathBuf,
        object_id: Option<ObjectId>,
    },
    ImportAsset {
        path: PathBuf,
    },
}

fn default_true() -> bool {
    true
}
fn default_region() -> String {
    "default".into()
}
fn default_lambda() -> f32 {
    0.35
}
fn default_angle() -> f32 {
    45.0
}
fn default_tex_res() -> u32 {
    512
}
fn default_render_res() -> u32 {
    768
}
fn default_pad() -> u32 {
    4
}
fn default_grad_angle() -> f32 {
    90.0
}
fn default_scale() -> f32 {
    8.0
}
fn default_seed() -> u64 {
    42
}
fn default_fov() -> f32 {
    40.0
}
fn default_margin() -> f32 {
    1.25
}
fn default_palette_k() -> usize {
    3
}
fn default_ao_samples() -> u32 {
    24
}
fn default_tube_steps() -> u32 {
    24
}
fn default_tube_radial() -> u32 {
    12
}
fn default_revolve_segs() -> u32 {
    24
}
fn default_tau() -> f32 {
    std::f32::consts::TAU
}
fn default_contact_tol() -> f32 {
    0.02
}
fn default_curv_deg() -> f32 {
    15.0
}
fn default_retopo_deg() -> f32 {
    35.0
}

/// Compact machine-readable envelope returned for every executed `Command`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandResponse {
    pub ok: bool,
    pub operation_id: OperationId,
    pub revision: RevisionId,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<BleshyError>,
    pub metrics: ExecutionMetrics,
}

/// Stateful engine host executing typed `Command` batches with undo/transactions,
/// budget enforcement, telemetry, and lazy headless GPU rendering.
pub struct CommandEngine {
    pub scene: Scene,
    pub history: SceneHistory,
    pub budgets: ResourceBudgets,
    pub telemetry: AgentTelemetry,
    renderer: Option<HeadlessRenderer>,
}

impl std::fmt::Debug for CommandEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandEngine")
            .field("scene", &self.scene.name)
            .field("revision", &self.scene.revision)
            .field("objects", &self.scene.objects.len())
            .finish()
    }
}

impl Default for CommandEngine {
    fn default() -> Self {
        Self::new("bleshy_scene", ResourceBudgets::default())
    }
}

impl CommandEngine {
    #[must_use]
    pub fn new(scene_name: impl Into<String>, budgets: ResourceBudgets) -> Self {
        Self {
            scene: Scene::new(scene_name),
            history: SceneHistory::default(),
            budgets,
            telemetry: AgentTelemetry::default(),
            renderer: None,
        }
    }

    pub fn renderer_mut(&mut self) -> BleshyResult<&mut HeadlessRenderer> {
        if self.renderer.is_none() {
            self.renderer = Some(HeadlessRenderer::new()?);
        }
        Ok(self.renderer.as_mut().unwrap())
    }

    /// Execute a single command atomically and record telemetry.
    pub fn execute(&mut self, cmd: Command) -> CommandResponse {
        let op_id = OperationId::new();
        let cmd_bytes = serde_json::to_vec(&cmd).map_or(0, |v| v.len());
        let is_corrective = matches!(
            cmd,
            Command::Undo
                | Command::RollbackTransaction
                | Command::RestoreCheckpoint { .. }
                | Command::RepairMesh { .. }
        );
        let t0 = Instant::now();
        let mem_before = scene_approx_memory_bytes(&self.scene) as i64;

        let res = self.dispatch(cmd);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let mem_delta = scene_approx_memory_bytes(&self.scene) as i64 - mem_before;

        let resp = match res {
            Ok((summary, data, warnings, tris)) => CommandResponse {
                ok: true,
                operation_id: op_id,
                revision: self.scene.revision,
                summary,
                data: Some(data),
                warnings,
                error: None,
                metrics: ExecutionMetrics {
                    duration_ms: elapsed_ms,
                    memory_delta_bytes: mem_delta,
                    triangles_processed: tris,
                },
            },
            Err(err) => CommandResponse {
                ok: false,
                operation_id: op_id,
                revision: self.scene.revision,
                summary: format!("Command failed: {}", err.message),
                data: None,
                warnings: Vec::new(),
                error: Some(err),
                metrics: ExecutionMetrics {
                    duration_ms: elapsed_ms,
                    memory_delta_bytes: mem_delta,
                    triangles_processed: None,
                },
            },
        };
        let resp_bytes = serde_json::to_vec(&resp).map_or(0, |v| v.len());
        self.telemetry.record_command(
            cmd_bytes,
            resp_bytes,
            elapsed_ms,
            resp.ok,
            is_corrective,
            resp.metrics.triangles_processed.unwrap_or(0),
        );
        resp
    }

    /// Execute an ordered slice of commands (stopping early on failure if `stop_on_error` is true).
    pub fn execute_batch(
        &mut self,
        cmds: Vec<Command>,
        stop_on_error: bool,
    ) -> Vec<CommandResponse> {
        let mut out = Vec::with_capacity(cmds.len());
        for cmd in cmds {
            let r = self.execute(cmd);
            let failed = !r.ok;
            out.push(r);
            if failed && stop_on_error {
                break;
            }
        }
        out
    }

    fn dispatch(
        &mut self,
        cmd: Command,
    ) -> BleshyResult<(String, Value, Vec<String>, Option<usize>)> {
        match &cmd {
            // A local lock can be cleared, but an ancestor lock must be cleared
            // at its owner before changing anything inside that region.
            Command::EditRegion {
                object_id, action, ..
            } if action == "unlock" => {
                if self
                    .scene
                    .objects
                    .get(object_id)
                    .and_then(|o| o.parent)
                    .is_some_and(|parent| generation::regions::protected(&self.scene, parent))
                {
                    return Err(BleshyError::invalid_param(
                        "object_id",
                        "Unlock the locked parent region first",
                    ));
                }
            }
            Command::SetParent {
                parent_id: Some(parent),
                ..
            } if generation::regions::protected(&self.scene, *parent) => {
                return Err(BleshyError::invalid_param(
                    "parent_id",
                    "Choose an existing, unlocked parent region",
                ));
            }
            Command::TransformObject { object_id, .. }
            | Command::EditRegion { object_id, .. }
            | Command::FinishPart { object_id, .. }
            | Command::SetParent { object_id, .. }
            | Command::SetInstances { object_id, .. }
            | Command::DeleteObject { object_id, .. }
            | Command::ReplaceComponent { object_id, .. }
            | Command::AddModifier { object_id, .. }
            | Command::ApplyModifiers { object_id, .. }
            | Command::Subdivide { object_id, .. }
            | Command::Smooth { object_id, .. }
            | Command::Decimate { object_id, .. }
            | Command::GenerateUvs { object_id, .. }
            | Command::PackUvs { object_id, .. }
            | Command::RepairMesh { object_id, .. }
            | Command::AssignMaterial { object_id, .. }
            | Command::DefineAndAssignMaterial { object_id, .. }
            | Command::SculptMesh { object_id, .. }
            | Command::DeformLattice { object_id, .. }
            | Command::AdaptiveSubdivide { object_id, .. }
            | Command::RetopologizeQuad { object_id, .. }
            | Command::UnwrapLscm { object_id, .. }
                if generation::regions::protected(&self.scene, *object_id) =>
            {
                if !self.scene.objects.contains_key(object_id) {
                    return Err(BleshyError::not_found("object", *object_id));
                }
                return Err(BleshyError::invalid_param(
                    "object_id",
                    "Unlock the locked region or its ancestor before editing",
                ));
            }
            _ => {}
        }
        match cmd {
            Command::CreateScene { name } => {
                self.history.record_snapshot("create_scene", &self.scene);
                self.scene = Scene::new(&name);
                if let Some(ref mut r) = self.renderer {
                    r.clear_caches();
                }
                Ok((
                    format!("Created scene '{name}'"),
                    json!({ "scene_id": self.scene.id, "name": name }),
                    vec![],
                    None,
                ))
            }
            Command::ImportNeuralDraft {
                path,
                source_model,
                target_triangles_per_mesh,
            } => {
                bleshy_io::validate_safe_path(&path)?;
                if !self.scene.objects.is_empty()
                    || source_model.trim().is_empty()
                    || source_model.len() > 128
                    || target_triangles_per_mesh < 16
                {
                    return Err(BleshyError::invalid_param(
                        "import_neural_draft",
                        "use an empty scene, source model and at least 16 triangles per mesh",
                    ));
                }
                self.budgets.check_triangles(target_triangles_per_mesh)?;
                let (next, report) = neural_worker::ingest_and_refine_neural_glb(
                    &path,
                    &source_model,
                    target_triangles_per_mesh,
                    &self.budgets,
                    &CancellationToken::new(),
                )?;
                self.budgets.check_triangles(report.refined_triangles)?;
                self.history
                    .record_snapshot("import_neural_draft".to_string(), &self.scene);
                self.scene = next;
                Ok((
                    "Imported neural draft".into(),
                    json!(report),
                    vec![],
                    Some(report.refined_triangles),
                ))
            }
            Command::FinishPart {
                object_id,
                color,
                metallic,
                roughness,
                opacity,
                emission,
                albedo,
                normal,
            } => {
                use bleshy_core::TextureRole;
                if self
                    .scene
                    .objects
                    .get(&object_id)
                    .is_none_or(|o| o.mesh.is_none())
                    || [metallic, roughness, opacity]
                        .iter()
                        .any(|v| !(0.0..=1.).contains(v))
                    || !(0.0..=20.).contains(&emission)
                {
                    return Err(BleshyError::invalid_param(
                        "finish",
                        "Check unlocked mesh and material channels",
                    ));
                }
                let mut next = self.scene.clone();
                let mut m = MaterialDefinition::new("Studio finish");
                m.base_color = LinearColor::from_hex(&color)?;
                m.metallic = metallic;
                m.roughness = roughness.max(0.02);
                m.opacity = opacity;
                if opacity < 1. {
                    m.alpha_mode = bleshy_material::AlphaMode::Blend;
                }
                m.emissive = m.base_color;
                m.emissive_strength = emission;
                for (path, role, slot) in [
                    (albedo, TextureRole::BaseColor, &mut m.textures.base_color),
                    (normal, TextureRole::Normal, &mut m.textures.normal),
                ] {
                    if let Some(path) = path {
                        bleshy_io::validate_safe_path(&path)?;
                        let tex = bleshy_texture::Texture::load_file(&path, role, &self.budgets)?;
                        *slot = Some(next.add_texture_checked(tex, &self.budgets)?);
                    }
                }
                let mid = next.materials.insert_definition(m);
                next.assign_material(object_id, 0, mid)?;
                self.history
                    .record_snapshot("finish_part".to_owned(), &self.scene);
                self.scene = next;
                Ok((
                    "Applied finish".into(),
                    json!({"material_id":mid}),
                    vec![],
                    None,
                ))
            }
            Command::EditRegion {
                object_id,
                action,
                face,
                amount,
                vertices,
            } => {
                let mut next = self.scene.clone();
                let mut data = region::edit(
                    &mut next,
                    object_id,
                    &action,
                    face,
                    amount,
                    &vertices,
                    &self.budgets,
                )?;
                let mut warnings = Vec::new();
                if !matches!(action.as_str(), "lock" | "unlock" | "normals")
                    && let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)?
                {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot(action.clone(), &self.scene);
                self.scene = next;
                Ok((action, data, warnings, None))
            }
            Command::RefineScene { root_id, intent } => {
                let mut next = self.scene.clone();
                let data = generation::refine(&mut next, root_id, &intent, &self.budgets)?;
                self.history
                    .record_snapshot("refine_scene".to_string(), &self.scene);
                self.scene = next;
                Ok(("Updated scene".into(), data, vec![], None))
            }
            Command::GenerationProfiles {
                object_id,
                detailed,
            } => Ok((
                "Generation profiles".into(),
                generation::inspect(&self.scene, object_id, detailed)?,
                vec![],
                None,
            )),
            Command::SetGenerationProfile {
                scope,
                object_id,
                quality,
            } => {
                let mut next = self.scene.clone();
                let mut data =
                    generation::set_quality(&mut next, scope, object_id, quality, &self.budgets)?;
                let mut warnings = Vec::new();
                if object_id.is_some()
                    && let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)?
                {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history
                    .record_snapshot("set_generation_profile".to_string(), &self.scene);
                self.scene = next;
                Ok(("Quality updated".into(), data, warnings, None))
            }
            Command::ExportRecipe { object_id } => {
                let obj = self
                    .scene
                    .objects
                    .get(&object_id)
                    .ok_or_else(|| BleshyError::not_found("object", object_id))?;
                let raw = obj.metadata.get("native_recipe").ok_or_else(|| {
                    BleshyError::invalid_param("object_id", "Select a generated native asset")
                })?;
                let mut request: generation::Request = serde_json::from_str(raw)
                    .map_err(|_| BleshyError::invalid_param("object_id", "Invalid recipe"))?;
                request.name = None;
                request.portrait_path = None;
                request.head_fit = None;
                Ok((
                    "Native construction parameters".into(),
                    json!({"op":"generate_variants","version":1,"count":1,"source":obj.metadata.get("recipe_source").map_or("local",String::as_str),"request":request}),
                    vec![],
                    None,
                ))
            }
            Command::GenerateVariants {
                version,
                source,
                count,
                request,
                validate_only,
            } => {
                let (next, data, total) = generation::variants(
                    &self.scene,
                    &self.budgets,
                    version,
                    &source,
                    count,
                    *request,
                )?;
                if !validate_only {
                    self.history
                        .record_snapshot("generate_variants", &self.scene);
                    self.scene = next;
                }
                Ok((
                    if validate_only {
                        "Recipe valid"
                    } else {
                        "Generated collection"
                    }
                    .into(),
                    data,
                    vec![],
                    Some(total),
                ))
            }
            Command::GenerateAsset { mut request } => {
                request.resolve_preset();
                let started = Instant::now();
                let quality = request
                    .quality
                    .or(self.scene.scene_quality)
                    .or(self.scene.project_quality)
                    .unwrap_or_default();
                let limits = quality.limits();
                let max_time = request
                    .max_time_ms
                    .unwrap_or(limits.time_ms)
                    .min(limits.time_ms);
                let max_bytes = request
                    .max_memory_bytes
                    .unwrap_or(limits.memory_bytes)
                    .min(limits.memory_bytes);
                if let Some(path) = &request.portrait_path
                    && std::fs::metadata(path).is_ok_and(|m| m.len() > limits.reference_bytes)
                {
                    return Err(BleshyError::invalid_param(
                        "portrait_path",
                        "reference exceeds profile limit",
                    ));
                }

                let mut next = self.scene.clone();
                let (root, count, total, family, mode) =
                    generation::build(&mut next, &request, &self.budgets)?;
                let bytes = scene_approx_memory_bytes(&next)
                    .saturating_sub(scene_approx_memory_bytes(&self.scene));
                if started.elapsed().as_millis() >= u128::from(max_time)
                    || bytes > max_bytes
                    || count > request.max_parts.unwrap_or(limits.parts).min(limits.parts)
                {
                    return Err(BleshyError::invalid_param(
                        "quality",
                        "profile time, memory or part limit exceeded",
                    ));
                }
                let meta = &mut next.objects.get_mut(&root).unwrap().metadata;
                meta.insert("quality".into(), format!("{quality:?}").to_lowercase());
                meta.insert("route".into(), mode.into());
                meta.insert(
                    "style".into(),
                    format!("{:?}", request.style.unwrap_or_default()),
                );

                self.history
                    .record_snapshot("generate_asset".to_string(), &self.scene);
                self.scene = next;
                Ok((
                    format!("Generated {family}"),
                    json!({
                        "quality":quality, "style":request.style.unwrap_or_default(),
                        "purpose":request.purpose.unwrap_or_default(),
                        "optimization":request.optimization.unwrap_or_default(),
                        "mesh_texture_bytes":bytes, "root_id":root, "family":family,
                        "part_count":count, "total_triangles":total, "mode":mode
                    }),
                    vec![],
                    Some(total),
                ))
            }
            Command::CreateCharacter { name, spec } => {
                let mut candidate = self.scene.clone();
                let (root, count, total) =
                    character::build(&mut candidate, &name, &spec, &self.budgets)?;
                self.history
                    .record_snapshot(format!("character_{name}"), &self.scene);
                self.scene = candidate;
                Ok((
                    format!("Created {name}"),
                    json!({"root_id":root,"part_count":count,"total_triangles":total,"mode":if spec.portrait_path.is_some(){"base_mesh_derived"}else{"native"}}),
                    vec![],
                    Some(total),
                ))
            }
            Command::AnalyzeAsset {
                object_id,
                name,
                landmarks,
            } => {
                let analysis = asset_analysis::analyze(
                    &mut self.scene,
                    &self.budgets,
                    object_id,
                    name,
                    landmarks,
                )?;
                Ok(("Local mesh analysis".into(), json!(analysis), vec![], None))
            }
            Command::InspectRegions {
                parent,
                query,
                offset,
                limit,
            } => Ok((
                "Scene regions".into(),
                generation::regions::summary(
                    &self.scene,
                    parent,
                    query,
                    offset.unwrap_or(0),
                    limit.unwrap_or(12),
                )?,
                vec![],
                None,
            )),
            Command::InspectScene => {
                let bounds = self.scene.world_bounds();
                let objs: Vec<Value> = self
                    .scene
                    .objects
                    .values()
                    .map(|o| {
                        let tris = o
                            .evaluated_mesh
                            .as_ref()
                            .or_else(|| {
                                o.mesh
                                    .and_then(|m| self.scene.meshes.get(&m).map(|a| &a.render))
                            })
                            .map_or(0, |rm| rm.triangle_count());
                        json!({
                            "id": o.id,
                            "name": o.name,
                            "visible": o.visible,
                            "triangles": tris,
                            "modifiers": o.modifiers.entries().len(),
                            "instances": o.instances.len(),
                        })
                    })
                    .collect();
                Ok((
                    format!(
                        "Scene '{}' has {} objects, {} meshes, {} materials",
                        self.scene.name,
                        self.scene.objects.len(),
                        self.scene.meshes.len(),
                        self.scene.materials.definitions.len()
                            + self.scene.materials.instances.len()
                    ),
                    json!({
                        "scene_id": self.scene.id,
                        "name": self.scene.name,
                        "bounds_min": bounds.min.to_array(),
                        "bounds_max": bounds.max.to_array(),
                        "objects": objs,
                    }),
                    vec![],
                    None,
                ))
            }
            Command::SaveScene { path } => {
                save_native_scene(&self.scene, &path)?;
                Ok((
                    format!("Saved scene to {}", path.display()),
                    json!({ "path": path }),
                    vec![],
                    None,
                ))
            }
            Command::LoadScene { path } => {
                let loaded = load_native_scene(&path, &self.budgets)?;
                self.history.record_snapshot("load_scene", &self.scene);
                self.scene = loaded;
                if let Some(ref mut r) = self.renderer {
                    r.clear_caches();
                }
                Ok((
                    format!("Loaded scene '{}' from {}", self.scene.name, path.display()),
                    json!({ "scene_id": self.scene.id, "objects": self.scene.objects.len() }),
                    vec![],
                    None,
                ))
            }
            Command::CreatePrimitive {
                name,
                spec,
                transform,
                smooth,
                region,
                parent_id,
            } => {
                let opts = PrimitiveOptions {
                    transform: Transform::IDENTITY,
                    smooth,
                    region,
                    material_slot: 0,
                };
                let em = generate_primitive(&spec, &opts, &self.budgets)?;
                let asset = MeshAsset::from_editable(&name, em);
                let stats = asset.render.compute_stats();
                let tris = stats.triangle_count;
                self.history
                    .record_snapshot(format!("create_{name}"), &self.scene);
                let mid = self.scene.add_mesh(asset);
                let oid = self.scene.create_object(
                    &name,
                    Some(mid),
                    transform,
                    parent_id,
                    &self.budgets,
                )?;
                Ok((
                    format!(
                        "Created primitive '{name}' ({} verts, {} tris)",
                        stats.vertex_count, tris
                    ),
                    json!({ "object_id": oid, "mesh_id": mid, "stats": stats }),
                    vec![],
                    Some(tris),
                ))
            }
            Command::CreateTube {
                name,
                curve,
                radius,
                curve_steps: _,
                radial_segments,
                transform,
                parent_id,
            } => {
                let em =
                    tube_along_curve(&curve, radius, radial_segments, 0.02, true, &self.budgets)?;
                let asset = MeshAsset::from_editable(&name, em);
                let stats = asset.render.compute_stats();
                let tris = stats.triangle_count;
                self.history
                    .record_snapshot(format!("tube_{name}"), &self.scene);
                let mid = self.scene.add_mesh(asset);
                let oid = self.scene.create_object(
                    &name,
                    Some(mid),
                    transform,
                    parent_id,
                    &self.budgets,
                )?;
                Ok((
                    format!("Created tube '{name}' ({tris} tris)"),
                    json!({ "object_id": oid, "mesh_id": mid, "stats": stats }),
                    vec![],
                    Some(tris),
                ))
            }
            Command::CreateRevolve {
                name,
                profile,
                segments,
                angle_rad,
                transform,
                parent_id,
            } => {
                let pts: Vec<[f32; 2]> = profile.iter().map(|v| [v.x, v.y]).collect();
                let em = revolve_profile(&pts, segments, angle_rad, &self.budgets)?;
                let asset = MeshAsset::from_editable(&name, em);
                let stats = asset.render.compute_stats();
                let tris = stats.triangle_count;
                self.history
                    .record_snapshot(format!("revolve_{name}"), &self.scene);
                let mid = self.scene.add_mesh(asset);
                let oid = self.scene.create_object(
                    &name,
                    Some(mid),
                    transform,
                    parent_id,
                    &self.budgets,
                )?;
                Ok((
                    format!("Created revolved surface '{name}' ({tris} tris)"),
                    json!({ "object_id": oid, "mesh_id": mid, "stats": stats }),
                    vec![],
                    Some(tris),
                ))
            }
            Command::CreateLoft {
                name,
                profiles,
                closed_ring,
                transform,
                parent_id,
            } => {
                let em = loft_profiles(&profiles, closed_ring, true, &self.budgets)?;
                let asset = MeshAsset::from_editable(&name, em);
                let stats = asset.render.compute_stats();
                let tris = stats.triangle_count;
                self.history
                    .record_snapshot(format!("loft_{name}"), &self.scene);
                let mid = self.scene.add_mesh(asset);
                let oid = self.scene.create_object(
                    &name,
                    Some(mid),
                    transform,
                    parent_id,
                    &self.budgets,
                )?;
                Ok((
                    format!("Created lofted surface '{name}' ({tris} tris)"),
                    json!({ "object_id": oid, "mesh_id": mid, "stats": stats }),
                    vec![],
                    Some(tris),
                ))
            }
            Command::CreateRecipe {
                prefix,
                spec,
                transform,
            } => {
                let parts = generate_recipe(&spec, &self.budgets)?;
                self.history
                    .record_snapshot(format!("recipe_{prefix}"), &self.scene);
                let (root_id, part_records, total_tris) =
                    self.insert_recipe_parts(&prefix, transform, parts)?;
                Ok((
                    format!(
                        "Created recipe '{prefix}' ({} parts, {total_tris} tris)",
                        part_records.len()
                    ),
                    json!({ "root_id": root_id, "parts": part_records, "total_triangles": total_tris }),
                    vec![],
                    Some(total_tris),
                ))
            }
            Command::SelectSemantic {
                object_id,
                selector,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| {
                        BleshyError::new(ErrorCode::NotFound, "object has no mesh to select")
                    })?;
                let sel = evaluate_selector(&rm, &selector);
                let summary = format!(
                    "Selector '{}' matched {} tris, {} edges, {} verts",
                    sel.selector_id,
                    sel.triangle_indices.len(),
                    sel.edge_pairs.len(),
                    sel.vertex_indices.len()
                );
                let warnings = sel.warnings.clone();
                Ok((summary, json!({ "selection": sel }), warnings, None))
            }
            Command::AnalyzeCraftsmanship { contact_tolerance } => {
                self.scene.update_world_transforms();
                let obj_list: Vec<(ObjectId, String, bleshy_math::Mat4)> = self
                    .scene
                    .objects
                    .values()
                    .filter(|o| o.visible)
                    .map(|o| (o.id, o.name.clone(), o.world_matrix))
                    .collect();
                let mut parts = Vec::new();
                let mut combined = bleshy_mesh::RenderMesh::empty();
                for (oid, name, world_mat) in obj_list {
                    let Some(rm) = self.scene.resolve_object_render_mesh(oid, &self.budgets)?
                    else {
                        continue;
                    };
                    let mut aabb = bleshy_math::Aabb::EMPTY;
                    let base_v = combined.positions.len() as u32;
                    for &p in &rm.positions {
                        let wp = (world_mat * p.extend(1.0)).truncate();
                        aabb.expand_point(wp);
                        combined.positions.push(wp);
                    }
                    for &n in &rm.normals {
                        combined.normals.push(n);
                    }
                    for &idx in &rm.indices {
                        combined.indices.push(base_v + idx);
                    }
                    parts.push((name, aabb));
                }
                let report = analyze_assembly_craftsmanship(&parts, &combined, contact_tolerance);
                let cert = certify_mesh(&combined, true, false);
                Ok((
                    format!(
                        "Craftsmanship analysis: {} parts, {} contacts, {} floating",
                        parts.len(),
                        report.contact_graph.len(),
                        report.floating_parts.len()
                    ),
                    json!({ "craftsmanship": report, "certificate": cert }),
                    report.diagnostics.clone(),
                    None,
                ))
            }
            Command::UnwrapLscm {
                object_id,
                angle_threshold_deg,
                atlas_resolution,
                padding_px,
            } => {
                let mid = self
                    .scene
                    .objects
                    .get(&object_id)
                    .and_then(|o| o.mesh)
                    .ok_or_else(|| BleshyError::not_found("object/mesh", object_id))?;
                let mut rm = (*self.scene.meshes[&mid].render).clone();
                let report =
                    unwrap_lscm_charts(&mut rm, angle_threshold_deg, atlas_resolution, padding_px);
                self.history.record_snapshot("unwrap_lscm", &self.scene);
                if let Some(asset) = self.scene.meshes.get_mut(&mid) {
                    asset.render = Arc::new(rm);
                    asset.revision = asset.revision.next();
                }
                Ok((
                    format!(
                        "LSCM unwrapped {} charts (mean distortion={:.3}, util={:.1}%)",
                        report.chart_count,
                        report.mean_conformal_distortion,
                        report.atlas.utilization * 100.0
                    ),
                    json!({ "report": report }),
                    vec![],
                    None,
                ))
            }
            Command::GenerateLod {
                object_id,
                name,
                target_triangles,
                preserve_boundaries,
            } => {
                let src = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::not_found("object/mesh", object_id))?;
                let (lod_mesh, report) = decimate_qem(
                    &src,
                    DecimateOptions {
                        target_triangles,
                        preserve_boundaries,
                        ..Default::default()
                    },
                );
                let xform = self
                    .scene
                    .objects
                    .get(&object_id)
                    .map(|o| o.local_transform)
                    .unwrap_or(Transform::IDENTITY);
                self.history.record_snapshot("generate_lod", &self.scene);
                let mid = self.scene.add_mesh(MeshAsset::from_render(&name, lod_mesh));
                let lod_oid =
                    self.scene
                        .create_object(&name, Some(mid), xform, None, &self.budgets)?;
                Ok((
                    format!(
                        "Generated LOD '{name}': {} -> {} tris",
                        report.input_triangles, report.output_triangles
                    ),
                    json!({ "object_id": lod_oid, "mesh_id": mid, "report": report }),
                    vec![],
                    Some(report.output_triangles),
                ))
            }
            Command::DefineAndAssignMaterial {
                object_id,
                slot,
                name,
                preset,
                base_color_hex,
                metallic,
                roughness,
            } => {
                let mut mat = if let Some(p) = preset {
                    let mut m = build_preset_material(p);
                    m.name = name.clone();
                    m
                } else {
                    MaterialDefinition::new(&name)
                };
                if let Some(hex) = base_color_hex {
                    mat.base_color = LinearColor::from_hex(&hex).map_err(|_| {
                        BleshyError::invalid_param("base_color_hex", format!("invalid hex '{hex}'"))
                    })?;
                }
                if let Some(m) = metallic {
                    mat.metallic = m.clamp(0.0, 1.0);
                }
                if let Some(r) = roughness {
                    mat.roughness = r.clamp(0.02, 1.0);
                }
                self.history
                    .record_snapshot(format!("define_assign_mat_{name}"), &self.scene);
                let mat_id = self.scene.materials.insert_definition(mat);
                self.scene.assign_material(object_id, slot, mat_id)?;
                Ok((
                    format!("Defined and assigned material '{name}' to slot {slot}"),
                    json!({ "material_id": mat_id, "object_id": object_id, "slot": slot }),
                    vec![],
                    None,
                ))
            }
            Command::CreateBranch { name } => {
                self.history.create_branch(&name, &self.scene)?;
                Ok((
                    format!("Created scene branch '{name}'"),
                    json!({ "branch": name, "branches": self.history.list_branches() }),
                    vec![],
                    None,
                ))
            }
            Command::SwitchBranch { name } => {
                let delta = self.history.switch_branch(&name, &mut self.scene)?;
                Ok((
                    format!("Switched to branch '{name}'"),
                    json!({ "active_branch": name, "delta": delta }),
                    vec![],
                    None,
                ))
            }
            Command::ExecuteDsl { source } => {
                let (responses, bindings) = dsl::execute_dsl(self, &source)?;
                let ok_count = responses.iter().filter(|r| r.ok).count();
                Ok((
                    format!(
                        "Executed DSL ({ok_count}/{} commands succeeded, {} bindings)",
                        responses.len(),
                        bindings.len()
                    ),
                    json!({ "executed": responses.len(), "bindings": bindings }),
                    vec![],
                    None,
                ))
            }
            Command::CompileSemanticAsset { spec } => {
                let compiled = compile_semantic_asset(&spec, &self.budgets)?;
                self.history
                    .record_snapshot(format!("semantic_{}", compiled.name), &self.scene);
                let (root_id, part_records, total_tris) =
                    self.insert_recipe_parts(&compiled.name, Transform::IDENTITY, compiled.parts)?;
                Ok((
                    format!(
                        "Compiled semantic asset '{}' ({} parts, {total_tris} tris, converged={}, iters={})",
                        compiled.name,
                        part_records.len(),
                        compiled.converged,
                        compiled.iterations_used
                    ),
                    json!({
                        "root_id": root_id,
                        "parts": part_records,
                        "total_triangles": total_tris,
                        "converged": compiled.converged,
                        "iterations_used": compiled.iterations_used,
                        "max_residual": compiled.max_residual,
                        "diagnostics": compiled.diagnostics,
                    }),
                    compiled.warnings,
                    Some(total_tris),
                ))
            }
            Command::RunAutonomousQualityLoop { config } => {
                let report = quality_engine::run_native_quality_loop(self, &config)?;
                Ok((
                    format!(
                        "Native autonomous quality loop: {:.1} -> {:.1} ({} edits accepted, {} rolled back, converged={})",
                        report.initial_score,
                        report.final_score,
                        report.accepted_edits,
                        report.rolled_back_edits,
                        report.converged
                    ),
                    json!({ "report": report }),
                    vec![],
                    Some(report.final_eval.total_triangles),
                ))
            }
            Command::SculptMesh { object_id, stroke } => {
                let mut em = self.object_editable_mesh(object_id)?;
                let delta = apply_sculpt_stroke(&mut em, &stroke)?;
                let mut next = self.scene.clone();
                let tris = replace_object_editable_in(&mut next, object_id, em)?;
                let mut data = json!({ "object_id": object_id, "modified_vertices": delta.modified_vertices.len() });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("sculpt_mesh", &self.scene);
                self.scene = next;
                Ok((
                    format!(
                        "Sculpted {:?} ({} vertices modified)",
                        stroke.kind,
                        delta.modified_vertices.len()
                    ),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::DeformLattice { object_id, lattice } => {
                let mut em = self.object_editable_mesh(object_id)?;
                let delta = lattice.deform_mesh(&mut em);
                let mut next = self.scene.clone();
                let tris = replace_object_editable_in(&mut next, object_id, em)?;
                let mut data = json!({ "object_id": object_id, "modified_vertices": delta.modified_vertices.len() });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("deform_lattice", &self.scene);
                self.scene = next;
                Ok((
                    format!(
                        "Deformed mesh with FFD lattice ({} vertices moved)",
                        delta.modified_vertices.len()
                    ),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::AdaptiveSubdivide {
                object_id,
                min_curvature_deg,
                max_edge_length,
            } => {
                let em = self.object_editable_mesh(object_id)?;
                let sub = adaptive_subdivide_by_curvature(
                    &em,
                    min_curvature_deg,
                    max_edge_length,
                    &self.budgets,
                )?;
                let mut next = self.scene.clone();
                let tris = replace_object_editable_in(&mut next, object_id, sub)?;
                let mut data = json!({ "object_id": object_id, "triangles": tris });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history
                    .record_snapshot("adaptive_subdivide", &self.scene);
                self.scene = next;
                Ok((
                    format!("Adaptive curvature subdivision -> {tris} tris"),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::RetopologizeQuad {
                object_id,
                max_dihedral_deg,
            } => {
                let em = self.object_editable_mesh(object_id)?;
                let (retopo, rep) = quad_dominant_retopologize(&em, max_dihedral_deg);
                let mut next = self.scene.clone();
                replace_object_editable_in(&mut next, object_id, retopo)?;
                let mut data = json!({ "object_id": object_id, "report": rep });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("retopo_quad", &self.scene);
                self.scene = next;
                Ok((
                    format!(
                        "Quad-dominant retopology: {} quads + {} tris ({:.1}% quads)",
                        rep.quad_faces,
                        rep.tri_faces,
                        rep.quad_fraction * 100.0
                    ),
                    data,
                    warnings,
                    Some(rep.output_faces),
                ))
            }
            Command::CreateStylisedHead {
                prefix,
                params,
                transform,
            } => {
                let parts = generate_stylised_head(&params, &self.budgets)?;
                self.history
                    .record_snapshot(format!("head_{prefix}"), &self.scene);
                let (root_id, records, total_tris) =
                    self.insert_recipe_parts(&prefix, transform, parts)?;
                Ok((
                    format!(
                        "Created stylised head '{prefix}' ({} parts, {total_tris} tris)",
                        records.len()
                    ),
                    json!({ "root_id": root_id, "parts": records, "total_triangles": total_tris }),
                    vec![],
                    Some(total_tris),
                ))
            }
            Command::CreateArticulatedHand {
                prefix,
                params,
                transform,
            } => {
                let parts = generate_articulated_hand(&params, &self.budgets)?;
                self.history
                    .record_snapshot(format!("hand_{prefix}"), &self.scene);
                let (root_id, records, total_tris) =
                    self.insert_recipe_parts(&prefix, transform, parts)?;
                Ok((
                    format!(
                        "Created articulated hand '{prefix}' ({} parts, {total_tris} tris)",
                        records.len()
                    ),
                    json!({ "root_id": root_id, "parts": records, "total_triangles": total_tris }),
                    vec![],
                    Some(total_tris),
                ))
            }
            Command::CreateHairClumps {
                prefix,
                clumps,
                transform,
            } => {
                let parts = generate_hair_clumps(&clumps, &self.budgets)?;
                self.history
                    .record_snapshot(format!("hair_{prefix}"), &self.scene);
                let (root_id, records, total_tris) =
                    self.insert_recipe_parts(&prefix, transform, parts)?;
                Ok((
                    format!(
                        "Created hair clumps '{prefix}' ({} clumps, {total_tris} tris)",
                        records.len()
                    ),
                    json!({ "root_id": root_id, "parts": records, "total_triangles": total_tris }),
                    vec![],
                    Some(total_tris),
                ))
            }
            Command::CreateDrapedCloth { spec, transform } => {
                let part = generate_draped_cloth_panel(&spec, &self.budgets)?;
                let name = part.name.clone();
                self.history
                    .record_snapshot(format!("cloth_{name}"), &self.scene);
                let (root_id, records, total_tris) =
                    self.insert_recipe_parts(&name, transform, vec![part])?;
                Ok((
                    format!("Created draped cloth panel '{name}' ({total_tris} tris)"),
                    json!({ "root_id": root_id, "parts": records, "total_triangles": total_tris }),
                    vec![],
                    Some(total_tris),
                ))
            }
            Command::CreateSdfMesh { name, sdf, options } => {
                let em =
                    extract_sdf_mesh(&sdf, &options, &self.budgets, &CancellationToken::new())?;
                let asset = MeshAsset::from_editable(&name, em);
                let stats = asset.render.compute_stats();
                let tris = stats.triangle_count;
                self.history
                    .record_snapshot(format!("sdf_{name}"), &self.scene);
                let mid = self.scene.add_mesh(asset);
                let oid = self.scene.create_object(
                    &name,
                    Some(mid),
                    Transform::IDENTITY,
                    None,
                    &self.budgets,
                )?;
                Ok((
                    format!("Extracted SDF mesh '{name}' ({} tris)", tris),
                    json!({ "object_id": oid, "mesh_id": mid, "stats": stats }),
                    vec![],
                    Some(tris),
                ))
            }
            Command::TransformObject {
                object_id,
                transform,
            } => {
                transform.validate()?;
                region::check_descendants(&self.scene, object_id)?;
                let mut next = self.scene.clone();
                next.set_transform(object_id, transform)?;
                let mut data = json!({ "object_id": object_id, "transform": transform });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history
                    .record_snapshot("transform_object", &self.scene);
                self.scene = next;
                Ok((
                    format!("Transformed object {}", object_id.short()),
                    data,
                    warnings,
                    None,
                ))
            }
            Command::SetParent {
                object_id,
                parent_id,
            } => {
                region::check_descendants(&self.scene, object_id)?;
                let mut next = self.scene.clone();
                next.set_parent(object_id, parent_id, &self.budgets)?;
                let mut data = json!({ "object_id": object_id, "parent_id": parent_id });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("set_parent", &self.scene);
                self.scene = next;
                Ok((
                    format!("Updated parent of {}", object_id.short()),
                    data,
                    warnings,
                    None,
                ))
            }
            Command::SetInstances {
                object_id,
                transforms,
            } => {
                for tf in &transforms {
                    tf.validate()?;
                }
                self.history.record_snapshot("set_instances", &self.scene);
                let count = transforms.len();
                let obj = self
                    .scene
                    .objects
                    .get_mut(&object_id)
                    .ok_or_else(|| BleshyError::not_found("object", object_id))?;
                obj.instances = transforms;
                self.scene.revision = self.scene.revision.next();
                Ok((
                    format!("Set {count} instances on {}", object_id.short()),
                    json!({ "object_id": object_id, "instance_count": count }),
                    vec![],
                    None,
                ))
            }
            Command::DeleteObject { object_id } => {
                region::check_descendants(&self.scene, object_id)?;
                self.history.record_snapshot("delete_object", &self.scene);
                self.scene.delete_object(object_id)?;
                Ok((
                    format!("Deleted object {}", object_id.short()),
                    json!({ "deleted": object_id }),
                    vec![],
                    None,
                ))
            }
            Command::ReplaceComponent {
                object_id,
                spec,
                transform,
                smooth,
                region,
                preserve_contacts,
            } => {
                if let Some(tf) = transform {
                    tf.validate()?;
                }
                let existing = self
                    .scene
                    .objects
                    .get(&object_id)
                    .ok_or_else(|| BleshyError::not_found("object", object_id))?;
                let obj_name = existing.name.clone();
                let reg = region.unwrap_or_else(|| obj_name.clone());
                let opts = PrimitiveOptions {
                    transform: Transform::IDENTITY,
                    smooth,
                    region: reg,
                    material_slot: 0,
                };
                let em = generate_primitive(&spec, &opts, &self.budgets)?;
                let asset = MeshAsset::from_editable(&obj_name, em);
                let stats = asset.render.compute_stats();
                let tris = stats.triangle_count;
                let check = validate_mesh(&asset.render, false);
                if tris == 0 || !check.valid || check.stats.non_manifold_edges > 0 {
                    return Err(BleshyError::new(
                        ErrorCode::InvalidGeometry,
                        "replacement component mesh failed topology validation",
                    ));
                }

                let mut next = self.scene.clone();
                let old_mid = next.objects[&object_id].mesh;
                let new_mid = next.add_mesh(asset);
                {
                    let obj = next.objects.get_mut(&object_id).unwrap();
                    obj.mesh = Some(new_mid);
                    obj.evaluated_mesh = None;
                    obj.evaluated_mesh_key = None;
                    if obj.metadata.contains_key("construction")
                        && let Ok(raw) = serde_json::to_string(&spec)
                    {
                        obj.metadata.insert("construction".into(), raw);
                    }
                }
                if let Some(tf) = transform {
                    next.set_transform(object_id, tf)?;
                } else {
                    next.mark_subtree_dirty(object_id);
                }
                if let Some(old_id) = old_mid
                    && !next.objects.values().any(|o| o.mesh == Some(old_id))
                {
                    next.meshes.remove(&old_id);
                }

                let mut data = json!({
                    "object_id": object_id,
                    "mesh_id": new_mid,
                    "stats": stats,
                });
                let mut warnings = Vec::new();
                if preserve_contacts
                    && let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)?
                {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history
                    .record_snapshot("replace_component", &self.scene);
                self.scene = next;
                Ok((
                    format!("Replaced component '{obj_name}' ({tris} tris)"),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::AddContactConstraint {
                id,
                subject,
                target,
                ground_y,
                relation,
                side,
                alignment,
                frame,
                offset,
                tolerance,
                resolve,
            } => {
                if target.is_some() && ground_y.is_some() {
                    return Err(BleshyError::invalid_param(
                        "target",
                        "specify either target or ground_y, not both",
                    ));
                }
                let target_spec = match (target, ground_y) {
                    (Some(object_id), None) => ContactTarget::Object { object_id },
                    (None, Some(y)) => ContactTarget::GroundPlane { y },
                    (None, None) => {
                        return Err(BleshyError::invalid_param(
                            "target",
                            match relation {
                                ContactRelation::RestsOn => {
                                    "rests_on requires either target object_id or ground_y"
                                }
                                ContactRelation::FlushTo => "flush_to requires a target object_id",
                            },
                        ));
                    }
                    (Some(_), Some(_)) => unreachable!(),
                };
                let kind = match relation {
                    ContactRelation::RestsOn => {
                        if side.is_some() {
                            return Err(BleshyError::invalid_param(
                                "side",
                                "side is only applicable to flush_to constraints",
                            ));
                        }
                        ContactConstraintKind::RestsOn {
                            offset,
                            frame: frame.unwrap_or(ContactFrame::World),
                        }
                    }
                    ContactRelation::FlushTo => {
                        let s = side.ok_or_else(|| {
                            BleshyError::invalid_param(
                                "side",
                                "flush_to requires side (pos_x/neg_x/pos_y/neg_y/pos_z/neg_z or right/left/top/bottom/front/back)",
                            )
                        })?;
                        ContactConstraintKind::FlushTo {
                            side: s,
                            alignment,
                            offset,
                            frame: frame.unwrap_or(ContactFrame::TargetLocal),
                        }
                    }
                };
                let prefix = match relation {
                    ContactRelation::RestsOn => "rests_on",
                    ContactRelation::FlushTo => "flush_to",
                };
                let mut next = self.scene.clone();
                let cid = id.unwrap_or_else(|| next_constraint_id(&next, prefix));
                let constraint = SurfaceContactConstraint {
                    id: cid.clone(),
                    subject,
                    target: target_spec,
                    constraint: kind,
                    tolerance,
                    enabled: true,
                };
                next.add_contact_constraint(constraint)?;

                let mut warnings = Vec::new();
                let resolution = if resolve {
                    let report = next.solve_contact_constraints(&self.budgets, None, None)?;
                    if !report.conflicts.is_empty()
                        && next.contact_solver.conflict_policy == ConflictPolicy::Reject
                    {
                        return Err(conflict_error(&report.conflicts));
                    }
                    for c in &report.conflicts {
                        warnings.push(c.message.clone());
                    }
                    Some(report)
                } else {
                    None
                };

                self.history
                    .record_snapshot("add_contact_constraint", &self.scene);
                self.scene = next;
                Ok((
                    format!("Added contact constraint '{cid}'"),
                    json!({
                        "constraint_id": cid,
                        "subject": subject,
                        "target": target_spec,
                        "resolution": resolution,
                    }),
                    warnings,
                    None,
                ))
            }
            Command::RemoveContactConstraint { constraint_id } => {
                let mut next = self.scene.clone();
                let removed = next.remove_contact_constraint(&constraint_id)?;
                self.history
                    .record_snapshot("remove_contact_constraint", &self.scene);
                self.scene = next;
                Ok((
                    format!("Removed contact constraint '{constraint_id}'"),
                    json!({ "removed": removed }),
                    vec![],
                    None,
                ))
            }
            Command::ListContactConstraints { object_id } => {
                if let Some(oid) = object_id
                    && !self.scene.objects.contains_key(&oid)
                {
                    return Err(BleshyError::not_found("object", oid));
                }
                let report = self
                    .scene
                    .evaluate_contact_constraints(&self.budgets, None)?;
                let (constraints, statuses, conflicts): (Vec<_>, Vec<_>, Vec<_>) = if let Some(
                    oid,
                ) = object_id
                {
                    let cs: Vec<_> = self
                            .scene
                            .contact_constraints
                            .iter()
                            .filter(|c| {
                                c.subject == oid
                                    || matches!(c.target, ContactTarget::Object { object_id: tid } if tid == oid)
                            })
                            .cloned()
                            .collect();
                    let st: Vec<_> = report
                            .statuses
                            .into_iter()
                            .filter(|s| {
                                s.subject == oid
                                    || matches!(s.target, ContactTarget::Object { object_id: tid } if tid == oid)
                            })
                            .collect();
                    let cf: Vec<_> = report
                        .conflicts
                        .into_iter()
                        .filter(|c| c.objects.contains(&oid))
                        .collect();
                    (cs, st, cf)
                } else {
                    (
                        self.scene.contact_constraints.clone(),
                        report.statuses,
                        report.conflicts,
                    )
                };
                let converged = conflicts.is_empty() && statuses.iter().all(|s| s.satisfied);
                Ok((
                    format!(
                        "Listed {} contact constraint(s) (converged={converged})",
                        constraints.len()
                    ),
                    json!({
                        "solver": self.scene.contact_solver,
                        "constraints": constraints,
                        "converged": converged,
                        "max_residual": report.max_residual,
                        "statuses": statuses,
                        "conflicts": conflicts,
                    }),
                    vec![],
                    None,
                ))
            }
            Command::ConfigureContactSolver {
                tolerance,
                max_iterations,
                auto_resolve,
                conflict_policy,
            } => {
                let mut next_cfg = self.scene.contact_solver;
                if let Some(tol) = tolerance {
                    next_cfg.tolerance = tol;
                }
                if let Some(iters) = max_iterations {
                    next_cfg.max_iterations = iters;
                }
                if let Some(auto) = auto_resolve {
                    next_cfg.auto_resolve = auto;
                }
                if let Some(policy) = conflict_policy {
                    next_cfg.conflict_policy = policy;
                }
                next_cfg.validate()?;
                self.history
                    .record_snapshot("configure_contact_solver", &self.scene);
                self.scene.contact_solver = next_cfg;
                self.scene.revision = self.scene.revision.next();
                Ok((
                    format!(
                        "Configured contact solver (tol={:.4}m, max_iters={}, auto_resolve={})",
                        next_cfg.tolerance, next_cfg.max_iterations, next_cfg.auto_resolve
                    ),
                    json!({ "solver": next_cfg }),
                    vec![],
                    None,
                ))
            }
            Command::SolveContactConstraints {
                tolerance,
                max_iterations,
                fail_on_conflict,
            } => {
                let mut next = self.scene.clone();
                let report =
                    next.solve_contact_constraints(&self.budgets, tolerance, max_iterations)?;
                if !report.conflicts.is_empty()
                    && (fail_on_conflict
                        || next.contact_solver.conflict_policy == ConflictPolicy::Reject)
                {
                    return Err(conflict_error(&report.conflicts));
                }
                let warnings: Vec<String> =
                    report.conflicts.iter().map(|c| c.message.clone()).collect();
                if !report.resolved_objects.is_empty() {
                    self.history
                        .record_snapshot("solve_contact_constraints", &self.scene);
                    self.scene = next;
                }
                Ok((
                    format!(
                        "Solved contact constraints: converged={}, moved={}, conflicts={}",
                        report.converged,
                        report.resolved_objects.len(),
                        report.conflicts.len()
                    ),
                    json!(report),
                    warnings,
                    None,
                ))
            }
            Command::AddModifier {
                object_id,
                name,
                modifier,
            } => {
                let mut next = self.scene.clone();
                let idx = next
                    .objects
                    .get_mut(&object_id)
                    .ok_or_else(|| BleshyError::not_found("object", object_id))?
                    .modifiers
                    .push(&name, modifier, &self.budgets)?;
                let rm = next.resolve_object_render_mesh(object_id, &self.budgets)?;
                let tris = rm.as_ref().map_or(0, |r| r.triangle_count());
                let mut data =
                    json!({ "object_id": object_id, "modifier_index": idx, "triangles": tris });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history
                    .record_snapshot(format!("add_modifier_{name}"), &self.scene);
                self.scene = next;
                Ok((
                    format!("Added modifier '{name}' at slot {idx} ({tris} tris)"),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::ApplyModifiers { object_id } => {
                let mut next = self.scene.clone();
                let rm = next
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let new_em = EditableMesh::from_render_mesh(&rm);
                let tris = rm.triangle_count();
                let new_mid = next.add_mesh(MeshAsset {
                    id: bleshy_core::MeshId::new(),
                    name: format!("{}_baked", next.objects[&object_id].name),
                    editable: Some(Arc::new(new_em)),
                    render: rm,
                    revision: next.revision.next(),
                });
                let obj = next.objects.get_mut(&object_id).unwrap();
                obj.mesh = Some(new_mid);
                obj.modifiers = bleshy_geometry::ModifierStack::new();
                obj.evaluated_mesh = None;
                obj.evaluated_mesh_key = None;
                let mut data =
                    json!({ "object_id": object_id, "mesh_id": new_mid, "triangles": tris });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("apply_modifiers", &self.scene);
                self.scene = next;
                Ok((
                    format!("Applied modifier stack permanently ({tris} tris)"),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::BooleanOp {
                name,
                lhs_object,
                rhs_object,
                operation,
                allow_sdf_fallback,
            } => {
                self.scene.update_world_transforms();
                let lhs_em = self.world_editable_mesh(lhs_object)?;
                let rhs_em = self.world_editable_mesh(rhs_object)?;
                let (res, rep) = execute_boolean(
                    &lhs_em,
                    &rhs_em,
                    operation,
                    BooleanOptions {
                        allow_sdf_fallback,
                        ..Default::default()
                    },
                    &self.budgets,
                )?;
                let tris = rep.stats.triangle_count;
                self.history
                    .record_snapshot(format!("boolean_{name}"), &self.scene);
                let mid = self.scene.add_mesh(MeshAsset::from_editable(&name, res));
                let oid = self.scene.create_object(
                    &name,
                    Some(mid),
                    Transform::IDENTITY,
                    None,
                    &self.budgets,
                )?;
                Ok((
                    format!("Boolean {operation:?} produced '{name}' ({tris} tris)"),
                    json!({ "object_id": oid, "mesh_id": mid, "report": rep }),
                    rep.warnings,
                    Some(tris),
                ))
            }
            Command::Subdivide {
                object_id,
                levels,
                catmull_clark: use_cc,
            } => {
                let em = self.object_editable_mesh(object_id)?;
                let next_em = if use_cc {
                    catmull_clark(&em, levels, &self.budgets)?
                } else {
                    loop_subdivide(&em, levels, &self.budgets)?
                };
                let mut next = self.scene.clone();
                let tris = replace_object_editable_in(&mut next, object_id, next_em)?;
                let mut data = json!({ "object_id": object_id, "triangles": tris });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("subdivide", &self.scene);
                self.scene = next;
                Ok((
                    format!(
                        "Subdivided object {} level {levels} -> {tris} tris",
                        object_id.short()
                    ),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::Smooth {
                object_id,
                iterations,
                lambda,
            } => {
                let mut em = self.object_editable_mesh(object_id)?;
                smooth_taubin(&mut em, iterations, lambda, lambda * 1.06, true);
                let mut next = self.scene.clone();
                let tris = replace_object_editable_in(&mut next, object_id, em)?;
                let mut data = json!({ "object_id": object_id, "triangles": tris });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("smooth", &self.scene);
                self.scene = next;
                Ok((
                    format!("Applied Taubin smooth ({iterations} iters)"),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::Decimate {
                object_id,
                target_triangles,
                preserve_boundaries,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let (dec, rep) = decimate_qem(
                    &rm,
                    DecimateOptions {
                        target_triangles,
                        preserve_boundaries,
                        ..Default::default()
                    },
                );
                let mut next = self.scene.clone();
                let new_mid = next.add_mesh(MeshAsset::from_render(
                    format!("{}_decimated", next.objects[&object_id].name),
                    dec,
                ));
                let obj = next.objects.get_mut(&object_id).unwrap();
                obj.mesh = Some(new_mid);
                obj.modifiers = bleshy_geometry::ModifierStack::new();
                obj.evaluated_mesh = None;
                obj.evaluated_mesh_key = None;
                let mut data = json!({ "object_id": object_id, "report": rep });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("decimate", &self.scene);
                self.scene = next;
                Ok((
                    format!(
                        "Decimated {} -> {} tris",
                        rep.input_triangles, rep.output_triangles
                    ),
                    data,
                    warnings,
                    Some(rep.output_triangles),
                ))
            }
            Command::GenerateUvs {
                object_id,
                projection,
                angle_threshold_deg,
                atlas_resolution,
                padding_px,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let mut copy = (*rm).clone();
                let data = if let Some(proj) = projection {
                    project_uvs(&mut copy, proj);
                    json!({ "object_id": object_id, "mode": "projection" })
                } else {
                    let rep = unwrap_angle_charts(
                        &mut copy,
                        angle_threshold_deg,
                        atlas_resolution,
                        padding_px,
                    );
                    json!({ "object_id": object_id, "atlas": rep })
                };
                self.history.record_snapshot("generate_uvs", &self.scene);
                let tris = copy.triangle_count();
                self.replace_object_render(object_id, copy)?;
                Ok((
                    "Generated UVs and orthogonalized tangents".into(),
                    data,
                    vec![],
                    Some(tris),
                ))
            }
            Command::PackUvs {
                object_id,
                atlas_resolution,
                padding_px,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let mut copy = (*rm).clone();
                let rep = pack_uv_atlas(&mut copy, atlas_resolution, padding_px, true);
                self.history.record_snapshot("pack_uvs", &self.scene);
                let tris = copy.triangle_count();
                self.replace_object_render(object_id, copy)?;
                Ok((
                    format!(
                        "Packed {} UV islands (utilization {:.1}%)",
                        rep.island_count,
                        rep.utilization * 100.0
                    ),
                    json!({ "object_id": object_id, "atlas": rep }),
                    vec![],
                    Some(tris),
                ))
            }
            Command::InspectMesh { object_id } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let stats = rm.compute_stats();
                Ok((
                    format!(
                        "Mesh stats: {} verts, {} tris",
                        stats.vertex_count, stats.triangle_count
                    ),
                    json!({ "object_id": object_id, "stats": stats }),
                    vec![],
                    Some(stats.triangle_count),
                ))
            }
            Command::ValidateMesh {
                object_id,
                check_self_intersections,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let rep = validate_mesh(&rm, check_self_intersections);
                Ok((
                    format!(
                        "Validation valid={} ({} defects)",
                        rep.valid,
                        rep.defects.len()
                    ),
                    json!({ "object_id": object_id, "report": rep }),
                    vec![],
                    Some(rep.stats.triangle_count),
                ))
            }
            Command::RepairMesh { object_id } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let mut copy = (*rm).clone();
                let rep = repair_mesh(&mut copy, &RepairOptions::default())?;
                let tris = copy.triangle_count();
                let mut next = self.scene.clone();
                replace_object_render_in(&mut next, object_id, copy)?;
                let mut data = json!({ "object_id": object_id, "repair": rep });
                let mut warnings = Vec::new();
                if let Some(report) = resolve_contacts_for_candidate(&mut next, &self.budgets)? {
                    attach_contact_report(&mut data, &mut warnings, &report);
                }
                self.history.record_snapshot("repair_mesh", &self.scene);
                self.scene = next;
                Ok((
                    format!(
                        "Repaired mesh (welded={}, holes_filled={})",
                        rep.vertices_welded, rep.holes_filled
                    ),
                    data,
                    warnings,
                    Some(tris),
                ))
            }
            Command::CreateMaterial {
                name,
                base_color_hex,
                metallic,
                roughness,
            } => {
                let mut def = MaterialDefinition::new(&name);
                if let Some(hex) = base_color_hex {
                    def.base_color = LinearColor::from_hex(&hex)?;
                }
                if let Some(m) = metallic {
                    def.metallic = m;
                }
                if let Some(r) = roughness {
                    def.roughness = r;
                }
                def.validate()?;
                self.history
                    .record_snapshot(format!("create_mat_{name}"), &self.scene);
                let id = self.scene.materials.insert_definition(def);
                Ok((
                    format!("Created material '{name}' ({})", id.short()),
                    json!({ "material_id": id }),
                    vec![],
                    None,
                ))
            }
            Command::CreateMaterialFromPreset { name, preset } => {
                let mut def = build_preset_material(preset);
                if let Some(n) = name {
                    def.name = n;
                }
                let label = def.name.clone();
                self.history
                    .record_snapshot(format!("preset_{label}"), &self.scene);
                let id = self.scene.materials.insert_definition(def);
                Ok((
                    format!("Created preset material '{label}' ({preset:?})"),
                    json!({ "material_id": id, "preset": preset }),
                    vec![],
                    None,
                ))
            }
            Command::AssignMaterial {
                object_id,
                slot,
                material_id,
            } => {
                self.history.record_snapshot("assign_material", &self.scene);
                self.scene.assign_material(object_id, slot, material_id)?;
                Ok((
                    format!(
                        "Assigned material {} to object {} slot {slot}",
                        material_id.short(),
                        object_id.short()
                    ),
                    json!({ "object_id": object_id, "slot": slot, "material_id": material_id }),
                    vec![],
                    None,
                ))
            }
            Command::SetBaseColor { material_id, hex } => {
                let col = LinearColor::from_hex(&hex)?;
                self.history.record_snapshot("set_base_color", &self.scene);
                let mat = self.scene.materials.get_definition_mut(material_id)?;
                mat.base_color = col;
                mat.revision = mat.revision.next();
                self.scene.revision = self.scene.revision.next();
                Ok((
                    format!("Updated base color of {} to {hex}", material_id.short()),
                    json!({ "material_id": material_id, "hex": hex }),
                    vec![],
                    None,
                ))
            }
            Command::AdjustPbr {
                material_id,
                metallic,
                roughness,
                opacity,
            } => {
                self.history.record_snapshot("adjust_pbr", &self.scene);
                let mat = self.scene.materials.get_definition_mut(material_id)?;
                if let Some(m) = metallic {
                    mat.metallic = m.clamp(0.0, 1.0);
                }
                if let Some(r) = roughness {
                    mat.roughness = r.clamp(0.04, 1.0);
                }
                if let Some(o) = opacity {
                    mat.opacity = o.clamp(0.0, 1.0);
                }
                mat.validate()?;
                mat.revision = mat.revision.next();
                self.scene.revision = self.scene.revision.next();
                Ok((
                    format!("Adjusted PBR parameters of {}", material_id.short()),
                    json!({ "material_id": material_id, "metallic": mat.metallic, "roughness": mat.roughness }),
                    vec![],
                    None,
                ))
            }
            Command::AddMaterialLayer { material_id, layer } => {
                self.history
                    .record_snapshot("add_material_layer", &self.scene);
                let mat = self.scene.materials.get_definition_mut(material_id)?;
                let name = layer.name.clone();
                mat.layers.layers.push(layer);
                mat.revision = mat.revision.next();
                Ok((
                    format!("Added material layer '{name}'"),
                    json!({ "material_id": material_id, "layer_count": mat.layers.layers.len() }),
                    vec![],
                    None,
                ))
            }
            Command::ApplyGradient {
                material_id,
                from_hex,
                to_hex,
                angle_deg,
            } => {
                let c0 = LinearColor::from_hex(&from_hex)?;
                let c1 = LinearColor::from_hex(&to_hex)?;
                self.history.record_snapshot("apply_gradient", &self.scene);
                let mat = self.scene.materials.get_definition_mut(material_id)?;
                mat.layers.layers.push(MaterialLayer {
                    name: "gradient_overlay".into(),
                    enabled: true,
                    opacity: 1.0,
                    blend_mode: bleshy_material::BlendMode::Normal,
                    mask: bleshy_material::LayerMask::Constant { value: 1.0 },
                    color: Some(ColorSource::LinearGradient {
                        ramp: ColorRamp {
                            stops: vec![
                                ColorStop {
                                    position: 0.0,
                                    color: c0,
                                },
                                ColorStop {
                                    position: 1.0,
                                    color: c1,
                                },
                            ],
                        },
                        angle_deg,
                        object_space: true,
                    }),
                    roughness: None,
                    metallic: None,
                    height_bump: 0.0,
                });
                mat.revision = mat.revision.next();
                Ok((
                    format!(
                        "Applied gradient {from_hex} -> {to_hex} to {}",
                        material_id.short()
                    ),
                    json!({ "material_id": material_id }),
                    vec![],
                    None,
                ))
            }
            Command::ApplyProceduralTexture {
                material_id,
                kind,
                resolution,
                scale,
                seed,
                generate_normal_map,
            } => {
                let mat_snapshot = self.scene.materials.resolve(material_id)?;
                let base_spec = ProceduralTextureSpec {
                    name: format!("{}_{kind:?}", mat_snapshot.name),
                    kind,
                    role: TextureRole::BaseColor,
                    width: resolution,
                    height: resolution,
                    seed,
                    scale,
                    octaves: 5,
                    domain_warp: 0.08,
                    ramp: Some(ColorRamp::two_stop(
                        LinearColor::rgb(
                            mat_snapshot.base_color.r * 0.55,
                            mat_snapshot.base_color.g * 0.55,
                            mat_snapshot.base_color.b * 0.55,
                        ),
                        mat_snapshot.base_color,
                    )),
                };
                let color_tex = generate_procedural_texture(&base_spec, &self.budgets)?;
                let normal_tex = if generate_normal_map {
                    let h_spec = ProceduralTextureSpec {
                        role: TextureRole::Height,
                        ramp: None,
                        ..base_spec.clone()
                    };
                    let h = generate_procedural_texture(&h_spec, &self.budgets)?;
                    Some(height_to_normal_texture(&h, 2.2, &self.budgets)?)
                } else {
                    None
                };

                self.history
                    .record_snapshot("apply_procedural_texture", &self.scene);
                let bc_id = self.scene.add_texture_checked(color_tex, &self.budgets)?;
                let nm_id = match normal_tex {
                    Some(nt) => Some(self.scene.add_texture_checked(nt, &self.budgets)?),
                    None => None,
                };
                let mat = self.scene.materials.get_definition_mut(material_id)?;
                mat.textures.base_color = Some(bc_id);
                mat.base_color = LinearColor::WHITE;
                if let Some(nid) = nm_id {
                    mat.textures.normal = Some(nid);
                }
                mat.revision = mat.revision.next();
                Ok((
                    format!(
                        "Generated procedural {kind:?} ({resolution}x{resolution}) on {}",
                        material_id.short()
                    ),
                    json!({ "material_id": material_id, "base_color_texture": bc_id, "normal_texture": nm_id }),
                    vec![],
                    None,
                ))
            }
            Command::BakeMaterial {
                object_id,
                material_id,
                resolution,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let mat = self.scene.materials.resolve(material_id)?;
                let opts = BakeOptions {
                    width: resolution,
                    height: resolution,
                    ..Default::default()
                };
                let baked =
                    bake_material_maps(&rm, &mat, &opts, &self.budgets, &CancellationToken::new())?;
                let rep = baked.report.clone();
                self.history.record_snapshot("bake_material", &self.scene);
                let bc_id = self
                    .scene
                    .add_texture_checked(baked.base_color, &self.budgets)?;
                let mr_id = self
                    .scene
                    .add_texture_checked(baked.metallic_roughness, &self.budgets)?;
                let nm_id = self
                    .scene
                    .add_texture_checked(baked.normal, &self.budgets)?;
                let mdef = self.scene.materials.get_definition_mut(material_id)?;
                // Neutralize scalar multipliers so baked PBR textures are not double-multiplied in shader.
                mdef.base_color = LinearColor::WHITE;
                mdef.metallic = 1.0;
                mdef.roughness = 1.0;
                mdef.textures.base_color = Some(bc_id);
                mdef.textures.metallic_roughness = Some(mr_id);
                mdef.textures.normal = Some(nm_id);
                mdef.revision = mdef.revision.next();
                Ok((
                    format!(
                        "Baked {resolution}x{resolution} PBR maps (coverage {:.1}%)",
                        rep.coverage_ratio * 100.0
                    ),
                    json!({ "material_id": material_id, "base_color": bc_id, "metallic_roughness": mr_id, "normal": nm_id, "report": rep }),
                    vec![],
                    None,
                ))
            }
            Command::BakeHighToLowNormal {
                low_object_id,
                high_object_id,
                material_id,
                resolution,
            } => {
                let low_rm = self
                    .scene
                    .resolve_object_render_mesh(low_object_id, &self.budgets)?
                    .ok_or_else(|| {
                        BleshyError::new(ErrorCode::NotFound, "low object has no mesh")
                    })?;
                let high_rm = self
                    .scene
                    .resolve_object_render_mesh(high_object_id, &self.budgets)?
                    .ok_or_else(|| {
                        BleshyError::new(ErrorCode::NotFound, "high object has no mesh")
                    })?;
                let opts = BakeOptions {
                    width: resolution,
                    height: resolution,
                    ..Default::default()
                };
                let (nm_tex, rep) = bake_high_to_low_normal(
                    &low_rm,
                    &high_rm,
                    &opts,
                    &self.budgets,
                    &CancellationToken::new(),
                )?;
                self.history
                    .record_snapshot("bake_high_to_low", &self.scene);
                let nm_id = self.scene.add_texture_checked(nm_tex, &self.budgets)?;
                let mdef = self.scene.materials.get_definition_mut(material_id)?;
                mdef.textures.normal = Some(nm_id);
                mdef.revision = mdef.revision.next();
                Ok((
                    format!(
                        "Baked {resolution}x{resolution} tangent normal map (missed={})",
                        rep.missed_rays
                    ),
                    json!({ "material_id": material_id, "normal": nm_id, "report": rep }),
                    vec![],
                    Some(low_rm.triangle_count()),
                ))
            }
            Command::BakeAmbientOcclusion {
                object_id,
                material_id,
                resolution,
                samples,
            } => {
                let rm = self
                    .scene
                    .resolve_object_render_mesh(object_id, &self.budgets)?
                    .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
                let opts = BakeOptions {
                    width: resolution,
                    height: resolution,
                    ao_samples: samples,
                    ..Default::default()
                };
                let (ao_tex, rep) =
                    bake_ambient_occlusion(&rm, &opts, &self.budgets, &CancellationToken::new())?;
                self.history.record_snapshot("bake_ao", &self.scene);
                let ao_id = self.scene.add_texture_checked(ao_tex, &self.budgets)?;
                let mdef = self.scene.materials.get_definition_mut(material_id)?;
                mdef.textures.occlusion = Some(ao_id);
                mdef.revision = mdef.revision.next();
                Ok((
                    format!("Baked {resolution}x{resolution} AO map ({samples} spp)"),
                    json!({ "material_id": material_id, "occlusion": ao_id, "report": rep }),
                    vec![],
                    Some(rm.triangle_count()),
                ))
            }
            Command::InspectMaterial { material_id } => {
                let mat = self.scene.materials.resolve(material_id)?;
                Ok((
                    format!(
                        "Material '{}' ({:?}, metallic={:.2}, roughness={:.2})",
                        mat.name, mat.shading_model, mat.metallic, mat.roughness
                    ),
                    json!({
                        "material_id": mat.id,
                        "name": mat.name,
                        "shading_model": mat.shading_model,
                        "base_color_hex": mat.base_color.to_srgb_u8().to_hex(),
                        "metallic": mat.metallic,
                        "roughness": mat.roughness,
                        "opacity": mat.opacity,
                        "layer_count": mat.layers.layers.len(),
                        "has_graph": mat.graph.is_some(),
                        "textures": mat.textures,
                    }),
                    vec![],
                    None,
                ))
            }
            Command::ExportMaterial { material_id, path } => {
                validate_safe_path(&path)?;
                let mat = self.scene.materials.resolve(material_id)?;
                if let Some(p) = path.parent()
                    && !p.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(p)?;
                }
                std::fs::write(&path, serde_json::to_string_pretty(&mat)?)?;
                Ok((
                    format!("Exported material '{}' to {}", mat.name, path.display()),
                    json!({ "path": path }),
                    vec![],
                    None,
                ))
            }
            Command::SetCamera {
                position,
                target,
                fov_y_deg,
            } => {
                let cam = self
                    .scene
                    .cameras
                    .entry(self.scene.active_camera.clone())
                    .or_default();
                cam.position = position;
                cam.target = target;
                cam.projection = bleshy_scene::CameraProjection::Perspective { fov_y_deg };
                Ok((
                    format!("Updated camera pose eye={position:?} target={target:?}"),
                    json!({ "camera": cam }),
                    vec![],
                    None,
                ))
            }
            Command::FrameCamera { view, margin } => {
                let bounds = self.scene.subject_bounds();
                let cam = self
                    .scene
                    .cameras
                    .entry(self.scene.active_camera.clone())
                    .or_default();
                cam.frame_aabb(&bounds, view, margin);
                Ok((
                    format!("Framed camera on scene from {view:?}"),
                    json!({ "camera": cam }),
                    vec![],
                    None,
                ))
            }
            Command::SetLightingPreset { preset } => {
                self.scene.apply_lighting_preset(preset);
                Ok((
                    format!("Applied lighting preset {preset:?}"),
                    json!({ "preset": preset, "light_count": self.scene.lights.len() }),
                    vec![],
                    None,
                ))
            }
            Command::AddLight { light } => {
                self.history.record_snapshot("add_light", &self.scene);
                let name = light.name.clone();
                self.scene.lights.push(light);
                self.scene.revision = self.scene.revision.next();
                Ok((
                    format!("Added light '{name}' (total {})", self.scene.lights.len()),
                    json!({ "light_count": self.scene.lights.len() }),
                    vec![],
                    None,
                ))
            }
            Command::RenderView {
                output_path,
                width,
                height,
                pass,
                quality,
                transparent_bg,
                backend,
            } => {
                validate_safe_path(&output_path)?;
                let mut cfg = RenderConfig::from_preset(quality);
                cfg.width = width;
                cfg.height = height;
                cfg.pass = pass;
                if transparent_bg {
                    cfg.background = BackgroundMode::Transparent;
                }
                let budgets = self.budgets.clone();
                let (_, meta) = match backend {
                    RenderBackend::CpuOnly => {
                        let cpu = CpuRasterRenderer::new(budgets);
                        cpu.render_to_png(&mut self.scene, &cfg, &output_path)?
                    }
                    RenderBackend::Gpu => {
                        let _ = self.renderer_mut()?;
                        let mut gpu = self.renderer.take().unwrap();
                        let res = gpu.render_to_png(&mut self.scene, &cfg, &budgets, &output_path);
                        self.renderer = Some(gpu);
                        res?
                    }
                    RenderBackend::Auto => {
                        if self.renderer_mut().is_ok() {
                            let mut gpu = self.renderer.take().unwrap();
                            let res =
                                gpu.render_to_png(&mut self.scene, &cfg, &budgets, &output_path);
                            self.renderer = Some(gpu);
                            res?
                        } else {
                            let cpu = CpuRasterRenderer::new(budgets);
                            cpu.render_to_png(&mut self.scene, &cfg, &output_path)?
                        }
                    }
                };
                Ok((
                    format!(
                        "Rendered {pass:?} ({width}x{height}) via {} in {:.1}ms -> {}",
                        meta.backend,
                        meta.render_duration_ms,
                        output_path.display()
                    ),
                    json!({ "metadata": meta }),
                    meta.warnings,
                    Some(meta.triangle_count),
                ))
            }
            Command::RenderTurntable(shot) => shot.render(self),
            Command::RenderMultiAngle {
                output_dir,
                prefix,
                resolution,
                contact_sheet,
            } => {
                validate_safe_path(&output_dir)?;
                let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
                cfg.width = resolution;
                cfg.height = resolution;
                let budgets = self.budgets.clone();
                let _ = self.renderer_mut()?;
                let mut gpu = self.renderer.take().unwrap();
                let res = gpu.render_multi_angle(
                    &mut self.scene,
                    InspectionView::all_standard(),
                    &cfg,
                    &budgets,
                    &output_dir,
                    &prefix,
                    contact_sheet,
                );
                self.renderer = Some(gpu);
                let report = res?;
                Ok((
                    format!(
                        "Rendered {} viewpoints in {:.1}ms",
                        report.view_outputs.len(),
                        report.total_duration_ms
                    ),
                    json!({ "report": report }),
                    vec![],
                    None,
                ))
            }
            Command::ValidateMultiView(config) => {
                let mut pooled_gpu = match config.backend {
                    RenderBackend::CpuOnly => None,
                    RenderBackend::Gpu => {
                        let _ = self.renderer_mut()?;
                        self.renderer.take()
                    }
                    RenderBackend::Auto => {
                        if self.renderer_mut().is_ok() {
                            self.renderer.take()
                        } else {
                            None
                        }
                    }
                };
                let res = multiview_eval::evaluate_scene_multiview_with_gpu(
                    &self.scene,
                    &self.budgets,
                    &config,
                    pooled_gpu.as_mut(),
                );
                if let Some(gpu) = pooled_gpu {
                    self.renderer = Some(gpu);
                }
                let report = res?;
                let warnings: Vec<String> = report
                    .defects
                    .iter()
                    .take(12)
                    .map(|d| d.detail.clone())
                    .collect();
                Ok((
                    format!(
                        "Multi-view validation: passed={}, score={:.1}/100 ({} views, {} defects, {} hidden) in {:.1}ms [{}]",
                        report.passed,
                        report.aggregate_score,
                        report.views.len(),
                        report.defects.len(),
                        report.hidden_defect_count,
                        report.elapsed_ms,
                        report.backend
                    ),
                    json!(report),
                    warnings,
                    Some(report.total_triangles),
                ))
            }
            Command::CompareReference {
                rendered_path,
                reference_path,
                heatmap_path,
            } => {
                validate_safe_path(&rendered_path)?;
                validate_safe_path(&reference_path)?;
                let r_img = load_rgba_image(&rendered_path, &self.budgets)?;
                let ref_img = load_rgba_image(&reference_path, &self.budgets)?;
                let rep = compare_images(&r_img, &ref_img);
                if let Some(hp) = heatmap_path {
                    validate_safe_path(&hp)?;
                    bleshy_evaluation::save_difference_heatmap(&r_img, &ref_img, &hp)?;
                }
                Ok((
                    format!(
                        "Visual comparison: SSIM={:.3}, IoU={:.3}, RMSE={:.4}",
                        rep.ssim, rep.silhouette_iou, rep.rmse
                    ),
                    json!({ "comparison": rep }),
                    vec![],
                    None,
                ))
            }
            Command::AnalyzeReferenceColor {
                region,
                rendered_path,
                reference_path,
                palette_k,
            } => {
                validate_safe_path(&rendered_path)?;
                validate_safe_path(&reference_path)?;
                let r_img = load_rgba_image(&rendered_path, &self.budgets)?;
                let ref_img = load_rgba_image(&reference_path, &self.budgets)?;
                let rep = analyze_region_color(&region, &ref_img, &r_img, None, palette_k);
                Ok((
                    format!(
                        "Analyzed region '{region}': Delta-E2000={:.2}",
                        rep.delta_e_2000_mean
                    ),
                    json!({ "analysis": rep }),
                    vec![],
                    None,
                ))
            }
            Command::BeginTransaction { label } => {
                self.history.begin_transaction(&label, &self.scene)?;
                Ok((
                    format!("Began transaction '{label}'"),
                    json!({ "label": label }),
                    vec![],
                    None,
                ))
            }
            Command::CommitTransaction => {
                let label = self.history.commit_transaction()?;
                Ok((
                    format!("Committed transaction '{label}'"),
                    json!({ "label": label }),
                    vec![],
                    None,
                ))
            }
            Command::RollbackTransaction => {
                let label = self.history.rollback_transaction(&mut self.scene)?;
                Ok((
                    format!("Rolled back transaction '{label}'"),
                    json!({ "label": label }),
                    vec![],
                    None,
                ))
            }
            Command::Undo => {
                let label = self.history.undo(&mut self.scene)?;
                Ok((
                    format!("Undid '{label}'"),
                    json!({ "undone": label }),
                    vec![],
                    None,
                ))
            }
            Command::Redo => {
                let label = self.history.redo(&mut self.scene)?;
                Ok((
                    format!("Redid '{label}'"),
                    json!({ "redone": label }),
                    vec![],
                    None,
                ))
            }
            Command::CreateCheckpoint { label } => {
                let id = self.history.create_checkpoint(&label, &self.scene);
                Ok((
                    format!("Created checkpoint '{label}' ({})", id.short()),
                    json!({ "checkpoint_id": id, "label": label }),
                    vec![],
                    None,
                ))
            }
            Command::RestoreCheckpoint { checkpoint_id } => {
                let label = self
                    .history
                    .restore_checkpoint(checkpoint_id, &mut self.scene)?;
                Ok((
                    format!("Restored checkpoint '{label}'"),
                    json!({ "checkpoint_id": checkpoint_id, "label": label }),
                    vec![],
                    None,
                ))
            }
            Command::DeleteCheckpoint { checkpoint_id } => {
                let label = self.history.delete_checkpoint(checkpoint_id)?;
                Ok((
                    format!("Deleted checkpoint '{label}'"),
                    json!({ "checkpoint_id": checkpoint_id, "remaining": self.history.checkpoint_count() }),
                    vec![],
                    None,
                ))
            }
            Command::ListHistory => {
                let entries = self.history.entries();
                Ok((
                    format!("History has {} undo snapshots", entries.len()),
                    json!({ "entries": entries, "in_transaction": self.history.in_transaction() }),
                    vec![],
                    None,
                ))
            }
            Command::ExportGodotLods {
                output_dir,
                object_id,
                collision,
                distances,
            } => {
                let report = bleshy_io::godot::export_godot_lods(
                    &self.scene,
                    &output_dir,
                    object_id,
                    collision,
                    distances,
                    &self.budgets,
                )?;
                let mut data = json!(report);
                data["output_dir"] = json!(output_dir);
                Ok(("Exported Godot LOD bundle".into(), data, vec![], None))
            }
            Command::ExportGodotProp {
                path,
                object_id,
                collision,
            } => {
                let report = bleshy_io::godot::export_godot_prop(
                    &self.scene,
                    &path,
                    object_id,
                    collision,
                    &self.budgets,
                )?;
                let mut data = json!(report);
                data["path"] = json!(path);
                data["collision"] = json!(collision);
                Ok(("Exported static Godot prop".into(), data, vec![], None))
            }
            Command::ExportAsset { path, object_id } => {
                let fmt = AssetFormat::from_path(&path)?;
                match fmt {
                    AssetFormat::Glb => export_glb(&mut self.scene, &path)?,
                    AssetFormat::Gltf => export_gltf(&mut self.scene, &path)?,
                    AssetFormat::NativeScene => save_native_scene(&self.scene, &path)?,
                    AssetFormat::Obj | AssetFormat::Stl => {
                        let oid = object_id
                            .or_else(|| self.scene.objects.keys().next().copied())
                            .ok_or_else(|| {
                                BleshyError::new(ErrorCode::NotFound, "no mesh object to export")
                            })?;
                        let rm = self
                            .scene
                            .resolve_object_render_mesh(oid, &self.budgets)?
                            .ok_or_else(|| {
                                BleshyError::new(ErrorCode::NotFound, "object has no mesh")
                            })?;
                        if fmt == AssetFormat::Obj {
                            export_obj(&rm, &path)?;
                        } else {
                            export_stl_binary(&rm, &path)?;
                        }
                    }
                    AssetFormat::NativeAsset => save_native_scene(&self.scene, &path)?,
                }
                Ok((
                    format!("Exported asset to {}", path.display()),
                    json!({ "path": path }),
                    vec![],
                    None,
                ))
            }
            Command::ImportAsset { path } => {
                let fmt = AssetFormat::from_path(&path)?;
                self.history.record_snapshot("import_asset", &self.scene);
                match fmt {
                    AssetFormat::Glb | AssetFormat::Gltf => {
                        let imported = import_gltf_or_glb(&path, &self.budgets)?;
                        self.scene = imported;
                        Ok((
                            format!(
                                "Imported glTF/GLB scene ({} objects)",
                                self.scene.objects.len()
                            ),
                            json!({ "objects": self.scene.objects.len() }),
                            vec![],
                            None,
                        ))
                    }
                    AssetFormat::Obj | AssetFormat::Stl => {
                        let rm = if fmt == AssetFormat::Obj {
                            import_obj(&path, &self.budgets)?
                        } else {
                            import_stl(&path, &self.budgets)?
                        };
                        let tris = rm.triangle_count();
                        let name = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("imported");
                        let mid = self.scene.add_mesh(MeshAsset::from_render(name, rm));
                        let oid = self.scene.create_object(
                            name,
                            Some(mid),
                            Transform::IDENTITY,
                            None,
                            &self.budgets,
                        )?;
                        Ok((
                            format!("Imported '{name}' ({tris} tris)"),
                            json!({ "object_id": oid, "mesh_id": mid, "triangles": tris }),
                            vec![],
                            Some(tris),
                        ))
                    }
                    AssetFormat::NativeScene | AssetFormat::NativeAsset => {
                        self.scene = load_native_scene(&path, &self.budgets)?;
                        Ok((
                            format!("Loaded native scene '{}'", self.scene.name),
                            json!({ "scene_id": self.scene.id }),
                            vec![],
                            None,
                        ))
                    }
                }
            }
        }
    }

    fn insert_recipe_parts(
        &mut self,
        prefix: &str,
        transform: Transform,
        parts: Vec<bleshy_geometry::RecipePart>,
    ) -> BleshyResult<(ObjectId, Vec<Value>, usize)> {
        let root_id = self
            .scene
            .create_object(prefix, None, transform, None, &self.budgets)?;
        let mut part_records = Vec::with_capacity(parts.len());
        let mut total_tris = 0usize;
        for part in parts {
            let full_name = format!("{prefix}_{}", part.name);
            let asset = MeshAsset::from_editable(&full_name, part.mesh);
            let tris = asset.render.triangle_count();
            total_tris += tris;
            let mid = self.scene.add_mesh(asset);
            let oid = self.scene.create_object(
                &full_name,
                Some(mid),
                part.transform,
                Some(root_id),
                &self.budgets,
            )?;
            if let Some(preset) = parse_preset_name(&part.suggested_material) {
                let mat = build_preset_material(preset);
                let mat_id = self.scene.materials.insert_definition(mat);
                let _ = self.scene.assign_material(oid, 0, mat_id);
            }
            part_records.push(json!({
                "object_id": oid,
                "name": full_name,
                "region": part.region,
                "triangles": tris,
            }));
        }
        Ok((root_id, part_records, total_tris))
    }

    fn object_editable_mesh(&mut self, object_id: ObjectId) -> BleshyResult<EditableMesh> {
        let rm = self
            .scene
            .resolve_object_render_mesh(object_id, &self.budgets)?
            .ok_or_else(|| BleshyError::new(ErrorCode::NotFound, "object has no mesh"))?;
        let obj = &self.scene.objects[&object_id];
        if obj.modifiers.is_empty()
            && let Some(mid) = obj.mesh
            && let Some(em) = self
                .scene
                .meshes
                .get(&mid)
                .and_then(|a| a.editable.as_ref())
        {
            return Ok((**em).clone());
        }
        Ok(EditableMesh::from_render_mesh(&rm))
    }

    fn world_editable_mesh(&mut self, object_id: ObjectId) -> BleshyResult<EditableMesh> {
        let mut em = self.object_editable_mesh(object_id)?;
        let m = self.scene.objects[&object_id].world_matrix;
        for v in &mut em.vertices {
            v.position = m.transform_point3(v.position);
            v.normal = None;
        }
        Ok(em)
    }

    fn replace_object_render(
        &mut self,
        object_id: ObjectId,
        rm: bleshy_mesh::RenderMesh,
    ) -> BleshyResult<()> {
        replace_object_render_in(&mut self.scene, object_id, rm)
    }
}

fn replace_object_editable_in(
    scene: &mut Scene,
    object_id: ObjectId,
    em: EditableMesh,
) -> BleshyResult<usize> {
    let name = scene.objects[&object_id].name.clone();
    let asset = MeshAsset::from_editable(name, em);
    let tris = asset.render.triangle_count();
    let mid = scene.add_mesh(asset);
    let obj = scene.objects.get_mut(&object_id).unwrap();
    obj.mesh = Some(mid);
    obj.evaluated_mesh = None;
    obj.evaluated_mesh_key = None;
    Ok(tris)
}

fn replace_object_render_in(
    scene: &mut Scene,
    object_id: ObjectId,
    rm: bleshy_mesh::RenderMesh,
) -> BleshyResult<()> {
    let name = scene.objects[&object_id].name.clone();
    let asset = MeshAsset::from_render(name, rm);
    let mid = scene.add_mesh(asset);
    let obj = scene.objects.get_mut(&object_id).unwrap();
    obj.mesh = Some(mid);
    obj.modifiers = bleshy_geometry::ModifierStack::new();
    obj.evaluated_mesh = None;
    obj.evaluated_mesh_key = None;
    Ok(())
}

fn resolve_contacts_for_candidate(
    candidate: &mut Scene,
    budgets: &ResourceBudgets,
) -> BleshyResult<Option<bleshy_scene::ContactSolveReport>> {
    if candidate.contact_constraints.is_empty() || !candidate.contact_solver.auto_resolve {
        return Ok(None);
    }
    let report = candidate.solve_contact_constraints(budgets, None, None)?;
    if !report.conflicts.is_empty()
        && candidate.contact_solver.conflict_policy == ConflictPolicy::Reject
    {
        return Err(conflict_error(&report.conflicts));
    }
    Ok(Some(report))
}

fn attach_contact_report(
    data: &mut Value,
    warnings: &mut Vec<String>,
    report: &bleshy_scene::ContactSolveReport,
) {
    for c in &report.conflicts {
        warnings.push(c.message.clone());
    }
    if let Some(map) = data.as_object_mut() {
        map.insert("contact_resolution".into(), json!(report));
    }
}

fn scene_approx_memory_bytes(scene: &Scene) -> usize {
    let mesh_bytes: usize = scene.meshes.values().map(|a| a.render.memory_bytes()).sum();
    mesh_bytes + scene.total_texture_bytes()
}

fn parse_preset_name(s: &str) -> Option<MaterialPresetKind> {
    match s {
        "brushed_steel" => Some(MaterialPresetKind::BrushedSteel),
        "polished_steel" => Some(MaterialPresetKind::PolishedSteel),
        "aluminium" => Some(MaterialPresetKind::Aluminium),
        "gold" => Some(MaterialPresetKind::Gold),
        "copper" => Some(MaterialPresetKind::Copper),
        "painted_metal" => Some(MaterialPresetKind::PaintedMetal),
        "plastic" => Some(MaterialPresetKind::Plastic),
        "rubber" => Some(MaterialPresetKind::Rubber),
        "glass" => Some(MaterialPresetKind::Glass),
        "ceramic" => Some(MaterialPresetKind::Ceramic),
        "wood" => Some(MaterialPresetKind::Wood),
        "stone" => Some(MaterialPresetKind::Stone),
        "concrete" => Some(MaterialPresetKind::Concrete),
        "leather" => Some(MaterialPresetKind::Leather),
        "cotton" => Some(MaterialPresetKind::Cotton),
        "denim" => Some(MaterialPresetKind::Denim),
        "silk" => Some(MaterialPresetKind::Silk),
        "skin" => Some(MaterialPresetKind::Skin),
        "hair" => Some(MaterialPresetKind::Hair),
        "anime_skin" => Some(MaterialPresetKind::AnimeSkin),
        "anime_hair" => Some(MaterialPresetKind::AnimeHair),
        "stylised_clothing" => Some(MaterialPresetKind::StylisedClothing),
        _ => None,
    }
}
