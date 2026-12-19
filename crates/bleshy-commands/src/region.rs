use super::*;
use bleshy_mesh::EditFace;

// Moving or detaching a group also changes its descendants' world transforms.
pub(super) fn check_descendants(scene: &Scene, id: ObjectId) -> BleshyResult<()> {
    let mut pending = vec![id];
    let mut remaining = scene.objects.len();
    while let Some(k) = pending.pop() {
        let Some(node) = scene.objects.get(&k) else {
            return Err(BleshyError::invalid_param("object_id", "Missing child"));
        };
        if remaining == 0 || node.metadata.contains_key("locked") {
            return Err(BleshyError::invalid_param(
                "object_id",
                "Group contains a locked part or invalid hierarchy",
            ));
        }
        remaining -= 1;
        pending.extend(node.children.iter().copied());
    }
    Ok(())
}

pub(super) fn edit(
    scene: &mut Scene,
    id: ObjectId,
    action: &str,
    face: usize,
    amount: f32,
    vertices: &[u32],
    b: &ResourceBudgets,
) -> BleshyResult<serde_json::Value> {
    let bad =
        || BleshyError::invalid_param("region", "Check selection, amount, lock and modifier stack");
    let obj = scene.objects.get(&id).ok_or_else(bad)?.clone();
    if matches!(action, "lock" | "unlock") {
        let meta = &mut scene.objects.get_mut(&id).unwrap().metadata;
        if action == "lock" {
            meta.insert("locked".into(), "true".into());
        } else {
            meta.remove("locked");
        }
        return Ok(json!({"locked":action=="lock"}));
    }
    if !amount.is_finite() {
        return Err(bad());
    }
    if action == "duplicate" {
        let mut t = obj.local_transform;
        t.translation.x += amount;
        let new = scene.create_object(format!("{} copy", obj.name), obj.mesh, t, obj.parent, b)?;
        let copy = scene.objects.get_mut(&new).unwrap();
        copy.material_overrides = obj.material_overrides;
        copy.modifiers = obj.modifiers;
        return Ok(json!({"object_id":new}));
    }
    if !obj.modifiers.is_empty() {
        return Err(bad());
    }
    let mid = obj.mesh.ok_or_else(bad)?;
    let src = &scene.meshes[&mid];
    let mut m = src
        .editable
        .as_deref()
        .cloned()
        .unwrap_or_else(|| EditableMesh::from_render_mesh(&src.render));
    if vertices.iter().any(|i| *i as usize >= m.vertices.len()) {
        return Err(bad());
    }
    match action {
        "extrude" | "inset" => {
            let f = m.faces.get(face).ok_or_else(bad)?.clone();
            if amount <= 0. || (action == "inset" && amount >= 1.) {
                return Err(bad());
            }
            let n = m.face_normal(face);
            let center = m.face_centroid(face);
            let mut cap = vec![];
            for i in &f.vertices {
                let mut v = m.vertices[*i as usize].clone();
                v.position = if action == "inset" {
                    v.position.lerp(center, amount)
                } else {
                    v.position + n * amount
                };
                cap.push(m.add_vertex(v));
            }
            for i in 0..cap.len() {
                let j = (i + 1) % cap.len();
                let mut side = EditFace::new(vec![f.vertices[i], f.vertices[j], cap[j], cap[i]]);
                side.material_slot = f.material_slot;
                side.region = f.region.clone();
                m.add_face(side);
            }
            m.faces[face].vertices = cap;
        }
        "move_x" | "move_y" | "move_z" if !vertices.is_empty() => {
            let axis = match action {
                "move_x" => 0,
                "move_y" => 1,
                _ => 2,
            };
            for &i in vertices {
                m.vertices[i as usize].position[axis] += amount;
            }
        }
        "merge" if vertices.len() == 2 && vertices[0] != vertices[1] => {
            let [a, c] = [vertices[0], vertices[1]];
            if !m
                .faces
                .iter()
                .any(|f| f.vertices.contains(&a) && f.vertices.contains(&c))
            {
                return Err(bad());
            }
            m.vertices[a as usize].position =
                (m.vertices[a as usize].position + m.vertices[c as usize].position) * 0.5;
            for f in &mut m.faces {
                for v in &mut f.vertices {
                    if *v == c {
                        *v = a;
                    }
                    if *v > c {
                        *v -= 1;
                    }
                }
                f.vertices.dedup();
                if f.vertices.first() == f.vertices.last() {
                    f.vertices.pop();
                }
            }
            m.vertices.remove(c as usize);
            m.faces.retain(|f| f.vertices.len() >= 3);
        }
        "supports" => return supports(scene, id, &m, b),
        "normals" => {}
        _ => return Err(bad()),
    }
    bleshy_geometry::sculpt::recompute_normals(&mut m);
    let asset = MeshAsset::from_editable(obj.name, m);
    let count = asset.render.triangle_count();
    b.check_triangles(count)?;
    let check = bleshy_geometry::validate_mesh(&asset.render, false);
    if count == 0 || !check.valid || check.stats.non_manifold_edges > 0 {
        return Err(bad());
    }
    let new = scene.add_mesh(asset);
    scene.objects.get_mut(&id).unwrap().mesh = Some(new);
    if !scene.objects.values().any(|o| o.mesh == Some(mid)) {
        scene.meshes.remove(&mid);
    }
    Ok(json!({"triangles":count}))
}

