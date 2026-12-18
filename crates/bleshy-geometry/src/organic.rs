//! Parametric organic & character component builders:
//! - Editable anatomical head (sculpted cranium/jaw/cheeks/orbital sockets, outward-facing
//!   multi-layer eyes with iris gradient & catchlights, nose, cupid's-bow lips, eyelids, brows,
//!   ears, and smooth neck-clavicle transition)
//! - Form-fitting scalp-capped layered hair system with skull-clearance projection
//! - Skeleton-guided continuous humanoid body (lofted torso/limbs + grounded feet)
//! - Articulated 5-finger hand (palm + 15 phalanges with controllable curl/spread)
//! - Draped cloth panels & body-collision-pushed fitted garments with penetration diagnostics

use crate::curves::{Curve3D, loft_profiles, rotation_minimizing_frames, tube_along_curve};
use crate::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use crate::recipes::RecipePart;
use bleshy_core::{BleshyResult, ResourceBudgets};
use bleshy_math::{LinearColor, Transform, Vec2, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// Editable anatomical parameters for a stylized character head (not hardcoded to one character).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnatomicalHeadParams {
    pub head_height: f32,
    pub jaw_taper: f32,
    pub chin_sharpness: f32,
    pub eye_scale: f32,
    pub nose_prominence: f32,
    pub lip_fullness: f32,
    pub ear_scale: f32,
    #[serde(default = "d_stylization")]
    pub stylization: f32,
    #[serde(default = "d_iris_hex")]
    pub iris_color_hex: String,
    #[serde(default = "d_true")]
    pub include_neck: bool,
}

fn d_stylization() -> f32 {
    0.70
}
fn d_iris_hex() -> String {
    "#3B78D8".into()
}
fn d_true() -> bool {
    true
}

impl Default for AnatomicalHeadParams {
    fn default() -> Self {
        Self {
            head_height: 0.26,
            jaw_taper: 0.66,
            chin_sharpness: 0.72,
            eye_scale: 1.0,
            nose_prominence: 0.020,
            lip_fullness: 0.011,
            ear_scale: 1.0,
            stylization: 0.70,
            iris_color_hex: "#3B78D8".into(),
            include_neck: true,
        }
    }
}

