//! High-level parametric modelling recipes for AI agents and procedural workflows.
//!
//! Each recipe produces a structured multi-part assembly (`Vec<RecipePart>`) with stable
//! semantic part names, editable topology, transforms, and suggested material presets —
//! letting agents build complex multi-component assets in a single compact command.

use crate::curves::{Curve3D, loft_profiles, revolve_profile, tube_along_curve};
use crate::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_core::{BleshyResult, ResourceBudgets};
use bleshy_math::{Quat, Transform, Vec3};
use bleshy_mesh::EditableMesh;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

fn xform(translation: Vec3, rotation: Quat, scale: Vec3) -> Transform {
    Transform {
        translation,
        rotation,
        scale,
    }
}

/// One semantic part produced by a parametric recipe.
#[derive(Debug, Clone)]
pub struct RecipePart {
    pub name: String,
    pub mesh: EditableMesh,
    pub transform: Transform,
    pub suggested_material: String,
    pub region: String,
}

/// Reusable high-level parametric recipe specifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "recipe", rename_all = "snake_case")]
pub enum RecipeSpec {
    MechanicalEnclosure {
        #[serde(default = "d_12")]
        width: f32,
        #[serde(default = "d_07")]
        height: f32,
        #[serde(default = "d_09")]
        depth: f32,
        #[serde(default = "d_008")]
        corner_radius: f32,
        #[serde(default = "d_4")]
        vent_slots: u32,
    },
    SciFiHelmet {
        #[serde(default = "d_028")]
        radius: f32,
        #[serde(default = "d_012")]
        visor_height: f32,
        #[serde(default = "d_004")]
        crest_height: f32,
    },
    RobotLimb {
        #[serde(default = "d_055")]
        upper_len: f32,
        #[serde(default = "d_05")]
        lower_len: f32,
        #[serde(default = "d_012")]
        joint_radius: f32,
    },
    ArchitecturalBay {
        #[serde(default = "d_24")]
        width: f32,
        #[serde(default = "d_32")]
        height: f32,
        #[serde(default = "d_06")]
        depth: f32,
    },
    Wristwatch {
        #[serde(default = "d_022")]
        case_radius: f32,
        #[serde(default = "d_006")]
        case_thickness: f32,
        #[serde(default = "d_020")]
        strap_width: f32,
    },
    ChairFurniture {
        #[serde(default = "d_055")]
        seat_width: f32,
        #[serde(default = "d_05")]
        seat_depth: f32,
        #[serde(default = "d_045")]
        seat_height: f32,
        #[serde(default = "d_05")]
        back_height: f32,
    },
    OrganicTree {
        #[serde(default = "d_24")]
        trunk_height: f32,
        #[serde(default = "d_018")]
        trunk_radius: f32,
        #[serde(default = "d_12")]
        canopy_radius: f32,
    },
    CharacterBustBase {
        #[serde(default = "d_026")]
        head_height: f32,
        #[serde(default = "d_012")]
        neck_height: f32,
        #[serde(default = "d_042")]
        shoulder_width: f32,
    },
}

fn d_12() -> f32 {
    1.2
}
fn d_07() -> f32 {
    0.7
}
fn d_09() -> f32 {
    0.9
}
fn d_008() -> f32 {
    0.08
}
fn d_4() -> u32 {
    4
}
fn d_028() -> f32 {
    0.28
}
fn d_012() -> f32 {
    0.12
}
fn d_004() -> f32 {
    0.04
}
fn d_055() -> f32 {
    0.55
}
fn d_05() -> f32 {
    0.5
}
fn d_24() -> f32 {
    2.4
}
fn d_32() -> f32 {
    3.2
}
fn d_06() -> f32 {
    0.6
}
fn d_022() -> f32 {
    0.22
}
fn d_006() -> f32 {
    0.06
}
fn d_020() -> f32 {
    0.20
}
fn d_045() -> f32 {
    0.45
}
fn d_018() -> f32 {
    0.18
}
fn d_026() -> f32 {
    0.26
}
fn d_042() -> f32 {
    0.42
}

