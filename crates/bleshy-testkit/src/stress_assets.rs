//! Milestone I.5 Artistic Quality Stress-Test Assets 01–05 (Section 3):
//! 01: High-Quality Anime Character Bust (15k–35k tris target)
//! 02: Full-Body Fantasy Adventurer Character (25k–60k tris target)
//! 03: Advanced Sci-Fi Helmet (8k–20k tris target)
//! 04: Detailed Mechanical Robot with Instanced Components (20k–50k tris target)
//! 05: Realistic Sports Car with Continuous Curved Body Panels (30k–70k tris target)
//!
//! Every asset is built exclusively using native Bleshy geometry, modifiers, curves, SDFs,
//! subdivision, procedural textures, and materials—no external assets or generators.

use bleshy_core::{ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    Curve3D, Modifier, PrimitiveSpec, generate_primitive, join_meshes, rotation_minimizing_frames,
    tube_along_curve,
};
use bleshy_material::{
    AlphaMode, ColorRamp, MaterialDefinition, MaterialPresetKind, ShadingModel, ToonParams,
    build_preset_material,
};
use bleshy_math::{LinearColor, Transform, Vec2, Vec3};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use bleshy_scene::{LightingPreset, MeshAsset, Scene};
use bleshy_texture::{
    ProceduralTextureKind, ProceduralTextureSpec, generate_procedural_texture,
    height_to_normal_texture,
};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// Metadata descriptor accompanying each generated stress-test asset for reproducible validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StressAssetDescriptor {
    pub id: String,
    pub title: String,
    pub target_tri_min: usize,
    pub target_tri_max: usize,
    pub hero_eye: Vec3,
    pub hero_target: Vec3,
    pub hero_fov_deg: f32,
    pub closeup_eye: Vec3,
    pub closeup_target: Vec3,
    pub closeup_fov_deg: f32,
    pub secondary_views: Vec<(String, Vec3, Vec3, f32)>,
    pub generation_commands: Vec<String>,
    pub workarounds_and_notes: Vec<String>,
}

/// Shared helper: build a clean closed or open parametric surface mesh `(u_segs x v_segs)`
/// with explicit vertex normals, UVs, and optional vertex color gradients.
pub fn build_parametric_surface<F, C>(
    u_segs: usize,
    v_segs: usize,
    closed_u: bool,
    cap_poles: bool,
    region: &str,
    eval_pos: F,
    eval_color: C,
) -> EditableMesh
where
    F: Fn(f32, f32) -> Vec3,
    C: Fn(f32, f32) -> [f32; 4],
{
    let mut mesh = EditableMesh::empty();
    let cols = if closed_u { u_segs } else { u_segs + 1 };
    for iv in 0..=v_segs {
        let v = iv as f32 / v_segs as f32;
        for iu in 0..cols {
            let u = iu as f32 / u_segs as f32;
            let p = eval_pos(u, v);
            let col = eval_color(u, v);
            mesh.add_vertex(EditVertex::new(p).with_uv(Vec2::new(u, v)).with_color(col));
        }
    }
    let idx = |iu: usize, iv: usize| -> u32 { (iv * cols + (iu % cols)) as u32 };
    for iv in 0..v_segs {
        for iu in 0..u_segs {
            let a = idx(iu, iv);
            let b = idx(iu + 1, iv);
            let c = idx(iu + 1, iv + 1);
            let d = idx(iu, iv + 1);
            // Skip degenerate pole caps if vertices coincide
            let pa = mesh.vertices[a as usize].position;
            let pb = mesh.vertices[b as usize].position;
            let pc = mesh.vertices[c as usize].position;
            let pd = mesh.vertices[d as usize].position;
            if (pa - pb).length_squared() < 1e-10 {
                if (pc - pd).length_squared() > 1e-10 {
                    mesh.add_face(EditFace::new(vec![a, c, d]).with_region(region));
                }
            } else if (pc - pd).length_squared() < 1e-10 {
                mesh.add_face(EditFace::new(vec![a, b, c]).with_region(region));
            } else {
                mesh.add_face(EditFace::new(vec![a, b, c, d]).with_region(region));
            }
        }
    }
    if cap_poles && closed_u {
        // Bottom cap (iv = 0)
        let mut c_bot = Vec3::ZERO;
        for iu in 0..cols {
            c_bot += mesh.vertices[idx(iu, 0) as usize].position;
        }
        let bot_center = mesh.add_vertex(
            EditVertex::new(c_bot / cols as f32)
                .with_uv(Vec2::new(0.5, 0.0))
                .with_color(eval_color(0.5, 0.0)),
        );
        for iu in 0..u_segs {
            let a = idx(iu, 0);
            let b = idx(iu + 1, 0);
            if (mesh.vertices[a as usize].position - mesh.vertices[b as usize].position)
                .length_squared()
                > 1e-10
            {
                mesh.add_face(EditFace::new(vec![bot_center, b, a]).with_region(region));
            }
        }
        // Top cap (iv = v_segs)
        let mut c_top = Vec3::ZERO;
        for iu in 0..cols {
            c_top += mesh.vertices[idx(iu, v_segs) as usize].position;
        }
        let top_center = mesh.add_vertex(
            EditVertex::new(c_top / cols as f32)
                .with_uv(Vec2::new(0.5, 1.0))
                .with_color(eval_color(0.5, 1.0)),
        );
        for iu in 0..u_segs {
            let a = idx(iu, v_segs);
            let b = idx(iu + 1, v_segs);
            if (mesh.vertices[a as usize].position - mesh.vertices[b as usize].position)
                .length_squared()
                > 1e-10
            {
                mesh.add_face(EditFace::new(vec![top_center, a, b]).with_region(region));
            }
        }
    }
    mesh
}