/// Generate editable anatomical head components with distinct semantic names, outward-facing
/// multi-layer eyes (sclera + radial iris + pupil + specular catchlight), eyelids, brows, ears,
/// and optional neck-to-clavicle blend.
pub fn generate_stylised_head(
    params: &AnatomicalHeadParams,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let h = params.head_height.clamp(0.14, 0.65);
    let r = h * 0.48;
    let styl = params.stylization.clamp(0.0, 1.0);
    // CC0 MakeHuman eye markers / crown-to-jaw span (docs/milestone5).
    let eye_offset = h * (0.2675 + styl * (0.336 - 0.2675)) * 0.5;
    let socket_angle = (eye_offset / (r * 0.88)).asin();
    let mut parts = Vec::new();

    let skin_base = LinearColor::from_hex("#F8E1D3").unwrap();
    let skin_blush = LinearColor::from_hex("#F0B0A4").unwrap();
    let skin_lip = LinearColor::from_hex("#D97B7C").unwrap();
    let skin_shade = LinearColor::from_hex("#D8B0A0").unwrap();

    // 1. Sculpted Cranium + Jawline + Cheekbones + Concave Orbital Sockets + Nose + Lips
    let mut head = EditableMesh::empty();
    let seg_u = 48usize;
    let seg_v = 36usize;
    for iv in 1..seg_v {
        let v = iv as f32 / seg_v as f32; // 0 = chin/base, 1 = crown
        let phi = (v - 0.5) * PI;
        let cp = phi.cos();
        let sp = phi.sin();
        for iu in 0..=seg_u {
            let u = iu as f32 / seg_u as f32;
            // Put the UV seam behind the ears and concentrate samples on facial landmarks.
            let longitude = (u - 0.5) * TAU;
            let theta = if iu == seg_u {
                -PI
            } else {
                longitude - 0.48 * longitude.sin()
            };
            let st = theta.sin(); // X (-left, +right)
            let ct = theta.cos(); // Z (+front, -back)
            let front = ct.max(0.0);
            let front_ang = if theta > PI { theta - TAU } else { theta };

            // Jaw taper on lower half
            let lower = (-sp).clamp(0.0, 1.0);
            let jaw_w = 1.0 - lower.powf(1.25) * (1.0 - params.jaw_taper.clamp(0.45, 0.95));
            let chin_mask = ((-sp - 0.50) / 0.36).clamp(0.0, 1.0) * front.powf(2.5);
            let chin_pull =
                chin_mask * r * 0.14 * params.chin_sharpness.clamp(0.0, 1.0) * (cp * 3.0).min(1.0);

            // Concave eye sockets (deep enough that proud sclera/iris sit cleanly in socket)
            let sock_l = (-((front_ang + socket_angle).powi(2) / 0.042
                + (phi - 0.02).powi(2) / 0.028))
                .exp();
            let sock_r = (-((front_ang - socket_angle).powi(2) / 0.042
                + (phi - 0.02).powi(2) / 0.028))
                .exp();
            let socket = (sock_l + sock_r) * front * r * 0.13;

            // Soft cheekbones & brow arch
            let cheek_l =
                (-((front_ang + 0.56).powi(2) / 0.10 + (phi + 0.15).powi(2) / 0.05)).exp();
            let cheek_r =
                (-((front_ang - 0.56).powi(2) / 0.10 + (phi + 0.15).powi(2) / 0.05)).exp();
            let cheeks = (cheek_l + cheek_r) * front * r * 0.06;
            let brow = (-(front_ang.powi(2) / 0.30 + (phi - 0.21).powi(2) / 0.009)).exp()
                * front
                * r
                * 0.035;

            // Sculpted nose bridge + tip + subtle alae
            let nose_bridge =
                (-(front_ang.powi(2) / 0.010 + (phi + 0.06).powi(2) / 0.020)).exp() * front;
            let nose_tip =
                (-(front_ang.powi(2) / 0.007 + (phi + 0.17).powi(2) / 0.006)).exp() * front;
            let nose = (nose_bridge * 0.7 + nose_tip * 1.15) * params.nose_prominence * (h / 0.26);

            // Cupid's bow upper lip, mouth parting, lower lip
            let upper_lip = (-(front_ang.powi(2) / 0.026 + (phi + 0.32).powi(2) / 0.0026)).exp();
            let mouth_part = (-(front_ang.powi(2) / 0.022 + (phi + 0.355).powi(2) / 0.0014)).exp();
            let lower_lip = (-(front_ang.powi(2) / 0.022 + (phi + 0.39).powi(2) / 0.0030)).exp();
            let lip_scale = params.lip_fullness.clamp(0.004, 0.025) * (h / 0.26);
            let lips_z = (upper_lip * 0.95 - mouth_part * 0.72 + lower_lip * 0.88) * lip_scale;

            let x = st * cp * r * 0.88 * jaw_w;
            let y = sp * r * 1.08 + h * 0.50;
            let z = ct * cp * r * 0.96 + chin_pull + cheeks + brow + nose + lips_z - socket;

            // Subtle anatomical vertex color (blush, lip tint, under-chin shadow)
            let blush = (cheek_l + cheek_r).clamp(0.0, 1.0) * (0.28 + 0.22 * styl);
            let lip_col_w = ((upper_lip + lower_lip) * 0.65).clamp(0.0, 0.75);
            let under_jaw = ((-phi - 0.68) / 0.40).clamp(0.0, 1.0) * 0.35;
            let mut c = skin_base.lerp(skin_blush, blush);
            c = c.lerp(skin_lip, lip_col_w);
            c = c.lerp(skin_shade, under_jaw);

            head.add_vertex(
                EditVertex::new(Vec3::new(x, y, z))
                    .with_uv(Vec2::new(u, v))
                    .with_color([c.r, c.g, c.b, 1.0]),
            );
        }
    }
    let stride = (seg_u + 1) as u32;
    for iv in 0..(seg_v - 2) as u32 {
        for iu in 0..seg_u as u32 {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = (iv + 1) * stride + iu + 1;
            let d = (iv + 1) * stride + iu;
            // Winding [a, b, c, d] produces outward normals for (sin(theta), sin(phi), cos(theta))
            head.add_face(EditFace::new(vec![a, b, c, d]).with_region("face"));
        }
    }
    for (ring, sign) in [(0, -1.0), ((seg_v - 2) * (seg_u + 1), 1.0)] {
        let color = head.vertices[ring].color;
        add_pole_fan(
            &mut head,
            ring,
            seg_u,
            Vec3::new(0.0, h * 0.5 + sign * r * 1.08, 0.0),
            color,
            sign > 0.0,
            "face",
        );
    }
    smooth_latitudes(&mut head, seg_u, seg_v - 1);
    parts.push(RecipePart {
        name: "cranium_jaw".into(),
        mesh: head,
        transform: Transform::IDENTITY,
        suggested_material: "anime_skin".into(),
        region: "face".into(),
    });

    // 2. Outward-facing Multi-Layer Eyes (Sclera + Gradient Iris/Pupil/Catchlights + Eyelashes + Brows + Ears)
    let iris_mid = LinearColor::from_hex(&params.iris_color_hex)
        .unwrap_or_else(|_| LinearColor::from_hex("#3B78D8").unwrap());
    let iris_top = LinearColor::rgb(iris_mid.r * 0.42, iris_mid.g * 0.46, iris_mid.b * 0.58);
    let iris_bot = LinearColor::rgb(
        (iris_mid.r * 1.45 + 0.12).min(1.0),
        (iris_mid.g * 1.45 + 0.15).min(1.0),
        (iris_mid.b * 1.35 + 0.18).min(1.0),
    );
    let pupil_col = LinearColor::from_hex("#121528").unwrap();

    for (side, s) in [("left", -1.0_f32), ("right", 1.0)] {
        let ex = s * eye_offset;
        let ey = h * 0.51;
        // Seat sclera forward of recessed socket floor so it NEVER buries behind skin
        let ez = r * 0.855;
        let er = r * (0.14 + 0.045 * styl) * params.eye_scale.clamp(0.6, 1.5);

        // Sclera almond cushion (outward normals)
        let aperture = 0.50 + 0.20 * styl;
        let mut sclera = build_outward_ellipsoid(
            Vec3::new(ex, ey, ez),
            Vec3::new(er * 1.12, er * aperture, er * 0.45),
            18,
            14,
            "sclera",
            [0.98, 0.98, 0.99, 1.0],
        );
        for vertex in &mut sclera.vertices {
            let u = (vertex.position.x - ex) * s / (er * 1.12);
            vertex.position.y = ey + (vertex.position.y - ey) * (1. - 0.34 * u * u) + er * 0.09 * u;
            vertex.position.z -= er * (0.20 * u + 0.11 * u * u);
        }
        crate::sculpt::recompute_normals(&mut sclera);
        parts.push(RecipePart {
            name: format!("sclera_{side}"),
            mesh: sclera,
            transform: Transform::IDENTITY,
            suggested_material: "ceramic".into(),
            region: "eyes".into(),
        });

        // Outward-facing curved iris cap with limbal ring, vertical gradient, dark pupil & dual catchlights
        let mut iris = build_outward_iris_disc(
            Vec3::new(ex - s * er * 0.04, ey, ez + er * 0.38),
            er * aperture * 0.88,
            er * aperture * 0.97,
            er * 0.22,
            24,
            12,
            iris_top,
            iris_mid,
            iris_bot,
            pupil_col,
        );
        for v in &mut iris.vertices {
            v.position.z -= s * (v.position.x - ex) * 0.18;
        }
        crate::sculpt::recompute_normals(&mut iris);
        parts.push(RecipePart {
            name: format!("iris_{side}"),
            mesh: iris,
            transform: Transform::IDENTITY,
            suggested_material: "glass".into(),
            region: "iris".into(),
        });

        // Upper eyelash arch sitting cleanly ahead of iris
        let lid_points = (0..=18)
            .map(|i| {
                let angle = PI * i as f32 / 18.;
                let u = -angle.cos();
                Vec3::new(
                    ex + s * er * u * 1.15,
                    ey + er * (aperture * angle.sin() * (1. - 0.28 * u * u) + 0.09 * u + 0.03),
                    ez + er * (0.22 + 0.19 * angle.sin() - 0.21 * u - 0.12 * u * u),
                )
            })
            .collect();
        let lash_curve = Curve3D::Polyline {
            points: lid_points,
            closed: false,
        };
        let mut eyelid = tube_along_curve(&lash_curve, er * 0.083, 6, 0.002, true, budgets)?;
        for v in &mut eyelid.vertices {
            let u = ((v.position.x - ex) * s / er).max(0.);
            v.position.y += er * 0.22 * u.powi(6);
        }
        crate::sculpt::recompute_normals(&mut eyelid);
        parts.push(RecipePart {
            name: format!("eyelid_{side}"),
            mesh: eyelid,
            transform: Transform::IDENTITY,
            suggested_material: "rubber".into(),
            region: "eyelids".into(),
        });

        // Arched eyebrow
        let brow_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(ex - s * er * 1.05, ey + er * 1.48, ez + er * 0.48),
                Vec3::new(ex, ey + er * 1.72, ez + er * 0.58),
                Vec3::new(ex + s * er * 1.22, ey + er * 1.50, ez + er * 0.20),
            ],
            closed: false,
            tension: 0.30,
        };
        let brow = tube_along_curve(&brow_curve, er * 0.095, 6, 0.004, true, budgets)?;
        parts.push(RecipePart {
            name: format!("brow_{side}"),
            mesh: brow,
            transform: Transform::IDENTITY,
            suggested_material: "anime_hair".into(),
            region: "brows".into(),
        });

        // Sculpted curved ear shell
        let ear = build_outward_ellipsoid(
            Vec3::new(s * r * 0.87, h * 0.47, -r * 0.06),
            Vec3::new(
                r * 0.08 * params.ear_scale.clamp(0.5, 1.5),
                r * 0.22 * params.ear_scale.clamp(0.5, 1.5),
                r * 0.13 * params.ear_scale.clamp(0.5, 1.5),
            ),
            14,
            12,
            "ear",
            [skin_blush.r, skin_blush.g, skin_blush.b, 1.0],
        );
        parts.push(RecipePart {
            name: format!("ear_{side}"),
            mesh: ear,
            transform: Transform::IDENTITY,
            suggested_material: "anime_skin".into(),
            region: "ears".into(),
        });
    }

    // Delicate sculpted mouth line seated gently along the lip parting crease
    // Sample the actual triangulated lip surface so changing chin or lip
    // parameters cannot bury the smile behind the cheek.
    let skin = parts[0].mesh.to_render_mesh();
    let points = (0..=16)
        .map(|i| {
            let u = i as f32 / 8. - 1.;
            let x = u * r * 0.212;
            let y = h * 0.32 + r * (0.027 * u * u + 0.006 * (u * TAU).cos());
            let mut z = 0_f32;
            for tri in skin.indices.chunks_exact(3) {
                let a = skin.positions[tri[0] as usize];
                let b = skin.positions[tri[1] as usize] - a;
                let c = skin.positions[tri[2] as usize] - a;
                let d = Vec2::new(x, y) - a.truncate();
                let det = b.truncate().perp_dot(c.truncate());
                if det.abs() < 1e-12 {
                    continue;
                }
                let v = d.perp_dot(c.truncate()) / det;
                let w = b.truncate().perp_dot(d) / det;
                if v >= -1e-5 && w >= -1e-5 && v + w <= 1.00001 {
                    z = z.max(a.z + v * b.z + w * c.z);
                }
            }
            Vec3::new(x, y, z + r * 0.006)
        })
        .collect();
    let mouth_curve = Curve3D::Polyline {
        points,
        closed: false,
    };
    let mut mouth = tube_along_curve(&mouth_curve, r * 0.010, 6, r * 0.01, true, budgets)?;
    for v in &mut mouth.vertices {
        v.color = [0.48, 0.11, 0.13, 1.];
    }
    parts.push(RecipePart {
        name: "mouth_line".into(),
        mesh: mouth,
        transform: Transform::IDENTITY,
        suggested_material: "skin".into(),
        region: "lips".into(),
    });

    // 3. Optional smooth neck-to-clavicle blend
    if params.include_neck {
        let mut neck = EditableMesh::empty();
        let nu = 28usize;
        let nv = 16usize;
        for iv in 0..=nv {
            let v = iv as f32 / nv as f32;
            let y = -h * 0.55 + v * h * 0.72;
            let flare = (1.0 - v).powf(2.1);
            let rx = r * (0.35 + flare * 0.65);
            let rz = r * (0.36 + flare * 0.32);
            let c = skin_shade.lerp(skin_base, (0.35 + 0.65 * v).clamp(0.0, 1.0));
            for iu in 0..=nu {
                let u = iu as f32 / nu as f32;
                let a = u * TAU;
                let p = Vec3::new(a.sin() * rx, y, a.cos() * rz - r * 0.08);
                neck.add_vertex(
                    EditVertex::new(p)
                        .with_uv(Vec2::new(u, v))
                        .with_color([c.r, c.g, c.b, 1.0]),
                );
            }
        }
        let nstride = (nu + 1) as u32;
        for iv in 0..nv as u32 {
            for iu in 0..nu as u32 {
                let a = iv * nstride + iu;
                let b = a + 1;
                let c = (iv + 1) * nstride + iu + 1;
                let d = (iv + 1) * nstride + iu;
                neck.add_face(EditFace::new(vec![a, b, c, d]).with_region("neck"));
            }
        }
        crate::sculpt::recompute_normals(&mut neck);
        parts.push(RecipePart {
            name: "neck_clavicle".into(),
            mesh: neck,
            transform: Transform::IDENTITY,
            suggested_material: "anime_skin".into(),
            region: "neck".into(),
        });
    }

    Ok(parts)
}

