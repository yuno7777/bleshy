//! Copy-on-write transactional scene history supporting atomic transactions, undo, redo,
//! named checkpoints, revision diffs, and best-candidate retention without cloning raw mesh/texture buffers.

use crate::scene::{Scene, SceneObject};
use bleshy_core::{BleshyError, BleshyResult, CheckpointId, ErrorCode, RevisionId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Compact summary of one history revision (for inspection without dumping scene geometry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub index: usize,
    pub revision: RevisionId,
    pub label: String,
    pub object_count: usize,
    pub mesh_count: usize,
}

#[derive(Debug, Clone)]
struct Snapshot {
    label: String,
    /// Shared copy-on-write snapshot avoiding redundant full-scene clones across history & branches.
    scene: Arc<Scene>,
}

/// Compact structural diff between two scene states (computed in O(objects + meshes + materials)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneDelta {
    pub from_revision: RevisionId,
    pub to_revision: RevisionId,
    pub added_objects: Vec<String>,
    pub removed_objects: Vec<String>,
    pub modified_objects: Vec<String>,
    pub added_meshes: usize,
    pub removed_meshes: usize,
    pub added_materials: usize,
    pub removed_materials: usize,
}

impl SceneDelta {
    /// Direct edits only. Ignore derived world transforms and evaluation caches.
    pub fn modified_fields(
        prev: &SceneObject,
        obj: &SceneObject,
    ) -> impl Iterator<Item = &'static str> {
        let locked = prev.metadata.contains_key("locked") != obj.metadata.contains_key("locked");
        let other_metadata = prev.metadata != obj.metadata
            && (!locked
                || prev
                    .metadata
                    .iter()
                    .filter(|(k, _)| k.as_str() != "locked")
                    .ne(obj.metadata.iter().filter(|(k, _)| k.as_str() != "locked")));
        [
            ("name", prev.name != obj.name),
            ("transform", prev.local_transform != obj.local_transform),
            ("mesh", prev.mesh != obj.mesh),
            (
                "materials",
                prev.material_overrides != obj.material_overrides,
            ),
            ("visible", prev.visible != obj.visible),
            ("parent", prev.parent != obj.parent),
            ("instances", prev.instances != obj.instances),
            (
                "modifiers",
                prev.modifiers.entries() != obj.modifiers.entries(),
            ),
            ("locked", locked),
            ("metadata", other_metadata),
        ]
        .into_iter()
        .filter_map(|(field, changed)| changed.then_some(field))
    }

    /// Compute an incremental structural delta between `before` and `after`.
    #[must_use]
    pub fn compute(before: &Scene, after: &Scene) -> Self {
        let mut added_objects = Vec::new();
        let mut removed_objects = Vec::new();
        let mut modified_objects = Vec::new();

        for (id, obj) in &after.objects {
            match before.objects.get(id) {
                None => added_objects.push(obj.name.clone()),
                Some(prev) => {
                    if Self::modified_fields(prev, obj).next().is_some() {
                        modified_objects.push(obj.name.clone());
                    }
                }
            }
        }
        for (id, obj) in &before.objects {
            if !after.objects.contains_key(id) {
                removed_objects.push(obj.name.clone());
            }
        }

        let added_meshes = after
            .meshes
            .keys()
            .filter(|k| !before.meshes.contains_key(*k))
            .count();
        let removed_meshes = before
            .meshes
            .keys()
            .filter(|k| !after.meshes.contains_key(*k))
            .count();
        let added_materials = after
            .materials
            .definitions
            .keys()
            .filter(|k| !before.materials.definitions.contains_key(*k))
            .count();
        let removed_materials = before
            .materials
            .definitions
            .keys()
            .filter(|k| !after.materials.definitions.contains_key(*k))
            .count();

        Self {
            from_revision: before.revision,
            to_revision: after.revision,
            added_objects,
            removed_objects,
            modified_objects,
            added_meshes,
            removed_meshes,
            added_materials,
            removed_materials,
        }
    }
}

