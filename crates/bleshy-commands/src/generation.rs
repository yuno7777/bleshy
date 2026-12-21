//! Deterministic, whole-word intent resolution and constrained modular construction.
mod adaptive;
mod composition;
mod functional;
mod layout;
pub(crate) mod regions;
pub use adaptive::*;
pub use bleshy_core::GenerationProfile as Quality;
use bleshy_core::{BleshyError, BleshyResult, ObjectId, ResourceBudgets};
use bleshy_geometry::{
    ContactFrame, FlushAlignment, PrimitiveSpec as P, SurfaceSide, generate_primitive,
    organic::build_outward_ellipsoid, validate_mesh,
};
use bleshy_material::{MaterialPresetKind as Kind, build_preset_material};
use bleshy_math::{LinearColor, Quat, Transform, Vec3};
use bleshy_scene::{
    ContactConstraintKind, ContactTarget, MeshAsset, Scene, SurfaceContactConstraint,
    next_constraint_id,
};
pub(crate) use composition::refine;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f32::consts::TAU, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub intent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<CreativePreset>,
    pub quality: Option<Quality>,
    pub route: Option<Route>,
    pub style: Option<Style>,
    pub purpose: Option<Purpose>,
    pub optimization: Option<Optimization>,
    pub detail_allocation: Option<Allocation>,
    pub region_profiles: Option<BTreeMap<String, Quality>>,
    pub max_time_ms: Option<u64>,
    pub max_parts: Option<usize>,
    pub max_memory_bytes: Option<usize>,
    pub seed: Option<u32>,
    pub density: Option<u8>,
    pub name: Option<String>,
    pub max_triangles: Option<usize>,
    pub portrait_path: Option<PathBuf>,
    pub head_fit: Option<Box<crate::character::HeadFit>>,
    /// Upper-arm joint span divided by ankle midpoint to head joint distance.
    pub shoulder_ratio: Option<f32>,
    pub color: Option<String>,
    pub scale: Option<f32>,
}
const STEEL: &str = "#798B98";
const WHITE: &str = "#ECE6D9";
const CYAN: &str = "#38DBEA";
const INK: &str = "#172637";
const GOLD: &str = "#EAB453";
const PALE: &str = "#FFE7BF";
const WOOD: &str = "#915334";
const BLUE: &str = "#287993";
const DARK: &str = "#38292C";
const RED: &str = "#B74632";
struct Builder<'a> {
    plan: Plan,
    scene: &'a mut Scene,
    b: &'a ResourceBudgets,
    root: ObjectId,
    limit: usize,

    count: usize,
    total: usize,
    path: String,
    cache: BTreeMap<String, bleshy_core::MeshId>,
    textures: BTreeMap<String, bleshy_core::TextureId>,
    seed: u32,
    density: u8,
    compact: bool,
    aged: bool,
    labels: BTreeMap<String, usize>,
    mats: BTreeMap<String, bleshy_core::MaterialId>,
}
type V = [f32; 3];