/// Sweep a tapered, cross-sectioned hair lock (diamond/lens cross-section with root-to-tip taper
/// and vertex color gradient) along a Catmull-Rom curve.
pub fn build_tapered_hair_lock(
    control_pts: Vec<Vec3>,
    root_width: f32,
    root_thick: f32,
    samples: usize,
    root_color: LinearColor,
    tip_color: LinearColor,
    region: &str,
) -> EditableMesh {
    let curve = Curve3D::CatmullRom {
        points: control_pts,
        closed: false,
        tension: 0.25,
    };
    let n = samples.max(8);
    let ts: Vec<f32> = (0..n).map(|i| i as f32 / (n - 1) as f32).collect();
    let frames = rotation_minimizing_frames(&curve, &ts);
    let mut mesh = EditableMesh::empty();
    let profile_n = 6usize; // smooth sculpted crescent-lens cross-section

    for (fi, fr) in frames.iter().enumerate() {
        let t = fi as f32 / (frames.len() - 1).max(1) as f32;
        // Fullness bulge near 25%, graceful knife-tip taper toward 1.0
        let width = root_width * (0.65 + 0.55 * (t * PI).sin()) * (1.0 - t.powf(1.8) * 0.94);
        let thick = root_thick * (0.75 + 0.35 * (t * PI).sin()) * (1.0 - t.powf(1.6) * 0.92);
        let c = root_color.lerp(tip_color, t);
        let col = [c.r, c.g, c.b, 1.0];

        for pi in 0..profile_n {
            let ang = (pi as f32 / profile_n as f32) * TAU;
            let lx = ang.cos() * width;
            let ly = ang.sin() * thick + ang.cos().abs() * thick * 0.25;
            let p = fr.position + fr.normal * lx + fr.binormal * ly;
            mesh.add_vertex(
                EditVertex::new(p)
                    .with_uv(Vec2::new(pi as f32 / profile_n as f32, t))
                    .with_color(col),
            );
        }
    }
    for fi in 0..(frames.len() - 1) {
        for pi in 0..profile_n {
            let np = (pi + 1) % profile_n;
            let a = (fi * profile_n + pi) as u32;
            let b = (fi * profile_n + np) as u32;
            let c = ((fi + 1) * profile_n + np) as u32;
            let d = ((fi + 1) * profile_n + pi) as u32;
            mesh.add_face(EditFace::new(vec![a, b, c, d]).with_region(region));
        }
    }
    // Seal pointed tip cleanly
    let tip_pos = frames.last().unwrap().position;
    let tc = tip_color;
    let tip_v = mesh.add_vertex(
        EditVertex::new(tip_pos)
            .with_uv(Vec2::new(0.5, 1.0))
            .with_color([tc.r, tc.g, tc.b, 1.0]),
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
    mesh
}

pub fn attach_procedural_maps(
    scene: &mut Scene,
    mat: &mut MaterialDefinition,
    kind: ProceduralTextureKind,
    scale: f32,
    seed: u64,
    normal_strength: f32,
    color_a: LinearColor,
    color_b: LinearColor,
    res: u32,
    budgets: &ResourceBudgets,
) {
    let spec = ProceduralTextureSpec {
        name: format!("{}_{kind:?}", mat.name),
        kind,
        role: TextureRole::BaseColor,
        width: res,
        height: res,
        seed,
        scale,
        octaves: 5,
        domain_warp: 0.08,
        ramp: Some(ColorRamp::two_stop(color_a, color_b)),
    };
    if let Ok(albedo) = generate_procedural_texture(&spec, budgets) {
        mat.textures.base_color = Some(scene.add_texture(albedo));
        mat.base_color = LinearColor::WHITE;
    }
    if normal_strength > 0.01 {
        let hspec = ProceduralTextureSpec {
            role: TextureRole::Height,
            ramp: None,
            ..spec
        };
        if let Ok(h) = generate_procedural_texture(&hspec, budgets)
            && let Ok(nm) =
                height_to_normal_texture(&h, (normal_strength * 0.45).clamp(0.05, 1.4), budgets)
        {
            mat.textures.normal = Some(scene.add_texture(nm));
            mat.normal_strength = (normal_strength * 0.16).clamp(0.06, 0.42);
        }
    }
}

pub fn add_obj(
    scene: &mut Scene,
    name: &str,
    em: EditableMesh,
    transform: Transform,
    mat_id: bleshy_core::MaterialId,
    budgets: &ResourceBudgets,
) -> bleshy_core::ObjectId {
    let mid = scene.add_mesh(MeshAsset::from_editable(name, em));
    let oid = scene
        .create_object(name, Some(mid), transform, None, budgets)
        .expect("create_object");
    scene.assign_material(oid, 0, mat_id).expect("assign_mat");
    oid
}

pub fn add_backdrop_disk(
    scene: &mut Scene,
    y: f32,
    radius: f32,
    hex: &str,
    roughness: f32,
    budgets: &ResourceBudgets,
) {
    let disk = generate_primitive(
        &PrimitiveSpec::Disk {
            radius,
            segments: 48,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut mat = MaterialDefinition::new("studio_floor_mat");
    mat.base_color = LinearColor::from_hex(hex).unwrap();
    mat.roughness = roughness;
    mat.metallic = 0.04;
    let mid = scene.materials.insert_definition(mat);
    let oid = add_obj(
        scene,
        "studio_floor",
        disk,
        Transform::from_translation(Vec3::new(0.0, y, 0.0)),
        mid,
        budgets,
    );
    scene
        .objects
        .get_mut(&oid)
        .unwrap()
        .metadata
        .insert("role".into(), "backdrop".into());
}

// =================================================================================================
// ASSET 01: High-Quality Anime Character Bust (target 15,000–35,000 tris)
// =================================================================================================
pub fn build_asset_01_anime_bust(budgets: &ResourceBudgets) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("01_anime_bust");
    scene.apply_lighting_preset(LightingPreset::StylisedCharacter);
    scene.environment.sky_zenith = LinearColor::from_hex("#1B2133").unwrap();
    scene.environment.sky_horizon = LinearColor::from_hex("#313A52").unwrap();
    scene.environment.ground_color = LinearColor::from_hex("#151924").unwrap();
    scene.environment.ambient_fill = 0.24;
    add_backdrop_disk(&mut scene, -0.58, 3.5, "#1E2433", 0.72, budgets);

    // Materials tuned specifically for crisp anime cel-shading + subtle warm/cool skin shifts
    let mut skin_mat = build_preset_material(MaterialPresetKind::AnimeSkin);
    skin_mat.base_color = LinearColor::WHITE; // driven by sculpted anatomical vertex color variation
    skin_mat.toon = ToonParams {
        bands: 3,
        shadow_tint: LinearColor::from_hex("#D29CA4").unwrap(),
        rim_color: LinearColor::from_hex("#FFF4EC").unwrap(),
        rim_strength: 0.28,
        rim_power: 3.4,
        specular_threshold: 0.88,
        specular_strength: 0.14,
        outline_width: 0.0022,
        outline_color: LinearColor::from_hex("#4A2F38").unwrap(),
    };
    let skin_id = scene.materials.insert_definition(skin_mat);

    let mut hair_mat = build_preset_material(MaterialPresetKind::AnimeHair);
    hair_mat.base_color = LinearColor::WHITE; // driven by root-to-tip silver-lavender vertex gradient
    hair_mat.toon = ToonParams {
        bands: 4,
        shadow_tint: LinearColor::from_hex("#8D95B5").unwrap(),
        rim_color: LinearColor::from_hex("#EEF4FF").unwrap(),
        rim_strength: 0.55,
        rim_power: 2.8,
        specular_threshold: 0.72,
        specular_strength: 0.65,
        outline_width: 0.0024,
        outline_color: LinearColor::from_hex("#2D3248").unwrap(),
    };
    let hair_id = scene.materials.insert_definition(hair_mat);

    let mut coat_mat = build_preset_material(MaterialPresetKind::StylisedClothing);
    coat_mat.base_color = LinearColor::from_hex("#1F2436").unwrap();
    coat_mat.toon.shadow_tint = LinearColor::from_hex("#0F121D").unwrap();
    coat_mat.toon.outline_width = 0.0028;
    attach_procedural_maps(
        &mut scene,
        &mut coat_mat,
        ProceduralTextureKind::FabricWeave,
        22.0,
        101,
        0.35,
        LinearColor::from_hex("#1B2030").unwrap(),
        LinearColor::from_hex("#2A3147").unwrap(),
        256,
        budgets,
    );
    let coat_id = scene.materials.insert_definition(coat_mat);

    let mut inner_blouse = build_preset_material(MaterialPresetKind::StylisedClothing);
    inner_blouse.base_color = LinearColor::from_hex("#E8ECF5").unwrap();
    inner_blouse.toon.shadow_tint = LinearColor::from_hex("#ADB6CC").unwrap();
    inner_blouse.toon.outline_width = 0.0018;
    let blouse_id = scene.materials.insert_definition(inner_blouse);

    let mut gold_trim = build_preset_material(MaterialPresetKind::Gold);
    gold_trim.roughness = 0.20;
    let gold_id = scene.materials.insert_definition(gold_trim);

    let mut ruby_gem = MaterialDefinition::new("brooch_ruby");
    ruby_gem.base_color = LinearColor::from_hex("#B81D3A").unwrap();
    ruby_gem.roughness = 0.08;
    ruby_gem.extensions.clearcoat = 1.0;
    ruby_gem.emissive = LinearColor::from_hex("#450612").unwrap();
    ruby_gem.emissive_strength = 0.5;
    let ruby_id = scene.materials.insert_definition(ruby_gem);

    let mut sclera_mat = MaterialDefinition::new("eye_sclera");
    sclera_mat.shading_model = ShadingModel::Toon;
    sclera_mat.base_color = LinearColor::from_hex("#F7F6FA").unwrap();
    sclera_mat.toon.shadow_tint = LinearColor::from_hex("#CBD1E2").unwrap();
    sclera_mat.toon.outline_width = 0.0;
    let sclera_id = scene.materials.insert_definition(sclera_mat);

    let mut iris_mat = MaterialDefinition::new("anime_iris");
    iris_mat.shading_model = ShadingModel::Unlit;
    iris_mat.base_color = LinearColor::WHITE;
    let iris_id = scene.materials.insert_definition(iris_mat);

    let mut lash_mat = MaterialDefinition::new("eyelash_dark");
    lash_mat.shading_model = ShadingModel::Toon;
    lash_mat.base_color = LinearColor::from_hex("#231D2B").unwrap();
    lash_mat.toon.outline_width = 0.0;
    let lash_id = scene.materials.insert_definition(lash_mat);

    // 1. Sculpted anatomical anime head (continuous parametric surface with defined jawline,
    // pointed chin, sculpted cheek planes, recessed eye sockets, delicate nose bridge/tip, & lips)
    let skin_base = LinearColor::from_hex("#FCE3D6").unwrap();
    let skin_blush = LinearColor::from_hex("#F6B4B0").unwrap();
    let skin_lip = LinearColor::from_hex("#E9969A").unwrap();
    let skin_shade = LinearColor::from_hex("#ECC4B4").unwrap();

    let head = build_parametric_surface(
        72,
        56,
        true,
        false,
        "anime_head",
        |u, v| {
            // theta = 0 is +Z (front face center), phi goes from -PI/2 (chin/jaw base) to +PI/2 (crown)
            let theta = u * TAU;
            let phi = (v - 0.5) * PI;
            let cp = phi.cos();
            let sp = phi.sin();
            let st = theta.sin(); // X axis (-1 left, +1 right)
            let ct = theta.cos(); // Z axis (+1 front, -1 back)

            // Base cranium ellipsoid
            let mut rx = 0.255;
            let mut ry = 0.305;
            let mut rz = 0.275;

            // Taper lower face into clean anime V-jaw & delicate chin (sp < 0)
            let lower = (-sp).clamp(0.0, 1.0);
            let front = ct.clamp(0.0, 1.0);
            let jaw_taper = 1.0 - lower.powf(1.25) * (0.34 + 0.14 * front);
            rx *= jaw_taper;
            rz *= 1.0 - lower.powf(1.5) * 0.22;

            // Chin point projection at bottom-front
            let chin_mask = ((-sp - 0.52) / 0.35).clamp(0.0, 1.0) * front.powf(3.0);
            rz += chin_mask * 0.024;
            ry += chin_mask * 0.014;

            // Subtle cheekbone fullness
            let cheek_l = (-((theta - 0.56).powi(2) / 0.12 + (phi + 0.14).powi(2) / 0.06)).exp();
            let cheek_r =
                (-((theta - (TAU - 0.56)).powi(2) / 0.12 + (phi + 0.14).powi(2) / 0.06)).exp();
            let cheeks = cheek_l + cheek_r;

            // Gentle concave eye sockets so layered anime eyes sit naturally inside the skull
            let sock_l = (-((theta - 0.42).powi(2) / 0.045 + (phi - 0.02).powi(2) / 0.028)).exp();
            let sock_r =
                (-((theta - (TAU - 0.42)).powi(2) / 0.045 + (phi - 0.02).powi(2) / 0.028)).exp();
            let sockets = sock_l + sock_r;

            // Delicate anime nose bridge & small upturned tip
            let front_ang = if theta > PI { theta - TAU } else { theta };
            let nose_bridge = (-(front_ang.powi(2) / 0.011 + (phi + 0.06).powi(2) / 0.022)).exp();
            let nose_tip = (-(front_ang.powi(2) / 0.008 + (phi + 0.16).powi(2) / 0.007)).exp();

            // Upper & lower lips with subtle philtrum & parting crease
            let upper_lip = (-(front_ang.powi(2) / 0.028 + (phi + 0.31).powi(2) / 0.0028)).exp();
            let mouth_part = (-(front_ang.powi(2) / 0.024 + (phi + 0.345).powi(2) / 0.0014)).exp();
            let lower_lip = (-(front_ang.powi(2) / 0.024 + (phi + 0.38).powi(2) / 0.0032)).exp();

            // Soft brow ridge above eye sockets
            let brow = (-(front_ang.powi(2) / 0.35 + (phi - 0.21).powi(2) / 0.008)).exp();

            let mut x = rx * cp * st;
            let mut y = ry * sp + 0.23;
            let mut z = rz * cp * ct;

            z += cheeks * 0.015 - sockets * 0.044
                + nose_bridge * 0.024
                + nose_tip * 0.030
                + upper_lip * 0.013
                - mouth_part * 0.010
                + lower_lip * 0.012
                + brow * 0.011;
            // Flatten upper-back neck transition slightly
            if sp < -0.55 && ct < -0.15 {
                z += (-sp - 0.55) * 0.04;
            }
            // Subtle jaw edge sculpting
            if lower > 0.15 && lower < 0.72 && st.abs() > 0.35 && ct > -0.2 {
                x *= 0.97;
            }
            y += nose_tip * 0.004;
            Vec3::new(x, y, z)
        },
        |u, v| {
            let theta = u * TAU;
            let phi = (v - 0.5) * PI;
            let front_ang = if theta > PI { theta - TAU } else { theta };
            let blush = ((-(front_ang - 0.50).powi(2) / 0.08 - (phi + 0.15).powi(2) / 0.03).exp()
                + (-(front_ang + 0.50).powi(2) / 0.08 - (phi + 0.15).powi(2) / 0.03).exp())
            .clamp(0.0, 1.0);
            let lip = (-(front_ang.powi(2) / 0.022 + (phi + 0.345).powi(2) / 0.005)).exp();
            let nose_pink =
                (-(front_ang.powi(2) / 0.014 + (phi + 0.16).powi(2) / 0.012)).exp() * 0.35;
            let under_jaw = ((-phi - 0.65) / 0.45).clamp(0.0, 1.0);
            let mut c = skin_base.lerp(skin_blush, (blush * 0.55 + nose_pink).clamp(0.0, 0.7));
            c = c.lerp(skin_lip, lip * 0.72);
            c = c.lerp(skin_shade, under_jaw * 0.45);
            [c.r, c.g, c.b, 1.0]
        },
    );
    add_obj(
        &mut scene,
        "anime_head",
        head,
        Transform::IDENTITY,
        skin_id,
        budgets,
    );

    // 2. Sculpted Ears (left & right parametric curved concha shells)
    for sign in [-1.0_f32, 1.0] {
        let ear = build_parametric_surface(
            20,
            16,
            true,
            false,
            "ear",
            |u, v| {
                let a = u * TAU;
                let p = (v - 0.5) * PI;
                let lx = a.cos() * p.cos() * 0.018;
                let ly = p.sin() * 0.068;
                let lz = a.sin() * p.cos() * 0.036;
                let pinna_curl = (p.cos() * (a.sin() * 0.5 + 0.5)) * 0.012;
                Vec3::new(
                    sign * (0.232 + lx + pinna_curl),
                    0.20 + ly,
                    -0.02 + lz - sign * lx * 0.4,
                )
            },
            |_, _| {
                [
                    skin_blush.r * 0.95 + 0.04,
                    skin_blush.g * 0.95 + 0.04,
                    skin_blush.b * 0.95 + 0.04,
                    1.0,
                ]
            },
        );
        add_obj(
            &mut scene,
            if sign < 0.0 { "ear_left" } else { "ear_right" },
            ear,
            Transform::IDENTITY,
            skin_id,
            budgets,
        );
    }

    // 3. Detailed Multi-Part Anime Eyes (sclera + radial gradient iris + pupil + catchlights + curved lashes + brows)
    let iris_top = LinearColor::from_hex("#232B66").unwrap();
    let iris_mid = LinearColor::from_hex("#4C7FE6").unwrap();
    let iris_bot = LinearColor::from_hex("#8CD9FF").unwrap();
    let pupil_col = LinearColor::from_hex("#12152E").unwrap();

    for sign in [-1.0_f32, 1.0] {
        let ex = sign * 0.100;
        let ey = 0.236;
        let ez = 0.238;
        // Sclera almond cushion (outward normals, seated proudly inside recessed orbital socket)
        let sclera = bleshy_geometry::build_outward_ellipsoid(
            Vec3::new(ex, ey, ez),
            Vec3::new(0.048, 0.039, 0.026),
            24,
            18,
            "sclera",
            [1.0, 1.0, 1.0, 1.0],
        );
        add_obj(
            &mut scene,
            if sign < 0.0 { "sclera_l" } else { "sclera_r" },
            sclera,
            Transform::IDENTITY,
            sclera_id,
            budgets,
        );

        // Outward-facing (+Z normal) gradient anime iris dome with dark pupil & crisp catchlights
        let iris = bleshy_geometry::build_outward_iris_disc(
            Vec3::new(ex - sign * 0.002, ey - 0.001, ez + 0.021),
            0.031,
            0.035,
            0.012,
            28,
            14,
            iris_top,
            iris_mid,
            iris_bot,
            pupil_col,
        );
        add_obj(
            &mut scene,
            if sign < 0.0 { "iris_l" } else { "iris_r" },
            iris,
            Transform::IDENTITY,
            iris_id,
            budgets,
        );

        // Swept upper eyelash arch & lower lid accent + delicate eyebrow (seated ahead of iris)
        let lash_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(ex - sign * 0.052, ey + 0.006, ez + 0.022),
                Vec3::new(ex - sign * 0.022, ey + 0.038, ez + 0.034),
                Vec3::new(ex + sign * 0.022, ey + 0.040, ez + 0.030),
                Vec3::new(ex + sign * 0.056, ey + 0.018, ez + 0.014),
                Vec3::new(ex + sign * 0.068, ey + 0.026, ez + 0.004),
            ],
            closed: false,
            tension: 0.25,
        };
        let lash = tube_along_curve(&lash_curve, 0.0068, 8, 0.006, false, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "lash_l" } else { "lash_r" },
            lash,
            Transform::IDENTITY,
            lash_id,
            budgets,
        );

        let brow_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(ex - sign * 0.044, ey + 0.066, ez + 0.026),
                Vec3::new(ex, ey + 0.078, ez + 0.030),
                Vec3::new(ex + sign * 0.052, ey + 0.068, ez + 0.012),
            ],
            closed: false,
            tension: 0.25,
        };
        let brow = tube_along_curve(&brow_curve, 0.0042, 6, 0.006, false, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "brow_l" } else { "brow_r" },
            brow,
            Transform::IDENTITY,
            hair_id,
            budgets,
        );

        // Sculpted upper eyelid fold
        let lid_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(ex - sign * 0.044, ey + 0.024, ez + 0.027),
                Vec3::new(ex, ey + 0.039, ez + 0.035),
                Vec3::new(ex + sign * 0.046, ey + 0.022, ez + 0.020),
            ],
            closed: false,
            tension: 0.3,
        };
        let eyelid = tube_along_curve(&lid_curve, 0.0036, 6, 0.005, false, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "eyelid_l" } else { "eyelid_r" },
            eyelid,
            Transform::IDENTITY,
            lash_id,
            budgets,
        );
    }

    // Delicate anime smile mouth crease (warm rose tint so mouth reads clearly in hero & close-up)
    let mut lip_mat = MaterialDefinition::new("anime_lip_accent");
    lip_mat.shading_model = ShadingModel::Toon;
    lip_mat.base_color = LinearColor::from_hex("#C9757A").unwrap();
    lip_mat.toon.shadow_tint = LinearColor::from_hex("#9E5158").unwrap();
    lip_mat.toon.outline_width = 0.0;
    let lip_id = scene.materials.insert_definition(lip_mat);
    let smile_curve = Curve3D::CatmullRom {
        points: vec![
            Vec3::new(-0.044, 0.112, 0.236),
            Vec3::new(-0.018, 0.105, 0.252),
            Vec3::new(0.0, 0.108, 0.256),
            Vec3::new(0.018, 0.105, 0.252),
            Vec3::new(0.044, 0.112, 0.236),
        ],
        closed: false,
        tension: 0.35,
    };
    let smile = tube_along_curve(&smile_curve, 0.0042, 8, 0.004, true, budgets).unwrap();
    add_obj(
        &mut scene,
        "anime_mouth",
        smile,
        Transform::IDENTITY,
        lip_id,
        budgets,
    );

    // 4. Sculpted Neck + Clavicle + Tailored Dark Anime High-Collar Coat & Lapels
    let neck_chest = build_parametric_surface(
        48,
        32,
        true,
        true,
        "neck_clavicle",
        |u, v| {
            let a = u * TAU;
            let y = -0.26 + v * 0.34;
            let flare = (1.0 - v).powf(2.2);
            let rx = 0.088 + flare * 0.25;
            let rz = 0.092 + flare * 0.11;
            let clavicle = (-(v - 0.28).powi(2) / 0.015).exp() * a.cos().max(0.0) * 0.016;
            Vec3::new(a.sin() * rx, y, a.cos() * rz + clavicle - 0.02)
        },
        |_, v| {
            let c = skin_shade.lerp(skin_base, (0.35 + v * 0.65).clamp(0.0, 1.0));
            [c.r, c.g, c.b, 1.0]
        },
    );
    add_obj(
        &mut scene,
        "neck_clavicle",
        neck_chest,
        Transform::IDENTITY,
        skin_id,
        budgets,
    );

    // High-collar tailored dark jacket with sculpted shoulder pads & center V-opening
    let coat = build_parametric_surface(
        64,
        40,
        true,
        true,
        "anime_coat",
        |u, v| {
            let a = u * TAU;
            let st = a.sin();
            let ct = a.cos();
            let y = -0.56 + v * 0.48;
            // Broaden across shoulders near v = 0.68, taper softly into waist near v = 0.0,
            // and raise crisp tailored collar around back/sides at v = 0.85..1.0
            let shoulder_env = (-(v - 0.66).powi(2) / 0.065).exp();
            let collar_env = ((v - 0.78) / 0.22).clamp(0.0, 1.0);
            let rx = 0.30 + shoulder_env * 0.17 - collar_env * 0.19;
            let rz = 0.19 + shoulder_env * 0.055 - collar_env * 0.07;
            // Bust contour + cloth seam folds
            let bust = (-(v - 0.35).powi(2) / 0.045).exp() * ct.max(0.0).powf(1.5) * 0.055;
            let fold = (a * 6.0 + v * 4.0).sin() * 0.005 * (1.0 - collar_env);
            // Dip collar open at front V-neck
            let v_dip = collar_env * ct.max(0.0).powf(2.0) * 0.13;
            Vec3::new(st * (rx + fold), y - v_dip, ct * (rz + bust + fold) - 0.02)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "tailored_coat",
        coat,
        Transform::IDENTITY,
        coat_id,
        budgets,
    );

    // Inner pleated cravat/blouse + flush gold collar trim + ruby brooch
    let cravat = build_parametric_surface(
        28,
        20,
        false,
        false,
        "blouse_cravat",
        |u, v| {
            let x = (u - 0.5) * (0.18 - (1.0 - v) * 0.06);
            let y = -0.34 + v * 0.28;
            let pleat = ((u * 5.0 * PI).sin()) * 0.006;
            let z = 0.165 + (1.0 - (u - 0.5).abs() * 2.0) * 0.024 + pleat + (1.0 - v) * 0.032;
            Vec3::new(x, y, z)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "blouse_cravat",
        cravat,
        Transform::IDENTITY,
        blouse_id,
        budgets,
    );

    // Gold lapel piping curves seated snugly along coat V-neckline (left & right)
    for sign in [-1.0_f32, 1.0] {
        let lapel = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.015, -0.34, 0.218),
                Vec3::new(sign * 0.095, -0.18, 0.214),
                Vec3::new(sign * 0.135, -0.07, 0.145),
                Vec3::new(sign * 0.115, -0.04, -0.025),
                Vec3::new(0.0, -0.03, -0.125),
            ],
            closed: false,
            tension: 0.25,
        };
        let pipe = tube_along_curve(&lapel, 0.0085, 10, 0.01, false, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "gold_lapel_l"
            } else {
                "gold_lapel_r"
            },
            pipe,
            Transform::IDENTITY,
            gold_id,
            budgets,
        );
    }

    // Gold brooch frame + faceted ruby jewel seated at collar center
    let brooch_ring = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.040,
            minor_radius: 0.010,
            major_segments: 28,
            minor_segments: 14,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "collar_brooch_frame",
        brooch_ring,
        Transform::from_euler_deg(
            Vec3::new(0.0, -0.22, 0.218),
            Vec3::new(82.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        gold_id,
        budgets,
    );
    let jewel = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.032,
            subdivisions: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "collar_brooch_ruby",
        jewel,
        Transform::from_euler_deg(
            Vec3::new(0.0, -0.22, 0.224),
            Vec3::ZERO,
            Vec3::new(1.0, 1.22, 0.55),
        ),
        ruby_id,
        budgets,
    );

    // 5. Layered Silver-White Hair: sculpted inner hair cap + 36 individually swept curved ribbon locks
    // (side-swept asymmetric fringe, face-framing temple locks, layered flowing crown & back volume)
    let silver_root = LinearColor::from_hex("#EEF2FB").unwrap();
    let silver_mid = LinearColor::from_hex("#D3DCF2").unwrap();
    let silver_tip = LinearColor::from_hex("#9DA8CC").unwrap();

    let hair_cap = build_parametric_surface(
        48,
        32,
        true,
        false,
        "hair_cap",
        |u, v| {
            let a = u * TAU;
            let p = -0.15 + v * (PI * 0.5 + 0.15);
            let ct = a.cos();
            let st = a.sin();
            let front_cut = ct.max(0.0).powf(1.4) * (1.0 - v).powf(1.6);
            let r = 0.272 + (1.0 - v) * 0.022 + (a * 5.0).sin() * 0.006;
            Vec3::new(
                st * p.cos() * r * 1.01,
                0.245 + p.sin() * 0.312 + front_cut * 0.20,
                ct * p.cos() * r - 0.015,
            )
        },
        |_, v| {
            let c = silver_mid.lerp(silver_root, v);
            [c.r, c.g, c.b, 1.0]
        },
    );
    add_obj(
        &mut scene,
        "hair_crown_cap",
        hair_cap,
        Transform::IDENTITY,
        hair_id,
        budgets,
    );

    let mut hair_locks: Vec<EditableMesh> = Vec::new();
    // 5a. Side-swept asymmetric fringe spanning across ENTIRE forehead from right part (x=+0.08) to both temples
    let skull_c = Vec3::new(0.0, 0.23, 0.0);
    let skull_r = Vec3::new(0.255, 0.305, 0.275);
    // 7 main sweeping bangs flowing left from part + 4 graceful right-sweeping curtain locks
    for i in 0..7 {
        let f = i as f32 / 6.0;
        let start_x = 0.08 - f * 0.26;
        let sweep = -0.06 + f * 0.03;
        let arch = (f * PI).sin();
        let raw_pts = vec![
            Vec3::new(0.075, 0.545, 0.04),
            Vec3::new(start_x * 0.78 + 0.04, 0.47, 0.235),
            Vec3::new(start_x + sweep * 0.5, 0.37 - arch * 0.03, 0.294 - f * 0.02),
            Vec3::new(
                start_x + sweep,
                0.295 - arch * 0.025,
                0.282 - start_x.abs() * 0.24,
            ),
        ];
        let pts: Vec<Vec3> = raw_pts
            .into_iter()
            .map(|p| bleshy_geometry::project_outside_ellipsoid(p, skull_c, skull_r, 0.015))
            .collect();
        hair_locks.push(build_tapered_hair_lock(
            pts,
            0.048,
            0.019,
            18,
            silver_root,
            silver_tip,
            "hair_fringe",
        ));
    }
    for i in 0..4 {
        let f = i as f32 / 3.0;
        let start_x = 0.08 + f * 0.16;
        let sweep = 0.045 + f * 0.04;
        let raw_pts = vec![
            Vec3::new(0.075, 0.545, 0.04),
            Vec3::new(start_x * 0.85, 0.46, 0.23 - f * 0.05),
            Vec3::new(start_x + sweep * 0.55, 0.35 - f * 0.04, 0.275 - f * 0.08),
            Vec3::new(start_x + sweep, 0.24 - f * 0.10, 0.245 - f * 0.11),
        ];
        let pts: Vec<Vec3> = raw_pts
            .into_iter()
            .map(|p| bleshy_geometry::project_outside_ellipsoid(p, skull_c, skull_r, 0.015))
            .collect();
        hair_locks.push(build_tapered_hair_lock(
            pts,
            0.050,
            0.020,
            18,
            silver_root,
            silver_tip,
            "hair_fringe_right",
        ));
    }
    // 5b. Long face-framing cheek/shoulder locks (4 per side)
    for sign in [-1.0_f32, 1.0] {
        for layer in 0..4 {
            let lf = layer as f32 / 3.0;
            let pts = vec![
                Vec3::new(sign * 0.08, 0.53, 0.03 - lf * 0.04),
                Vec3::new(sign * (0.24 + lf * 0.03), 0.36, 0.14 - lf * 0.06),
                Vec3::new(sign * (0.275 + lf * 0.035), 0.10, 0.15 - lf * 0.05),
                Vec3::new(
                    sign * (0.24 + lf * 0.05),
                    -0.16 - lf * 0.06,
                    0.14 - lf * 0.04,
                ),
                Vec3::new(
                    sign * (0.20 + lf * 0.07),
                    -0.34 - lf * 0.09,
                    0.16 - lf * 0.05,
                ),
            ];
            hair_locks.push(build_tapered_hair_lock(
                pts,
                0.044 - lf * 0.005,
                0.020,
                20,
                silver_root,
                silver_tip,
                "hair_sidelock",
            ));
        }
    }
    // 5c. Flowing layered back/crown hair volume (20 radial locks wrapping sides & back down past shoulders)
    for i in 0..20 {
        let frac = i as f32 / 19.0;
        let ang = PI * 0.32 + frac * (TAU - PI * 0.64); // side-to-back-to-side arc
        let wave = (frac * 5.0 * PI).sin() * 0.045;
        let outer_r = 0.295 + (i % 3) as f32 * 0.022;
        let drop = -0.38 - (frac * PI).sin() * 0.16;
        let s = ang.sin();
        let c = ang.cos();
        let pts = vec![
            Vec3::new(s * 0.08, 0.54, c * 0.08 - 0.02),
            Vec3::new(s * outer_r, 0.38, c * outer_r - 0.02),
            Vec3::new(
                s * (outer_r + 0.055) + wave,
                0.08,
                c * (outer_r + 0.06) - 0.03,
            ),
            Vec3::new(
                s * (outer_r + 0.10) - wave * 0.7,
                -0.18,
                c * (outer_r + 0.09) - 0.04,
            ),
            Vec3::new(
                s * (outer_r + 0.13) + wave * 0.4,
                drop,
                c * (outer_r + 0.12) - 0.05,
            ),
        ];
        hair_locks.push(build_tapered_hair_lock(
            pts,
            0.058,
            0.026,
            20,
            silver_root,
            silver_tip,
            "hair_back_lock",
        ));
    }
    let hair_refs: Vec<&EditableMesh> = hair_locks.iter().collect();
    let merged_hair = join_meshes(&hair_refs);
    add_obj(
        &mut scene,
        "layered_silver_hair",
        merged_hair,
        Transform::IDENTITY,
        hair_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "01_anime_bust".into(),
        title: "High-Quality Anime Character Bust".into(),
        target_tri_min: 15_000,
        target_tri_max: 35_000,
        hero_eye: Vec3::new(0.72, 0.28, 1.48),
        hero_target: Vec3::new(0.0, 0.08, 0.0),
        hero_fov_deg: 36.0,
        closeup_eye: Vec3::new(0.14, 0.24, 0.88),
        closeup_target: Vec3::new(0.0, 0.20, 0.12),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "build_parametric_surface(72x56 anime head with jaw/chin/nose/lip/socket sculpting + blush vertex colors)".into(),
            "build_parametric_surface(sculpted ears, sclera, gradient anime iris with catchlights)".into(),
            "tube_along_curve(upper lashes, arched brows, gold lapel piping)".into(),
            "build_parametric_surface(neck/clavicle, tailored high-collar coat + fabric weave normal map, pleated cravat)".into(),
            "build_tapered_hair_lock x37(side-swept fringe + face-framing locks + layered back volume with silver-lavender gradient)".into(),
        ],
        workarounds_and_notes: vec![
            "Facial landmarks & blush shading encoded analytically via parametric surface deformation + vertex color rather than brush-based digital sculpting (not yet in Milestone I).".into(),
            "Iris highlights use unlit vertex-colored radial geometry because Milestone I lacks UV-painted 2D anime eye texture authoring tools.".into(),
        ],
    };
    (scene, desc)
}

