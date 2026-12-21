//! Lightweight, deterministic semantic surface-contact constraints (`rests_on`, `flush_to`)
//! for live `Scene` hierarchies, with nested local/world transform support, configurable
//! tolerances, conflict detection, and unaffected-component preservation.

use crate::scene::Scene;
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ObjectId, ResourceBudgets};
use bleshy_geometry::{
    ContactFrame, FlushAlignment, SurfaceSide, contact_displacement, support_extents,
    validate_contact_offset, validate_contact_tolerance,
};
use bleshy_math::{Mat3, Mat4, Transform, Vec3, orthonormal_basis};
use bleshy_mesh::RenderMesh;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// Maximum number of persistent surface-contact constraints allowed per scene.
pub const MAX_SCENE_CONTACT_CONSTRAINTS: usize = 4096;

/// Target surface referenced by a scene-level contact constraint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContactTarget {
    /// Another object (or assembly root) inside the same scene.
    Object { object_id: ObjectId },
    /// Horizontal world ground plane (`y = constant`), valid for `rests_on`.
    GroundPlane {
        #[serde(default)]
        y: f32,
    },
}

/// Specific contact relation enforced between `subject` and `target`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContactConstraintKind {
    /// Keep `subject`'s bottom resting cleanly on `target`'s supporting top surface.
    RestsOn {
        #[serde(default)]
        offset: f32,
        #[serde(default)]
        frame: ContactFrame,
    },
    /// Keep `subject` aligned against or coplanar with `target`'s specified surface side.
    FlushTo {
        side: SurfaceSide,
        #[serde(default)]
        alignment: FlushAlignment,
        #[serde(default)]
        offset: f32,
        #[serde(default = "default_target_local")]
        frame: ContactFrame,
    },
}

const fn default_target_local() -> ContactFrame {
    ContactFrame::TargetLocal
}

const fn default_true() -> bool {
    true
}

/// Persistent semantic surface-contact constraint stored in a `Scene`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceContactConstraint {
    pub id: String,
    pub subject: ObjectId,
    pub target: ContactTarget,
    pub constraint: ContactConstraintKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f32>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl SurfaceContactConstraint {
    /// Validate static numeric and structural parameter bounds (independent of scene state).
    pub fn validate_parameters(&self) -> BleshyResult<()> {
        let trimmed = self.id.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return Err(BleshyError::invalid_param(
                "id",
                "constraint id must be non-empty and at most 128 bytes",
            ));
        }
        if let Some(tol) = self.tolerance {
            validate_contact_tolerance(tol)?;
        }
        match self.target {
            ContactTarget::GroundPlane { y } => {
                if !y.is_finite() || !(-100_000.0..=100_000.0).contains(&y) {
                    return Err(BleshyError::invalid_param(
                        "ground_y",
                        "ground_y must be finite and in -100000..=100000 meters",
                    ));
                }
                if matches!(self.constraint, ContactConstraintKind::FlushTo { .. }) {
                    return Err(BleshyError::invalid_param(
                        "target",
                        "flush_to requires a target object rather than a ground plane",
                    ));
                }
            }
            ContactTarget::Object { .. } => {}
        }
        match self.constraint {
            ContactConstraintKind::RestsOn { offset, .. }
            | ContactConstraintKind::FlushTo { offset, .. } => validate_contact_offset(offset)?,
        }
        Ok(())
    }

    #[must_use]
    pub fn effective_tolerance(&self, default_tolerance: f32) -> f32 {
        self.tolerance.unwrap_or(default_tolerance)
    }
}

/// Machine-readable category of a detected surface-contact conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactConflictKind {
    MissingObject,
    MissingGeometry,
    HierarchyConflict,
    DependencyCycle,
    Overconstrained,
    LockedSubject,
    SingularTransform,
}

/// Actionable conflict diagnostic emitted by the contact solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactConflict {
    pub kind: ContactConflictKind,
    pub constraint_ids: Vec<String>,
    pub objects: Vec<ObjectId>,
    pub max_residual: f32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

/// Evaluation status for one contact constraint after solving or inspecting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactConstraintStatus {
    pub constraint_id: String,
    pub subject: ObjectId,
    pub target: ContactTarget,
    pub satisfied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub residual: Option<f32>,
    pub tolerance: f32,
    pub moved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_footprint_overlap: Option<bool>,
}

/// Deterministic summary produced by `solve_scene_contact_constraints` and `evaluate_scene_contact_constraints`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactSolveReport {
    pub converged: bool,
    pub iterations_used: usize,
    pub max_residual: f32,
    pub resolved_objects: Vec<ObjectId>,
    pub rolled_back_objects: Vec<ObjectId>,
    pub statuses: Vec<ContactConstraintStatus>,
    pub conflicts: Vec<ContactConflict>,
}

/// Validate all persisted constraints and solver settings on `scene` (used on `.bscene.json` load).
pub fn validate_scene_contact_constraints(scene: &Scene) -> BleshyResult<()> {
    scene.contact_solver.validate()?;
    if scene.contact_constraints.len() > MAX_SCENE_CONTACT_CONSTRAINTS {
        return Err(BleshyError::budget_exceeded(
            format!(
                "scene contains {} contact constraints (limit {MAX_SCENE_CONTACT_CONSTRAINTS})",
                scene.contact_constraints.len()
            ),
            "reduce the number of surface-contact constraints in the scene",
        ));
    }
    let mut seen = BTreeSet::new();
    for c in &scene.contact_constraints {
        c.validate_parameters()?;
        if !seen.insert(c.id.as_str()) {
            return Err(BleshyError::invalid_param(
                "contact_constraints",
                format!("duplicate contact constraint id '{}'", c.id),
            ));
        }
    }
    Ok(())
}

