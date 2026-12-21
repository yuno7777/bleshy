//! A portable Godot scene with native visibility ranges and one static collider.
use super::{Collision, PropReport, prepare_prop};
use crate::{export_glb, validate_safe_path};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ObjectId, ResourceBudgets};
use bleshy_math::{Aabb, Vec3};
use bleshy_mesh::{DecimateOptions, RenderMesh, decimate_qem};
use bleshy_scene::Scene;
use serde::Serialize;
use std::{collections::HashMap, fs, io::Write, path::Path, sync::Arc};

#[derive(Debug, Serialize)]
pub struct LodLevel {
    pub file: String,
    /// Visual triangles including instances, excluding physics.
    pub triangles: usize,
    pub begin: f32,
    /// Zero means no far cutoff, matching Godot.
    pub end: f32,
}

#[derive(Debug, Serialize)]
pub struct LodReport {
    #[serde(flatten)]
    pub prop: PropReport,
    pub collision: Collision,
    pub levels: Vec<LodLevel>,
}

/// Export up to three distinct visual levels. Distances are in world units from
/// the prop centre. The default switch points scale with the largest dimension.
pub fn export_godot_lods(
    source: &Scene,
    output_dir: &Path,
    root: Option<ObjectId>,
    collision: Collision,
    distances: Option<[f32; 2]>,
    budgets: &ResourceBudgets,
) -> BleshyResult<LodReport> {
    validate_safe_path(output_dir)?;
    if output_dir.file_name().is_none() || output_dir.symlink_metadata().is_ok() {
        return Err(BleshyError::new(
            ErrorCode::AlreadyExists,
            "Choose a new folder for the Godot LOD bundle",
        ));
    }
    let (mut scene, boxes, prop) = prepare_prop(source, root, collision, budgets)?;
    let extent = Vec3::from(prop.size).max_element();
    let [near, far] = distances.unwrap_or([extent * 6., extent * 16.]);
    if !(near > 0. && far > near && far.is_finite()) {
        return Err(BleshyError::invalid_param(
            "distances",
            "Use two positive, increasing, finite distances",
        ));
    }
    let mut report = LodReport {
        prop,
        collision,
        levels: Vec::new(),
    };
    scene.update_world_transforms();
    // Keep the evaluated originals alive. Each reduction starts from the same
    // geometry, including modifiers. No level becomes an editor object.
    let mut originals = Vec::new();
    for node in scene.objects.values_mut().filter(|o| o.visible) {
        let mesh = node
            .evaluated_mesh
            .clone()
            .ok_or_else(|| BleshyError::not_found("visual mesh", node.id))?;
        // Reject overlapping or partial index ranges before passing them to QEM.
        let mut next = 0;
        for sub in &mesh.submeshes {
            if sub.index_offset as usize != next || sub.index_count == 0 {
                return Err(BleshyError::invalid_param(
                    "mesh",
                    "LOD export needs contiguous, nonempty submeshes",
                ));
            }
            next += sub.index_count as usize;
        }
        if !mesh.submeshes.is_empty() && next != mesh.indices.len() {
            return Err(BleshyError::invalid_param(
                "mesh",
                "Incomplete submesh coverage",
            ));
        }
        // Stable paths for packed-scene overrides. Never insert user labels into TSCN.
        node.name = format!("Visual{:04}", originals.len());
        originals.push((node.id, mesh));
    }
    let parent = output_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".bleshy-lod-")
        .tempdir_in(parent)?;
    for (divisor, start) in [(1, 0.), (2, near), (4, far)] {
        let mut cache = HashMap::new();
        let mut triangles = 0;
        let mut vertices = 0;
        for (id, original) in &originals {
            let node = scene.objects.get_mut(id).unwrap();
            let mesh = cache
                .entry(Arc::as_ptr(original))
                .or_insert_with(|| reduce(original, divisor));
            let copies = node.instances.len().max(1);
            triangles += mesh.triangle_count() * copies;
            vertices += mesh.vertex_count() * copies;
            budgets.check_triangles(triangles + report.prop.collision_triangles)?;
            budgets.check_vertices(vertices + boxes.len() * 8)?;
            node.evaluated_mesh = Some(mesh.clone());
        }
        if let Some(previous) = report.levels.last_mut() {
            if triangles >= previous.triangles {
                continue;
            }
            previous.end = start;
        }
        let file = format!("lod{}.glb", report.levels.len());
        export_glb(&mut scene, &stage.path().join(&file))?;
        report.levels.push(LodLevel {
            file,
            triangles,
            begin: start,
            end: 0.,
        });
    }
    let mut wrapper = Vec::new();
    write_scene(&mut wrapper, &scene, &boxes, &report)?;
    fs::write(stage.path().join("prop.tscn"), wrapper)?;
    fs::write(
        stage.path().join("manifest.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    // Stage beside the destination so a failed export never publishes half a prop.
    fs::rename(stage.path(), output_dir)?;
    let _ = stage.keep();
    Ok(report)
}

fn reduce(original: &Arc<RenderMesh>, divisor: usize) -> Arc<RenderMesh> {
    let count = original.triangle_count();
    if divisor == 1 || count <= 16 {
        return original.clone();
    }
    let (mesh, _) = decimate_qem(
        original,
        DecimateOptions {
            target_triangles: (count / divisor).max(16),
            ..Default::default()
        },
    );
    // Retain a small part rather than lose a material region or collapse its silhouette.
    if mesh.triangle_count() < 4 || mesh.triangle_count() >= count {
        return original.clone();
    }
    let regions: std::collections::BTreeSet<_> = mesh
        .submeshes
        .iter()
        .map(|s| (s.material_slot, &s.region))
        .collect();
    if original
        .submeshes
        .iter()
        .any(|s| !regions.contains(&(s.material_slot, &s.region)))
    {
        return original.clone();
    }
    let before = original.aabb();
    let after = mesh.aabb();
    let tolerance = before.size() * 0.08 + Vec3::splat(1e-6);
    if !((after.min - before.min).abs().cmple(tolerance).all()
        && (after.max - before.max).abs().cmple(tolerance).all())
    {
        return original.clone();
    }
    Arc::new(mesh)
}

fn write_scene(
    out: &mut impl Write,
    scene: &Scene,
    boxes: &[Aabb],
    report: &LodReport,
) -> BleshyResult<()> {
    writeln!(out, "[gd_scene format=3]")?;
    for (i, level) in report.levels.iter().enumerate() {
        writeln!(
            out,
            r#"[ext_resource type="PackedScene" path="{}" id="lod{i}"]"#,
            level.file
        )?;
    }
    for (i, b) in boxes.iter().enumerate() {
        let [x, y, z] = b.size().to_array();
        writeln!(out, r#"[sub_resource type="BoxShape3D" id="box{i}"]"#)?;
        writeln!(out, "size = Vector3({x}, {y}, {z})")?;
    }
    writeln!(out, r#"[node name="Prop" type="Node3D"]"#)?;
    writeln!(
        out,
        r#"[node name="Collision" type="StaticBody3D" parent="."]"#
    )?;
    for (i, b) in boxes.iter().enumerate() {
        let [x, y, z] = (b.center() - Vec3::from(report.prop.pivot)).to_array();
        writeln!(
            out,
            r#"[node name="Shape{i}" type="CollisionShape3D" parent="Collision"]"#
        )?;
        writeln!(out, "position = Vector3({x}, {y}, {z})")?;
        writeln!(out, r#"shape = SubResource("box{i}")"#)?;
    }
    // Godot tests each instance's AABB centre. Give every mesh the same prop
    // centre in its own local coordinates so a long assembly switches together.
    let half = Vec3::from(report.prop.size) * 0.5;
    let center = Vec3::Y * half.y;
    for (i, level) in report.levels.iter().enumerate() {
        writeln!(
            out,
            r#"[node name="LOD{i}" parent="." instance=ExtResource("lod{i}")]"#
        )?;
        let mut index = 0;
        for node in scene.objects.values().filter(|o| o.visible) {
            for k in 0..node.instances.len().max(1) {
                let (name, world) = match node.instances.get(k) {
                    Some(t) => (
                        format!("{}_inst_{k}", node.name),
                        node.world_matrix * t.to_matrix(),
                    ),
                    None => (node.name.clone(), node.world_matrix),
                };
                let inverse = world.inverse();
                let local = inverse.transform_point3(center);
                let radius = inverse.x_axis.truncate().abs() * half.x
                    + inverse.y_axis.truncate().abs() * half.y
                    + inverse.z_axis.truncate().abs() * half.z;
                let min = local - radius;
                let size = radius * 2.;
                if !min.is_finite() || !size.is_finite() {
                    return Err(BleshyError::invalid_param(
                        "transform",
                        "LOD export needs invertible transforms",
                    ));
                }
                writeln!(
                    out,
                    r#"[node name="{name}" parent="LOD{i}" index="{index}"]"#
                )?;
                writeln!(
                    out,
                    "custom_aabb = AABB({}, {}, {}, {}, {}, {})",
                    min.x, min.y, min.z, size.x, size.y, size.z
                )?;
                writeln!(out, "visibility_range_begin = {}", level.begin)?;
                writeln!(out, "visibility_range_end = {}", level.end)?;
                index += 1;
            }
        }
    }
    for i in 0..report.levels.len() {
        writeln!(out, r#"[editable path="LOD{i}"]"#)?;
    }
    Ok(())
}
