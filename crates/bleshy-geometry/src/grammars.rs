//! General-purpose procedural construction grammars & budget-aware DetailPlanner:
//! - Hard-surface detail planner (ranks candidate features by silhouette/visibility/importance per tri)
//! - Architecture grammar (grounded plinth, columns, framed bays, pitched/curved pagoda roofs)
//! - Botanical vegetation grammar (flared trunk, Fibonacci golden-angle branching, instanced canopy pads)
//! - Thermal-talus erosion-inspired terrain patch & stratified rock outcrop generator

use crate::curves::{Curve3D, rotation_minimizing_frames};
use crate::modeling::{bevel_mesh, join_meshes};
use crate::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use crate::recipes::RecipePart;
use crate::semantic_compiler::DetailQualityTier;
use bleshy_core::{BleshyResult, ResourceBudgets};
use bleshy_math::{LinearColor, Quat, Transform, Vec2, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// Candidate secondary/micro detail feature evaluated by `DetailPlanner`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailFeatureSpec {
    pub name: String,
    pub silhouette_impact: f32,
    pub visibility: f32,
    pub semantic_importance: f32,
    pub estimated_triangles: usize,
}

impl DetailFeatureSpec {
    /// Combined artistic utility score in `[0, 1]`.
    #[must_use]
    pub fn utility(&self) -> f32 {
        (0.45 * self.silhouette_impact.clamp(0.0, 1.0)
            + 0.30 * self.visibility.clamp(0.0, 1.0)
            + 0.25 * self.semantic_importance.clamp(0.0, 1.0))
        .clamp(0.0, 1.0)
    }
}

/// Deterministic detail allocation report preventing polygon bloat without visual value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailPlanReport {
    pub tier: DetailQualityTier,
    pub triangle_budget: usize,
    pub allocated_triangles: usize,
    pub admitted: Vec<String>,
    pub deferred: Vec<String>,
}

/// Budget-aware detail planner selecting high-impact silhouette/semantic features first.
#[derive(Debug, Clone, Copy, Default)]
pub struct DetailPlanner;

impl DetailPlanner {
    #[must_use]
    pub fn plan(
        features: &[DetailFeatureSpec],
        tier: DetailQualityTier,
        triangle_budget: usize,
    ) -> DetailPlanReport {
        let min_util = tier.detail_rank_threshold();
        let mut ranked: Vec<&DetailFeatureSpec> = features.iter().collect();
        ranked.sort_by(|a, b| {
            let sa = a.utility() / (a.estimated_triangles.max(1) as f32).sqrt();
            let sb = b.utility() / (b.estimated_triangles.max(1) as f32).sqrt();
            sb.total_cmp(&sa).then_with(|| a.name.cmp(&b.name))
        });

        let mut admitted = Vec::new();
        let mut deferred = Vec::new();
        let mut used = 0usize;

        for f in ranked {
            if f.utility() >= min_util
                && used.saturating_add(f.estimated_triangles) <= triangle_budget
            {
                used += f.estimated_triangles;
                admitted.push(f.name.clone());
            } else {
                deferred.push(f.name.clone());
            }
        }

        DetailPlanReport {
            tier,
            triangle_budget,
            allocated_triangles: used,
            admitted,
            deferred,
        }
    }
}

/// Scale-proportional bevelled hard-surface panel (`bevel = 2..5%` of minor dimension).
pub fn generate_bevelled_panel(
    width: f32,
    height: f32,
    depth: f32,
    bevel_ratio: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let minor = width.min(height).min(depth).max(0.002);
    let bw = (minor * bevel_ratio.clamp(0.02, 0.20)).min(minor * 0.35);
    let base = generate_primitive(
        &PrimitiveSpec::Box {
            width,
            height,
            depth,
        },
        &PrimitiveOptions::default(),
        budgets,
    )?;
    bevel_mesh(&base, bw, 1, budgets)
}

/// Roof style for the architectural grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofStyle {
    Gable,
    PagodaCurved,
    FlatParapet,
}

