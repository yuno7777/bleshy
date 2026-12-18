//! Milestone IV Locked Held-Out Generalization Benchmark Assets (11–20):
//! Unfamiliar assets across 10 distinct creative domains built using Bleshy's reusable
//! semantic compiler, spatial constraint solver, organic head/body/hair builders,
//! architectural grammar, botanical branching grammar, thermal-talus terrain grammar,
//! and hard-surface detail planner — zero external models or hardcoded blobs.

use crate::stress_assets::{
    StressAssetDescriptor, add_backdrop_disk, add_obj, attach_procedural_maps,
    build_parametric_surface,
};
use bleshy_core::{CancellationToken, ResourceBudgets};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    AnatomicalHeadParams, ArchStructureSpec, AssetCategory, BotanicalTreeSpec, Curve3D,
    DetailQualityTier, HumanoidBodyParams, PrimitiveSpec, RoofStyle, ScalpHairParams,
    SdfExtractMethod, SdfExtractOptions, SdfNode, SemanticAssetSpec, SemanticPartSpec,
    SpatialConstraint, StyleProfile, TerrainPatchSpec, compile_semantic_asset, extract_sdf_mesh,
    generate_architectural_structure, generate_bevelled_panel, generate_botanical_tree,
    generate_primitive, generate_scalp_capped_hair, generate_skeleton_guided_body,
    generate_stylised_head, generate_terrain_patch, join_meshes, smooth_taubin, tube_along_curve,
};
use bleshy_material::{
    MaterialDefinition, MaterialPresetKind, ShadingModel, ToonParams, build_preset_material,
};
use bleshy_math::{Aabb, LinearColor, Transform, Vec3};
use bleshy_mesh::EditableMesh;
use bleshy_scene::{Light, LightKind, LightingPreset, Scene};
use bleshy_texture::ProceduralTextureKind;
use std::f32::consts::{PI, TAU};

/// Return all 10 held-out Milestone IV generalization assets `(Scene, StressAssetDescriptor)`.
pub fn build_all_heldout_assets(budgets: &ResourceBudgets) -> Vec<(Scene, StressAssetDescriptor)> {
    vec![
        build_asset_11_heldout_stylised_knight_bust(budgets),
        build_asset_12_heldout_cyberpunk_courier(budgets),
        build_asset_13_heldout_ceramic_tea_set(budgets),
        build_asset_14_heldout_retro_camera(budgets),
        build_asset_15_heldout_pagoda_shrine(budgets),
        build_asset_16_heldout_bonsai_pine(budgets),
        build_asset_17_heldout_armored_beetle(budgets),
        build_asset_18_heldout_mecha_drone(budgets),
        build_asset_19_heldout_alpine_cottage_rock(budgets),
        build_asset_20_heldout_art_deco_lobby(budgets),
    ]
}

// -------------------------------------------------------------------------------------------------
fn trim(
    scene: &mut Scene,
    name: &str,
    points: Vec<Vec3>,
    radius: f32,
    material: bleshy_core::MaterialId,
    b: &ResourceBudgets,
) {
    let path = Curve3D::CatmullRom {
        points,
        closed: false,
        tension: 0.35,
    };
    let mesh = tube_along_curve(&path, radius, 8, radius * 0.6, true, b).unwrap();
    add_obj(scene, name, mesh, Transform::IDENTITY, material, b);
}

