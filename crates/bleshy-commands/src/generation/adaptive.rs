use super::*;
use serde_json::{Value, json};
use std::time::Instant;
macro_rules! options {
($name:ident,$base:ident,$($rest:ident),*)=>{
#[derive(Debug,Default,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum $name{#[default] $base,$($rest),*}
}}
options!(Scope, Scene, Project, Object);
options!(Route, Auto, Native, Parametric);
options!(
    Style, Natural, Realistic, LowPoly, Indie, Retro, Anime, Winter, Field
);
options!(Optimization, Balanced, Speed, Memory, Fidelity);
options!(Purpose, General, Game, Product, Architecture, Cinema, World);
options!(Allocation, Auto, Uniform);

/// Starting points for native art direction. Quality and hard ceilings remain independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreativePreset {
    IndieGame,
    RetroGame,
    LowPolyGame,
    Product,
    Cinematic,
    WorldKit,
}

impl CreativePreset {
    pub const ALL: [Self; 6] = [
        Self::IndieGame,
        Self::RetroGame,
        Self::LowPolyGame,
        Self::Product,
        Self::Cinematic,
        Self::WorldKit,
    ];

    pub fn defaults(self) -> (Style, Purpose, Optimization) {
        match self {
            Self::IndieGame => (Style::Indie, Purpose::Game, Optimization::Balanced),
            Self::RetroGame => (Style::Retro, Purpose::Game, Optimization::Speed),
            Self::LowPolyGame => (Style::LowPoly, Purpose::Game, Optimization::Memory),
            Self::Product => (Style::Realistic, Purpose::Product, Optimization::Fidelity),
            Self::Cinematic => (Style::Realistic, Purpose::Cinema, Optimization::Fidelity),
            Self::WorldKit => (Style::Natural, Purpose::World, Optimization::Memory),
        }
    }
}

impl Request {
    pub(crate) fn resolve_preset(&mut self) {
        if let Some(preset) = self.preset {
            let (style, purpose, optimization) = preset.defaults();
            self.style.get_or_insert(style);
            self.purpose.get_or_insert(purpose);
            self.optimization.get_or_insert(optimization);
        }
    }
}

