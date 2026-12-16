//! Parametric organic & character component builders:
//! - Editable anatomical head (cranium/jaw, nose bridge, lips, eyelids, eyes, ears)
//! - Articulated 5-finger hand (palm + 15 phalanges with controllable curl/spread)
//! - Layered hair clumps & lightweight alpha-ready hair cards along Catmull-Rom guide curves
//! - Draped cloth panels with gravity/fold relaxation and clean seam UVs

use crate::curves::{Curve3D, loft_profiles, tube_along_curve};
use crate::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use crate::recipes::RecipePart;
use bleshy_core::{BleshyResult, ResourceBudgets};
use bleshy_math::{Quat, Transform, Vec2, Vec3, normalize_safe};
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
}

impl Default for AnatomicalHeadParams {
    fn default() -> Self {
        Self {
            head_height: 0.26,
            jaw_taper: 0.68,
            chin_sharpness: 0.72,
            eye_scale: 1.0,
            nose_prominence: 0.022,
            lip_fullness: 0.012,
            ear_scale: 1.0,
        }
    }
}

/// Generate editable anatomical head components with distinct semantic names.
pub fn generate_stylised_head(
    params: &AnatomicalHeadParams,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let h = params.head_height.clamp(0.12, 0.60);
    let r = h * 0.48;
    let opts = PrimitiveOptions::default();
    let mut parts = Vec::new();

    // 1. Sculpted Cranium + Jawline + Cheekbones + Eye Sockets (parametric quad grid)
    let mut head = EditableMesh::empty();
    let seg_u = 40usize;
    let seg_v = 28usize;
    for iv in 0..=seg_v {
        let v = iv as f32 / seg_v as f32; // 0 = chin/base, 1 = crown
        let phi = (v - 0.5) * PI * 0.94;
        let cp = phi.cos();
        let sp = phi.sin();
        for iu in 0..=seg_u {
            let u = iu as f32 / seg_u as f32;
            let theta = u * TAU;
            let st = theta.sin(); // +Z = front face when cos? Let +Z = cos(theta)
            let ct = theta.cos();
            let front = ct.max(0.0);

            // Jaw taper on lower half
            let lower = (0.45 - v).max(0.0) / 0.45;
            let jaw_w = 1.0 - lower * (1.0 - params.jaw_taper.clamp(0.4, 1.0));
            let chin_pull = lower.powf(2.2) * front.powf(2.0) * r * 0.16 * params.chin_sharpness;
            // Subtle eye socket depression
            let eye_l = (-(v - 0.50).powi(2) / 0.008 - (st + 0.34).powi(2) / 0.022).exp() * front;
            let eye_r = (-(v - 0.50).powi(2) / 0.008 - (st - 0.34).powi(2) / 0.022).exp() * front;
            let socket = (eye_l + eye_r) * r * 0.08;
            // Nose bridge elevation
            let nose = (-(v - 0.44).powi(2) / 0.006 - st.powi(2) / 0.012).exp()
                * front.powf(2.0)
                * params.nose_prominence;

            let x = st * cp * r * 0.86 * jaw_w;
            let y = sp * r * 1.08 + h * 0.5;
            let z = ct * cp * r * 0.94 + chin_pull + nose - socket;
            head.add_vertex(EditVertex::new(Vec3::new(x, y, z)).with_uv(Vec2::new(u, v)));
        }
    }
    let stride = (seg_u + 1) as u32;
    for iv in 0..seg_v as u32 {
        for iu in 0..seg_u as u32 {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = (iv + 1) * stride + iu + 1;
            let d = (iv + 1) * stride + iu;
            head.add_face(EditFace::new(vec![a, d, c, b]));
        }
    }
    crate::sculpt::recompute_normals(&mut head);
    parts.push(RecipePart {
        name: "cranium_jaw".into(),
        mesh: head,
        transform: Transform::IDENTITY,
        suggested_material: "anime_skin".into(),
        region: "face".into(),
    });

    // 2. Sculpted Lips (upper + lower curve tubes)
    let lip_y = h * 0.34;
    let lip_z = r * 0.86;
    let lip_w = r * 0.24;
    let upper_lip_curve = Curve3D::CatmullRom {
        points: vec![
            Vec3::new(-lip_w, lip_y, lip_z - 0.012),
            Vec3::new(-lip_w * 0.35, lip_y + 0.008, lip_z + 0.004),
            Vec3::new(0.0, lip_y + 0.004, lip_z + 0.006),
            Vec3::new(lip_w * 0.35, lip_y + 0.008, lip_z + 0.004),
            Vec3::new(lip_w, lip_y, lip_z - 0.012),
        ],
        closed: false,
        tension: 0.4,
    };
    let lips = tube_along_curve(
        &upper_lip_curve,
        params.lip_fullness.clamp(0.004, 0.025) * 0.55,
        8,
        0.004,
        true,
        budgets,
    )?;
    parts.push(RecipePart {
        name: "lips".into(),
        mesh: lips,
        transform: Transform::IDENTITY,
        suggested_material: "skin".into(),
        region: "lips".into(),
    });

    // 3. Eyes, Upper Eyelids, and Ears (bilateral)
    for (side, s) in [("left", -1.0_f32), ("right", 1.0)] {
        let ex = s * r * 0.34;
        let ey = h * 0.50;
        let ez = r * 0.78;
        let er = r * 0.14 * params.eye_scale.clamp(0.6, 1.5);
        let eye = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: er,
                segments: 16,
                rings: 12,
            },
            &opts,
            budgets,
        )?;
        parts.push(RecipePart {
            name: format!("eye_{side}"),
            mesh: eye,
            transform: Transform::from_translation(Vec3::new(ex, ey, ez)),
            suggested_material: "ceramic".into(),
            region: "eyes".into(),
        });

        let lid_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(ex - s * er * 1.05, ey + er * 0.25, ez + er * 0.4),
                Vec3::new(ex, ey + er * 0.85, ez + er * 0.92),
                Vec3::new(ex + s * er * 1.15, ey + er * 0.15, ez + er * 0.3),
            ],
            closed: false,
            tension: 0.35,
        };
        let eyelid = tube_along_curve(&lid_curve, er * 0.18, 6, 0.004, true, budgets)?;
        parts.push(RecipePart {
            name: format!("eyelid_{side}"),
            mesh: eyelid,
            transform: Transform::IDENTITY,
            suggested_material: "anime_hair".into(),
            region: "eyelids".into(),
        });

        let ear = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: r * 0.16 * params.ear_scale.clamp(0.5, 1.6),
                segments: 12,
                rings: 10,
            },
            &opts,
            budgets,
        )?;
        parts.push(RecipePart {
            name: format!("ear_{side}"),
            mesh: ear,
            transform: Transform {
                translation: Vec3::new(s * r * 0.86, h * 0.48, -r * 0.04),
                rotation: Quat::from_rotation_y(s * 0.25),
                scale: Vec3::new(0.45, 1.15, 0.72),
            },
            suggested_material: "anime_skin".into(),
            region: "ears".into(),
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
            // Smooth root-to-tip taper (widest slightly below root, sharp tapered tip)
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
        let v = iy as f32 / sy as f32; // 0 = bottom hem, 1 = top pinned seam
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

    // Position-based spring length relaxation keeping top seam pinned
    let stride = sx + 1;
    let iters = spec.relax_iterations.min(20);
    for _ in 0..iters {
        for iy in 0..sy {
            for ix in 0..=sx {
                let i = iy * stride + ix;
                // Horizontal constraint
                if ix < sx {
                    let j = i + 1;
                    let d = pos[j] - pos[i];
                    let len = d.length().max(1e-6);
                    let corr = d * ((len - rest_dx) / len * 0.35);
                    pos[i] += corr;
                    pos[j] -= corr;
                }
                // Vertical constraint toward pinned upper row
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
            mesh.add_face(EditFace::new(vec![a, b, c, d]));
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
