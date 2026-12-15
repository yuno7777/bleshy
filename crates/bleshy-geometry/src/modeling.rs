//! Core editable modeling operations on `EditableMesh`: translations, welding, edge/face
//! splitting, face deletion, edge collapse, face/region extrusion, inset, bevel/chamfer,
//! edge-loop bridge, mirror, linear/radial array, join, separation, normal ops, symmetry.

use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use bleshy_math::{Quat, Transform, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// Axis selector for mirror, symmetry, array, and deformation operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    #[must_use]
    pub const fn unit_vec(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// Apply an affine transform to all vertices of `mesh`.
pub fn transform_mesh(mesh: &mut EditableMesh, tf: &Transform) -> BleshyResult<()> {
    tf.validate()?;
    for v in &mut mesh.vertices {
        v.position = tf.transform_point(v.position);
        if let Some(n) = v.normal {
            v.normal = Some(tf.transform_normal(n));
        }
    }
    mesh.revision = mesh.revision.next();
    Ok(())
}

/// Translate selected vertex indices by `delta`.
pub fn translate_vertices(
    mesh: &mut EditableMesh,
    indices: &[u32],
    delta: Vec3,
) -> BleshyResult<()> {
    if !delta.is_finite() {
        return Err(BleshyError::invalid_param(
            "delta",
            "translation delta must be finite",
        ));
    }
    for &vi in indices {
        let v = mesh.vertices.get_mut(vi as usize).ok_or_else(|| {
            BleshyError::invalid_param("indices", format!("vertex index {vi} out of bounds"))
        })?;
        v.position += delta;
    }
    mesh.revision = mesh.revision.next();
    Ok(())
}

/// Translate the two vertices of an edge `(a, b)` by `delta`.
pub fn translate_edge(mesh: &mut EditableMesh, a: u32, b: u32, delta: Vec3) -> BleshyResult<()> {
    translate_vertices(mesh, &[a, b], delta)
}

/// Translate all unique vertices belonging to `face_indices` by `delta`.
pub fn translate_faces(
    mesh: &mut EditableMesh,
    face_indices: &[usize],
    delta: Vec3,
) -> BleshyResult<()> {
    let mut verts = HashSet::new();
    for &fi in face_indices {
        let f = mesh.faces.get(fi).ok_or_else(|| {
            BleshyError::invalid_param("face_indices", format!("face index {fi} out of bounds"))
        })?;
        for &v in &f.vertices {
            verts.insert(v);
        }
    }
    let list: Vec<u32> = verts.into_iter().collect();
    translate_vertices(mesh, &list, delta)
}

/// Weld/merge vertices within `threshold` distance using spatial hashing; returns count removed.
pub fn weld_vertices(mesh: &mut EditableMesh, threshold: f32) -> BleshyResult<usize> {
    if !threshold.is_finite() || threshold < 0.0 {
        return Err(BleshyError::invalid_param(
            "threshold",
            "weld threshold must be >= 0",
        ));
    }
    let eps = threshold.max(1e-6);
    let inv = 1.0 / eps;
    let old_n = mesh.vertices.len();
    let mut grid: HashMap<[i64; 3], u32> = HashMap::with_capacity(old_n);
    let mut new_verts: Vec<EditVertex> = Vec::with_capacity(old_n);
    let mut remap = vec![0u32; old_n];

    for (i, v) in mesh.vertices.iter().enumerate() {
        let key = [
            (v.position.x * inv).round() as i64,
            (v.position.y * inv).round() as i64,
            (v.position.z * inv).round() as i64,
        ];
        if let Some(&id) = grid.get(&key) {
            remap[i] = id;
        } else {
            let id = new_verts.len() as u32;
            grid.insert(key, id);
            remap[i] = id;
            new_verts.push(v.clone());
        }
    }

    for face in &mut mesh.faces {
        for vi in &mut face.vertices {
            *vi = remap[*vi as usize];
        }
        // Remove consecutive duplicates after welding.
        face.vertices.dedup();
        if face.vertices.len() > 1 && face.vertices.first() == face.vertices.last() {
            face.vertices.pop();
        }
    }
    mesh.faces.retain(|f| f.vertices.len() >= 3);
    mesh.vertices = new_verts;
    mesh.revision = mesh.revision.next();
    Ok(old_n.saturating_sub(mesh.vertices.len()))
}

/// Split edge `(a, b)` by inserting a midpoint vertex on every incident face. Returns new vertex index.
pub fn split_edge(mesh: &mut EditableMesh, a: u32, b: u32, factor: f32) -> BleshyResult<u32> {
    let va = mesh
        .vertices
        .get(a as usize)
        .ok_or_else(|| BleshyError::invalid_param("a", "vertex out of bounds"))?
        .clone();
    let vb = mesh
        .vertices
        .get(b as usize)
        .ok_or_else(|| BleshyError::invalid_param("b", "vertex out of bounds"))?
        .clone();
    let t = factor.clamp(0.01, 0.99);
    let mid = EditVertex {
        position: va.position.lerp(vb.position, t),
        normal: va
            .normal
            .zip(vb.normal)
            .map(|(na, nb)| normalize_safe(na.lerp(nb, t), Vec3::Y)),
        uv: va.uv.lerp(vb.uv, t),
        color: [
            va.color[0] + (vb.color[0] - va.color[0]) * t,
            va.color[1] + (vb.color[1] - va.color[1]) * t,
            va.color[2] + (vb.color[2] - va.color[2]) * t,
            va.color[3] + (vb.color[3] - va.color[3]) * t,
        ],
    };
    let mid_idx = mesh.add_vertex(mid);
    let mut touched = 0usize;
    for face in &mut mesh.faces {
        let mut next = Vec::with_capacity(face.vertices.len() + 1);
        let k = face.vertices.len();
        for i in 0..k {
            let u = face.vertices[i];
            let v = face.vertices[(i + 1) % k];
            next.push(u);
            if (u == a && v == b) || (u == b && v == a) {
                next.push(mid_idx);
                touched += 1;
            }
        }
        face.vertices = next;
    }
    if touched == 0 {
        return Err(BleshyError::new(
            ErrorCode::NotFound,
            format!("edge ({a}, {b}) not found in mesh"),
        ));
    }
    mesh.revision = mesh.revision.next();
    Ok(mid_idx)
}

/// Split a polygon face into a fan around its centroid (poke/subdivide face).
pub fn split_face(mesh: &mut EditableMesh, face_idx: usize) -> BleshyResult<u32> {
    if face_idx >= mesh.faces.len() {
        return Err(BleshyError::invalid_param(
            "face_idx",
            "face index out of bounds",
        ));
    }
    let face = mesh.faces.remove(face_idx);
    let k = face.vertices.len();
    if k < 3 {
        return Err(BleshyError::new(
            ErrorCode::DegenerateInput,
            "face has < 3 vertices",
        ));
    }
    let mut pos = Vec3::ZERO;
    let mut uv = bleshy_math::Vec2::ZERO;
    for &vi in &face.vertices {
        pos += mesh.vertices[vi as usize].position;
        uv += mesh.vertices[vi as usize].uv;
    }
    let center = mesh.add_vertex(EditVertex::new(pos / k as f32).with_uv(uv / k as f32));
    for i in 0..k {
        let a = face.vertices[i];
        let b = face.vertices[(i + 1) % k];
        mesh.faces.push(EditFace {
            vertices: vec![a, b, center],
            material_slot: face.material_slot,
            region: face.region.clone(),
            smooth_group: face.smooth_group,
        });
    }
    mesh.revision = mesh.revision.next();
    Ok(center)
}

/// Delete faces at `face_indices`.
pub fn delete_faces(mesh: &mut EditableMesh, face_indices: &[usize]) -> BleshyResult<usize> {
    let set: HashSet<usize> = face_indices.iter().copied().collect();
    let old = mesh.faces.len();
    let mut idx = 0usize;
    mesh.faces.retain(|_| {
        let keep = !set.contains(&idx);
        idx += 1;
        keep
    });
    mesh.revision = mesh.revision.next();
    Ok(old.saturating_sub(mesh.faces.len()))
}

/// Collapse edge `(a, b)` merging vertex `b` into `a` at their midpoint and pruning degenerate faces.
pub fn collapse_edge(mesh: &mut EditableMesh, a: u32, b: u32) -> BleshyResult<()> {
    if a == b || (a as usize) >= mesh.vertices.len() || (b as usize) >= mesh.vertices.len() {
        return Err(BleshyError::invalid_param(
            "edge",
            "invalid edge vertex indices",
        ));
    }
    let mid_pos = (mesh.vertices[a as usize].position + mesh.vertices[b as usize].position) * 0.5;
    let mid_uv = (mesh.vertices[a as usize].uv + mesh.vertices[b as usize].uv) * 0.5;
    mesh.vertices[a as usize].position = mid_pos;
    mesh.vertices[a as usize].uv = mid_uv;
    for face in &mut mesh.faces {
        for v in &mut face.vertices {
            if *v == b {
                *v = a;
            }
        }
        face.vertices.dedup();
        if face.vertices.len() > 1 && face.vertices.first() == face.vertices.last() {
            face.vertices.pop();
        }
    }
    mesh.faces.retain(|f| f.vertices.len() >= 3);
    mesh.revision = mesh.revision.next();
    Ok(())
}

/// Extrude a set of faces (single face or connected region) outward by `distance` along average normal.
pub fn extrude_faces(
    mesh: &mut EditableMesh,
    face_indices: &[usize],
    distance: f32,
) -> BleshyResult<()> {
    if face_indices.is_empty() {
        return Err(BleshyError::invalid_param(
            "face_indices",
            "no faces selected for extrusion",
        ));
    }
    if !distance.is_finite() {
        return Err(BleshyError::invalid_param(
            "distance",
            "extrude distance must be finite",
        ));
    }
    let selected: HashSet<usize> = face_indices.iter().copied().collect();
    let mut avg_n = Vec3::ZERO;
    for &fi in &selected {
        if fi >= mesh.faces.len() {
            return Err(BleshyError::invalid_param(
                "face_indices",
                format!("face {fi} out of bounds"),
            ));
        }
        avg_n += mesh.face_normal(fi);
    }
    let dir = normalize_safe(avg_n, Vec3::Y) * distance;

    // Count directed boundary edges of the selected region.
    let mut directed: HashMap<(u32, u32), usize> = HashMap::new();
    let mut old_to_new: HashMap<u32, u32> = HashMap::new();
    for &fi in &selected {
        let verts = mesh.faces[fi].vertices.clone();
        for i in 0..verts.len() {
            let u = verts[i];
            let v = verts[(i + 1) % verts.len()];
            *directed.entry((u, v)).or_insert(0) += 1;
            old_to_new.entry(u).or_insert_with(|| {
                let mut nv = mesh.vertices[u as usize].clone();
                nv.position += dir;
                mesh.add_vertex(nv)
            });
        }
    }

    // Remap selected faces onto the extruded vertices.
    let mut template_mat = 0;
    let mut template_region = "default".to_string();
    for &fi in &selected {
        template_mat = mesh.faces[fi].material_slot;
        template_region = mesh.faces[fi].region.clone();
        for v in &mut mesh.faces[fi].vertices {
            *v = old_to_new[v];
        }
    }

    // Create side-wall quads along region boundary edges (where twin is not inside selected region).
    for &(u, v) in directed.keys() {
        if !directed.contains_key(&(v, u)) {
            let nu = old_to_new[&u];
            let nv = old_to_new[&v];
            mesh.faces.push(EditFace {
                vertices: vec![u, v, nv, nu],
                material_slot: template_mat,
                region: template_region.clone(),
                smooth_group: 0,
            });
        }
    }
    mesh.revision = mesh.revision.next();
    Ok(())
}

/// Inset selected faces inward by `thickness` (`0 < thickness < 1` fraction toward centroid)
/// with optional `depth` offset along each face normal.
pub fn inset_faces(
    mesh: &mut EditableMesh,
    face_indices: &[usize],
    thickness: f32,
    depth: f32,
) -> BleshyResult<()> {
    let t = thickness.clamp(0.01, 0.95);
    let mut new_faces = Vec::new();
    for &fi in face_indices {
        if fi >= mesh.faces.len() {
            return Err(BleshyError::invalid_param(
                "face_indices",
                format!("face {fi} out of bounds"),
            ));
        }
        let centroid = mesh.face_centroid(fi);
        let normal = mesh.face_normal(fi);
        let old_verts = mesh.faces[fi].vertices.clone();
        let mat = mesh.faces[fi].material_slot;
        let reg = mesh.faces[fi].region.clone();
        let sg = mesh.faces[fi].smooth_group;
        let mut inner = Vec::with_capacity(old_verts.len());
        for &vi in &old_verts {
            let orig = &mesh.vertices[vi as usize];
            let p = orig.position.lerp(centroid, t) + normal * depth;
            inner.push(mesh.add_vertex(EditVertex::new(p).with_uv(orig.uv).with_color(orig.color)));
        }
        let k = old_verts.len();
        for i in 0..k {
            let ni = (i + 1) % k;
            new_faces.push(EditFace {
                vertices: vec![old_verts[i], old_verts[ni], inner[ni], inner[i]],
                material_slot: mat,
                region: reg.clone(),
                smooth_group: 0,
            });
        }
        mesh.faces[fi].vertices = inner;
        mesh.faces[fi].smooth_group = sg;
    }
    mesh.faces.extend(new_faces);
    mesh.revision = mesh.revision.next();
    Ok(())
}

/// Chamfer (`segments == 1`) or rounded bevel (`segments > 1`) all sharp edges of `mesh`
/// by offsetting face polygons inward and bridging edge bevel strips and corner polygons.
pub fn bevel_mesh(
    mesh: &EditableMesh,
    width: f32,
    segments: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if !width.is_finite() || width <= 0.0 {
        return Err(BleshyError::invalid_param(
            "width",
            "bevel width must be > 0",
        ));
    }
    let segs = segments.clamp(1, 8);
    budgets.check_triangles(mesh.faces.len().saturating_mul(16))?;

    let topo = mesh.build_topology();
    let mut out = EditableMesh {
        material_slots: mesh.material_slots.clone(),
        revision: mesh.revision.next(),
        ..EditableMesh::empty()
    };

    // Map (face_idx, corner_pos_in_face) -> inset corner vertex index.
    let mut corner_map: HashMap<(usize, u32), u32> = HashMap::new();
    let mut face_vert_lists: Vec<Vec<u32>> = Vec::with_capacity(mesh.faces.len());

    for (fi, face) in mesh.faces.iter().enumerate() {
        let k = face.vertices.len();
        if k < 3 {
            continue;
        }
        let centroid = mesh.face_centroid(fi);
        let mut ring = Vec::with_capacity(k);
        for i in 0..k {
            let vi = face.vertices[i];
            let prev = mesh.vertices[face.vertices[(i + k - 1) % k] as usize].position;
            let cur = mesh.vertices[vi as usize].position;
            let next = mesh.vertices[face.vertices[(i + 1) % k] as usize].position;
            let e1 = normalize_safe(prev - cur, Vec3::ZERO);
            let e2 = normalize_safe(next - cur, Vec3::ZERO);
            let max_step = ((prev - cur).length().min((next - cur).length()) * 0.4).max(1e-5);
            let w = width.min(max_step);
            let mut p = cur + (e1 + e2) * w;
            // Clamp softly toward face centroid to prevent self-crossing on narrow polygons.
            let to_c = centroid - cur;
            if (p - cur).length() > to_c.length() * 0.85 {
                p = cur.lerp(centroid, 0.35);
            }
            let orig = &mesh.vertices[vi as usize];
            let id = out.add_vertex(EditVertex::new(p).with_uv(orig.uv).with_color(orig.color));
            corner_map.insert((fi, vi), id);
            ring.push(id);
        }
        out.add_face(EditFace {
            vertices: ring.clone(),
            material_slot: face.material_slot,
            region: face.region.clone(),
            smooth_group: face.smooth_group,
        });
        face_vert_lists.push(ring);
    }

    // Bridge each shared manifold edge between its two inset face edges.
    for (&(a, b), faces) in &topo.edge_faces {
        if faces.len() != 2 {
            continue;
        }
        let f0 = faces[0] as usize;
        let f1 = faces[1] as usize;
        // Determine direction of (a, b) on f0 so the bevel quad keeps outward CCW winding.
        let fv0 = &mesh.faces[f0].vertices;
        let forward_on_f0 = fv0
            .iter()
            .enumerate()
            .any(|(i, &u)| u == a && fv0[(i + 1) % fv0.len()] == b);
        let (u, v) = if forward_on_f0 { (a, b) } else { (b, a) };
        if let (Some(&f0u), Some(&f0v), Some(&f1u), Some(&f1v)) = (
            corner_map.get(&(f0, u)),
            corner_map.get(&(f0, v)),
            corner_map.get(&(f1, u)),
            corner_map.get(&(f1, v)),
        ) {
            if segs == 1 {
                out.add_face(EditFace {
                    vertices: vec![f0v, f0u, f1u, f1v],
                    material_slot: mesh.faces[f0].material_slot,
                    region: mesh.faces[f0].region.clone(),
                    smooth_group: 1,
                });
            } else {
                // Multi-segment rounded arc between f0 edge and f1 edge using original edge midpoint as Bezier guide.
                let pu = mesh.vertices[u as usize].position;
                let pv = mesh.vertices[v as usize].position;
                let mut prev_u = f0u;
                let mut prev_v = f0v;
                for s in 1..=segs {
                    let t = s as f32 / segs as f32;
                    let (cur_u, cur_v) = if s == segs {
                        (f1u, f1v)
                    } else {
                        let q_u = (out.vertices[f0u as usize].position * (1.0 - t).powi(2))
                            + pu * (2.0 * (1.0 - t) * t)
                            + (out.vertices[f1u as usize].position * t * t);
                        let q_v = (out.vertices[f0v as usize].position * (1.0 - t).powi(2))
                            + pv * (2.0 * (1.0 - t) * t)
                            + (out.vertices[f1v as usize].position * t * t);
                        (
                            out.add_vertex(EditVertex::new(q_u)),
                            out.add_vertex(EditVertex::new(q_v)),
                        )
                    };
                    out.add_face(EditFace {
                        vertices: vec![prev_v, prev_u, cur_u, cur_v],
                        material_slot: mesh.faces[f0].material_slot,
                        region: mesh.faces[f0].region.clone(),
                        smooth_group: 1,
                    });
                    prev_u = cur_u;
                    prev_v = cur_v;
                }
            }
        }
    }

    // Cap each original vertex corner by ordering its incident corner vertices cyclically around the vertex normal.
    for (vi, inc_faces) in topo.vertex_faces.iter().enumerate() {
        if inc_faces.len() < 3 {
            continue;
        }
        let origin = mesh.vertices[vi].position;
        let mut avg_n = Vec3::ZERO;
        let mut pts = Vec::new();
        for &fi in inc_faces {
            avg_n += mesh.face_normal(fi as usize);
            if let Some(&cid) = corner_map.get(&(fi as usize, vi as u32)) {
                pts.push(cid);
            }
        }
        if pts.len() < 3 {
            continue;
        }
        let n = normalize_safe(avg_n, Vec3::Y);
        let (ax, ay) = bleshy_math::orthonormal_basis(n);
        pts.sort_by(|&c1, &c2| {
            let d1 = out.vertices[c1 as usize].position - origin;
            let d2 = out.vertices[c2 as usize].position - origin;
            let a1 = d1.dot(ay).atan2(d1.dot(ax));
            let a2 = d2.dot(ay).atan2(d2.dot(ax));
            a1.total_cmp(&a2)
        });
        out.add_face(EditFace {
            vertices: pts,
            material_slot: mesh.faces[inc_faces[0] as usize].material_slot,
            region: mesh.faces[inc_faces[0] as usize].region.clone(),
            smooth_group: 1,
        });
    }

    Ok(out)
}

/// Bridge two equal-length vertex loops with quads.
pub fn bridge_edge_loops(
    mesh: &mut EditableMesh,
    loop_a: &[u32],
    loop_b: &[u32],
    closed: bool,
) -> BleshyResult<()> {
    if loop_a.len() < 2 || loop_a.len() != loop_b.len() {
        return Err(BleshyError::invalid_param(
            "loops",
            "bridge requires two loops of equal length >= 2",
        ));
    }
    let n = loop_a.len();
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let j = (i + 1) % n;
        mesh.add_face(EditFace::new(vec![
            loop_a[i], loop_a[j], loop_b[j], loop_b[i],
        ]));
    }
    mesh.revision = mesh.revision.next();
    Ok(())
}

/// Mirror `mesh` across the given axis plane (optionally merging with original and welding seam).
pub fn mirror_mesh(
    mesh: &EditableMesh,
    axis: Axis,
    merge_original: bool,
    weld_seam: bool,
) -> BleshyResult<EditableMesh> {
    let mut mirrored = mesh.clone();
    let idx = axis.index();
    for v in &mut mirrored.vertices {
        v.position[idx] = -v.position[idx];
        if let Some(ref mut n) = v.normal {
            n[idx] = -n[idx];
        }
    }
    // Reverse winding because reflection has determinant -1.
    for f in &mut mirrored.faces {
        f.vertices.reverse();
    }
    if !merge_original {
        return Ok(mirrored);
    }
    let mut combined = join_meshes(&[mesh, &mirrored]);
    if weld_seam {
        weld_vertices(&mut combined, 1e-4)?;
    }
    Ok(combined)
}

/// Duplicate `mesh` along a linear offset `count` times, preserving shared material slots.
pub fn linear_array(
    mesh: &EditableMesh,
    count: u32,
    offset: Vec3,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let n = count.max(1) as usize;
    budgets.check_vertices(mesh.vertices.len().saturating_mul(n))?;
    budgets.check_triangles(mesh.faces.len().saturating_mul(n).saturating_mul(2))?;
    let mut out = EditableMesh {
        material_slots: mesh.material_slots.clone(),
        ..EditableMesh::empty()
    };
    for i in 0..n {
        let shift = offset * i as f32;
        let v_off = out.vertices.len() as u32;
        for v in &mesh.vertices {
            let mut vc = v.clone();
            vc.position += shift;
            out.vertices.push(vc);
        }
        for f in &mesh.faces {
            out.faces.push(EditFace {
                vertices: f.vertices.iter().map(|&vi| vi + v_off).collect(),
                material_slot: f.material_slot,
                region: f.region.clone(),
                smooth_group: f.smooth_group,
            });
        }
    }
    Ok(out)
}

/// Duplicate `mesh` radially around `axis` `count` times across `total_angle_deg`, preserving material slots.
pub fn radial_array(
    mesh: &EditableMesh,
    count: u32,
    axis: Axis,
    total_angle_deg: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let n = count.max(1) as usize;
    budgets.check_vertices(mesh.vertices.len().saturating_mul(n))?;
    budgets.check_triangles(mesh.faces.len().saturating_mul(n).saturating_mul(2))?;
    let step = total_angle_deg.to_radians() / n as f32;
    let ax = axis.unit_vec();
    let mut out = EditableMesh {
        material_slots: mesh.material_slots.clone(),
        ..EditableMesh::empty()
    };
    for i in 0..n {
        let q = Quat::from_axis_angle(ax, step * i as f32);
        let v_off = out.vertices.len() as u32;
        for v in &mesh.vertices {
            let mut vc = v.clone();
            vc.position = q * vc.position;
            if let Some(norm) = vc.normal {
                vc.normal = Some(q * norm);
            }
            out.vertices.push(vc);
        }
        for f in &mesh.faces {
            out.faces.push(EditFace {
                vertices: f.vertices.iter().map(|&vi| vi + v_off).collect(),
                material_slot: f.material_slot,
                region: f.region.clone(),
                smooth_group: f.smooth_group,
            });
        }
    }
    Ok(out)
}

/// Join multiple `EditableMesh` instances into one unified mesh preserving regions and material slots.
/// Deduplicates identical material slot assignments (including unassigned `None` -> slot `0`) so
/// joined parts inherit an object's slot-0 material override cleanly.
#[must_use]
pub fn join_meshes(meshes: &[&EditableMesh]) -> EditableMesh {
    let mut out = EditableMesh::empty();
    out.material_slots.clear();
    for m in meshes {
        let v_off = out.vertices.len() as u32;
        let src_slots: Vec<Option<bleshy_core::MaterialId>> = if m.material_slots.is_empty() {
            vec![None]
        } else {
            m.material_slots.clone()
        };
        let mut slot_remap = Vec::with_capacity(src_slots.len());
        for slot_mat in src_slots {
            if let Some(existing) = out.material_slots.iter().position(|s| *s == slot_mat) {
                slot_remap.push(existing as u32);
            } else {
                let idx = out.material_slots.len() as u32;
                out.material_slots.push(slot_mat);
                slot_remap.push(idx);
            }
        }
        out.vertices.extend(m.vertices.iter().cloned());
        for f in &m.faces {
            let mapped_slot = slot_remap
                .get(f.material_slot as usize)
                .copied()
                .unwrap_or(0);
            out.faces.push(EditFace {
                vertices: f.vertices.iter().map(|&v| v + v_off).collect(),
                material_slot: mapped_slot,
                region: f.region.clone(),
                smooth_group: f.smooth_group,
            });
        }
    }
    if out.material_slots.is_empty() {
        out.material_slots.push(None);
    }
    out
}

/// Separate `mesh` into disconnected topological components.
#[must_use]
pub fn separate_components(mesh: &EditableMesh) -> Vec<EditableMesh> {
    let fcount = mesh.faces.len();
    if fcount == 0 {
        return Vec::new();
    }
    let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); mesh.vertices.len()];
    for (fi, f) in mesh.faces.iter().enumerate() {
        for &vi in &f.vertices {
            if (vi as usize) < vert_faces.len() {
                vert_faces[vi as usize].push(fi);
            }
        }
    }
    let mut visited = vec![false; fcount];
    let mut result = Vec::new();
    let mut queue = VecDeque::new();

    for start in 0..fcount {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        queue.push_back(start);
        let mut comp_faces = Vec::new();
        while let Some(fi) = queue.pop_front() {
            comp_faces.push(fi);
            for &vi in &mesh.faces[fi].vertices {
                for &nf in &vert_faces[vi as usize] {
                    if !visited[nf] {
                        visited[nf] = true;
                        queue.push_back(nf);
                    }
                }
            }
        }
        result.push(extract_submesh(mesh, &comp_faces));
    }
    result
}

