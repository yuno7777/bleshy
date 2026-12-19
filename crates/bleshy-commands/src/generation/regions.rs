use super::*;
use serde_json::{Value, json};
pub(crate) fn summary(
    scene: &Scene,
    parent: Option<ObjectId>,
    query: Option<String>,
    offset: usize,
    limit: usize,
) -> BleshyResult<Value> {
    if parent.is_some_and(|id| !scene.objects.contains_key(&id)) {
        return Err(invalid("unknown region"));
    }
    let query = query.unwrap_or_default().to_lowercase();
    // An ID lookup must never also match a user-controlled display name.
    let id_query = query
        .split('/')
        .next()
        .and_then(|s| s.parse::<ObjectId>().ok());
    let semantic = query.contains('/');
    let mut objects: Vec<_> = scene
        .objects
        .values()
        .filter(|o| {
            if query.is_empty() {
                o.parent == parent
            } else if parent.is_some() && o.parent != parent {
                false
            } else if let Some(id) = id_query {
                if semantic {
                    o.metadata
                        .get("semantic_id")
                        .is_some_and(|key| key.eq_ignore_ascii_case(&query))
                } else {
                    o.id == id
                }
            } else {
                o.name.to_lowercase().contains(&query)
            }
        })
        .collect();
    objects.sort_by_key(|o| &o.name);
    let items: Vec<_> = objects.iter().skip(offset).take(limit.clamp(1,48)).map(|o| {
        json!({
            "id":o.id,
            "semantic_id":o.metadata.get("semantic_id").cloned().unwrap_or_else(|| o.id.to_string()),
            "name":o.name,
            "children":o.children.len(),
            "quality":o.metadata.get("quality"),
            "locked":o.metadata.contains_key("locked"),
            "position":o.local_transform.translation
        })
    }).collect();
    let end = offset.saturating_add(items.len());
    Ok(json!({"items":items,"total":objects.len(),"next":(end<objects.len()).then_some(end)}))
}
pub(crate) fn protected(s: &Scene, id: ObjectId) -> bool {
    let mut current = Some(id);
    for _ in 0..=s.objects.len() {
        let Some(k) = current else { return false };
        let Some(o) = s.objects.get(&k) else {
            return true;
        };
        if o.metadata.contains_key("locked") {
            return true;
        }
        current = o.parent;
    }
    true
}
pub(super) fn add(
    s: &mut Scene,
    root: ObjectId,
    ids: &[ObjectId],
    intent: &str,
    b: &ResourceBudgets,
) -> BleshyResult<Value> {
    let tokens: Vec<_> = intent.split_whitespace().collect();
    let (words, bed) = if let Some(index) = tokens.iter().position(|&word| word == "opposite") {
        if !matches!(&tokens[index + 1..], ["bed"] | ["the", "bed"]) {
            return Err(invalid("use 'opposite the bed' or omit the placement"));
        }
        let mut beds = ids.iter().copied().filter(|id| {
            s.objects[id]
                .name
                .rsplit('/')
                .next()
                .is_some_and(|part| part.starts_with("mattress_"))
        });
        let bed = beds.next().ok_or_else(|| invalid("no bed to face"))?;
        if beds.next().is_some() {
            return Err(invalid("multiple beds found, omit the opposite placement"));
        }
        (&tokens[..index], Some(bed))
    } else {
        (tokens.as_slice(), None)
    };
    let head = functional::subject(words);
    if head.is_empty() || functional::space(head) {
        return Err(invalid("select an object to add"));
    }
    let name = format!("{}/{}-{}", s.objects[&root].name, head, s.objects.len());
    let q = Request {
        intent: words.join(" "),
        name: Some(name),
        quality: s.objects[&root]
            .metadata
            .get("quality")
            .and_then(|v| serde_json::from_value(json!(v)).ok()),
        ..Default::default()
    };
    let (id, count, triangles, family, _) = build(s, &q, b)?;
    s.set_parent(id, Some(root), b)?;
    s.update_world_transforms();
    let inverse = s.objects[&root].world_matrix.inverse();
    let mut stack = vec![id];
    let mut bounds = bleshy_math::Aabb::EMPTY;
    while let Some(k) = stack.pop() {
        let o = &s.objects[&k];
        stack.extend(&o.children);
        if let Some(mid) = o.mesh {
            bounds.merge(
                &s.meshes[&mid]
                    .render
                    .aabb()
                    .transformed(inverse * o.world_matrix),
            );
        }
    }
    let size = bounds.max - bounds.min;
    let width = match family {
        "instrument" if words.contains(&"television") => 1.24,
        "audio" | "optics" => 0.36,
        "lighting" => 0.49,
        "seating" => 0.73,
        "cabinet" => 0.8,
        _ => 1.,
    };
    let factor = width / size.x.max(0.001);
    let mut tf = Transform {
        scale: Vec3::splat(factor),
        rotation: if bed.is_some() {
            Quat::from_rotation_y(TAU * 0.5)
        } else {
            Quat::IDENTITY
        },
        ..Transform::IDENTITY
    };
    let floor = 0.036;
    let positions = if let Some(bed) = bed {
        let x = (inverse * s.objects[&bed].world_matrix)
            .transform_point3(Vec3::ZERO)
            .x;
        (0..8)
            .flat_map(|i| [0., 0.34, -0.34].map(|dx| [x + dx, 2.41 - i as f32 * 0.13]))
            .collect()
    } else {
        vec![
            [2.72, 0.34],
            [-2.66, 0.45],
            [0.52, 2.14],
            [2.59, 2.12],
            [-1.66, 1.82],
        ]
    };
    for [px, pz] in positions {
        tf.translation = Vec3::new(px, floor - bounds.min.y * factor, pz);
        let bb = bounds.transformed(tf.to_matrix());
        if bb.min.x < -3.34
            || bb.max.x > 3.34
            || bb.min.z < -2.65
            || bb.max.z > 2.65
            || bb.max.y > 3.0
        {
            continue;
        }
        if ids.iter().any(|k| {
            let o = &s.objects[k];
            o.visible
                && o.mesh.is_some_and(|mid| {
                    bb.intersects_aabb(
                        &s.meshes[&mid]
                            .render
                            .aabb()
                            .transformed(inverse * o.world_matrix),
                    )
                })
        }) {
            continue;
        }
        s.set_transform(id, tf)?;
        return Ok(
            json!({"root_id":root,"object_id":id,"changed":count,"triangles":triangles,"position":tf.translation}),
        );
    }
    Err(invalid("no collision-free position available in the room"))
}