/// Inspect current contact residuals and conflicts without mutating any scene transforms.
pub fn evaluate_scene_contact_constraints(
    scene: &mut Scene,
    budgets: &ResourceBudgets,
    tolerance_override: Option<f32>,
) -> BleshyResult<ContactSolveReport> {
    if let Some(tol) = tolerance_override {
        validate_contact_tolerance(tol)?;
    }
    scene.contact_solver.validate()?;
    if scene.contact_constraints.is_empty() {
        return Ok(ContactSolveReport {
            converged: true,
            iterations_used: 0,
            max_residual: 0.0,
            resolved_objects: Vec::new(),
            rolled_back_objects: Vec::new(),
            statuses: Vec::new(),
            conflicts: Vec::new(),
        });
    }
    scene.update_world_transforms();
    let base_tol = tolerance_override.unwrap_or(scene.contact_solver.tolerance);
    let mesh_cache = collect_involved_meshes(scene, budgets)?;
    let (valid_indices, mut conflicts) = precheck_constraints(scene, &mesh_cache);
    let (topo_order, cycle_indices) = order_and_detect_cycles(scene, &valid_indices);
    if !cycle_indices.is_empty() {
        conflicts.push(build_cycle_conflict(scene, &cycle_indices));
    }

    let mut statuses = Vec::with_capacity(scene.contact_constraints.len());
    let mut max_residual = 0.0_f32;
    let valid_set: BTreeSet<usize> = topo_order.iter().copied().collect();

    for (idx, c) in scene.contact_constraints.iter().enumerate() {
        if !c.enabled {
            continue;
        }
        let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
        if let Some(eval) = evaluate_single(scene, &mesh_cache, c) {
            let res = eval.displacement.abs();
            max_residual = max_residual.max(res);
            let satisfied = res <= tol && valid_set.contains(&idx);
            if !satisfied && valid_set.contains(&idx) && is_object_locked(scene, c.subject) {
                conflicts.push(ContactConflict {
                    kind: ContactConflictKind::LockedSubject,
                    constraint_ids: vec![c.id.clone()],
                    objects: vec![c.subject],
                    max_residual: res,
                    message: format!(
                        "constraint '{}' cannot move locked object {} (residual={res:.4}m)",
                        c.id,
                        c.subject.short()
                    ),
                    remediation: Some(
                        "unlock the object or its locked ancestor before resolving contacts".into(),
                    ),
                });
            }
            statuses.push(ContactConstraintStatus {
                constraint_id: c.id.clone(),
                subject: c.subject,
                target: c.target,
                satisfied,
                residual: Some(res),
                tolerance: tol,
                moved: false,
                has_footprint_overlap: eval.has_footprint_overlap,
            });
        } else {
            statuses.push(ContactConstraintStatus {
                constraint_id: c.id.clone(),
                subject: c.subject,
                target: c.target,
                satisfied: false,
                residual: None,
                tolerance: tol,
                moved: false,
                has_footprint_overlap: None,
            });
        }
    }

    let converged = conflicts.is_empty() && statuses.iter().all(|s| s.satisfied);
    Ok(ContactSolveReport {
        converged,
        iterations_used: 0,
        max_residual: if max_residual.is_finite() {
            max_residual
        } else {
            0.0
        },
        resolved_objects: Vec::new(),
        rolled_back_objects: Vec::new(),
        statuses,
        conflicts,
    })
}