/// Reusable specification for a grounded modular architectural structure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchStructureSpec {
    pub name: String,
    pub width: f32,
    pub depth: f32,
    pub stories: usize,
    pub story_height: f32,
    pub plinth_height: f32,
    pub eave_overhang: f32,
    pub roof_style: RoofStyle,
    pub bay_columns: usize,
}

impl Default for ArchStructureSpec {
    fn default() -> Self {
        Self {
            name: "pavilion".into(),
            width: 3.6,
            depth: 3.2,
            stories: 2,
            story_height: 1.85,
            plinth_height: 0.36,
            eave_overhang: 0.55,
            roof_style: RoofStyle::PagodaCurved,
            bay_columns: 4,
        }
    }
}

/// Generate a grounded multi-story architectural structure (stone plinth, corner & bay columns,
/// recessed wall bays, framed windows/doors, and overhanging gable or curved pagoda tiers).
pub fn generate_architectural_structure(
    spec: &ArchStructureSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<RecipePart>> {
    let mut parts = Vec::new();
    let stories = spec.stories.clamp(1, 5);
    let ph = spec.plinth_height.max(0.15);
    let w = spec.width.max(1.0);
    let d = spec.depth.max(1.0);
    let opts = PrimitiveOptions::default();

    // 1. Stepped stone foundation plinth strictly grounded at y = 0
    let plinth_lower = generate_bevelled_panel(w + 0.55, ph * 0.55, d + 0.55, 0.08, budgets)?;
    parts.push(RecipePart {
        name: "plinth_base".into(),
        mesh: plinth_lower,
        transform: Transform::from_translation(Vec3::new(0.0, ph * 0.275, 0.0)),
        suggested_material: "stone".into(),
        region: "foundation".into(),
    });
    let plinth_upper = generate_bevelled_panel(w + 0.25, ph * 0.45, d + 0.25, 0.08, budgets)?;
    parts.push(RecipePart {
        name: "plinth_deck".into(),
        mesh: plinth_upper,
        transform: Transform::from_translation(Vec3::new(0.0, ph * 0.775, 0.0)),
        suggested_material: "stone".into(),
        region: "foundation".into(),
    });

    // Entry steps leading up to front (+Z) deck
    for s in 0..3 {
        let sf = s as f32;
        let step_h = ph / 3.0;
        let step = generate_bevelled_panel(w * 0.36 + sf * 0.14, step_h, 0.28, 0.10, budgets)?;
        parts.push(RecipePart {
            name: format!("entry_step_{s}"),
            mesh: step,
            transform: Transform::from_translation(Vec3::new(
                0.0,
                step_h * (2.5 - sf),
                d * 0.5 + 0.28 + sf * 0.24,
            )),
            suggested_material: "stone".into(),
            region: "stairs".into(),
        });
    }

    let mut cur_y = ph;
    for st in 0..stories {
        let taper = 1.0 - st as f32 * 0.18;
        let sw = w * taper;
        let sd = d * taper;
        let sh = spec.story_height * (1.0 - st as f32 * 0.10);

        // Recessed plaster/timber core box
        let wall_core = generate_primitive(
            &PrimitiveSpec::Box {
                width: sw * 0.88,
                height: sh,
                depth: sd * 0.88,
            },
            &opts,
            budgets,
        )?;
        parts.push(RecipePart {
            name: format!("story_{st}_walls"),
            mesh: wall_core,
            transform: Transform::from_translation(Vec3::new(0.0, cur_y + sh * 0.5, 0.0)),
            suggested_material: "concrete".into(),
            region: "walls".into(),
        });

        // Timber corner & perimeter columns seated cleanly on floor deck
        let col_n = spec.bay_columns.clamp(2, 6);
        let col_r = (0.085 * taper).max(0.045);
        let mut cols = Vec::new();
        for ix in 0..col_n {
            let fx = (ix as f32 / (col_n - 1) as f32) - 0.5;
            for iz in [-0.5_f32, 0.5] {
                let mut cmesh = generate_primitive(
                    &PrimitiveSpec::Cylinder {
                        radius: col_r,
                        height: sh,
                        segments: 12,
                        capped: true,
                    },
                    &opts,
                    budgets,
                )?;
                let pos = Vec3::new(fx * sw * 0.94, cur_y + sh * 0.5, iz * sd * 0.94);
                for v in &mut cmesh.vertices {
                    v.position += pos;
                }
                cols.push(cmesh);
            }
        }
        // Horizontal tie beams (top & bottom rail)
        for by in [cur_y + 0.08, cur_y + sh - 0.08] {
            for iz in [-0.5_f32, 0.5] {
                let mut beam = generate_primitive(
                    &PrimitiveSpec::Box {
                        width: sw * 0.98,
                        height: 0.12,
                        depth: 0.12,
                    },
                    &opts,
                    budgets,
                )?;
                for v in &mut beam.vertices {
                    v.position += Vec3::new(0.0, by, iz * sd * 0.94);
                }
                cols.push(beam);
            }
            for ix in [-0.5_f32, 0.5] {
                let mut beam = generate_primitive(
                    &PrimitiveSpec::Box {
                        width: 0.12,
                        height: 0.12,
                        depth: sd * 0.98,
                    },
                    &opts,
                    budgets,
                )?;
                for v in &mut beam.vertices {
                    v.position += Vec3::new(ix * sw * 0.94, by, 0.0);
                }
                cols.push(beam);
            }
        }
        let crefs: Vec<&EditableMesh> = cols.iter().collect();
        parts.push(RecipePart {
            name: format!("story_{st}_timber_frame"),
            mesh: join_meshes(&crefs),
            transform: Transform::IDENTITY,
            suggested_material: "wood".into(),
            region: "structure".into(),
        });

        // Framed warm glowing window panels on front & back
        let win_h = sh * 0.54;
        let win_w = sw * 0.24;
        let win = generate_primitive(
            &PrimitiveSpec::Box {
                width: win_w,
                height: win_h,
                depth: 0.05,
            },
            &opts,
            budgets,
        )?;
        parts.push(RecipePart {
            name: format!("story_{st}_window_front"),
            mesh: win,
            transform: Transform::from_translation(Vec3::new(0.0, cur_y + sh * 0.48, sd * 0.455)),
            suggested_material: "glass".into(),
            region: "windows".into(),
        });

        // Overhanging tier roof with solid dark eave soffit slab (eliminates visual gaps between stories)
        let roof_y = cur_y + sh - 0.04;
        let is_top = st + 1 == stories;
        let roof_h = if is_top { 1.05 * taper } else { 0.52 * taper };
        let rw = sw + spec.eave_overhang * 2.0 * taper;
        let rd = sd + spec.eave_overhang * 2.0 * taper;
        let soffit = generate_primitive(
            &PrimitiveSpec::Box {
                width: rw * 0.94,
                height: 0.14,
                depth: rd * 0.94,
            },
            &opts,
            budgets,
        )?;
        parts.push(RecipePart {
            name: format!("story_{st}_eave_soffit"),
            mesh: soffit,
            transform: Transform::from_translation(Vec3::new(0.0, roof_y + 0.06, 0.0)),
            suggested_material: "wood".into(),
            region: "structure".into(),
        });
        let roof_mesh = build_tier_roof(
            rw,
            rd,
            roof_h,
            if is_top { 0.06 } else { 0.68 },
            spec.roof_style,
        );
        parts.push(RecipePart {
            name: format!("story_{st}_roof"),
            mesh: roof_mesh,
            transform: Transform::from_translation(Vec3::new(0.0, roof_y + 0.06, 0.0)),
            suggested_material: "ceramic".into(),
            region: "roof".into(),
        });

        cur_y += sh + if is_top { roof_h } else { roof_h * 0.45 };
    }

    // Top bronze finial spire on curved pagoda roofs
    if spec.roof_style == RoofStyle::PagodaCurved {
        let finial = generate_primitive(
            &PrimitiveSpec::Lathe {
                profile: vec![
                    [0.14, 0.0],
                    [0.09, 0.12],
                    [0.12, 0.22],
                    [0.05, 0.45],
                    [0.07, 0.60],
                    [0.015, 0.92],
                ],
                segments: 16,
                closed: true,
            },
            &opts,
            budgets,
        )?;
        parts.push(RecipePart {
            name: "roof_finial".into(),
            mesh: finial,
            transform: Transform::from_translation(Vec3::new(0.0, cur_y - 0.05, 0.0)),
            suggested_material: "gold".into(),
            region: "finial".into(),
        });
    }

    Ok(parts)
}

fn build_tier_roof(
    width: f32,
    depth: f32,
    height: f32,
    top_scale: f32,
    style: RoofStyle,
) -> EditableMesh {
    let mut mesh = EditableMesh::empty();
    let rings = 8usize;
    let perim = 24usize;
    for ir in 0..=rings {
        let v = ir as f32 / rings as f32; // 0 = outer eave, 1 = ridge/top
        let s = 1.0 - v * (1.0 - top_scale);
        let y_base = match style {
            RoofStyle::PagodaCurved => height * v.powf(1.55) + (1.0 - v).powf(2.6) * 0.14,
            RoofStyle::Gable => height * v,
            RoofStyle::FlatParapet => (if v < 0.2 { 0.18 } else { 0.05 }) * height,
        };
        for ip in 0..=perim {
            let u = ip as f32 / perim as f32;
            let side = (u * 4.0).floor().min(3.0) as usize;
            let t = (u * 4.0) - side as f32;
            let (px, pz) = match side {
                0 => (-0.5 + t, 0.5),
                1 => (0.5, 0.5 - t),
                2 => (0.5 - t, -0.5),
                _ => (-0.5, -0.5 + t),
            };
            // Upturned corner sweep on PagodaCurved eaves
            let corner_dist = (px.abs().min(pz.abs()) * 2.0).clamp(0.0, 1.0);
            let corner_lift = if style == RoofStyle::PagodaCurved {
                (1.0 - v).powf(2.0) * corner_dist.powf(2.0) * 0.22
            } else {
                0.0
            };
            let p = Vec3::new(px * width * s, y_base + corner_lift, pz * depth * s);
            mesh.add_vertex(EditVertex::new(p).with_uv(Vec2::new(u * 4.0, v)));
        }
    }
    let stride = (perim + 1) as u32;
    for ir in 0..rings as u32 {
        for ip in 0..perim as u32 {
            let a = ir * stride + ip;
            let b = a + 1;
            let c = (ir + 1) * stride + ip + 1;
            let d = (ir + 1) * stride + ip;
            mesh.add_face(EditFace::new(vec![a, b, c, d]).with_region("roof"));
        }
    }
    crate::sculpt::recompute_normals(&mut mesh);
    mesh
}

/// Reusable specification for a recursive botanical tree with golden-angle phyllotaxis branching
/// and instanced foliage cluster pads (preventing brute-force single-leaf polygon explosion).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotanicalTreeSpec {
    pub name: String,
    pub trunk_height: f32,
    pub base_radius: f32,
    pub branch_depth: u32,
    pub spread_angle_deg: f32,
    pub lean: Vec3,
    pub seed: u64,
}

