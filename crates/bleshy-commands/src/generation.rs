//! Deterministic, whole-word intent resolution and constrained modular construction.
use bleshy_core::{BleshyError, BleshyResult, ObjectId, ResourceBudgets};
use bleshy_geometry::{
    PrimitiveSpec as P, generate_primitive, organic::build_outward_ellipsoid, validate_mesh,
};
use bleshy_material::{MaterialPresetKind as Kind, build_preset_material};
use bleshy_math::{LinearColor, Quat, Transform, Vec3};
use bleshy_scene::{MeshAsset, Scene};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f32::consts::TAU, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub intent: String,
    pub name: Option<String>,
    pub max_triangles: Option<usize>,
    pub portrait_path: Option<PathBuf>,
    pub head_fit: Option<Box<crate::character::HeadFit>>,
    /// Upper-arm joint span divided by ankle midpoint to head joint distance.
    pub shoulder_ratio: Option<f32>,
    pub color: Option<String>,
    pub scale: Option<f32>,
}
const INK: &str = "#172637";
const GOLD: &str = "#EAB453";
const PALE: &str = "#FFE7BF";
const WOOD: &str = "#915334";
const BLUE: &str = "#287993";
const DARK: &str = "#38292C";
const RED: &str = "#B74632";
struct Builder<'a> {
    scene: &'a mut Scene,
    b: &'a ResourceBudgets,
    root: ObjectId,
    limit: usize,
    name: &'a str,
    count: usize,
    total: usize,
    labels: BTreeMap<String, usize>,
    mats: BTreeMap<String, bleshy_core::MaterialId>,
}
type V = [f32; 3];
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
        let n = self.labels.entry(label.into()).or_default();
        *n += 1;
        let path = format!("{}/{}_{n}", self.name, label);
        let asset = MeshAsset::from_editable(&path, mesh);
        self.total += asset.render.triangle_count();
        self.b.check_triangles(self.total)?;
        if self.total > self.limit {
            return Err(invalid("triangle limit exceeded"));
        }
        let report = validate_mesh(&asset.render, false);
        if !report.valid || report.stats.non_manifold_edges > 0 {
            return Err(invalid(&format!("invalid {path}")));
        }
        let mat = if let Some(&id) = self.mats.get(color) {
            id
        } else {
            let mut m = build_preset_material(if color == GOLD {
                Kind::Gold
            } else {
                Kind::Plastic
            });
            m.base_color = LinearColor::from_hex(color)?;
            m.roughness = if color == GOLD { 0.3 } else { 0.56 };
            let id = self.scene.materials.insert_definition(m);
            self.mats.insert(color.to_string(), id);
            id
        };
        let mesh = self.scene.add_mesh(asset);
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
        self.count += 1;
        Ok(())
    }
    fn part(&mut self, label: &str, spec: P, pos: V, rot: Quat, c: &str) -> BleshyResult<()> {
        let mesh = generate_primitive(&spec, &Default::default(), self.b)?;
        self.put(label, mesh, pos, rot, c)
    }
    fn panel(&mut self, l: &str, p: V, [width, height, depth]: V, c: &str) -> BleshyResult<()> {
        let radius = width.min(height).min(depth) * 0.18;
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
        self.put(
            l,
            build_outward_ellipsoid(Vec3::ZERO, r.into(), 24, 14, l, [1.; 4]),
            p,
            Quat::IDENTITY,
            c,
        )
    }
    fn span(&mut self, l: &str, start: V, end: V, r: f32, c: &str) -> BleshyResult<()> {
        let a = Vec3::from(start);
        let d = Vec3::from(end) - a;
        self.part(
            l,
            P::Cylinder {
                radius: r,
                height: d.length(),
                segments: 20,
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
                major_segments: 40,
                minor_segments: 8,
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
    let limit = q
        .max_triangles
        .unwrap_or(b.max_triangles)
        .min(b.max_triangles);
    if name.trim().is_empty()
        || name.len() > 96
        || scene.find_object_by_name(name).is_some()
        || !(0.01..=100.).contains(&scale)
        || q.intent.len() > 2048
    {
        return Err(invalid("check name, scale and intent length"));
    }
    let prompt = q.intent.to_lowercase();
    let words: Vec<_> = prompt.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |set: &str| set.split_whitespace().any(|x| words.contains(&x));
    let tf = Transform {
        scale: Vec3::splat(scale),
        ..Transform::IDENTITY
    };
    let palette = [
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
    if has("person human botanist courier explorer character woman man adventurer girl boy ranger")
    {
        let mut spec = crate::character::CharacterSpec {
            transform: tf,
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
    let root = scene.create_object(name, None, tf, None, b)?;
    let mut g = Builder {
        scene,
        b,
        root,
        limit,
        name,
        count: 0,
        total: 0,
        labels: BTreeMap::new(),
        mats: BTreeMap::new(),
    };
    let family = if has("seating sofa couch bench chair stool armchair") {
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
    } else if has("radio speaker stereo boombox loudspeaker") {
        g.audio(has("radio boombox"), color.unwrap_or("#873F35"))?;
        "audio"
    } else {
        return Err(invalid(
            "unknown subject. Try a person, bird, vehicle, gate, tree, chair, arm or speaker",
        ));
    };
    Ok((root, g.count, g.total, family, "native"))
}
impl Builder<'_> {
    fn seating(&mut self, seats: usize, back: bool, padded: bool, color: &str) -> BleshyResult<()> {
        let w = seats as f32 * 0.57 + 0.13;
        let frame = if padded { WOOD } else { color };
        self.panel("apron", [0., 0.43, 0.], [w, 0.085, 0.58], frame)?;
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                self.span(
                    "leg",
                    [s * (w * 0.5 - 0.04), 0.01, t * 0.28],
                    [s * (w * 0.5 - 0.10), 0.44, t * 0.20],
                    0.034,
                    frame,
                )?;
                self.span(
                    "foot",
                    [s * (w * 0.5 - 0.04), 0., t * 0.28],
                    [s * (w * 0.5 - 0.034), 0.058, t * 0.27],
                    0.036,
                    GOLD,
                )?;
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
            let count = seats * 5;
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
            for s in [-1., 1.] {
                self.span(
                    "bracket",
                    [s * 0.48, 1.04, 0.],
                    [s * 0.48, 1.25, 0.],
                    0.034,
                    GOLD,
                )?;
            }
            self.panel("handle", [0., 1.255, 0.], [1.05, 0.083, 0.09], DARK)?;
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
                    [RED, "#EC9131", "#A2341D", GOLD][j]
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
                            if fall { GOLD } else { RED },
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