/// Deterministically resolve active surface-contact constraints in `scene`.
///
/// - Resolves in topological dependency order (with shallowest ancestors first) so chains settle
///   in a single pass and orthogonal constraints converge immediately.
/// - Never modifies unconstrained objects or objects already within tolerance.
/// - Detects missing objects/geometry, hierarchy conflicts, dependency cycles, locked subjects,
///   singular parent transforms, and overconstrained/unsatisfiable targets.
/// - Rolls back conflicting components to their pre-solve transforms while preserving valid components.
pub fn solve_scene_contact_constraints(
    scene: &mut Scene,
    budgets: &ResourceBudgets,
    tolerance_override: Option<f32>,
    max_iterations_override: Option<usize>,
) -> BleshyResult<ContactSolveReport> {
    if let Some(tol) = tolerance_override {
        validate_contact_tolerance(tol)?;
    }
    if let Some(iters) = max_iterations_override
        && !(1..=128).contains(&iters)
    {
        return Err(BleshyError::invalid_param(
            "max_iterations",
            "contact solver max_iterations must be in 1..=128",
        ));
    }
    scene.contact_solver.validate()?;

    if scene.contact_constraints.is_empty() {
        return Ok(ContactSolveReport {
            converged: true,
            iterations_used: 0,
            max_residual: 0.0,
            resolved_objects: Vec::new(),
            rolled_back_objects: Vec::new(),
            statuses: Vec::new(),
            conflicts: Vec::new(),
        });
    }

    let base_tol = tolerance_override.unwrap_or(scene.contact_solver.tolerance);
    let max_iters = max_iterations_override.unwrap_or(scene.contact_solver.max_iterations);

    scene.update_world_transforms();
    let mesh_cache = collect_involved_meshes(scene, budgets)?;
    let (valid_indices, mut conflicts) = precheck_constraints(scene, &mesh_cache);
    let (topo_order, cycle_indices) = order_and_detect_cycles(scene, &valid_indices);

    if !cycle_indices.is_empty() {
        conflicts.push(build_cycle_conflict(scene, &cycle_indices));
    }

    // Snapshot pre-solve local transforms for every solvable subject so conflicting
    // components can be rolled back cleanly without affecting unrelated objects.
    let mut initial_transforms: BTreeMap<ObjectId, Transform> = BTreeMap::new();
    for &idx in &topo_order {
        let sid = scene.contact_constraints[idx].subject;
        if let Some(obj) = scene.objects.get(&sid) {
            initial_transforms.entry(sid).or_insert(obj.local_transform);
        }
    }

    let mut iterations_used = 0usize;
    let mut locked_indices: BTreeSet<usize> = BTreeSet::new();

    if !topo_order.is_empty() {
        for iter in 1..=max_iters {
            iterations_used = iter;
            let mut any_moved = false;

            for &idx in &topo_order {
                let c = &scene.contact_constraints[idx];
                let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
                let Some(eval) = evaluate_single(scene, &mesh_cache, c) else {
                    continue;
                };
                if eval.displacement.abs() <= tol {
                    continue;
                }
                if is_object_locked(scene, c.subject) {
                    locked_indices.insert(idx);
                    continue;
                }
                let delta_world = eval.normal * eval.displacement;
                if apply_world_translation_delta(scene, c.subject, delta_world) {
                    any_moved = true;
                }
            }

            if !any_moved {
                break;
            }
            // Early exit once every non-locked constraint in topo_order is satisfied.
            let all_ok = topo_order.iter().all(|&idx| {
                if locked_indices.contains(&idx) {
                    return true;
                }
                let c = &scene.contact_constraints[idx];
                let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
                evaluate_single(scene, &mesh_cache, c).is_some_and(|e| e.displacement.abs() <= tol)
            });
            if all_ok {
                break;
            }
        }
    }

    // Record locked-subject conflicts (only if still unsatisfied after solve).
    let mut locked_subjects_with_conflict = BTreeSet::new();
    for &idx in &locked_indices {
        let c = &scene.contact_constraints[idx];
        let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
        if let Some(eval) = evaluate_single(scene, &mesh_cache, c)
            && eval.displacement.abs() > tol
        {
            locked_subjects_with_conflict.insert(idx);
            conflicts.push(ContactConflict {
                kind: ContactConflictKind::LockedSubject,
                constraint_ids: vec![c.id.clone()],
                objects: vec![c.subject],
                max_residual: eval.displacement.abs(),
                message: format!(
                    "constraint '{}' cannot move locked object {} (residual={:.4}m)",
                    c.id,
                    c.subject.short(),
                    eval.displacement.abs()
                ),
                remediation: Some(
                    "unlock the object or its locked ancestor before resolving contacts".into(),
                ),
            });
        }
    }

    // Detect unconverged (overconstrained/contradictory) constraints in topo_order.
    let mut unconverged_subjects: BTreeSet<ObjectId> = BTreeSet::new();
    let mut unconverged_residuals: BTreeMap<ObjectId, f32> = BTreeMap::new();
    for &idx in &topo_order {
        if locked_subjects_with_conflict.contains(&idx) {
            continue;
        }
        let c = &scene.contact_constraints[idx];
        let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
        if let Some(eval) = evaluate_single(scene, &mesh_cache, c) {
            let res = eval.displacement.abs();
            if res > tol {
                unconverged_subjects.insert(c.subject);
                let entry = unconverged_residuals.entry(c.subject).or_insert(0.0);
                *entry = entry.max(res);
            }
        }
    }

    let mut rolled_back_objects = Vec::new();
    if !unconverged_subjects.is_empty() {
        // Group conflicting constraints per subject and roll back ONLY the conflicting subjects.
        for &sid in &unconverged_subjects {
            let cids: Vec<String> = topo_order
                .iter()
                .filter_map(|&idx| {
                    let c = &scene.contact_constraints[idx];
                    (c.subject == sid).then(|| c.id.clone())
                })
                .collect();
            let max_res = unconverged_residuals.get(&sid).copied().unwrap_or(0.0);
            conflicts.push(ContactConflict {
                kind: ContactConflictKind::Overconstrained,
                constraint_ids: cids,
                objects: vec![sid],
                max_residual: max_res,
                message: format!(
                    "conflicting surface-contact constraints on object {} could not converge (max residual={max_res:.4}m); rolled back to prior transform",
                    sid.short()
                ),
                remediation: Some(
                    "remove or relax one of the contradictory constraints on this object".into(),
                ),
            });
            if let Some(&saved) = initial_transforms.get(&sid)
                && let Some(obj) = scene.objects.get_mut(&sid)
            {
                obj.local_transform = saved;
                scene.mark_subtree_dirty(sid);
                rolled_back_objects.push(sid);
            }
        }
        scene.update_world_transforms();

        // Re-settle any non-conflicting downstream subjects that depended on a rolled-back object.
        for _ in 0..max_iters {
            let mut moved_downstream = false;
            for &idx in &topo_order {
                let c = &scene.contact_constraints[idx];
                if unconverged_subjects.contains(&c.subject)
                    || locked_subjects_with_conflict.contains(&idx)
                    || is_object_locked(scene, c.subject)
                {
                    continue;
                }
                let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
                if let Some(eval) = evaluate_single(scene, &mesh_cache, c)
                    && eval.displacement.abs() > tol
                    && apply_world_translation_delta(
                        scene,
                        c.subject,
                        eval.normal * eval.displacement,
                    )
                {
                    moved_downstream = true;
                }
            }
            if !moved_downstream {
                break;
            }
        }
    }

    // Build final statuses and identify which objects actually changed.
    let mut resolved_set: BTreeSet<ObjectId> = BTreeSet::new();
    for (&sid, &saved) in &initial_transforms {
        if !unconverged_subjects.contains(&sid)
            && scene
                .objects
                .get(&sid)
                .is_some_and(|o| o.local_transform != saved)
        {
            resolved_set.insert(sid);
        }
    }
    let resolved_objects: Vec<ObjectId> = resolved_set.iter().copied().collect();
    if !resolved_objects.is_empty() {
        scene.revision = scene.revision.next();
    }

    let valid_solved: BTreeSet<usize> = topo_order
        .iter()
        .copied()
        .filter(|&idx| {
            let sid = scene.contact_constraints[idx].subject;
            !unconverged_subjects.contains(&sid) && !locked_subjects_with_conflict.contains(&idx)
        })
        .collect();

    let mut statuses = Vec::with_capacity(scene.contact_constraints.len());
    let mut max_residual = 0.0_f32;
    for (idx, c) in scene.contact_constraints.iter().enumerate() {
        if !c.enabled {
            continue;
        }
        let tol = tolerance_override.unwrap_or_else(|| c.effective_tolerance(base_tol));
        if let Some(eval) = evaluate_single(scene, &mesh_cache, c) {
            let res = eval.displacement.abs();
            max_residual = max_residual.max(res);
            statuses.push(ContactConstraintStatus {
                constraint_id: c.id.clone(),
                subject: c.subject,
                target: c.target,
                satisfied: res <= tol && valid_solved.contains(&idx),
                residual: Some(res),
                tolerance: tol,
                moved: resolved_set.contains(&c.subject),
                has_footprint_overlap: eval.has_footprint_overlap,
            });
        } else {
            statuses.push(ContactConstraintStatus {
                constraint_id: c.id.clone(),
                subject: c.subject,
                target: c.target,
                satisfied: false,
                residual: None,
                tolerance: tol,
                moved: false,
                has_footprint_overlap: None,
            });
        }
    }

    let converged = conflicts.is_empty() && statuses.iter().all(|s| s.satisfied);
    Ok(ContactSolveReport {
        converged,
        iterations_used,
        max_residual: if max_residual.is_finite() {
            max_residual
        } else {
            0.0
        },
        resolved_objects,
        rolled_back_objects,
        statuses,
        conflicts,
    })
}

