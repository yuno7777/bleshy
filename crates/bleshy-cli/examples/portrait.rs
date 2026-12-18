#![forbid(unsafe_code)]
use bleshy_math::Vec3;

#[test]
fn jaw_changes_without_displacing_eyes() {
    let jaw = Vec3::new(0.46, 6.5, 1.);
    assert!(shape(jaw, 1.).x > shape(jaw, -1.).x + 0.055);
    let eye = Vec3::new(0.308, 7.284, 1.245);
    assert!((shape(eye, 1.) - eye).length() < 0.001);
}
use bleshy_core::{QualityPreset, ResourceBudgets};
use bleshy_geometry::{
    Curve3D, loft_profiles,
    organic::{build_outward_ellipsoid, build_outward_iris_disc},
    tube_along_curve, validate_mesh,
};
use bleshy_material::{MaterialPresetKind as Kind, build_preset_material};
use bleshy_math::{LinearColor, Transform};
use bleshy_mesh::EditableMesh;
use bleshy_render::{RenderBackend, RenderConfig, RenderPassKind, UnifiedRenderer};
use bleshy_scene::{CameraProjection, LightingPreset, Scene};
use bleshy_testkit::stress_assets::add_obj;
use clap::Parser;
use std::{f32::consts::TAU, fs, path::Path};

#[derive(Parser, Debug)]
struct Options {
    #[arg(long, default_value_t = 0.)]
    build: f32,
    #[arg(long, default_value_t = 0.6)]
    length: f32,
    #[arg(long, default_value = "#39212C")]
    hair: String,
    #[arg(long, default_value = "#184453")]
    coat: String,
    #[arg(long)]
    cpu: bool,
    #[arg(long)]
    straight: bool,
    #[arg(long, conflicts_with = "straight")]
    layered: bool,
    #[arg(long)]
    glasses: bool,
    #[arg(long)]
    full: bool,
    #[arg(long, default_value_t = 0.)]
    stride: f32,
    #[arg(long)]
    hood: bool,
    #[arg(long)]
    cyber: bool,
    #[arg(long)]
    cargo: bool,
    #[arg(long)]
    belt: bool,
    #[arg(long, default_value_t = 0.)]
    hem: f32,
    #[arg(long, default_value_t = 0.42)]
    stylize: f32,
    #[arg(long, default_value = "#252637")]
    trousers: String,
    #[arg(long)]
    out: std::path::PathBuf,
}

fn shape(mut p: Vec3, build: f32) -> Vec3 {
    let lower = ((7.15 - p.y) / 0.65).clamp(0., 1.);
    p.x *= 1. + build * lower * 0.11;
    p.y -= lower * 0.055 * build;
    p.z += build
        * (0.045 * lower + 0.055 * (-((p.y - 7.0) / 0.19).powi(2) - (p.x / 0.14).powi(2)).exp());
    p
}