// Each UV wedge gets its own pole vertex so interpolation never crosses the seam.
// The welded surface shares a single geometric pole.
fn add_pole_fan(
    mesh: &mut EditableMesh,
    ring: usize,
    segments: usize,
    pole: Vec3,
    color: [f32; 4],
    top: bool,
    region: &str,
) {
    for i in 0..segments {
        let u = (i as f32 + 0.5) / segments as f32;
        let tip = mesh.add_vertex(
            EditVertex::new(pole)
                .with_uv(Vec2::new(u, if top { 1.0 } else { 0.0 }))
                .with_color(color),
        );
        let a = (ring + i) as u32;
        let indices = if top {
            vec![a, a + 1, tip]
        } else {
            vec![a + 1, a, tip]
        };
        mesh.add_face(EditFace::new(indices).with_region(region));
    }
}

fn smooth_latitudes(mesh: &mut EditableMesh, segments: usize, rings: usize) {
    crate::sculpt::recompute_normals(mesh);
    let (grid, poles) = mesh.vertices.split_at_mut((segments + 1) * rings);
    for row in grid.chunks_exact_mut(segments + 1) {
        let n = normalize_safe(
            row[0].normal.unwrap() + row[segments].normal.unwrap(),
            Vec3::Z,
        );
        row[0].normal = Some(n);
        row[segments].normal = Some(n);
    }
    for wedge in poles.chunks_exact_mut(segments) {
        let n = normalize_safe(wedge.iter().map(|v| v.normal.unwrap()).sum(), Vec3::Y);
        for v in wedge {
            v.normal = Some(n);
        }
    }
}
/// Build an ellipsoid with guaranteed outward-pointing normals.
pub fn build_outward_ellipsoid(
    center: Vec3,
    radii: Vec3,
    seg_u: usize,
    seg_v: usize,
    region: &str,
    color: [f32; 4],
) -> EditableMesh {
    let mut mesh = EditableMesh::empty();
    let seg_u = seg_u.max(3);
    let seg_v = seg_v.max(2);
    for iv in 1..seg_v {
        let v = iv as f32 / seg_v as f32;
        let phi = (v - 0.5) * PI;
        let cp = phi.cos();
        let sp = phi.sin();
        for iu in 0..=seg_u {
            let u = iu as f32 / seg_u as f32;
            let theta = if iu == seg_u { 0.0 } else { u * TAU };
            let p = center
                + Vec3::new(
                    theta.sin() * cp * radii.x,
                    sp * radii.y,
                    theta.cos() * cp * radii.z,
                );
            mesh.add_vertex(
                EditVertex::new(p)
                    .with_uv(Vec2::new(u, v))
                    .with_color(color),
            );
        }
    }
    let stride = (seg_u + 1) as u32;
    for iv in 0..(seg_v - 2) as u32 {
        for iu in 0..seg_u as u32 {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = (iv + 1) * stride + iu + 1;
            let d = (iv + 1) * stride + iu;
            // Winding [a, b, c, d] produces outward normals for (sin(theta), sin(phi), cos(theta))
            mesh.add_face(EditFace::new(vec![a, b, c, d]).with_region(region));
        }
    }
    let offset = Vec3::Y * radii.y;
    add_pole_fan(&mut mesh, 0, seg_u, center - offset, color, false, region);
    add_pole_fan(
        &mut mesh,
        (seg_v - 2) * (seg_u + 1),
        seg_u,
        center + offset,
        color,
        true,
        region,
    );
    smooth_latitudes(&mut mesh, seg_u, seg_v - 1);
    mesh
}