struct SingleEval {
    normal: Vec3,
    displacement: f32,
    has_footprint_overlap: Option<bool>,
}

fn evaluate_single(
    scene: &Scene,
    mesh_cache: &BTreeMap<ObjectId, Arc<RenderMesh>>,
    c: &SurfaceContactConstraint,
) -> Option<SingleEval> {
    if !scene.objects.contains_key(&c.subject) {
        return None;
    }
    match (c.target, c.constraint) {
        (ContactTarget::GroundPlane { y }, ContactConstraintKind::RestsOn { offset, .. }) => {
            let normal = Vec3::Y;
            let (s_min, s_max) = subtree_extents_along(scene, mesh_cache, c.subject, None, normal)?;
            let disp = contact_displacement(y, s_min, s_max, FlushAlignment::Against, offset);
            Some(SingleEval {
                normal,
                displacement: disp,
                has_footprint_overlap: Some(true),
            })
        }
        (
            ContactTarget::Object { object_id: tid },
            ContactConstraintKind::RestsOn { offset, frame },
        ) => {
            let target_obj = scene.objects.get(&tid)?;
            let normal = resolve_contact_normal(target_obj.world_matrix, Vec3::Y, frame)?;
            let (s_min, s_max) = subtree_extents_along(scene, mesh_cache, c.subject, None, normal)?;
            let (t_max, overlap) =
                target_support_extent(scene, mesh_cache, tid, c.subject, normal)?;
            let disp = contact_displacement(t_max, s_min, s_max, FlushAlignment::Against, offset);
            Some(SingleEval {
                normal,
                displacement: disp,
                has_footprint_overlap: Some(overlap),
            })
        }
        (
            ContactTarget::Object { object_id: tid },
            ContactConstraintKind::FlushTo {
                side,
                alignment,
                offset,
                frame,
            },
        ) => {
            let target_obj = scene.objects.get(&tid)?;
            let normal = resolve_contact_normal(target_obj.world_matrix, side.normal(), frame)?;
            let (s_min, s_max) = subtree_extents_along(scene, mesh_cache, c.subject, None, normal)?;
            let (_, t_max) =
                subtree_extents_along(scene, mesh_cache, tid, Some(c.subject), normal)?;
            let disp = contact_displacement(t_max, s_min, s_max, alignment, offset);
            Some(SingleEval {
                normal,
                displacement: disp,
                has_footprint_overlap: None,
            })
        }
        (ContactTarget::GroundPlane { .. }, ContactConstraintKind::FlushTo { .. }) => None,
    }
}