/// Generate all semantic parts for a high-level parametric recipe.
pub fn generate_recipe(
    spec: &RecipeSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let opts = PrimitiveOptions::default();
    let mut parts = Vec::new();

    match *spec {
        RecipeSpec::MechanicalEnclosure {
            width,
            height,
            depth,
            corner_radius,
            vent_slots,
        } => {
            let chassis = generate_primitive(
                &PrimitiveSpec::RoundedCube {
                    width: width.max(0.2),
                    height: height.max(0.2),
                    depth: depth.max(0.2),
                    radius: corner_radius.clamp(0.01, width.min(height).min(depth) * 0.25),
                    segments: 4,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "enclosure_chassis".into(),
                mesh: chassis,
                transform: Transform::from_translation(Vec3::new(0.0, height * 0.5, 0.0)),
                suggested_material: "brushed_steel".into(),
                region: "chassis".into(),
            });

            // Front bezel frame
            let bezel = generate_primitive(
                &PrimitiveSpec::Box {
                    width: width * 0.86,
                    height: height * 0.72,
                    depth: 0.04,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "front_bezel".into(),
                mesh: bezel,
                transform: Transform::from_translation(Vec3::new(
                    0.0,
                    height * 0.52,
                    depth * 0.5 + 0.015,
                )),
                suggested_material: "painted_metal".into(),
                region: "bezel".into(),
            });

            // Cooling vent ribs
            let n_vents = vent_slots.clamp(1, 12);
            let slot_w = width * 0.55;
            for i in 0..n_vents {
                let t = (i as f32 + 0.5) / n_vents as f32 - 0.5;
                let rib = generate_primitive(
                    &PrimitiveSpec::Box {
                        width: slot_w,
                        height: 0.02,
                        depth: 0.03,
                    },
                    &opts,
                    budgets,
                )?;
                parts.push(RecipePart {
                    name: format!("vent_rib_{i}"),
                    mesh: rib,
                    transform: Transform::from_translation(Vec3::new(
                        0.0,
                        height * 0.5 + t * height * 0.45,
                        depth * 0.5 + 0.03,
                    )),
                    suggested_material: "rubber".into(),
                    region: "vents".into(),
                });
            }

            // Corner fasteners
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let bolt = generate_primitive(
                    &PrimitiveSpec::Cylinder {
                        radius: 0.025,
                        height: 0.03,
                        segments: 12,
                        capped: true,
                    },
                    &opts,
                    budgets,
                )?;
                parts.push(RecipePart {
                    name: format!(
                        "bolt_{}_{}",
                        if sx > 0.0 { "r" } else { "l" },
                        if sy > 0.0 { "t" } else { "b" }
                    ),
                    mesh: bolt,
                    transform: Transform::from_translation(Vec3::new(
                        sx * width * 0.38,
                        height * 0.5 + sy * height * 0.30,
                        depth * 0.5 + 0.03,
                    )),
                    suggested_material: "polished_steel".into(),
                    region: "fasteners".into(),
                });
            }
        }
        RecipeSpec::SciFiHelmet {
            radius,
            visor_height,
            crest_height,
        } => {
            let r = radius.max(0.1);
            let shell = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: r,
                    segments: 32,
                    rings: 20,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "helmet_shell".into(),
                mesh: shell,
                transform: xform(
                    Vec3::new(0.0, r, 0.0),
                    Quat::IDENTITY,
                    Vec3::new(0.92, 1.04, 1.08),
                ),
                suggested_material: "painted_metal".into(),
                region: "shell".into(),
            });

            let visor = generate_primitive(
                &PrimitiveSpec::Cylinder {
                    radius: r * 0.94,
                    height: visor_height.max(0.04),
                    segments: 28,
                    capped: true,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "helmet_visor".into(),
                mesh: visor,
                transform: xform(
                    Vec3::new(0.0, r * 0.96, r * 0.14),
                    Quat::IDENTITY,
                    Vec3::new(0.92, 1.0, 0.98),
                ),
                suggested_material: "glass".into(),
                region: "visor".into(),
            });

            let crest = generate_primitive(
                &PrimitiveSpec::Box {
                    width: r * 0.16,
                    height: crest_height.max(0.02),
                    depth: r * 1.45,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "helmet_crest".into(),
                mesh: crest,
                transform: Transform::from_translation(Vec3::new(
                    0.0,
                    r * 2.0 + crest_height * 0.25,
                    -r * 0.05,
                )),
                suggested_material: "brushed_steel".into(),
                region: "crest".into(),
            });

            let chin = generate_primitive(
                &PrimitiveSpec::RoundedCube {
                    width: r * 0.9,
                    height: r * 0.42,
                    depth: r * 0.65,
                    radius: r * 0.08,
                    segments: 3,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "chin_guard".into(),
                mesh: chin,
                transform: Transform::from_translation(Vec3::new(0.0, r * 0.36, r * 0.56)),
                suggested_material: "rubber".into(),
                region: "chin".into(),
            });
        }
        RecipeSpec::RobotLimb {
            upper_len,
            lower_len,
            joint_radius,
        } => {
            let jr = joint_radius.max(0.03);
            let shoulder = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: jr * 1.15,
                    segments: 20,
                    rings: 14,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "shoulder_joint".into(),
                mesh: shoulder,
                transform: Transform::from_translation(Vec3::new(0.0, upper_len + lower_len, 0.0)),
                suggested_material: "brushed_steel".into(),
                region: "joint".into(),
            });

            let upper = generate_primitive(
                &PrimitiveSpec::Cylinder {
                    radius: jr * 0.72,
                    height: upper_len.max(0.1),
                    segments: 20,
                    capped: true,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "upper_arm".into(),
                mesh: upper,
                transform: Transform::from_translation(Vec3::new(
                    0.0,
                    lower_len + upper_len * 0.5,
                    0.0,
                )),
                suggested_material: "painted_metal".into(),
                region: "armour".into(),
            });

            let elbow = generate_primitive(
                &PrimitiveSpec::Cylinder {
                    radius: jr,
                    height: jr * 1.8,
                    segments: 20,
                    capped: true,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "elbow_hinge".into(),
                mesh: elbow,
                transform: xform(
                    Vec3::new(0.0, lower_len, 0.0),
                    Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                    Vec3::ONE,
                ),
                suggested_material: "polished_steel".into(),
                region: "joint".into(),
            });

            let forearm = generate_primitive(
                &PrimitiveSpec::Cylinder {
                    radius: jr * 0.65,
                    height: lower_len.max(0.1),
                    segments: 20,
                    capped: true,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "forearm".into(),
                mesh: forearm,
                transform: Transform::from_translation(Vec3::new(0.0, lower_len * 0.5, 0.0)),
                suggested_material: "painted_metal".into(),
                region: "armour".into(),
            });

            // Hydraulic cable via curve tube
            let curve = Curve3D::CatmullRom {
                points: vec![
                    Vec3::new(jr * 0.9, upper_len + lower_len * 0.8, 0.0),
                    Vec3::new(jr * 1.3, lower_len + 0.04, jr * 0.4),
                    Vec3::new(jr * 0.8, lower_len * 0.35, 0.0),
                ],
                closed: false,
                tension: 0.5,
            };
            let cable = tube_along_curve(&curve, jr * 0.16, 10, 0.02, true, budgets)?;
            parts.push(RecipePart {
                name: "hydraulic_cable".into(),
                mesh: cable,
                transform: Transform::IDENTITY,
                suggested_material: "rubber".into(),
                region: "cable".into(),
            });
        }
        RecipeSpec::ArchitecturalBay {
            width,
            height,
            depth,
        } => {
            let col_r = (width * 0.08).clamp(0.08, 0.35);
            for (side, sx) in [("left", -1.0_f32), ("right", 1.0)] {
                let col = generate_primitive(
                    &PrimitiveSpec::Cylinder {
                        radius: col_r,
                        height: height * 0.72,
                        segments: 20,
                        capped: true,
                    },
                    &opts,
                    budgets,
                )?;
                parts.push(RecipePart {
                    name: format!("column_{side}"),
                    mesh: col,
                    transform: Transform::from_translation(Vec3::new(
                        sx * (width * 0.5 - col_r),
                        height * 0.36,
                        0.0,
                    )),
                    suggested_material: "stone".into(),
                    region: "column".into(),
                });
            }
            let lintel = generate_primitive(
                &PrimitiveSpec::Box {
                    width: width + col_r * 1.2,
                    height: height * 0.16,
                    depth: depth.max(0.2),
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "entablature".into(),
                mesh: lintel,
                transform: Transform::from_translation(Vec3::new(0.0, height * 0.80, 0.0)),
                suggested_material: "stone".into(),
                region: "beam".into(),
            });
            let plinth = generate_primitive(
                &PrimitiveSpec::Box {
                    width: width + col_r * 1.5,
                    height: height * 0.08,
                    depth: depth * 1.2,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "plinth_base".into(),
                mesh: plinth,
                transform: Transform::from_translation(Vec3::new(0.0, height * 0.04, 0.0)),
                suggested_material: "concrete".into(),
                region: "foundation".into(),
            });
        }
        RecipeSpec::Wristwatch {
            case_radius,
            case_thickness,
            strap_width,
        } => {
            let r = case_radius.max(0.08);
            let h = case_thickness.max(0.02);
            let case = generate_primitive(
                &PrimitiveSpec::Cylinder {
                    radius: r,
                    height: h,
                    segments: 36,
                    capped: true,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "watch_case".into(),
                mesh: case,
                transform: Transform::from_translation(Vec3::new(0.0, h * 0.5, 0.0)),
                suggested_material: "brushed_steel".into(),
                region: "case".into(),
            });
            let bezel = generate_primitive(
                &PrimitiveSpec::Torus {
                    major_radius: r * 0.94,
                    minor_radius: h * 0.22,
                    major_segments: 36,
                    minor_segments: 14,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "watch_bezel".into(),
                mesh: bezel,
                transform: Transform::from_translation(Vec3::new(0.0, h, 0.0)),
                suggested_material: "polished_steel".into(),
                region: "bezel".into(),
            });
            let crystal = generate_primitive(
                &PrimitiveSpec::Cylinder {
                    radius: r * 0.86,
                    height: h * 0.15,
                    segments: 32,
                    capped: true,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "watch_crystal".into(),
                mesh: crystal,
                transform: Transform::from_translation(Vec3::new(0.0, h + h * 0.08, 0.0)),
                suggested_material: "glass".into(),
                region: "crystal".into(),
            });
            for (tag, sz) in [("strap_top", -1.0_f32), ("strap_bottom", 1.0)] {
                let strap = generate_primitive(
                    &PrimitiveSpec::Box {
                        width: strap_width.max(0.05),
                        height: h * 0.35,
                        depth: r * 2.4,
                    },
                    &opts,
                    budgets,
                )?;
                parts.push(RecipePart {
                    name: tag.into(),
                    mesh: strap,
                    transform: Transform::from_translation(Vec3::new(
                        0.0,
                        h * 0.35,
                        sz * (r + r * 1.15),
                    )),
                    suggested_material: "leather".into(),
                    region: "strap".into(),
                });
            }
        }
        RecipeSpec::ChairFurniture {
            seat_width,
            seat_depth,
            seat_height,
            back_height,
        } => {
            let seat = generate_primitive(
                &PrimitiveSpec::Box {
                    width: seat_width,
                    height: 0.07,
                    depth: seat_depth,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "chair_seat".into(),
                mesh: seat,
                transform: Transform::from_translation(Vec3::new(0.0, seat_height, 0.0)),
                suggested_material: "cotton".into(),
                region: "seat".into(),
            });
            let backrest = generate_primitive(
                &PrimitiveSpec::Box {
                    width: seat_width,
                    height: back_height,
                    depth: 0.06,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "chair_backrest".into(),
                mesh: backrest,
                transform: Transform::from_translation(Vec3::new(
                    0.0,
                    seat_height + back_height * 0.5,
                    -seat_depth * 0.5 + 0.03,
                )),
                suggested_material: "cotton".into(),
                region: "backrest".into(),
            });
            for (i, (sx, sz)) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
                .iter()
                .enumerate()
            {
                let leg = generate_primitive(
                    &PrimitiveSpec::Cylinder {
                        radius: 0.025,
                        height: seat_height,
                        segments: 12,
                        capped: true,
                    },
                    &opts,
                    budgets,
                )?;
                parts.push(RecipePart {
                    name: format!("chair_leg_{i}"),
                    mesh: leg,
                    transform: Transform::from_translation(Vec3::new(
                        sx * (seat_width * 0.44),
                        seat_height * 0.5,
                        sz * (seat_depth * 0.44),
                    )),
                    suggested_material: "wood".into(),
                    region: "legs".into(),
                });
            }
        }
        RecipeSpec::OrganicTree {
            trunk_height,
            trunk_radius,
            canopy_radius,
        } => {
            let profile = vec![
                [trunk_radius * 1.35, 0.0],
                [trunk_radius * 1.0, trunk_height * 0.25],
                [trunk_radius * 0.72, trunk_height * 0.7],
                [trunk_radius * 0.38, trunk_height],
            ];
            let trunk = revolve_profile(&profile, 16, TAU, budgets)?;
            parts.push(RecipePart {
                name: "tree_trunk".into(),
                mesh: trunk,
                transform: Transform::IDENTITY,
                suggested_material: "wood".into(),
                region: "trunk".into(),
            });
            let canopy = generate_primitive(
                &PrimitiveSpec::Icosphere {
                    radius: canopy_radius.max(0.3),
                    subdivisions: 3,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "tree_canopy".into(),
                mesh: canopy,
                transform: xform(
                    Vec3::new(0.0, trunk_height + canopy_radius * 0.45, 0.0),
                    Quat::IDENTITY,
                    Vec3::new(1.1, 0.85, 1.05),
                ),
                suggested_material: "cotton".into(),
                region: "foliage".into(),
            });
        }
        RecipeSpec::CharacterBustBase {
            head_height,
            neck_height,
            shoulder_width,
        } => {
            // Smooth lofted neck-to-shoulders torso base
            let ring = |rx: f32, rz: f32, y: f32| -> Vec<Vec3> {
                (0..24)
                    .map(|i| {
                        let a = (i as f32 / 24.0) * TAU;
                        Vec3::new(a.cos() * rx, y, a.sin() * rz)
                    })
                    .collect()
            };
            let sw = shoulder_width * 0.5;
            let nr = head_height * 0.24;
            let torso_profiles = vec![
                ring(sw * 0.82, sw * 0.48, 0.0),
                ring(sw, sw * 0.54, neck_height * 0.85),
                ring(nr * 1.15, nr * 1.10, neck_height * 1.25),
                ring(nr, nr, neck_height * 2.0),
            ];
            let torso = loft_profiles(&torso_profiles, true, true, budgets)?;
            parts.push(RecipePart {
                name: "bust_torso_neck".into(),
                mesh: torso,
                transform: Transform::IDENTITY,
                suggested_material: "anime_skin".into(),
                region: "torso".into(),
            });

            let head = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: head_height * 0.48,
                    segments: 32,
                    rings: 24,
                },
                &opts,
                budgets,
            )?;
            parts.push(RecipePart {
                name: "bust_head".into(),
                mesh: head,
                transform: xform(
                    Vec3::new(0.0, neck_height * 2.0 + head_height * 0.44, 0.01),
                    Quat::IDENTITY,
                    Vec3::new(0.84, 1.04, 0.90),
                ),
                suggested_material: "anime_skin".into(),
                region: "head".into(),
            });
        }
    }

    Ok(parts)
}