/// Separate `mesh` by material slot.
#[must_use]
pub fn separate_by_material(mesh: &EditableMesh) -> Vec<EditableMesh> {
    let mut buckets: HashMap<u32, Vec<usize>> = HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        buckets.entry(f.material_slot).or_default().push(fi);
    }
    buckets
        .into_values()
        .map(|faces| extract_submesh(mesh, &faces))
        .collect()
}

fn extract_submesh(mesh: &EditableMesh, face_indices: &[usize]) -> EditableMesh {
    let mut out = EditableMesh {
        material_slots: mesh.material_slots.clone(),
        ..EditableMesh::empty()
    };
    let mut remap: HashMap<u32, u32> = HashMap::new();
    for &fi in face_indices {
        let f = &mesh.faces[fi];
        let verts = f
            .vertices
            .iter()
            .map(|&vi| {
                *remap
                    .entry(vi)
                    .or_insert_with(|| out.add_vertex(mesh.vertices[vi as usize].clone()))
            })
            .collect();
        out.add_face(EditFace {
            vertices: verts,
            material_slot: f.material_slot,
            region: f.region.clone(),
            smooth_group: f.smooth_group,
        });
    }
    out
}

/// Flip winding and stored normals across all faces.
pub fn flip_face_normals(mesh: &mut EditableMesh) {
    for f in &mut mesh.faces {
        f.vertices.reverse();
    }
    for v in &mut mesh.vertices {
        if let Some(ref mut n) = v.normal {
            *n = -*n;
        }
    }
    mesh.revision = mesh.revision.next();
}