fn resolve_contact_normal(
    target_world: Mat4,
    local_normal: Vec3,
    frame: ContactFrame,
) -> Option<Vec3> {
    let n = match frame {
        ContactFrame::World => local_normal,
        ContactFrame::TargetLocal => {
            let m3 = Mat3::from_mat4(target_world);
            let det = m3.determinant();
            if det.is_finite() && det.abs() > 1e-12 {
                (m3.inverse().transpose() * local_normal).normalize_or_zero()
            } else {
                return None;
            }
        }
    };
    (n.is_finite() && n.length_squared() > 1e-6).then(|| n.normalize())
}

fn collect_involved_meshes(
    scene: &mut Scene,
    budgets: &ResourceBudgets,
) -> BleshyResult<BTreeMap<ObjectId, Arc<RenderMesh>>> {
    let mut roots = BTreeSet::new();
    for c in &scene.contact_constraints {
        if !c.enabled {
            continue;
        }
        roots.insert(c.subject);
        if let ContactTarget::Object { object_id } = c.target {
            roots.insert(object_id);
        }
    }
    let mut to_resolve = BTreeSet::new();
    let mut stack: Vec<ObjectId> = roots.into_iter().collect();
    while let Some(id) = stack.pop() {
        if !to_resolve.insert(id) {
            continue;
        }
        if let Some(obj) = scene.objects.get(&id) {
            stack.extend(obj.children.iter().copied());
        }
    }

    let mut cache = BTreeMap::new();
    for id in to_resolve {
        if let Some(obj) = scene.objects.get(&id)
            && obj.visible
            && obj.mesh.is_some()
            && let Some(rm) = scene.resolve_object_render_mesh(id, budgets)?
        {
            cache.insert(id, rm);
        }
    }
    Ok(cache)
}

fn subtree_extents_along(
    scene: &Scene,
    mesh_cache: &BTreeMap<ObjectId, Arc<RenderMesh>>,
    root: ObjectId,
    exclude_root: Option<ObjectId>,
    unit_axis: Vec3,
) -> Option<(f32, f32)> {
    let mut min_p = f32::INFINITY;
    let mut max_p = f32::NEG_INFINITY;
    let mut stack = vec![root];
    let mut visited = 0usize;
    let max_visits = scene.objects.len().saturating_add(1);

    while let Some(id) = stack.pop() {
        if exclude_root == Some(id) || visited >= max_visits {
            continue;
        }
        visited += 1;
        let Some(obj) = scene.objects.get(&id) else {
            continue;
        };
        if !obj.visible {
            continue;
        }
        stack.extend(obj.children.iter().copied());
        if let Some(rm) = mesh_cache.get(&id) {
            if obj.instances.is_empty() {
                if let Some((lo, hi)) = support_extents(&rm.positions, obj.world_matrix, unit_axis)
                {
                    min_p = min_p.min(lo);
                    max_p = max_p.max(hi);
                }
            } else {
                for inst in &obj.instances {
                    if let Some((lo, hi)) = support_extents(
                        &rm.positions,
                        obj.world_matrix * inst.to_matrix(),
                        unit_axis,
                    ) {
                        min_p = min_p.min(lo);
                        max_p = max_p.max(hi);
                    }
                }
            }
        }
    }
    (min_p.is_finite() && max_p.is_finite()).then_some((min_p, max_p))
}

/// Measure `target_root`'s supporting height along `unit_normal` preferring sub-meshes whose
/// transverse footprint (perpendicular to `unit_normal`) overlaps `subject_root`'s footprint.
/// Falls back to full target extent when footprints do not yet overlap horizontally.
fn target_support_extent(
    scene: &Scene,
    mesh_cache: &BTreeMap<ObjectId, Arc<RenderMesh>>,
    target_root: ObjectId,
    subject_root: ObjectId,
    unit_normal: Vec3,
) -> Option<(f32, bool)> {
    let (u, v) = orthonormal_basis(unit_normal);
    let (s_u_min, s_u_max) = subtree_extents_along(scene, mesh_cache, subject_root, None, u)?;
    let (s_v_min, s_v_max) = subtree_extents_along(scene, mesh_cache, subject_root, None, v)?;

    let mut overlap_max = f32::NEG_INFINITY;
    let mut all_max = f32::NEG_INFINITY;
    let mut stack = vec![target_root];
    let mut visited = 0usize;
    let max_visits = scene.objects.len().saturating_add(1);
    const FOOTPRINT_EPS: f32 = 1e-4;

    while let Some(id) = stack.pop() {
        if id == subject_root || visited >= max_visits {
            continue;
        }
        visited += 1;
        let Some(obj) = scene.objects.get(&id) else {
            continue;
        };
        if !obj.visible {
            continue;
        }
        stack.extend(obj.children.iter().copied());
        let Some(rm) = mesh_cache.get(&id) else {
            continue;
        };
        let mut inspect_instance = |world_mat: Mat4| {
            let Some((_, hi_n)) = support_extents(&rm.positions, world_mat, unit_normal) else {
                return;
            };
            all_max = all_max.max(hi_n);
            if let (Some((tu_min, tu_max)), Some((tv_min, tv_max))) = (
                support_extents(&rm.positions, world_mat, u),
                support_extents(&rm.positions, world_mat, v),
            ) && tu_min <= s_u_max + FOOTPRINT_EPS
                && tu_max >= s_u_min - FOOTPRINT_EPS
                && tv_min <= s_v_max + FOOTPRINT_EPS
                && tv_max >= s_v_min - FOOTPRINT_EPS
            {
                overlap_max = overlap_max.max(hi_n);
            }
        };

        if obj.instances.is_empty() {
            inspect_instance(obj.world_matrix);
        } else {
            for inst in &obj.instances {
                inspect_instance(obj.world_matrix * inst.to_matrix());
            }
        }
    }

    if overlap_max.is_finite() {
        Some((overlap_max, true))
    } else if all_max.is_finite() {
        Some((all_max, false))
    } else {
        None
    }
}