// =================================================================================================
// ASSET 02: Full-Body Stylised Fantasy Adventurer (target 25,000–60,000 tris)
// =================================================================================================
pub fn build_asset_02_full_body_character(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("02_full_body_character");
    scene.apply_lighting_preset(LightingPreset::StylisedCharacter);
    scene.environment.sky_zenith = LinearColor::from_hex("#1F2638").unwrap();
    scene.environment.sky_horizon = LinearColor::from_hex("#394359").unwrap();
    add_backdrop_disk(&mut scene, 0.0, 4.0, "#252B36", 0.75, budgets);

    let mut skin_mat = build_preset_material(MaterialPresetKind::Skin);
    skin_mat.base_color = LinearColor::from_hex("#F3D0BC").unwrap();
    let skin_id = scene.materials.insert_definition(skin_mat);

    let mut hair_mat = build_preset_material(MaterialPresetKind::Hair);
    hair_mat.base_color = LinearColor::WHITE;
    hair_mat.roughness = 0.52;
    hair_mat.extensions.clearcoat = 0.08;
    let hair_id = scene.materials.insert_definition(hair_mat);

    let mut coat_mat = build_preset_material(MaterialPresetKind::Cotton);
    attach_procedural_maps(
        &mut scene,
        &mut coat_mat,
        ProceduralTextureKind::FabricWeave,
        24.0,
        202,
        0.32,
        LinearColor::from_hex("#1F3A35").unwrap(),
        LinearColor::from_hex("#2E544C").unwrap(),
        256,
        budgets,
    );
    let coat_id = scene.materials.insert_definition(coat_mat);

    let mut tunic_mat = build_preset_material(MaterialPresetKind::Cotton);
    tunic_mat.base_color = LinearColor::from_hex("#DDD4C3").unwrap();
    let tunic_id = scene.materials.insert_definition(tunic_mat);

    let mut pants_mat = build_preset_material(MaterialPresetKind::Denim);
    pants_mat.base_color = LinearColor::from_hex("#2A2E3A").unwrap();
    let pants_id = scene.materials.insert_definition(pants_mat);

    let mut leather_mat = build_preset_material(MaterialPresetKind::Leather);
    attach_procedural_maps(
        &mut scene,
        &mut leather_mat,
        ProceduralTextureKind::Voronoi,
        24.0,
        203,
        0.42,
        LinearColor::from_hex("#3B2418").unwrap(),
        LinearColor::from_hex("#573726").unwrap(),
        256,
        budgets,
    );
    let leather_id = scene.materials.insert_definition(leather_mat);

    let mut gold_mat = build_preset_material(MaterialPresetKind::Gold);
    gold_mat.roughness = 0.22;
    let gold_id = scene.materials.insert_definition(gold_mat);

    let steel_mat = build_preset_material(MaterialPresetKind::BrushedSteel);
    let steel_id = scene.materials.insert_definition(steel_mat);

    let mut eye_mat = MaterialDefinition::new("adv_eye");
    eye_mat.base_color = LinearColor::from_hex("#2D6B8E").unwrap();
    eye_mat.roughness = 0.08;
    eye_mat.extensions.clearcoat = 1.0;
    let eye_id = scene.materials.insert_definition(eye_mat);

    // 1. Reusable anatomical stylised head + scalp-capped layered auburn hair (zero bald crown!)
    let mut sclera_m = MaterialDefinition::new("adv_sclera");
    sclera_m.base_color = LinearColor::from_hex("#F5F4F8").unwrap();
    sclera_m.roughness = 0.16;
    let sclera_id = scene.materials.insert_definition(sclera_m);
    let mut iris_m = MaterialDefinition::new("adv_iris");
    iris_m.shading_model = ShadingModel::Unlit;
    iris_m.base_color = LinearColor::WHITE;
    let iris_id = scene.materials.insert_definition(iris_m);
    let mut lash_m = MaterialDefinition::new("adv_lash");
    lash_m.base_color = LinearColor::from_hex("#241914").unwrap();
    lash_m.roughness = 0.55;
    let lash_id = scene.materials.insert_definition(lash_m);
    let mut lip_m = MaterialDefinition::new("adv_lip");
    lip_m.base_color = LinearColor::from_hex("#C2766E").unwrap();
    lip_m.roughness = 0.48;
    let lip_id = scene.materials.insert_definition(lip_m);

    let head_params = bleshy_geometry::AnatomicalHeadParams {
        head_height: 0.24,
        jaw_taper: 0.70,
        chin_sharpness: 0.65,
        eye_scale: 1.0,
        nose_prominence: 0.020,
        lip_fullness: 0.010,
        ear_scale: 1.0,
        stylization: 0.55,
        iris_color_hex: "#2D7AA6".into(),
        include_neck: false,
    };
    let head_tf = Transform::from_translation(Vec3::new(0.0, 1.50, 0.0));
    for part in bleshy_geometry::generate_stylised_head(&head_params, budgets).unwrap() {
        let mid_use = match part.region.as_str() {
            "eyes" => sclera_id,
            "iris" => iris_id,
            "eyelids" => lash_id,
            "brows" => hair_id,
            "lips" => lip_id,
            _ => skin_id,
        };
        add_obj(
            &mut scene,
            &format!("adventurer_{}", part.name),
            part.mesh,
            head_tf,
            mid_use,
            budgets,
        );
    }
    let _ = eye_id; // preserved for API compatibility

    let scalp_hair = bleshy_geometry::generate_scalp_capped_hair(
        &bleshy_geometry::ScalpHairParams {
            skull_center: Vec3::new(0.0, 1.62, -0.002),
            skull_radii: Vec3::new(0.104, 0.125, 0.114),
            length: 0.21,
            fringe_count: 6,
            back_lock_count: 18,
            part_offset_x: 0.022,
            root_color_hex: "#5E2D1D".into(),
            tip_color_hex: "#9E5232".into(),
            clearance: 0.007,
        },
        budgets,
    )
    .unwrap();
    for part in scalp_hair {
        add_obj(
            &mut scene,
            &format!("adventurer_{}", part.name),
            part.mesh,
            Transform::IDENTITY,
            hair_id,
            budgets,
        );
    }

    // 2. Neck (tucked cleanly under jaw, zero chin clipping!) + Fitted Tunic Torso + Flared Coat
    let neck = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.046,
            top_radius: 0.036,
            height: 0.095,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "neck",
        neck,
        Transform::from_translation(Vec3::new(0.0, 1.445, -0.030)),
        skin_id,
        budgets,
    );

    let tunic = build_parametric_surface(
        48,
        36,
        true,
        true,
        "tunic",
        |u, v| {
            let a = u * TAU;
            let y = 0.88 + v * 0.56;
            let waist_pinch = 1.0 - (-(v - 0.28).powi(2) / 0.05).exp() * 0.24;
            let chest = (-(v - 0.68).powi(2) / 0.08).exp() * 0.024;
            let top_taper = ((v - 0.86) / 0.14).clamp(0.0, 1.0);
            let rx = (0.132 + v * 0.026 - top_taper * 0.045) * waist_pinch;
            let rz = (0.088 + chest - top_taper * 0.028) * waist_pinch;
            Vec3::new(a.sin() * rx, y, a.cos() * rz)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "fitted_tunic",
        tunic,
        Transform::IDENTITY,
        tunic_id,
        budgets,
    );

    // Adventurer long coat with open front hem, collar & procedural hanging cloth folds
    let coat = build_parametric_surface(
        64,
        48,
        false, // open down front center so tunic & belt shine through!
        false,
        "adventurer_coat",
        |u, v| {
            // u=0 -> right front edge, u=0.5 -> spine back, u=1 -> left front edge
            let a = 0.24 + u * (TAU - 0.48);
            let y = 0.44 + v * 1.06;
            let skirt_flare = (1.0 - (v / 0.52).clamp(0.0, 1.0)).powf(1.5);
            let waist = 1.0 - (-(v - 0.54).powi(2) / 0.025).exp() * 0.18;
            let shoulder = (-(v - 0.86).powi(2) / 0.018).exp() * 0.028;
            let collar_taper = ((v - 0.90) / 0.10).clamp(0.0, 1.0);
            let rx = (0.168 + skirt_flare * 0.13 + shoulder - collar_taper * 0.055) * waist;
            let rz = (0.118 + skirt_flare * 0.10 + shoulder * 0.3 - collar_taper * 0.035) * waist;
            // Sculpted vertical cloth folds strongest along lower coat tail
            let folds = (a * 9.0 + v * 2.5).sin() * 0.016 * skirt_flare
                + (a * 17.0).cos() * 0.005 * skirt_flare;
            Vec3::new(a.sin() * (rx + folds), y, a.cos() * (rz + folds))
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    // Solidify coat shell slightly for realistic cloth hem thickness
    let mut coat_stack = bleshy_geometry::ModifierStack::new();
    coat_stack
        .push(
            "solidify_cloth",
            Modifier::Solidify {
                thickness: 0.012,
                offset: 0.0,
            },
            budgets,
        )
        .unwrap();
    let coat_thick = (*coat_stack
        .evaluate(&std::sync::Arc::new(coat), budgets)
        .unwrap())
    .clone();
    add_obj(
        &mut scene,
        "adventurer_coat",
        coat_thick,
        Transform::IDENTITY,
        coat_id,
        budgets,
    );

    // Decorative gold stitching trim down coat front edges + shoulder pauldrons
    for sign in [-1.0_f32, 1.0] {
        let trim_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.07, 0.45, 0.21),
                Vec3::new(sign * 0.055, 0.72, 0.155),
                Vec3::new(sign * 0.045, 1.00, 0.125),
                Vec3::new(sign * 0.065, 1.38, 0.135),
                Vec3::new(sign * 0.075, 1.48, 0.07),
            ],
            closed: false,
            tension: 0.25,
        };
        let trim = tube_along_curve(&trim_curve, 0.008, 8, 0.012, false, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "coat_trim_l"
            } else {
                "coat_trim_r"
            },
            trim,
            Transform::IDENTITY,
            gold_id,
            budgets,
        );

        // Layered metallic shoulder pauldron
        let pauldron = build_parametric_surface(
            24,
            16,
            false,
            false,
            "pauldron",
            |u, v| {
                let a = (u - 0.5) * PI * 0.95;
                let p = (v - 0.35) * PI * 0.72;
                let r = 0.095 + (1.0 - v) * 0.018;
                Vec3::new(
                    sign * (0.18 + r * p.cos() * 0.85),
                    1.41 + p.sin() * 0.075,
                    a.sin() * r * 0.95,
                )
            },
            |_, _| [1.0, 1.0, 1.0, 1.0],
        );
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "pauldron_l"
            } else {
                "pauldron_r"
            },
            pauldron,
            Transform::IDENTITY,
            steel_id,
            budgets,
        );
    }

    // 3. Leather Belt + Gold Buckle + Side Pouch
    let belt = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.158,
            top_radius: 0.152,
            height: 0.068,
            segments: 40,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "leather_belt",
        belt,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.99, 0.0),
            Vec3::ZERO,
            Vec3::new(1.0, 1.0, 0.72),
        ),
        leather_id,
        budgets,
    );
    let buckle = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.085,
            height: 0.075,
            depth: 0.024,
            radius: 0.01,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "belt_buckle",
        buckle,
        Transform::from_translation(Vec3::new(0.0, 0.99, 0.118)),
        gold_id,
        budgets,
    );

    let pouch = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.095,
            height: 0.115,
            depth: 0.055,
            radius: 0.018,
            segments: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "belt_pouch",
        pouch,
        Transform::from_euler_deg(
            Vec3::new(0.185, 0.93, 0.04),
            Vec3::new(0.0, 75.0, -8.0),
            Vec3::ONE,
        ),
        leather_id,
        budgets,
    );

    // 4. Arms, Sleeves, Leather Gloves & Individually Modeled 5-Finger Articulated Hands!
    for sign in [-1.0_f32, 1.0] {
        // Swept upper + lower sleeve with cuff
        let arm_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.21, 1.40, -0.01),
                Vec3::new(sign * 0.27, 1.15, -0.02),
                Vec3::new(sign * 0.30, 0.93, 0.03),
            ],
            closed: false,
            tension: 0.25,
        };
        let sleeve = tube_along_curve(&arm_curve, 0.056, 18, 0.012, true, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "sleeve_l" } else { "sleeve_r" },
            sleeve,
            Transform::IDENTITY,
            coat_id,
            budgets,
        );

        // Leather cuffed gauntlet glove
        let gauntlet = generate_primitive(
            &PrimitiveSpec::TruncatedCone {
                bottom_radius: 0.044,
                top_radius: 0.062,
                height: 0.16,
                segments: 24,
                capped: true,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "glove_cuff_l"
            } else {
                "glove_cuff_r"
            },
            gauntlet,
            Transform::from_euler_deg(
                Vec3::new(sign * 0.305, 0.89, 0.04),
                Vec3::new(14.0, 0.0, -sign * 8.0),
                Vec3::ONE,
            ),
            leather_id,
            budgets,
        );

        // Palm + 5 individually articulated fingers (thumb + index/middle/ring/pinky with curl)
        let mut hand_parts = Vec::new();
        let palm = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.026,
                height: 0.075,
                depth: 0.068,
                radius: 0.010,
                segments: 2,
            },
            &PrimitiveOptions {
                transform: Transform::from_translation(Vec3::new(sign * 0.315, 0.79, 0.055)),
                ..Default::default()
            },
            budgets,
        )
        .unwrap();
        hand_parts.push(palm);

        // 4 fingers
        let finger_specs = [
            (0.026_f32, 0.064_f32, 0.0075_f32), // index
            (0.009, 0.072, 0.0078),             // middle
            (-0.009, 0.066, 0.0074),            // ring
            (-0.025, 0.052, 0.0064),            // pinky
        ];
        for &(z_off, len, rad) in &finger_specs {
            let f_curve = Curve3D::CatmullRom {
                points: vec![
                    Vec3::new(sign * 0.315, 0.755, 0.055 + z_off),
                    Vec3::new(sign * 0.312, 0.755 - len * 0.52, 0.057 + z_off),
                    Vec3::new(sign * 0.296, 0.755 - len, 0.059 + z_off),
                ],
                closed: false,
                tension: 0.25,
            };
            hand_parts.push(tube_along_curve(&f_curve, rad, 10, 0.008, true, budgets).unwrap());
        }
        // Opposable thumb
        let thumb_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.305, 0.80, 0.088),
                Vec3::new(sign * 0.295, 0.77, 0.112),
                Vec3::new(sign * 0.282, 0.745, 0.116),
            ],
            closed: false,
            tension: 0.25,
        };
        hand_parts.push(tube_along_curve(&thumb_curve, 0.0085, 10, 0.008, true, budgets).unwrap());
        let hrefs: Vec<&EditableMesh> = hand_parts.iter().collect();
        add_obj(
            &mut scene,
            if sign < 0.0 { "hand_l" } else { "hand_r" },
            join_meshes(&hrefs),
            Transform::IDENTITY,
            leather_id,
            budgets,
        );
    }

    // 5. Legs & Tall Cuffed Leather Adventurer Boots with Soles & Straps
    for sign in [-1.0_f32, 1.0] {
        let leg = build_parametric_surface(
            28,
            28,
            true,
            true,
            "leg",
            |u, v| {
                let a = u * TAU;
                let y = 0.44 + v * 0.50;
                let r = 0.062 + v * 0.030;
                Vec3::new(
                    sign * (0.092 + (1.0 - v) * 0.015) + a.sin() * r,
                    y,
                    a.cos() * r * 1.05,
                )
            },
            |_, _| [1.0, 1.0, 1.0, 1.0],
        );
        add_obj(
            &mut scene,
            if sign < 0.0 { "leg_l" } else { "leg_r" },
            leg,
            Transform::IDENTITY,
            pants_id,
            budgets,
        );

        // Tall boot shaft with flared cuff
        let boot_shaft = build_parametric_surface(
            32,
            24,
            true,
            true,
            "boot_shaft",
            |u, v| {
                let a = u * TAU;
                let y = 0.07 + v * 0.42;
                let cuff = ((v - 0.80) / 0.20).clamp(0.0, 1.0) * 0.018;
                let r = 0.054 + v * 0.014 + cuff;
                Vec3::new(sign * 0.108 + a.sin() * r, y, a.cos() * r * 1.06)
            },
            |_, _| [1.0, 1.0, 1.0, 1.0],
        );
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "boot_shaft_l"
            } else {
                "boot_shaft_r"
            },
            boot_shaft,
            Transform::IDENTITY,
            leather_id,
            budgets,
        );

        // Sculpted boot foot & sole
        let boot_foot = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.105,
                height: 0.085,
                depth: 0.24,
                radius: 0.028,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "boot_foot_l"
            } else {
                "boot_foot_r"
            },
            boot_foot,
            Transform::from_translation(Vec3::new(sign * 0.108, 0.044, 0.055)),
            leather_id,
            budgets,
        );

        // Brass boot buckle strap
        let strap = generate_primitive(
            &PrimitiveSpec::Torus {
                major_radius: 0.064,
                minor_radius: 0.008,
                major_segments: 24,
                minor_segments: 10,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "boot_strap_l"
            } else {
                "boot_strap_r"
            },
            strap,
            Transform::from_translation(Vec3::new(sign * 0.108, 0.36, 0.0)),
            gold_id,
            budgets,
        );
    }

    let desc = StressAssetDescriptor {
        id: "02_full_body_character".into(),
        title: "Full-Body Fantasy Adventurer".into(),
        target_tri_min: 25_000,
        target_tri_max: 60_000,
        hero_eye: Vec3::new(1.35, 1.15, 2.55),
        hero_target: Vec3::new(0.0, 0.90, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.45, 0.86, 0.65),
        closeup_target: Vec3::new(0.28, 0.78, 0.05),
        closeup_fov_deg: 36.0,
        secondary_views: vec![(
            "closeup_face".into(),
            Vec3::new(0.18, 1.62, 0.62),
            Vec3::new(0.0, 1.59, 0.0),
            34.0,
        )],
        generation_commands: vec![
            "build_parametric_surface(sculpted head, fitted tunic, open folded adventurer coat + Solidify modifier)".into(),
            "build_tapered_hair_lock x22(layered auburn hair)".into(),
            "tube_along_curve(arms, gold coat trim, 10 articulated individual fingers & thumbs)".into(),
            "build_parametric_surface(legs, tall cuffed boots) + leather/weave procedural textures".into(),
        ],
        workarounds_and_notes: vec![
            "Cloth folds are procedurally modulated sinusoidal drapes rather than physical cloth simulation (excluded from Milestone I).".into(),
            "Static A-pose character without skeletal rigging/skinning (Milestone II+).".into(),
        ],
    };
    (scene, desc)
}