// 11. Stylised Female Knight Bust
// -------------------------------------------------------------------------------------------------
pub fn build_asset_11_heldout_stylised_knight_bust(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("11_heldout_stylised_knight_bust");
    scene.apply_lighting_preset(LightingPreset::StylisedCharacter);
    add_backdrop_disk(&mut scene, -0.34, 2.5, "#1E222E", 0.72, budgets);

    let mut skin = build_preset_material(MaterialPresetKind::AnimeSkin);
    skin.base_color = LinearColor::WHITE;
    skin.toon = ToonParams {
        bands: 3,
        shadow_tint: LinearColor::from_hex("#D39E9A").unwrap(),
        rim_color: LinearColor::from_hex("#FFF5EB").unwrap(),
        rim_strength: 0.25,
        rim_power: 3.2,
        specular_threshold: 0.88,
        specular_strength: 0.12,
        outline_width: 0.0018,
        outline_color: LinearColor::from_hex("#452D32").unwrap(),
    };
    let skin_id = scene.materials.insert_definition(skin);

    let mut hair = build_preset_material(MaterialPresetKind::AnimeHair);
    hair.base_color = LinearColor::WHITE;
    hair.toon.shadow_tint = LinearColor::from_hex("#8E6E46").unwrap();
    hair.toon.outline_width = 0.0006;
    let hair_id = scene.materials.insert_definition(hair);

    let mut armor = build_preset_material(MaterialPresetKind::PolishedSteel);
    armor.base_color = LinearColor::from_hex("#455675").unwrap();
    armor.roughness = 0.32;
    let armor_id = scene.materials.insert_definition(armor);

    let mut gold = build_preset_material(MaterialPresetKind::Gold);
    gold.roughness = 0.20;
    let gold_id = scene.materials.insert_definition(gold);

    let mut velvet = build_preset_material(MaterialPresetKind::Cotton);
    velvet.base_color = LinearColor::from_hex("#1D2A4A").unwrap();
    let velvet_id = scene.materials.insert_definition(velvet);

    let mut sclera = MaterialDefinition::new("knight_sclera");
    sclera.shading_model = ShadingModel::Toon;
    sclera.base_color = LinearColor::from_hex("#F7F7FA").unwrap();
    sclera.toon.outline_width = 0.0;
    let sclera_id = scene.materials.insert_definition(sclera);

    let mut iris = MaterialDefinition::new("knight_iris");
    iris.shading_model = ShadingModel::Unlit;
    iris.base_color = LinearColor::WHITE;
    let iris_id = scene.materials.insert_definition(iris);

    let mut lash = MaterialDefinition::new("knight_lash");
    lash.base_color = LinearColor::from_hex("#221C1A").unwrap();
    let lash_id = scene.materials.insert_definition(lash);

    let mut lip = MaterialDefinition::new("knight_lip");
    lip.shading_model = ShadingModel::Toon;
    lip.base_color = LinearColor::from_hex("#C9787A").unwrap();
    lip.toon.outline_width = 0.0;
    let lip_id = scene.materials.insert_definition(lip);

    // Reusable anatomical head + golden-blonde scalp-capped hair
    let head_params = AnatomicalHeadParams {
        head_height: 0.34,
        jaw_taper: 0.68,
        chin_sharpness: 0.70,
        eye_scale: 1.02,
        nose_prominence: 0.022,
        lip_fullness: 0.011,
        ear_scale: 1.0,
        stylization: 0.72,
        iris_color_hex: "#2D8E68".into(),
        include_neck: true,
    };
    for p in generate_stylised_head(&head_params, budgets).unwrap() {
        let mid = match p.region.as_str() {
            "eyes" => sclera_id,
            "iris" => iris_id,
            "eyelids" => lash_id,
            "brows" => hair_id,
            "lips" => lip_id,
            _ => skin_id,
        };
        add_obj(&mut scene, &p.name, p.mesh, p.transform, mid, budgets);
    }

    let hair_parts = generate_scalp_capped_hair(
        &ScalpHairParams {
            skull_center: Vec3::new(0.0, 0.17, 0.0),
            skull_radii: Vec3::new(0.145, 0.178, 0.158),
            length: 0.34,
            fringe_count: 8,
            back_lock_count: 16,
            part_offset_x: 0.02,
            root_color_hex: "#F2D48E".into(),
            tip_color_hex: "#B88842".into(),
            clearance: 0.010,
        },
        budgets,
    )
    .unwrap();
    for p in hair_parts {
        add_obj(&mut scene, &p.name, p.mesh, p.transform, hair_id, budgets);
    }

    // Golden knight circlet tiara seated on forehead
    let circlet = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.165,
            minor_radius: 0.010,
            major_segments: 36,
            minor_segments: 10,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "gold_circlet",
        circlet,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.255, 0.005),
            Vec3::new(14.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        gold_id,
        budgets,
    );

    // Sculpted steel cuirass & gorget collar + shoulder pauldrons
    let cuirass = build_parametric_surface(
        48,
        28,
        true,
        true,
        "cuirass",
        |u, v| {
            let a = u * TAU;
            let y = -0.33 + v * 0.30;
            let flare = (-(v - 0.65).powi(2) / 0.09).exp() * 0.06;
            let collar = ((v - 0.80) / 0.20).clamp(0.0, 1.0);
            let rx = 0.20 + flare - collar * 0.11;
            let rz = 0.14 + flare * 0.5 - collar * 0.05;
            let ridge = a.cos().max(0.0).powf(6.0) * 0.022 * (1.0 - collar);
            Vec3::new(a.sin() * rx, y, a.cos() * (rz + ridge) - 0.015)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "steel_cuirass",
        cuirass,
        Transform::IDENTITY,
        armor_id,
        budgets,
    );

    let gorget_rim = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.105,
            minor_radius: 0.013,
            major_segments: 32,
            minor_segments: 10,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "gorget_gold_rim",
        gorget_rim,
        Transform::from_translation(Vec3::new(0.0, -0.04, -0.015)),
        gold_id,
        budgets,
    );

    for s in [-1.0_f32, 1.0] {
        let pauldron = build_parametric_surface(
            24,
            16,
            false,
            false,
            "pauldron",
            |u, v| {
                let a = (u - 0.5) * PI * 0.95;
                let p = (v - 0.35) * PI * 0.72;
                let r = 0.115 + (1.0 - v) * 0.020;
                Vec3::new(
                    s * (0.19 + r * p.cos() * 0.85),
                    -0.12 + p.sin() * 0.085,
                    a.sin() * r * 0.95 - 0.015,
                )
            },
            |_, _| [1.0, 1.0, 1.0, 1.0],
        );
        add_obj(
            &mut scene,
            if s < 0.0 { "pauldron_l" } else { "pauldron_r" },
            pauldron,
            Transform::IDENTITY,
            armor_id,
            budgets,
        );
    }

    // Follow the breastplate cross-sections, sweeping the inlay toward the collar.
    for side in [-1., 1.] {
        for band in [0., 1.] {
            let points = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.;
                    let v = 0.24 + 0.47 * t + band * 0.085;
                    let a = side * (0.04 + 1.17 * t.powf(1.6));
                    let flare = (-(v - 0.65).powi(2) / 0.09).exp() * 0.06;
                    Vec3::new(
                        a.sin() * (0.203 + flare),
                        -0.33 + v * 0.30,
                        a.cos() * (0.143 + flare * 0.5 + 0.022 * a.cos().powi(6)) - 0.015,
                    )
                })
                .collect();
            trim(&mut scene, "cuirass_inlay", points, 0.004, gold_id, budgets);
        }
        trim(
            &mut scene,
            "crown_filigree",
            vec![
                Vec3::new(0., 0.218, 0.19),
                Vec3::new(side * 0.065, 0.243, 0.181),
                Vec3::new(side * 0.135, 0.257, 0.119),
                Vec3::new(side * 0.16, 0.253, 0.035),
            ],
            0.005,
            gold_id,
            budgets,
        );
    }
    let mut gem = build_preset_material(MaterialPresetKind::PolishedSteel);
    gem.base_color = LinearColor::from_hex("#059C86").unwrap();
    gem.metallic = 0.42;
    let jewel = scene.materials.insert_definition(gem);
    for (name, y, z, size) in [
        ("gorget_jewel", -0.116, 0.18, 0.035),
        ("crown_jewel", 0.229, 0.193, 0.016),
    ] {
        for (layer, mat) in [(1.22, gold_id), (1., jewel)] {
            let mesh = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: size * layer,
                    segments: 10,
                    rings: 6,
                },
                &PrimitiveOptions::default(),
                budgets,
            )
            .unwrap();
            add_obj(
                &mut scene,
                name,
                mesh,
                Transform::from_euler_deg(
                    Vec3::new(0., y, z + (1.22 - layer) * size * 1.6),
                    Vec3::ZERO,
                    Vec3::new(0.75, 1., 0.44),
                ),
                mat,
                budgets,
            );
        }
    }
    // Navy cape clasp drape behind shoulders
    let cape = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.28,
            top_radius: 0.14,
            height: 0.28,
            segments: 28,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "cape_mantle",
        cape,
        Transform::from_translation(Vec3::new(0.0, -0.19, -0.08)),
        velvet_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "11_heldout_stylised_knight_bust".into(),
        title: "Held-Out: Stylised Knight Bust".into(),
        target_tri_min: 10_000,
        target_tri_max: 35_000,
        hero_eye: Vec3::new(0.42, 0.16, 0.95),
        hero_target: Vec3::new(0.0, 0.05, 0.0),
        hero_fov_deg: 36.0,
        closeup_eye: Vec3::new(0.10, 0.18, 0.54),
        closeup_target: Vec3::new(0.0, 0.16, 0.06),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_stylised_head(emerald iris, stylization=0.72, neck=true)".into(),
            "generate_scalp_capped_hair(golden blonde, skull-clearance projection)".into(),
            "build_parametric_surface(steel cuirass + bilateral pauldrons + gold circlet/gorget)".into(),
        ],
        workarounds_and_notes: vec![
            "Built strictly from reusable Milestone IV organic head/hair systems without asset-specific hacks.".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 12. Held-Out Cyberpunk Courier (Full Body)
// -------------------------------------------------------------------------------------------------
pub fn build_asset_12_heldout_cyberpunk_courier(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("12_heldout_cyberpunk_courier");
    scene.apply_lighting_preset(LightingPreset::DramaticCinematic);
    add_backdrop_disk(&mut scene, 0.0, 3.8, "#161A22", 0.55, budgets);

    let mut skin = build_preset_material(MaterialPresetKind::Skin);
    skin.base_color = LinearColor::from_hex("#ECC4B0").unwrap();
    let skin_id = scene.materials.insert_definition(skin);

    let mut hair = build_preset_material(MaterialPresetKind::Hair);
    hair.base_color = LinearColor::WHITE;
    hair.roughness = 0.48;
    let hair_id = scene.materials.insert_definition(hair);

    let mut jacket = build_preset_material(MaterialPresetKind::Leather);
    jacket.base_color = LinearColor::from_hex("#374369").unwrap();
    jacket.roughness = 0.42;
    let jacket_id = scene.materials.insert_definition(jacket);

    let mut pants = build_preset_material(MaterialPresetKind::Denim);
    pants.base_color = LinearColor::from_hex("#30253E").unwrap();
    let pants_id = scene.materials.insert_definition(pants);

    let mut boots = build_preset_material(MaterialPresetKind::Rubber);
    boots.base_color = LinearColor::from_hex("#15171D").unwrap();
    let boots_id = scene.materials.insert_definition(boots);

    let mut neon = MaterialDefinition::new("cyber_neon_cyan");
    neon.base_color = LinearColor::from_hex("#00E8FF").unwrap();
    neon.emissive = LinearColor::from_hex("#00D4FF").unwrap();
    neon.emissive_strength = 4.5;
    let neon_id = scene.materials.insert_definition(neon);

    let mut visor = MaterialDefinition::new("cyber_shades");
    visor.base_color = LinearColor::from_hex("#FF2E88").unwrap();
    visor.metallic = 0.92;
    visor.roughness = 0.08;
    visor.emissive = LinearColor::from_hex("#450822").unwrap();
    visor.emissive_strength = 0.8;
    let visor_id = scene.materials.insert_definition(visor);

    let mut sclera = MaterialDefinition::new("c_sclera");
    sclera.base_color = LinearColor::from_hex("#F6F6FA").unwrap();
    let sclera_id = scene.materials.insert_definition(sclera);
    let mut iris = MaterialDefinition::new("c_iris");
    iris.shading_model = ShadingModel::Unlit;
    iris.base_color = LinearColor::WHITE;
    let iris_id = scene.materials.insert_definition(iris);
    let mut lash = MaterialDefinition::new("c_lash");
    lash.base_color = LinearColor::from_hex("#1A1822").unwrap();
    let lash_id = scene.materials.insert_definition(lash);

    // Skeleton-guided full humanoid body grounded at y = 0
    for p in generate_skeleton_guided_body(&HumanoidBodyParams::default(), budgets).unwrap() {
        let mid = match p.region.as_str() {
            "torso" | "arms" => jacket_id,
            "legs" => pants_id,
            "hands" => skin_id,
            _ => boots_id,
        };
        add_obj(&mut scene, &p.name, p.mesh, p.transform, mid, budgets);
    }

    // Reusable head + electric-violet scalp-capped hair
    let head_tf = Transform::from_translation(Vec3::new(0.0, 1.45, 0.0));
    for p in generate_stylised_head(
        &AnatomicalHeadParams {
            head_height: 0.24,
            iris_color_hex: "#9B4DFF".into(),
            include_neck: true,
            ..Default::default()
        },
        budgets,
    )
    .unwrap()
    {
        let mid = match p.region.as_str() {
            "eyes" => sclera_id,
            "iris" => iris_id,
            "eyelids" => lash_id,
            "brows" => hair_id,
            _ => skin_id,
        };
        add_obj(&mut scene, &p.name, p.mesh, head_tf, mid, budgets);
    }
    for p in generate_scalp_capped_hair(
        &ScalpHairParams {
            skull_center: Vec3::new(0.0, 1.57, 0.0),
            skull_radii: Vec3::new(0.105, 0.125, 0.115),
            length: 0.16,
            fringe_count: 6,
            back_lock_count: 14,
            part_offset_x: -0.02,
            root_color_hex: "#28224A".into(),
            tip_color_hex: "#6B42C8".into(),
            clearance: 0.007,
        },
        budgets,
    )
    .unwrap()
    {
        add_obj(
            &mut scene,
            &p.name,
            p.mesh,
            Transform::IDENTITY,
            hair_id,
            budgets,
        );
    }

    // Emissive techwear high collar + neon trim ring + courier messenger bag + wraparound cyber visor
    let collar = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.115,
            minor_radius: 0.018,
            major_segments: 32,
            minor_segments: 10,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "tech_collar_neon",
        collar,
        Transform::from_translation(Vec3::new(0.0, 1.43, 0.0)),
        neon_id,
        budgets,
    );

    let shades = generate_bevelled_panel(0.155, 0.036, 0.045, 0.18, budgets).unwrap();
    add_obj(
        &mut scene,
        "cyber_visor_shades",
        shades,
        Transform::from_translation(Vec3::new(0.0, 1.575, 0.108)),
        visor_id,
        budgets,
    );

    let mut accent = build_preset_material(MaterialPresetKind::Leather);
    accent.base_color = LinearColor::from_hex("#E75A33").unwrap();
    let orange = scene.materials.insert_definition(accent);
    let chrome = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::PolishedSteel));
    let strap = vec![
        Vec3::new(-0.17, 0.96, 0.084),
        Vec3::new(-0.09, 1.073, 0.091),
        Vec3::new(0., 1.2, 0.123),
        Vec3::new(0.102, 1.35, 0.104),
        Vec3::new(0.145, 1.419, 0.),
        Vec3::new(0.105, 1.34, -0.108),
        Vec3::new(-0.02, 1.18, -0.134),
        Vec3::new(-0.18, 1., -0.13),
    ];
    trim(&mut scene, "crossbody_strap", strap, 0.019, orange, budgets);
    for offset in [-1., 1.] {
        trim(
            &mut scene,
            "jacket_piping",
            vec![
                Vec3::new(offset * 0.095, 0.86, 0.097),
                Vec3::new(offset * 0.075, 1.08, 0.082),
                Vec3::new(offset * 0.096, 1.26, 0.105),
                Vec3::new(offset * 0.16, 1.37, 0.077),
            ],
            0.004,
            neon_id,
            budgets,
        );
    }
    for (name, pos, dims, mat) in [
        (
            "utility_buckle",
            [0., 1.20, 0.142],
            [0.062, 0.055, 0.018],
            chrome,
        ),
        (
            "buckle_insert",
            [0., 1.20, 0.154],
            [0.041, 0.032, 0.01],
            boots_id,
        ),
        (
            "visor_bridge",
            [0., 1.59, 0.132],
            [0.095, 0.005, 0.005],
            neon_id,
        ),
        (
            "hip_pocket",
            [0.102, 0.91, 0.094],
            [0.097, 0.114, 0.05],
            boots_id,
        ),
        (
            "pocket_flap",
            [0.102, 0.939, 0.124],
            [0.10, 0.043, 0.016],
            orange,
        ),
    ] {
        let [w, h, d] = dims;
        let mesh = generate_bevelled_panel(w, h, d, 0.15, budgets).unwrap();
        add_obj(
            &mut scene,
            name,
            mesh,
            Transform::from_translation(Vec3::from_array(pos)),
            mat,
            budgets,
        );
    }
    let satchel = generate_bevelled_panel(0.28, 0.22, 0.10, 0.12, budgets).unwrap();
    add_obj(
        &mut scene,
        "courier_satchel",
        satchel,
        Transform::from_euler_deg(
            Vec3::new(-0.18, 0.94, -0.04),
            Vec3::new(0.0, 72.0, -8.0),
            Vec3::ONE,
        ),
        jacket_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "12_heldout_cyberpunk_courier".into(),
        title: "Held-Out: Cyberpunk Courier".into(),
        target_tri_min: 8_000,
        target_tri_max: 40_000,
        hero_eye: Vec3::new(1.25, 1.15, 2.35),
        hero_target: Vec3::new(0.0, 0.88, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.24, 1.58, 0.58),
        closeup_target: Vec3::new(0.0, 1.54, 0.0),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_skeleton_guided_body(1.70m grounded humanoid)".into(),
            "generate_stylised_head + generate_scalp_capped_hair".into(),
            "generate_bevelled_panel(cyber visor, messenger satchel) + emissive collar".into(),
        ],
        workarounds_and_notes: vec![
            "Tests Milestone IV full-body generalization on an unfamiliar sci-fi character archetype.".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 13. Held-Out Glazed Ceramic Tea Set (Compiled via SemanticAssetSpec + Constraint Solver!)
// -------------------------------------------------------------------------------------------------
pub fn build_asset_13_heldout_ceramic_tea_set(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("13_heldout_ceramic_tea_set");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_backdrop_disk(&mut scene, -0.002, 2.5, "#1E2128", 0.60, budgets);

    let mut celadon = build_preset_material(MaterialPresetKind::Ceramic);
    celadon.base_color = LinearColor::from_hex("#7DA89C").unwrap();
    celadon.roughness = 0.14;
    celadon.extensions.clearcoat = 0.95;
    celadon.extensions.clearcoat_roughness = 0.05;
    let celadon_id = scene.materials.insert_definition(celadon);

    let mut walnut = build_preset_material(MaterialPresetKind::Wood);
    attach_procedural_maps(
        &mut scene,
        &mut walnut,
        ProceduralTextureKind::WoodGrain,
        8.0,
        1301,
        0.24,
        LinearColor::from_hex("#3C2415").unwrap(),
        LinearColor::from_hex("#5E3A24").unwrap(),
        512,
        budgets,
    );
    walnut.roughness = 0.34;
    let walnut_id = scene.materials.insert_definition(walnut);

    let mut gold = build_preset_material(MaterialPresetKind::Gold);
    gold.roughness = 0.18;
    let gold_id = scene.materials.insert_definition(gold);

    // Compile tray + teapot body + lid + finial + 2 symmetric cups via SemanticAssetSpec & SpatialConstraint solver!
    let spec = SemanticAssetSpec {
        name: "ceramic_tea_set".into(),
        category: AssetCategory::HardSurfaceProduct,
        style: StyleProfile::RealisticPbr,
        quality: DetailQualityTier::High,
        target_height: None,
        max_triangles: Some(25_000),
        seed: 13,
        parts: vec![
            SemanticPartSpec::Primitive {
                name: "walnut_tray".into(),
                spec: PrimitiveSpec::RoundedCube {
                    width: 0.62,
                    height: 0.028,
                    depth: 0.42,
                    radius: 0.010,
                    segments: 3,
                },
                transform: Transform::from_translation(Vec3::new(0.0, 0.20, 0.0)), // solver grounds to y=0!
                material: "wood".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "teapot_body".into(),
                spec: PrimitiveSpec::Lathe {
                    profile: vec![
                        [0.001, 0.0],
                        [0.068, 0.0],
                        [0.092, 0.035],
                        [0.108, 0.085],
                        [0.098, 0.135],
                        [0.064, 0.165],
                        [0.060, 0.175],
                    ],
                    segments: 40,
                    closed: true,
                },
                transform: Transform::from_translation(Vec3::new(-0.08, 0.35, -0.02)),
                material: "ceramic".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "teapot_lid".into(),
                spec: PrimitiveSpec::Lathe {
                    profile: vec![
                        [0.064, 0.0],
                        [0.066, 0.012],
                        [0.044, 0.028],
                        [0.012, 0.036],
                        [0.022, 0.052],
                        [0.001, 0.060],
                    ],
                    segments: 32,
                    closed: true,
                },
                transform: Transform::from_translation(Vec3::new(0.12, 0.60, 0.10)),
                material: "gold".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "cup_left".into(),
                spec: PrimitiveSpec::Lathe {
                    profile: vec![
                        [0.001, 0.0],
                        [0.032, 0.0],
                        [0.046, 0.035],
                        [0.048, 0.068],
                        [0.044, 0.072],
                        [0.040, 0.066],
                        [0.036, 0.016],
                        [0.001, 0.014],
                    ],
                    segments: 32,
                    closed: true,
                },
                transform: Transform::from_translation(Vec3::new(0.16, 0.25, 0.09)),
                material: "ceramic".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "cup_right".into(),
                spec: PrimitiveSpec::Lathe {
                    profile: vec![
                        [0.001, 0.0],
                        [0.032, 0.0],
                        [0.046, 0.035],
                        [0.048, 0.068],
                        [0.044, 0.072],
                        [0.040, 0.066],
                        [0.036, 0.016],
                        [0.001, 0.014],
                    ],
                    segments: 32,
                    closed: true,
                },
                transform: Transform::from_translation(Vec3::new(0.16, 0.25, -0.09)),
                material: "ceramic".into(),
                intentional_open_surface: false,
            },
        ],
        constraints: vec![
            SpatialConstraint::GroundContact {
                part: "walnut_tray".into(),
                ground_y: 0.0,
                hard: true,
            },
            SpatialConstraint::AttachSocket {
                parent: "walnut_tray".into(),
                child: "teapot_body".into(),
                parent_anchor: [-0.26, 1.0, -0.05],
                child_anchor: [0.0, -1.0, 0.0],
                offset: [0.0, 0.0, 0.0],
                hard: true,
            },
            SpatialConstraint::AttachSocket {
                parent: "teapot_body".into(),
                child: "teapot_lid".into(),
                parent_anchor: [0.0, 1.0, 0.0],
                child_anchor: [0.0, -1.0, 0.0],
                offset: [0.0, -0.004, 0.0],
                hard: true,
            },
            SpatialConstraint::AttachSocket {
                parent: "walnut_tray".into(),
                child: "cup_left".into(),
                parent_anchor: [0.46, 1.0, 0.36],
                child_anchor: [0.0, -1.0, 0.0],
                offset: [0.0, 0.0, 0.0],
                hard: true,
            },
            SpatialConstraint::AttachSocket {
                parent: "walnut_tray".into(),
                child: "cup_right".into(),
                parent_anchor: [0.46, 1.0, -0.36],
                child_anchor: [0.0, -1.0, 0.0],
                offset: [0.0, 0.0, 0.0],
                hard: true,
            },
        ],
    };

    let compiled = compile_semantic_asset(&spec, budgets).unwrap();
    let mut teapot_pos = Vec3::new(-0.08, 0.028, -0.01);
    for p in compiled.parts {
        if p.name == "teapot_body" {
            teapot_pos = p.transform.translation;
        }
        let mid = match p.suggested_material.as_str() {
            "wood" => walnut_id,
            "gold" => gold_id,
            _ => celadon_id,
        };
        add_obj(&mut scene, &p.name, p.mesh, p.transform, mid, budgets);
    }

    // Curved S-spout & arched handle seated cleanly into solved teapot_pos
    let spout_curve = Curve3D::CatmullRom {
        points: vec![
            teapot_pos + Vec3::new(0.085, 0.065, 0.0),
            teapot_pos + Vec3::new(0.145, 0.095, 0.0),
            teapot_pos + Vec3::new(0.175, 0.148, 0.0),
            teapot_pos + Vec3::new(0.195, 0.165, 0.0),
        ],
        closed: false,
        tension: 0.35,
    };
    let spout = tube_along_curve(&spout_curve, 0.014, 14, 0.005, true, budgets).unwrap();
    add_obj(
        &mut scene,
        "teapot_spout",
        spout,
        Transform::IDENTITY,
        celadon_id,
        budgets,
    );

    let handle_curve = Curve3D::CatmullRom {
        points: vec![
            teapot_pos + Vec3::new(-0.082, 0.142, 0.0),
            teapot_pos + Vec3::new(-0.155, 0.150, 0.0),
            teapot_pos + Vec3::new(-0.165, 0.090, 0.0),
            teapot_pos + Vec3::new(-0.092, 0.052, 0.0),
        ],
        closed: false,
        tension: 0.35,
    };
    let handle = tube_along_curve(&handle_curve, 0.011, 12, 0.005, true, budgets).unwrap();
    add_obj(
        &mut scene,
        "teapot_handle",
        handle,
        Transform::IDENTITY,
        gold_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "13_heldout_ceramic_tea_set".into(),
        title: "Held-Out: Glazed Celadon Ceramic Tea Set".into(),
        target_tri_min: 4_000,
        target_tri_max: 20_000,
        hero_eye: Vec3::new(0.45, 0.34, 0.62),
        hero_target: Vec3::new(0.0, 0.09, 0.0),
        hero_fov_deg: 36.0,
        closeup_eye: Vec3::new(0.18, 0.22, 0.34),
        closeup_target: Vec3::new(-0.06, 0.11, 0.0),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "compile_semantic_asset(GroundContact + 4x AttachSocket spatial constraints)".into(),
            "Lathe(celadon teapot, lid, dual teacups) + tube_along_curve(S-spout, gold handle)".into(),
        ],
        workarounds_and_notes: vec![
            "Demonstrates zero-manual-placement constraint solving: floating parts snap cleanly to walnut tray & lid socket.".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 14. Held-Out Retro Rangefinder Camera
// -------------------------------------------------------------------------------------------------
pub fn build_asset_14_heldout_retro_camera(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("14_heldout_retro_camera");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_backdrop_disk(&mut scene, 0.0, 2.2, "#191C22", 0.55, budgets);

    let mut chrome = build_preset_material(MaterialPresetKind::PolishedSteel);
    chrome.base_color = LinearColor::from_hex("#D6DCE4").unwrap();
    chrome.roughness = 0.20;
    let chrome_id = scene.materials.insert_definition(chrome);

    let mut leatherette = build_preset_material(MaterialPresetKind::Leather);
    attach_procedural_maps(
        &mut scene,
        &mut leatherette,
        ProceduralTextureKind::Voronoi,
        28.0,
        1401,
        0.35,
        LinearColor::from_hex("#14161A").unwrap(),
        LinearColor::from_hex("#23272F").unwrap(),
        256,
        budgets,
    );
    let leather_id = scene.materials.insert_definition(leatherette);

    let mut barrel = build_preset_material(MaterialPresetKind::BrushedSteel);
    barrel.base_color = LinearColor::from_hex("#22262E").unwrap();
    barrel.roughness = 0.32;
    let barrel_id = scene.materials.insert_definition(barrel);

    let mut lens_glass = build_preset_material(MaterialPresetKind::Glass);
    lens_glass.base_color = LinearColor::from_hex("#22487A").unwrap();
    lens_glass.metallic = 0.35;
    lens_glass.roughness = 0.04;
    lens_glass.extensions.clearcoat = 1.0;
    let glass_id = scene.materials.insert_definition(lens_glass);

    let mut red_dot = MaterialDefinition::new("camera_red_badge");
    red_dot.base_color = LinearColor::from_hex("#C9242B").unwrap();
    red_dot.roughness = 0.16;
    let red_id = scene.materials.insert_definition(red_dot);

    // Lower leatherette body + top/bottom brushed chrome deck plates
    let body = generate_bevelled_panel(0.32, 0.145, 0.11, 0.08, budgets).unwrap();
    add_obj(
        &mut scene,
        "camera_body_leather",
        body,
        Transform::from_translation(Vec3::new(0.0, 0.092, 0.0)),
        leather_id,
        budgets,
    );

    let top_plate = generate_bevelled_panel(0.324, 0.042, 0.114, 0.12, budgets).unwrap();
    add_obj(
        &mut scene,
        "camera_top_plate",
        top_plate,
        Transform::from_translation(Vec3::new(0.0, 0.178, 0.0)),
        chrome_id,
        budgets,
    );

    let bot_plate = generate_bevelled_panel(0.324, 0.018, 0.114, 0.14, budgets).unwrap();
    add_obj(
        &mut scene,
        "camera_base_plate",
        bot_plate,
        Transform::from_translation(Vec3::new(0.0, 0.009, 0.0)),
        chrome_id,
        budgets,
    );

    // Stepped optical lens barrel + knurled focus ring + concave coated glass element
    let lens_barrel = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: vec![
                [0.068, 0.0],
                [0.068, 0.018],
                [0.060, 0.022],
                [0.060, 0.062],
                [0.064, 0.068],
                [0.064, 0.095],
                [0.056, 0.105],
                [0.046, 0.105],
                [0.044, 0.088],
            ],
            segments: 44,
            closed: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "lens_barrel",
        lens_barrel,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.095, 0.052),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        barrel_id,
        budgets,
    );

    let front_element = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.046,
            segments: 28,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "lens_front_glass",
        front_element,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.095, 0.132),
            Vec3::ZERO,
            Vec3::new(1.0, 1.0, 0.35),
        ),
        glass_id,
        budgets,
    );

    // Top dials (shutter speed, ISO, rewind crank) + viewfinder window + red brand badge
    for (name, pos, r, h) in [
        (
            "shutter_dial",
            Vec3::new(-0.085, 0.212, 0.005),
            0.024,
            0.026,
        ),
        ("rewind_knob", Vec3::new(0.112, 0.210, 0.005), 0.022, 0.022),
        ("shutter_btn", Vec3::new(-0.125, 0.210, 0.015), 0.011, 0.022),
    ] {
        let d = generate_primitive(
            &PrimitiveSpec::Cylinder {
                radius: r,
                height: h,
                segments: 24,
                capped: true,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            name,
            d,
            Transform::from_translation(pos),
            chrome_id,
            budgets,
        );
    }

    let vf = generate_bevelled_panel(0.048, 0.028, 0.012, 0.12, budgets).unwrap();
    add_obj(
        &mut scene,
        "viewfinder_window",
        vf,
        Transform::from_translation(Vec3::new(0.085, 0.178, 0.056)),
        glass_id,
        budgets,
    );

    let badge = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.011,
            height: 0.006,
            segments: 20,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "brand_badge",
        badge,
        Transform::from_euler_deg(
            Vec3::new(-0.092, 0.135, 0.057),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        red_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "14_heldout_retro_camera".into(),
        title: "Held-Out: Retro Rangefinder Camera".into(),
        target_tri_min: 4_000,
        target_tri_max: 20_000,
        hero_eye: Vec3::new(0.32, 0.24, 0.48),
        hero_target: Vec3::new(0.0, 0.10, 0.04),
        hero_fov_deg: 36.0,
        closeup_eye: Vec3::new(0.14, 0.14, 0.32),
        closeup_target: Vec3::new(0.0, 0.10, 0.08),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_bevelled_panel(leather body + brushed chrome top/base plates)".into(),
            "Lathe(stepped 44-seg optical lens barrel) + coated front glass + dials".into(),
        ],
        workarounds_and_notes: vec![
            "Demonstrates crisp hard-surface industrial product design with scale-proportional bevels.".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 15. Held-Out 3-Story Japanese Wooden Pagoda Shrine (Architecture Grammar!)
// -------------------------------------------------------------------------------------------------
pub fn build_asset_15_heldout_pagoda_shrine(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("15_heldout_pagoda_shrine");
    scene.apply_lighting_preset(LightingPreset::OutdoorDaylight);
    add_backdrop_disk(&mut scene, 0.0, 9.0, "#333A30", 0.85, budgets);

    let mut stone = build_preset_material(MaterialPresetKind::Stone);
    attach_procedural_maps(
        &mut scene,
        &mut stone,
        ProceduralTextureKind::FractalNoise,
        8.0,
        1501,
        0.45,
        LinearColor::from_hex("#5B5E64").unwrap(),
        LinearColor::from_hex("#81858C").unwrap(),
        256,
        budgets,
    );
    let stone_id = scene.materials.insert_definition(stone);

    let mut vermilion = build_preset_material(MaterialPresetKind::Wood);
    vermilion.base_color = LinearColor::from_hex("#9E2A22").unwrap();
    vermilion.roughness = 0.40;
    let vermilion_id = scene.materials.insert_definition(vermilion);

    let mut plaster = MaterialDefinition::new("shikkui_plaster");
    plaster.base_color = LinearColor::from_hex("#E6DFD1").unwrap();
    plaster.roughness = 0.78;
    let plaster_id = scene.materials.insert_definition(plaster);

    let mut roof = build_preset_material(MaterialPresetKind::Ceramic);
    attach_procedural_maps(
        &mut scene,
        &mut roof,
        ProceduralTextureKind::Tile,
        14.0,
        1502,
        0.35,
        LinearColor::from_hex("#27303B").unwrap(),
        LinearColor::from_hex("#3B4858").unwrap(),
        512,
        budgets,
    );
    roof.roughness = 0.44;
    roof.double_sided = true;
    let roof_id = scene.materials.insert_definition(roof);

    let mut shoji = MaterialDefinition::new("warm_shoji");
    shoji.base_color = LinearColor::from_hex("#FFE5B0").unwrap();
    shoji.emissive = LinearColor::from_hex("#FFB85C").unwrap();
    shoji.emissive_strength = 2.2;
    let shoji_id = scene.materials.insert_definition(shoji);

    let mut gold = build_preset_material(MaterialPresetKind::Gold);
    gold.roughness = 0.24;
    let gold_id = scene.materials.insert_definition(gold);

    let parts = generate_architectural_structure(
        &ArchStructureSpec {
            name: "pagoda_shrine".into(),
            width: 3.4,
            depth: 3.4,
            stories: 3,
            story_height: 1.55,
            plinth_height: 0.44,
            eave_overhang: 0.72,
            roof_style: RoofStyle::PagodaCurved,
            bay_columns: 4,
        },
        budgets,
    )
    .unwrap();
    for p in parts {
        let mid = match p.region.as_str() {
            "foundation" | "stairs" => stone_id,
            "walls" => plaster_id,
            "structure" => vermilion_id,
            "windows" => shoji_id,
            "finial" => gold_id,
            _ => roof_id,
        };
        add_obj(&mut scene, &p.name, p.mesh, p.transform, mid, budgets);
    }

    let desc = StressAssetDescriptor {
        id: "15_heldout_pagoda_shrine".into(),
        title: "Held-Out: 3-Story Pagoda Shrine".into(),
        target_tri_min: 4_000,
        target_tri_max: 25_000,
        hero_eye: Vec3::new(5.8, 4.2, 8.2),
        hero_target: Vec3::new(0.0, 3.0, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(2.4, 2.2, 4.2),
        closeup_target: Vec3::new(0.0, 1.8, 0.0),
        closeup_fov_deg: 38.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_architectural_structure(stories=3, RoofStyle::PagodaCurved, eave_overhang=0.72)".into(),
        ],
        workarounds_and_notes: vec![
            "Built 100% by Bleshy's reusable architectural grammar (zero custom vertex hacks).".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 16. Held-Out Potted Bonsai Pine (Botanical Grammar + Instancing!)
// -------------------------------------------------------------------------------------------------
pub fn build_asset_16_heldout_bonsai_pine(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("16_heldout_bonsai_pine");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_backdrop_disk(&mut scene, 0.0, 2.4, "#23262E", 0.65, budgets);

    let mut pot_mat = build_preset_material(MaterialPresetKind::Ceramic);
    pot_mat.base_color = LinearColor::from_hex("#233A54").unwrap();
    pot_mat.roughness = 0.22;
    pot_mat.extensions.clearcoat = 0.85;
    let pot_id = scene.materials.insert_definition(pot_mat);

    let mut bark = build_preset_material(MaterialPresetKind::Wood);
    attach_procedural_maps(
        &mut scene,
        &mut bark,
        ProceduralTextureKind::WoodGrain,
        12.0,
        1601,
        0.48,
        LinearColor::from_hex("#3B2A20").unwrap(),
        LinearColor::from_hex("#614736").unwrap(),
        256,
        budgets,
    );
    bark.roughness = 0.78;
    let bark_id = scene.materials.insert_definition(bark);

    let mut foliage = MaterialDefinition::new("pine_needles");
    foliage.base_color = LinearColor::WHITE; // driven by dark-to-lit vertex gradient
    foliage.roughness = 0.68;
    let foliage_id = scene.materials.insert_definition(foliage);

    let mut moss = MaterialDefinition::new("bonsai_moss");
    moss.base_color = LinearColor::from_hex("#3D5E31").unwrap();
    moss.roughness = 0.86;
    let moss_id = scene.materials.insert_definition(moss);

    // Glazed rectangular bonsai tray with bevelled lip & feet grounded at y = 0
    let pot = generate_bevelled_panel(0.58, 0.14, 0.42, 0.14, budgets).unwrap();
    add_obj(
        &mut scene,
        "bonsai_pot",
        pot,
        Transform::from_translation(Vec3::new(0.0, 0.085, 0.0)),
        pot_id,
        budgets,
    );
    for (sx, sz) in [
        (-0.22_f32, -0.14_f32),
        (0.22, -0.14),
        (-0.22, 0.14),
        (0.22, 0.14),
    ] {
        let foot = generate_bevelled_panel(0.08, 0.03, 0.08, 0.15, budgets).unwrap();
        add_obj(
            &mut scene,
            "pot_foot",
            foot,
            Transform::from_translation(Vec3::new(sx, 0.015, sz)),
            pot_id,
            budgets,
        );
    }

    let mound = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.22,
            segments: 24,
            rings: 12,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "moss_mound",
        mound,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.14, 0.0),
            Vec3::ZERO,
            Vec3::new(1.15, 0.22, 0.82),
        ),
        moss_id,
        budgets,
    );

    // Botanical tree grammar: flared curving trunk + golden-angle branching + instanced foliage pads
    let tree = generate_botanical_tree(
        &BotanicalTreeSpec {
            name: "bonsai_pine".into(),
            trunk_height: 0.68,
            base_radius: 0.060,
            branch_depth: 3,
            spread_angle_deg: 46.0,
            lean: Vec3::new(0.16, 0.0, 0.04),
            seed: 16,
        },
        budgets,
    )
    .unwrap();
    let tree_tf = Transform::from_translation(Vec3::new(-0.04, 0.15, 0.0));
    add_obj(
        &mut scene,
        "bonsai_trunk_branches",
        tree.trunk_and_branches,
        tree_tf,
        bark_id,
        budgets,
    );
    let pad_oid = add_obj(
        &mut scene,
        "bonsai_foliage_pads",
        tree.canopy_pad_mesh,
        tree_tf,
        foliage_id,
        budgets,
    );
    scene.objects.get_mut(&pad_oid).unwrap().instances = tree.canopy_pad_instances;

    let desc = StressAssetDescriptor {
        id: "16_heldout_bonsai_pine".into(),
        title: "Held-Out: Potted Bonsai Pine".into(),
        target_tri_min: 3_000,
        target_tri_max: 20_000,
        hero_eye: Vec3::new(1.55, 1.05, 2.25),
        hero_target: Vec3::new(0.08, 0.58, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.55, 0.68, 0.98),
        closeup_target: Vec3::new(0.06, 0.52, 0.0),
        closeup_fov_deg: 36.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_botanical_tree(golden-angle phyllotaxis branching + instanced foliage pads)"
                .into(),
            "generate_bevelled_panel(glazed ceramic bonsai pot + 4 grounded feet)".into(),
        ],
        workarounds_and_notes: vec![
            "Demonstrates recursive botanical branching with hardware instanced canopy clusters."
                .into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 17. Held-Out Iridescent Rhinoceros Beetle (SDF Carapace + Articulated Limbs)
// -------------------------------------------------------------------------------------------------
pub fn build_asset_17_heldout_armored_beetle(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("17_heldout_armored_beetle");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_backdrop_disk(&mut scene, 0.0, 2.2, "#1F222A", 0.60, budgets);

    let mut chitin = MaterialDefinition::new("iridescent_chitin");
    chitin.base_color = LinearColor::from_hex("#1B4C4A").unwrap();
    chitin.metallic = 0.65;
    chitin.roughness = 0.18;
    chitin.extensions.clearcoat = 1.0;
    chitin.extensions.clearcoat_roughness = 0.06;
    let chitin_id = scene.materials.insert_definition(chitin);

    let mut horn_mat = MaterialDefinition::new("beetle_horn");
    horn_mat.base_color = LinearColor::from_hex("#14191F").unwrap();
    horn_mat.metallic = 0.35;
    horn_mat.roughness = 0.24;
    let horn_id = scene.materials.insert_definition(horn_mat);

    let mut eye_mat = MaterialDefinition::new("beetle_eye");
    eye_mat.base_color = LinearColor::from_hex("#E08A22").unwrap();
    eye_mat.roughness = 0.08;
    let eye_id = scene.materials.insert_definition(eye_mat);

    let su = |a: SdfNode, b: SdfNode, k: f32| SdfNode::SmoothUnion {
        a: Box::new(a),
        b: Box::new(b),
        k,
    };
    let cap = |a: Vec3, b: Vec3, r: f32| SdfNode::Capsule { a, b, radius: r };
    let sph = |p: Vec3, r: f32| SdfNode::Transform {
        transform: Transform::from_translation(p),
        child: Box::new(SdfNode::Sphere { radius: r }),
    };

    // Unified armored elytra abdomen + pronotum thorax + head capsule
    let mut sdf = su(
        cap(
            Vec3::new(0.0, 0.22, -0.32),
            Vec3::new(0.0, 0.24, 0.06),
            0.18,
        ),
        sph(Vec3::new(0.0, 0.23, 0.24), 0.145),
        0.09,
    );
    sdf = su(sdf, sph(Vec3::new(0.0, 0.19, 0.40), 0.085), 0.06);
    let mut body = extract_sdf_mesh(
        &sdf,
        &SdfExtractOptions {
            bounds: Aabb::new(Vec3::new(-0.30, 0.02, -0.58), Vec3::new(0.30, 0.48, 0.56)),
            resolution: [44, 34, 62],
            iso_level: 0.0,
            method: SdfExtractMethod::DualContouring,
        },
        budgets,
        &CancellationToken::new(),
    )
    .unwrap();
    smooth_taubin(&mut body, 3, 0.4, -0.42, true);
    bleshy_geometry::sculpt::recompute_normals(&mut body);
    add_obj(
        &mut scene,
        "beetle_carapace",
        body,
        Transform::IDENTITY,
        chitin_id,
        budgets,
    );

    // Sweeping dorsal cephalic horn + pronotum horn + 6 articulated segmented legs grounded at y=0
    let main_horn = tube_along_curve(
        &Curve3D::CatmullRom {
            points: vec![
                Vec3::new(0.0, 0.19, 0.46),
                Vec3::new(0.0, 0.24, 0.62),
                Vec3::new(0.0, 0.36, 0.72),
                Vec3::new(0.0, 0.46, 0.68),
            ],
            closed: false,
            tension: 0.35,
        },
        0.022,
        12,
        0.008,
        true,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "cephalic_horn",
        main_horn,
        Transform::IDENTITY,
        horn_id,
        budgets,
    );

    let mut legs = Vec::new();
    for sx in [-1.0_f32, 1.0] {
        for (z_root, z_foot, spread) in [
            (0.24_f32, 0.36_f32, 0.28_f32),
            (0.04, 0.02, 0.34),
            (-0.18, -0.34, 0.32),
        ] {
            let lcurve = Curve3D::CatmullRom {
                points: vec![
                    Vec3::new(sx * 0.12, 0.14, z_root),
                    Vec3::new(sx * (spread * 0.78), 0.19, (z_root + z_foot) * 0.5),
                    Vec3::new(sx * spread, 0.08, z_foot),
                    Vec3::new(sx * (spread + 0.04), 0.012, z_foot + 0.03),
                ],
                closed: false,
                tension: 0.3,
            };
            legs.push(tube_along_curve(&lcurve, 0.015, 8, 0.008, true, budgets).unwrap());
        }
        let eye = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: 0.022,
                segments: 12,
                rings: 8,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sx < 0.0 { "eye_l" } else { "eye_r" },
            eye,
            Transform::from_translation(Vec3::new(sx * 0.072, 0.21, 0.42)),
            eye_id,
            budgets,
        );
    }
    let lrefs: Vec<&EditableMesh> = legs.iter().collect();
    add_obj(
        &mut scene,
        "articulated_legs",
        join_meshes(&lrefs),
        Transform::IDENTITY,
        horn_id,
        budgets,
    );

    // Dorsal elytra wing-case seam + pronotum crest horn for crisp rhinoceros beetle anatomy
    let wing_seam = tube_along_curve(
        &Curve3D::CatmullRom {
            points: vec![
                Vec3::new(0.0, 0.40, 0.04),
                Vec3::new(0.0, 0.415, -0.14),
                Vec3::new(0.0, 0.37, -0.34),
                Vec3::new(0.0, 0.25, -0.49),
            ],
            closed: false,
            tension: 0.3,
        },
        0.008,
        8,
        0.006,
        true,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "elytra_seam",
        wing_seam,
        Transform::IDENTITY,
        horn_id,
        budgets,
    );

    let pronotum_horn = tube_along_curve(
        &Curve3D::CatmullRom {
            points: vec![
                Vec3::new(0.0, 0.36, 0.24),
                Vec3::new(0.0, 0.42, 0.34),
                Vec3::new(0.0, 0.41, 0.44),
            ],
            closed: false,
            tension: 0.3,
        },
        0.018,
        10,
        0.006,
        true,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "pronotum_horn",
        pronotum_horn,
        Transform::IDENTITY,
        horn_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "17_heldout_armored_beetle".into(),
        title: "Held-Out: Iridescent Armored Rhinoceros Beetle".into(),
        target_tri_min: 4_000,
        target_tri_max: 25_000,
        hero_eye: Vec3::new(1.05, 0.68, 1.38),
        hero_target: Vec3::new(0.0, 0.24, 0.14),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.30, 0.34, 0.78),
        closeup_target: Vec3::new(0.0, 0.24, 0.42),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "extract_sdf_mesh(DualContouring smooth-union elytra/thorax/head) + smooth_taubin"
                .into(),
            "tube_along_curve(sweeping cephalic horn + 6 grounded articulated legs)".into(),
        ],
        workarounds_and_notes: vec![
            "Tests non-humanoid organic SDF + curve assembly on an unfamiliar arthropod creature."
                .into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 18. Held-Out Quad-Rotor Reconnaissance Mecha Drone
// -------------------------------------------------------------------------------------------------
pub fn build_asset_18_heldout_mecha_drone(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("18_heldout_mecha_drone");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_backdrop_disk(&mut scene, 0.0, 2.8, "#1A1E26", 0.55, budgets);

    let mut shell = build_preset_material(MaterialPresetKind::PaintedMetal);
    shell.base_color = LinearColor::from_hex("#D97A2B").unwrap();
    shell.roughness = 0.26;
    shell.extensions.clearcoat = 0.70;
    let shell_id = scene.materials.insert_definition(shell);

    let mut carbon = build_preset_material(MaterialPresetKind::BrushedSteel);
    carbon.base_color = LinearColor::from_hex("#22262E").unwrap();
    carbon.roughness = 0.36;
    let carbon_id = scene.materials.insert_definition(carbon);

    let mut lens = MaterialDefinition::new("drone_optic");
    lens.base_color = LinearColor::from_hex("#12243A").unwrap();
    lens.metallic = 0.75;
    lens.roughness = 0.05;
    let lens_id = scene.materials.insert_definition(lens);

    let mut led = MaterialDefinition::new("drone_led");
    led.base_color = LinearColor::from_hex("#00EEFF").unwrap();
    led.emissive = LinearColor::from_hex("#00D8FF").unwrap();
    led.emissive_strength = 4.5;
    let led_id = scene.materials.insert_definition(led);

    // Central bevelled fuselage + dark lower avionics bay + optical camera gimbal + landing skids
    let fuselage = generate_bevelled_panel(0.38, 0.14, 0.52, 0.14, budgets).unwrap();
    add_obj(
        &mut scene,
        "drone_fuselage",
        fuselage,
        Transform::from_translation(Vec3::new(0.0, 0.36, 0.0)),
        shell_id,
        budgets,
    );

    let belly = generate_bevelled_panel(0.30, 0.08, 0.42, 0.12, budgets).unwrap();
    add_obj(
        &mut scene,
        "avionics_belly",
        belly,
        Transform::from_translation(Vec3::new(0.0, 0.26, 0.0)),
        carbon_id,
        budgets,
    );

    let gimbal = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.078,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "camera_gimbal",
        gimbal,
        Transform::from_translation(Vec3::new(0.0, 0.24, 0.24)),
        carbon_id,
        budgets,
    );

    let optic = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.044,
            height: 0.032,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "gimbal_lens",
        optic,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.24, 0.305),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        lens_id,
        budgets,
    );

    // 4 radial rotor booms + instanced ducted shrouds, hubs & LED rings
    let shroud = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.165,
            minor_radius: 0.020,
            major_segments: 32,
            minor_segments: 12,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let rotor_hub = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.032,
            height: 0.048,
            segments: 16,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let rotor_blade = generate_bevelled_panel(0.28, 0.008, 0.028, 0.18, budgets).unwrap();

    let mut shroud_insts = Vec::new();
    let mut hub_insts = Vec::new();
    let mut blade_insts = Vec::new();

    for (sx, sz) in [(-1.0_f32, 1.0_f32), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        let tip = Vec3::new(sx * 0.44, 0.39, sz * 0.42);
        let arm = tube_along_curve(
            &Curve3D::CatmullRom {
                points: vec![Vec3::new(sx * 0.14, 0.35, sz * 0.16), tip],
                closed: false,
                tension: 0.2,
            },
            0.022,
            10,
            0.01,
            true,
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            "rotor_boom",
            arm,
            Transform::IDENTITY,
            carbon_id,
            budgets,
        );

        shroud_insts.push(Transform::from_translation(tip));
        hub_insts.push(Transform::from_translation(tip));
        blade_insts.push(Transform::from_euler_deg(
            tip + Vec3::new(0.0, 0.012, 0.0),
            Vec3::new(0.0, 35.0, 0.0),
            Vec3::ONE,
        ));
        blade_insts.push(Transform::from_euler_deg(
            tip + Vec3::new(0.0, 0.012, 0.0),
            Vec3::new(0.0, 125.0, 0.0),
            Vec3::ONE,
        ));
    }

    let sh_oid = add_obj(
        &mut scene,
        "ducted_shrouds",
        shroud,
        Transform::IDENTITY,
        shell_id,
        budgets,
    );
    scene.objects.get_mut(&sh_oid).unwrap().instances = shroud_insts;
    let hb_oid = add_obj(
        &mut scene,
        "rotor_hubs",
        rotor_hub,
        Transform::IDENTITY,
        carbon_id,
        budgets,
    );
    scene.objects.get_mut(&hb_oid).unwrap().instances = hub_insts;
    let bl_oid = add_obj(
        &mut scene,
        "rotor_blades",
        rotor_blade,
        Transform::IDENTITY,
        carbon_id,
        budgets,
    );
    scene.objects.get_mut(&bl_oid).unwrap().instances = blade_insts;

    // Grounded landing skids (y = 0) + status LED strip
    for sx in [-0.18_f32, 0.18] {
        let skid = tube_along_curve(
            &Curve3D::CatmullRom {
                points: vec![
                    Vec3::new(sx, 0.24, -0.16),
                    Vec3::new(sx, 0.016, -0.22),
                    Vec3::new(sx, 0.016, 0.22),
                    Vec3::new(sx, 0.24, 0.16),
                ],
                closed: false,
                tension: 0.15,
            },
            0.014,
            10,
            0.008,
            true,
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sx < 0.0 { "skid_l" } else { "skid_r" },
            skid,
            Transform::IDENTITY,
            carbon_id,
            budgets,
        );
    }
    let led_strip = generate_bevelled_panel(0.24, 0.016, 0.016, 0.15, budgets).unwrap();
    add_obj(
        &mut scene,
        "status_led_bar",
        led_strip,
        Transform::from_translation(Vec3::new(0.0, 0.37, 0.264)),
        led_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "18_heldout_mecha_drone".into(),
        title: "Held-Out: Quad-Rotor Mecha Drone".into(),
        target_tri_min: 4_000,
        target_tri_max: 25_000,
        hero_eye: Vec3::new(0.95, 0.72, 1.25),
        hero_target: Vec3::new(0.0, 0.28, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.28, 0.32, 0.65),
        closeup_target: Vec3::new(0.0, 0.27, 0.18),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_bevelled_panel(safety-orange fuselage + avionics bay) + optical gimbal".into(),
            "4x instanced ducted shrouds, motor hubs, 8x blades + grounded carbon landing skids".into(),
        ],
        workarounds_and_notes: vec![
            "Tests hard-surface mechanical instancing and scale-proportional bevels on an unfamiliar robotic drone.".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 19. Held-Out Alpine Cottage on Terraced Rocky Outcrop (Terrain + Arch + Tree Grammars!)
// -------------------------------------------------------------------------------------------------
pub fn build_asset_19_heldout_alpine_cottage_rock(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("19_heldout_alpine_cottage_rock");
    scene.apply_lighting_preset(LightingPreset::OutdoorDaylight);

    let mut terrain_mat = MaterialDefinition::new("alpine_terrain");
    terrain_mat.base_color = LinearColor::WHITE; // driven by soil/moss/rock slope colors
    terrain_mat.roughness = 0.86;
    let terrain_id = scene.materials.insert_definition(terrain_mat);

    let mut stone = build_preset_material(MaterialPresetKind::Stone);
    stone.roughness = 0.82;
    let stone_id = scene.materials.insert_definition(stone);

    let mut timber = build_preset_material(MaterialPresetKind::Wood);
    timber.base_color = LinearColor::from_hex("#5A3E2B").unwrap();
    timber.roughness = 0.68;
    let timber_id = scene.materials.insert_definition(timber);

    let mut roof = MaterialDefinition::new("alpine_slate");
    roof.base_color = LinearColor::from_hex("#35414F").unwrap();
    roof.roughness = 0.56;
    let roof_id = scene.materials.insert_definition(roof);

    let mut warm_win = MaterialDefinition::new("cabin_window");
    warm_win.base_color = LinearColor::from_hex("#FFE29E").unwrap();
    warm_win.emissive = LinearColor::from_hex("#FFA83E").unwrap();
    warm_win.emissive_strength = 2.6;
    let win_id = scene.materials.insert_definition(warm_win);

    let mut foliage = MaterialDefinition::new("alpine_pine");
    foliage.base_color = LinearColor::WHITE;
    foliage.roughness = 0.70;
    let foliage_id = scene.materials.insert_definition(foliage);

    // Erosion-inspired thermal-talus terrain patch
    let terrain = generate_terrain_patch(
        &TerrainPatchSpec {
            width: 10.0,
            depth: 10.0,
            max_height: 1.5,
            grid_res: 40,
            talus_iterations: 10,
            seed: 19,
        },
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "alpine_terrain",
        terrain,
        Transform::IDENTITY,
        terrain_id,
        budgets,
    );

    // Alpine timber cottage seated atop central plateau via architecture grammar
    let cabin_tf = Transform::from_translation(Vec3::new(-0.4, 0.72, -0.3));
    for p in generate_architectural_structure(
        &ArchStructureSpec {
            name: "alpine_cabin".into(),
            width: 2.6,
            depth: 2.2,
            stories: 1,
            story_height: 1.65,
            plinth_height: 0.45,
            eave_overhang: 0.42,
            roof_style: RoofStyle::Gable,
            bay_columns: 3,
        },
        budgets,
    )
    .unwrap()
    {
        let mid = match p.region.as_str() {
            "foundation" | "stairs" => stone_id,
            "windows" => win_id,
            "roof" => roof_id,
            _ => timber_id,
        };
        add_obj(
            &mut scene,
            &p.name,
            p.mesh,
            Transform {
                translation: cabin_tf.translation + p.transform.translation,
                rotation: p.transform.rotation,
                scale: p.transform.scale,
            },
            mid,
            budgets,
        );
    }

    // Instanced alpine pines flanking the cottage via botanical tree grammar
    let pine = generate_botanical_tree(
        &BotanicalTreeSpec {
            name: "alpine_pine".into(),
            trunk_height: 1.8,
            base_radius: 0.11,
            branch_depth: 2,
            spread_angle_deg: 48.0,
            lean: Vec3::new(0.08, 0.0, -0.05),
            seed: 190,
        },
        budgets,
    )
    .unwrap();
    let tree_spots = [
        Transform::from_translation(Vec3::new(2.2, 0.42, -1.2)),
        Transform::from_euler_deg(
            Vec3::new(-2.8, 0.35, 1.4),
            Vec3::new(0.0, 95.0, 0.0),
            Vec3::splat(0.85),
        ),
        Transform::from_euler_deg(
            Vec3::new(1.9, 0.38, 1.9),
            Vec3::new(0.0, 210.0, 0.0),
            Vec3::splat(1.12),
        ),
    ];
    let tr_oid = add_obj(
        &mut scene,
        "alpine_pine_trunks",
        pine.trunk_and_branches,
        Transform::IDENTITY,
        timber_id,
        budgets,
    );
    scene.objects.get_mut(&tr_oid).unwrap().instances = tree_spots.to_vec();
    let mut all_pads = Vec::new();
    for ts in &tree_spots {
        for pad in &pine.canopy_pad_instances {
            all_pads.push(Transform {
                translation: ts.translation + ts.rotation * (pad.translation * ts.scale),
                rotation: ts.rotation * pad.rotation,
                scale: pad.scale * ts.scale,
            });
        }
    }
    let fp_oid = add_obj(
        &mut scene,
        "alpine_pine_canopies",
        pine.canopy_pad_mesh,
        Transform::IDENTITY,
        foliage_id,
        budgets,
    );
    scene.objects.get_mut(&fp_oid).unwrap().instances = all_pads;

    let desc = StressAssetDescriptor {
        id: "19_heldout_alpine_cottage_rock".into(),
        title: "Held-Out: Alpine Cottage on Terraced Outcrop".into(),
        target_tri_min: 6_000,
        target_tri_max: 30_000,
        hero_eye: Vec3::new(6.8, 4.4, 7.6),
        hero_target: Vec3::new(0.0, 1.5, 0.0),
        hero_fov_deg: 40.0,
        closeup_eye: Vec3::new(2.6, 2.2, 3.6),
        closeup_target: Vec3::new(-0.3, 1.6, -0.2),
        closeup_fov_deg: 38.0,
        secondary_views: vec![],
        generation_commands: vec![
            "generate_terrain_patch(thermal-talus erosion relaxation) + generate_architectural_structure(Gable)".into(),
            "generate_botanical_tree x3 instanced alpine pines".into(),
        ],
        workarounds_and_notes: vec![
            "Composes all three Milestone IV environment grammars (terrain + architecture + vegetation) together.".into(),
        ],
    };
    (scene, desc)
}

// -------------------------------------------------------------------------------------------------
// 20. Held-Out Art Deco Hotel Lobby Vignette
// -------------------------------------------------------------------------------------------------
pub fn build_asset_20_heldout_art_deco_lobby(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("20_heldout_art_deco_lobby");
    scene.apply_lighting_preset(LightingPreset::DramaticCinematic);
    scene.lights.push(Light {
        name: "chandelier_warm".into(),
        kind: LightKind::Point {
            position: Vec3::new(0.0, 3.2, 0.0),
            range: 9.0,
        },
        color: LinearColor::from_hex("#FFD79A").unwrap(),
        intensity: 8.5,
        casts_shadows: false,
        enabled: true,
    });

    let mut marble = build_preset_material(MaterialPresetKind::Stone);
    attach_procedural_maps(
        &mut scene,
        &mut marble,
        ProceduralTextureKind::Marble,
        5.0,
        2001,
        0.15,
        LinearColor::from_hex("#1B1E24").unwrap(),
        LinearColor::from_hex("#454A54").unwrap(),
        512,
        budgets,
    );
    marble.roughness = 0.16;
    marble.extensions.clearcoat = 0.85;
    let marble_id = scene.materials.insert_definition(marble);

    let mut cream_marble = build_preset_material(MaterialPresetKind::Stone);
    attach_procedural_maps(
        &mut scene,
        &mut cream_marble,
        ProceduralTextureKind::Marble,
        6.0,
        2002,
        0.14,
        LinearColor::from_hex("#D9D1C0").unwrap(),
        LinearColor::from_hex("#EFE9DC").unwrap(),
        512,
        budgets,
    );
    cream_marble.roughness = 0.22;
    let cream_id = scene.materials.insert_definition(cream_marble);

    let mut brass = build_preset_material(MaterialPresetKind::Gold);
    brass.roughness = 0.20;
    let brass_id = scene.materials.insert_definition(brass);

    let mut velvet = build_preset_material(MaterialPresetKind::Cotton);
    velvet.base_color = LinearColor::from_hex("#144D46").unwrap();
    velvet.roughness = 0.82;
    let velvet_id = scene.materials.insert_definition(velvet);

    let mut glow = MaterialDefinition::new("deco_frosted_glass");
    glow.base_color = LinearColor::from_hex("#FFF0CC").unwrap();
    glow.emissive = LinearColor::from_hex("#FFC86E").unwrap();
    glow.emissive_strength = 4.0;
    let glow_id = scene.materials.insert_definition(glow);

    // Polished dark terrazzo marble floor + cream rear wall + gilded portal arch
    let floor = generate_bevelled_panel(7.2, 0.12, 6.2, 0.08, budgets).unwrap();
    add_obj(
        &mut scene,
        "lobby_floor",
        floor,
        Transform::from_translation(Vec3::new(0.0, -0.06, 0.0)),
        marble_id,
        budgets,
    );

    let back_wall = generate_bevelled_panel(7.2, 4.4, 0.24, 0.04, budgets).unwrap();
    add_obj(
        &mut scene,
        "back_wall",
        back_wall,
        Transform::from_translation(Vec3::new(0.0, 2.2, -2.8)),
        cream_id,
        budgets,
    );

    // 4 instanced gilded fluted columns + capitals
    let col = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.24,
            height: 4.1,
            segments: 16,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let cap_ring = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: vec![[0.24, 0.0], [0.34, 0.14], [0.38, 0.26], [0.38, 0.32]],
            segments: 16,
            closed: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let col_spots = [
        Transform::from_translation(Vec3::new(-2.4, 2.05, -2.2)),
        Transform::from_translation(Vec3::new(2.4, 2.05, -2.2)),
        Transform::from_translation(Vec3::new(-2.4, 2.05, 1.2)),
        Transform::from_translation(Vec3::new(2.4, 2.05, 1.2)),
    ];
    let c_oid = add_obj(
        &mut scene,
        "deco_columns",
        col,
        Transform::IDENTITY,
        marble_id,
        budgets,
    );
    scene.objects.get_mut(&c_oid).unwrap().instances = col_spots.to_vec();
    let cap_spots: Vec<Transform> = col_spots
        .iter()
        .map(|t| Transform::from_translation(Vec3::new(t.translation.x, 3.85, t.translation.z)))
        .collect();
    let cap_oid = add_obj(
        &mut scene,
        "deco_capitals",
        cap_ring,
        Transform::IDENTITY,
        brass_id,
        budgets,
    );
    scene.objects.get_mut(&cap_oid).unwrap().instances = cap_spots;

    // Stepped Art Deco sunburst brass arch portal grounded down to lobby floor
    for (i, r) in [(0, 1.35_f32), (1, 1.15), (2, 0.95)] {
        let mut pts = vec![Vec3::new(r, 0.0, -2.62 + i as f32 * 0.03)];
        for k in 0..=16 {
            let a = (k as f32 / 16.0) * PI;
            pts.push(Vec3::new(
                a.cos() * r,
                1.45 + a.sin() * r,
                -2.62 + i as f32 * 0.03,
            ));
        }
        pts.push(Vec3::new(-r, 0.0, -2.62 + i as f32 * 0.03));
        let arch = tube_along_curve(
            &Curve3D::CatmullRom {
                points: pts,
                closed: false,
                tension: 0.10,
            },
            0.055,
            10,
            0.01,
            true,
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            &format!("deco_arch_{i}"),
            arch,
            Transform::IDENTITY,
            brass_id,
            budgets,
        );
    }

    // Tiered geometric Art Deco brass & glowing frosted-glass chandelier
    for (tier, (rad, y, h)) in [
        (0.82_f32, 3.45_f32, 0.36_f32),
        (0.52, 3.10, 0.32),
        (0.26, 2.80, 0.26),
    ]
    .into_iter()
    .enumerate()
    {
        let ring = generate_primitive(
            &PrimitiveSpec::Torus {
                major_radius: rad,
                minor_radius: 0.026,
                major_segments: 32,
                minor_segments: 10,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            &format!("chand_brass_{tier}"),
            ring,
            Transform::from_translation(Vec3::new(0.0, y, -0.4)),
            brass_id,
            budgets,
        );
        let glass_drum = generate_primitive(
            &PrimitiveSpec::Cylinder {
                radius: rad * 0.92,
                height: h,
                segments: 24,
                capped: true,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            &format!("chand_glow_{tier}"),
            glass_drum,
            Transform::from_translation(Vec3::new(0.0, y - h * 0.45, -0.4)),
            glow_id,
            budgets,
        );
    }

    // Emerald velvet circular banquette ottoman centered in lobby
    let seat = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.88,
            height: 0.44,
            segments: 32,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "velvet_banquette",
        seat,
        Transform::from_translation(Vec3::new(0.0, 0.24, -0.4)),
        velvet_id,
        budgets,
    );
    let plinth = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.92,
            height: 0.08,
            segments: 32,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "banquette_brass_base",
        plinth,
        Transform::from_translation(Vec3::new(0.0, 0.04, -0.4)),
        brass_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "20_heldout_art_deco_lobby".into(),
        title: "Held-Out: Art Deco Hotel Lobby Vignette".into(),
        target_tri_min: 4_000,
        target_tri_max: 25_000,
        hero_eye: Vec3::new(0.65, 1.85, 4.45),
        hero_target: Vec3::new(0.0, 1.70, -1.6),
        hero_fov_deg: 46.0,
        closeup_eye: Vec3::new(1.6, 1.45, 1.65),
        closeup_target: Vec3::new(0.0, 1.05, -0.6),
        closeup_fov_deg: 42.0,
        secondary_views: vec![],
        generation_commands: vec![
            "Instanced fluted marble columns + Lathe brass capitals + stepped Art Deco arch".into(),
            "Tiered glowing chandelier + emerald velvet circular banquette + warm point light".into(),
        ],
        workarounds_and_notes: vec![
            "Tests architectural interior composition, reflective marble/brass contrast, and warm emissive staging.".into(),
        ],
    };
    (scene, desc)
}

#[cfg(test)]
mod character_tests {
    use super::*;
    #[test]
    fn character_outfits_have_editable_fasteners_and_trim() {
        let budgets = ResourceBudgets::default();
        for (builder, names) in [
            (
                build_asset_11_heldout_stylised_knight_bust
                    as fn(&ResourceBudgets) -> (Scene, StressAssetDescriptor),
                ["gorget_jewel", "cuirass_inlay"],
            ),
            (
                build_asset_12_heldout_cyberpunk_courier,
                ["crossbody_strap", "utility_buckle"],
            ),
        ] {
            let (scene, _) = builder(&budgets);
            for name in names {
                let id = scene.find_object_by_name(name).expect(name);
                let mesh = &scene.meshes[&scene.objects[&id].mesh.unwrap()].render;
                assert!(bleshy_geometry::validate_mesh(mesh, false).valid);
            }
        }
    }
}
