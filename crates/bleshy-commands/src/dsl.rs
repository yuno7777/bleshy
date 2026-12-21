//! Compact, typed, pipe-style modelling DSL that compiles directly into `Vec<Command>`.
//!
//! Zero duplicate geometry engine: every DSL statement lowers cleanly to typed `Command`
//! values executed through `CommandEngine` with full transaction/undo/budget guarantees.
//!
//! Example:
//! ```text
//! scene "helmet_study"
//! recipe scifi_helmet
//! box 1.4 0.1 1.4 as plinth | move 0 -0.05 0 | material concrete
//! lighting studio_product
//! frame three_quarter
//! render "out/helmet.png" 512 512 cpu
//! ```

use crate::{Command, CommandEngine, CommandResponse};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, QualityPreset};
use bleshy_geometry::{
    ContactRelation, FlushAlignment, Modifier, PrimitiveSpec, RecipeSpec, SurfaceSide,
};
use bleshy_material::MaterialPresetKind;
use bleshy_math::{Transform, Vec3};
use bleshy_render::{RenderBackend, RenderPassKind};
use bleshy_scene::{InspectionView, LightingPreset};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Structured compile diagnostic with 1-based line and column numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DslDiagnostic {
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub hint: String,
}

/// One compiled DSL pipeline step referencing an optional symbolic object name (`as <alias>`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DslOp {
    /// Execute a standalone `Command` directly.
    Direct(Command),
    /// Create a primitive and bind its generated `ObjectId` to `alias`.
    CreateBound { alias: String, cmd: Command },
    /// Apply a transform to the most recently bound or named `alias`.
    TransformBound { alias: String, transform: Transform },
    /// Add a modifier to `alias`.
    AddModifierBound {
        alias: String,
        name: String,
        modifier: Modifier,
    },
    /// Subdivide `alias`.
    SubdivideBound { alias: String, levels: u32 },
    /// Smooth `alias`.
    SmoothBound { alias: String, iterations: u32 },
    /// Decimate `alias` toward `target_triangles`.
    DecimateBound {
        alias: String,
        target_triangles: usize,
    },
    /// Unwrap UVs on `alias` using LSCM + MaxRects.
    UnwrapLscmBound { alias: String },
    /// Validate `alias`.
    ValidateBound { alias: String },
    /// Safe bounded geometry repair on `alias`.
    RepairBound { alias: String },
    /// Curvature-aware adaptive subdivision on `alias`.
    AdaptiveSubdivBound {
        alias: String,
        min_curvature_deg: f32,
        max_edge_length: f32,
    },
    /// Quad-dominant retopology on `alias`.
    RetopoBound {
        alias: String,
        max_dihedral_deg: f32,
    },
    /// Sculpt brush stroke on `alias`.
    SculptBound {
        alias: String,
        stroke: bleshy_geometry::SculptStroke,
    },
    /// Define (or reuse) a material preset / color and assign it to `alias`.
    AssignMaterialBound {
        alias: String,
        preset: Option<MaterialPresetKind>,
        color_hex: Option<String>,
        metallic: Option<f32>,
        roughness: Option<f32>,
    },
    /// Attach a semantic surface-contact constraint (`rests_on` or `flush_to`) to `alias`.
    AddContactBound {
        alias: String,
        target_alias: Option<String>,
        ground_y: Option<f32>,
        relation: ContactRelation,
        side: Option<SurfaceSide>,
        alignment: FlushAlignment,
        offset: f32,
    },
}

/// Compiled DSL program ready for execution against a `CommandEngine`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledDsl {
    pub ops: Vec<DslOp>,
    pub statement_count: usize,
}