// =================================================================================================
// ASSET 03: Advanced Sci-Fi Helmet (target 8,000–20,000 tris)
// =================================================================================================
pub fn build_asset_03_advanced_helmet(budgets: &ResourceBudgets) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("03_advanced_helmet");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    scene.environment.sky_zenith = LinearColor::from_hex("#191D28").unwrap();
    scene.environment.sky_horizon = LinearColor::from_hex("#2E3545").unwrap();
    add_backdrop_disk(&mut scene, -0.34, 3.2, "#1C2029", 0.55, budgets);

    let mut ceramic = build_preset_material(MaterialPresetKind::Ceramic);
    attach_procedural_maps(
        &mut scene,
        &mut ceramic,
        ProceduralTextureKind::SurfaceScratches,
        9.0,
        301,
        0.16,
        LinearColor::from_hex("#CDD4DF").unwrap(),
        LinearColor::from_hex("#E5EAF2").unwrap(),
        512,
        budgets,
    );
    ceramic.roughness = 0.24;
    ceramic.extensions.clearcoat = 0.72;
    ceramic.extensions.clearcoat_roughness = 0.08;
    let ceramic_id = scene.materials.insert_definition(ceramic);

    let mut titanium = build_preset_material(MaterialPresetKind::BrushedSteel);
    attach_procedural_maps(
        &mut scene,
        &mut titanium,
        ProceduralTextureKind::SurfaceScratches,
        14.0,
        302,
        0.30,
        LinearColor::from_hex("#495260").unwrap(),
        LinearColor::from_hex("#6E788A").unwrap(),
        512,
        budgets,
    );
    titanium.metallic = 0.90;
    titanium.roughness = 0.28;
    let titanium_id = scene.materials.insert_definition(titanium);

    let mut visor_mat = MaterialDefinition::new("gold_iridium_visor");
    visor_mat.base_color = LinearColor::from_hex("#D98E26").unwrap();
    visor_mat.metallic = 0.96;
    visor_mat.roughness = 0.06;
    visor_mat.extensions.clearcoat = 1.0;
    visor_mat.extensions.clearcoat_roughness = 0.03;
    let visor_id = scene.materials.insert_definition(visor_mat);

    let mut rubber = build_preset_material(MaterialPresetKind::Rubber);
    rubber.base_color = LinearColor::from_hex("#191C22").unwrap();
    let rubber_id = scene.materials.insert_definition(rubber);

    let mut cyan_led = MaterialDefinition::new("hud_emissive");
    cyan_led.base_color = LinearColor::from_hex("#00E5FF").unwrap();
    cyan_led.emissive = LinearColor::from_hex("#00D8FF").unwrap();
    cyan_led.emissive_strength = 4.2;
    let led_id = scene.materials.insert_definition(cyan_led);

    // 1. Ergonomic sculpted outer cranium shell with deep wide wrap-around visor channel
    let shell = build_parametric_surface(
        64,
        44,
        true,
        false,
        "helmet_shell",
        |u, v| {
            let a = u * TAU;
            let p = -0.35 * PI + v * 0.85 * PI;
            let st = a.sin();
            let ct = a.cos();
            let fa = if a > PI { a - TAU } else { a };
            let rx = 0.275 + (-(v - 0.35).powi(2) / 0.12).exp() * 0.025;
            let ry = 0.31;
            let rz = 0.308 + (-(v - 0.50).powi(2) / 0.15).exp() * 0.026;
            // Deep wide wrap-around visor bay recess so the curved metallic visor sits proudly visible
            let visor_recess = (-(fa.powi(2) / 0.88 + (p - 0.06).powi(2) / 0.095)).exp();
            let brow_lip = (-(fa.powi(2) / 0.80 + (p - 0.38).powi(2) / 0.012)).exp();
            let crest = (-(fa.powi(2) / 0.018)).exp() * ((p - 0.32) / 0.68).clamp(0.0, 1.0);
            let cheek_panel =
                ((-(fa.abs() - 0.98).powi(2) / 0.08) - (p + 0.36).powi(2) / 0.07).exp();
            let mut x = rx * p.cos() * st;
            let mut y = ry * p.sin() + 0.04;
            let mut z = rz * p.cos() * ct;
            x *= 1.0 - visor_recess * 0.16;
            z -= visor_recess * 0.085;
            z += brow_lip * 0.022;
            y += crest * 0.032;
            z += crest * 0.015;
            x += st.signum() * cheek_panel * 0.024;
            Vec3::new(x, y, z)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "helmet_outer_shell",
        shell,
        Transform::IDENTITY,
        ceramic_id,
        budgets,
    );

    // 2. Wrap-around curved gold-iridium visor shield seated cleanly proud of the recessed bay
    let visor = build_parametric_surface(
        48,
        28,
        false,
        false,
        "visor",
        |u, v| {
            let a = (u - 0.5) * 1.92; // ±55 deg panoramic wrap
            let p = -0.22 + v * 0.54;
            let r = 0.296;
            let v_dip = (1.0 - (u - 0.5).abs() * 2.0) * 0.028 * (1.0 - v);
            Vec3::new(
                a.sin() * p.cos() * r * 0.98,
                0.045 + p.sin() * 0.275 - v_dip,
                a.cos() * p.cos() * r * 1.11,
            )
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "integrated_visor",
        visor,
        Transform::IDENTITY,
        visor_id,
        budgets,
    );

    // Dark rubber gasket trim framing top & bottom edge of the visor
    for (gname, p_edge) in [
        ("visor_gasket_top", 0.31_f32),
        ("visor_gasket_bot", -0.21_f32),
    ] {
        let gpts: Vec<Vec3> = (0..=16)
            .map(|i| {
                let u = i as f32 / 16.0;
                let a = (u - 0.5) * 1.94;
                let r = 0.299;
                let dip = if p_edge < 0.0 {
                    (1.0 - (u - 0.5).abs() * 2.0) * 0.028
                } else {
                    0.0
                };
                Vec3::new(
                    a.sin() * p_edge.cos() * r * 0.98,
                    0.045 + p_edge.sin() * 0.275 - dip,
                    a.cos() * p_edge.cos() * r * 1.115,
                )
            })
            .collect();
        let gcurve = Curve3D::CatmullRom {
            points: gpts,
            closed: false,
            tension: 0.25,
        };
        let gasket = tube_along_curve(&gcurve, 0.008, 8, 0.008, true, budgets).unwrap();
        add_obj(
            &mut scene,
            gname,
            gasket,
            Transform::IDENTITY,
            rubber_id,
            budgets,
        );
    }

    // 3. Layered Titanium Chin Guard + Recessed Respirator + Arrayed Ventilation Louvers
    let chin = build_parametric_surface(
        36,
        20,
        false,
        false,
        "chin_guard",
        |u, v| {
            let a = (u - 0.5) * 2.15;
            let y = -0.25 + v * 0.20;
            let bevel = (v * PI).sin() * 0.018;
            let r = 0.275 + (1.0 - v) * 0.022 + bevel;
            Vec3::new(a.sin() * r * 0.92, y, a.cos() * r * 1.08)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "titanium_chin_guard",
        chin,
        Transform::IDENTITY,
        titanium_id,
        budgets,
    );

    // Instanced ventilation slots on chin respirator
    let slat = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.14,
            height: 0.012,
            depth: 0.032,
            radius: 0.003,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let slat_oid = add_obj(
        &mut scene,
        "chin_vent_louvers",
        slat,
        Transform::IDENTITY,
        rubber_id,
        budgets,
    );
    scene.objects.get_mut(&slat_oid).unwrap().instances = (0..5)
        .map(|k| {
            let y = -0.21 + k as f32 * 0.024;
            Transform::from_euler_deg(
                Vec3::new(0.0, y, 0.305 - k as f32 * 0.004),
                Vec3::new(15.0, 0.0, 0.0),
                Vec3::ONE,
            )
        })
        .collect();

    // 4. Ear Comms Pods, Rotary Mechanical Joints, Rubber Neck Gasket Seal & Instanced Hex Fasteners
    for sign in [-1.0_f32, 1.0] {
        let pod = generate_primitive(
            &PrimitiveSpec::TruncatedCone {
                bottom_radius: 0.088,
                top_radius: 0.074,
                height: 0.065,
                segments: 28,
                capped: true,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "ear_pod_l" } else { "ear_pod_r" },
            pod,
            Transform::from_euler_deg(
                Vec3::new(sign * 0.285, -0.02, -0.02),
                Vec3::new(0.0, 0.0, sign * 90.0),
                Vec3::ONE,
            ),
            titanium_id,
            budgets,
        );

        let led_ring = generate_primitive(
            &PrimitiveSpec::Torus {
                major_radius: 0.056,
                minor_radius: 0.007,
                major_segments: 28,
                minor_segments: 10,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "pod_led_l" } else { "pod_led_r" },
            led_ring,
            Transform::from_euler_deg(
                Vec3::new(sign * 0.316, -0.02, -0.02),
                Vec3::new(0.0, 0.0, 90.0),
                Vec3::ONE,
            ),
            led_id,
            budgets,
        );

        // Dorsal armor ridge strips
        let strip_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.065, 0.22, 0.24),
                Vec3::new(sign * 0.075, 0.355, 0.04),
                Vec3::new(sign * 0.085, 0.28, -0.22),
                Vec3::new(sign * 0.075, 0.04, -0.32),
            ],
            closed: false,
            tension: 0.25,
        };
        let strip = tube_along_curve(&strip_curve, 0.015, 10, 0.01, true, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "dorsal_rail_l"
            } else {
                "dorsal_rail_r"
            },
            strip,
            Transform::IDENTITY,
            titanium_id,
            budgets,
        );
    }

    // Rubber neck seal collar
    let seal = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.225,
            minor_radius: 0.036,
            major_segments: 40,
            minor_segments: 16,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "rubber_neck_seal",
        seal,
        Transform::from_euler_deg(
            Vec3::new(0.0, -0.275, -0.015),
            Vec3::ZERO,
            Vec3::new(0.95, 1.0, 1.08),
        ),
        rubber_id,
        budgets,
    );

    // Instanced hex fasteners around cheek plates & ear pods (16 bolts)
    let bolt = generate_primitive(
        &PrimitiveSpec::Prism {
            sides: 6,
            radius: 0.012,
            height: 0.014,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let bolt_oid = add_obj(
        &mut scene,
        "hex_fasteners",
        bolt,
        Transform::IDENTITY,
        titanium_id,
        budgets,
    );
    let mut bolt_tfs = Vec::new();
    for sign in [-1.0_f32, 1.0] {
        for k in 0..6 {
            let ang = k as f32 * TAU / 6.0;
            bolt_tfs.push(Transform::from_euler_deg(
                Vec3::new(
                    sign * 0.312,
                    -0.02 + ang.sin() * 0.068,
                    -0.02 + ang.cos() * 0.068,
                ),
                Vec3::new(0.0, 0.0, sign * 90.0),
                Vec3::ONE,
            ));
        }
        bolt_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.165, -0.15, 0.245),
            Vec3::new(75.0, sign * 32.0, 0.0),
            Vec3::ONE,
        ));
        bolt_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.185, 0.19, 0.205),
            Vec3::new(45.0, sign * 38.0, 0.0),
            Vec3::ONE,
        ));
    }
    scene.objects.get_mut(&bolt_oid).unwrap().instances = bolt_tfs;

    let desc = StressAssetDescriptor {
        id: "03_advanced_helmet".into(),
        title: "Advanced Sci-Fi Helmet".into(),
        target_tri_min: 8_000,
        target_tri_max: 20_000,
        hero_eye: Vec3::new(0.68, 0.22, 0.92),
        hero_target: Vec3::new(0.0, 0.02, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.42, 0.02, 0.45),
        closeup_target: Vec3::new(0.18, -0.04, 0.12),
        closeup_fov_deg: 34.0,
        secondary_views: vec![],
        generation_commands: vec![
            "build_parametric_surface(64x44 ergonomic sculpted shell with brow visor recess + dorsal crest)".into(),
            "build_parametric_surface(curved gold-iridium clearcoat visor + layered titanium chin guard)".into(),
            "instanced ventilation louvers (5x) & instanced hex fasteners (16x) + ear comms pods + cyan HUD rings".into(),
            "procedural SurfaceScratches albedo + Sobel normal maps on ceramic composite & brushed titanium".into(),
        ],
        workarounds_and_notes: vec![
            "Panel seams are formed by recessed multi-layer shells rather than live Boolean bevel curves.".into(),
        ],
    };
    (scene, desc)
}