/// Build an outward-facing (+Z normal!) curved iris dome with radial gradient, pupil, and catchlights.
#[allow(clippy::too_many_arguments)]
pub fn build_outward_iris_disc(
    center: Vec3,
    rx: f32,
    ry: f32,
    dome_depth: f32,
    seg_u: usize,
    seg_v: usize,
    iris_top: LinearColor,
    iris_mid: LinearColor,
    iris_bot: LinearColor,
    pupil_col: LinearColor,
) -> EditableMesh {
    let mut mesh = EditableMesh::empty();
    let cols = seg_u;
    for iv in 0..=seg_v {
        let r_frac = iv as f32 / seg_v as f32;
        for iu in 0..cols {
            let u = iu as f32 / cols as f32;
            let ang = u * TAU;
            let lx = ang.cos() * r_frac;
            let ly = ang.sin() * r_frac;
            let dome = (1.0 - r_frac * r_frac * 0.85).max(0.0).sqrt() * dome_depth;
            let p = center + Vec3::new(lx * rx, ly * ry, dome);

            // Upper-right primary + lower-left secondary anime catchlight dots
            let hl1 = ((lx - 0.34).powi(2) + (ly - 0.40).powi(2)).sqrt();
            let hl2 = ((lx + 0.28).powi(2) + (ly + 0.36).powi(2)).sqrt();
            let col = if hl1 < 0.24 || hl2 < 0.12 {
                [1.0, 1.0, 1.0, 1.0]
            } else if r_frac < 0.36 {
                [pupil_col.r, pupil_col.g, pupil_col.b, 1.0]
            } else if r_frac > 0.86 {
                [iris_top.r * 0.55, iris_top.g * 0.55, iris_top.b * 0.68, 1.0]
            } else {
                let t = (0.5 - ly * 0.55).clamp(0.0, 1.0);
                let c = if t < 0.5 {
                    iris_top.lerp(iris_mid, t * 2.0)
                } else {
                    iris_mid.lerp(iris_bot, (t - 0.5) * 2.0)
                };
                [c.r, c.g, c.b, 1.0]
            };

            mesh.add_vertex(
                EditVertex::new(p)
                    .with_uv(Vec2::new(lx * 0.5 + 0.5, ly * 0.5 + 0.5))
                    .with_color(col),
            );
        }
    }
    let idx = |iu: usize, iv: usize| -> u32 { (iv * cols + (iu % cols)) as u32 };
    for iv in 0..seg_v {
        for iu in 0..cols {
            let a = idx(iu, iv);
            let b = idx(iu + 1, iv);
            let c = idx(iu + 1, iv + 1);
            let d = idx(iu, iv + 1);
            // Reverse winding [a, d, c, b] so (d - a) x (b - a) points strictly +Z (outward!)
            if iv == 0 {
                mesh.add_face(EditFace::new(vec![a, d, c]).with_region("iris"));
            } else {
                mesh.add_face(EditFace::new(vec![a, d, c, b]).with_region("iris"));
            }
        }
    }
    crate::sculpt::recompute_normals(&mut mesh);
    mesh
}

/// Parameters for generating a full scalp-capped layered hairstyle with skull-clearance projection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScalpHairParams {
    pub skull_center: Vec3,
    pub skull_radii: Vec3,
    pub length: f32,
    pub fringe_count: usize,
    pub back_lock_count: usize,
    pub part_offset_x: f32,
    pub root_color_hex: String,
    pub tip_color_hex: String,
    pub clearance: f32,
}

impl Default for ScalpHairParams {
    fn default() -> Self {
        Self {
            skull_center: Vec3::new(0.0, 0.13, 0.0),
            skull_radii: Vec3::new(0.115, 0.135, 0.125),
            length: 0.28,
            fringe_count: 7,
            back_lock_count: 14,
            part_offset_x: 0.02,
            root_color_hex: "#E8ECF6".into(),
            tip_color_hex: "#9EA9CC".into(),
            clearance: 0.008,
        }
    }
}

/// Project a point outside a skull ellipsoid by at least `clearance` so hair never clips skin.
#[must_use]
pub fn project_outside_ellipsoid(p: Vec3, center: Vec3, radii: Vec3, clearance: f32) -> Vec3 {
    let rel = p - center;
    let rx = (radii.x + clearance).max(1e-4);
    let ry = (radii.y + clearance).max(1e-4);
    let rz = (radii.z + clearance).max(1e-4);
    let norm_len = ((rel.x / rx).powi(2) + (rel.y / ry).powi(2) + (rel.z / rz).powi(2)).sqrt();
    if norm_len < 1.0 && norm_len > 1e-5 {
        center + Vec3::new(rel.x / norm_len, rel.y / norm_len, rel.z / norm_len)
    } else {
        p
    }
}

/// Generate a form-fitting scalp dome cap (eliminating bald crown patches) plus layered curved
/// volumetric fringe and back locks projected cleanly outside the skull surface.
pub fn generate_scalp_capped_hair(
    params: &ScalpHairParams,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let root_col = LinearColor::from_hex(&params.root_color_hex)
        .unwrap_or_else(|_| LinearColor::from_hex("#E8ECF6").unwrap());
    let tip_col = LinearColor::from_hex(&params.tip_color_hex)
        .unwrap_or_else(|_| LinearColor::from_hex("#9EA9CC").unwrap());
    let mid_col = root_col.lerp(tip_col, 0.45);
    let c = params.skull_center;
    let r = params.skull_radii;
    let clr = params.clearance.max(0.004);
    let mut parts = Vec::new();

    // 1. Form-fitting scalp dome covering crown, temples, and occipital back (open over face)
    let mut cap = EditableMesh::empty();
    let cu = 36usize;
    let cv = 20usize;
    for iv in 0..cv {
        let v = iv as f32 / cv as f32; // 0 = hairline/nape rim, 1 = crown apex
        let phi = -0.18 + v * (PI * 0.5 + 0.18);
        let cp = phi.cos();
        let sp = phi.sin();
        let col = mid_col.lerp(root_col, v);
        for iu in 0..=cu {
            let u = iu as f32 / cu as f32;
            let theta = if iu == cu { 0.0 } else { u * TAU };
            let ct = theta.cos();
            let st = theta.sin();
            // Raise front hairline smoothly over forehead so eyes/brows stay completely uncovered
            let front_lift = ct.max(0.0).powf(1.6) * (1.0 - v).powf(1.8) * r.y * 0.45;
            let wave = (theta * 5.0).sin() * 0.004 * (1.0 - v);
            let p = Vec3::new(
                c.x + st * cp * (r.x + clr * 1.4 + wave),
                c.y + sp * (r.y + clr * 1.3) + front_lift,
                c.z + ct * cp * (r.z + clr * 1.4 + wave) - clr * 0.4,
            );
            cap.add_vertex(
                EditVertex::new(p)
                    .with_uv(Vec2::new(u, v))
                    .with_color([col.r, col.g, col.b, 1.0]),
            );
        }
    }
    let stride = (cu + 1) as u32;
    for iv in 0..(cv - 1) as u32 {
        for iu in 0..cu as u32 {
            let a = iv * stride + iu;
            let b = a + 1;
            let cc = (iv + 1) * stride + iu + 1;
            let d = (iv + 1) * stride + iu;
            cap.add_face(EditFace::new(vec![a, b, cc, d]).with_region("hair_cap"));
        }
    }
    add_pole_fan(
        &mut cap,
        (cv - 1) * (cu + 1),
        cu,
        c + Vec3::new(0.0, r.y + clr * 1.3, -clr * 0.4),
        [root_col.r, root_col.g, root_col.b, 1.0],
        true,
        "hair_cap",
    );
    smooth_latitudes(&mut cap, cu, cv);
    parts.push(RecipePart {
        name: "scalp_cap".into(),
        mesh: cap,
        transform: Transform::IDENTITY,
        suggested_material: "anime_hair".into(),
        region: "hair".into(),
    });

    // 2. Layered side-swept curved bangs + flowing back volume locks with skull-clearance projection
    let mut lock_meshes = Vec::new();
    let fringe_n = params.fringe_count.clamp(3, 14);
    for i in 0..fringe_n {
        let f = i as f32 / (fringe_n - 1).max(1) as f32;
        let x0 = params.part_offset_x + (0.5 - f) * r.x * 1.45;
        let sweep = -r.x * 0.30 + f * r.x * 0.24 + (i as f32 * 2.4).sin() * r.x * 0.10;
        let raw_pts = vec![
            Vec3::new(
                c.x + params.part_offset_x,
                c.y + r.y * 1.04,
                c.z + r.z * 0.15,
            ),
            Vec3::new(c.x + x0 * 0.72, c.y + r.y * 0.80, c.z + r.z * 0.96),
            Vec3::new(
                c.x + x0 + sweep * 0.55,
                c.y + r.y * 0.55,
                c.z + r.z * 1.12 - x0.abs() * 0.22,
            ),
            Vec3::new(
                c.x + x0 + sweep,
                c.y + r.y * (0.28 + (f * PI).sin() * 0.10 + (f * 3.0 * PI).sin() * 0.045),
                c.z + r.z * 1.04 - x0.abs() * 0.35,
            ),
        ];
        let safe_pts: Vec<Vec3> = raw_pts
            .into_iter()
            .map(|p| project_outside_ellipsoid(p, c, r, clr))
            .collect();
        lock_meshes.push(sweep_sculpted_hair_lock(
            &safe_pts,
            r.x * 0.185,
            r.x * 0.085,
            16,
            root_col,
            tip_col,
            "hair_fringe",
        ));
    }

    let back_n = params.back_lock_count.clamp(6, 28);
    for i in 0..back_n {
        let frac = i as f32 / (back_n - 1).max(1) as f32;
        let ang = PI * 0.34 + frac * (TAU - PI * 0.68);
        let s = ang.sin();
        let co = ang.cos();
        let wave = (frac * 4.0 * PI).sin() * r.x * 0.16;
        let layer_r = 1.08 + (i % 3) as f32 * 0.06;
        let raw_pts = vec![
            Vec3::new(
                c.x + s * r.x * 0.25,
                c.y + r.y * 1.05,
                c.z + co * r.z * 0.25,
            ),
            Vec3::new(
                c.x + s * r.x * layer_r,
                c.y + r.y * 0.45,
                c.z + co * r.z * layer_r,
            ),
            Vec3::new(
                c.x + s * r.x * (layer_r + 0.14) + wave,
                c.y - params.length * 0.38,
                c.z + co * r.z * (layer_r + 0.14),
            ),
            Vec3::new(
                c.x + s * r.x * (layer_r + 0.22) - wave * 0.5,
                c.y - params.length * (0.87 + 0.12 * (i as f32 * 2.4).cos()),
                c.z + co * r.z * (layer_r + 0.22),
            ),
        ];
        let safe_pts: Vec<Vec3> = raw_pts
            .into_iter()
            .map(|p| project_outside_ellipsoid(p, c, r, clr))
            .collect();
        lock_meshes.push(sweep_sculpted_hair_lock(
            &safe_pts,
            r.x * 0.24,
            r.x * 0.11,
            16,
            root_col,
            tip_col,
            "hair_back",
        ));
    }

    let refs: Vec<&EditableMesh> = lock_meshes.iter().collect();
    let merged = crate::modeling::join_meshes(&refs);
    budgets.check_triangles(merged.faces.len() * 2)?;
    parts.push(RecipePart {
        name: "layered_locks".into(),
        mesh: merged,
        transform: Transform::IDENTITY,
        suggested_material: "anime_hair".into(),
        region: "hair".into(),
    });
    Ok(parts)
}