/// Compile Bleshy pipe-style DSL text into typed `DslOp`s (which lower to `Command`s).
pub fn compile_dsl(source: &str) -> Result<CompiledDsl, DslDiagnostic> {
    let mut ops = Vec::new();
    let mut stmt_count = 0usize;
    let mut auto_idx = 0usize;
    let mut params: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();

    for (line_idx, raw_line) in source.lines().enumerate() {
        let line_no = line_idx + 1;
        // Strip full-line `#` comments and inline `//` comments (preserving `#RRGGBB` hex colors).
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut stripped = trimmed.split("//").next().unwrap_or("").trim().to_string();
        if stripped.is_empty() {
            continue;
        }
        if let Some(rest) = stripped
            .strip_prefix("param ")
            .or_else(|| stripped.strip_prefix("let "))
            && let Some((k, v)) = rest.split_once('=')
        {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if key.is_empty() || val.is_empty() {
                return Err(DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: "parameter definition requires non-empty name and value".into(),
                    hint: "example: param width = 1.4".into(),
                });
            }
            params.insert(key, val);
            continue;
        }
        for (k, v) in &params {
            stripped = stripped.replace(&format!("${k}"), v);
        }
        stmt_count += 1;

        let stages: Vec<&str> = stripped.split('|').map(str::trim).collect();
        let head = stages[0];
        let head_tokens = tokenize(head).map_err(|msg| DslDiagnostic {
            line: line_no,
            column: 1,
            message: msg,
            hint: "check matching quotes in DSL statement".into(),
        })?;
        if head_tokens.is_empty() {
            continue;
        }

        let kw = head_tokens[0].to_lowercase();
        let mut active_alias: Option<String> = None;

        match kw.as_str() {
            "scene" => {
                let name = head_tokens
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "dsl_scene".into());
                ops.push(DslOp::Direct(Command::CreateScene { name }));
            }
            "lighting" => {
                let preset_name = head_tokens.get(1).map(String::as_str).unwrap_or("neutral");
                let preset = parse_lighting(preset_name).ok_or_else(|| DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: format!("unknown lighting preset '{preset_name}'"),
                    hint: "use neutral, studio_product, soft_portrait, outdoor_daylight, dramatic_cinematic, or stylised_character".into(),
                })?;
                ops.push(DslOp::Direct(Command::SetLightingPreset { preset }));
            }
            "frame" => {
                let view_name = head_tokens
                    .get(1)
                    .map(String::as_str)
                    .unwrap_or("three_quarter");
                let view = parse_view(view_name);
                ops.push(DslOp::Direct(Command::FrameCamera { view, margin: 1.25 }));
            }
            "checkpoint" => {
                let label = head_tokens
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| format!("chk_{line_no}"));
                ops.push(DslOp::Direct(Command::CreateCheckpoint { label }));
            }
            "branch" => {
                let name = head_tokens.get(1).cloned().ok_or_else(|| DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: "branch requires a name".into(),
                    hint: "example: branch variant_a".into(),
                })?;
                ops.push(DslOp::Direct(Command::CreateBranch { name }));
            }
            "switch" => {
                let name = head_tokens.get(1).cloned().ok_or_else(|| DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: "switch requires a branch name".into(),
                    hint: "example: switch variant_a".into(),
                })?;
                ops.push(DslOp::Direct(Command::SwitchBranch { name }));
            }
            "solve_contacts" => {
                let tol = head_tokens.get(1).and_then(|s| s.parse::<f32>().ok());
                ops.push(DslOp::Direct(Command::SolveContactConstraints {
                    tolerance: tol,
                    max_iterations: None,
                    fail_on_conflict: false,
                }));
            }
            "validate_multiview" => {
                let resolution = head_tokens
                    .get(1)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(256);
                let backend = head_tokens
                    .get(2)
                    .map(|s| parse_backend(s))
                    .unwrap_or(RenderBackend::CpuOnly);
                ops.push(DslOp::Direct(Command::ValidateMultiView(
                    crate::multiview_eval::MultiViewEvalConfig {
                        resolution,
                        backend,
                        ..Default::default()
                    },
                )));
            }
            "render" => {
                let path = head_tokens.get(1).ok_or_else(|| DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: "render requires an output path".into(),
                    hint: "example: render \"out/preview.png\" 512 512 cpu".into(),
                })?;
                let width = head_tokens
                    .get(2)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(512);
                let height = head_tokens
                    .get(3)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(width);
                let backend = head_tokens
                    .get(4)
                    .map(|s| parse_backend(s))
                    .unwrap_or(RenderBackend::Auto);
                ops.push(DslOp::Direct(Command::RenderView {
                    output_path: PathBuf::from(path),
                    width,
                    height,
                    pass: RenderPassKind::FinalColor,
                    quality: QualityPreset::Preview,
                    transparent_bg: false,
                    backend,
                }));
            }
            "export" => {
                let path = head_tokens.get(1).ok_or_else(|| DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: "export requires an output file path".into(),
                    hint: "example: export \"out/asset.glb\"".into(),
                })?;
                ops.push(DslOp::Direct(Command::ExportAsset {
                    path: PathBuf::from(path),
                    object_id: None,
                }));
            }
            "recipe" => {
                let kind = head_tokens.get(1).map(String::as_str).unwrap_or("");
                let spec = parse_recipe(kind, &head_tokens[2..]).ok_or_else(|| DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: format!("unknown recipe '{kind}'"),
                    hint: "use mechanical_enclosure, scifi_helmet, robot_limb, architectural_bay, wristwatch, chair_furniture, organic_tree, or character_bust_base".into(),
                })?;
                ops.push(DslOp::Direct(Command::CreateRecipe {
                    prefix: kind.to_string(),
                    spec,
                    transform: Transform::IDENTITY,
                }));
            }
            "generate" if head_tokens.len() >= 3 => {
                ops.push(DslOp::Direct(Command::GenerateAsset {
                    request: crate::generation::Request {
                        name: Some(head_tokens[1].clone()),
                        intent: head_tokens[2..].join(" "),
                        ..Default::default()
                    },
                }));
            }
            "character" => {
                let mut spec = crate::character::CharacterSpec::default();
                let invalid = || DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: "invalid character recipe".into(),
                    hint: "character NAME [jacket|hoodie|adventurer|cyber] [portrait]".into(),
                };
                if head_tokens.len() == 4 && head_tokens[3] == "portrait" {
                    spec.portrait_path =
                        Some("out/milestone5/artistic_quality/realism/portrait.bscene.json".into());
                    spec.skin = "#C68D74".into();
                    spec.hair = "#3C241B".into();
                    spec.stylization = 0.15;
                } else if head_tokens.len() > 3 {
                    return Err(invalid());
                }
                let name = head_tokens.get(1).ok_or_else(invalid)?.clone();
                match head_tokens.get(2).map(String::as_str).unwrap_or("jacket") {
                    "jacket" => {}
                    "hoodie" => {
                        spec.outfit.hood = true;
                        spec.outfit.cargo = true;
                    }
                    "adventurer" => {
                        spec.outfit.belt = true;
                        spec.outfit.hem = 0.21;
                    }
                    "cyber" => {
                        spec.outfit.cyber = true;
                        spec.outfit.cargo = true;
                    }
                    _ => return Err(invalid()),
                }
                ops.push(DslOp::Direct(Command::CreateCharacter { name, spec }));
            }
            "head" => {
                let alias = head_tokens
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "stylised_head".into());
                let jaw_taper = head_tokens
                    .get(2)
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.68);
                let params = bleshy_geometry::AnatomicalHeadParams {
                    jaw_taper: jaw_taper.clamp(0.4, 1.0),
                    ..Default::default()
                };
                ops.push(DslOp::CreateBound {
                    alias: alias.clone(),
                    cmd: Command::CreateStylisedHead {
                        prefix: alias.clone(),
                        params,
                        transform: Transform::IDENTITY,
                    },
                });
                active_alias = Some(alias);
            }
            "hand" => {
                let alias = head_tokens
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "hand_r".into());
                let curl = head_tokens
                    .get(2)
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.25);
                let params = bleshy_geometry::HandParams {
                    finger_curl_rad: curl.clamp(0.0, 1.2),
                    ..Default::default()
                };
                ops.push(DslOp::CreateBound {
                    alias: alias.clone(),
                    cmd: Command::CreateArticulatedHand {
                        prefix: alias.clone(),
                        params,
                        transform: Transform::IDENTITY,
                    },
                });
                active_alias = Some(alias);
            }
            "cloth" => {
                let alias = head_tokens
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "cloth_panel".into());
                let width = parse_f32(&head_tokens, 2, 0.55, line_no)?;
                let height = parse_f32(&head_tokens, 3, 0.75, line_no)?;
                let spec = bleshy_geometry::ClothPanelSpec {
                    name: alias.clone(),
                    width,
                    height,
                    ..Default::default()
                };
                ops.push(DslOp::CreateBound {
                    alias: alias.clone(),
                    cmd: Command::CreateDrapedCloth {
                        spec,
                        transform: Transform::IDENTITY,
                    },
                });
                active_alias = Some(alias);
            }
            "box" | "cube" | "sphere" | "cylinder" | "cone" | "torus" | "capsule" | "plane" => {
                let (spec, alias) =
                    parse_primitive_head(&kw, &head_tokens[1..], &mut auto_idx, line_no)?;
                let cmd = Command::CreatePrimitive {
                    name: alias.clone(),
                    spec,
                    transform: Transform::IDENTITY,
                    smooth: true,
                    region: alias.clone(),
                    parent_id: None,
                };
                ops.push(DslOp::CreateBound {
                    alias: alias.clone(),
                    cmd,
                });
                active_alias = Some(alias);
            }
            _ => {
                return Err(DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: format!("unknown DSL keyword '{kw}'"),
                    hint: "supported heads: scene, box, cube, sphere, cylinder, cone, torus, capsule, plane, recipe, lighting, frame, checkpoint, branch, switch, render, export".into(),
                });
            }
        }

        // Process pipe stages (`| move ... | bevel ... | material ...`)
        for stage in stages.iter().skip(1) {
            let Some(alias) = active_alias.as_ref() else {
                return Err(DslDiagnostic {
                    line: line_no,
                    column: 1,
                    message: format!("pipe stage '{stage}' requires a preceding geometry object"),
                    hint: "start the line with a primitive like `box 1 1 1 as base | ...`".into(),
                });
            };
            let toks = tokenize(stage).map_err(|msg| DslDiagnostic {
                line: line_no,
                column: 1,
                message: msg,
                hint: "check pipe stage syntax".into(),
            })?;
            if toks.is_empty() {
                continue;
            }
            let skw = toks[0].to_lowercase();
            match skw.as_str() {
                "move" | "translate" => {
                    let x = parse_f32(&toks, 1, 0.0, line_no)?;
                    let y = parse_f32(&toks, 2, 0.0, line_no)?;
                    let z = parse_f32(&toks, 3, 0.0, line_no)?;
                    ops.push(DslOp::TransformBound {
                        alias: alias.clone(),
                        transform: Transform::from_translation(Vec3::new(x, y, z)),
                    });
                }
                "scale" => {
                    let sx = parse_f32(&toks, 1, 1.0, line_no)?;
                    let sy = parse_f32(&toks, 2, sx, line_no)?;
                    let sz = parse_f32(&toks, 3, sx, line_no)?;
                    ops.push(DslOp::TransformBound {
                        alias: alias.clone(),
                        transform: Transform {
                            translation: Vec3::ZERO,
                            rotation: bleshy_math::Quat::IDENTITY,
                            scale: Vec3::new(sx, sy, sz),
                        },
                    });
                }
                "bevel" => {
                    let width = parse_f32(&toks, 1, 0.04, line_no)?;
                    ops.push(DslOp::AddModifierBound {
                        alias: alias.clone(),
                        name: "dsl_bevel".into(),
                        modifier: Modifier::Bevel { width, segments: 2 },
                    });
                }
                "mirror" => {
                    let axis = match toks.get(1).map(String::as_str).unwrap_or("x") {
                        "y" | "Y" => bleshy_geometry::Axis::Y,
                        "z" | "Z" => bleshy_geometry::Axis::Z,
                        _ => bleshy_geometry::Axis::X,
                    };
                    ops.push(DslOp::AddModifierBound {
                        alias: alias.clone(),
                        name: "dsl_mirror".into(),
                        modifier: Modifier::Mirror {
                            axis,
                            merge: true,
                            weld: true,
                        },
                    });
                }
                "subdivide" | "subdiv" => {
                    let levels = toks.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
                    ops.push(DslOp::SubdivideBound {
                        alias: alias.clone(),
                        levels,
                    });
                }
                "smooth" => {
                    let iterations = toks.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(2);
                    ops.push(DslOp::SmoothBound {
                        alias: alias.clone(),
                        iterations,
                    });
                }
                "decimate" => {
                    let target_triangles = toks
                        .get(1)
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(500);
                    ops.push(DslOp::DecimateBound {
                        alias: alias.clone(),
                        target_triangles,
                    });
                }
                "uv" => {
                    ops.push(DslOp::UnwrapLscmBound {
                        alias: alias.clone(),
                    });
                }
                "validate" => {
                    ops.push(DslOp::ValidateBound {
                        alias: alias.clone(),
                    });
                }
                "repair" => {
                    ops.push(DslOp::RepairBound {
                        alias: alias.clone(),
                    });
                }
                "adaptive_subdiv" => {
                    let min_deg = parse_f32(&toks, 1, 18.0, line_no)?;
                    let max_edge = parse_f32(&toks, 2, 0.08, line_no)?;
                    ops.push(DslOp::AdaptiveSubdivBound {
                        alias: alias.clone(),
                        min_curvature_deg: min_deg,
                        max_edge_length: max_edge,
                    });
                }
                "retopo" => {
                    let max_deg = parse_f32(&toks, 1, 28.0, line_no)?;
                    ops.push(DslOp::RetopoBound {
                        alias: alias.clone(),
                        max_dihedral_deg: max_deg,
                    });
                }
                "sculpt" => {
                    let kind = match toks.get(1).map(String::as_str).unwrap_or("inflate") {
                        "grab" => bleshy_geometry::SculptBrushKind::Grab,
                        "smooth" => bleshy_geometry::SculptBrushKind::Smooth,
                        "crease" => bleshy_geometry::SculptBrushKind::Crease,
                        "flatten" => bleshy_geometry::SculptBrushKind::Flatten,
                        _ => bleshy_geometry::SculptBrushKind::Inflate,
                    };
                    let cx = parse_f32(&toks, 2, 0.0, line_no)?;
                    let cy = parse_f32(&toks, 3, 0.0, line_no)?;
                    let cz = parse_f32(&toks, 4, 0.0, line_no)?;
                    let radius = parse_f32(&toks, 5, 0.2, line_no)?;
                    let strength = parse_f32(&toks, 6, 0.05, line_no)?;
                    ops.push(DslOp::SculptBound {
                        alias: alias.clone(),
                        stroke: bleshy_geometry::SculptStroke {
                            kind,
                            center: Vec3::new(cx, cy, cz),
                            radius,
                            strength,
                            delta: Vec3::new(0.0, 0.0, strength),
                            falloff: bleshy_geometry::BrushFalloff::Smooth,
                            symmetry_x: false,
                            mask: None,
                        },
                    });
                }
                "material" | "mat" => {
                    let name = toks.get(1).map(String::as_str).unwrap_or("brushed_steel");
                    let preset = parse_preset(name).ok_or_else(|| DslDiagnostic {
                        line: line_no,
                        column: 1,
                        message: format!("unknown material preset '{name}'"),
                        hint: "use brushed_steel, polished_steel, gold, copper, painted_metal, plastic, rubber, glass, ceramic, wood, stone, concrete, leather, cotton, denim, skin, hair, anime_skin, anime_hair".into(),
                    })?;
                    ops.push(DslOp::AssignMaterialBound {
                        alias: alias.clone(),
                        preset: Some(preset),
                        color_hex: None,
                        metallic: None,
                        roughness: None,
                    });
                }
                "color" => {
                    let hex = toks.get(1).cloned().ok_or_else(|| DslDiagnostic {
                        line: line_no,
                        column: 1,
                        message: "color stage requires a hex color like #C0392B".into(),
                        hint: "example: | color #C0392B".into(),
                    })?;
                    let metallic = toks.get(2).and_then(|s| s.parse::<f32>().ok());
                    let roughness = toks.get(3).and_then(|s| s.parse::<f32>().ok());
                    ops.push(DslOp::AssignMaterialBound {
                        alias: alias.clone(),
                        preset: None,
                        color_hex: Some(hex),
                        metallic,
                        roughness,
                    });
                }
                "rests_on" => {
                    let target_tok = toks.get(1).ok_or_else(|| DslDiagnostic {
                        line: line_no,
                        column: 1,
                        message: "rests_on requires a target alias or 'ground'".into(),
                        hint: "example: | rests_on desk  or  | rests_on ground 0.0".into(),
                    })?;
                    let (target_alias, ground_y, offset) =
                        if target_tok.eq_ignore_ascii_case("ground") {
                            let y = parse_f32(&toks, 2, 0.0, line_no)?;
                            let off = parse_f32(&toks, 3, 0.0, line_no)?;
                            (None, Some(y), off)
                        } else if let Ok(y) = target_tok.parse::<f32>() {
                            let off = parse_f32(&toks, 2, 0.0, line_no)?;
                            (None, Some(y), off)
                        } else {
                            let off = parse_f32(&toks, 2, 0.0, line_no)?;
                            (Some(target_tok.clone()), None, off)
                        };
                    ops.push(DslOp::AddContactBound {
                        alias: alias.clone(),
                        target_alias,
                        ground_y,
                        relation: ContactRelation::RestsOn,
                        side: None,
                        alignment: FlushAlignment::Against,
                        offset,
                    });
                }
                "flush_to" => {
                    let target_tok = toks.get(1).ok_or_else(|| DslDiagnostic {
                        line: line_no,
                        column: 1,
                        message: "flush_to requires a target alias and surface side".into(),
                        hint: "example: | flush_to wall front [against|coplanar] [offset]".into(),
                    })?;
                    let side_tok = toks.get(2).ok_or_else(|| DslDiagnostic {
                        line: line_no,
                        column: 2,
                        message: "flush_to requires a surface side (front/back/left/right/top/bottom or pos_x/neg_x/pos_y/neg_y/pos_z/neg_z)".into(),
                        hint: "example: | flush_to wall front".into(),
                    })?;
                    let side = SurfaceSide::parse(side_tok).ok_or_else(|| DslDiagnostic {
                        line: line_no,
                        column: 3,
                        message: format!("unknown surface side '{side_tok}'"),
                        hint: "use front, back, left, right, top, bottom, pos_x, neg_x, pos_y, neg_y, pos_z, or neg_z".into(),
                    })?;
                    let (alignment, offset_idx) = match toks.get(3).map(String::as_str) {
                        Some("coplanar") => (FlushAlignment::Coplanar, 4),
                        Some("against") => (FlushAlignment::Against, 4),
                        _ => (FlushAlignment::Against, 3),
                    };
                    let offset = parse_f32(&toks, offset_idx, 0.0, line_no)?;
                    ops.push(DslOp::AddContactBound {
                        alias: alias.clone(),
                        target_alias: Some(target_tok.clone()),
                        ground_y: None,
                        relation: ContactRelation::FlushTo,
                        side: Some(side),
                        alignment,
                        offset,
                    });
                }
                _ => {
                    return Err(DslDiagnostic {
                        line: line_no,
                        column: 1,
                        message: format!("unknown pipe stage '{skw}'"),
                        hint: "supported stages: move, scale, bevel, mirror, subdivide, smooth, decimate, uv, validate, material, color, rests_on, flush_to".into(),
                    });
                }
            }
        }
    }

    Ok(CompiledDsl {
        ops,
        statement_count: stmt_count,
    })
}