// A post is sheared in local X before yawing it into place. Unlike tilting a
// cylinder, this leaves both end rings parallel to the supporting surfaces.
fn construction_mesh(
    spec: &P,
    rake: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<bleshy_mesh::EditableMesh> {
    if rake != 0. && (!matches!(spec, P::Cylinder { .. }) || !(0.0..=1.0).contains(&rake)) {
        return Err(invalid("invalid post rake"));
    }
    let mut mesh = generate_primitive(spec, &Default::default(), budgets)?;
    if rake != 0. {
        for v in &mut mesh.vertices {
            v.position.x += rake * v.position.y;
            if let Some(n) = &mut v.normal {
                // Apply the inverse transpose of the shear to the normal.
                n.y -= rake * n.x;
                *n = n.normalize_or_zero();
            }
        }
    }
    Ok(mesh)
}

fn invalid(msg: &str) -> BleshyError {
    BleshyError::invalid_param("intent", msg)
}
impl Builder<'_> {
    fn put(
        &mut self,
        label: &str,
        mesh: bleshy_mesh::EditableMesh,
        pos: V,
        rot: Quat,
        color: &str,
    ) -> BleshyResult<()> {
        if self.plan.omit(label) {
            return Ok(());
        }
        let asset = MeshAsset::from_editable(label, mesh);
        let mesh = self.register(asset)?;
        self.place(label, mesh, pos, rot, color)
    }
    fn register(&mut self, asset: MeshAsset) -> BleshyResult<bleshy_core::MeshId> {
        let report = validate_mesh(&asset.render, false);
        if !report.valid || report.stats.non_manifold_edges > 0 {
            return Err(invalid("invalid module mesh"));
        }
        Ok(self.scene.add_mesh(asset))
    }
    fn place(
        &mut self,
        label: &str,
        mesh: bleshy_core::MeshId,
        pos: V,
        rot: Quat,
        color: &str,
    ) -> BleshyResult<()> {
        if self.count >= self.plan.max_parts
            || self.plan.started.elapsed().as_millis() >= u128::from(self.plan.ms)
        {
            return Err(invalid("profile part or time limit reached"));
        }
        let n = self
            .labels
            .entry(format!("{}/{label}", self.path))
            .or_default();
        *n += 1;
        let path = format!("{}/{}_{n}", self.path, label);
        let semantic_id = format!("{}/part:{label}_{n}", self.root);
        self.total += self.scene.meshes[&mesh].render.triangle_count();
        if self.total > self.limit {
            return Err(invalid("triangle limit exceeded"));
        }
        let mat = self.finish(label, color)?;
        let id = self.scene.create_object(
            &path,
            Some(mesh),
            Transform {
                translation: pos.into(),
                rotation: rot,
                ..Transform::IDENTITY
            },
            Some(self.root),
            self.b,
        )?;
        self.scene.assign_material(id, 0, mat)?;
        let pose = serde_json::to_string(&self.scene.objects[&id].local_transform).unwrap();
        let meta = &mut self.scene.objects.get_mut(&id).unwrap().metadata;
        meta.insert("semantic_id".into(), semantic_id);
        meta.insert("generated_pose".into(), pose);
        meta.insert(
            "quality".into(),
            format!("{:?}", self.plan.current).to_lowercase(),
        );
        meta.insert(
            "generated_material".into(),
            serde_json::to_string(&mat).unwrap(),
        );
        if self.plan.simple {
            meta.insert("compact".into(), "true".into());
        }
        self.count += 1;
        Ok(())
    }
    fn part(&mut self, label: &str, spec: P, pos: V, rot: Quat, c: &str) -> BleshyResult<()> {
        self.construct(label, spec, pos, rot, c, 0.)
    }
    fn construct(
        &mut self,
        label: &str,
        spec: P,
        pos: V,
        rot: Quat,
        c: &str,
        rake: f32,
    ) -> BleshyResult<()> {
        if self.plan.omit(label) {
            return Ok(());
        }
        let original = serde_json::to_string(&spec).unwrap();
        let quality = self
            .plan
            .overrides
            .get(&format!("{}/{}", self.path, label))
            .or_else(|| self.plan.overrides.get(label))
            .copied()
            .unwrap_or(self.plan.current);
        let previous = std::mem::replace(&mut self.plan.current, quality);
        let spec = adaptive::detail(
            spec,
            quality,
            self.compact && (self.plan.simple || quality <= Quality::Standard),
        );
        let key = format!("{spec:?}/{rake}");
        let mesh = if let Some(&mid) = self.cache.get(&key) {
            mid
        } else {
            let mid = self.register(MeshAsset::from_editable(
                label,
                construction_mesh(&spec, rake, self.b)?,
            ))?;
            self.cache.insert(key, mid);
            mid
        };
        self.place(label, mesh, pos, rot, c)?;
        self.plan.current = previous;
        let id = self.last_child();
        let metadata = &mut self.scene.objects.get_mut(&id).unwrap().metadata;
        metadata.insert("construction".into(), original);
        if rake != 0. {
            metadata.insert("post_rake".into(), rake.to_string());
        }
        Ok(())
    }
    fn last_child(&self) -> ObjectId {
        *self.scene.objects[&self.root].children.last().unwrap()
    }
    fn post(
        &mut self,
        label: &str,
        bottom: Vec3,
        top: Vec3,
        radius: f32,
        color: &str,
    ) -> BleshyResult<ObjectId> {
        let d = top - bottom;
        self.construct(
            label,
            P::Cylinder {
                radius,
                height: d.y,
                segments: if self.compact { 10 } else { 20 },
                capped: true,
            },
            ((bottom + top) * 0.5).into(),
            Quat::from_rotation_y((-d.z).atan2(d.x)),
            color,
            d.x.hypot(d.z) / d.y,
        )?;
        Ok(self.last_child())
    }
    fn attach(
        &mut self,
        subject: ObjectId,
        target: ObjectId,
        side: SurfaceSide,
    ) -> BleshyResult<()> {
        let frame = ContactFrame::TargetLocal;
        let constraint = match side {
            SurfaceSide::PosY => ContactConstraintKind::RestsOn { frame, offset: 0. },
            _ => ContactConstraintKind::FlushTo {
                frame,
                side,
                alignment: FlushAlignment::Against,
                offset: 0.,
            },
        };
        self.scene
            .add_contact_constraint(SurfaceContactConstraint {
                id: next_constraint_id(self.scene, "generated"),
                subject,
                target: ContactTarget::Object { object_id: target },
                constraint,
                tolerance: None,
                enabled: true,
            })?;
        Ok(())
    }
    fn panel(&mut self, l: &str, p: V, [width, height, depth]: V, c: &str) -> BleshyResult<()> {
        if width.min(height).min(depth) < 0.026 {
            return self.block(l, p, [width, height, depth], c);
        }
        let radius = width.min(height).min(depth)
            * match self.plan.style {
                Style::Indie => 0.28,
                Style::Realistic => 0.10,
                _ => 0.18,
            };
        if matches!(l, "housing" | "shell" | "carcass" | "armor" | "body")
            && self.plan.current >= Quality::High
            && depth > 0.14
        {
            let [x, y, z] = p;
            let lip = radius.min(0.022);
            let mut inset = lip;
            // Fit side service vents inside the bevel and leave a solid rim.
            for _ in 0..self.plan.current.limits().passes {
                inset = (inset + radius * 1.4) * 0.5;
            }
            let clear = (depth - 2. * inset).max(0.01);
            let slots = if self.plan.current == Quality::Studio {
                8
            } else {
                5
            };
            for side in [-1., 1.] {
                for i in 0..slots {
                    self.block(
                        "cooling slot",
                        [
                            x + side * width * 0.5,
                            y + height * (0.16 - i as f32 * 0.32 / slots as f32),
                            z - clear * 0.14,
                        ],
                        [0.003, height * 0.014, clear * 0.41],
                        INK,
                    )?;
                }
                if self.plan.current == Quality::Studio {
                    for dy in [-0.32, 0.32] {
                        self.span(
                            "service screw",
                            [x + side * width * 0.5, y + dy * height, z + clear * 0.28],
                            [
                                x + side * (width * 0.5 + 0.005),
                                y + dy * height,
                                z + clear * 0.28,
                            ],
                            lip * 0.52,
                            "#798B98",
                        )?;
                    }
                }
            }
        }
        self.part(
            l,
            P::RoundedCube {
                width,
                height,
                depth,
                radius,
                segments: 2,
            },
            p,
            Quat::IDENTITY,
            c,
        )
    }
    fn oval(&mut self, l: &str, p: V, r: V, c: &str) -> BleshyResult<()> {
        if self.plan.omit(l) {
            return Ok(());
        }
        let key = format!("oval{r:?}{:?}", self.plan.current);
        let mid = if let Some(&mid) = self.cache.get(&key) {
            mid
        } else {
            let (x, y) = if self.compact {
                (10, 6)
            } else {
                [(6, 4), (10, 6), (24, 14), (28, 16), (32, 20)][self.plan.current as usize]
            };
            let mid = self.register(MeshAsset::from_editable(
                l,
                build_outward_ellipsoid(Vec3::ZERO, r.into(), x, y, l, [1.; 4]),
            ))?;
            self.cache.insert(key, mid);
            mid
        };
        self.place(l, mid, p, Quat::IDENTITY, c)
    }
    fn span(&mut self, l: &str, start: V, end: V, r: f32, c: &str) -> BleshyResult<()> {
        let a = Vec3::from(start);
        let d = Vec3::from(end) - a;
        self.part(
            l,
            P::Cylinder {
                radius: r,
                height: d.length(),
                segments: if self.compact { 10 } else { 20 },
                capped: true,
            },
            (a + d * 0.5).into(),
            Quat::from_rotation_arc(Vec3::Y, d.normalize()),
            c,
        )
    }
    fn disc(&mut self, l: &str, [x, y, z]: V, r: f32, h: f32, c: &str) -> BleshyResult<()> {
        self.span(l, [x, y, z - h / 2.], [x, y, z + h / 2.], r, c)
    }
    fn ring(&mut self, l: &str, p: V, r: f32, t: f32, c: &str) -> BleshyResult<()> {
        self.part(
            l,
            P::Torus {
                major_radius: r,
                minor_radius: t,
                major_segments: if self.compact { 18 } else { 40 },
                minor_segments: if self.compact { 5 } else { 8 },
            },
            p,
            Quat::from_rotation_x(TAU / 4.),
            c,
        )
    }
    fn taper(
        &mut self,
        l: &str,
        p: V,
        bottom_radius: f32,
        top_radius: f32,
        height: f32,
        c: &str,
    ) -> BleshyResult<()> {
        self.part(
            l,
            P::TruncatedCone {
                bottom_radius,
                top_radius,
                height,
                segments: 16,
                capped: true,
            },
            p,
            Quat::IDENTITY,
            c,
        )
    }
}