// =================================================================================================
// ASSET 04: Detailed Mechanical Robot with Instanced Components (target 20,000–50,000 tris)
// =================================================================================================
pub fn build_asset_04_mechanical_robot(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("04_mechanical_robot");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    scene.environment.sky_zenith = LinearColor::from_hex("#181E2A").unwrap();
    scene.environment.sky_horizon = LinearColor::from_hex("#2D3648").unwrap();
    add_backdrop_disk(&mut scene, 0.0, 4.5, "#1E222B", 0.62, budgets);

    let mut armor_yellow = build_preset_material(MaterialPresetKind::PaintedMetal);
    attach_procedural_maps(
        &mut scene,
        &mut armor_yellow,
        ProceduralTextureKind::SurfaceScratches,
        9.0,
        401,
        1.4,
        LinearColor::from_hex("#C48A18").unwrap(),
        LinearColor::from_hex("#E5AA2B").unwrap(),
        512,
        budgets,
    );
    armor_yellow.metallic = 0.25;
    armor_yellow.roughness = 0.34;
    armor_yellow.extensions.clearcoat = 0.45;
    let armor_id = scene.materials.insert_definition(armor_yellow);

    let mut dark_frame = build_preset_material(MaterialPresetKind::BrushedSteel);
    dark_frame.base_color = LinearColor::from_hex("#2D333E").unwrap();
    dark_frame.metallic = 0.88;
    dark_frame.roughness = 0.38;
    let frame_id = scene.materials.insert_definition(dark_frame);

    let mut chrome = build_preset_material(MaterialPresetKind::PolishedSteel);
    chrome.roughness = 0.08;
    let chrome_id = scene.materials.insert_definition(chrome);

    let mut rubber = build_preset_material(MaterialPresetKind::Rubber);
    rubber.base_color = LinearColor::from_hex("#16181D").unwrap();
    let rubber_id = scene.materials.insert_definition(rubber);

    let mut core_led = MaterialDefinition::new("reactor_core");
    core_led.base_color = LinearColor::from_hex("#00EEFF").unwrap();
    core_led.emissive = LinearColor::from_hex("#00D4FF").unwrap();
    core_led.emissive_strength = 4.5;
    let led_id = scene.materials.insert_definition(core_led);

    // 1. Central Articulated Spine Skeleton + Pelvis + Bevelled Layered Torso Armor
    let spine = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.095,
            top_radius: 0.105,
            height: 0.62,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "spine_column",
        spine,
        Transform::from_translation(Vec3::new(0.0, 1.18, 0.0)),
        frame_id,
        budgets,
    );

    let pelvis = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.38,
            height: 0.18,
            depth: 0.26,
            radius: 0.04,
            segments: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "pelvis_block",
        pelvis,
        Transform::from_translation(Vec3::new(0.0, 0.90, 0.0)),
        frame_id,
        budgets,
    );

    // Layered beveled chest armor + back thruster pack
    let chest = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.56,
            height: 0.42,
            depth: 0.34,
            radius: 0.065,
            segments: 4,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "chest_armor_shell",
        chest,
        Transform::from_translation(Vec3::new(0.0, 1.38, 0.02)),
        armor_id,
        budgets,
    );

    let core_ring = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.085,
            minor_radius: 0.018,
            major_segments: 32,
            minor_segments: 14,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "core_bezel",
        core_ring,
        Transform::from_euler_deg(
            Vec3::new(0.0, 1.40, 0.19),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        frame_id,
        budgets,
    );
    let core_orb = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.068,
            subdivisions: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "reactor_core",
        core_orb,
        Transform::from_translation(Vec3::new(0.0, 1.40, 0.185)),
        led_id,
        budgets,
    );

    // Sensor head module with glowing optic slit & twin antennae
    let head_pod = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.24,
            height: 0.20,
            depth: 0.26,
            radius: 0.045,
            segments: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "robot_head",
        head_pod,
        Transform::from_translation(Vec3::new(0.0, 1.74, 0.02)),
        armor_id,
        budgets,
    );

    let optic_bar = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.18,
            height: 0.042,
            depth: 0.04,
            radius: 0.01,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "optic_visor",
        optic_bar,
        Transform::from_translation(Vec3::new(0.0, 1.75, 0.142)),
        led_id,
        budgets,
    );

    // 2. Instanced Articulated Joint Gimbals (shoulders, elbows, hips, knees, ankles = 10x)
    let joint = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.072,
            height: 0.13,
            segments: 28,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let joint_oid = add_obj(
        &mut scene,
        "articulated_joints",
        joint,
        Transform::IDENTITY,
        frame_id,
        budgets,
    );
    let mut joint_tfs = Vec::new();
    for sign in [-1.0_f32, 1.0] {
        for &(x, y, z) in &[
            (0.36, 1.46, 0.0),  // shoulder
            (0.41, 1.10, 0.02), // elbow
            (0.18, 0.86, 0.0),  // hip
            (0.20, 0.48, 0.04), // knee
            (0.20, 0.12, 0.0),  // ankle
        ] {
            joint_tfs.push(Transform::from_euler_deg(
                Vec3::new(sign * x, y, z),
                Vec3::new(0.0, 0.0, 90.0),
                Vec3::ONE,
            ));
        }
    }
    scene.objects.get_mut(&joint_oid).unwrap().instances = joint_tfs;

    // 3. Instanced Hydraulic Pistons (chrome rods + dark cylinders linking torso-pelvis, thighs, forearms = 12x)
    let piston_rod = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.018,
            height: 0.30,
            segments: 18,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let piston_oid = add_obj(
        &mut scene,
        "hydraulic_piston_rods",
        piston_rod,
        Transform::IDENTITY,
        chrome_id,
        budgets,
    );
    let mut p_tfs = Vec::new();
    for sign in [-1.0_f32, 1.0] {
        // Waist stabilizers
        p_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.15, 1.06, 0.07),
            Vec3::new(8.0, 0.0, sign * 12.0),
            Vec3::ONE,
        ));
        p_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.15, 1.06, -0.07),
            Vec3::new(-8.0, 0.0, sign * 12.0),
            Vec3::ONE,
        ));
        // Leg hydraulic struts
        p_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.27, 0.67, -0.04),
            Vec3::new(6.0, 0.0, 0.0),
            Vec3::ONE,
        ));
        p_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.27, 0.30, -0.05),
            Vec3::new(-6.0, 0.0, 0.0),
            Vec3::ONE,
        ));
        // Arm actuators
        p_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.46, 1.28, -0.03),
            Vec3::new(0.0, 0.0, -sign * 6.0),
            Vec3::ONE,
        ));
        p_tfs.push(Transform::from_euler_deg(
            Vec3::new(sign * 0.45, 0.94, 0.02),
            Vec3::new(12.0, 0.0, 0.0),
            Vec3::ONE,
        ));
    }
    scene.objects.get_mut(&piston_oid).unwrap().instances = p_tfs;

    // 4. Layered Limb Armor Shells + Curved Rubber Power Cables + 3-Finger Mechanical Grippers
    for sign in [-1.0_f32, 1.0] {
        // Shoulder armor guard, upper arm, forearm
        let sh_arm = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.18,
                height: 0.22,
                depth: 0.24,
                radius: 0.04,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "sh_armor_l"
            } else {
                "sh_armor_r"
            },
            sh_arm,
            Transform::from_translation(Vec3::new(sign * 0.41, 1.48, 0.0)),
            armor_id,
            budgets,
        );

        let thigh = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.17,
                height: 0.34,
                depth: 0.20,
                radius: 0.04,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "thigh_armor_l"
            } else {
                "thigh_armor_r"
            },
            thigh,
            Transform::from_translation(Vec3::new(sign * 0.19, 0.67, 0.02)),
            armor_id,
            budgets,
        );

        let shin = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.16,
                height: 0.36,
                depth: 0.21,
                radius: 0.035,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "shin_armor_l"
            } else {
                "shin_armor_r"
            },
            shin,
            Transform::from_translation(Vec3::new(sign * 0.20, 0.30, 0.01)),
            armor_id,
            budgets,
        );

        let foot = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.21,
                height: 0.09,
                depth: 0.32,
                radius: 0.025,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "foot_l" } else { "foot_r" },
            foot,
            Transform::from_translation(Vec3::new(sign * 0.20, 0.045, 0.05)),
            frame_id,
            budgets,
        );

        let forearm = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.13,
                height: 0.30,
                depth: 0.15,
                radius: 0.03,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "forearm_l" } else { "forearm_r" },
            forearm,
            Transform::from_translation(Vec3::new(sign * 0.41, 0.94, 0.05)),
            armor_id,
            budgets,
        );

        // Articulated 3-finger + thumb mechanical claw gripper
        let mut grip = Vec::new();
        for f in 0..3 {
            let fz = -0.035 + f as f32 * 0.035;
            let fc = Curve3D::CatmullRom {
                points: vec![
                    Vec3::new(sign * 0.41, 0.78, 0.06 + fz),
                    Vec3::new(sign * 0.42, 0.71, 0.07 + fz),
                    Vec3::new(sign * 0.38, 0.66, 0.07 + fz),
                ],
                closed: false,
                tension: 0.25,
            };
            grip.push(tube_along_curve(&fc, 0.012, 10, 0.008, true, budgets).unwrap());
        }
        let th_c = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.37, 0.78, 0.11),
                Vec3::new(sign * 0.34, 0.73, 0.13),
                Vec3::new(sign * 0.35, 0.69, 0.11),
            ],
            closed: false,
            tension: 0.25,
        };
        grip.push(tube_along_curve(&th_c, 0.013, 10, 0.008, true, budgets).unwrap());
        let grefs: Vec<&EditableMesh> = grip.iter().collect();
        add_obj(
            &mut scene,
            if sign < 0.0 { "gripper_l" } else { "gripper_r" },
            join_meshes(&grefs),
            Transform::IDENTITY,
            frame_id,
            budgets,
        );

        // Flexible rubber hydraulic cables looping from torso to shoulder & hip
        let cable_top = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.18, 1.56, -0.14),
                Vec3::new(sign * 0.32, 1.62, -0.17),
                Vec3::new(sign * 0.44, 1.46, -0.11),
                Vec3::new(sign * 0.42, 1.18, -0.09),
            ],
            closed: false,
            tension: 0.25,
        };
        let c1 = tube_along_curve(&cable_top, 0.016, 10, 0.012, true, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "cable_upper_l"
            } else {
                "cable_upper_r"
            },
            c1,
            Transform::IDENTITY,
            rubber_id,
            budgets,
        );

        let cable_low = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sign * 0.14, 0.94, -0.12),
                Vec3::new(sign * 0.28, 0.78, -0.16),
                Vec3::new(sign * 0.25, 0.52, -0.12),
            ],
            closed: false,
            tension: 0.25,
        };
        let c2 = tube_along_curve(&cable_low, 0.015, 10, 0.012, true, budgets).unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "cable_lower_l"
            } else {
                "cable_lower_r"
            },
            c2,
            Transform::IDENTITY,
            rubber_id,
            budgets,
        );
    }

    // 5. Instanced Armor Fastener Bolts across chest, legs, & shoulders (32x)
    let rivet = generate_primitive(
        &PrimitiveSpec::Prism {
            sides: 6,
            radius: 0.013,
            height: 0.016,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let rivet_oid = add_obj(
        &mut scene,
        "robot_fasteners",
        rivet,
        Transform::IDENTITY,
        chrome_id,
        budgets,
    );
    let mut r_tfs = Vec::new();
    for sign in [-1.0_f32, 1.0] {
        for &(x, y, z) in &[
            (0.20, 1.52, 0.19),
            (0.20, 1.24, 0.19),
            (0.24, 1.38, 0.19),
            (0.20, 0.78, 0.12),
            (0.20, 0.56, 0.12),
            (0.20, 0.42, 0.12),
            (0.20, 0.18, 0.12),
            (0.41, 1.04, 0.13),
        ] {
            r_tfs.push(Transform::from_euler_deg(
                Vec3::new(sign * x, y, z),
                Vec3::new(90.0, 0.0, 0.0),
                Vec3::ONE,
            ));
            r_tfs.push(Transform::from_euler_deg(
                Vec3::new(sign * x, y, -z),
                Vec3::new(90.0, 0.0, 0.0),
                Vec3::ONE,
            ));
        }
    }
    scene.objects.get_mut(&rivet_oid).unwrap().instances = r_tfs;

    let desc = StressAssetDescriptor {
        id: "04_mechanical_robot".into(),
        title: "Detailed Mechanical Industrial Robot".into(),
        target_tri_min: 20_000,
        target_tri_max: 50_000,
        hero_eye: Vec3::new(1.55, 1.25, 2.45),
        hero_target: Vec3::new(0.0, 0.95, 0.0),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.55, 1.48, 0.85),
        closeup_target: Vec3::new(0.05, 1.42, 0.05),
        closeup_fov_deg: 36.0,
        secondary_views: vec![],
        generation_commands: vec![
            "rounded_cube(pelvis, chest armor, head, shoulder/thigh/shin/forearm shells, feet)".into(),
            "instanced articulated_joints (10x), hydraulic_piston_rods (12x), robot_fasteners (32x)".into(),
            "tube_along_curve(4 rubber hydraulic cables + 8 mechanical gripper claws)".into(),
            "procedural SurfaceScratches weathered hazard-yellow composite + brushed steel + cyan reactor core".into(),
        ],
        workarounds_and_notes: vec![
            "Heavy use of GPU instancing keeps 54 repeated joints/pistons/bolts to 3 draw calls.".into(),
        ],
    };
    (scene, desc)
}