fn precheck_constraints(
    scene: &Scene,
    mesh_cache: &BTreeMap<ObjectId, Arc<RenderMesh>>,
) -> (Vec<usize>, Vec<ContactConflict>) {
    let mut valid = Vec::new();
    let mut conflicts = Vec::new();

    for (idx, c) in scene.contact_constraints.iter().enumerate() {
        if !c.enabled {
            continue;
        }
        if !scene.objects.contains_key(&c.subject) {
            conflicts.push(ContactConflict {
                kind: ContactConflictKind::MissingObject,
                constraint_ids: vec![c.id.clone()],
                objects: vec![c.subject],
                max_residual: 0.0,
                message: format!(
                    "constraint '{}' references missing subject {}",
                    c.id,
                    c.subject.short()
                ),
                remediation: Some("remove the stale constraint or recreate the subject".into()),
            });
            continue;
        }
        if let ContactTarget::Object { object_id: tid } = c.target {
            if !scene.objects.contains_key(&tid) {
                conflicts.push(ContactConflict {
                    kind: ContactConflictKind::MissingObject,
                    constraint_ids: vec![c.id.clone()],
                    objects: vec![tid],
                    max_residual: 0.0,
                    message: format!(
                        "constraint '{}' references missing target {}",
                        c.id,
                        tid.short()
                    ),
                    remediation: Some(
                        "remove the stale constraint or choose a valid target".into(),
                    ),
                });
                continue;
            }
            if c.subject == tid || is_ancestor_or_same(scene, c.subject, tid) {
                conflicts.push(ContactConflict {
                    kind: ContactConflictKind::HierarchyConflict,
                    constraint_ids: vec![c.id.clone()],
                    objects: vec![c.subject, tid],
                    max_residual: 0.0,
                    message: format!(
                        "constraint '{}' cannot constrain {} to itself or its own descendant {}",
                        c.id,
                        c.subject.short(),
                        tid.short()
                    ),
                    remediation: Some("target an object outside the subject's subtree".into()),
                });
                continue;
            }
            if !subtree_has_visible_mesh(scene, mesh_cache, tid, Some(c.subject)) {
                conflicts.push(ContactConflict {
                    kind: ContactConflictKind::MissingGeometry,
                    constraint_ids: vec![c.id.clone()],
                    objects: vec![tid],
                    max_residual: 0.0,
                    message: format!(
                        "constraint '{}' target {} has no visible mesh geometry",
                        c.id,
                        tid.short()
                    ),
                    remediation: Some(
                        "ensure the target contains at least one visible mesh".into(),
                    ),
                });
                continue;
            }
            let target_uses_local_frame = matches!(
                c.constraint,
                ContactConstraintKind::RestsOn {
                    frame: ContactFrame::TargetLocal,
                    ..
                } | ContactConstraintKind::FlushTo {
                    frame: ContactFrame::TargetLocal,
                    ..
                }
            );
            if target_uses_local_frame
                && Mat3::from_mat4(scene.objects[&tid].world_matrix)
                    .determinant()
                    .abs()
                    < 1e-12
            {
                conflicts.push(ContactConflict {
                    kind: ContactConflictKind::SingularTransform,
                    constraint_ids: vec![c.id.clone()],
                    objects: vec![c.subject, tid],
                    max_residual: 0.0,
                    message: format!(
                        "constraint '{}' cannot evaluate target_local frame on singular target {}",
                        c.id,
                        tid.short()
                    ),
                    remediation: Some(
                        "restore non-zero scale on the target object or use frame=world".into(),
                    ),
                });
                continue;
            }
        }
        if !subtree_has_visible_mesh(scene, mesh_cache, c.subject, None) {
            conflicts.push(ContactConflict {
                kind: ContactConflictKind::MissingGeometry,
                constraint_ids: vec![c.id.clone()],
                objects: vec![c.subject],
                max_residual: 0.0,
                message: format!(
                    "constraint '{}' subject {} has no visible mesh geometry",
                    c.id,
                    c.subject.short()
                ),
                remediation: Some("ensure the subject contains at least one visible mesh".into()),
            });
            continue;
        }
        if let Some(pid) = scene.objects[&c.subject].parent
            && let Some(pobj) = scene.objects.get(&pid)
            && Mat3::from_mat4(pobj.world_matrix).determinant().abs() < 1e-12
        {
            conflicts.push(ContactConflict {
                kind: ContactConflictKind::SingularTransform,
                constraint_ids: vec![c.id.clone()],
                objects: vec![c.subject, pid],
                max_residual: 0.0,
                message: format!(
                    "constraint '{}' cannot solve under singular parent transform on {}",
                    c.id,
                    pid.short()
                ),
                remediation: Some("restore non-zero scale on the parent assembly".into()),
            });
            continue;
        }
        valid.push(idx);
    }

    (valid, conflicts)
}