fn sweep_sculpted_hair_lock(
    pts: &[Vec3],
    root_w: f32,
    root_t: f32,
    samples: usize,
    root_col: LinearColor,
    tip_col: LinearColor,
    region: &str,
) -> EditableMesh {
    let curve = Curve3D::CatmullRom {
        points: pts.to_vec(),
        closed: false,
        tension: 0.35,
    };
    let n = samples.max(8);
    let ts: Vec<f32> = (0..n).map(|i| i as f32 / (n - 1) as f32).collect();
    let frames = rotation_minimizing_frames(&curve, &ts);
    let profile_n = 6usize;
    let mut mesh = EditableMesh::empty();
    for (fi, fr) in frames.iter().enumerate() {
        let t = fi as f32 / (frames.len() - 1).max(1) as f32;
        let taper = (0.74 + 0.47 * (t * PI).sin()) * (1.0 - t.powf(1.55) * 0.96);
        let w = root_w * taper;
        let th = root_t * taper;
        let c = root_col.lerp(tip_col, t);
        for pi in 0..profile_n {
            let a = (pi as f32 / profile_n as f32) * TAU;
            let p = fr.position + fr.normal * (a.cos() * w) + fr.binormal * (a.sin() * th);
            mesh.add_vertex(
                EditVertex::new(p)
                    .with_uv(Vec2::new(pi as f32 / profile_n as f32, t))
                    .with_color([c.r, c.g, c.b, 1.0]),
            );
        }
    }
    for fi in 0..frames.len().saturating_sub(1) {
        for pi in 0..profile_n {
            let np = (pi + 1) % profile_n;
            let a = (fi * profile_n + pi) as u32;
            let b = (fi * profile_n + np) as u32;
            let cc = ((fi + 1) * profile_n + np) as u32;
            let d = ((fi + 1) * profile_n + pi) as u32;
            mesh.add_face(EditFace::new(vec![a, b, cc, d]).with_region(region));
        }
    }
    let tip_pos = frames.last().map_or(Vec3::ZERO, |f| f.position);
    let tip_v = mesh.add_vertex(
        EditVertex::new(tip_pos)
            .with_uv(Vec2::new(0.5, 1.0))
            .with_color([tip_col.r, tip_col.g, tip_col.b, 1.0]),
    );
    let last_ring = (frames.len() - 1) * profile_n;
    for pi in 0..profile_n {
        let np = (pi + 1) % profile_n;
        mesh.add_face(
            EditFace::new(vec![
                (last_ring + pi) as u32,
                (last_ring + np) as u32,
                tip_v,
            ])
            .with_region(region),
        );
    }
    crate::sculpt::recompute_normals(&mut mesh);
    mesh
}

/// Parameters for a skeleton-guided continuous humanoid body (grounded at `y = 0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HumanoidBodyParams {
    pub height: f32,
    pub shoulder_width: f32,
    pub waist_width: f32,
    pub hip_width: f32,
}

impl Default for HumanoidBodyParams {
    fn default() -> Self {
        Self {
            height: 1.70,
            shoulder_width: 0.42,
            waist_width: 0.26,
            hip_width: 0.34,
        }
    }
}