pub(super) struct Plan {
    pub base: Quality,
    pub current: Quality,
    pub simple: bool,
    pub style: Style,
    pub auto: bool,
    pub overrides: BTreeMap<String, Quality>,
    pub started: Instant,
    pub ms: u64,
    pub max_parts: usize,
    pub purpose: Purpose,
    pub optimization: Optimization,
    pub focus: String,
}
impl Plan {
    pub fn new(s: &Scene, q: &Request) -> Self {
        let base = q
            .quality
            .or(s.scene_quality)
            .or(s.project_quality)
            .unwrap_or_default();
        let cap = base.limits();
        Self {
            base,
            current: base,
            simple: matches!(q.style, Some(Style::LowPoly | Style::Retro)),
            style: q.style.unwrap_or_default(),
            auto: q.detail_allocation != Some(Allocation::Uniform),
            overrides: q.region_profiles.clone().unwrap_or_default(),
            started: Instant::now(),
            ms: q.max_time_ms.unwrap_or(cap.time_ms).min(cap.time_ms),
            max_parts: q.max_parts.unwrap_or(cap.parts).min(cap.parts),
            purpose: q.purpose.unwrap_or_default(),
            optimization: q.optimization.unwrap_or_default(),
            focus: q.intent.to_lowercase(),
        }
    }
    pub fn omit(&self, label: &str) -> bool {
        let fine = matches!(
            label,
            "rivet"
                | "index"
                | "bolt"
                | "keys"
                | "spine"
                | "lit trace"
                | "lit readout"
                | "rush"
                | "ripple"
                | "stripe"
                | "stitch"
                | "button"
                | "tick"
                | "louvre"
        );
        let minor = matches!(
            label,
            "mullion" | "surround" | "fin" | "hoop" | "latch" | "trim" | "valance" | "marking"
        );
        (self.current <= Quality::Lightweight && fine) || (self.current == Quality::Draft && minor)
    }
    pub fn allocate(&self, scene: &Scene, id: ObjectId, name: &str, path: &str) -> Quality {
        if let Some(&q) = self
            .overrides
            .get(path)
            .or_else(|| self.overrides.get(name))
        {
            return q;
        }
        if !self.auto {
            return self.base;
        }
        let mut score = self.base as i32;
        let primary = matches!(
            name,
            "desk" | "equipment" | "feature" | "module" | "shelter" | "hearth"
        ) || self.focus.split_whitespace().any(|t| t == name);
        let background = name.starts_with("pine-")
            || name.starts_with("streetlight-")
            || matches!(name, "storage" | "planter" | "lamp" | "entry");
        if self.optimization == Optimization::Fidelity
            || self.purpose == Purpose::Product && primary
        {
            score += 1;
        }
        if background && !primary {
            score -= 2
        } else if !primary {
            score -= 1
        }
        if self.purpose == Purpose::Architecture && name == "architecture"
            || self.purpose == Purpose::World
                && matches!(name, "terrain" | "architecture" | "shelter")
        {
            score += 1
        }
        if self.purpose == Purpose::Game
            || matches!(
                self.optimization,
                Optimization::Speed | Optimization::Memory
            )
        {
            score -= 1
        }
        if let Some(camera) = scene.cameras.get(&scene.active_camera) {
            let mut point = Vec3::ZERO;
            let mut radius = 1.;
            let mut current = Some(id);
            while let Some(k) = current {
                let o = &scene.objects[&k];
                let t = o.local_transform;
                point = t.translation + t.rotation * (t.scale * point);
                radius *= t.scale.max_element();
                current = o.parent;
            }
            let delta = point - camera.position;
            let depth = delta.dot((camera.target - camera.position).normalize_or_zero());
            let clip = camera.projection_matrix(1.);
            let projected = radius * clip.y_axis.y.abs()
                / (if clip.w_axis.w == 0. {
                    depth.abs().max(0.01)
                } else {
                    1.
                });
            let visible = camera
                .frustum(1.)
                .intersects_sphere(&bleshy_math::BoundingSphere {
                    center: point,
                    radius,
                });
            if !visible || depth < -radius || projected < 0.055 {
                score -= 2
            } else if projected < 0.11 && !primary {
                score -= 1
            }
        }
        Quality::ALL[score.clamp(0, self.base as i32) as usize]
    }
}
pub(super) fn detail(spec: P, q: Quality, compact: bool) -> P {
    let n = if compact {
        [6, 8, 10, 12, 14]
    } else {
        [6, 10, 20, 28, 36]
    }[q as usize];
    match spec {
        P::RoundedCube {
            width,
            height,
            depth,
            ..
        } if q <= Quality::Lightweight || compact => P::Box {
            width,
            height,
            depth,
        },
        P::RoundedCube {
            width,
            height,
            depth,
            radius,
            ..
        } => P::RoundedCube {
            width,
            height,
            depth,
            radius,
            segments: q.limits().bevel_segments,
        },
        P::Cylinder {
            radius,
            height,
            capped,
            ..
        } => P::Cylinder {
            radius,
            height,
            capped,
            segments: n,
        },
        P::TruncatedCone {
            bottom_radius,
            top_radius,
            height,
            capped,
            ..
        } => P::TruncatedCone {
            bottom_radius,
            top_radius,
            height,
            capped,
            segments: n,
        },
        P::Torus {
            major_radius,
            minor_radius,
            ..
        } => P::Torus {
            major_radius,
            minor_radius,
            major_segments: n * 2,
            minor_segments: (n / 3 + 2).min(12),
        },
        other => other,
    }
}
fn effective(s: &Scene, id: Option<ObjectId>) -> BleshyResult<Quality> {
    if let Some(id) = id {
        let obj = s
            .objects
            .get(&id)
            .ok_or_else(|| invalid("unknown object"))?;
        if let Some(v) = obj.metadata.get("quality") {
            return serde_json::from_value(json!(v)).map_err(|_| invalid("invalid saved profile"));
        }
    }
    Ok(s.scene_quality.or(s.project_quality).unwrap_or_default())
}
pub(crate) fn inspect(s: &Scene, id: Option<ObjectId>, detailed: bool) -> BleshyResult<Value> {
    let presets = CreativePreset::ALL.map(|preset| {
        if detailed {
            let (style, purpose, optimization) = preset.defaults();
            json!({"preset":preset,"style":style,"purpose":purpose,"optimization":optimization})
        } else {
            json!(preset)
        }
    });
    let profiles: Vec<_> = Quality::ALL
        .into_iter()
        .map(|q| {
            if detailed {
                json!({"quality":q,"description":q.description(),"limits":q.limits()})
            } else {
                json!(q)
            }
        })
        .collect();
    Ok(json!({
        "profiles":profiles, "presets":presets, "quality":effective(s,id)?,
        "project":s.project_quality, "scene":s.scene_quality,
        "route":id.and_then(|i|s.objects[&i].metadata.get("route")),
        "allocation":["auto","uniform"]
    }))
}
pub(crate) fn set_quality(
    s: &mut Scene,
    scope: Option<Scope>,
    id: Option<ObjectId>,
    q: Quality,
    b: &ResourceBudgets,
) -> BleshyResult<Value> {
    let scope = scope.unwrap_or(if id.is_some() {
        Scope::Object
    } else {
        Scope::Scene
    });
    if scope != Scope::Object {
        if id.is_some() {
            return Err(invalid("object_id requires object scope"));
        }
        if scope == Scope::Scene {
            s.scene_quality = Some(q)
        } else {
            s.project_quality = Some(q)
        }
        s.revision = s.revision.next();
        return inspect(s, None, false);
    }
    let root = id.ok_or_else(|| invalid("missing object_id"))?;
    let mut stack = vec![root];
    let mut changed = 0;
    let mut total = 0;
    let mut visited = std::collections::BTreeSet::new();
    let mut cache = BTreeMap::new();
    let mut replaced = std::collections::BTreeSet::new();
    let start = Instant::now();
    let bytes = crate::scene_approx_memory_bytes(s);
    if regions::protected(s, root) {
        return Err(invalid("missing or locked selection"));
    }
    let added = restore_detail(s, root, q, b)?;
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            return Err(invalid("invalid hierarchy"));
        }
        let o = s
            .objects
            .get(&id)
            .ok_or_else(|| invalid("unknown object"))?;
        if o.metadata.contains_key("locked") {
            return Err(invalid("selection contains a locked object"));
        }
        stack.extend(o.children.iter().copied());
        if let Some(v) = o.metadata.get("construction") {
            let orig: P =
                serde_json::from_str(v).map_err(|_| invalid("invalid construction data"))?;
            if !matches!(
                orig,
                P::Box { .. }
                    | P::RoundedCube { .. }
                    | P::Cylinder { .. }
                    | P::TruncatedCone { .. }
                    | P::Torus { .. }
            ) {
                return Err(invalid("unsupported component"));
            }
            let spec = detail(orig, q, o.metadata.contains_key("compact"));
            let rake = o
                .metadata
                .get("post_rake")
                .map(|s| s.parse::<f32>())
                .transpose()
                .map_err(|_| invalid("invalid post rake"))?
                .unwrap_or(0.);
            let key = format!("{spec:?}/{rake}");
            let mesh = if let Some(&m) = cache.get(&key) {
                m
            } else {
                let asset = MeshAsset::from_editable(&o.name, construction_mesh(&spec, rake, b)?);
                let m = s.add_mesh(asset);
                cache.insert(key, m);
                m
            };
            let obj = s.objects.get_mut(&id).unwrap();
            if let Some(old) = obj.mesh {
                replaced.insert(old);
                obj.metadata
                    .entry("source_mesh".into())
                    .or_insert_with(|| serde_json::to_string(&old).unwrap());
            }
            obj.mesh = Some(mesh);
            total += s.meshes[&mesh].render.triangle_count();
            changed += 1;
        }
        let o = s.objects.get_mut(&id).unwrap();
        if o.mesh.is_none() || o.metadata.contains_key("construction") {
            o.metadata
                .insert("quality".into(), format!("{q:?}").to_lowercase());
        }
        if total > q.limits().triangles.min(b.max_triangles)
            || changed > q.limits().parts
            || start.elapsed().as_millis() > u128::from(q.limits().time_ms)
        {
            return Err(invalid("selection exceeds profile budget"));
        }
    }
    // Retain editable originals and any meshes still shared outside the selection.
    for o in s.objects.values() {
        if let Some(mid) = o.mesh {
            replaced.remove(&mid);
        }
        if let Some(mid) = o
            .metadata
            .get("source_mesh")
            .and_then(|v| serde_json::from_str::<bleshy_core::MeshId>(v).ok())
        {
            replaced.remove(&mid);
        }
    }
    for mid in replaced {
        s.meshes.remove(&mid);
    }
    if changed == 0
        || crate::scene_approx_memory_bytes(s).saturating_sub(bytes) > q.limits().memory_bytes
    {
        return Err(invalid(
            "no supported components or profile memory exceeded",
        ));
    }
    s.revision = s.revision.next();
    Ok(json!({"added":added,"changed":changed,"quality":q,"triangles":total,"object_id":root}))
}