// Fit a four-contact footprint to a broad elevated section of an upright object.
// Infer missing contacts only when the user explicitly requests this support prior.
fn supports(
    scene: &mut Scene,
    id: ObjectId,
    m: &EditableMesh,
    b: &ResourceBudgets,
) -> BleshyResult<serde_json::Value> {
    let bad = || {
        BleshyError::invalid_param(
            "supports",
            "Expected upright, elevated geometry with a broad deck and missing ground contacts",
        )
    };
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    for v in &m.vertices {
        lo = lo.min(v.position);
        hi = hi.max(v.position);
    }
    let span = hi - lo;
    if span.min_element() < 1e-5 {
        return Err(bad());
    }
    let mut bins = [0usize; 32];
    for v in &m.vertices {
        bins[(((v.position.y - lo.y) / span.y * 32.) as usize).min(31)] += 1;
    }
    let k = (7..29).max_by_key(|i| bins[*i]).unwrap();
    let h = span.y * (k as f32 + 0.5) / 32.;
    let mut missing = vec![];
    for x in [0.16, 0.84] {
        for z in [0.16, 0.84] {
            let center = lo + span * Vec3::new(x, 0., z);
            let near =
                |p: Vec3| ((p.x - center.x) / span.x).hypot((p.z - center.z) / span.z) < 0.16;
            let contact = m
                .vertices
                .iter()
                .any(|v| near(v.position) && v.position.y < lo.y + 0.09 * span.y);
            let top = m
                .vertices
                .iter()
                .filter(|v| near(v.position) && (v.position.y - lo.y - h).abs() < span.y * 0.15)
                .map(|v| v.position.y)
                .fold(f32::INFINITY, f32::min);
            if !contact && top.is_finite() {
                missing.push((center, top - lo.y + span.y * 0.03));
            }
        }
    }
    if missing.is_empty() {
        return Err(bad());
    }
    let mut ids = vec![];
    for (p, height) in missing {
        let mesh = bleshy_geometry::generate_primitive(
            &PrimitiveSpec::Cylinder {
                height,
                radius: span.x.min(span.z) * 0.045,
                segments: 16,
                capped: true,
            },
            &Default::default(),
            b,
        )?;
        let mid = scene.add_mesh(MeshAsset::from_editable("Support", mesh));
        let child = scene.create_object(
            format!("Support {}", ids.len() + 1),
            Some(mid),
            Transform {
                translation: p + Vec3::Y * (height * 0.5),
                ..Default::default()
            },
            Some(id),
            b,
        )?;
        ids.push(child);
    }
    Ok(json!({"inferred":ids,"prior":"four corner contacts"}))
}
