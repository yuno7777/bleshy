//! Opt-in static prop export for Godot's collision import hints.

use crate::{AssetFormat, export_glb, validate_safe_path};
use bleshy_core::{BleshyError, BleshyResult, ObjectId, ResourceBudgets};
use bleshy_math::{Aabb, Mat4, Transform, Vec3};
use bleshy_mesh::RenderMesh;
use bleshy_scene::{MeshAsset, Scene};
use serde::{Deserialize, Serialize};
use std::path::Path;

mod lod;
pub use lod::{LodLevel, LodReport, export_godot_lods};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Collision {
    #[default]
    Box,
    PartBoxes,
}

#[derive(Debug, Serialize)]
pub struct PropReport {
    pub visual_nodes: usize,
    pub collision_triangles: usize,
    /// World position of the new ground-level pivot in the source scene.
    pub pivot: [f32; 3],
    pub size: [f32; 3],
}

/// Export visible meshes under a selected node, or all visible meshes if omitted.
/// The isolated scene shares mesh and texture buffers with the editor.
pub fn export_godot_prop(
    source: &Scene,
    path: &Path,
    root: Option<ObjectId>,
    collision: Collision,
    budgets: &ResourceBudgets,
) -> BleshyResult<PropReport> {
    validate_safe_path(path)?;
    if AssetFormat::from_path(path)? != AssetFormat::Glb {
        return Err(BleshyError::invalid_param("path", "Choose a .glb file"));
    }
    let (mut prop, boxes, report) = prepare_prop(source, root, collision, budgets)?;
    let proxy = collision_mesh(&boxes, report.pivot.into());
    let name = match collision {
        Collision::Box => "Collision-convcolonly",
        Collision::PartBoxes => "Collision-colonly",
    };
    let mid = prop.add_mesh(MeshAsset::from_render(name, proxy));
    prop.create_object(name, Some(mid), Transform::IDENTITY, None, budgets)?;
    export_glb(&mut prop, path)?;
    Ok(report)
}

fn prepare_prop(
    source: &Scene,
    root: Option<ObjectId>,
    collision: Collision,
    budgets: &ResourceBudgets,
) -> BleshyResult<(Scene, Vec<Aabb>, PropReport)> {
    let (mut prop, visuals, count) = select_visible(source, root, collision, budgets)?;
    let mut bounds = Aabb::EMPTY;
    let mut boxes = Vec::new();
    let (mut triangles, mut vertices) = (0, 0);
    for id in visuals {
        let mesh = prop
            .resolve_object_render_mesh(id, budgets)?
            .ok_or_else(|| BleshyError::not_found("mesh for object", id))?;
        mesh.validate_basic(budgets)?;
        if mesh.submeshes.iter().any(|sub| {
            !sub.index_count.is_multiple_of(3)
                || sub.index_offset as usize + sub.index_count as usize > mesh.indices.len()
        }) {
            return Err(BleshyError::invalid_param(
                "object_id",
                "Invalid submesh in selection",
            ));
        }
        let node = prop.objects.get_mut(&id).unwrap();
        node.evaluated_mesh = Some(mesh.clone());
        node.visible = true;
        // Do not let a source name act as an importer instruction.
        node.name = format!("{}_Visual", node.name.replace(['/', '$', '-'], "_"));
        let copies = node.instances.len().max(1);
        triangles += mesh.triangle_count() * copies;
        vertices += mesh.vertex_count() * copies;
        budgets.check_triangles(triangles)?;
        budgets.check_vertices(vertices)?;
        let mut include = |world: Mat4| -> BleshyResult<()> {
            let mut part = Aabb::EMPTY;
            for &index in &mesh.indices {
                let point = world.transform_point3(mesh.positions[index as usize]);
                if !point.is_finite() {
                    return Err(BleshyError::invalid_param(
                        "transform",
                        "Invalid world position",
                    ));
                }
                part.expand_point(point);
            }
            if part.is_empty() {
                return Err(BleshyError::invalid_param(
                    "object_id",
                    "Empty mesh in selection",
                ));
            }
            bounds = bounds.union(&part);
            if collision == Collision::PartBoxes {
                boxes.push(part);
            }
            Ok(())
        };
        if node.instances.is_empty() {
            include(node.world_matrix)?;
        } else {
            for instance in &node.instances {
                instance.validate()?;
                include(node.world_matrix * instance.to_matrix())?;
            }
        }
        copy_materials(source, &mut prop, id, &mesh, budgets)?;
    }
    if prop.total_texture_bytes() > budgets.max_scene_texture_bytes {
        return Err(BleshyError::budget_exceeded(
            "Prop exceeds the texture budget",
            "Select fewer textured parts",
        ));
    }
    if collision == Collision::Box {
        boxes.push(bounds);
    }
    let mut pivot = bounds.min + bounds.size() * 0.5;
    pivot.y = bounds.min.y;
    if !pivot.is_finite() || !bounds.size().is_finite() {
        return Err(BleshyError::invalid_param(
            "transform",
            "Prop is outside the supported range",
        ));
    }
    for node in prop.objects.values_mut().filter(|o| o.parent.is_none()) {
        node.local_transform.translation -= pivot;
        node.world_dirty = true;
    }
    if boxes.iter().any(|part| part.size().min_element() <= 0.) {
        return Err(BleshyError::invalid_param(
            "collision",
            "Flat collision box. Add thickness or use one box for the prop",
        ));
    }
    let collision_triangles = boxes.len() * 12;
    budgets.check_triangles(triangles + collision_triangles)?;
    budgets.check_vertices(vertices + boxes.len() * 8)?;
    Ok((
        prop,
        boxes,
        PropReport {
            visual_nodes: count,
            collision_triangles,
            pivot: pivot.to_array(),
            size: bounds.size().to_array(),
        },
    ))
}