impl Default for BotanicalTreeSpec {
    fn default() -> Self {
        Self {
            name: "bonsai_pine".into(),
            trunk_height: 0.95,
            base_radius: 0.085,
            branch_depth: 3,
            spread_angle_deg: 42.0,
            lean: Vec3::new(0.18, 0.0, 0.06),
            seed: 42,
        }
    }
}

/// Output of botanical tree grammar: unified branch skeleton mesh + instanced canopy pad mesh/transforms.
#[derive(Debug, Clone)]
pub struct BotanicalTreeOutput {
    pub trunk_and_branches: EditableMesh,
    pub canopy_pad_mesh: EditableMesh,
    pub canopy_pad_instances: Vec<Transform>,
}

/// Generate a flared, curving botanical tree with Fibonacci golden-angle branching & instanced foliage pads.
pub fn generate_botanical_tree(
    spec: &BotanicalTreeSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<BotanicalTreeOutput> {
    let mut branch_meshes = Vec::new();
    let mut pad_instances = Vec::new();
    let golden_angle = 137.50777_f32.to_radians();

    // Primary sinuous trunk from grounded flared root (y = 0) to crown fork
    let p0 = Vec3::ZERO;
    let p1 = Vec3::new(
        spec.lean.x * 0.45,
        spec.trunk_height * 0.35,
        spec.lean.z * 0.35,
    );
    let p2 = Vec3::new(
        spec.lean.x * 0.95,
        spec.trunk_height * 0.72,
        spec.lean.z * 0.80,
    );
    let p3 = Vec3::new(spec.lean.x * 0.65, spec.trunk_height, spec.lean.z * 0.55);
    branch_meshes.push(sweep_tapered_branch(
        &[p0, p1, p2, p3],
        spec.base_radius * 1.45,
        spec.base_radius * 0.52,
        10,
        8,
    ));

    // Recursive secondary & tertiary boughs using Fibonacci golden-angle phyllotaxis
    let max_depth = spec.branch_depth.clamp(1, 3);
    let spread = spec.spread_angle_deg.to_radians();
    let mut queue: Vec<(Vec3, Vec3, f32, f32, u32, usize)> = vec![
        (
            p2,
            normalize_safe(Vec3::new(-0.7, 0.45, 0.35), Vec3::Y),
            spec.trunk_height * 0.52,
            spec.base_radius * 0.50,
            1,
            0,
        ),
        (
            p2.lerp(p3, 0.5),
            normalize_safe(Vec3::new(0.75, 0.42, -0.25), Vec3::Y),
            spec.trunk_height * 0.48,
            spec.base_radius * 0.46,
            1,
            1,
        ),
        (
            p3,
            normalize_safe(Vec3::new(-0.15, 0.72, -0.55), Vec3::Y),
            spec.trunk_height * 0.44,
            spec.base_radius * 0.44,
            1,
            2,
        ),
        (
            p3,
            normalize_safe(Vec3::new(0.22, 0.85, 0.38), Vec3::Y),
            spec.trunk_height * 0.40,
            spec.base_radius * 0.40,
            1,
            3,
        ),
    ];

    let mut idx = 0usize;
    while idx < queue.len() {
        let (orig, dir, len, rad, depth, seq) = queue[idx];
        idx += 1;
        let mid = orig + dir * (len * 0.55) + Vec3::new(0.0, len * 0.08, 0.0);
        let tip = orig + dir * len + Vec3::new(0.0, len * 0.04, 0.0);
        branch_meshes.push(sweep_tapered_branch(
            &[orig, mid, tip],
            rad,
            rad * 0.55,
            6,
            6,
        ));

        if depth >= max_depth {
            // Place lush volumetric multi-lobe foliage cloud pad at terminal twig tip
            let pad_scale = Vec3::new(len * 1.35, len * 0.85, len * 1.25).max(Vec3::splat(0.12));
            let yaw = (seq as f32 + spec.seed as f32) * golden_angle;
            pad_instances.push(Transform {
                translation: tip + Vec3::new(0.0, pad_scale.y * 0.25, 0.0),
                rotation: Quat::from_rotation_y(yaw),
                scale: pad_scale,
            });
        } else {
            let children = 2usize;
            for c in 0..children {
                let phi = (seq * 3 + c) as f32 * golden_angle + (spec.seed as f32) * 0.37;
                let side = normalize_safe(dir.cross(Vec3::Y), Vec3::X);
                let up = normalize_safe(side.cross(dir), Vec3::Y);
                let child_dir = normalize_safe(
                    dir * spread.cos()
                        + (side * phi.cos() + up * (phi.sin() * 0.5 + 0.35)) * spread.sin(),
                    Vec3::Y,
                );
                let start = if c == 0 { mid } else { tip };
                queue.push((
                    start,
                    child_dir,
                    len * 0.68,
                    rad * 0.62,
                    depth + 1,
                    seq * 3 + c + 1,
                ));
            }
        }
    }

    let brefs: Vec<&EditableMesh> = branch_meshes.iter().collect();
    let trunk_and_branches = join_meshes(&brefs);
    budgets.check_triangles(trunk_and_branches.faces.len() * 2)?;

    // Reusable sculpted 5-lobe volumetric 3D foliage cloud cluster (instanced across every twig tip!)
    let leaf_dark = LinearColor::from_hex("#1D4526").unwrap();
    let leaf_lit = LinearColor::from_hex("#4E8A47").unwrap();
    let lobe_specs = [
        (Vec3::new(0.0, 0.08, 0.0), Vec3::new(0.42, 0.34, 0.40)),
        (Vec3::new(0.28, -0.02, 0.14), Vec3::new(0.32, 0.26, 0.30)),
        (Vec3::new(-0.26, -0.03, 0.16), Vec3::new(0.30, 0.24, 0.30)),
        (Vec3::new(0.10, -0.04, -0.26), Vec3::new(0.32, 0.25, 0.28)),
        (Vec3::new(-0.18, 0.02, -0.22), Vec3::new(0.28, 0.24, 0.28)),
    ];
    let mut lobes = Vec::with_capacity(lobe_specs.len());
    for (center, rad) in lobe_specs {
        let mut lobe = generate_primitive(
            &PrimitiveSpec::Icosphere {
                radius: 1.0,
                subdivisions: 1,
            },
            &PrimitiveOptions::default(),
            budgets,
        )?;
        for v in &mut lobe.vertices {
            let p = v.position;
            let ruffle = ((p.x * 7.0 + center.x * 5.0).sin() * (p.z * 7.0).cos()) * 0.08;
            v.position = center
                + Vec3::new(
                    p.x * rad.x * (1.0 + ruffle),
                    p.y * rad.y,
                    p.z * rad.z * (1.0 - ruffle),
                );
            let t = ((v.position.y + 0.30) / 0.68).clamp(0.0, 1.0);
            let c = leaf_dark.lerp(leaf_lit, t);
            v.color = [c.r, c.g, c.b, 1.0];
        }
        lobes.push(lobe);
    }
    let lrefs: Vec<&EditableMesh> = lobes.iter().collect();
    let mut pad_mesh = join_meshes(&lrefs);
    crate::sculpt::recompute_normals(&mut pad_mesh);

    Ok(BotanicalTreeOutput {
        trunk_and_branches,
        canopy_pad_mesh: pad_mesh,
        canopy_pad_instances: pad_instances,
    })
}

fn sweep_tapered_branch(
    pts: &[Vec3],
    r_start: f32,
    r_end: f32,
    samples: usize,
    ring_n: usize,
) -> EditableMesh {
    let curve = Curve3D::CatmullRom {
        points: pts.to_vec(),
        closed: false,
        tension: 0.4,
    };
    let n = samples.max(4);
    let ts: Vec<f32> = (0..n).map(|i| i as f32 / (n - 1) as f32).collect();
    let frames = rotation_minimizing_frames(&curve, &ts);
    let mut mesh = EditableMesh::empty();
    for (fi, fr) in frames.iter().enumerate() {
        let t = fi as f32 / (frames.len() - 1).max(1) as f32;
        let r = r_start * (1.0 - t) + r_end * t;
        for pi in 0..ring_n {
            let a = (pi as f32 / ring_n as f32) * TAU;
            let p = fr.position + fr.normal * (a.cos() * r) + fr.binormal * (a.sin() * r);
            mesh.add_vertex(EditVertex::new(p).with_uv(Vec2::new(pi as f32 / ring_n as f32, t)));
        }
    }
    for fi in 0..frames.len().saturating_sub(1) {
        for pi in 0..ring_n {
            let np = (pi + 1) % ring_n;
            let a = (fi * ring_n + pi) as u32;
            let b = (fi * ring_n + np) as u32;
            let c = ((fi + 1) * ring_n + np) as u32;
            let d = ((fi + 1) * ring_n + pi) as u32;
            mesh.add_face(EditFace::new(vec![a, b, c, d]).with_region("bark"));
        }
    }
    crate::sculpt::recompute_normals(&mut mesh);
    mesh
}

/// Specification for an erosion-inspired terraced terrain patch with thermal-talus relaxation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainPatchSpec {
    pub width: f32,
    pub depth: f32,
    pub max_height: f32,
    pub grid_res: usize,
    pub talus_iterations: u32,
    pub seed: u64,
}