/// Compile and execute a DSL program on `engine`, returning per-command responses and bound aliases.
pub fn execute_dsl(
    engine: &mut CommandEngine,
    source: &str,
) -> BleshyResult<(
    Vec<CommandResponse>,
    std::collections::BTreeMap<String, bleshy_core::ObjectId>,
)> {
    let compiled = compile_dsl(source).map_err(|diag| {
        BleshyError::new(
            ErrorCode::InvalidParameter,
            format!("DSL error at line {}: {}", diag.line, diag.message),
        )
        .with_remediation(diag.hint)
    })?;

    let mut responses = Vec::with_capacity(compiled.ops.len());
    let mut bindings: std::collections::BTreeMap<String, bleshy_core::ObjectId> =
        std::collections::BTreeMap::new();

    for op in compiled.ops {
        match op {
            DslOp::Direct(cmd) => {
                let resp = engine.execute(cmd);
                let failed = !resp.ok;
                let err = resp.error.clone();
                responses.push(resp);
                if failed {
                    return Err(err.unwrap_or_else(|| {
                        BleshyError::new(ErrorCode::InternalError, "DSL command failed")
                    }));
                }
            }
            DslOp::CreateBound { alias, cmd } => {
                let resp = engine.execute(cmd);
                if !resp.ok {
                    return Err(resp.error.unwrap_or_else(|| {
                        BleshyError::new(ErrorCode::InternalError, "DSL create failed")
                    }));
                }
                if let Some(oid_val) = resp
                    .data
                    .as_ref()
                    .and_then(|d| d.get("object_id").or_else(|| d.get("root_id")))
                    && let Ok(oid) =
                        serde_json::from_value::<bleshy_core::ObjectId>(oid_val.clone())
                {
                    bindings.insert(alias, oid);
                }
                responses.push(resp);
            }
            DslOp::TransformBound { alias, transform } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                // Compose with existing local transform
                let cur = engine
                    .scene
                    .objects
                    .get(&oid)
                    .map(|o| o.local_transform)
                    .unwrap_or(Transform::IDENTITY);
                let combined = Transform {
                    translation: cur.translation + transform.translation,
                    rotation: cur.rotation * transform.rotation,
                    scale: cur.scale * transform.scale,
                };
                responses.push(engine.execute(Command::TransformObject {
                    object_id: oid,
                    transform: combined,
                }));
            }
            DslOp::AddModifierBound {
                alias,
                name,
                modifier,
            } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::AddModifier {
                    object_id: oid,
                    name,
                    modifier,
                }));
            }
            DslOp::SubdivideBound { alias, levels } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::Subdivide {
                    object_id: oid,
                    levels,
                    catmull_clark: true,
                }));
            }
            DslOp::SmoothBound { alias, iterations } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::Smooth {
                    object_id: oid,
                    iterations,
                    lambda: 0.35,
                }));
            }
            DslOp::DecimateBound {
                alias,
                target_triangles,
            } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::Decimate {
                    object_id: oid,
                    target_triangles,
                    preserve_boundaries: true,
                }));
            }
            DslOp::UnwrapLscmBound { alias } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::UnwrapLscm {
                    object_id: oid,
                    angle_threshold_deg: 45.0,
                    atlas_resolution: 1024,
                    padding_px: 4,
                }));
            }
            DslOp::ValidateBound { alias } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::ValidateMesh {
                    object_id: oid,
                    check_self_intersections: false,
                }));
            }
            DslOp::RepairBound { alias } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::RepairMesh { object_id: oid }));
            }
            DslOp::AdaptiveSubdivBound {
                alias,
                min_curvature_deg,
                max_edge_length,
            } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::AdaptiveSubdivide {
                    object_id: oid,
                    min_curvature_deg,
                    max_edge_length,
                }));
            }
            DslOp::RetopoBound {
                alias,
                max_dihedral_deg,
            } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::RetopologizeQuad {
                    object_id: oid,
                    max_dihedral_deg,
                }));
            }
            DslOp::SculptBound { alias, stroke } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::SculptMesh {
                    object_id: oid,
                    stroke,
                }));
            }
            DslOp::AssignMaterialBound {
                alias,
                preset,
                color_hex,
                metallic,
                roughness,
            } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                responses.push(engine.execute(Command::DefineAndAssignMaterial {
                    object_id: oid,
                    slot: 0,
                    name: format!("{alias}_mat"),
                    preset,
                    base_color_hex: color_hex,
                    metallic,
                    roughness,
                }));
            }
            DslOp::AddContactBound {
                alias,
                target_alias,
                ground_y,
                relation,
                side,
                alignment,
                offset,
            } => {
                let oid = *bindings
                    .get(&alias)
                    .ok_or_else(|| BleshyError::not_found("dsl alias", &alias))?;
                let target = match target_alias {
                    Some(t) => Some(
                        bindings
                            .get(&t)
                            .copied()
                            .or_else(|| engine.scene.find_object_by_name(&t))
                            .ok_or_else(|| BleshyError::not_found("dsl target alias", &t))?,
                    ),
                    None => None,
                };
                let resp = engine.execute(Command::AddContactConstraint {
                    id: None,
                    subject: oid,
                    target,
                    ground_y,
                    relation,
                    side,
                    alignment,
                    frame: None,
                    offset,
                    tolerance: None,
                    resolve: true,
                });
                let failed = !resp.ok;
                let err = resp.error.clone();
                responses.push(resp);
                if failed {
                    return Err(err.unwrap_or_else(|| {
                        BleshyError::new(ErrorCode::InternalError, "DSL contact constraint failed")
                    }));
                }
            }
        }
    }

    Ok((responses, bindings))
}