fn foundation(
    path: &Path,
    b: &ResourceBudgets,
    build: f32,
) -> Result<EditableMesh, Box<dyn std::error::Error>> {
    if path.metadata()?.len() != 1749303 {
        return Err("expected pinned hm08 OBJ".into());
    }
    let model = bleshy_io::import_obj(path, b)?;
    let src = EditableMesh::from_render_mesh(&model);
    let mut head = EditableMesh::empty();
    let mut map = std::collections::HashMap::new();
    for mut f in src.faces {
        if f.region != "body"
            || f.vertices
                .iter()
                .any(|&i| src.vertices[i as usize].position.y < 5.88)
        {
            continue;
        }
        for i in &mut f.vertices {
            *i = *map.entry(*i).or_insert_with(|| {
                let mut v = src.vertices[*i as usize].clone();
                let p = v.position;
                let arch = 6.591 + 0.004 * (p.x / 0.22).powi(2);
                let lip = (-((p.y - arch) / 0.094).powi(4) - (p.x / 0.232).powi(6)).exp()
                    * (p.z - 1.28).clamp(0., 0.2)
                    * 5.;
                let blush =
                    (-((p.y - 6.99) / 0.19).powi(2) - ((p.x.abs() - 0.45) / 0.24).powi(2)).exp();
                let socket =
                    (-((p.y - 7.365) / 0.098).powi(2) - ((p.x.abs() - 0.33) / 0.21).powi(2)).exp();
                let nostril =
                    (-((p.y - 6.857) / 0.05).powi(2) - ((p.x.abs() - 0.092) / 0.057).powi(2)).exp();
                let shade = 1. - 0.48 * socket - 0.66 * nostril;
                v.color = [
                    (1. - 0.32 * lip) * shade,
                    (1. - 0.69 * lip - 0.21 * blush) * shade,
                    (1. - 0.53 * lip - 0.13 * blush) * shade,
                    1.,
                ];
                v.position = shape(p, build);
                let center = 6.611 - 0.032 * (p.x / 0.225).powi(2);
                let relax = (-(p.x / 0.173).powi(4) - ((p.y - center) / 0.15).powi(2)).exp()
                    * ((p.z - 1.34) / 0.14).clamp(0., 1.);
                v.position.y += 0.021 * relax * ((p.y - center) * 160.).tanh();
                v.position.z += 0.015 * lip;
                v.normal = None;
                head.add_vertex(v)
            });
        }
        head.add_face(f);
    }
    if head.faces.is_empty() {
        return Err("missing hm08 head surface".into());
    }
    bleshy_geometry::sculpt::recompute_normals(&mut head);
    Ok(head)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let opt = Options::parse();
    if !(-1.0..=1.).contains(&opt.build) || !(0.0..=2.).contains(&opt.length) {
        return Err("use build -1..1 and length 0..2".into());
    }
    if !(0.0..=0.48).contains(&opt.hem) || !(0.0..=1.).contains(&opt.stylize) {
        return Err("hem 0..0.48, stylize 0..1".into());
    }
    for hex in [&opt.coat, &opt.hair, &opt.trousers] {
        LinearColor::from_hex(hex).map_err(|_| "invalid color")?;
    }
    if !(0.0..=1.).contains(&opt.stride) {
        return Err("stride must be in 0..1".into());
    }
    let b = ResourceBudgets::default();
    let mut scene = Scene::new("CC0 hm08 derived portrait");
    scene.apply_lighting_preset(LightingPreset::SoftPortrait);
    let path = Path::new(
        "out/m5-references/8e761e6624b8f54536409135d1636da63b32486a90d4897f84e121d144f6fb4c.obj",
    );
    let mut material = |kind, hex: &str| {
        let mut m = build_preset_material(kind);
        m.base_color = LinearColor::from_hex(hex).expect("use RGB hex");
        m.double_sided = true;
        scene.materials.insert_definition(m)
    };
    let skin = material(Kind::Cotton, "#C68D74");
    let wool = material(Kind::Cotton, &opt.coat);
    let lining = material(Kind::Cotton, "#132539");
    let hair = material(Kind::Cotton, &opt.hair);
    let white = material(Kind::Cotton, "#C3AFA3");
    let frame = material(Kind::Plastic, "#271C25");
    let gold = material(Kind::Gold, "#E9B35C");
    let pants = material(Kind::Denim, &opt.trousers);
    let steel = material(Kind::PolishedSteel, "#79889D");
    let head_scale = 0.102 + opt.stylize * 0.025;
    let neck = Vec3::new(0., 5.95, 0.35);
    let mount = Vec3::Y * 1.44;
    let mut total = 0;
    let mut defects = Vec::new();
    let mut insert = |name: &str, mut mesh: EditableMesh, mat| {
        // Warp the eye opening, globe, lash and frame in one continuous field.
        if matches!(
            name,
            "hm08_face"
                | "sclera"
                | "iris"
                | "lashes"
                | "brow"
                | "eyewire"
                | "temple"
                | "bridge"
                | "mouth_interior"
        ) {
            for v in &mut mesh.vertices {
                let p = &mut v.position;
                let center = Vec3::new(p.x.signum() * 0.308, 7.284, 1.249);
                let d = *p - center;
                let weight =
                    (-(d.x / 0.29).powi(4) - (d.y / 0.24).powi(4) - ((p.z - 1.32) / 0.56).powi(4))
                        .exp();
                let style = opt.stylize;
                let factor = (0.35 + style * 0.65) * weight * (p.x.abs() / 0.165).min(1.);
                p.y += d.y * factor * 0.61;
                p.x += d.x * factor * 0.43;
                p.z += d.z * factor * 0.24;
                let cheek = (-(d.x / 0.36).powi(2) - ((p.y - 6.93) / 0.35).powi(2)).exp();
                p.x *= 1. + 0.062 * opt.build * cheek;
                let smile =
                    (-(p.x.abs() - 0.19).powi(2) / 0.009 - ((p.y - 6.56) / 0.19).powi(2)).exp();
                p.y += (0.045 * style + 0.006 * p.x.signum()) * smile;
                // Compress midface and round the chin. Keep eye accessories in the same field.
                let lower = ((7.26 - p.y) / 0.85).clamp(0., 1.);
                let front = ((p.z - 0.61) / 0.6).clamp(0., 1.);
                let nose = (-((p.y - 6.94) / 0.22).powi(2) - (p.x / 0.19).powi(2)).exp() * front;
                p.x *= 1. - (0.11 + 0.19 * style) * nose - 0.075 * lower * front;
                p.z -= (0.024 + 0.088 * style) * nose + 0.036 * lower * front;
                p.y += lower * (0.044 + style * 0.143) * front
                    + d.x * p.x.signum() * (0.10 - 0.06 * opt.build) * weight;
                p.y -= 0.049 * front * (-((p.y - 7.53) / 0.145).powi(2)).exp();
            }
            bleshy_geometry::sculpt::recompute_normals(&mut mesh);
        }
        let rm = mesh.to_render_mesh();
        let report = validate_mesh(&rm, false);
        if !report.valid {
            defects.push((name.to_owned(), report.defects));
        }
        total += rm.triangle_count();
        let tf = if opt.full {
            Transform {
                translation: mount - neck * head_scale,
                scale: Vec3::splat(head_scale),
                ..Default::default()
            }
        } else {
            Transform::IDENTITY
        };
        add_obj(&mut scene, name, mesh, tf, mat, &b);
    };
    if opt.glasses {
        for side in [-1., 1.] {
            let contour = (0..48)
                .map(|i| {
                    let a = TAU * i as f32 / 48.;
                    let u = a.cos();
                    let v = a.sin();
                    Vec3::new(
                        side * (0.342 + 0.253 * u),
                        7.265 + 0.205 * v * (1. + 0.08 * v),
                        1.606 - 0.06 * u,
                    )
                })
                .collect();
            insert(
                "eyewire",
                tube_along_curve(
                    &Curve3D::Polyline {
                        points: contour,
                        closed: true,
                    },
                    0.015,
                    8,
                    0.004,
                    true,
                    &b,
                )?,
                frame,
            );
            let arm = vec![
                Vec3::new(side * 0.587, 7.31, 1.55),
                Vec3::new(side * 0.695, 7.31, 1.504),
                Vec3::new(side * 0.789, 7.29, 0.75),
                Vec3::new(side * 0.8, 7.22, 0.44),
            ];
            insert(
                "temple",
                tube_along_curve(
                    &Curve3D::CatmullRom {
                        points: arm,
                        closed: false,
                        tension: 0.2,
                    },
                    0.014,
                    8,
                    0.003,
                    true,
                    &b,
                )?,
                gold,
            );
        }
        let bridge = vec![
            Vec3::new(-0.10, 7.30, 1.662),
            Vec3::new(0., 7.329, 1.685),
            Vec3::new(0.10, 7.30, 1.662),
        ];
        insert(
            "bridge",
            tube_along_curve(
                &Curve3D::CatmullRom {
                    points: bridge,
                    closed: false,
                    tension: 0.2,
                },
                0.014,
                8,
                0.003,
                true,
                &b,
            )?,
            frame,
        );
    }
    let head = foundation(path, &b, opt.build)?;
    let depth = |x: f32, y: f32| {
        let mut z = 0_f32;
        for f in &head.faces {
            let p = |k: usize| head.vertices[f.vertices[k] as usize].position;
            let a = p(0);
            let u = p(1) - a;
            let v = p(2) - a;
            let d = bleshy_math::Vec2::new(x, y) - a.truncate();
            let det = u.truncate().perp_dot(v.truncate());
            let l = d.perp_dot(v.truncate()) / det;
            let m = u.truncate().perp_dot(d) / det;
            if l >= -0.0001 && m >= -0.0001 && l + m <= 1.0001 {
                z = z.max(a.z + l * u.z + m * v.z);
            }
        }
        z
    };
    for sign in [-1., 1.] {
        let x = sign * 0.30775;
        insert(
            "sclera",
            build_outward_ellipsoid(
                Vec3::new(x, 7.284, 1.249),
                Vec3::splat(0.153),
                24,
                16,
                "eye",
                [1.; 4],
            ),
            white,
        );
        let rgb = LinearColor::rgb;
        insert(
            "iris",
            build_outward_iris_disc(
                Vec3::new(x - sign * 0.004, 7.292, 1.391),
                0.064 + 0.009 * opt.stylize,
                0.061 + 0.006 * opt.stylize,
                0.024,
                28,
                12,
                rgb(0.01, 0.04, 0.05),
                rgb(0.14, 0.058, 0.032),
                rgb(0.29, 0.125, 0.055),
                rgb(0.003, 0.005, 0.01),
            ),
            white,
        );
        let lid = (0..=20)
            .map(|k| {
                let t = k as f32 / 20.;
                let x = sign * (0.181 + 0.29 * t);
                let y = 7.274 + 0.062 * (std::f32::consts::PI * t).sin() + 0.012 * t;
                let z = depth(x, y).max(
                    1.249
                        + (0.153_f32.powi(2) - (x.abs() - 0.308).powi(2) - (y - 7.284).powi(2))
                            .max(0.)
                            .sqrt(),
                );
                Vec3::new(x, y, z + 0.006)
            })
            .collect();
        insert(
            "lashes",
            tube_along_curve(
                &Curve3D::Polyline {
                    points: lid,
                    closed: false,
                },
                0.008,
                6,
                0.003,
                true,
                &b,
            )?,
            frame,
        );
        for row in 0..3 {
            let points = (0..=18)
                .map(|i| {
                    let t = i as f32 / 18.;
                    let x = sign * (0.134 + t * 0.392);
                    let y = 7.45
                        + (0.046 - 0.022 * opt.build) * (t * 3.2).sin()
                        + (0.012 + 0.026 * opt.build) * t
                        + row as f32 * 0.017 * (1. - t)
                        + 0.012 * sign * (1. - t);
                    Vec3::new(x, y, depth(x, y) + 0.005)
                })
                .collect();
            insert(
                "brow",
                tube_along_curve(
                    &Curve3D::Polyline {
                        points,
                        closed: false,
                    },
                    0.011,
                    6,
                    0.003,
                    true,
                    &b,
                )?,
                frame,
            );
        }
    }
    insert("hm08_face", head, skin);
    insert(
        "mouth_interior",
        build_outward_ellipsoid(
            Vec3::new(0., 6.565 - 0.05 * opt.build, 1.40 + 0.04 * opt.build),
            Vec3::new(0.204, 0.065, 0.041),
            16,
            8,
            "inner",
            [0.12, 0.04, 0.05, 1.],
        ),
        lining,
    );
    if !opt.full {
        for (name, mat, levels) in [
            (
                "coat",
                wool,
                vec![
                    (4.8, 2.15, 1.07),
                    (5.13, 2.12, 1.04),
                    (5.44, 1.87, 0.91),
                    (5.58, 1.61, 0.8),
                    (5.74, 0.91, 0.66),
                    (5.92, 0.64, 0.58),
                ],
            ),
            (
                "stand_collar",
                lining,
                vec![
                    (5.65, 0.88, 0.77),
                    (5.84, 0.77, 0.68),
                    (6.12, 0.62, 0.55),
                    (6.17, 0.635, 0.56),
                    (6.17, 0.59, 0.52),
                    (6.04, 0.57, 0.50),
                ],
            ),
        ] {
            let profiles: Vec<Vec<Vec3>> = levels
                .into_iter()
                .map(|(y, rx, rz)| {
                    (0..48)
                        .map(|i| {
                            let a = TAU * i as f32 / 48.;
                            Vec3::new(rx * a.sin(), y - 0.12 * a.cos(), 0.24 + rz * a.cos())
                        })
                        .collect()
                })
                .collect();
            insert(name, loft_profiles(&profiles, true, false, &b)?, mat);
        }
        for (height, width, depth) in [(6.13, 0.631, 0.565), (5.90, 0.747, 0.654)] {
            let points = (0..48)
                .map(|i| {
                    let a = TAU * i as f32 / 48.;
                    Vec3::new(
                        width * a.sin(),
                        height - 0.12 * a.cos(),
                        0.24 + depth * a.cos(),
                    )
                })
                .collect();
            insert(
                "collar_braid",
                tube_along_curve(
                    &Curve3D::Polyline {
                        points,
                        closed: true,
                    },
                    0.014,
                    6,
                    0.006,
                    true,
                    &b,
                )?,
                gold,
            );
        }
        for (y, z) in [(5.78, 0.91), (5.49, 1.04), (5.22, 1.224), (4.96, 1.291)] {
            insert(
                "brass_stud",
                build_outward_ellipsoid(
                    Vec3::new(0., y, z),
                    Vec3::new(0.056, 0.056, 0.036),
                    12,
                    8,
                    "stud",
                    [1.; 4],
                ),
                gold,
            );
        }
    }
    // A continuous bob with a side part. Angular displacement follows
    // growth direction so the highlights travel with the waves.
    let coiffure = |a: f32, t: f32| {
        let front = a.cos();
        let edge = if opt.layered {
            ((front - 0.46) / 0.27).clamp(0., 1.)
        } else if opt.straight {
            ((front - 0.755) / 0.101).clamp(0., 1.)
        } else {
            ((front - 0.23) / 0.35).clamp(0., 1.)
        };
        let fringe = edge * edge * (3. - 2. * edge);
        let tip = 0.39 + opt.length * 0.96 + 0.12 * (7. * a).sin() + 0.045 * (23. * a).cos();
        let part = (a.sin() + 0.27 * opt.build).abs();
        let cut = 1.02 + 0.23 * opt.stylize + 0.24 * (a * 3.).sin()
            - 0.21 * (-part * part / 0.04).exp()
            + 0.06 * (a * 9.).sin();
        let cut = if opt.layered {
            1.03 + 0.38 * a.sin().powi(2) + 0.053 * (a * 7.).sin()
        } else if opt.straight {
            1.426 + 0.018 * (43. * a).sin() + 0.022 * (13. * a).cos() + 0.043 * a.sin().powi(2)
        } else {
            cut
        };
        let arc = t * ((1. - fringe) * (std::f32::consts::FRAC_PI_2 + tip) + fringe * cut);
        let phi = arc.min(std::f32::consts::FRAC_PI_2);
        let fall = (arc - phi).max(0.);
        let swirl = 0.72 * (1. - t) + 0.085 * (fall * 3.3).sin();
        let swirl = if opt.layered {
            0.04 * (fall * 3.).sin()
        } else if opt.straight {
            0.132 * swirl + 0.039 * (4. * a + 2. * fall).sin() * fall
        } else {
            swirl
        };
        let angle = a - swirl * (1. - 0.65 * a.sin());
        let ripple = 0.017 * (18. * a + 0.45 * (5. * a).sin()).cos() + 0.007 * (41. * a).cos();
        let ripple = if opt.straight { 0.33 * ripple } else { ripple };
        let fullness = phi.sin() * (1. + ripple + 0.046 * (fall * 3.4).sin() - 0.014 * fall);
        let root = if opt.straight {
            let ridge = phi.sin() * angle.sin() + 0.085 * phi.cos();
            phi.cos().powi(3) * (0.058 - 0.112 * (-(ridge / 0.088).powi(2)).exp() + 0.057 * ridge)
        } else {
            0.
        };
        Vec3::new(
            (0.994 + 0.032 * opt.length) * fullness * angle.sin() - 0.07 * phi.cos(),
            7.39 + 1.44 * phi.cos() - fall + root,
            0.54 + (1.18 - 0.12 * fringe * t.powi(5)) * fullness * angle.cos(),
        )
    };
    let bob = bleshy_testkit::stress_assets::build_parametric_surface(
        176,
        28,
        true,
        false,
        "bob",
        |u, v| coiffure(u * TAU, 1. - v),
        |u, v| {
            let a = u * TAU;
            let shade = 0.67
                + 0.20 * (a * 18. + 0.45 * (a * 5.).sin()).cos()
                + 0.09 * (a * 41.).cos()
                + 0.22 * (1. - v);
            [shade, shade, shade, 1.]
        },
    );
    insert("swept_bob", bob, hair);
    if opt.straight {
        use bleshy_mesh::{EditFace, EditVertex};
        let mut strands = EditableMesh::empty();
        for i in 0..960 {
            let f = i as f32;
            let a = TAU * (f + 0.29 * (31.7 * f).cos()) / 960.;
            let bundle = (a * 31. + 1.14 * (a * 9.).cos()).sin();
            let loose = i % 19 == 0;
            let color = 1.13 + 0.43 * bundle + 0.47 * (f * 8.15).cos() + 0.17 * (f * 17.7).sin();
            let offset = 0.026 + 0.012 * (f * 12.1).sin() + 0.011 * bundle;
            let arc = if loose {
                0.075 + 0.048 * (f * 41.).sin()
            } else {
                0.008
            };
            let drift = if loose { 0.055 } else { 0.011 };
            for k in 0..=20 {
                let t = 0.055 + 0.945 * k as f32 / 20.;
                let u = a + drift * (f * 0.347 + t * 5.).cos() + 0.019 * bundle * t * t;
                let mut pos = coiffure(u, t);
                pos += (offset + arc * ((t * std::f32::consts::PI).sin()))
                    * (pos - Vec3::new(0., pos.y.min(7.39), 0.54)).normalize();
                let front = u.cos().max(0.).powi(4);
                pos.y -=
                    t.powi(6) * (0.061 + 0.033 * (f * 4.25).cos() + 0.024 * bundle + 0.029 * front);
                let side = (1. - u.cos().abs()).powi(2);
                pos.x += side * t.powi(3) * (0.13 * bundle + 0.11 * (7. * t + f * 0.073).cos());
                let width = Vec3::new(u.cos(), 0., -u.sin())
                    * (if loose {
                        0.00155
                    } else {
                        0.0048 + 0.0014 * bundle
                    })
                    * (1. - 0.84 * t.powi(6));
                for p in [pos - width, pos + width] {
                    strands.add_vertex(EditVertex::new(p).with_color([color, color, color, 1.]));
                }
                if k > 0 {
                    let j = strands.vertices.len() as u32 - 4;
                    strands.add_face(EditFace::new(vec![j, j + 2, j + 3, j + 1]));
                }
            }
        }
        bleshy_geometry::sculpt::recompute_normals(&mut strands);
        insert("wisp_ribbons", strands, hair);
    }
    if opt.layered {
        // Each lock has a convex cross section and a separate curl at the end.
        // Spread successively longer tiers around the ear toward the nape.
        for side in [-1_f32, 1.] {
            // Overlapping curtain bangs sweep from the part toward each temple.
            for j in 0..3 {
                let rank = j as f32;
                let bang = bleshy_testkit::stress_assets::build_parametric_surface(
                    24,
                    32,
                    false,
                    false,
                    "fringe",
                    |u, v| {
                        let t = 1. - v;
                        let s = side * (2. * u - 1.);
                        let phi = 0.28 + t * (1.29 + 0.105 * rank + 0.06 * side);
                        let taper = (1. - 0.96 * t.powi(5)) * (0.7 + 0.3 * (t * 3.).sin());
                        let angle = side
                            * (0.11
                                + rank * 0.141
                                + 0.76 * t.powi(2)
                                + 0.083 * side * t
                                + 0.173 * s * taper);
                        let lift = (0.107 + 0.041 * (1. - s * s) + 0.008 * (s * 12.).cos()) * taper
                            - 0.186 * (1. - 4. * t).max(0.);
                        let r = phi.sin() * (1.053 + lift);
                        Vec3::new(
                            r * angle.sin() - 0.062 * phi.cos(),
                            7.39 + (1.438 + lift) * phi.cos() + 0.025 * s * taper,
                            0.54 + 1.15 * r * angle.cos(),
                        )
                    },
                    |u, v| {
                        let f = 0.81 + 0.12 * (u * 27. + v).cos() + 0.13 * rank;
                        [f, f, f, 1.]
                    },
                );
                insert(&format!("wisp_fringe_{side}_{j}"), bang, hair);
            }
            for layer in 0..4 {
                let tier = layer as f32;
                for section in 0..7 {
                    let j = section as f32;
                    let a = 0.78 + j * 0.362 + 0.039 * tier;
                    let phase = 1.35 * j + tier * 2.35 + side * 0.4;
                    let length =
                        (0.31 + tier * 0.414 + 0.13 * phase.cos()) * (0.78 + opt.length * 0.22);
                    let point = |u: f32, t: f32| {
                        let s = 2. * u - 1.;
                        let arc = 0.15 + 0.35 * tier + t * (1.42 - 0.35 * tier + length);
                        let phi = arc.min(TAU / 4.);
                        let fall = arc - phi;
                        let taper = 1. - 0.96 * t.powi(6);
                        let curve = (t * 4. + phase).sin() * 0.092
                            + 0.31 * t.powi(5)
                            + 0.075 * (t * 5.3 + phase).sin();
                        let sweep = if section == 0 {
                            (0.68 - tier * 0.24).max(0.) * (1. - t).powi(2)
                        } else {
                            0.
                        };
                        let center = if section == 0 {
                            let clear = 0.90 - 0.69 * (-(phi / 0.94).powi(3)).exp();
                            (a + curve - sweep).max(clear + 0.05 * side + 0.07 * tier)
                        } else {
                            a + curve - sweep
                        };
                        let angle = side * (center + (0.205 + 0.079 * (1. - t)) * s * taper);
                        let wave = 0.065 * (fall * 5. + phase).sin() * fall.min(1.);
                        let root = (1. - t * 4.6).max(0.).powi(2);
                        let crown =
                            (1. - s * s) * (0.073 + 0.014 * (s * 10. + phase).sin()) * taper
                                - 0.165 * root;
                        let radius =
                            phi.sin() * (1.035 + wave + crown + 0.065 * t.powi(5) - tier * 0.018);
                        Vec3::new(
                            radius * angle.sin() - 0.068 * phi.cos(),
                            7.39 + (1.445 + crown) * phi.cos() - fall
                                + 0.12 * t.powi(8)
                                + 0.032 * s * taper,
                            0.54 + 1.14 * radius * angle.cos(),
                        )
                    };
                    let lock = bleshy_testkit::stress_assets::build_parametric_surface(
                        18,
                        28,
                        false,
                        false,
                        "layer",
                        |u, v| point(if side > 0. { u } else { 1. - u }, 1. - v),
                        |u, v| {
                            let f = 0.73
                                + 0.27 * (u * 31. + phase).cos()
                                + 0.22 * (1. - v)
                                + 0.19 * phase.sin();
                            [f, f, f, 1.]
                        },
                    );
                    insert(&format!("wisp_layer_{side}_{layer}_{section}"), lock, hair);
                }
            }
        }
    }
    for i in 0..if opt.straight || opt.layered { 0 } else { 26 } {
        let a = TAU * (i as f32 + 0.25 + 0.2 * (i as f32 * 1.9).sin()) / 26.;
        let points = (0..=12)
            .map(|k| {
                let t = 0.14 + 0.86 * k as f32 / 12.;
                let mut p = coiffure(a, t);
                let dir = (p - Vec3::new(0., p.y.min(7.4), 0.52)).normalize();
                p += dir * (0.005 + 0.012 * (t * 4.).sin());
                p.y -= 0.025 * t.powi(6) * (0.7 + 0.3 * (i as f32 * 3.2).sin());
                p
            })
            .collect();
        let lock = bleshy_testkit::stress_assets::build_tapered_hair_lock(
            points,
            0.071,
            0.036,
            16,
            LinearColor::rgb(0.54, 0.49, 0.48),
            LinearColor::rgb(1., 0.82, 0.67),
            "wisp",
        );
        insert(&format!("wisp_{i}"), lock, hair);
    }
    if opt.full {
        use bleshy_commands::character::{Outfit, Palette, dressed_body};
        let outfit = Outfit {
            build: opt.build,
            stride: opt.stride,
            hem: opt.hem,
            cyber: opt.cyber,
            cargo: opt.cargo,
            hood: opt.hood,
            belt: opt.belt,
        };
        let palette = Palette {
            wool,
            pants,
            skin,
            lining,
            steel,
            frame,
            white,
            gold,
        };
        for (name, mesh, mat) in dressed_body(&outfit, palette, &b)? {
            let rm = mesh.to_render_mesh();
            let report = validate_mesh(&rm, false);
            if !report.valid {
                defects.push((name.clone(), report.defects));
            }
            total += rm.triangle_count();
            add_obj(&mut scene, &name, mesh, Transform::IDENTITY, mat, &b);
        }
    }
    if !defects.is_empty() {
        return Err(format!("invalid portrait {defects:?}").into());
    }
    println!("{total} triangles");
    let out = opt.out;
    fs::create_dir_all(&out)?;
    fs::write(
        out.join("input.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"mode":"base_mesh_derived","args":std::env::args().skip(1).collect::<Vec<_>>(),"source":path,"build":opt.build,"length":opt.length,"glasses":opt.glasses,"coat":opt.coat,"hair":opt.hair,"triangles":total,"valid":true}),
        )?,
    )?;
    let mut renderer = UnifiedRenderer::new(
        if opt.cpu {
            RenderBackend::CpuOnly
        } else {
            RenderBackend::Auto
        },
        b.clone(),
    )?;
    let mut cfg = RenderConfig::from_preset(QualityPreset::High);
    cfg.width = 768;
    cfg.height = 768;
    for (name, theta, distance, y, pass) in [
        ("hero", 0.31_f32, 6.6, 6.83, RenderPassKind::FinalColor),
        ("front", 0., 6.6, 6.83, RenderPassKind::FinalColor),
        ("profile", 1.57, 6.6, 6.83, RenderPassKind::FinalColor),
        (
            "rear",
            std::f32::consts::PI,
            6.6,
            6.83,
            RenderPassKind::FinalColor,
        ),
        ("detail", 0.28, 5.0, 7.38, RenderPassKind::FinalColor),
        (
            "left",
            -std::f32::consts::FRAC_PI_2,
            6.6,
            6.83,
            RenderPassKind::FinalColor,
        ),
        ("unlit", 0.31, 6.6, 6.83, RenderPassKind::UnlitBaseColor),
        ("depth", 0.31, 6.6, 6.83, RenderPassKind::Depth),
        ("wire", 0.31, 6.6, 6.83, RenderPassKind::Wireframe),
        ("normals", 0.31, 6.6, 6.83, RenderPassKind::WorldNormals),
        ("clay", 0.31, 6.6, 6.83, RenderPassKind::FinalColor),
    ] {
        let cam = scene.cameras.get_mut("main").unwrap();
        let mut distance = distance;
        cam.target = Vec3::new(0., y, 0.66);
        if opt.full {
            if name == "detail" {
                cam.target = mount + (cam.target - neck) * head_scale;
                distance *= head_scale;
            } else {
                cam.target = Vec3::Y * 0.873;
                distance = 2.915;
            }
        }
        cam.position = cam.target
            + Vec3::new(
                theta.sin() * distance,
                0.022 * distance,
                theta.cos() * distance,
            );
        cam.projection = CameraProjection::Perspective { fov_y_deg: 36. };
        if name == "hero" {
            bleshy_io::save_native_scene(&scene, &out.join("portrait.bscene.json"))?;
            bleshy_io::export_glb(&mut scene, &out.join("portrait.glb"))?;
        }
        if name == "clay" {
            scene.apply_lighting_preset(LightingPreset::NeutralInspection);
            for (id, m) in &mut scene.materials.definitions {
                *m = build_preset_material(Kind::Cotton);
                m.id = *id;
                m.double_sided = true;
                m.base_color = LinearColor::rgb(0.46, 0.43, 0.41);
            }
            for mesh in scene.meshes.values_mut() {
                std::sync::Arc::make_mut(&mut mesh.render)
                    .colors
                    .fill([1.; 4]);
            }
            if let UnifiedRenderer::Gpu(r) = &mut renderer {
                r.clear_caches();
            }
        }
        cfg.pass = pass;
        renderer.render_to_png(&mut scene, &cfg, &b, out.join(format!("{name}.png")))?;
    }
    Ok(())
}
