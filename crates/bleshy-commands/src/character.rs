//! Shared garment geometry for native characters and the optional hm08 example.
use bleshy_core::{BleshyError, BleshyResult, MaterialId, ResourceBudgets};
use bleshy_geometry::{
    Curve3D, loft_profiles, organic::build_outward_ellipsoid, tube_along_curve, validate_mesh,
};
use bleshy_material::{MaterialPresetKind as Kind, build_preset_material};
use bleshy_math::{LinearColor, Transform, Vec3};
use bleshy_mesh::EditableMesh;
use bleshy_scene::{MeshAsset, Scene};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Outfit {
    pub build: f32,
    pub stride: f32,
    pub hem: f32,
    pub cyber: bool,
    pub cargo: bool,
    pub hood: bool,
    pub belt: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub wool: MaterialId,
    pub pants: MaterialId,
    pub skin: MaterialId,
    pub lining: MaterialId,
    pub steel: MaterialId,
    pub frame: MaterialId,
    pub white: MaterialId,
    pub gold: MaterialId,
}

pub fn dressed_body(
    opt: &Outfit,
    palette: Palette,
    b: &ResourceBudgets,
) -> BleshyResult<Vec<(String, EditableMesh, MaterialId)>> {
    if !(-1.0..=1.).contains(&opt.build)
        || !(0.0..=1.).contains(&opt.stride)
        || !(0.0..=0.48).contains(&opt.hem)
    {
        return Err(BleshyError::invalid_param(
            "outfit",
            "build -1..1, stride 0..1, hem 0..0.48",
        ));
    }
    let Palette {
        wool,
        pants,
        skin,
        lining,
        steel,
        frame,
        white,
        gold,
    } = palette;
    let mut parts = Vec::new();
    let mut body = |name: &str, mut mesh: EditableMesh, mat| {
        if opt.stride > 0. {
            let arm = name.starts_with("arm_")
                || name.starts_with("hand_")
                || name.starts_with("servo_")
                || matches!(name, "upper_band" | "cuff");
            let leg = name.starts_with("leg_") || matches!(name, "boot" | "sole" | "cargo_pocket");
            if arm || leg {
                let side = mesh
                    .vertices
                    .iter()
                    .map(|v| v.position.x)
                    .sum::<f32>()
                    .signum();
                for v in &mut mesh.vertices {
                    let p = &mut v.position;
                    if arm {
                        let angle = side * opt.stride * 0.57;
                        let y = p.y - 1.35;
                        let z = p.z;
                        p.z = z * angle.cos() - y * angle.sin();
                        p.y = 1.35 + y * angle.cos() + z * angle.sin();
                    } else {
                        let f = ((0.87 - p.y) / 0.75).clamp(0., 1.);
                        p.z -= side * f * opt.stride * 0.24;
                        if side > 0. {
                            p.y += f * f * opt.stride * 0.13;
                        }
                    }
                }
                bleshy_geometry::sculpt::recompute_normals(&mut mesh);
            }
        }
        parts.push((name.to_owned(), mesh, mat));
    };
    let width = 0.415 + opt.build * 0.055;
    let hip = 0.34 - opt.build * 0.025;
    let fit = if opt.hood { 1.16 } else { 1. };
    let waist = 0.262 + opt.build * 0.036;
    let params = bleshy_geometry::HumanoidBodyParams {
        height: 1.70,
        shoulder_width: width,
        waist_width: waist,
        hip_width: hip,
    };
    for mut part in bleshy_geometry::generate_skeleton_guided_body(&params, b)? {
        let mat = match part.region.as_str() {
            "arms" if opt.cyber && part.name.ends_with("right") => steel,
            "hands" if opt.cyber && part.name.ends_with("right") => frame,
            "legs" => pants,
            "hands" => skin,
            "boots" => frame,
            "torso" => lining,
            _ => wool,
        };
        if part.region == "boots" {
            continue;
        }
        if part.region == "legs" {
            let side = if part.name.ends_with("right") {
                1.
            } else {
                -1.
            };
            let ankle = hip * 0.24 + 0.045 + side * 0.022;
            for v in &mut part.mesh.vertices {
                let p = &mut v.position;
                let sock = ((0.30 - p.y) / 0.16).clamp(0., 1.) * 0.48;
                let loose = if opt.cargo {
                    ((p.y - 0.24) * 5.).clamp(0., 1.) * 0.11
                } else {
                    0.
                };
                p.x += (p.x - side * ankle) * (loose - sock);
                p.z += (p.z + side * 0.085) * (loose - sock);
            }
            bleshy_geometry::sculpt::recompute_normals(&mut part.mesh);
        }
        if part.region == "arms" {
            let mut rings: Vec<Vec<Vec3>> = part
                .mesh
                .vertices
                .chunks_exact(16)
                .map(|r| r.iter().map(|v| v.position).collect())
                .collect();
            for row in &mut rings {
                let center = row.iter().copied().sum::<Vec3>() / 16.;
                for v in row {
                    *v = center + (*v - center) * 1.045;
                }
            }
            let arm_mat = if opt.cyber && part.name.ends_with("right") {
                frame
            } else {
                lining
            };
            for (name, lo, hi) in [("cuff", 0, 1), ("upper_band", 5, 6)] {
                body(
                    name,
                    loft_profiles(&rings[lo..=hi], true, false, b)?,
                    arm_mat,
                );
            }
            if opt.cyber && part.name.ends_with("right") {
                for (i, row) in rings.iter().enumerate().skip(2).take(5) {
                    body(
                        &format!("servo_{i}"),
                        tube_along_curve(
                            &Curve3D::Polyline {
                                points: row.clone(),
                                closed: true,
                            },
                            0.006,
                            6,
                            0.003,
                            true,
                            b,
                        )?,
                        gold,
                    );
                }
            }
        }
        body(&part.name, part.mesh, mat);
    }
    let sections = [
        (
            0.85 - opt.hem,
            hip * 0.53 + opt.hem * 0.27,
            0.133 + opt.hem * 0.17,
        ),
        (0.89, hip * 0.53, 0.13),
        (1.065, waist * 0.54, 0.111),
        (1.235, width * 0.448, 0.131),
        (1.37, width * 0.51, 0.119),
        (1.407, width * 0.42, 0.104),
        (1.449, 0.097, 0.081),
    ];
    let panel = |a: f32, (y, w, d): (f32, f32, f32)| {
        let ripple = 1. + (a * 12.).cos() * 0.024 * ((1.1 - y) * 3.).clamp(0., 1.);
        Vec3::new(a.sin() * w * fit * ripple, y, a.cos() * d * fit * ripple)
    };
    let rings = sections
        .iter()
        .map(|&level| {
            (0..48)
                .map(|i| panel(i as f32 * TAU / 48., level))
                .collect()
        })
        .collect::<Vec<_>>();
    body(
        "tailored_shell",
        loft_profiles(&rings, true, false, b)?,
        wool,
    );
    for side in [-1., 1.] {
        let points = sections
            .iter()
            .enumerate()
            .map(|(i, &level)| {
                let a = side * [0.09, 0.06, 0.07, 0.23, 0.49, 0.63, 0.97][i];
                panel(a, level) + Vec3::Z * 0.003
            })
            .collect();
        body(
            "lapel_binding",
            tube_along_curve(
                &Curve3D::Polyline {
                    points,
                    closed: false,
                },
                0.005,
                6,
                0.003,
                true,
                b,
            )?,
            if opt.belt { gold } else { white },
        );
        if opt.cargo && opt.hem < 0.09 {
            for (y, h, z, mat) in [(0.702, 0.127, 0.098, wool), (0.743, 0.048, 0.122, lining)] {
                let mut pocket =
                    bleshy_geometry::generate_bevelled_panel(0.105, h, 0.048, 0.16, b)?;
                for v in &mut pocket.vertices {
                    v.position += Vec3::new(side * 0.107, y, z - side * 0.017);
                }
                body("cargo_pocket", pocket, mat);
            }
        }
        let ankle = hip * 0.24 + 0.045 + side * 0.022;
        let rings: Vec<Vec<Vec3>> = [
            (0., 0.057, 0.120, 0.045),
            (0.022, 0.061, 0.124, 0.045),
            (0.066, 0.058, 0.111, 0.047),
            (0.104, 0.054, 0.072, 0.004),
            (
                if opt.belt || opt.cargo { 0.243 } else { 0.14 },
                0.061,
                0.074,
                -0.005,
            ),
        ]
        .into_iter()
        .map(|(y, w, d, z)| {
            (0..20)
                .map(|i| {
                    let a = i as f32 * TAU / 20.;
                    Vec3::new(
                        side * ankle + a.sin() * w,
                        y,
                        z - side * 0.085 + a.cos() * d,
                    )
                })
                .collect()
        })
        .collect::<Vec<_>>();
        let rim = rings.last().unwrap().clone();
        body(
            "boot",
            tube_along_curve(
                &Curve3D::Polyline {
                    points: rim,
                    closed: true,
                },
                0.007,
                6,
                0.002,
                true,
                b,
            )?,
            lining,
        );
        body("sole", loft_profiles(&rings[..2], true, true, b)?, lining);
        body(
            "boot",
            loft_profiles(&rings[1..], true, true, b)?,
            if opt.cargo || opt.belt { frame } else { white },
        );
    }
    for level in [1.08, 1.14, 1.20, 1.26, 1.32] {
        let z = if level < 1.235 {
            0.112 + (level - 1.065) * 0.12
        } else {
            0.131 - (level - 1.235) * 0.09
        };
        body(
            "snap",
            build_outward_ellipsoid(
                Vec3::new(0., level, z * fit + 0.001),
                Vec3::new(0.009, 0.009, 0.005),
                10,
                6,
                "snap",
                [1.; 4],
            ),
            if opt.belt { gold } else { steel },
        );
    }
    if opt.hood {
        body(
            "folded_hood",
            build_outward_ellipsoid(
                Vec3::new(0., 1.399, -0.075),
                Vec3::new(0.186, 0.103, 0.123),
                28,
                14,
                "hood",
                [1.; 4],
            ),
            wool,
        );
    }
    let collar: Vec<Vec<Vec3>> = [
        (1.397, 0.129, 0.093),
        (1.446, 0.102, 0.089),
        (1.464, 0.081, 0.078),
        (1.466, 0.046, 0.046),
    ]
    .into_iter()
    .map(|(y, w, d)| {
        (0..32)
            .map(|i| {
                let a = i as f32 * TAU / 32.;
                Vec3::new(w * a.sin(), y, d * a.cos())
            })
            .collect()
    })
    .collect();
    body(
        "knit_collar",
        loft_profiles(&collar, true, false, b)?,
        lining,
    );
    for (y, w, d, thickness, mat) in [
        (
            1.43,
            0.127 * fit,
            0.097 * fit,
            if opt.hood { 0.032 } else { 0.012 },
            lining,
        ),
        (1.04, waist * 0.575 * fit, 0.12 * fit, 0.021, frame),
        (
            0.86 - opt.hem,
            sections[0].1 * fit,
            sections[0].2 * fit,
            0.006,
            lining,
        ),
    ] {
        if y == 1.04 && !opt.belt {
            continue;
        }
        let points = (0..48)
            .map(|i| {
                let a = i as f32 * TAU / 48.;
                Vec3::new(a.sin() * w, y, a.cos() * d)
            })
            .collect();
        body(
            "binding",
            tube_along_curve(
                &Curve3D::Polyline {
                    points,
                    closed: true,
                },
                thickness,
                8,
                0.002,
                true,
                b,
            )?,
            mat,
        );
    }
    if opt.belt {
        body(
            "buckle",
            build_outward_ellipsoid(
                Vec3::new(0., 1.04, 0.137 * fit),
                Vec3::new(0.035, 0.026, 0.009),
                16,
                8,
                "buckle",
                [1.; 4],
            ),
            gold,
        );
    }

    Ok(parts)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadRole {
    Skin,
    Hair,
    Preserve,
}

/// Landmarks in source scene world coordinates. Forward is a direction.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadFit {
    pub neck: Vec3,
    pub crown: Vec3,
    pub forward: Vec3,
    pub roles: std::collections::BTreeMap<String, HeadRole>,
}