/// Transactional undo/redo/checkpoint/branch manager wrapping a `Scene`.
#[derive(Debug, Clone)]
pub struct SceneHistory {
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    checkpoints: BTreeMap<CheckpointId, (String, Arc<Scene>)>,
    checkpoint_order: Vec<CheckpointId>,
    branches: BTreeMap<String, Arc<Scene>>,
    active_branch: String,
    active_tx: Option<(String, Arc<Scene>)>,
    best_candidate: Option<(f64, String, Arc<Scene>)>,
    max_history: usize,
    max_checkpoints: usize,
}

impl Default for SceneHistory {
    fn default() -> Self {
        Self::new(64)
    }
}

impl SceneHistory {
    #[must_use]
    pub fn new(max_history: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            checkpoints: BTreeMap::new(),
            checkpoint_order: Vec::new(),
            branches: BTreeMap::new(),
            active_branch: "main".to_string(),
            active_tx: None,
            best_candidate: None,
            max_history: max_history.max(4),
            max_checkpoints: 64,
        }
    }

    /// Record pre-mutation snapshot before an atomic edit.
    pub fn record_snapshot(&mut self, label: impl Into<String>, scene: &Scene) {
        if self.active_tx.is_some() {
            // Inside an explicit multi-step transaction, wait for commit.
            return;
        }
        self.push_undo(label.into(), Arc::new(scene.clone()));
        self.redo_stack.clear();
    }

    fn push_undo(&mut self, label: String, scene: Arc<Scene>) {
        if self.undo_stack.len() >= self.max_history {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot { label, scene });
    }

    /// Begin an explicit multi-command atomic transaction.
    pub fn begin_transaction(
        &mut self,
        label: impl Into<String>,
        scene: &Scene,
    ) -> BleshyResult<()> {
        if self.active_tx.is_some() {
            return Err(BleshyError::new(
                ErrorCode::TransactionError,
                "a transaction is already active",
            )
            .with_remediation("commit or rollback the active transaction first"));
        }
        self.active_tx = Some((label.into(), Arc::new(scene.clone())));
        Ok(())
    }

    /// Commit the active transaction as a single undoable step.
    pub fn commit_transaction(&mut self) -> BleshyResult<String> {
        let (label, pre_state) = self.active_tx.take().ok_or_else(|| {
            BleshyError::new(
                ErrorCode::TransactionError,
                "no active transaction to commit",
            )
        })?;
        self.push_undo(label.clone(), pre_state);
        self.redo_stack.clear();
        Ok(label)
    }

    /// Roll back all mutations performed since `begin_transaction`.
    pub fn rollback_transaction(&mut self, scene: &mut Scene) -> BleshyResult<String> {
        let (label, pre_state) = self.active_tx.take().ok_or_else(|| {
            BleshyError::new(
                ErrorCode::TransactionError,
                "no active transaction to rollback",
            )
        })?;
        *scene = Arc::unwrap_or_clone(pre_state);
        Ok(label)
    }

    // Rollback saves only the scene, not the history stacks or active branch.
    fn require_committed_history(&self) -> BleshyResult<()> {
        if self.in_transaction() {
            return Err(BleshyError::new(
                ErrorCode::TransactionError,
                "Cannot navigate history during an active transaction",
            )
            .with_remediation("Commit or roll back the active transaction first"));
        }
        Ok(())
    }

    /// Undo the last committed change, returning its label.
    pub fn undo(&mut self, scene: &mut Scene) -> BleshyResult<String> {
        self.require_committed_history()?;
        let snap = self
            .undo_stack
            .pop()
            .ok_or_else(|| BleshyError::new(ErrorCode::TransactionError, "undo stack is empty"))?;
        let label = snap.label.clone();
        let prev = std::mem::replace(scene, Arc::unwrap_or_clone(snap.scene));
        self.redo_stack.push(Snapshot {
            label: label.clone(),
            scene: Arc::new(prev),
        });
        Ok(label)
    }

    /// Redo the most recently undone change.
    pub fn redo(&mut self, scene: &mut Scene) -> BleshyResult<String> {
        self.require_committed_history()?;
        let snap = self
            .redo_stack
            .pop()
            .ok_or_else(|| BleshyError::new(ErrorCode::TransactionError, "redo stack is empty"))?;
        let label = snap.label.clone();
        let prev = std::mem::replace(scene, Arc::unwrap_or_clone(snap.scene));
        self.push_undo(label.clone(), Arc::new(prev));
        Ok(label)
    }

    /// Save a named immutable checkpoint returning its stable `CheckpointId`.
    /// Evicts the oldest checkpoint when `max_checkpoints` is reached to bound memory growth.
    pub fn create_checkpoint(&mut self, label: impl Into<String>, scene: &Scene) -> CheckpointId {
        while self.checkpoints.len() >= self.max_checkpoints && !self.checkpoint_order.is_empty() {
            let oldest = self.checkpoint_order.remove(0);
            self.checkpoints.remove(&oldest);
        }
        let id = CheckpointId::new();
        self.checkpoints
            .insert(id, (label.into(), Arc::new(scene.clone())));
        self.checkpoint_order.push(id);
        id
    }

    /// Delete a stored checkpoint to reclaim retained scene references.
    pub fn delete_checkpoint(&mut self, id: CheckpointId) -> BleshyResult<String> {
        let (label, _) = self
            .checkpoints
            .remove(&id)
            .ok_or_else(|| BleshyError::not_found("checkpoint", id))?;
        self.checkpoint_order.retain(|&cid| cid != id);
        Ok(label)
    }

    #[must_use]
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Restore a checkpoint as one edit or as part of the active transaction.
    pub fn restore_checkpoint(
        &mut self,
        id: CheckpointId,
        scene: &mut Scene,
    ) -> BleshyResult<String> {
        let (label, saved) = self
            .checkpoints
            .get(&id)
            .cloned()
            .ok_or_else(|| BleshyError::not_found("checkpoint", id))?;
        self.record_snapshot(format!("before restore '{label}'"), scene);
        *scene = (*saved).clone();
        Ok(label)
    }

    /// Record a candidate scene with a scalar quality score (higher is better), retaining the best.
    pub fn record_candidate(
        &mut self,
        score: f64,
        label: impl Into<String>,
        scene: &Scene,
    ) -> bool {
        if self
            .best_candidate
            .as_ref()
            .is_none_or(|(best, _, _)| score > *best)
        {
            self.best_candidate = Some((score, label.into(), Arc::new(scene.clone())));
            true
        } else {
            false
        }
    }

    pub fn restore_best_candidate(&mut self, scene: &mut Scene) -> BleshyResult<(f64, String)> {
        let (score, label, best) = self.best_candidate.clone().ok_or_else(|| {
            BleshyError::new(ErrorCode::NotFound, "no evaluated candidates recorded yet")
        })?;
        self.record_snapshot(format!("before best candidate '{label}'"), scene);
        *scene = (*best).clone();
        Ok((score, label))
    }

    #[must_use]
    pub fn entries(&self) -> Vec<HistoryEntry> {
        self.undo_stack
            .iter()
            .enumerate()
            .map(|(idx, s)| HistoryEntry {
                index: idx,
                revision: s.scene.revision,
                label: s.label.clone(),
                object_count: s.scene.objects.len(),
                mesh_count: s.scene.meshes.len(),
            })
            .collect()
    }

    #[must_use]
    pub fn in_transaction(&self) -> bool {
        self.active_tx.is_some()
    }

    /// Create a named copy-on-write scene branch from the current scene state.
    pub fn create_branch(&mut self, name: impl Into<String>, scene: &Scene) -> BleshyResult<()> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(BleshyError::invalid_param(
                "branch name",
                "branch name cannot be empty",
            ));
        }
        self.branches.insert(name, Arc::new(scene.clone()));
        Ok(())
    }

    /// Switch to a named branch, saving the current active branch state first.
    pub fn switch_branch(&mut self, name: &str, scene: &mut Scene) -> BleshyResult<SceneDelta> {
        self.require_committed_history()?;
        let target = self
            .branches
            .get(name)
            .cloned()
            .ok_or_else(|| BleshyError::not_found("branch", name))?;
        let delta = SceneDelta::compute(scene, &target);
        let prev = Arc::new(std::mem::replace(scene, (*target).clone()));
        self.branches
            .insert(self.active_branch.clone(), Arc::clone(&prev));
        self.push_undo(format!("switch branch -> {name}"), prev);
        self.redo_stack.clear();
        self.active_branch = name.to_string();
        Ok(delta)
    }

    #[must_use]
    pub fn active_branch(&self) -> &str {
        &self.active_branch
    }

    #[must_use]
    pub fn list_branches(&self) -> Vec<String> {
        let mut names: Vec<String> = self.branches.keys().cloned().collect();
        if !names.contains(&self.active_branch) {
            names.push(self.active_branch.clone());
            names.sort();
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bleshy_core::ResourceBudgets;
    use bleshy_math::Transform;

    #[test]
    fn rollback_after_restore_preserves_both_history_stacks() {
        let mut hist = SceneHistory::new(4);
        let mut scene = Scene::new("start");
        let checkpoint = hist.create_checkpoint("initial", &scene);
        for name in ["one", "two", "three", "four", "five"] {
            hist.record_snapshot(name, &scene);
            scene.name = name.into();
        }
        hist.undo(&mut scene).unwrap();
        hist.begin_transaction("temporary", &scene).unwrap();
        scene.name = "pending".into();
        for _ in 0..3 {
            hist.restore_checkpoint(checkpoint, &mut scene).unwrap();
            assert_eq!(scene.name, "start");
        }
        hist.rollback_transaction(&mut scene).unwrap();
        assert_eq!(scene.name, "four");
        assert_eq!(hist.entries().len(), 3);
        hist.redo(&mut scene).unwrap();
        assert_eq!(scene.name, "five");
        for expected in ["four", "three", "two", "one"] {
            hist.undo(&mut scene).unwrap();
            assert_eq!(scene.name, expected);
        }
    }

    #[test]
    fn committed_restores_are_one_reversible_edit() {
        let mut hist = SceneHistory::default();
        let mut scene = Scene::new("checkpoint");
        let checkpoint = hist.create_checkpoint("initial", &scene);
        scene.name = "candidate".into();
        hist.record_candidate(1., "candidate", &scene);
        scene.name = "before".into();
        hist.begin_transaction("recover", &scene).unwrap();
        let missing = CheckpointId::new();
        assert!(hist.restore_checkpoint(missing, &mut scene).is_err());
        assert_eq!(scene.name, "before");
        hist.restore_checkpoint(checkpoint, &mut scene).unwrap();
        hist.restore_best_candidate(&mut scene).unwrap();
        assert_eq!(scene.name, "candidate");
        hist.commit_transaction().unwrap();
        assert_eq!(hist.entries().len(), 1);
        assert_eq!(hist.undo(&mut scene).unwrap(), "recover");
        assert_eq!(scene.name, "before");
        hist.redo(&mut scene).unwrap();
        assert_eq!(scene.name, "candidate");
    }

    #[test]
    fn standalone_recovery_replaces_stale_redo_and_can_be_undone() {
        let mut hist = SceneHistory::default();
        let mut scene = Scene::new("saved");
        let checkpoint = hist.create_checkpoint("saved", &scene);
        hist.record_candidate(1., "saved", &scene);
        scene.name = "current".into();
        hist.record_snapshot("edit", &scene);
        scene.name = "future".into();
        hist.undo(&mut scene).unwrap();
        for candidate in [false, true] {
            if candidate {
                hist.restore_best_candidate(&mut scene).unwrap();
            } else {
                hist.restore_checkpoint(checkpoint, &mut scene).unwrap();
            }
            assert!(hist.redo(&mut scene).is_err());
            assert_eq!(scene.name, "saved");
            hist.undo(&mut scene).unwrap();
            assert_eq!(scene.name, "current");
        }
    }

    #[test]
    fn navigation_cannot_replace_uncommitted_edits() {
        let mut hist = SceneHistory::default();
        let mut scene = Scene::new("before");
        hist.create_branch("other", &scene).unwrap();
        hist.record_snapshot("edit", &scene);
        scene.name = "current".into();
        hist.record_snapshot("future", &scene);
        scene.name = "future".into();
        hist.undo(&mut scene).unwrap();
        hist.begin_transaction("pending", &scene).unwrap();
        scene.name = "pending".into();
        for err in [
            hist.undo(&mut scene).unwrap_err(),
            hist.redo(&mut scene).unwrap_err(),
            hist.switch_branch("other", &mut scene).unwrap_err(),
        ] {
            assert_eq!(err.code, ErrorCode::TransactionError);
            assert!(err.remediation.is_some());
        }
        assert_eq!(scene.name, "pending");
        assert_eq!(hist.active_branch(), "main");
        hist.rollback_transaction(&mut scene).unwrap();
        hist.redo(&mut scene).unwrap();
        assert_eq!(scene.name, "future");
        hist.switch_branch("other", &mut scene).unwrap();
        assert_eq!(scene.name, "before");
    }

    #[test]
    fn scene_hierarchy_cycle_check_and_transaction_rollback() {
        let budgets = ResourceBudgets::default();
        let mut scene = Scene::new("test");
        let mut hist = SceneHistory::default();

        let a = scene
            .create_object("a", None, Transform::IDENTITY, None, &budgets)
            .unwrap();
        let b = scene
            .create_object("b", None, Transform::IDENTITY, Some(a), &budgets)
            .unwrap();
        // Reparenting parent under child must fail with HierarchyCycle.
        assert_eq!(
            scene.set_parent(a, Some(b), &budgets).unwrap_err().code,
            ErrorCode::HierarchyCycle
        );

        hist.begin_transaction("add_temp", &scene).unwrap();
        let c = scene
            .create_object("temp", None, Transform::IDENTITY, None, &budgets)
            .unwrap();
        assert!(scene.objects.contains_key(&c));
        hist.rollback_transaction(&mut scene).unwrap();
        assert!(!scene.objects.contains_key(&c));

        let chk = hist.create_checkpoint("baseline", &scene);
        hist.record_snapshot("move_b", &scene);
        scene
            .set_transform(b, Transform::from_translation(bleshy_math::Vec3::X))
            .unwrap();
        hist.undo(&mut scene).unwrap();
        assert_eq!(
            scene.objects[&b].local_transform.translation,
            bleshy_math::Vec3::ZERO
        );
        hist.redo(&mut scene).unwrap();
        assert_eq!(
            scene.objects[&b].local_transform.translation,
            bleshy_math::Vec3::X
        );
        hist.restore_checkpoint(chk, &mut scene).unwrap();
        assert_eq!(
            scene.objects[&b].local_transform.translation,
            bleshy_math::Vec3::ZERO
        );

        // Named copy-on-write branching and structural SceneDelta diffing.
        hist.create_branch("variant_b", &scene).unwrap();
        scene
            .set_transform(b, Transform::from_translation(bleshy_math::Vec3::Y))
            .unwrap();
        let delta = hist.switch_branch("variant_b", &mut scene).unwrap();
        assert_eq!(hist.active_branch(), "variant_b");
        assert_eq!(delta.modified_objects, vec!["b".to_string()]);
        assert!(hist.list_branches().contains(&"main".to_string()));
    }
}