/// Topologically sort valid constraints using Kahn's algorithm with deterministic ancestor-first
/// tie breaking, and return any constraint indices trapped in a dependency cycle.
///
/// Builds edges in `O(C * depth + E)` using indexed ancestor/descendant maps instead of `O(C^2)`
/// pairwise scans so scenes with hundreds of constraints solve in sub-millisecond time.
fn order_and_detect_cycles(scene: &Scene, valid: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let n = valid.len();
    if n == 0 {
        return (Vec::new(), Vec::new());
    }

    let mut by_subject: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
    let mut strict_descendant_subjects: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
    let mut subject_depths = vec![0usize; n];
    let max_steps = scene.objects.len().saturating_add(1);

    for (pos_a, &idx_a) in valid.iter().enumerate() {
        let subj_a = scene.contact_constraints[idx_a].subject;
        by_subject.entry(subj_a).or_default().push(pos_a);
        let mut depth = 0usize;
        let mut cur = scene.objects.get(&subj_a).and_then(|o| o.parent);
        for _ in 0..max_steps {
            let Some(anc) = cur else {
                break;
            };
            depth += 1;
            strict_descendant_subjects
                .entry(anc)
                .or_default()
                .push(pos_a);
            cur = scene.objects.get(&anc).and_then(|o| o.parent);
        }
        subject_depths[pos_a] = depth;
    }

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_deg = vec![0usize; n];
    let mut seen_edge: BTreeSet<usize> = BTreeSet::new();

    for (pos_b, &idx_b) in valid.iter().enumerate() {
        let cb = &scene.contact_constraints[idx_b];
        let ContactTarget::Object { object_id: tgt_b } = cb.target else {
            continue;
        };
        seen_edge.clear();

        // 1. Constraints whose subject is `tgt_b` or an ancestor of `tgt_b`.
        let mut cur = Some(tgt_b);
        for _ in 0..max_steps {
            let Some(node) = cur else {
                break;
            };
            if let Some(producers) = by_subject.get(&node) {
                for &pos_a in producers {
                    if pos_a != pos_b && seen_edge.insert(pos_a) {
                        adj[pos_a].push(pos_b);
                        in_deg[pos_b] += 1;
                    }
                }
            }
            cur = scene.objects.get(&node).and_then(|o| o.parent);
        }

        // 2. Constraints whose subject is a strict descendant of `tgt_b` (and not inside `cb.subject`).
        if let Some(desc_producers) = strict_descendant_subjects.get(&tgt_b) {
            for &pos_a in desc_producers {
                if pos_a == pos_b || seen_edge.contains(&pos_a) {
                    continue;
                }
                let subj_a = scene.contact_constraints[valid[pos_a]].subject;
                if !is_ancestor_or_same(scene, cb.subject, subj_a) && seen_edge.insert(pos_a) {
                    adj[pos_a].push(pos_b);
                    in_deg[pos_b] += 1;
                }
            }
        }
    }

    // Deterministic priority queue ordered by (hierarchy_depth(subject), original_constraint_index)
    // so shallower ancestor assemblies always settle before nested child parts.
    let mut ready: BTreeSet<(usize, usize, usize)> = BTreeSet::new();
    for (pos, &idx) in valid.iter().enumerate() {
        if in_deg[pos] == 0 {
            ready.insert((subject_depths[pos], idx, pos));
        }
    }

    let mut ordered = Vec::with_capacity(n);
    let mut popped = vec![false; n];
    while let Some((_, idx, pos)) = ready.pop_first() {
        popped[pos] = true;
        ordered.push(idx);
        for &next in &adj[pos] {
            in_deg[next] -= 1;
            if in_deg[next] == 0 {
                let nidx = valid[next];
                ready.insert((subject_depths[next], nidx, next));
            }
        }
    }

    if ordered.len() == n {
        return (ordered, Vec::new());
    }

    // Any remaining unpopped nodes belong to cycles or depend on cycles; extract exact cycle
    // members by peeling out-degree-0 nodes within the unpopped subgraph.
    let mut in_rem: Vec<bool> = popped.iter().map(|&p| !p).collect();
    let mut out_deg = vec![0usize; n];
    for u in 0..n {
        if in_rem[u] {
            out_deg[u] = adj[u].iter().filter(|&&v| in_rem[v]).count();
        }
    }
    let mut rev: Vec<Vec<usize>> = vec![Vec::new(); n];
    for u in 0..n {
        if in_rem[u] {
            for &v in &adj[u] {
                if in_rem[v] {
                    rev[v].push(u);
                }
            }
        }
    }
    let mut peel = VecDeque::new();
    for u in 0..n {
        if in_rem[u] && out_deg[u] == 0 {
            peel.push_back(u);
        }
    }
    while let Some(v) = peel.pop_front() {
        in_rem[v] = false;
        for &u in &rev[v] {
            if in_rem[u] {
                out_deg[u] = out_deg[u].saturating_sub(1);
                if out_deg[u] == 0 {
                    peel.push_back(u);
                }
            }
        }
    }

    let mut cycle_indices: Vec<usize> = (0..n).filter(|&u| in_rem[u]).map(|u| valid[u]).collect();
    // If anything unpopped wasn't peeled (safety fallback), include all unpopped.
    if cycle_indices.is_empty() {
        cycle_indices = (0..n).filter(|&u| !popped[u]).map(|u| valid[u]).collect();
    }
    (ordered, cycle_indices)
}