/// Generate a continuous lofted humanoid body (torso, shoulders, limbs, grounded feet, and articulated hands).
pub fn generate_skeleton_guided_body(
    params: &HumanoidBodyParams,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let s = (params.height / 1.70).clamp(0.5, 1.8);
    let mut parts = Vec::new();

    // 1. Continuous anatomical torso loft (pelvis -> waist -> ribcage -> shoulders -> neck socket)
    let levels = [
        (0.84 * s, params.hip_width * 0.48, 0.115 * s),
        (0.96 * s, params.hip_width * 0.44, 0.105 * s),
        (1.08 * s, params.waist_width * 0.48, 0.095 * s),
        (1.24 * s, params.shoulder_width * 0.42, 0.118 * s),
        (1.38 * s, params.shoulder_width * 0.48, 0.105 * s),
        (1.44 * s, params.shoulder_width * 0.24, 0.070 * s),
    ];
    let ring_n = 24usize;
    let profiles: Vec<Vec<Vec3>> = levels
        .iter()
        .map(|&(y, rx, rz)| {
            (0..ring_n)
                .map(|k| {
                    let a = (k as f32 / ring_n as f32) * TAU;
                    Vec3::new(a.sin() * rx, y, a.cos() * rz)
                })
                .collect()
        })
        .collect();
    let torso = loft_profiles(&profiles, true, true, budgets)?;
    parts.push(RecipePart {
        name: "body_torso".into(),
        mesh: torso,
        transform: Transform::IDENTITY,
        suggested_material: "cotton".into(),
        region: "torso".into(),
    });

    // 2. Bilateral tapered arms + legs + grounded sculpted feet + articulated hands
    for (side, sx) in [("left", -1.0_f32), ("right", 1.0)] {
        // Asymmetric relaxed stance. Cross sections run from cuff to shoulder
        // and ankle to hip, with a soft bend at each joint.
        let limb = |levels: &[(f32, f32, f32, f32, f32)]| {
            let profiles: Vec<Vec<Vec3>> = levels
                .iter()
                .map(|&(y, x, z, rx, rz)| {
                    (0..16)
                        .map(|i| {
                            let a = TAU * i as f32 / 16.;
                            Vec3::new(sx * x + s * rx * a.sin(), y * s, s * (z + rz * a.cos()))
                        })
                        .collect()
                })
                .collect();
            loft_profiles(&profiles, true, true, budgets)
        };
        let shoulder = params.shoulder_width * 0.46;
        let reach = if sx > 0. { 0.19 } else { 0.045 };
        let wx = shoulder + 0.064 * s;
        let wy = if sx > 0. { 0.96 } else { 0.865 };
        let arm = limb(&[
            (wy, wx, reach, 0.036, 0.036),
            (wy + 0.045, wx, reach * 0.8, 0.039, 0.041),
            (wy + 0.055, wx, reach * 0.77, 0.049, 0.048),
            (1.075, wx + 0.013 * s, reach * 0.4, 0.057, 0.057),
            (1.13, wx + 0.014 * s, -0.012, 0.051, 0.056),
            (1.23, wx - 0.008 * s, -0.018, 0.06, 0.068),
            (1.33, shoulder + 0.018 * s, 0., 0.069, 0.076),
            (1.38, shoulder, 0., 0.061, 0.065),
            (1.41, shoulder - 0.015 * s, 0., 0.032, 0.038),
        ])?;
        parts.push(RecipePart {
            name: format!("arm_{side}"),
            mesh: arm,
            transform: Transform::IDENTITY,
            suggested_material: "cotton".into(),
            region: "arms".into(),
        });

        let wrist = Vec3::new(sx * wx, (wy + 0.012) * s, reach * s);
        let hand = generate_articulated_hand(
            &HandParams {
                palm_width: 0.073 * s,
                palm_length: 0.082 * s,
                finger_curl_rad: 0.54,
                ..Default::default()
            },
            budgets,
        )?;
        let mut hand = hand;
        for p in &mut hand {
            for v in &mut p.mesh.vertices {
                let q = v.position + p.transform.translation;
                v.position = wrist + Vec3::new(sx * q.y, -q.z, -q.x);
            }
            if sx < 0. {
                for face in &mut p.mesh.faces {
                    face.vertices.reverse();
                }
            }
            for face in &mut p.mesh.faces {
                face.region.clone_from(&p.name);
            }
            crate::sculpt::recompute_normals(&mut p.mesh);
        }
        let refs: Vec<_> = hand.iter().map(|part| &part.mesh).collect();
        parts.push(RecipePart {
            name: format!("hand_{side}"),
            mesh: crate::modeling::join_meshes(&refs),
            transform: Transform::IDENTITY,
            suggested_material: "anime_skin".into(),
            region: "hands".into(),
        });
        let hip = params.hip_width * 0.24;
        let ankle = hip + (0.045 + sx * 0.022) * s;
        let step = -sx * 0.085;
        let leg = limb(&[
            (0.058, ankle, step, 0.049, 0.056),
            (0.13, ankle, step, 0.048, 0.056),
            (0.16, ankle, step, 0.056, 0.062),
            (0.29, ankle - 0.009 * s, step * 0.74 - 0.016, 0.065, 0.075),
            (0.41, hip + 0.02 * s, step * 0.55, 0.058, 0.062),
            (0.47, hip + 0.017 * s, step * 0.5 + 0.026, 0.062, 0.069),
            (0.53, hip + 0.014 * s, step * 0.38 + 0.02, 0.06, 0.068),
            (0.72, hip + 0.009 * s, step * 0.19, 0.079, 0.092),
            (0.86, hip, 0., 0.083, 0.103),
            (0.91, hip, 0., 0.068, 0.084),
        ])?;
        parts.push(RecipePart {
            name: format!("leg_{side}"),
            mesh: leg,
            transform: Transform::IDENTITY,
            suggested_material: "denim".into(),
            region: "legs".into(),
        });

        // Sculpted boot foot strictly grounded at y = 0
        let foot = build_outward_ellipsoid(
            Vec3::new(sx * ankle, 0.045 * s, (step + 0.045) * s),
            Vec3::new(0.052 * s, 0.045 * s, 0.115 * s),
            16,
            12,
            "foot",
            [1.0, 1.0, 1.0, 1.0],
        );
        parts.push(RecipePart {
            name: format!("foot_{side}"),
            mesh: foot,
            transform: Transform::IDENTITY,
            suggested_material: "leather".into(),
            region: "boots".into(),
        });
    }

    Ok(parts)
}

/// Parameters for an articulated 5-finger hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandParams {
    pub palm_width: f32,
    pub palm_length: f32,
    pub finger_curl_rad: f32,
    pub finger_spread_rad: f32,
}

impl Default for HandParams {
    fn default() -> Self {
        Self {
            palm_width: 0.085,
            palm_length: 0.095,
            finger_curl_rad: 0.25,
            finger_spread_rad: 0.08,
        }
    }
}

/// Generate a palm + 5 individually modelled multi-joint fingers.
pub fn generate_articulated_hand(
    params: &HandParams,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let opts = PrimitiveOptions::default();
    let mut parts = Vec::new();
    let pw = params.palm_width.clamp(0.04, 0.25);
    let pl = params.palm_length.clamp(0.05, 0.25);

    let palm = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: pw,
            height: pw * 0.28,
            depth: pl,
            radius: pw * 0.10,
            segments: 3,
        },
        &opts,
        budgets,
    )?;
    parts.push(RecipePart {
        name: "hand_palm".into(),
        mesh: palm,
        transform: Transform::from_translation(Vec3::new(0.0, 0.0, pl * 0.5)),
        suggested_material: "anime_skin".into(),
        region: "hand".into(),
    });

    let finger_specs = [
        ("thumb", -0.52_f32, 0.35_f32, pl * 0.58, pw * 0.11),
        ("index", -0.34, 1.0, pl * 0.85, pw * 0.095),
        ("middle", -0.10, 1.0, pl * 0.94, pw * 0.098),
        ("ring", 0.14, 1.0, pl * 0.86, pw * 0.092),
        ("pinky", 0.38, 1.0, pl * 0.68, pw * 0.082),
    ];

    for (fname, x_frac, z_frac, flen, frad) in finger_specs {
        let base = Vec3::new(x_frac * pw, 0.0, z_frac * pl);
        let spread = x_frac * params.finger_spread_rad;
        let curl = params.finger_curl_rad;
        let dir0 = Vec3::new(spread.sin(), -curl.sin() * 0.2, spread.cos()).normalize();
        let p1 = base + dir0 * (flen * 0.42);
        let p2 = p1
            + Vec3::new(spread.sin() * 0.5, -curl.sin() * 0.7, spread.cos()).normalize()
                * (flen * 0.34);
        let p3 = p2
            + Vec3::new(spread.sin() * 0.3, -curl.sin(), spread.cos()).normalize() * (flen * 0.24);
        let curve = Curve3D::CatmullRom {
            points: vec![base, p1, p2, p3],
            closed: false,
            tension: 0.4,
        };
        let finger = tube_along_curve(&curve, frad, 8, 0.004, true, budgets)?;
        parts.push(RecipePart {
            name: format!("finger_{fname}"),
            mesh: finger,
            transform: Transform::IDENTITY,
            suggested_material: "anime_skin".into(),
            region: "fingers".into(),
        });
    }
    Ok(parts)
}