fn select_visible(
    source: &Scene,
    root: Option<ObjectId>,
    collision: Collision,
    budgets: &ResourceBudgets,
) -> BleshyResult<(Scene, Vec<ObjectId>, usize)> {
    if let Some(id) = root
        && !source.objects.contains_key(&id)
    {
        return Err(BleshyError::not_found("object", id));
    }
    source.validate_hierarchy(budgets)?;
    let mut prop = Scene::new("Prop");
    let mut visuals = Vec::new();
    let mut count = 0;
    let limit = if collision == Collision::Box {
        1024
    } else {
        256
    };
    for (&id, obj) in &source.objects {
        let Some(mid) = obj.mesh else { continue };
        let mut current = Some(id);
        let mut selected = root.is_none();
        while let Some(key) = current {
            let node = &source.objects[&key];
            if node.id != key {
                return Err(BleshyError::invalid_param(
                    "object_id",
                    "Inconsistent scene object ID",
                ));
            }
            if !node.visible {
                selected = false;
                break;
            }
            selected |= root == Some(key);
            current = node.parent;
        }
        if !selected {
            continue;
        }
        if source.skins.contains_key(&id) {
            return Err(BleshyError::invalid_param(
                "object_id",
                "Select a static prop without a skin",
            ));
        }
        count += obj.instances.len().max(1);
        if count > limit {
            return Err(BleshyError::budget_exceeded(
                format!("This collision mode supports up to {limit} visible mesh nodes"),
                "Select a smaller group or use a single box",
            ));
        }
        // Retain ancestor transforms without their meshes or unrelated child links.
        let mut current = Some(id);
        while let Some(key) = current {
            if prop.objects.contains_key(&key) {
                break;
            }
            let mut node = source.objects[&key].clone();
            node.children.clear();
            node.world_dirty = true;
            node.visible = false;
            current = node.parent;
            prop.objects.insert(key, node);
        }
        let mesh = source
            .meshes
            .get(&mid)
            .ok_or_else(|| BleshyError::not_found("mesh", mid))?;
        prop.meshes.entry(mid).or_insert_with(|| mesh.clone());
        visuals.push(id);
    }
    if visuals.is_empty() {
        return Err(BleshyError::invalid_param(
            "object_id",
            "Select a prop with visible meshes",
        ));
    }
    for id in prop.objects.keys().copied().collect::<Vec<_>>() {
        if let Some(parent) = prop.objects[&id].parent {
            prop.objects.get_mut(&parent).unwrap().children.push(id);
        }
    }
    prop.update_world_transforms();
    Ok((prop, visuals, count))
}

// A scene can contain private reference textures belonging to another asset.
fn copy_materials(
    source: &Scene,
    prop: &mut Scene,
    id: ObjectId,
    mesh: &RenderMesh,
    budgets: &ResourceBudgets,
) -> BleshyResult<()> {
    let node = &prop.objects[&id];
    let slots = mesh
        .submeshes
        .iter()
        .map(|s| s.material_slot)
        .chain(mesh.submeshes.is_empty().then_some(0));
    for slot in slots {
        let Some(mid) = node
            .material_overrides
            .get(&slot)
            .copied()
            .or_else(|| mesh.material_slots.get(slot as usize).copied().flatten())
        else {
            continue;
        };
        if prop.materials.definitions.contains_key(&mid) {
            continue;
        }
        let mat = source.materials.resolve(mid)?;
        let t = &mat.textures;
        for tid in [
            t.base_color,
            t.metallic_roughness,
            t.normal,
            t.occlusion,
            t.emissive,
        ]
        .into_iter()
        .flatten()
        {
            let texture = source
                .textures
                .get(&tid)
                .ok_or_else(|| BleshyError::not_found("texture", tid))?;
            budgets.check_texture_dimensions(
                texture.width,
                texture.height,
                texture.format.bytes_per_pixel(),
            )?;
            prop.textures.insert(tid, texture.clone());
        }
        prop.materials.definitions.insert(mid, mat);
    }
    Ok(())
}

fn collision_mesh(boxes: &[Aabb], pivot: Vec3) -> RenderMesh {
    let mut mesh = RenderMesh::empty();
    for part in boxes {
        let start = mesh.positions.len() as u32;
        for z in [part.min.z, part.max.z] {
            for y in [part.min.y, part.max.y] {
                for x in [part.min.x, part.max.x] {
                    mesh.positions.push(Vec3::new(x, y, z) - pivot);
                }
            }
        }
        for [a, b, c, d] in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
        ] {
            mesh.indices.extend([a, b, c, a, c, d].map(|i| start + i));
        }
    }
    mesh.ensure_consistent_attributes();
    mesh
}