/// Recompute area-averaged vertex normals across `mesh`.
pub fn recalculate_normals(mesh: &mut EditableMesh) {
    let mut accum = vec![Vec3::ZERO; mesh.vertices.len()];
    for fi in 0..mesh.faces.len() {
        let n = mesh.face_normal(fi);
        for &vi in &mesh.faces[fi].vertices {
            if (vi as usize) < accum.len() {
                accum[vi as usize] += n;
            }
        }
    }
    for (v, n) in mesh.vertices.iter_mut().zip(accum) {
        v.normal = Some(normalize_safe(n, Vec3::Y));
    }
    mesh.revision = mesh.revision.next();
}

/// Enforce bilateral symmetry by clipping negative side along `axis` and mirroring positive side.
pub fn enforce_symmetry(mesh: &EditableMesh, axis: Axis) -> BleshyResult<EditableMesh> {
    let idx = axis.index();
    let mut pos_faces = Vec::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        let c = mesh.face_centroid(fi);
        if c[idx] >= -1e-4 {
            pos_faces.push(fi);
        }
        let _ = f;
    }
    let mut half = extract_submesh(mesh, &pos_faces);
    for v in &mut half.vertices {
        if v.position[idx] < 1e-4 {
            v.position[idx] = 0.0;
        }
    }
    mirror_mesh(&half, axis, true, true)
}

/// Assign a semantic region label and optional material slot to all faces matching predicate.
pub fn assign_region(
    mesh: &mut EditableMesh,
    region: impl Into<String>,
    material_slot: Option<u32>,
    predicate: impl Fn(usize, &EditableMesh) -> bool,
) {
    let name = region.into();
    let mut matched = Vec::new();
    for fi in 0..mesh.faces.len() {
        if predicate(fi, mesh) {
            matched.push(fi);
        }
    }
    for fi in matched {
        mesh.faces[fi].region = name.clone();
        if let Some(slot) = material_slot {
            mesh.faces[fi].material_slot = slot;
        }
    }
    mesh.revision = mesh.revision.next();
}