pub(crate) fn build(
    scene: &mut Scene,
    q: &Request,
    b: &ResourceBudgets,
) -> BleshyResult<(ObjectId, usize, usize, &'static str, &'static str)> {
    let name = q.name.as_deref().unwrap_or("Subject");
    let scale = q.scale.unwrap_or(1.);
    if (q.route == Some(Route::Native) && q.portrait_path.is_some())
        || (q.route == Some(Route::Parametric) && q.portrait_path.is_none())
    {
        return Err(invalid(
            "parametric generation requires a portrait, native generation does not accept one",
        ));
    }
    let mut plan = Plan::new(scene, q);
    let limit = q
        .max_triangles
        .unwrap_or(b.max_triangles)
        .min(b.max_triangles)
        .min(plan.base.limits().triangles);
    if name.trim().is_empty()
        || name.len() > 96
        || scene.find_object_by_name(name).is_some()
        || !(0.01..=100.).contains(&scale)
        || q.intent.len() > 2048
    {
        return Err(invalid("check name, scale and intent length"));
    }
    let prompt = q.intent.to_lowercase();
    let mut words: Vec<_> = prompt.split(|c: char| !c.is_alphanumeric()).collect();
    // Keep legacy character and equipment cues. A palette must not change the subject.
    match plan.style {
        Style::Anime => words.push("anime"),
        Style::Winter => words.push("winter"),
        Style::Field => words.push("field"),
        _ => {}
    }
    let has = |set: &str| set.split_whitespace().any(|x| words.contains(&x));
    plan.simple |= has("lowpoly") || prompt.contains("low-poly");
    let tf = Transform {
        scale: Vec3::splat(scale),
        ..Transform::IDENTITY
    };
    let palette = [
        ("mint", "#70C7AC"),
        ("copper", "#BA6545"),
        ("oak", "#AC7549"),
        ("green emerald sage", "#33785F"),
        ("teal turquoise", "#167D82"),
        ("red scarlet", RED),
        ("yellow amber", "#EBA535"),
        ("orange", "#E07032"),
        ("blue navy", BLUE),
        ("pink coral", "#E36C65"),
        ("purple violet", "#694D90"),
        ("black", INK),
        ("white cream", PALE),
        ("walnut wood", WOOD),
    ];
    let color = q
        .color
        .as_deref()
        .or_else(|| palette.iter().find(|(key, _)| has(key)).map(|x| x.1));
    if let Some(c) = color {
        LinearColor::from_hex(c)?;
    }
    let head = functional::subject(&words);
    let environment = functional::space(head);
    if !environment
        && has(
            "person human botanist courier explorer character woman man adventurer girl boy ranger",
        )
    {
        let mut spec = crate::character::CharacterSpec {
            transform: tf,
            twin_buns: has("buns odango"),
            glasses: has("glasses spectacles eyewear"),
            hair: if has("blonde blond") {
                "#CF9659"
            } else if has("silver") {
                "#BFC7D4"
            } else if has("ginger") {
                "#983E25"
            } else {
                "#322432"
            }
            .into(),
            hair_length: if has("short cropped buns odango") {
                0.11
            } else if has("long") {
                0.39
            } else {
                0.23
            },
            coat: color.unwrap_or("#355C58").into(),
            portrait_path: q.portrait_path.clone(),
            head_fit: q.head_fit.clone(),
            stylization: if has("anime cartoon") { 1. } else { 0.32 },
            ..Default::default()
        };
        // Local VRM joint survey. Map reference spans onto garment-safe build limits.
        let ratio = q
            .shoulder_ratio
            .unwrap_or(if has("anime") { 0.16569 } else { 0.24197 });
        if !(0.12..=0.4).contains(&ratio) {
            return Err(invalid("expected shoulder_ratio in 0.12..0.4"));
        }
        spec.outfit.build = ((ratio * 1.52 - 0.415) / 0.055).clamp(-1., 1.);
        spec.outfit.cyber = has("cyber cyberpunk");
        spec.outfit.hood = has("hood hoodie winter");
        spec.outfit.cargo = has("courier cargo pockets field");
        spec.outfit.belt = has("field adventurer explorer ranger");
        spec.outfit.hem = if has("coat winter") { 0.24 } else { 0.07 };
        spec.outfit.stride = if has("walking stride") { 0.55 } else { 0. };
        let (id, n, t) = crate::character::build(scene, name, &spec, b)?;
        if t > limit {
            return Err(invalid("triangle limit exceeded"));
        }
        return Ok((
            id,
            n,
            t,
            "humanoid",
            if q.portrait_path.is_some() {
                "parametric"
            } else {
                "native"
            },
        ));
    }
    if q.portrait_path.is_some() || q.head_fit.is_some() || q.shoulder_ratio.is_some() {
        return Err(invalid("a head needs a human subject"));
    }
    // Avoid relighting an existing composition when adding a single prop.
    if !environment && scene.objects.is_empty() {
        use bleshy_scene::LightingPreset as Light;
        match (plan.purpose, plan.style) {
            (Purpose::Cinema, _) => scene.apply_lighting_preset(Light::DramaticCinematic),
            (_, Style::Indie) => scene.apply_lighting_preset(Light::StylisedCharacter),
            (_, Style::Retro) => scene.apply_lighting_preset(Light::NeutralInspection),
            (Purpose::World, _) => scene.apply_lighting_preset(Light::OutdoorDaylight),
            (_, Style::Realistic) => scene.apply_lighting_preset(Light::StudioProduct),
            _ => {}
        }
    }
    let root = scene.create_object(name, None, tf, None, b)?;
    let mut g = Builder {
        scene,
        b,
        root,
        limit,
        path: name.into(),
        seed: q.seed.unwrap_or(42),
        density: q
            .density
            .unwrap_or([1, 1, 2, 3, 4][plan.base as usize])
            .clamp(1, 4),
        compact: plan.simple
            || has("lowpoly")
            || prompt.contains("low-poly")
            || (environment && plan.base <= Quality::Standard),
        plan,
        aged: has("old worn abandoned rusty weathered"),
        cache: BTreeMap::new(),
        textures: BTreeMap::new(),
        count: 0,
        total: 0,
        labels: BTreeMap::new(),
        mats: BTreeMap::new(),
    };
    let family = if environment {
        g.compose(&has)?;
        "environment"
    } else if functional::audio(head) {
        g.audio(
            matches!(head, "radio" | "boombox"),
            color.unwrap_or("#873F35"),
        )?;
        "audio"
    } else if functional::device(head) {
        g.equipment(
            head,
            &has,
            color.unwrap_or(if has("retro wooden") { WOOD } else { INK }),
        )?;
        "instrument"
    } else if has(
        "generator compressor motor engine reactor battery cell crate case chest supply rover sentry turret drone robot pump toolbox inverter synthesizer amplifier server appliance",
    ) && !has("arm")
    {
        g.machine(
            &has,
            color.unwrap_or(if has("industrial workshop") {
                "#D58A2F"
            } else {
                "#568186"
            }),
        )?;
        "assembly"
    } else if has("door window shutter portal doorway") {
        g.opening(
            has("door doorway portal"),
            has("arch arched"),
            color.unwrap_or(WOOD),
        )?;
        "opening"
    } else if has("nightstand cabinet dresser drawers cupboard") {
        g.storage(color.unwrap_or(WOOD), if has("nightstand") { 2 } else { 4 })?;
        "cabinet"
    } else if has("bed futon") {
        g.bed(color.unwrap_or(BLUE))?;
        "bed"
    } else if has("lamp light lantern lighthouse beacon") {
        g.luminaire(has("lighthouse beacon"), color.unwrap_or("#34777B"))?;
        "lighting"
    } else if has("camera rangefinder") {
        g.camera(color.unwrap_or("#37434B"))?;
        "optics"
    } else if has("bookcase bookshelf shelf shelving desk table nightstand") {
        g.casework(
            has("bookcase bookshelf shelf shelving"),
            has("round circular"),
            color.unwrap_or(WOOD),
        )?;
        "casework"
    } else if has("fox cat kitten wolf dog") {
        g.pet(has("cat kitten"), color.unwrap_or("#CB5C2E"))?;
        "quadruped"
    } else if has("seating sofa couch bench chair stool armchair") {
        g.seating(
            if has("three 3") {
                3
            } else if has("bench sofa couch wide") {
                2
            } else {
                1
            },
            !has("stool"),
            has("sofa couch reading armchair upholstered"),
            color.unwrap_or(BLUE),
        )?;
        "seating"
    } else if has("bird heron sparrow robin songbird flamingo finch crane")
        && !has("hydraulic machine industrial lifting")
        && (!has("crane") || has("bird marsh"))
    {
        g.bird(
            has("marsh heron flamingo long crane"),
            color.unwrap_or("#36889A"),
        )?;
        "avian"
    } else if has("car van lorry truck bus coach pickup") {
        g.vehicle(
            has("bus coach"),
            has("truck lorry delivery"),
            color.unwrap_or("#B54834"),
        )?;
        "road_vehicle"
    } else if has("pavilion arch archway gateway gate gazebo pergola") {
        g.canopy(has("pavilion gazebo pergola"), color.unwrap_or("#883924"))?;
        "post_and_beam"
    } else if has("tree grove forest orchard pine island woodland") {
        g.landscape(
            has("pine conifer forest"),
            has("grove orchard forest woodland"),
            has("autumn fall"),
            color,
        )?;
        "landscape"
    } else if has("arm crane excavator manipulator") {
        g.linkage(has("crane excavator"), color.unwrap_or("#D87F36"))?;
        "articulated_linkage"
    } else {
        return Err(invalid(
            "unknown subject. Try a person, bird, vehicle, gate, tree, chair, arm or speaker",
        ));
    };
    g.scene
        .objects
        .get_mut(&root)
        .unwrap()
        .metadata
        .insert("family".into(), family.into());
    g.scene
        .objects
        .get_mut(&root)
        .unwrap()
        .metadata
        .insert("subject".into(), head.into());
    if !environment && q.portrait_path.is_none() && q.head_fit.is_none() {
        let mut recipe = q.clone();
        recipe.quality = Some(g.plan.base);
        g.scene.objects.get_mut(&root).unwrap().metadata.insert(
            "native_recipe".into(),
            serde_json::to_string(&recipe).unwrap(),
        );
    }
    Ok((root, g.count, g.total, family, "native"))
}
impl Builder<'_> {
    fn seating(&mut self, seats: usize, back: bool, padded: bool, color: &str) -> BleshyResult<()> {
        let w = seats as f32 * 0.57 + 0.13;
        let frame = if padded { WOOD } else { color };
        let apron_height = 0.085;
        self.panel("apron", [0., 0.43, 0.], [w, apron_height, 0.58], frame)?;
        let apron = self.last_child();
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                let bot = Vec3::new(s * (w * 0.5 - 0.04), 0., t * 0.28);
                let top = Vec3::new(s * (w * 0.5 - 0.10), 0.43 - apron_height * 0.5, t * 0.20);
                let joint = bot.lerp(top, 0.15);
                let leg = self.post("leg", joint, top, 0.034, frame)?;
                let foot = self.post("foot", bot, joint, 0.036, GOLD)?;
                self.attach(leg, apron, SurfaceSide::NegY)?;
                self.attach(foot, leg, SurfaceSide::NegY)?;
            }
            if back {
                self.span(
                    "stile",
                    [s * (w * 0.5 - 0.04), 0.42, -0.24],
                    [s * (w * 0.5 - 0.04), 1.02, -0.34],
                    0.034,
                    frame,
                )?;
            }
            if padded {
                self.span(
                    "support",
                    [s * (w * 0.5 - 0.04), 0.43, 0.18],
                    [s * (w * 0.5 - 0.04), 0.71, 0.19],
                    0.027,
                    frame,
                )?;
                self.panel(
                    "armrest",
                    [s * (w * 0.5 - 0.04), 0.715, -0.035],
                    [0.087, 0.063, 0.61],
                    frame,
                )?;
            }
        }
        for i in 0..seats {
            let x = (i as f32 - (seats - 1) as f32 * 0.5) * 0.57;
            if padded {
                self.panel("cushion", [x, 0.527, 0.022], [0.565, 0.124, 0.54], color)?;
                if back {
                    self.panel("lumbar", [x, 0.793, -0.244], [0.56, 0.425, 0.136], color)?;
                    for s in [-1., 1.] {
                        self.oval(
                            "tuft",
                            [x + s * 0.115, 0.807, -0.174],
                            [0.018, 0.018, 0.009],
                            GOLD,
                        )?;
                    }
                }
            }
        }
        if back {
            self.panel("crest", [0., 1.015, -0.34], [w, 0.078, 0.068], frame)?;
            let count = seats * (3 + self.seed as usize % 5);
            for i in 0..count {
                let x = (i as f32 + 0.5) / count as f32 - 0.5;
                self.span(
                    "spindle",
                    [x * (w - 0.13), 0.455, -0.24],
                    [x * (w - 0.13), 1., -0.34],
                    0.022,
                    frame,
                )?;
            }
        }
        Ok(())
    }
    fn audio(&mut self, radio: bool, c: &str) -> BleshyResult<()> {
        let w = if radio { 1.6 } else { 1.08 };
        self.panel("shell", [0., 0.57, 0.], [w, 1., 0.55], c)?;
        if self.plan.current >= Quality::High {
            for sign in [-1., 1.] {
                self.panel(
                    "edge band",
                    [sign * (w * 0.5 - 0.056), 0.57, 0.],
                    [0.026, 1.006, 0.556],
                    GOLD,
                )?;
                for y in [0.173, 0.967] {
                    self.disc(
                        "screw",
                        [sign * (w * 0.5 - 0.118), y, 0.313],
                        0.019,
                        0.025,
                        GOLD,
                    )?;
                }
            }
        }
        self.panel("baffle", [0., 0.57, 0.273], [w - 0.096, 0.9, 0.065], DARK)?;
        for s in [-1., 1.] {
            self.panel("foot", [s * w * 0.34, 0.046, 0.], [0.18, 0.092, 0.38], INK)?;
        }
        let x = if radio { -0.31 } else { 0. };
        self.disc("cone", [x, 0.57, 0.312], 0.385, 0.043, INK)?;
        for (r, t, col) in [
            (0.38, 0.022, GOLD),
            (0.321, 0.028, DARK),
            (0.15, 0.014, GOLD),
        ] {
            self.ring("surround", [x, 0.57, 0.344], r, t, col)?;
        }
        self.oval("dome", [x, 0.57, 0.34], [0.143, 0.143, 0.057], c)?;
        for i in 0..12 {
            let a = i as f32 * TAU / 12.;
            self.disc(
                "rivet",
                [x + 0.353 * a.cos(), 0.57 + 0.353 * a.sin(), 0.35],
                0.009,
                0.01,
                PALE,
            )?;
        }
        if radio {
            self.panel("dial", [0.412, 0.79, 0.325], [0.54, 0.22, 0.05], PALE)?;
            for i in 0..19 {
                self.panel(
                    "scale",
                    [0.18 + i as f32 * 0.026, 0.81, 0.355],
                    [0.009, if i % 3 == 0 { 0.114 } else { 0.055 }, 0.008],
                    INK,
                )?;
            }
            self.panel("needle", [0.49, 0.79, 0.36], [0.017, 0.185, 0.014], RED)?;
            for u in [0.269, 0.55] {
                self.disc("knob", [u, 0.415, 0.365], 0.108, 0.12, GOLD)?;
                self.disc("grip", [u, 0.415, 0.426], 0.083, 0.012, INK)?;
                self.panel("pointer", [u, 0.46, 0.437], [0.01, 0.047, 0.01], PALE)?;
            }
            let height = 1.25 + 0.045 * (self.seed % 3) as f32;
            for s in [-1., 1.] {
                self.span(
                    "bracket",
                    [s * 0.48, 1.04, 0.],
                    [s * 0.48, height, 0.],
                    0.034,
                    GOLD,
                )?;
            }
            if self.seed % 3 == 1 {
                self.span(
                    "handle",
                    [-0.52, height, 0.],
                    [0.52, height, 0.],
                    0.047,
                    DARK,
                )?;
                for x in [-0.42, 0.42] {
                    self.span(
                        "collar",
                        [x - 0.019, height, 0.],
                        [x + 0.019, height, 0.],
                        0.052,
                        GOLD,
                    )?;
                }
            } else {
                self.panel(
                    "handle",
                    [0., height + 0.005, 0.],
                    [1.05, 0.083, 0.09],
                    DARK,
                )?;
                if self.seed % 3 == 2 {
                    self.panel("grip", [0., height, 0.], [0.67, 0.099, 0.101], INK)?;
                }
            }
        }
        Ok(())
    }

    fn bird(&mut self, tall: bool, c: &str) -> BleshyResult<()> {
        let ankle = if tall { 0.81 } else { 0.27 };
        let y = ankle + 0.34;
        let h = y + if tall { 0.95 } else { 0.36 };
        for s in [-1., 1.] {
            let x = s * 0.155;
            self.span("shin", [x, 0.037, 0.07], [x, ankle, -0.04], 0.025, GOLD)?;
            self.span("thigh", [x, ankle, -0.04], [x, y, 0.03], 0.044, c)?;
            for t in [-1., 1.] {
                self.span(
                    "toe",
                    [x, 0.03, 0.07],
                    [x + 0.064 * t, 0.022, 0.27],
                    0.021,
                    GOLD,
                )?;
            }
        }
        self.oval("body", [0., y, 0.], [0.39, 0.37, 0.54], c)?;
        self.oval("breast", [0., y - 0.024, 0.236], [0.31, 0.308, 0.342], PALE)?;
        if tall {
            for i in 0..13 {
                let t = i as f32 / 12.;
                self.oval(
                    "ruff",
                    [0., y + t * 0.86, 0.323 - 0.19 * (t * TAU * 0.59).sin()],
                    [0.144 - 0.032 * t, 0.17, 0.15],
                    PALE,
                )?;
            }
        }
        self.oval("head", [0., h, 0.361], [0.286, 0.277, 0.299], c)?;
        for s in [-1., 1.] {
            self.oval(
                "cheek",
                [s * 0.178, h - 0.048, 0.537],
                [0.107, 0.112, 0.109],
                PALE,
            )?;
            self.oval(
                "eye",
                [s * 0.158, h + 0.037, 0.598],
                [0.049, 0.056, 0.047],
                INK,
            )?;
            self.oval(
                "glint",
                [s * 0.158 - 0.012, h + 0.055, 0.642],
                [0.012, 0.012, 0.008],
                PALE,
            )?;
            self.oval(
                "wing",
                [s * 0.337, y + 0.022, -0.112],
                [0.11, 0.212, 0.389],
                BLUE,
            )?;
            for i in 0..4 {
                let t = i as f32;
                let a = Vec3::new(s * 0.38, y + 0.094 - 0.064 * t, -0.13);
                let d = Vec3::new(s * 0.046, -0.061, -0.43 + 0.031 * t);
                let mesh = build_outward_ellipsoid(
                    Vec3::ZERO,
                    Vec3::new(0.062, 0.07, d.length() * 0.57),
                    16,
                    10,
                    "plume",
                    [1.; 4],
                );
                self.put(
                    "plume",
                    mesh,
                    (a + d * 0.5).into(),
                    Quat::from_rotation_arc(Vec3::Z, d.normalize()),
                    if i % 2 == 0 { c } else { BLUE },
                )?;
            }
            self.span(
                "tail",
                [s * 0.082, y, -0.29],
                [s * 0.146, y + 0.17, -0.85],
                0.063,
                INK,
            )?;
        }
        let len = if tall { 0.44 } else { 0.19 };
        self.part(
            "beak",
            P::TruncatedCone {
                bottom_radius: 0.089,
                top_radius: 0.006,
                height: len,
                segments: 12,
                capped: true,
            },
            [0., h - 0.035, 0.608 + len * 0.5],
            Quat::from_rotation_x(TAU / 4.),
            GOLD,
        )
    }
    fn vehicle(&mut self, bus: bool, truck: bool, c: &str) -> BleshyResult<()> {
        let l = if bus { 3.5 } else { 2.76 };
        self.panel("chassis", [0., 0.435, 0.], [l, 0.34, 1.16], c)?;
        self.panel("sill", [0., 0.259, 0.], [l + 0.044, 0.112, 1.18], INK)?;
        let cab = if truck {
            1.1
        } else if bus {
            l
        } else {
            l * 0.7
        };
        let x = if truck { (l - cab) * 0.5 } else { 0. };
        let h = if bus { 0.72 } else { 0.55 };
        self.panel("cabin", [x, 0.57 + h * 0.5, 0.], [cab, h, 1.11], c)?;
        self.panel("roof", [x, 0.59 + h, 0.], [cab + 0.045, 0.105, 1.16], PALE)?;
        for end in [-1., 1.] {
            self.panel(
                "windscreen",
                [x + end * cab * 0.5, 0.595 + h * 0.5, 0.],
                [0.035, h * 0.72, 0.98],
                INK,
            )?;
            for s in [-1., 1.] {
                let ax = end * (l * 0.5 - 0.51);
                self.disc("tire", [ax, 0.282, s * 0.571], 0.282, 0.185, INK)?;
                self.disc("hub", [ax, 0.282, s * 0.678], 0.167, 0.038, PALE)?;
                self.disc("cap", [ax, 0.282, s * 0.706], 0.093, 0.028, c)?;
                for i in 0..5 {
                    let a = i as f32 * TAU / 5.;
                    self.disc(
                        "bolt",
                        [ax + 0.124 * a.cos(), 0.282 + 0.124 * a.sin(), s * 0.703],
                        0.015,
                        0.02,
                        DARK,
                    )?;
                }
                self.panel(
                    "lamp",
                    [l * 0.5 * end, 0.466, s * 0.395],
                    [0.048, 0.111, 0.205],
                    if end > 0. { PALE } else { RED },
                )?;
            }
            let n = if bus {
                6
            } else if truck {
                1
            } else {
                3
            };
            let step = cab / n as f32;
            for i in 0..n {
                let px = x - cab * 0.5 + step * (i as f32 + 0.5);
                self.panel(
                    "glass",
                    [px, 0.591 + h * 0.5, end * 0.555],
                    [step - 0.064, h * 0.73, 0.025],
                    INK,
                )?;
                self.panel(
                    "visor",
                    [px, 0.56 + h * 0.81, end * 0.57],
                    [step - 0.078, 0.043, 0.019],
                    BLUE,
                )?;
            }
            self.panel("stripe", [x, 0.614, end * 0.56], [cab, 0.044, 0.024], PALE)?;
        }
        if truck {
            self.panel(
                "cargo",
                [-0.57, 0.983, 0.],
                [l - cab - 0.085, 1.019, 1.14],
                PALE,
            )?;
            for s in [-1., 1.] {
                for i in 0..8 {
                    self.panel(
                        "flute",
                        [-1.25 + i as f32 * 0.195, 1.02, s * 0.573],
                        [0.047, 0.827, 0.028],
                        WOOD,
                    )?;
                }
            }
        }
        Ok(())
    }
    fn canopy(&mut self, open: bool, c: &str) -> BleshyResult<()> {
        let z = if open { 0.94 } else { 0.19 };
        self.panel(
            "plinth",
            [0., 0.078, 0.],
            [3.24, 0.156, 2. * z + 0.69],
            "#A59B8B",
        )?;
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                let x = s * 1.25;
                let d = t * z;
                self.panel("post", [x, 1.28, d], [0.177, 2.304, 0.177], c)?;
                for y in [0.24, 2.236] {
                    self.panel("capital", [x, y, d], [0.26, 0.156, 0.26], DARK)?;
                    self.panel("gilding", [x, y + 0.084, d], [0.242, 0.028, 0.242], GOLD)?;
                }
                self.span("brace", [x, 1.83, d], [s * 0.76, 2.32, d], 0.068, WOOD)?;
            }
            self.panel("beam", [0., 2.354, z * s], [3.294, 0.18, 0.2], c)?;
            self.panel("lintel", [0., 2.105, z * s], [2.54, 0.074, 0.112], WOOD)?;
        }
        let reach = z + 0.48;
        for t in [-1., 1.] {
            for i in 0..8 {
                let f = (i as f32 + 0.5) / 8.;
                self.panel(
                    "tile_course",
                    [0., 2.52 + reach * (1. - f) * 0.46, t * f * reach],
                    [3.26 + 0.21 * f, 0.109, reach / 8. + 0.05],
                    "#244857",
                )?;
            }
            self.span(
                "eave",
                [-1.78, 2.495, t * reach],
                [1.78, 2.495, t * reach],
                0.075,
                DARK,
            )?;
            self.oval(
                "lantern",
                [t * 0.89, 1.844, z],
                [0.13, 0.199, 0.13],
                "#ED7931",
            )?;
            self.span(
                "hanger",
                [t * 0.89, 1.62, z],
                [t * 0.89, 2.13, z],
                0.037,
                GOLD,
            )?;
        }
        self.span(
            "ridge",
            [-1.79, 2.56 + reach * 0.46, 0.],
            [1.79, 2.56 + reach * 0.46, 0.],
            0.094,
            GOLD,
        )
    }
    fn landscape(
        &mut self,
        pine: bool,
        many: bool,
        fall: bool,
        c: Option<&str>,
    ) -> BleshyResult<()> {
        let n = if many { 7 } else { 1 };
        let r = if many { 2.03 } else { 0.87 };
        self.taper("soil", [0., 0.14, 0.], r * 0.81, r, 0.28, WOOD)?;
        self.taper("moss", [0., 0.299, 0.], r, r * 0.979, 0.067, "#78974D")?;
        for i in 0..n {
            let a = i as f32 * 2.4;
            let d = (i as f32).sqrt() * 0.62;
            let (x, z) = (a.sin() * d, a.cos() * d);
            let h = 1.83 + 0.42 * (a + 0.57).sin();
            self.taper(
                "trunk",
                [x, 0.32 + h * 0.34, z],
                0.104,
                0.043,
                h * 0.68,
                WOOD,
            )?;
            for j in 0..4 {
                let t = j as f32;
                let angle = t * 2.33 + a;
                let col = c.unwrap_or(if fall {
                    [RED, "#EC9131", "#A2341D", "#DAA444"][j]
                } else {
                    ["#1F5546", "#296B52", "#488350", "#76A456"][j]
                });
                if pine {
                    self.taper(
                        "needles",
                        [x, 0.32 + h * (0.45 + t * 0.18), z],
                        (0.32 - 0.046 * t) * h,
                        0.008,
                        h * 0.45,
                        col,
                    )?;
                } else {
                    let p = [
                        x + angle.sin() * 0.274,
                        0.32 + h * (0.58 + 0.086 * t),
                        z + angle.cos() * 0.274,
                    ];
                    self.span("branch", [x, 0.32 + h * 0.33, z], p, 0.04, WOOD)?;
                    self.oval("leaves", p, [0.44, 0.46, 0.44], col)?;
                    for k in 0..3 {
                        let u = angle + k as f32 * 2.08;
                        self.oval(
                            "fruit",
                            [p[0] + 0.38 * u.sin(), p[1] - 0.19, p[2] + 0.38 * u.cos()],
                            [0.056, 0.064, 0.056],
                            if fall { "#E7B349" } else { RED },
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
    fn linkage(&mut self, crane: bool, c: &str) -> BleshyResult<()> {
        self.taper("pedestal", [0., 0.18, 0.], 0.68, 0.49, 0.36, INK)?;
        self.taper("bearing", [0., 0.43, 0.], 0.48, 0.48, 0.14, GOLD)?;
        let pts = [
            [0., 0.646, 0.],
            [-0.47, 1.59, 0.],
            [0.674, 2.053, 0.],
            [1.392, if crane { 2.615 } else { 1.515 }, 0.],
        ];
        for (i, p) in pts.into_iter().enumerate() {
            self.disc("hinge", p, 0.184, 0.411, INK)?;
            for s in [-1., 1.] {
                self.disc("axle", [p[0], p[1], s * 0.217], 0.118, 0.04, c)?;
                self.disc("pin", [p[0], p[1], s * 0.247], 0.057, 0.027, GOLD)?;
            }
            if i > 0 {
                let a = Vec3::from(pts[i - 1]);
                let d = Vec3::from(p) - a;
                self.span("boom", a.into(), p, 0.154, c)?;
                let v = Vec3::new(-d.y, d.x, 0.).normalize() * 0.157;
                self.span(
                    "cylinder",
                    (a + v * 0.48).into(),
                    (a + v + d * 0.63).into(),
                    0.061,
                    INK,
                )?;
                self.span(
                    "piston",
                    (a + v + d * 0.59).into(),
                    (a + v * 0.48 + d).into(),
                    0.036,
                    GOLD,
                )?;
            }
        }
        let tip = pts[3];
        let y = if crane { 0.88 } else { 1.335 };
        self.span(
            "line",
            tip,
            [tip[0], y, 0.],
            if crane { 0.018 } else { 0.087 },
            INK,
        )?;
        for s in [-1., 1.] {
            self.span(
                "jaw",
                [tip[0], y, 0.],
                [tip[0] + s * 0.18, y - 0.11, 0.],
                0.044,
                c,
            )?;
            self.span(
                "finger",
                [tip[0] + s * 0.18, y - 0.11, 0.],
                [tip[0] + s * 0.092, y - 0.306, 0.],
                0.039,
                INK,
            )?;
        }
        Ok(())
    }
}

impl Builder<'_> {
    fn camera(&mut self, c: &str) -> BleshyResult<()> {
        self.panel("leather", [0., 0.49, 0.], [1.58, 0.78, 0.46], c)?;
        for y in [0.08, 0.91] {
            self.panel("alloy", [0., y, 0.], [1.6, 0.14, 0.48], PALE)?;
        }
        self.panel("grip", [-0.63, 0.5, 0.225], [0.28, 0.75, 0.14], INK)?;
        for (r, z, t, col) in [
            (0.38, 0.27, 0.09, GOLD),
            (0.355, 0.4, 0.24, INK),
            (0.31, 0.54, 0.08, "#48515E"),
            (0.26, 0.59, 0.04, INK),
            (0.2, 0.62, 0.02, "#14344D"),
        ] {
            self.disc("objective", [0.09, 0.49, z], r, t, col)?;
        }
        for z in [0.32, 0.35, 0.38, 0.46, 0.49, 0.57, 0.615] {
            self.ring(
                "focus",
                [0.09, 0.49, z],
                if z > 0.6 {
                    0.22
                } else if z > 0.5 {
                    0.31
                } else {
                    0.356
                },
                0.009,
                if z > 0.55 { GOLD } else { "#677381" },
            )?;
        }
        self.oval(
            "reflection",
            [0.03, 0.57, 0.638],
            [0.043, 0.026, 0.006],
            PALE,
        )?;
        self.panel("finder", [0.55, 0.79, 0.25], [0.25, 0.15, 0.05], INK)?;
        self.panel("glass", [0.55, 0.79, 0.28], [0.18, 0.09, 0.02], BLUE)?;
        for x in [-0.56, 0.54] {
            self.taper("dial", [x, 1.03, 0.], 0.135, 0.135, 0.11, INK)?;
            self.taper("cap", [x, 1.09, 0.], 0.11, 0.11, 0.02, GOLD)?;
        }
        self.disc("timer", [-0.36, 0.73, 0.25], 0.045, 0.04, RED)
    }
    fn luminaire(&mut self, tower: bool, c: &str) -> BleshyResult<()> {
        self.taper("plinth", [0., 0.065, 0.], 0.46, 0.4, 0.13, INK)?;
        self.taper("reveal", [0., 0.14, 0.], 0.38, 0.38, 0.025, GOLD)?;
        if tower {
            for i in 0..5 {
                let y = i as f32;
                self.taper(
                    "masonry",
                    [0., 0.3 + y * 0.3, 0.],
                    0.38 - y * 0.03,
                    0.35 - y * 0.03,
                    0.3,
                    if i % 2 == 0 { PALE } else { c },
                )?;
                self.panel(
                    "porthole",
                    [0., 0.3 + y * 0.3, 0.36 - y * 0.03],
                    [0.09, 0.15, 0.04],
                    INK,
                )?;
            }
            self.taper("gallery", [0., 1.69, 0.], 0.39, 0.39, 0.08, INK)?;
            for i in 0..12 {
                let a = i as f32 * TAU / 12.;
                self.taper(
                    "rail",
                    [0.36 * a.sin(), 1.82, 0.36 * a.cos()],
                    0.012,
                    0.012,
                    0.2,
                    INK,
                )?;
            }
            self.taper("lantern", [0., 1.92, 0.], 0.22, 0.22, 0.39, "#FFD996")?;
            self.taper("roof", [0., 2.22, 0.], 0.34, 0.03, 0.24, c)?;
            self.oval("finial", [0., 2.38, 0.], [0.055; 3], GOLD)
        } else {
            for x in [-0.055, 0.055] {
                self.span("lower arm", [x, 0.15, 0.], [x - 0.44, 1., 0.], 0.032, c)?;
                self.span(
                    "upper arm",
                    [x - 0.44, 1., 0.],
                    [x + 0.36, 1.54, 0.],
                    0.032,
                    c,
                )?;
            }
            for (x, y) in [(0., 0.22), (-0.44, 1.), (0.36, 1.54)] {
                self.disc("hinge", [x, y, 0.], 0.1, 0.12, INK)?;
                self.disc("pin", [x, y, 0.07], 0.052, 0.025, GOLD)?;
            }
            self.taper("shade", [0.36, 1.32, 0.], 0.39, 0.135, 0.39, c)?;
            self.taper("hem", [0.36, 1.13, 0.], 0.4, 0.4, 0.036, GOLD)?;
            self.oval("bulb", [0.36, 1.11, 0.], [0.14, 0.13, 0.14], PALE)
        }
    }
    fn casework(&mut self, shelf: bool, round: bool, c: &str) -> BleshyResult<()> {
        let mut legs = Vec::with_capacity(4);
        let foot_height = 0.09;
        let top_height = 0.1;
        for x in [-0.69, 0.69] {
            for z in [-0.32, 0.32] {
                let x = if round { x * 0.72 } else { x };
                let leg = self.post(
                    "leg",
                    Vec3::new(x, foot_height, z),
                    Vec3::new(x * 0.88, 0.84 - top_height * 0.5, z * 0.88),
                    0.055,
                    c,
                )?;
                legs.push(leg);
                self.taper(
                    "foot",
                    [x, foot_height * 0.5, z],
                    0.061,
                    0.061,
                    foot_height,
                    GOLD,
                )?;
                self.attach(self.last_child(), leg, SurfaceSide::NegY)?;
            }
        }
        if round {
            self.taper("top", [0., 0.84, 0.], 0.9, 0.9, top_height, c)?;
        } else {
            self.panel("top", [0., 0.84, 0.], [1.6, top_height, 0.91], c)?;
        }
        let top = self.last_child();
        for leg in legs {
            self.attach(leg, top, SurfaceSide::NegY)?;
        }
        if shelf && !round {
            for x in [-0.75, 0.75] {
                self.panel("upright", [x, 1.47, 0.], [0.09, 1.26, 0.86], c)?;
            }
            for y in [1.45, 2.07] {
                self.panel("shelf", [0., y, 0.], [1.6, 0.08, 0.87], c)?;
            }
            for i in 0..8 {
                let x = -0.62 + i as f32 * 0.115;
                let h = 0.34 + 0.05 * (i % 4) as f32;
                self.panel(
                    "book",
                    [x, 0.89 + h * 0.5, 0.12],
                    [0.105, h, 0.44],
                    [BLUE, RED, INK, PALE][i % 4],
                )?;
                self.panel("spine", [x, 0.98, 0.346], [0.098, 0.015, 0.01], GOLD)?;
            }
            self.oval("vase", [0.42, 1.71, 0.1], [0.17, 0.22, 0.17], BLUE)?;
            self.taper("lip", [0.42, 1.94, 0.1], 0.07, 0.1, 0.13, BLUE)?;
        }
        Ok(())
    }
    fn pet(&mut self, cat: bool, c: &str) -> BleshyResult<()> {
        self.oval("body", [0., 0.51, -0.1], [0.35, 0.48, 0.45], c)?;
        self.oval("bib", [0., 0.48, 0.22], [0.22, 0.33, 0.13], PALE)?;
        self.oval("head", [0., 1.04, 0.14], [0.47, 0.41, 0.4], c)?;
        for s in [-1., 1.] {
            self.taper("ear", [s * 0.3, 1.43, 0.105], 0.18, 0.01, 0.4, c)?;
            self.oval(
                "ear lining",
                [s * 0.3, 1.425, 0.19],
                [0.07, 0.115, 0.027],
                "#C57662",
            )?;
            self.oval("eye", [s * 0.185, 1.09, 0.506], [0.054, 0.073, 0.032], INK)?;
            self.oval("glint", [s * 0.185 - 0.015, 1.115, 0.535], [0.015; 3], PALE)?;
            self.oval("cheek", [s * 0.1, 0.94, 0.5], [0.14, 0.112, 0.095], PALE)?;
            self.oval("paw", [0.19 * s, 0.105, 0.18], [0.135, 0.12, 0.21], PALE)?;
        }
        self.oval("nose", [0., 0.99, 0.599], [0.061, 0.041, 0.038], INK)?;
        self.oval(
            "tail",
            [0.42, 0.35, -0.33],
            [if cat { 0.11 } else { 0.19 }, 0.35, 0.19],
            c,
        )?;
        self.oval("tip", [0.44, 0.64, -0.33], [0.11, 0.15, 0.12], PALE)
    }
}

pub(crate) fn variants(
    scene: &Scene,
    b: &ResourceBudgets,
    version: u8,
    source: &str,
    count: u8,
    mut req: Request,
) -> BleshyResult<(Scene, serde_json::Value, usize)> {
    req.resolve_preset();
    if version != 1
        || !(1..=8).contains(&count)
        || source.trim().is_empty()
        || source.len() > 180
        || req.portrait_path.is_some()
        || req.head_fit.is_some()
        || req.route == Some(Route::Parametric)
    {
        return Err(invalid(
            "Expected v1, provenance, 1 to 8 variants and native inputs",
        ));
    }
    let q = req
        .quality
        .or(scene.scene_quality)
        .or(scene.project_quality)
        .unwrap_or_default();
    let cap = q.limits();
    let start = std::time::Instant::now();
    let bytes = crate::scene_approx_memory_bytes(scene);
    let mut next = scene.clone();
    let seed = req.seed.unwrap_or(42);
    let name = req.name.take().unwrap_or_else(|| "Variant".into());
    let mut total = 0;
    let mut parts = 0;
    let mut rows = Vec::new();
    let mut left = 0.;
    for i in 0..count {
        req.seed = Some(seed.wrapping_add(u32::from(i)));
        req.name = Some(format!("{name}-{}", i + 1));
        let (id, n, t, family, route) = build(&mut next, &req, b)?;
        parts += n;
        total += t;
        if route != "native"
            || total
                > req
                    .max_triangles
                    .unwrap_or(cap.triangles)
                    .min(cap.triangles)
                    .min(b.max_triangles)
            || parts > req.max_parts.unwrap_or(cap.parts).min(cap.parts)
            || crate::scene_approx_memory_bytes(&next).saturating_sub(bytes)
                > req
                    .max_memory_bytes
                    .unwrap_or(cap.memory_bytes)
                    .min(cap.memory_bytes)
            || start.elapsed().as_millis()
                > u128::from(req.max_time_ms.unwrap_or(cap.time_ms).min(cap.time_ms))
        {
            return Err(invalid("Collection exceeds native profile budget"));
        }
        next.update_world_transforms();
        let mut bounds = bleshy_math::Aabb::EMPTY;
        let mut pending = vec![id];
        while let Some(k) = pending.pop() {
            let o = &next.objects[&k];
            pending.extend(o.children.iter().copied());
            if let Some(m) = o.mesh {
                bounds = bounds.union(&next.meshes[&m].render.aabb().transformed(o.world_matrix));
            }
        }
        let mut tf = next.objects[&id].local_transform;
        if i > 0 {
            tf.translation.x = left - bounds.min.x;
        }
        left = bounds.max.x + tf.translation.x + 0.32;
        next.set_transform(id, tf)?;
        let meta = &mut next.objects.get_mut(&id).unwrap().metadata;
        meta.insert("recipe_source".into(), source.into());
        meta.insert("quality".into(), format!("{q:?}").to_lowercase());
        meta.insert("route".into(), route.into());
        rows.push(serde_json::json!({"root_id":id,"family":family,"seed":req.seed,"parts":n,"triangles":t}));
    }
    Ok((
        next,
        serde_json::json!({"variants":rows,"quality":q,"total_triangles":total}),
        total,
    ))
}