impl Default for TerrainPatchSpec {
    fn default() -> Self {
        Self {
            width: 8.0,
            depth: 8.0,
            max_height: 1.4,
            grid_res: 36,
            talus_iterations: 8,
            seed: 7,
        }
    }
}

/// Generate a terrain patch with ridged noise, stratified terraces, thermal-talus slope relaxation,
/// and elevation/slope vertex colors (moss, soil, rock).
pub fn generate_terrain_patch(
    spec: &TerrainPatchSpec,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let n = spec.grid_res.clamp(8, 96);
    budgets.check_triangles(n * n * 2)?;
    let cols = n + 1;
    let mut h = vec![0.0_f32; cols * cols];
    let s = (spec.seed % 997) as f32 * 0.13;

    for iz in 0..=n {
        let vz = iz as f32 / n as f32;
        for ix in 0..=n {
            let ux = ix as f32 / n as f32;
            let x = (ux - 0.5) * 4.0 + s;
            let z = (vz - 0.5) * 4.0 - s * 0.7;
            // Multi-octave ridged + terrace heightfield
            let n1 = (x * 1.1).sin() * (z * 1.1).cos() * 0.5 + 0.5;
            let n2 = 1.0 - ((x * 2.3 + z * 1.7).sin()).abs();
            let n3 = ((x * 4.5 - z * 3.8).cos() * 0.5 + 0.5) * 0.25;
            let edge_falloff =
                (1.0 - ((ux - 0.5).abs().max((vz - 0.5).abs()) * 2.0).powf(3.0)).clamp(0.0, 1.0);
            let raw = (n1 * 0.50 + n2 * 0.35 + n3) * edge_falloff;
            // Subtle geological terrace stepping
            let terraced = raw + (raw * 5.0 * PI).sin() * 0.025;
            h[iz * cols + ix] = terraced.max(0.0) * spec.max_height;
        }
    }

    // Iterative thermal-talus erosion relaxation (smooths over-steep slopes into natural talus aprons)
    let talus_limit = (spec.width / n as f32) * 0.75;
    for _ in 0..spec.talus_iterations.min(20) {
        let prev = h.clone();
        for iz in 1..n {
            for ix in 1..n {
                let i = iz * cols + ix;
                let hc = prev[i];
                for nb in [i - 1, i + 1, i - cols, i + cols] {
                    let diff = hc - prev[nb];
                    if diff > talus_limit {
                        let move_amt = (diff - talus_limit) * 0.18;
                        h[i] -= move_amt;
                        h[nb] += move_amt;
                    }
                }
            }
        }
    }

    let soil = LinearColor::from_hex("#4B3F33").unwrap();
    let moss = LinearColor::from_hex("#3F5F35").unwrap();
    let rock = LinearColor::from_hex("#5B5E64").unwrap();

    let mut mesh = EditableMesh::empty();
    for iz in 0..=n {
        let vz = iz as f32 / n as f32;
        for ix in 0..=n {
            let ux = ix as f32 / n as f32;
            let y = h[iz * cols + ix];
            let p = Vec3::new((ux - 0.5) * spec.width, y, (vz - 0.5) * spec.depth);
            let hf = (y / spec.max_height.max(1e-3)).clamp(0.0, 1.0);
            let c = if hf < 0.45 {
                soil.lerp(moss, hf / 0.45)
            } else {
                moss.lerp(rock, (hf - 0.45) / 0.55)
            };
            mesh.add_vertex(
                EditVertex::new(p)
                    .with_uv(Vec2::new(ux * 4.0, vz * 4.0))
                    .with_color([c.r, c.g, c.b, 1.0]),
            );
        }
    }
    for iz in 0..n as u32 {
        for ix in 0..n as u32 {
            let a = iz * cols as u32 + ix;
            let b = a + 1;
            let c = (iz + 1) * cols as u32 + ix + 1;
            let d = (iz + 1) * cols as u32 + ix;
            mesh.add_face(EditFace::new(vec![a, d, c, b]).with_region("terrain"));
        }
    }
    crate::sculpt::recompute_normals(&mut mesh);
    Ok(mesh)
}