fn tokenize(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in s.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch.is_whitespace() && !in_quotes {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if in_quotes {
        return Err("unterminated string literal".into());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

fn parse_f32(toks: &[String], idx: usize, default: f32, line: usize) -> Result<f32, DslDiagnostic> {
    match toks.get(idx) {
        None => Ok(default),
        Some(s) => s.parse::<f32>().map_err(|_| DslDiagnostic {
            line,
            column: idx + 1,
            message: format!("expected numeric argument, got '{s}'"),
            hint: "pass finite floating-point numbers (e.g. 1.25)".into(),
        }),
    }
}

fn parse_primitive_head(
    kw: &str,
    args: &[String],
    auto_idx: &mut usize,
    line: usize,
) -> Result<(PrimitiveSpec, String), DslDiagnostic> {
    // Check optional `as <alias>` suffix
    let (num_args, alias) = if let Some(pos) = args.iter().position(|t| t == "as") {
        let name = args.get(pos + 1).cloned().ok_or_else(|| DslDiagnostic {
            line,
            column: pos + 1,
            message: "'as' requires an object alias name".into(),
            hint: "example: box 1 1 1 as plinth".into(),
        })?;
        (&args[..pos], name)
    } else {
        *auto_idx += 1;
        (args, format!("{kw}_{}", *auto_idx))
    };

    let f = |i: usize, def: f32| -> Result<f32, DslDiagnostic> {
        match num_args.get(i) {
            None => Ok(def),
            Some(s) => s.parse::<f32>().map_err(|_| DslDiagnostic {
                line,
                column: i + 2,
                message: format!("expected number for {kw} parameter {i}, got '{s}'"),
                hint: "check primitive dimensions".into(),
            }),
        }
    };

    let spec = match kw {
        "cube" => PrimitiveSpec::Cube { size: f(0, 1.0)? },
        "box" => PrimitiveSpec::Box {
            width: f(0, 1.0)?,
            height: f(1, 1.0)?,
            depth: f(2, 1.0)?,
        },
        "sphere" => PrimitiveSpec::UvSphere {
            radius: f(0, 0.5)?,
            segments: 28,
            rings: 18,
        },
        "cylinder" => PrimitiveSpec::Cylinder {
            radius: f(0, 0.5)?,
            height: f(1, 1.0)?,
            segments: 24,
            capped: true,
        },
        "cone" => PrimitiveSpec::Cone {
            radius: f(0, 0.5)?,
            height: f(1, 1.0)?,
            segments: 24,
            capped: true,
        },
        "torus" => PrimitiveSpec::Torus {
            major_radius: f(0, 0.6)?,
            minor_radius: f(1, 0.2)?,
            major_segments: 32,
            minor_segments: 16,
        },
        "capsule" => PrimitiveSpec::Capsule {
            radius: f(0, 0.3)?,
            cylinder_height: f(1, 0.8)?,
            segments: 20,
            rings: 10,
        },
        "plane" => PrimitiveSpec::Plane {
            width: f(0, 2.0)?,
            depth: f(1, 2.0)?,
        },
        _ => unreachable!(),
    };
    Ok((spec, alias))
}

fn parse_recipe(kind: &str, args: &[String]) -> Option<RecipeSpec> {
    let f = |i: usize, def: f32| {
        args.get(i)
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(def)
    };
    match kind.to_lowercase().as_str() {
        "mechanical_enclosure" | "enclosure" => Some(RecipeSpec::MechanicalEnclosure {
            width: f(0, 1.2),
            height: f(1, 0.7),
            depth: f(2, 0.9),
            corner_radius: 0.08,
            vent_slots: 4,
        }),
        "scifi_helmet" | "helmet" => Some(RecipeSpec::SciFiHelmet {
            radius: f(0, 0.28),
            visor_height: f(1, 0.12),
            crest_height: 0.04,
        }),
        "robot_limb" | "limb" => Some(RecipeSpec::RobotLimb {
            upper_len: f(0, 0.55),
            lower_len: f(1, 0.5),
            joint_radius: f(2, 0.12),
        }),
        "architectural_bay" | "arch" => Some(RecipeSpec::ArchitecturalBay {
            width: f(0, 2.4),
            height: f(1, 3.2),
            depth: f(2, 0.6),
        }),
        "wristwatch" | "watch" => Some(RecipeSpec::Wristwatch {
            case_radius: f(0, 0.22),
            case_thickness: f(1, 0.06),
            strap_width: f(2, 0.20),
        }),
        "chair_furniture" | "chair" => Some(RecipeSpec::ChairFurniture {
            seat_width: f(0, 0.55),
            seat_depth: f(1, 0.5),
            seat_height: f(2, 0.45),
            back_height: f(3, 0.5),
        }),
        "organic_tree" | "tree" => Some(RecipeSpec::OrganicTree {
            trunk_height: f(0, 2.4),
            trunk_radius: f(1, 0.18),
            canopy_radius: f(2, 1.2),
        }),
        "character_bust_base" | "bust" => Some(RecipeSpec::CharacterBustBase {
            head_height: f(0, 0.26),
            neck_height: f(1, 0.12),
            shoulder_width: f(2, 0.42),
        }),
        _ => None,
    }
}

fn parse_lighting(s: &str) -> Option<LightingPreset> {
    match s.to_lowercase().as_str() {
        "neutral" | "neutral_inspection" => Some(LightingPreset::NeutralInspection),
        "studio" | "studio_product" => Some(LightingPreset::StudioProduct),
        "portrait" | "soft_portrait" => Some(LightingPreset::SoftPortrait),
        "outdoor" | "outdoor_daylight" => Some(LightingPreset::OutdoorDaylight),
        "dramatic" | "dramatic_cinematic" => Some(LightingPreset::DramaticCinematic),
        "stylised" | "stylised_character" | "anime" => Some(LightingPreset::StylisedCharacter),
        _ => None,
    }
}

fn parse_view(s: &str) -> InspectionView {
    match s.to_lowercase().as_str() {
        "front" => InspectionView::Front,
        "back" => InspectionView::Back,
        "left" => InspectionView::Left,
        "right" => InspectionView::Right,
        "top" => InspectionView::Top,
        "bottom" => InspectionView::Bottom,
        _ => InspectionView::ThreeQuarter,
    }
}

fn parse_backend(s: &str) -> RenderBackend {
    match s.to_lowercase().as_str() {
        "cpu" | "cpu_only" => RenderBackend::CpuOnly,
        "gpu" | "wgpu" => RenderBackend::Gpu,
        _ => RenderBackend::Auto,
    }
}

fn parse_preset(s: &str) -> Option<MaterialPresetKind> {
    match s.to_lowercase().as_str() {
        "brushed_steel" => Some(MaterialPresetKind::BrushedSteel),
        "polished_steel" => Some(MaterialPresetKind::PolishedSteel),
        "aluminium" | "aluminum" => Some(MaterialPresetKind::Aluminium),
        "gold" => Some(MaterialPresetKind::Gold),
        "copper" => Some(MaterialPresetKind::Copper),
        "painted_metal" => Some(MaterialPresetKind::PaintedMetal),
        "plastic" => Some(MaterialPresetKind::Plastic),
        "rubber" => Some(MaterialPresetKind::Rubber),
        "glass" => Some(MaterialPresetKind::Glass),
        "ceramic" => Some(MaterialPresetKind::Ceramic),
        "wood" => Some(MaterialPresetKind::Wood),
        "stone" => Some(MaterialPresetKind::Stone),
        "concrete" => Some(MaterialPresetKind::Concrete),
        "leather" => Some(MaterialPresetKind::Leather),
        "cotton" => Some(MaterialPresetKind::Cotton),
        "denim" => Some(MaterialPresetKind::Denim),
        "silk" => Some(MaterialPresetKind::Silk),
        "skin" => Some(MaterialPresetKind::Skin),
        "hair" => Some(MaterialPresetKind::Hair),
        "anime_skin" => Some(MaterialPresetKind::AnimeSkin),
        "anime_hair" => Some(MaterialPresetKind::AnimeHair),
        "stylised_clothing" => Some(MaterialPresetKind::StylisedClothing),
        _ => None,
    }
}
