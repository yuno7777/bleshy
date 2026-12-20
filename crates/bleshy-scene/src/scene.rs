//! Core Scene graph, shared copy-on-write mesh/texture registries, dirty world transform
//! propagation, hierarchy cycle & depth validation, and instanced object support.

use crate::camera::Camera;
use crate::constraints::{
    ContactSolveReport, ContactTarget, MAX_SCENE_CONTACT_CONSTRAINTS, SurfaceContactConstraint,
    evaluate_scene_contact_constraints, solve_scene_contact_constraints,
};
use crate::light::{EnvironmentLight, Light, LightingPreset, build_lighting_preset};
use bleshy_core::{
    BleshyError, BleshyResult, ErrorCode, FORMAT_VERSION, MaterialId, MeshId, ObjectId,
    ResourceBudgets, RevisionId, SceneId, TextureId,
};
use bleshy_geometry::{ContactSolverConfig, ModifierStack};
use bleshy_material::MaterialLibrary;
use bleshy_math::{Aabb, Mat4, Transform};
use bleshy_mesh::{EditableMesh, RenderMesh};
use bleshy_texture::Texture;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Stored mesh asset retaining optional editable source alongside GPU-ready `RenderMesh`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshAsset {
    pub id: MeshId,
    pub name: String,
    pub editable: Option<Arc<EditableMesh>>,
    pub render: Arc<RenderMesh>,
    pub revision: RevisionId,
}

impl MeshAsset {
    #[must_use]
    pub fn from_editable(name: impl Into<String>, editable: EditableMesh) -> Self {
        let render = Arc::new(editable.to_render_mesh());
        Self {
            id: MeshId::new(),
            name: name.into(),
            editable: Some(Arc::new(editable)),
            render,
            revision: RevisionId::ZERO,
        }
    }

    #[must_use]
    pub fn from_render(name: impl Into<String>, render: RenderMesh) -> Self {
        Self {
            id: MeshId::new(),
            name: name.into(),
            editable: None,
            render: Arc::new(render),
            revision: RevisionId::ZERO,
        }
    }
}

/// Object node inside the scene hierarchy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneObject {
    pub id: ObjectId,
    pub name: String,
    pub parent: Option<ObjectId>,
    pub children: Vec<ObjectId>,
    pub local_transform: Transform,
    #[serde(skip, default = "default_identity")]
    pub world_matrix: Mat4,
    #[serde(skip, default = "default_true")]
    pub world_dirty: bool,
    pub visible: bool,
    pub mesh: Option<MeshId>,
    pub material_overrides: BTreeMap<u32, MaterialId>,
    #[serde(default)]
    pub modifiers: ModifierStack,
    /// Optional evaluated render mesh when non-empty modifier stack overrides base mesh.
    #[serde(skip)]
    pub evaluated_mesh: Option<Arc<RenderMesh>>,
    #[serde(skip)]
    pub evaluated_mesh_key: Option<(MeshId, RevisionId, u64)>,
    /// Optional additional instance transforms sharing this object's geometry/material.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<Transform>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}

fn default_identity() -> Mat4 {
    Mat4::IDENTITY
}
fn default_true() -> bool {
    true
}

/// Complete Bleshy 3D scene holding hierarchy, shared assets, cameras, and lighting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_quality: Option<bleshy_core::GenerationProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_quality: Option<bleshy_core::GenerationProfile>,
    pub format_version: u32,
    pub id: SceneId,
    pub name: String,
    pub revision: RevisionId,
    pub objects: BTreeMap<ObjectId, SceneObject>,
    pub meshes: BTreeMap<MeshId, MeshAsset>,
    pub materials: MaterialLibrary,
    pub textures: BTreeMap<TextureId, Arc<Texture>>,
    pub cameras: BTreeMap<String, Camera>,
    pub active_camera: String,
    pub lights: Vec<Light>,
    pub environment: EnvironmentLight,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, Vec<ObjectId>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skeletons: Vec<crate::rig::Skeleton>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skins: BTreeMap<ObjectId, (usize, crate::rig::SkinBinding)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animations: Vec<crate::rig::AnimationClip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contact_constraints: Vec<SurfaceContactConstraint>,
    #[serde(default, skip_serializing_if = "ContactSolverConfig::is_default")]
    pub contact_solver: ContactSolverConfig,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new("untitled")
    }
}