/// Guide curve specification for a single volumetric hair clump or alpha hair card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HairClumpSpec {
    pub name: String,
    pub guide_points: Vec<Vec3>,
    pub root_width: f32,
    pub tip_width: f32,
    pub thickness: f32,
}

/// Generate volumetric tapered hair clumps along Catmull-Rom guide curves with root-to-tip UVs.
pub fn generate_hair_clumps(
    clumps: &[HairClumpSpec],
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let mut parts = Vec::new();
    for clump in clumps {
        if clump.guide_points.len() < 2 {
            continue;
        }
        let curve = Curve3D::CatmullRom {
            points: clump.guide_points.clone(),
            closed: false,
            tension: 0.5,
        };
        let samples = 10usize;
        let ring_pts = 8usize;
        let mut profiles = Vec::with_capacity(samples);
        for i in 0..samples {
            let t = i as f32 / (samples - 1) as f32;
            let p = curve.evaluate(t);
            let tan = normalize_safe(curve.tangent(t), Vec3::NEG_Y);
            let side = normalize_safe(tan.cross(Vec3::Z), Vec3::X);
            let up = normalize_safe(side.cross(tan), Vec3::Z);
            let env = (1.0 - t.powf(1.6)).max(0.08);
            let w = (clump.root_width * (1.0 - t) + clump.tip_width * t) * env;
            let th = clump.thickness * env;
            let ring: Vec<Vec3> = (0..ring_pts)
                .map(|k| {
                    let a = (k as f32 / ring_pts as f32) * TAU;
                    p + side * (a.cos() * w) + up * (a.sin() * th)
                })
                .collect();
            profiles.push(ring);
        }
        let mesh = loft_profiles(&profiles, true, true, budgets)?;
        parts.push(RecipePart {
            name: clump.name.clone(),
            mesh,
            transform: Transform::IDENTITY,
            suggested_material: "anime_hair".into(),
            region: "hair".into(),
        });
    }
    Ok(parts)
}

/// Generate low-poly curved hair cards (intentional open surfaces with clean [0,1] root-to-tip UVs).
pub fn generate_hair_cards(clumps: &[HairClumpSpec]) -> Vec<RecipePart> {
    let mut parts = Vec::new();
    for clump in clumps {
        if clump.guide_points.len() < 2 {
            continue;
        }
        let curve = Curve3D::CatmullRom {
            points: clump.guide_points.clone(),
            closed: false,
            tension: 0.5,
        };
        let mut mesh = EditableMesh::empty();
        let steps = 8usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = curve.evaluate(t);
            let tan = normalize_safe(curve.tangent(t), Vec3::NEG_Y);
            let side = normalize_safe(tan.cross(Vec3::Z), Vec3::X);
            let half_w = (clump.root_width * (1.0 - t) + clump.tip_width * t) * 0.5;
            mesh.add_vertex(EditVertex::new(p - side * half_w).with_uv(Vec2::new(0.0, t)));
            mesh.add_vertex(EditVertex::new(p + side * half_w).with_uv(Vec2::new(1.0, t)));
        }
        for i in 0..steps as u32 {
            let a = i * 2;
            let b = a + 1;
            let c = a + 3;
            let d = a + 2;
            mesh.add_face(EditFace::new(vec![a, b, c, d]));
        }
        crate::sculpt::recompute_normals(&mut mesh);
        parts.push(RecipePart {
            name: format!("{}_card", clump.name),
            mesh,
            transform: Transform::IDENTITY,
            suggested_material: "anime_hair".into(),
            region: "hair_cards".into(),
        });
    }
    parts
}

/// Specification for a draped clothing panel with seam folds and gravity relaxation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClothPanelSpec {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub seg_x: u32,
    pub seg_y: u32,
    pub fold_amplitude: f32,
    pub fold_frequency: f32,
    pub drape_sag: f32,
    pub relax_iterations: u32,
}

impl Default for ClothPanelSpec {
    fn default() -> Self {
        Self {
            name: "garment_panel".into(),
            width: 0.45,
            height: 0.65,
            seg_x: 16,
            seg_y: 20,
            fold_amplitude: 0.018,
            fold_frequency: 3.5,
            drape_sag: 0.04,
            relax_iterations: 6,
        }
    }
}

/// Generate a draped cloth panel (pinned along top seam `v = 1`, relaxed with gravity & pleat folds).
pub fn generate_draped_cloth_panel(
    spec: &ClothPanelSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<RecipePart> {
    let sx = spec.seg_x.clamp(4, 64) as usize;
    let sy = spec.seg_y.clamp(4, 64) as usize;
    budgets.check_triangles(sx * sy * 2)?;

    let mut pos = Vec::with_capacity((sx + 1) * (sy + 1));
    let mut uvs = Vec::with_capacity((sx + 1) * (sy + 1));
    let rest_dx = spec.width / sx as f32;
    let rest_dy = spec.height / sy as f32;

    for iy in 0..=sy {
        let v = iy as f32 / sy as f32;
        let free = (1.0 - v).powf(1.3);
        for ix in 0..=sx {
            let u = ix as f32 / sx as f32;
            let x = (u - 0.5) * spec.width;
            let y =
                v * spec.height - free * spec.drape_sag * (1.0 - (u - 0.5).abs() * 1.4).max(0.0);
            let z = (u * spec.fold_frequency * TAU).sin() * spec.fold_amplitude * free;
            pos.push(Vec3::new(x, y, z));
            uvs.push(Vec2::new(u, v));
        }
    }

    let stride = sx + 1;
    let iters = spec.relax_iterations.min(20);
    for _ in 0..iters {
        for iy in 0..sy {
            for ix in 0..=sx {
                let i = iy * stride + ix;
                if ix < sx {
                    let j = i + 1;
                    let d = pos[j] - pos[i];
                    let len = d.length().max(1e-6);
                    let corr = d * ((len - rest_dx) / len * 0.35);
                    pos[i] += corr;
                    pos[j] -= corr;
                }
                let up = (iy + 1) * stride + ix;
                let d = pos[up] - pos[i];
                let len = d.length().max(1e-6);
                let corr = d * ((len - rest_dy) / len * 0.45);
                pos[i] += corr;
                if iy + 1 < sy {
                    pos[up] -= corr * 0.5;
                }
            }
        }
    }

    let mut mesh = EditableMesh::empty();
    for (p, uv) in pos.into_iter().zip(uvs) {
        mesh.add_vertex(EditVertex::new(p).with_uv(uv));
    }
    for iy in 0..sy as u32 {
        for ix in 0..sx as u32 {
            let a = iy * stride as u32 + ix;
            let b = a + 1;
            let c = (iy + 1) * stride as u32 + ix + 1;
            let d = (iy + 1) * stride as u32 + ix;
            mesh.add_face(EditFace::new(vec![a, b, c, d]).with_region("clothing"));
        }
    }
    crate::sculpt::recompute_normals(&mut mesh);

    Ok(RecipePart {
        name: spec.name.clone(),
        mesh,
        transform: Transform::IDENTITY,
        suggested_material: "cotton".into(),
        region: "clothing".into(),
    })
}

/// Ellipsoidal body collider used to push fitted garments outward and prevent skin clipping.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BodyColliderEllipsoid {
    pub center: Vec3,
    pub radii: Vec3,
}