// Pre-ID projects have generated region tags and original part names. Never
// match an arbitrary user-created sibling just because its display name fits.
fn replay_slot(node: &bleshy_scene::SceneObject) -> BleshyResult<Option<String>> {
    if let Some(key) = node.metadata.get("semantic_id") {
        let (parent, slot) = key
            .split_once('/')
            .ok_or_else(|| invalid("invalid semantic ID"))?;
        let prefix = if node.mesh.is_some() {
            "part:"
        } else {
            "region:"
        };
        if parent.parse::<ObjectId>().ok() != node.parent
            || !slot
                .strip_prefix(prefix)
                .is_some_and(|s| !s.is_empty() && !s.contains('/'))
        {
            return Err(invalid("invalid semantic ID for generated child"));
        }
        return Ok(Some(slot.to_owned()));
    }
    if let Some(region) = node.metadata.get("region") {
        return Ok(Some(format!("region:{region}")));
    }
    if node.metadata.contains_key("generated_pose")
        && let Some((_, part)) = node.name.rsplit_once('/')
    {
        return Ok(Some(format!("part:{part}")));
    }
    Ok(None)
}

// Replay only a native asset in isolation. Keep user transforms, IDs and assigned finishes.
fn restore_detail(
    s: &mut Scene,
    root: ObjectId,
    q: Quality,
    b: &ResourceBudgets,
) -> BleshyResult<usize> {
    let Some(raw) = s.objects[&root].metadata.get("native_recipe") else {
        return Ok(0);
    };
    let mut req: Request =
        serde_json::from_str(raw).map_err(|_| invalid("invalid native recipe"))?;
    if req.portrait_path.is_some() || req.head_fit.is_some() {
        return Err(invalid(
            "external inputs are not supported during detail restoration",
        ));
    }
    if req.quality.is_some_and(|prev| prev >= q) {
        return Ok(0);
    }
    req.name = Some(s.objects[&root].name.clone());
    req.quality = Some(q);
    let mut preview = Scene::new("Detail");
    let (source, _, _, _, route) = build(&mut preview, &req, b)?;
    if route != "native"
        || preview.objects[&source].metadata.get("family")
            != s.objects[&root].metadata.get("family")
    {
        return Err(invalid("recipe family mismatch"));
    }
    for tex in preview.textures.into_values() {
        s.add_texture_checked((*tex).clone(), b)?;
    }
    for mat in preview.materials.definitions.into_values() {
        s.materials.insert_definition(mat);
    }
    let mut pairs = vec![(source, root)];
    let mut added = 0;
    while let Some((from, to)) = pairs.pop() {
        let mut existing = BTreeMap::new();
        for &id in &s.objects[&to].children {
            if let Some(slot) = replay_slot(&s.objects[&id])?
                && existing.insert(slot, id).is_some()
            {
                return Err(invalid("duplicate semantic ID in generated region"));
            }
        }
        for child in &preview.objects[&from].children {
            let node = &preview.objects[child];
            let slot =
                replay_slot(node)?.ok_or_else(|| invalid("missing generated semantic ID"))?;
            let dest = if let Some(id) = existing.remove(&slot) {
                let prior = &s.objects[&id];
                let untouched = prior
                    .metadata
                    .get("generated_pose")
                    .is_some_and(|v| *v == serde_json::to_string(&prior.local_transform).unwrap());
                if untouched && prior.local_transform != node.local_transform {
                    s.set_transform(id, node.local_transform)?;
                }
                let old = s.objects.get_mut(&id).unwrap();
                if untouched {
                    for key in ["construction", "post_rake", "generated_pose"] {
                        if let Some(value) = node.metadata.get(key) {
                            old.metadata.insert(key.into(), value.clone());
                        }
                    }
                }
                if old.metadata.get("generated_material").is_some_and(|m| {
                    old.material_overrides
                        .get(&0)
                        .is_some_and(|v| serde_json::to_string(v).unwrap() == *m)
                }) {
                    old.material_overrides = node.material_overrides.clone();
                    if let Some(v) = node.metadata.get("generated_material") {
                        old.metadata.insert("generated_material".into(), v.clone());
                    }
                }
                id
            } else {
                if let Some(mid) = node.mesh
                    && !s.meshes.contains_key(&mid)
                {
                    s.add_mesh(preview.meshes[&mid].clone());
                }
                let id =
                    s.create_object(&node.name, node.mesh, node.local_transform, Some(to), b)?;
                let fresh = s.objects.get_mut(&id).unwrap();
                fresh.metadata = node.metadata.clone();
                fresh.material_overrides = node.material_overrides.clone();
                added += 1;
                id
            };
            // Preview UUIDs are temporary. Bind new and legacy slots to the live parent.
            s.objects
                .get_mut(&dest)
                .unwrap()
                .metadata
                .insert("semantic_id".into(), format!("{to}/{slot}"));
            pairs.push((*child, dest));
        }
    }
    s.objects
        .get_mut(&root)
        .unwrap()
        .metadata
        .insert("native_recipe".into(), serde_json::to_string(&req).unwrap());
    Ok(added)
}
