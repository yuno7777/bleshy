//! Versioned, topic-retrievable Bleshy skill library for AI agents and MCP `bleshy_discover`.

use serde::{Deserialize, Serialize};

/// Compact, structured skill card returned by `bleshy_discover` without flooding agent context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillCard {
    pub id: String,
    pub version: String,
    pub topic: String,
    pub summary: String,
    pub recommended_commands: Vec<String>,
    pub dsl_example: String,
    pub preconditions: Vec<String>,
    pub failure_recovery: String,
}

/// Built-in versioned skill catalog synchronized with `skills/*/SKILL.md`.
#[must_use]
pub fn builtin_skill_catalog() -> Vec<SkillCard> {
    vec![
        SkillCard {
            id:"generate-asset".into(),version:"1.0.0".into(),topic:"generation".into(),
            summary:"Use generation_profiles for levels, set_generation_profile for scoped edits. Build editable rooms, workshops, streets, markets and camps with seed and density 1 to 4. Use refine_scene with root_id and intent for desk placement, space, lighting or metal. Also supports instruments, storage, machines, people, birds, vehicles, timber structures, trees, seating, linkages or audio devices from short descriptions. JSON accepts color, scale, shoulder_ratio, portrait_path with head_fit, and max_triangles.".into(),
            recommended_commands:vec!["generation_profiles".into(),"generate_asset".into(),"set_generation_profile".into(),"refine_scene".into(),"frame_camera".into(),"save_scene".into()],
            dsl_example:"generate Studio teal radio\nframe three_quarter".into(),
            preconditions:vec!["Use a new name and one supported subject.".into()],
            failure_recovery:"Check subject, triangle budget and reference roles.".into(),
        },
        SkillCard {
            id:"dressed-character".into(),version:"1.0.0".into(),topic:"character".into(),
            summary:"Generate a grouped native character with editable garments, hands, face and hair. Choose jacket, hoodie, adventurer or cyber. Append portrait for a locally generated CC0-derived bust, or supply portrait_path in JSON.".into(),
            recommended_commands:vec!["create_character".into(),"analyze_asset".into(),"frame_camera".into()],
            dsl_example:"character Scout adventurer\nframe three_quarter".into(),
            preconditions:vec!["New character name. Outfit build -1..1, stride 0..1 and hem 0..0.48.".into()],
            failure_recovery:"Check the triangle budget. Inspect front and side for garment overlap and reduce stride or hem.".into(),
        },
        SkillCard {
            id: "engine-overview".into(),
            version: "2.0.0".into(),
            topic: "architecture".into(),
            summary: "Core Bleshy concepts: stable IDs, CoW transactions/branches, CPU-first rasterizer, and compact JSON/DSL commands.".into(),
            recommended_commands: vec!["create_scene".into(), "inspect_scene".into(), "execute_dsl".into()],
            dsl_example: "scene \"demo\"\nbox 1 1 1 as cube | material brushed_steel\nrender \"out/demo.png\" 512 512 cpu".into(),
            preconditions: vec!["Valid ResourceBudgets".into()],
            failure_recovery: "Inspect ErrorCode and remediation hint; rollback transaction on failed multi-step edits.".into(),
        },
        SkillCard {
            id: "geometry-fundamentals".into(),
            version: "2.0.0".into(),
            topic: "geometry".into(),
            summary: "21 parametric primitives, curves/tubes/lofts/revolves, BVH-localized booleans, and sparse octree Dual Contouring SDFs.".into(),
            recommended_commands: vec!["create_primitive".into(), "create_tube".into(), "create_revolve".into(), "create_sdf_mesh".into(), "boolean_op".into()],
            dsl_example: "box 2 1 2 as base | bevel 0.05 | subdivide 1".into(),
            preconditions: vec!["Closed manifold inputs for exact CSG (or enable allow_sdf_fallback)".into()],
            failure_recovery: "Run repair_mesh or enable allow_sdf_fallback if CSG reports NonManifoldTopology.".into(),
        },
        SkillCard {
            id: "procedural-modelling".into(),
            version: "2.0.0".into(),
            topic: "recipes".into(),
            summary: "High-level parametric recipes (enclosure, helmet, robot limb, arch bay, watch, chair, tree, character bust) + pipe DSL.".into(),
            recommended_commands: vec!["create_recipe".into(), "execute_dsl".into(), "add_modifier".into()],
            dsl_example: "recipe scifi_helmet\nlighting studio_product\nrender \"out/helmet.png\" 512 512 cpu".into(),
            preconditions: vec!["Positive recipe dimensions".into()],
            failure_recovery: "Adjust recipe parameters within realistic scale (0.05m..20m) and inspect craftsmanship diagnostics.".into(),
        },
        SkillCard {
            id: "topology-validation".into(),
            version: "2.0.0".into(),
            topic: "validation".into(),
            summary: "14-check mesh validation, revision-keyed GeometryCertificate (ClosedSolid vs IntentionalOpenSurface), and spatial craftsmanship checks.".into(),
            recommended_commands: vec!["validate_mesh".into(), "repair_mesh".into(), "select_semantic".into(), "analyze_craftsmanship".into()],
            dsl_example: "box 1 1 1 as b | validate".into(),
            preconditions: vec!["Existing object_id with mesh".into()],
            failure_recovery: "Use repair_mesh for degenerate faces/winding; check floating_parts in analyze_craftsmanship.".into(),
        },
        SkillCard {
            id: "polygon-efficiency".into(),
            version: "2.0.0".into(),
            topic: "optimization".into(),
            summary: "Open-seam-safe QEM decimation, LOD generation, LSCM conformal UV unwrapping, MaxRects atlas packing, and high-to-low normal baking.".into(),
            recommended_commands: vec!["decimate".into(), "generate_lod".into(), "unwrap_lscm".into(), "bake_high_to_low_normal".into()],
            dsl_example: "sphere 1.0 as hi | uv lscm | decimate 400".into(),
            preconditions: vec!["Target triangle count >= 12".into()],
            failure_recovery: "Preserve boundaries/material seams during decimation; re-run unwrap_lscm if UV overlaps > 0.".into(),
        },
        SkillCard {
            id: "material-fundamentals".into(),
            version: "2.0.0".into(),
            topic: "materials".into(),
            summary: "22 PBR & stylised material presets, compound define_and_assign_material, layered wear/dirt/grunge stacks, and MaterialGraph WGSL.".into(),
            recommended_commands: vec!["define_and_assign_material".into(), "set_material_color".into(), "add_material_layer".into()],
            dsl_example: "box 1 1 1 as part | material brushed_steel | color #8A9BA8".into(),
            preconditions: vec!["Valid hex color (#RRGGBB) or preset name".into()],
            failure_recovery: "Use list_presets or inspect_scene to verify material IDs.".into(),
        },
        SkillCard {
            id: "rendering-and-lighting".into(),
            version: "2.0.0".into(),
            topic: "rendering".into(),
            summary: "Unified Auto/GPU/CPU rendering (zero-GPU CpuOnly tile rasterizer), 6 lighting presets, and 9 diagnostic passes.".into(),
            recommended_commands: vec!["set_lighting_preset".into(), "frame_camera".into(), "render_image".into()],
            dsl_example: "lighting studio_product\nrender \"out/preview.png\" 512 512 cpu".into(),
            preconditions: vec!["At least one visible object in scene".into()],
            failure_recovery: "Pass backend='cpu' on headless machines without GPU drivers.".into(),
        },
        SkillCard {
            id: "visual-inspection".into(),
            version: "2.0.0".into(),
            topic: "evaluation".into(),
            summary: "Deterministic Tier-1 visual inspection (IoU, SSIM, RMSE, CIEDE2000), color palette comparison, and checkpoint rollback refinement.".into(),
            recommended_commands: vec!["compare_renders".into(), "analyze_region_color".into(), "create_checkpoint".into(), "restore_checkpoint".into()],
            dsl_example: "checkpoint \"before_edit\"".into(),
            preconditions: vec!["Aligned camera viewpoints for reference comparisons".into()],
            failure_recovery: "Always checkpoint before refinement edits and restore best candidate on regression.".into(),
        },
    ]
}

/// Search skills by keyword across id, topic, summary, and commands.
#[must_use]
pub fn search_skills(query: &str) -> Vec<SkillCard> {
    let q = query.trim().to_lowercase();
    let all = builtin_skill_catalog();
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|s| {
            s.id.to_lowercase().contains(&q)
                || s.topic.to_lowercase().contains(&q)
                || s.summary.to_lowercase().contains(&q)
                || s.recommended_commands
                    .iter()
                    .any(|c| c.to_lowercase().contains(&q))
        })
        .collect()
}