/// Push all vertices of a cloth/garment mesh cleanly outside a list of body colliders by `min_clearance`.
/// Returns the number of vertices pushed out.
pub fn resolve_cloth_body_penetrations(
    garment: &mut EditableMesh,
    colliders: &[BodyColliderEllipsoid],
    min_clearance: f32,
) -> usize {
    let mut pushed = 0usize;
    let clr = min_clearance.max(0.002);
    for v in &mut garment.vertices {
        let mut moved = false;
        for col in colliders {
            let next = project_outside_ellipsoid(v.position, col.center, col.radii, clr);
            if (next - v.position).length_squared() > 1e-10 {
                v.position = next;
                moved = true;
            }
        }
        if moved {
            pushed += 1;
        }
    }
    if pushed > 0 {
        crate::sculpt::recompute_normals(garment);
    }
    pushed
}

/// Count how many garment vertices penetrate inside any body collider (ignoring `clearance`).
#[must_use]
pub fn count_cloth_body_penetrations(
    garment: &EditableMesh,
    colliders: &[BodyColliderEllipsoid],
) -> usize {
    let mut count = 0usize;
    for v in &garment.vertices {
        for col in colliders {
            let rel = v.position - col.center;
            let d = ((rel.x / col.radii.x.max(1e-4)).powi(2)
                + (rel.y / col.radii.y.max(1e-4)).powi(2)
                + (rel.z / col.radii.z.max(1e-4)).powi(2))
            .sqrt();
            if d < 0.995 {
                count += 1;
                break;
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::validate_mesh;

    #[test]
    fn ellipsoid_poles_are_closed_outward_with_a_split_uv_seam() {
        for x in [-0.04, 0.04] {
            let center = Vec3::new(x, 0.15, 0.11);
            let mesh = build_outward_ellipsoid(
                center,
                Vec3::new(0.02, 0.015, 0.008),
                24,
                18,
                "eye",
                [1.0; 4],
            );
            let render = mesh.to_render_mesh();
            let report = validate_mesh(&render, false);
            assert_eq!(report.stats.degenerate_triangles, 0);
            assert_eq!(report.stats.boundary_edges, 0);
            assert!(report.valid, "{:?}", report.defects);
            for tri in render.indices.chunks_exact(3) {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| render.positions[i as usize]);
                assert!((b - a).cross(c - a).dot(a - center) > 0.0);
            }
            for row in mesh.vertices[..17 * 25].chunks_exact(25) {
                assert_eq!(row[0].position, row[24].position);
                assert_eq!(row[0].normal, row[24].normal);
                assert_eq!(row[0].uv.x, 0.0);
                assert_eq!(row[24].uv.x, 1.0);
            }
        }
    }

    #[test]
    fn scalp_only_opens_at_the_hairline() {
        let hair =
            generate_scalp_capped_hair(&Default::default(), &ResourceBudgets::default()).unwrap();
        let cap = validate_mesh(&hair[0].mesh.to_render_mesh(), false);
        assert_eq!(cap.stats.degenerate_triangles, 0);
        assert_eq!(cap.stats.boundary_edges, 36);
        assert!(cap.valid, "{:?}", cap.defects);
    }

    #[test]
    fn cranium_closed_and_parts_valid_at_proportion_limits() {
        for (head_height, eye_scale, ear_scale, stylization) in
            [(0.14, 0.6, 0.5, 0.0), (0.65, 1.5, 1.5, 1.0)]
        {
            let params = AnatomicalHeadParams {
                head_height,
                eye_scale,
                ear_scale,
                stylization,
                ..Default::default()
            };
            for part in generate_stylised_head(&params, &ResourceBudgets::default()).unwrap() {
                let report = validate_mesh(&part.mesh.to_render_mesh(), false);
                assert!(report.valid, "{} {:?}", part.name, report.defects);
                if part.name == "cranium_jaw" {
                    assert_eq!(report.stats.boundary_edges, 0);
                }
            }
        }
    }

    #[test]
    fn eyelids_frame_a_wider_than_tall_eye() {
        for stylization in [0., 1.] {
            let params = AnatomicalHeadParams {
                stylization,
                ..Default::default()
            };
            let parts = generate_stylised_head(&params, &Default::default()).unwrap();
            let bounds = |name: &str| {
                parts
                    .iter()
                    .find(|p| p.name == name)
                    .unwrap()
                    .mesh
                    .to_render_mesh()
                    .aabb()
            };
            let white = bounds("sclera_right");
            assert!(white.size().x > white.size().y * 1.5);
            assert!(bounds("eyelid_right").max.y > white.max.y);
            assert!(bounds("iris_right").max.z > white.max.z);
        }
    }

    #[test]
    fn body_has_fingers_and_weight_shift() {
        let parts =
            generate_skeleton_guided_body(&Default::default(), &Default::default()).unwrap();
        assert_eq!(
            parts
                .iter()
                .flat_map(|p| p.mesh.faces.iter().map(move |f| (&p.name, &f.region)))
                .filter(|(_, region)| region.starts_with("finger_"))
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            10
        );
        let feet: Vec<_> = parts
            .iter()
            .filter(|p| p.name.starts_with("foot_"))
            .map(|p| p.mesh.to_render_mesh().aabb())
            .collect();
        assert!((feet[0].center().z - feet[1].center().z).abs() > 0.10);
        for p in parts {
            assert!(
                validate_mesh(&p.mesh.to_render_mesh(), false).valid,
                "{}",
                p.name
            );
        }
    }

    #[test]
    fn realistic_eye_spacing_tracks_reference_at_both_scales() {
        for h in [0.14, 0.65] {
            let params = AnatomicalHeadParams {
                head_height: h,
                stylization: 0.,
                ..Default::default()
            };
            let parts = generate_stylised_head(&params, &ResourceBudgets::default()).unwrap();
            let center = |side: &str| {
                parts
                    .iter()
                    .find(|part| part.name == side)
                    .unwrap()
                    .mesh
                    .to_render_mesh()
                    .aabb()
                    .center()
            };
            let distance = center("sclera_right").x - center("sclera_left").x;
            assert!((distance / h - 0.2675).abs() < 0.001, "{}", distance / h);
        }
    }

    #[test]
    fn fringe_clears_the_eye_line() {
        let params = ScalpHairParams::default();
        let hair = generate_scalp_capped_hair(&params, &ResourceBudgets::default()).unwrap();
        let mesh = &hair[1].mesh;
        for v in &mesh.vertices {
            let p = v.position - params.skull_center;
            if p.z > params.skull_radii.z * 0.8 && p.x.abs() < params.skull_radii.x * 0.65 {
                assert!(p.y > params.skull_radii.y * 0.2, "{p:?}");
            }
        }
    }
}