impl Scene {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        let mut cameras = BTreeMap::new();
        cameras.insert("main".into(), Camera::default());
        let (lights, environment) = build_lighting_preset(LightingPreset::StudioProduct);
        Self {
            project_quality: None,
            scene_quality: None,
            format_version: FORMAT_VERSION,
            id: SceneId::new(),
            name: name.into(),
            revision: RevisionId::ZERO,
            objects: BTreeMap::new(),
            meshes: BTreeMap::new(),
            materials: MaterialLibrary::new(),
            textures: BTreeMap::new(),
            cameras,
            active_camera: "main".into(),
            lights,
            environment,
            groups: BTreeMap::new(),
            skeletons: Vec::new(),
            skins: BTreeMap::new(),
            animations: Vec::new(),
            contact_constraints: Vec::new(),
            contact_solver: ContactSolverConfig::default(),
        }
    }

    pub fn add_mesh(&mut self, asset: MeshAsset) -> MeshId {
        let id = asset.id;
        self.meshes.insert(id, asset);
        self.revision = self.revision.next();
        id
    }

    #[must_use]
    pub fn total_texture_bytes(&self) -> usize {
        self.textures.values().map(|t| t.memory_bytes()).sum()
    }

    pub fn add_texture(&mut self, texture: Texture) -> TextureId {
        let id = texture.id;
        self.textures.insert(id, Arc::new(texture));
        self.revision = self.revision.next();
        id
    }

    /// Insert a texture while enforcing `ResourceBudgets::max_scene_texture_bytes`.
    pub fn add_texture_checked(
        &mut self,
        texture: Texture,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<TextureId> {
        let next_bytes = self
            .total_texture_bytes()
            .saturating_add(texture.memory_bytes());
        if next_bytes > budgets.max_scene_texture_bytes {
            return Err(BleshyError::budget_exceeded(
                format!(
                    "scene texture memory ({next_bytes} B) exceeds max_scene_texture_bytes ({} B)",
                    budgets.max_scene_texture_bytes
                ),
                "reduce texture resolutions or remove unused textures",
            ));
        }
        Ok(self.add_texture(texture))
    }

    /// Validate that deserialized parent-child links contain no cycles, dangling references, or excessive depth.
    pub fn validate_hierarchy(&self, budgets: &ResourceBudgets) -> BleshyResult<()> {
        for (&id, obj) in &self.objects {
            obj.local_transform.validate()?;
            let mut cur = obj.parent;
            let mut depth = 1usize;
            let mut visited = std::collections::HashSet::new();
            visited.insert(id);
            while let Some(pid) = cur {
                if !visited.insert(pid) {
                    return Err(BleshyError::new(
                        ErrorCode::HierarchyCycle,
                        format!("cycle detected in scene hierarchy involving object {id}"),
                    ));
                }
                let Some(parent_obj) = self.objects.get(&pid) else {
                    return Err(BleshyError::not_found("parent object", pid));
                };
                depth += 1;
                budgets.check_scene_depth(depth)?;
                cur = parent_obj.parent;
            }
        }
        Ok(())
    }

    /// Create a new object in the scene (optionally parented with cycle & depth validation).
    pub fn create_object(
        &mut self,
        name: impl Into<String>,
        mesh: Option<MeshId>,
        transform: Transform,
        parent: Option<ObjectId>,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<ObjectId> {
        transform.validate()?;
        if let Some(pid) = parent {
            if !self.objects.contains_key(&pid) {
                return Err(BleshyError::not_found("parent object", pid));
            }
            let depth = self.object_depth(pid) + 1;
            budgets.check_scene_depth(depth)?;
        }
        let id = ObjectId::new();
        let obj = SceneObject {
            id,
            name: name.into(),
            parent,
            children: Vec::new(),
            local_transform: transform,
            world_matrix: transform.to_matrix(),
            world_dirty: true,
            visible: true,
            mesh,
            material_overrides: BTreeMap::new(),
            modifiers: ModifierStack::new(),
            evaluated_mesh: None,
            evaluated_mesh_key: None,
            instances: Vec::new(),
            metadata: BTreeMap::new(),
        };
        self.objects.insert(id, obj);
        if let Some(pid) = parent
            && let Some(p) = self.objects.get_mut(&pid)
        {
            p.children.push(id);
        }
        self.mark_subtree_dirty(id);
        self.revision = self.revision.next();
        Ok(id)
    }

    /// Reparent `child` under `new_parent` while strictly preventing hierarchy cycles & max depth violations.
    pub fn set_parent(
        &mut self,
        child: ObjectId,
        new_parent: Option<ObjectId>,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<()> {
        if !self.objects.contains_key(&child) {
            return Err(BleshyError::not_found("object", child));
        }
        if let Some(np) = new_parent {
            if !self.objects.contains_key(&np) {
                return Err(BleshyError::not_found("parent object", np));
            }
            // Cycle check: walk ancestors from `np` upward; must never hit `child`.
            let mut cur = Some(np);
            let mut depth = 1usize;
            while let Some(id) = cur {
                if id == child {
                    return Err(BleshyError::new(
                        ErrorCode::HierarchyCycle,
                        format!("reparenting {child} under {np} creates a hierarchy cycle"),
                    ));
                }
                depth += 1;
                cur = self.objects.get(&id).and_then(|o| o.parent);
            }
            budgets.check_scene_depth(depth + self.subtree_height(child))?;
        }

        if let Some(old_p) = self.objects.get(&child).and_then(|o| o.parent)
            && let Some(p) = self.objects.get_mut(&old_p)
        {
            p.children.retain(|&c| c != child);
        }
        self.objects.get_mut(&child).unwrap().parent = new_parent;
        if let Some(np) = new_parent {
            self.objects.get_mut(&np).unwrap().children.push(child);
        }
        self.mark_subtree_dirty(child);
        self.revision = self.revision.next();
        Ok(())
    }

    /// Delete an object and optionally detach its children to root.
    pub fn delete_object(&mut self, id: ObjectId) -> BleshyResult<()> {
        let obj = self
            .objects
            .remove(&id)
            .ok_or_else(|| BleshyError::not_found("object", id))?;
        if let Some(pid) = obj.parent
            && let Some(p) = self.objects.get_mut(&pid)
        {
            p.children.retain(|&c| c != id);
        }
        for child_id in obj.children {
            if let Some(c) = self.objects.get_mut(&child_id) {
                c.parent = None;
            }
            self.mark_subtree_dirty(child_id);
        }
        for members in self.groups.values_mut() {
            members.retain(|&m| m != id);
        }
        self.contact_constraints.retain(|c| {
            c.subject != id
                && !matches!(c.target, ContactTarget::Object { object_id } if object_id == id)
        });
        self.revision = self.revision.next();
        Ok(())
    }

    /// Register a new surface-contact constraint after validating parameters, uniqueness, and object existence.
    pub fn add_contact_constraint(
        &mut self,
        constraint: SurfaceContactConstraint,
    ) -> BleshyResult<String> {
        constraint.validate_parameters()?;
        if self.contact_constraints.len() >= MAX_SCENE_CONTACT_CONSTRAINTS {
            return Err(BleshyError::budget_exceeded(
                format!("scene already has {MAX_SCENE_CONTACT_CONSTRAINTS} contact constraints"),
                "remove unused contact constraints before adding more",
            ));
        }
        if self
            .contact_constraints
            .iter()
            .any(|c| c.id == constraint.id)
        {
            return Err(BleshyError::new(
                ErrorCode::AlreadyExists,
                format!("contact constraint '{}' already exists", constraint.id),
            )
            .with_field("id"));
        }
        if !self.objects.contains_key(&constraint.subject) {
            return Err(BleshyError::not_found("subject object", constraint.subject));
        }
        if let ContactTarget::Object { object_id } = constraint.target
            && !self.objects.contains_key(&object_id)
        {
            return Err(BleshyError::not_found("target object", object_id));
        }
        let id = constraint.id.clone();
        self.contact_constraints.push(constraint);
        self.revision = self.revision.next();
        Ok(id)
    }

    /// Remove a surface-contact constraint by ID.
    pub fn remove_contact_constraint(
        &mut self,
        constraint_id: &str,
    ) -> BleshyResult<SurfaceContactConstraint> {
        let pos = self
            .contact_constraints
            .iter()
            .position(|c| c.id == constraint_id)
            .ok_or_else(|| BleshyError::not_found("contact constraint", constraint_id))?;
        let removed = self.contact_constraints.remove(pos);
        self.revision = self.revision.next();
        Ok(removed)
    }

    /// Evaluate active surface-contact constraints read-only without moving objects.
    pub fn evaluate_contact_constraints(
        &mut self,
        budgets: &ResourceBudgets,
        tolerance_override: Option<f32>,
    ) -> BleshyResult<ContactSolveReport> {
        evaluate_scene_contact_constraints(self, budgets, tolerance_override)
    }

    /// Solve active surface-contact constraints deterministically across the scene hierarchy.
    pub fn solve_contact_constraints(
        &mut self,
        budgets: &ResourceBudgets,
        tolerance_override: Option<f32>,
        max_iterations_override: Option<usize>,
    ) -> BleshyResult<ContactSolveReport> {
        solve_scene_contact_constraints(self, budgets, tolerance_override, max_iterations_override)
    }

    pub fn set_transform(&mut self, id: ObjectId, transform: Transform) -> BleshyResult<()> {
        transform.validate()?;
        let obj = self
            .objects
            .get_mut(&id)
            .ok_or_else(|| BleshyError::not_found("object", id))?;
        obj.local_transform = transform;
        self.mark_subtree_dirty(id);
        self.revision = self.revision.next();
        Ok(())
    }

    pub fn assign_material(
        &mut self,
        object_id: ObjectId,
        slot: u32,
        material_id: MaterialId,
    ) -> BleshyResult<()> {
        self.materials.resolve(material_id)?;
        let obj = self
            .objects
            .get_mut(&object_id)
            .ok_or_else(|| BleshyError::not_found("object", object_id))?;
        obj.material_overrides.insert(slot, material_id);
        self.revision = self.revision.next();
        Ok(())
    }

    pub fn apply_lighting_preset(&mut self, preset: LightingPreset) {
        let (lights, env) = build_lighting_preset(preset);
        self.lights = lights;
        self.environment = env;
        self.revision = self.revision.next();
    }

    pub fn mark_subtree_dirty(&mut self, id: ObjectId) {
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(o) = self.objects.get_mut(&cur) {
                o.world_dirty = true;
                stack.extend(o.children.iter().copied());
            }
        }
    }

    /// Recompute cached world matrices for all dirty objects in top-down order.
    pub fn update_world_transforms(&mut self) {
        let roots: Vec<ObjectId> = self
            .objects
            .values()
            .filter(|o| o.parent.is_none())
            .map(|o| o.id)
            .collect();
        for root in roots {
            self.update_node_transform(root, Mat4::IDENTITY, false);
        }
    }

    fn update_node_transform(&mut self, id: ObjectId, parent_world: Mat4, parent_dirty: bool) {
        let (local, dirty, children) = {
            let Some(o) = self.objects.get(&id) else {
                return;
            };
            (
                o.local_transform.to_matrix(),
                o.world_dirty || parent_dirty,
                o.children.clone(),
            )
        };
        let world = if dirty {
            let w = parent_world * local;
            if let Some(o) = self.objects.get_mut(&id) {
                o.world_matrix = w;
                o.world_dirty = false;
            }
            w
        } else {
            self.objects[&id].world_matrix
        };
        for child in children {
            self.update_node_transform(child, world, dirty);
        }
    }

    /// Evaluate an object's modifier stack if non-empty and return its active `Arc<RenderMesh>`.
    pub fn resolve_object_render_mesh(
        &mut self,
        id: ObjectId,
        budgets: &ResourceBudgets,
    ) -> BleshyResult<Option<Arc<RenderMesh>>> {
        let (mesh_id, has_mods) = {
            let o = self
                .objects
                .get(&id)
                .ok_or_else(|| BleshyError::not_found("object", id))?;
            (o.mesh, !o.modifiers.is_empty())
        };
        let Some(mid) = mesh_id else {
            return Ok(None);
        };
        if !has_mods {
            let asset = self
                .meshes
                .get(&mid)
                .ok_or_else(|| BleshyError::not_found("mesh", mid))?;
            return Ok(Some(Arc::clone(&asset.render)));
        }
        let editable = self
            .meshes
            .get(&mid)
            .and_then(|a| a.editable.clone())
            .ok_or_else(|| {
                BleshyError::new(
                    ErrorCode::InvalidGeometry,
                    "modifier evaluation requires editable mesh source",
                )
            })?;
        let obj = self.objects.get_mut(&id).unwrap();
        let cache_key = (mid, editable.revision, obj.modifiers.version());
        if obj.evaluated_mesh_key == Some(cache_key)
            && let Some(ref cached_rm) = obj.evaluated_mesh
        {
            return Ok(Some(Arc::clone(cached_rm)));
        }
        let eval_em = obj.modifiers.evaluate(&editable, budgets)?;
        let mut rm = eval_em.to_render_mesh();
        rm.revision = RevisionId(
            editable
                .revision
                .value()
                .wrapping_mul(31)
                .wrapping_add(obj.modifiers.version())
                .wrapping_add(1),
        );
        let rm_arc = Arc::new(rm);
        obj.evaluated_mesh = Some(Arc::clone(&rm_arc));
        obj.evaluated_mesh_key = Some(cache_key);
        Ok(Some(rm_arc))
    }

    /// Compute combined world-space AABB across foreground subject objects (excluding `backdrop` / `studio_floor`),
    /// falling back to `world_bounds()` if all objects are tagged as backdrop.
    pub fn subject_bounds(&mut self) -> Aabb {
        self.update_world_transforms();
        let mut bounds = Aabb::EMPTY;
        for obj in self.objects.values() {
            if !obj.visible
                || obj.name.contains("floor")
                || obj.name.contains("plinth")
                || obj.metadata.get("role").is_some_and(|r| r == "backdrop")
            {
                continue;
            }
            let rm = obj.evaluated_mesh.as_ref().or_else(|| {
                obj.mesh
                    .and_then(|mid| self.meshes.get(&mid).map(|a| &a.render))
            });
            let Some(mesh) = rm else { continue };
            let local_bb = mesh.aabb();
            if obj.instances.is_empty() {
                bounds.merge(&local_bb.transformed(obj.world_matrix));
            } else {
                for inst in &obj.instances {
                    bounds.merge(&local_bb.transformed(obj.world_matrix * inst.to_matrix()));
                }
            }
        }
        if bounds.is_empty() {
            self.world_bounds()
        } else {
            bounds
        }
    }

    /// Compute combined world-space AABB across all visible mesh objects & instances.
    pub fn world_bounds(&mut self) -> Aabb {
        self.update_world_transforms();
        let mut bounds = Aabb::EMPTY;
        for obj in self.objects.values() {
            if !obj.visible {
                continue;
            }
            let rm = obj.evaluated_mesh.as_ref().or_else(|| {
                obj.mesh
                    .and_then(|mid| self.meshes.get(&mid).map(|a| &a.render))
            });
            let Some(mesh) = rm else { continue };
            let local_bb = mesh.aabb();
            if obj.instances.is_empty() {
                bounds.merge(&local_bb.transformed(obj.world_matrix));
            } else {
                for inst in &obj.instances {
                    bounds.merge(&local_bb.transformed(obj.world_matrix * inst.to_matrix()));
                }
            }
        }
        bounds
    }

    /// Find first object matching `name`.
    #[must_use]
    pub fn find_object_by_name(&self, name: &str) -> Option<ObjectId> {
        self.objects.values().find(|o| o.name == name).map(|o| o.id)
    }

    fn object_depth(&self, mut id: ObjectId) -> usize {
        let mut d = 1;
        while let Some(pid) = self.objects.get(&id).and_then(|o| o.parent) {
            d += 1;
            id = pid;
            if d > 256 {
                break;
            }
        }
        d
    }

    fn subtree_height(&self, id: ObjectId) -> usize {
        let Some(o) = self.objects.get(&id) else {
            return 0;
        };
        o.children
            .iter()
            .map(|&c| 1 + self.subtree_height(c))
            .max()
            .unwrap_or(0)
    }
}