fn build_cycle_conflict(scene: &Scene, cycle_indices: &[usize]) -> ContactConflict {
    let mut cids = Vec::with_capacity(cycle_indices.len());
    let mut objs = BTreeSet::new();
    for &idx in cycle_indices {
        let c = &scene.contact_constraints[idx];
        cids.push(c.id.clone());
        objs.insert(c.subject);
        if let ContactTarget::Object { object_id } = c.target {
            objs.insert(object_id);
        }
    }
    ContactConflict {
        kind: ContactConflictKind::DependencyCycle,
        constraint_ids: cids.clone(),
        objects: objs.into_iter().collect(),
        max_residual: 0.0,
        message: format!(
            "circular contact constraint dependency detected involving [{}]",
            cids.join(", ")
        ),
        remediation: Some(
            "break the cycle by removing one constraint or anchoring a base component to the ground"
                .into(),
        ),
    }
}

/// Apply an exact world-space translation `delta_world` to `subject` by mapping through its
/// parent's inverse world linear matrix, then immediately refreshing `subject`'s subtree matrices.
fn apply_world_translation_delta(scene: &mut Scene, subject: ObjectId, delta_world: Vec3) -> bool {
    if !delta_world.is_finite() || delta_world.length_squared() < 1e-14 {
        return false;
    }
    let parent_world = scene
        .objects
        .get(&subject)
        .and_then(|o| o.parent)
        .and_then(|pid| scene.objects.get(&pid))
        .map_or(Mat4::IDENTITY, |p| p.world_matrix);

    let det = Mat3::from_mat4(parent_world).determinant();
    if !det.is_finite() || det.abs() < 1e-12 {
        return false;
    }
    let delta_local = parent_world.inverse().transform_vector3(delta_world);
    if !delta_local.is_finite() {
        return false;
    }

    if let Some(obj) = scene.objects.get_mut(&subject) {
        obj.local_transform.translation += delta_local;
        obj.world_dirty = true;
    }
    update_subtree_world_matrices(scene, subject, parent_world);
    true
}

fn update_subtree_world_matrices(scene: &mut Scene, root: ObjectId, parent_world: Mat4) {
    let mut stack = vec![(root, parent_world)];
    let mut visited = 0usize;
    let max_visits = scene.objects.len().saturating_add(1);

    while let Some((id, p_world)) = stack.pop() {
        if visited >= max_visits {
            break;
        }
        visited += 1;
        let (world, children) = {
            let Some(obj) = scene.objects.get_mut(&id) else {
                continue;
            };
            let w = p_world * obj.local_transform.to_matrix();
            obj.world_matrix = w;
            obj.world_dirty = false;
            (w, obj.children.clone())
        };
        for child in children {
            stack.push((child, world));
        }
    }
}

fn subtree_has_visible_mesh(
    scene: &Scene,
    mesh_cache: &BTreeMap<ObjectId, Arc<RenderMesh>>,
    root: ObjectId,
    exclude_root: Option<ObjectId>,
) -> bool {
    let mut stack = vec![root];
    let mut visited = 0usize;
    let max_visits = scene.objects.len().saturating_add(1);
    while let Some(id) = stack.pop() {
        if exclude_root == Some(id) || visited >= max_visits {
            continue;
        }
        visited += 1;
        let Some(obj) = scene.objects.get(&id) else {
            continue;
        };
        if !obj.visible {
            continue;
        }
        if mesh_cache
            .get(&id)
            .is_some_and(|rm| !rm.positions.is_empty())
        {
            return true;
        }
        stack.extend(obj.children.iter().copied());
    }
    false
}

fn is_ancestor_or_same(scene: &Scene, maybe_ancestor: ObjectId, node: ObjectId) -> bool {
    let mut cur = Some(node);
    for _ in 0..=scene.objects.len() {
        let Some(id) = cur else {
            return false;
        };
        if id == maybe_ancestor {
            return true;
        }
        cur = scene.objects.get(&id).and_then(|o| o.parent);
    }
    false
}

fn is_object_locked(scene: &Scene, id: ObjectId) -> bool {
    let mut cur = Some(id);
    for _ in 0..=scene.objects.len() {
        let Some(k) = cur else {
            return false;
        };
        let Some(obj) = scene.objects.get(&k) else {
            return true;
        };
        if obj.metadata.contains_key("locked") {
            return true;
        }
        cur = obj.parent;
    }
    true
}

/// Generate a deterministic unique constraint ID when the caller omits `id`.
#[must_use]
pub fn next_constraint_id(scene: &Scene, prefix: &str) -> String {
    let existing: BTreeSet<&str> = scene
        .contact_constraints
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let mut n = scene.contact_constraints.len() + 1;
    loop {
        let candidate = format!("{prefix}_{n}");
        if !existing.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

/// Helper to build a structured `BleshyError` when a conflict triggers `ConflictPolicy::Reject`.
#[must_use]
pub fn conflict_error(conflicts: &[ContactConflict]) -> BleshyError {
    let first = conflicts.first();
    let msg = first.map_or_else(
        || "surface-contact constraint resolution failed with conflicts".into(),
        |c| c.message.clone(),
    );
    let mut err =
        BleshyError::new(ErrorCode::InvalidParameter, msg).with_field("contact_constraints");
    if let Some(rem) = first.and_then(|c| c.remediation.as_ref()) {
        err = err.with_remediation(rem.clone());
    }
    err
}