impl HeadFit {
    fn basis(&self) -> BleshyResult<(bleshy_math::Mat3, f32)> {
        let up = self.crown - self.neck;
        let right = up.cross(self.forward);
        if !up.is_finite()
            || !right.is_finite()
            || up.length() < 1e-6
            || right.length() < 1e-6
            || self.roles.is_empty()
        {
            return Err(BleshyError::invalid_param(
                "head_fit",
                "provide separate neck and crown, nonparallel forward and selected parts",
            ));
        }
        let y = up.normalize();
        let x = right.normalize();
        Ok((
            bleshy_math::Mat3::from_cols(x, y, x.cross(y)).transpose(),
            up.length(),
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CharacterSpec {
    pub outfit: Outfit,
    pub portrait_path: Option<std::path::PathBuf>,
    pub head_fit: Option<Box<HeadFit>>,
    pub stylization: f32,
    pub hair_length: f32,
    pub twin_buns: bool,
    pub glasses: bool,
    pub hair: String,
    pub coat: String,
    pub skin: String,
    pub transform: Transform,
}

impl Default for CharacterSpec {
    fn default() -> Self {
        Self {
            outfit: Outfit::default(),
            portrait_path: None,
            head_fit: None,
            stylization: 0.7,
            hair_length: 0.23,
            twin_buns: false,
            glasses: false,
            hair: "#57313D".into(),
            coat: "#23546C".into(),
            skin: "#ECBA9B".into(),
            transform: Transform::IDENTITY,
        }
    }
}

pub(crate) fn build(
    scene: &mut Scene,
    name: &str,
    spec: &CharacterSpec,
    b: &ResourceBudgets,
) -> BleshyResult<(bleshy_core::ObjectId, usize, usize)> {
    if name.trim().is_empty() || name.len() > 96 || scene.find_object_by_name(name).is_some() {
        return Err(BleshyError::invalid_param(
            "name",
            "use a new nonempty name up to 96 bytes",
        ));
    }
    if !(0.0..=1.).contains(&spec.stylization) || !(0.08..=0.44).contains(&spec.hair_length) {
        return Err(BleshyError::invalid_param(
            "character",
            "stylization 0..1, hair_length 0.08..0.44",
        ));
    }
    let mut material = |kind, hex: &str| -> BleshyResult<MaterialId> {
        let mut m = build_preset_material(kind);
        m.base_color = LinearColor::from_hex(hex)
            .map_err(|_| BleshyError::invalid_param("color", "expected RGB hex"))?;
        Ok(scene.materials.insert_definition(m))
    };
    let palette = Palette {
        wool: material(Kind::Cotton, &spec.coat)?,
        pants: material(Kind::Denim, "#2D3044")?,
        skin: material(Kind::Cotton, &spec.skin)?,
        lining: material(Kind::Cotton, "#192536")?,
        steel: material(Kind::PolishedSteel, "#91B5C6")?,
        frame: material(Kind::Plastic, "#201A21")?,
        white: material(Kind::Cotton, "#FFF3E1")?,
        gold: material(Kind::Gold, "#EBBA61")?,
    };
    let mut fibers = build_preset_material(Kind::Cotton);
    fibers.double_sided = true;
    fibers.base_color = LinearColor::from_hex(&spec.hair)?;
    let hair = scene.materials.insert_definition(fibers);
    let mut parts = dressed_body(&spec.outfit, palette, b)?;
    if spec.head_fit.is_some() && spec.portrait_path.is_none() {
        return Err(BleshyError::invalid_param(
            "portrait_path",
            "missing source for head_fit",
        ));
    }
    if let Some(path) = &spec.portrait_path {
        bleshy_io::validate_safe_path(path)?;
        let mut source = bleshy_io::load_native_scene(path, b)?;
        source.update_world_transforms();
        let basis = spec.head_fit.as_deref().map(HeadFit::basis).transpose()?;
        if let Some(fit) = &spec.head_fit {
            for key in fit.roles.keys() {
                if source.find_object_by_name(key).is_none() {
                    return Err(BleshyError::invalid_param("head_fit", "unknown part name"));
                }
            }
        }
        let invalid = || {
            BleshyError::invalid_param(
                "portrait_path",
                "expected a compatible editable bust or explicit head_fit roles and landmarks",
            )
        };
        let mut face_count = 0;
        let mut heads: Vec<_> = source.objects.values().collect();
        heads.sort_by_key(|obj| obj.name.as_str());
        for obj in heads {
            let label = obj.name.as_str();
            let role = if let Some(fit) = &spec.head_fit {
                let Some(role) = fit.roles.get(label) else {
                    continue;
                };
                *role
            } else {
                match label {
                    "hm08_face" => HeadRole::Skin,
                    "swept_bob" => HeadRole::Hair,
                    s if s.starts_with("wisp") => HeadRole::Hair,
                    "sclera" | "iris" | "lashes" | "brow" | "bridge" | "temple" | "eyewire"
                    | "mouth_interior" => HeadRole::Preserve,
                    _ => continue,
                }
            };
            let det = obj.world_matrix.determinant();
            if !det.is_finite() || det <= 0. {
                return Err(invalid());
            }
            let mat = match role {
                HeadRole::Skin => {
                    face_count += 1;
                    palette.skin
                }
                HeadRole::Hair => hair,
                HeadRole::Preserve => {
                    let id = *obj.material_overrides.get(&0).ok_or_else(invalid)?;
                    scene
                        .materials
                        .insert_definition(source.materials.resolve(id)?)
                }
            };
            let mut mesh = source
                .meshes
                .get(&obj.mesh.ok_or_else(invalid)?)
                .and_then(|m| m.editable.as_deref())
                .ok_or_else(invalid)?
                .clone();
            let scale = 0.102 + 0.025 * spec.stylization;
            for v in &mut mesh.vertices {
                let p = &mut v.position;
                *p = obj.world_matrix.transform_point3(*p);
                if let (Some(fit), Some((basis, height))) = (&spec.head_fit, basis) {
                    *p = Vec3::Y * 1.44
                        + basis * (*p - fit.neck) * ((0.27 + 0.06 * spec.stylization) / height);
                    continue;
                }
                if mat == hair && p.y < 7.39 {
                    p.y = 7.39 + (p.y - 7.39) * spec.hair_length / 0.23;
                }
                *p = Vec3::Y * 1.44 + (*p - Vec3::new(0., 5.95, 0.35)) * scale;
            }
            if mat == hair || basis.is_some() || obj.local_transform != Transform::IDENTITY {
                bleshy_geometry::sculpt::recompute_normals(&mut mesh);
            }
            parts.push((label.to_string(), mesh, mat));
        }
        if face_count == 0 || (basis.is_none() && face_count != 1) {
            return Err(invalid());
        }
    } else {
        let h = 0.228 + 0.056 * spec.stylization;
        let head = bleshy_geometry::AnatomicalHeadParams {
            head_height: h,
            stylization: spec.stylization,
            jaw_taper: 0.79 + 0.13 * spec.outfit.build,
            iris_color_hex: "#37625D".into(),
            chin_sharpness: 0.94,
            nose_prominence: 0.019,
            lip_fullness: 0.006,
            eye_scale: 1.09 + 0.12 * spec.stylization,
            ..Default::default()
        };
        let chin = 1.485;
        for mut p in bleshy_geometry::generate_stylised_head(&head, b)? {
            let mat = match p.region.as_str() {
                "eyes" | "iris" => palette.white,
                "eyelids" | "brows" => palette.frame,
                _ => palette.skin,
            };
            for v in &mut p.mesh.vertices {
                if p.region == "neck" {
                    let scale = (1.0 + v.position.y / h).clamp(0.56, 1.0);
                    v.position.x *= scale;
                    v.position.z *= scale;
                }
                // Move the mouth and facial surface together, preserving their contact.
                let pos = &mut v.position;
                let q = *pos / h;
                let lower = ((0.49 - q.y) / 0.5).clamp(0., 1.);
                let front = (q.z * 4.).clamp(0., 1.);
                pos.y += chin + h * lower * 0.102;
                pos.z += h * lower * lower * 0.145 * front;
                if matches!(p.region.as_str(), "eyes" | "iris" | "eyelids" | "brows") {
                    let dx = q.x.abs() - (0.2675 + spec.stylization * 0.0685) * 0.5;
                    pos.y += h * (0.027 * dx - (q.y - 0.51) * 0.18);
                    if p.region == "brows" {
                        pos.y += h * (q.x.signum() * 0.008 - 0.011 - 0.083 * dx);
                        pos.z += h * 0.014;
                    }
                }
                if p.region == "face" {
                    let shade = (-((q.y - 0.38) / 0.025).powi(2)
                        - ((q.x.abs() - 0.029) / 0.031).powi(2))
                    .exp()
                        * front;
                    for channel in &mut v.color[..3] {
                        *channel *= 1. - 0.55 * shade;
                    }
                    let blush = (-((q.x.abs() - 0.23) / 0.109).powi(2)
                        - ((q.y - 0.409) / 0.065).powi(2))
                    .exp()
                        * front;
                    let shadow = (-((q.x.abs() - 0.16) / 0.125).powi(2)
                        - ((q.y - 0.57) / 0.065).powi(2))
                    .exp()
                        * front;
                    v.color[0] *= 1. - 0.28 * shadow;
                    v.color[1] *= 1. - 0.38 * shadow - 0.35 * blush;
                    v.color[2] *= 1. - 0.29 * shadow - 0.24 * blush;
                }
            }
            bleshy_geometry::sculpt::recompute_normals(&mut p.mesh);
            parts.push((p.name, p.mesh, mat));
        }
        let frame = palette.frame;
        for side in [-1., 1.] {
            let point = |x, y, z| Vec3::new(side * x * h, chin + y * h, z * h);
            if spec.twin_buns {
                for (label, y, r, mat) in [
                    ("hair_tie", 0.86, 0.175, palette.gold),
                    ("coiled_bun", 0.97, 0.205, hair),
                ] {
                    let mesh = build_outward_ellipsoid(
                        point(0.42, y, -0.12),
                        Vec3::new(r, r * 0.91, r) * h,
                        24,
                        14,
                        label,
                        [1.; 4],
                    );
                    parts.push((label.into(), mesh, mat));
                }
            }
            if spec.glasses {
                let x = 0.14 + 0.03 * spec.stylization;
                let points = (0..32)
                    .map(|i| {
                        let a = TAU * i as f32 / 32.;
                        point(
                            x + 0.14 * a.cos(),
                            0.51 + 0.117 * a.sin(),
                            0.525 - 0.036 * a.cos(),
                        )
                    })
                    .collect();
                let mesh = tube_along_curve(
                    &Curve3D::Polyline {
                        points,
                        closed: true,
                    },
                    0.003,
                    8,
                    0.001,
                    true,
                    b,
                )?;
                parts.push(("eyewire".into(), mesh, frame));
                let points = vec![
                    point(x + 0.14, 0.51, 0.489),
                    point(0.406, 0.53, 0.29),
                    point(0.435, 0.51, 0.),
                ];
                parts.push((
                    "temple".into(),
                    tube_along_curve(
                        &Curve3D::Polyline {
                            points,
                            closed: false,
                        },
                        0.003,
                        8,
                        0.001,
                        true,
                        b,
                    )?,
                    frame,
                ));
            }
        }
        if spec.glasses {
            let points = vec![
                Vec3::new(-0.033 * h, chin + 0.51 * h, 0.56 * h),
                Vec3::new(0., chin + 0.53 * h, 0.57 * h),
                Vec3::new(0.033 * h, chin + 0.51 * h, 0.56 * h),
            ];
            parts.push((
                "bridge".into(),
                tube_along_curve(
                    &Curve3D::Polyline {
                        points,
                        closed: false,
                    },
                    0.003,
                    8,
                    0.001,
                    true,
                    b,
                )?,
                frame,
            ));
        }
        parts.push(("swept_hair".into(), swept_hair(chin, h, spec, b)?, hair));
    }
    let root = scene.create_object(name, None, spec.transform, None, b)?;
    let count = parts.len();
    let mut total = 0;
    let mut names = std::collections::BTreeMap::new();
    for (label, mesh, mat) in parts {
        let index = names.entry(label.clone()).or_insert(0);
        *index += 1;
        let part = if *index == 1 {
            format!("{name}/{label}")
        } else {
            format!("{name}/{label}_{index}")
        };
        let asset = MeshAsset::from_editable(&part, mesh);
        total += asset.render.triangle_count();
        b.check_triangles(total)?;
        let report = validate_mesh(&asset.render, false);
        if !report.valid || report.stats.non_manifold_edges != 0 {
            return Err(BleshyError::invalid_param(
                "character",
                format!("invalid mesh {part}"),
            ));
        }
        let mesh_id = scene.add_mesh(asset);
        let id = scene.create_object(part, Some(mesh_id), Transform::IDENTITY, Some(root), b)?;
        scene.assign_material(id, 0, mat)?;
    }
    Ok((root, count, total))
}

/// Swept crown, parted fringe and hanging back share a single hairline.
fn swept_hair(
    chin: f32,
    h: f32,
    spec: &CharacterSpec,
    b: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    const N: usize = 144;
    let mut rings = Vec::new();
    let mut colors = Vec::new();
    for j in (1..=32).rev() {
        let t = j as f32 / 32.;
        let mut ring = Vec::new();
        for i in 0..N {
            let a = TAU * i as f32 / N as f32;
            let front = ((a.cos() - 0.28) / 0.30).clamp(0., 1.);
            let front = front * front * (3. - 2. * front);
            let split = a.sin() + 0.32 * spec.outfit.build;
            let strand = (15. * a + 0.6 * (5. * a).sin()).cos();
            let fringe = 1.058 + 0.133 * (a * 4.).sin() - 0.32 * (-split * split / 0.043).exp()
                + 0.07 * strand;
            let back =
                TAU / 4. + spec.hair_length / (0.56 * h) + 0.11 * (a * 7.).cos() + 0.09 * strand;
            let arc = t * (back + (fringe - back) * front);
            let phi = arc.min(TAU / 4.);
            let drop = arc - phi;
            let angle = a - 0.46 * (1. - t) * (1. - 0.72 * a.sin());
            let volume = phi.sin() * (1. + 0.024 * strand * t + 0.039 * (drop * 3.7).sin());
            ring.push(
                Vec3::Y * chin
                    + h * Vec3::new(
                        0.48 * volume * angle.sin() - 0.035 * phi.cos(),
                        0.51 + 0.59 * phi.cos() - drop * 0.56,
                        0.52 * volume * angle.cos() - 0.01,
                    ),
            );
            let light = 0.68 + t * (0.18 + 0.15 * strand + 0.08 * (37. * a).cos());
            colors.push([light, light, light, 1.]);
        }
        rings.push(ring);
    }
    let mut mesh = loft_profiles(&rings, true, false, b)?;
    let top = mesh.add_vertex(bleshy_mesh::EditVertex::new(Vec3::new(
        -0.035 * h,
        chin + 1.10 * h,
        -0.01 * h,
    )));
    for i in 0..N {
        mesh.add_face(bleshy_mesh::EditFace::new(vec![
            (31 * N + i) as u32,
            (31 * N + (i + 1) % N) as u32,
            top,
        ]));
    }
    for (v, color) in mesh.vertices.iter_mut().zip(colors) {
        v.color = color;
    }
    bleshy_geometry::sculpt::recompute_normals(&mut mesh);
    Ok(mesh)
}