// =================================================================================================
// ASSET 05: Realistic Sports Car (target 30,000–70,000 tris)
// =================================================================================================
pub fn build_asset_05_sports_car(budgets: &ResourceBudgets) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("05_sports_car");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    scene.environment.sky_zenith = LinearColor::from_hex("#141926").unwrap();
    scene.environment.sky_horizon = LinearColor::from_hex("#354057").unwrap();
    scene.environment.intensity = 1.35;
    add_backdrop_disk(&mut scene, 0.0, 6.5, "#191D24", 0.32, budgets);

    // Deep metallic crimson automotive paint with crisp clearcoat
    let mut paint = MaterialDefinition::new("automotive_crimson_paint");
    paint.base_color = LinearColor::from_hex("#9E1122").unwrap();
    paint.metallic = 0.72;
    paint.roughness = 0.16;
    paint.extensions.clearcoat = 1.0;
    paint.extensions.clearcoat_roughness = 0.04;
    let paint_id = scene.materials.insert_definition(paint);

    let mut carbon = build_preset_material(MaterialPresetKind::BrushedSteel);
    attach_procedural_maps(
        &mut scene,
        &mut carbon,
        ProceduralTextureKind::FabricWeave,
        36.0,
        501,
        1.4,
        LinearColor::from_hex("#14171D").unwrap(),
        LinearColor::from_hex("#242A33").unwrap(),
        256,
        budgets,
    );
    carbon.metallic = 0.25;
    carbon.roughness = 0.26;
    carbon.extensions.clearcoat = 0.85;
    let carbon_id = scene.materials.insert_definition(carbon);

    let mut glass = build_preset_material(MaterialPresetKind::Glass);
    glass.base_color = LinearColor::from_hex("#1B2838").unwrap();
    glass.opacity = 0.42;
    glass.roughness = 0.04;
    glass.alpha_mode = AlphaMode::Blend;
    glass.extensions.transmission = 0.75;
    let glass_id = scene.materials.insert_definition(glass);

    let mut rubber = build_preset_material(MaterialPresetKind::Rubber);
    rubber.base_color = LinearColor::from_hex("#15171A").unwrap();
    rubber.roughness = 0.82;
    let rubber_id = scene.materials.insert_definition(rubber);

    let mut alloy = build_preset_material(MaterialPresetKind::PolishedSteel);
    alloy.roughness = 0.12;
    let alloy_id = scene.materials.insert_definition(alloy);

    let mut caliper_red = MaterialDefinition::new("brake_caliper");
    caliper_red.base_color = LinearColor::from_hex("#D62828").unwrap();
    caliper_red.metallic = 0.35;
    caliper_red.roughness = 0.25;
    let caliper_id = scene.materials.insert_definition(caliper_red);

    let mut headlight = MaterialDefinition::new("led_headlight");
    headlight.base_color = LinearColor::from_hex("#F0F8FF").unwrap();
    headlight.emissive = LinearColor::from_hex("#DCEEFF").unwrap();
    headlight.emissive_strength = 4.5;
    let head_led_id = scene.materials.insert_definition(headlight);

    let mut taillight = MaterialDefinition::new("led_taillight");
    taillight.base_color = LinearColor::from_hex("#FF1E2D").unwrap();
    taillight.emissive = LinearColor::from_hex("#FF1020").unwrap();
    taillight.emissive_strength = 4.2;
    let tail_led_id = scene.materials.insert_definition(taillight);

    let mut interior = build_preset_material(MaterialPresetKind::Leather);
    interior.base_color = LinearColor::from_hex("#23252C").unwrap();
    let interior_id = scene.materials.insert_definition(interior);

    // 1. Continuous Aerodynamic Sculpted Sports Car Body (Z = +2.25 front nose -> -2.25 rear tail)
    // High-resolution smooth parametric surface with wheel arch reliefs, sculpted hood intake,
    // side air scoops, and fastback rear haunches.
    let car_body = build_parametric_surface(
        96,
        72,
        true,
        true,
        "car_body",
        |u, v| {
            // v = 0 -> rear (-2.20), v = 1 -> front (+2.20); reverse u so du x dv points outward (+Y at top)
            let z = -2.20 + v * 4.40;
            let a = (1.0 - u) * TAU; // 0 = top centerline, 3PI/2 = -X, PI = underbody, PI/2 = +X
            let sx = a.sin();
            let cy = a.cos();

            // Aerodynamic width profile: wide muscular rear haunches, tapered nose
            let nose_taper = 1.0 - ((v - 0.78) / 0.22).clamp(0.0, 1.0).powf(1.8) * 0.22;
            let tail_taper = 1.0 - ((0.14 - v) / 0.14).clamp(0.0, 1.0).powf(1.6) * 0.10;
            let waist_pinch = 1.0 - (-(v - 0.48).powi(2) / 0.035).exp() * 0.065;
            let half_w = 0.96 * nose_taper * tail_taper * waist_pinch;

            // Longitudinal beltline height profile (low wedge nose, tall cabin deck, muscular rear deck)
            let hood_h = 0.66 - ((v - 0.62) / 0.38).clamp(0.0, 1.0).powf(1.35) * 0.28;
            let rear_deck = 0.76 + (-(v - 0.18).powi(2) / 0.05).exp() * 0.06;
            let top_y = if v > 0.55 {
                hood_h
            } else {
                rear_deck * (1.0 - ((v - 0.30) / 0.25).clamp(0.0, 1.0) * 0.12)
            };
            let bot_y = 0.16;

            // Muscular fender arch bulges over front (z=+1.35) and rear (z=-1.30) axles
            let front_arch = (-(z - 1.35).powi(2) / 0.14).exp();
            let rear_arch = (-(z + 1.30).powi(2) / 0.17).exp();
            let fender_swell = (front_arch * 0.055 + rear_arch * 0.085) * sx.abs().powf(1.4);

            // Side air intake scoop behind doors
            let side_scoop = (-(z + 0.42).powi(2) / 0.08).exp()
                * (-(cy + 0.10).powi(2) / 0.18).exp()
                * sx.abs().powf(2.0);

            // Panel seam crease lines along hood & doors
            let seam =
                ((-(z - 0.72).abs() * 45.0).exp() + (-(z + 0.58).abs() * 45.0).exp()) * 0.008;

            // Wheel arch lower cutout relief so tires sit neatly inside fenders
            let arch_cut_f = ((0.40 - (z - 1.35).abs()).max(0.0) / 0.40).powf(0.7);
            let arch_cut_r = ((0.43 - (z + 1.30).abs()).max(0.0) / 0.43).powf(0.7);
            let arch_lift = (arch_cut_f.max(arch_cut_r)) * (-cy).clamp(0.0, 1.0) * 0.26 * sx.abs();

            let mut x = sx * (half_w + fender_swell - side_scoop * 0.10);
            let mid_y = 0.5 * (top_y + bot_y);
            let rad_y = 0.5 * (top_y - bot_y);
            let mut y = mid_y + cy * rad_y + fender_swell * 0.45 * cy.max(0.0) + arch_lift - seam;

            // Subtle central hood character crease
            if v > 0.60 && cy > 0.4 {
                y += (-(sx.abs() - 0.35).powi(2) / 0.025).exp() * 0.022;
            }
            // Flatten underbody floor cleanly
            if cy < -0.55 {
                y = bot_y + arch_lift * 0.5;
            }
            x *= 1.0 - seam * 0.5;
            Vec3::new(x, y, z)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "car_body_shell",
        car_body,
        Transform::IDENTITY,
        paint_id,
        budgets,
    );

    // 2. Wrap-Around Aerodynamic Glass Cabin Greenhouse + Roof Arch + Side Mirrors
    let greenhouse = build_parametric_surface(
        48,
        32,
        false,
        false,
        "cabin_glass",
        |u, v| {
            // Open dome arch from -PI/2 (-X) over 0 (+Y top) to +PI/2 (+X) — zero pole pinch or collapsed under-faces.
            let a = (0.5 - u) * PI;
            let z = -1.25 + v * 2.15; // rear fastback to windshield base
            let arch = 0.08 + 0.92 * (v * PI).sin().max(0.0).powf(0.65);
            let w = 0.72 * arch * (1.0 - (v - 0.5).abs() * 0.25);
            let h = 0.68 + arch * 0.47;
            let sy = a.cos().max(0.0);
            Vec3::new(a.sin() * w * (1.0 - sy * 0.22), 0.66 + sy * (h - 0.66), z)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "cabin_greenhouse_glass",
        greenhouse,
        Transform::IDENTITY,
        glass_id,
        budgets,
    );

    // Painted roof canopy cap over the greenhouse
    let roof = build_parametric_surface(
        28,
        24,
        false,
        false,
        "roof_panel",
        |u, v| {
            let x = (u - 0.5) * 1.06 * (1.0 - (v - 0.5).abs() * 0.22);
            let z = -0.82 + v * 1.12;
            let dome = (1.0 - (u - 0.5).abs() * 1.8).clamp(0.0, 1.0) * 0.045;
            let slope = 1.14 - ((v - 0.55).abs() * 0.14);
            Vec3::new(x, slope + dome, z)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    add_obj(
        &mut scene,
        "roof_canopy",
        roof,
        Transform::IDENTITY,
        carbon_id,
        budgets,
    );

    // Basic visible interior (2 bucket seats, dashboard, steering wheel)
    for sign in [-1.0_f32, 1.0] {
        let seat = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.42,
                height: 0.48,
                depth: 0.14,
                radius: 0.04,
                segments: 2,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "seat_l" } else { "seat_r" },
            seat,
            Transform::from_euler_deg(
                Vec3::new(sign * 0.32, 0.72, -0.25),
                Vec3::new(-18.0, 0.0, 0.0),
                Vec3::ONE,
            ),
            interior_id,
            budgets,
        );
    }
    let wheel_steer = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.14,
            minor_radius: 0.02,
            major_segments: 24,
            minor_segments: 10,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "steering_wheel",
        wheel_steer,
        Transform::from_euler_deg(
            Vec3::new(-0.32, 0.78, 0.32),
            Vec3::new(68.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        rubber_id,
        budgets,
    );

    // Carbon front splitter, rear diffuser, rear GT wing spoiler, side mirrors, headlights, taillight bar
    let splitter = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 1.84,
            height: 0.055,
            depth: 0.45,
            radius: 0.015,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "front_splitter",
        splitter,
        Transform::from_translation(Vec3::new(0.0, 0.15, 2.06)),
        carbon_id,
        budgets,
    );

    let diffuser = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 1.72,
            height: 0.16,
            depth: 0.36,
            radius: 0.02,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "rear_diffuser",
        diffuser,
        Transform::from_translation(Vec3::new(0.0, 0.22, -2.06)),
        carbon_id,
        budgets,
    );

    // Aerodynamic rear spoiler wing + twin pylons
    let wing = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 1.78,
            height: 0.045,
            depth: 0.26,
            radius: 0.016,
            segments: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "rear_gt_wing",
        wing,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.96, -2.05),
            Vec3::new(8.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        carbon_id,
        budgets,
    );

    for sign in [-1.0_f32, 1.0] {
        // Wing pylon
        let pylon = generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.035,
                height: 0.22,
                depth: 0.16,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "pylon_l" } else { "pylon_r" },
            pylon,
            Transform::from_translation(Vec3::new(sign * 0.45, 0.85, -2.02)),
            carbon_id,
            budgets,
        );

        // Aerodynamic side mirror
        let mirror = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.18,
                height: 0.085,
                depth: 0.13,
                radius: 0.032,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "mirror_l" } else { "mirror_r" },
            mirror,
            Transform::from_translation(Vec3::new(sign * 0.96, 0.78, 0.42)),
            paint_id,
            budgets,
        );

        // Sharp LED headlight strip
        let hl = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 0.34,
                height: 0.055,
                depth: 0.18,
                radius: 0.018,
                segments: 2,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 {
                "headlight_l"
            } else {
                "headlight_r"
            },
            hl,
            Transform::from_euler_deg(
                Vec3::new(sign * 0.62, 0.53, 2.00),
                Vec3::new(14.0, -sign * 22.0, 0.0),
                Vec3::ONE,
            ),
            head_led_id,
            budgets,
        );

        // Twin chrome exhaust tips
        let exh = generate_primitive(
            &PrimitiveSpec::Tube {
                outer_radius: 0.052,
                inner_radius: 0.040,
                height: 0.18,
                segments: 20,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sign < 0.0 { "exhaust_l" } else { "exhaust_r" },
            exh,
            Transform::from_euler_deg(
                Vec3::new(sign * 0.42, 0.22, -2.22),
                Vec3::new(90.0, 0.0, 0.0),
                Vec3::ONE,
            ),
            alloy_id,
            budgets,
        );
    }
    // Full-width glowing rear LED taillight bar
    let tailbar = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 1.56,
            height: 0.048,
            depth: 0.08,
            radius: 0.014,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "rear_taillight_bar",
        tailbar,
        Transform::from_translation(Vec3::new(0.0, 0.66, -2.18)),
        tail_led_id,
        budgets,
    );

    // 3. Detailed Instanced Wheels (4x): Ribbed Rubber Tire Tread + 10-Spoke Alloy Rim + Brake Disc + Red Caliper
    let tire = build_parametric_surface(
        48,
        24,
        true,
        false,
        "tire_tread",
        |u, v| {
            let a = u * TAU;
            let b = v * TAU;
            let major = 0.255;
            let minor = 0.115;
            // Ribbed radial & circumferential tread grooves along outer contact patch
            let outer = b.cos().max(0.0).powf(2.0);
            let tread = ((a * 36.0).sin() * 0.005 + (b * 8.0).sin() * 0.004) * outer;
            let r = major + (minor + tread) * b.cos();
            let width_scale = 1.15;
            Vec3::new(minor * b.sin() * width_scale, a.sin() * r, a.cos() * r)
        },
        |_, _| [1.0, 1.0, 1.0, 1.0],
    );
    let wheel_positions = [
        Transform::from_translation(Vec3::new(-0.90, 0.37, 1.35)),
        Transform::from_translation(Vec3::new(0.90, 0.37, 1.35)),
        Transform::from_translation(Vec3::new(-0.92, 0.38, -1.30)),
        Transform::from_translation(Vec3::new(0.92, 0.38, -1.30)),
    ];
    let tire_oid = add_obj(
        &mut scene,
        "treaded_tires",
        tire,
        Transform::IDENTITY,
        rubber_id,
        budgets,
    );
    scene.objects.get_mut(&tire_oid).unwrap().instances = wheel_positions.to_vec();

    // 10-spoke alloy wheel hub + spokes + rim barrel merged into one instanced wheel mesh
    let mut rim_parts = Vec::new();
    rim_parts.push(
        generate_primitive(
            &PrimitiveSpec::Tube {
                outer_radius: 0.245,
                inner_radius: 0.215,
                height: 0.22,
                segments: 32,
            },
            &PrimitiveOptions {
                transform: Transform::from_euler_deg(
                    Vec3::ZERO,
                    Vec3::new(0.0, 0.0, 90.0),
                    Vec3::ONE,
                ),
                ..Default::default()
            },
            budgets,
        )
        .unwrap(),
    );
    rim_parts.push(
        generate_primitive(
            &PrimitiveSpec::Cylinder {
                radius: 0.068,
                height: 0.14,
                segments: 20,
                capped: true,
            },
            &PrimitiveOptions {
                transform: Transform::from_euler_deg(
                    Vec3::ZERO,
                    Vec3::new(0.0, 0.0, 90.0),
                    Vec3::ONE,
                ),
                ..Default::default()
            },
            budgets,
        )
        .unwrap(),
    );
    for s in 0..10 {
        let ang = s as f32 * 36.0;
        rim_parts.push(
            generate_primitive(
                &PrimitiveSpec::Box {
                    width: 0.04,
                    height: 0.21,
                    depth: 0.022,
                },
                &PrimitiveOptions {
                    transform: Transform::from_euler_deg(
                        Vec3::new(
                            0.0,
                            (ang.to_radians()).sin() * 0.115,
                            (ang.to_radians()).cos() * 0.115,
                        ),
                        Vec3::new(-ang, 0.0, 0.0),
                        Vec3::ONE,
                    ),
                    ..Default::default()
                },
                budgets,
            )
            .unwrap(),
        );
    }
    let rim_refs: Vec<&EditableMesh> = rim_parts.iter().collect();
    let rim_oid = add_obj(
        &mut scene,
        "alloy_wheel_rims",
        join_meshes(&rim_refs),
        Transform::IDENTITY,
        alloy_id,
        budgets,
    );
    scene.objects.get_mut(&rim_oid).unwrap().instances = wheel_positions.to_vec();

    // Instanced red brake calipers behind spokes
    let cal = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.08,
            height: 0.14,
            depth: 0.09,
            radius: 0.02,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let cal_oid = add_obj(
        &mut scene,
        "brake_calipers",
        cal,
        Transform::IDENTITY,
        caliper_id,
        budgets,
    );
    scene.objects.get_mut(&cal_oid).unwrap().instances = wheel_positions
        .iter()
        .map(|t| Transform::from_translation(t.translation + Vec3::new(0.0, 0.06, -0.11)))
        .collect();

    let desc = StressAssetDescriptor {
        id: "05_sports_car".into(),
        title: "Realistic Sports Car".into(),
        target_tri_min: 30_000,
        target_tri_max: 70_000,
        hero_eye: Vec3::new(3.25, 1.35, 3.85),
        hero_target: Vec3::new(0.0, 0.52, 0.05),
        hero_fov_deg: 36.0,
        closeup_eye: Vec3::new(2.05, 0.56, 2.25),
        closeup_target: Vec3::new(0.82, 0.42, 1.35),
        closeup_fov_deg: 34.0,
        secondary_views: vec![(
            "rear_three_quarter".into(),
            Vec3::new(-3.10, 1.28, -3.70),
            Vec3::new(0.0, 0.55, -0.15),
            36.0,
        )],
        generation_commands: vec![
            "build_parametric_surface(96x72 continuous sculpted body with wheel arches, side air scoops, panel creases)".into(),
            "build_parametric_surface(wrap-around clearcoat cabin glass, carbon roof, visible seats & steering wheel)".into(),
            "instanced 4x ribbed treaded tires + 10-spoke alloy rims + red brake calipers".into(),
            "clearcoat metallic crimson automotive paint + carbon weave splitter/diffuser/GT wing + LED lamps".into(),
        ],
        workarounds_and_notes: vec![
            "Uses analytical studio dome IBL rather than loaded showroom HDRI cubemap; curved clearcoat reflections reflect studio softboxes cleanly.".into(),
            "Transparent cabin glass uses alpha-blended Fresnel approximation rather than thick ray-traced glass refraction.".into(),
        ],
    };
    (scene, desc)
}
