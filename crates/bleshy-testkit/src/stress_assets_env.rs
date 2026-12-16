//! Milestone I.5 Artistic Quality Stress-Test Assets 06–10 (Section 3):
//! 06: Detailed Fantasy Medieval Architecture with Instanced Roof Tiles & Lanterns (15k–40k tris)
//! 07: Organic Fantasy Dragon Creature via Unified SDF + Sculpted Wings & Scales (25k–60k tris)
//! 08: Photorealistic Mechanical Wristwatch for Macro Product Inspection (8k–25k tris)
//! 09: Natural Woodland Forest Clearing with Instanced Trees, Foliage, Rocks & Grass
//! 10: Abandoned Futuristic Sci-Fi Corridor with Instanced Bulkheads, Pipes & Multi-Light FX
//!
//! All geometry, textures, materials, and lighting are generated natively by Bleshy.

use crate::stress_assets::{
    StressAssetDescriptor, add_backdrop_disk, add_obj, attach_procedural_maps,
    build_parametric_surface, build_tapered_hair_lock,
};
use bleshy_core::{CancellationToken, ResourceBudgets};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    Axis, Curve3D, PrimitiveSpec, SdfExtractMethod, SdfExtractOptions, SdfNode, bevel_mesh,
    extract_sdf_mesh, generate_primitive, join_meshes, radial_array, smooth_taubin, sweep_profile,
    tube_along_curve,
};
use bleshy_material::{AlphaMode, MaterialDefinition, MaterialPresetKind, build_preset_material};
use bleshy_math::{Aabb, LinearColor, Transform, Vec2, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use bleshy_scene::{Light, LightKind, LightingPreset, Scene};
use bleshy_texture::ProceduralTextureKind;
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::f32::consts::{PI, TAU};

fn hash2(x: f32, z: f32) -> f32 {
    let h = (x * 127.1 + z * 311.7).sin() * 43_758.547;
    h - h.floor()
}

fn value_noise_2d(x: f32, z: f32) -> f32 {
    let ix = x.floor();
    let iz = z.floor();
    let fx = x - ix;
    let fz = z - iz;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uz = fz * fz * (3.0 - 2.0 * fz);
    let a = hash2(ix, iz);
    let b = hash2(ix + 1.0, iz);
    let c = hash2(ix, iz + 1.0);
    let d = hash2(ix + 1.0, iz + 1.0);
    a * (1.0 - ux) * (1.0 - uz) + b * ux * (1.0 - uz) + c * (1.0 - ux) * uz + d * ux * uz
}

fn fbm2(x: f32, z: f32, octaves: usize) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    for _ in 0..octaves {
        sum += amp * value_noise_2d(x * freq, z * freq);
        freq *= 2.05;
        amp *= 0.5;
    }
    sum
}

/// Asset 06: Detailed Fantasy Medieval Building (15,000–40,000 tris target).
/// Uses instanced roof tiles, instanced balcony balusters, carved timber framing, stone arch
/// doorway, mullioned glowing windows, stone stairs, hanging wrought-iron lanterns, and moss.
pub fn build_asset_06_architecture(budgets: &ResourceBudgets) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("06_architecture");
    scene.apply_lighting_preset(LightingPreset::OutdoorDaylight);
    // Warm golden-hour directional sun + lantern point lights
    if let Some(sun) = scene.lights.first_mut() {
        sun.kind = LightKind::Directional {
            direction: normalize_safe(Vec3::new(-0.62, -0.58, -0.52), Vec3::NEG_Y),
        };
        sun.color = LinearColor::rgb(1.0, 0.88, 0.72);
        sun.intensity = 3.2;
    }
    scene.environment.sky_zenith = LinearColor::rgb(0.24, 0.39, 0.64);
    scene.environment.sky_horizon = LinearColor::rgb(0.84, 0.72, 0.56);
    scene.environment.ground_color = LinearColor::rgb(0.18, 0.20, 0.14);

    // Materials with procedural textures & normal maps
    let mut stone_mat = build_preset_material(MaterialPresetKind::Stone);
    stone_mat.name = "medieval_ashlar_stone".into();
    stone_mat.roughness = 0.84;
    stone_mat.uv_scale = Vec2::new(3.0, 2.0);
    attach_procedural_maps(
        &mut scene,
        &mut stone_mat,
        ProceduralTextureKind::Brick,
        6.0,
        601,
        2.4,
        LinearColor::from_hex("#4E4A44").unwrap(),
        LinearColor::from_hex("#878073").unwrap(),
        512,
        budgets,
    );
    let stone_id = scene.materials.insert_definition(stone_mat);

    let mut plaster_mat = MaterialDefinition::new("weathered_lime_plaster");
    plaster_mat.roughness = 0.88;
    plaster_mat.metallic = 0.0;
    attach_procedural_maps(
        &mut scene,
        &mut plaster_mat,
        ProceduralTextureKind::FractalNoise,
        8.0,
        602,
        1.1,
        LinearColor::from_hex("#C2B59B").unwrap(),
        LinearColor::from_hex("#E5DAC5").unwrap(),
        512,
        budgets,
    );
    let plaster_id = scene.materials.insert_definition(plaster_mat);

    let mut timber_mat = build_preset_material(MaterialPresetKind::Wood);
    timber_mat.name = "aged_oak_timber".into();
    timber_mat.roughness = 0.74;
    attach_procedural_maps(
        &mut scene,
        &mut timber_mat,
        ProceduralTextureKind::WoodGrain,
        8.0,
        603,
        1.9,
        LinearColor::from_hex("#2B1B12").unwrap(),
        LinearColor::from_hex("#593A25").unwrap(),
        512,
        budgets,
    );
    let timber_id = scene.materials.insert_definition(timber_mat);

    let mut tile_mat = MaterialDefinition::new("terracotta_slate_tile");
    tile_mat.roughness = 0.68;
    tile_mat.metallic = 0.04;
    attach_procedural_maps(
        &mut scene,
        &mut tile_mat,
        ProceduralTextureKind::Turbulence,
        10.0,
        604,
        1.5,
        LinearColor::from_hex("#692E22").unwrap(),
        LinearColor::from_hex("#9E4A35").unwrap(),
        256,
        budgets,
    );
    let tile_id = scene.materials.insert_definition(tile_mat);

    let mut iron_mat = build_preset_material(MaterialPresetKind::BrushedSteel);
    iron_mat.name = "wrought_iron".into();
    iron_mat.base_color = LinearColor::from_hex("#222428").unwrap();
    iron_mat.metallic = 0.86;
    iron_mat.roughness = 0.48;
    let iron_id = scene.materials.insert_definition(iron_mat);

    let mut glass_glow = MaterialDefinition::new("warm_leaded_window");
    glass_glow.base_color = LinearColor::from_hex("#FFCC70").unwrap();
    glass_glow.emissive = LinearColor::rgb(1.0, 0.72, 0.30);
    glass_glow.emissive_strength = 2.6;
    glass_glow.roughness = 0.14;
    glass_glow.metallic = 0.1;
    let glass_glow_id = scene.materials.insert_definition(glass_glow);

    let mut moss_mat = MaterialDefinition::new("damp_wall_moss");
    moss_mat.roughness = 0.90;
    attach_procedural_maps(
        &mut scene,
        &mut moss_mat,
        ProceduralTextureKind::Voronoi,
        12.0,
        605,
        1.8,
        LinearColor::from_hex("#233A1A").unwrap(),
        LinearColor::from_hex("#4F6E2A").unwrap(),
        256,
        budgets,
    );
    let moss_id = scene.materials.insert_definition(moss_mat);

    let mut ground_mat = MaterialDefinition::new("cobblestone_courtyard");
    ground_mat.roughness = 0.85;
    ground_mat.uv_scale = Vec2::new(6.0, 6.0);
    attach_procedural_maps(
        &mut scene,
        &mut ground_mat,
        ProceduralTextureKind::Voronoi,
        10.0,
        606,
        2.0,
        LinearColor::from_hex("#383934").unwrap(),
        LinearColor::from_hex("#5E5B50").unwrap(),
        512,
        budgets,
    );
    let ground_id = scene.materials.insert_definition(ground_mat);

    // Cobblestone base ground
    let ground = generate_primitive(
        &PrimitiveSpec::Disk {
            radius: 7.5,
            segments: 48,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "courtyard_ground",
        ground,
        Transform::IDENTITY,
        ground_id,
        budgets,
    );

    // 1. Stone ground-floor foundation & walls + corner quoins
    let base_wall = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 4.4,
                height: 2.3,
                depth: 3.6,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.04,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "stone_foundation",
        base_wall,
        Transform::from_translation(Vec3::new(0.0, 1.15, 0.0)),
        stone_id,
        budgets,
    );

    // Stepped stone footing plinth
    let plinth = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 4.72,
                height: 0.42,
                depth: 3.92,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.05,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "stone_plinth",
        plinth,
        Transform::from_translation(Vec3::new(0.0, 0.21, 0.0)),
        stone_id,
        budgets,
    );

    // Corner quoins (instanced stone blocks alternating long/short up all 4 corners)
    let quoin_mesh = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.34,
                height: 0.24,
                depth: 0.34,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.02,
        1,
        budgets,
    )
    .unwrap();
    let mut quoin_insts = Vec::new();
    for sx in [-1.0_f32, 1.0_f32] {
        for sz in [-1.0_f32, 1.0_f32] {
            for row in 0..8 {
                let y = 0.50 + row as f32 * 0.24;
                let s_x = if row % 2 == 0 { 1.35 } else { 0.95 };
                let s_z = if row % 2 == 0 { 0.95 } else { 1.35 };
                quoin_insts.push(Transform::from_euler_deg(
                    Vec3::new(sx * 2.15, y, sz * 1.75),
                    Vec3::ZERO,
                    Vec3::new(s_x, 1.0, s_z),
                ));
            }
        }
    }
    let quoin_oid = add_obj(
        &mut scene,
        "corner_quoins",
        quoin_mesh,
        Transform::IDENTITY,
        stone_id,
        budgets,
    );
    scene.objects.get_mut(&quoin_oid).unwrap().instances = quoin_insts;

    // 2. Upper jettied overhanging half-timbered plaster story + gable peaks
    let upper_wall = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 4.86,
                height: 2.25,
                depth: 4.06,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.03,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "upper_plaster_story",
        upper_wall,
        Transform::from_translation(Vec3::new(0.0, 3.42, 0.0)),
        plaster_id,
        budgets,
    );

    // Triangular gable walls (front +Z and rear -Z)
    let mut gable_parts = Vec::new();
    for sz in [-1.0_f32, 1.0_f32] {
        let mut g = EditableMesh::empty();
        let hw = 2.42;
        let y0 = 4.52;
        let y1 = 6.75;
        let z0 = sz * 2.02;
        let z1 = sz * 1.80;
        let v0 = g.add_vertex(EditVertex::new(Vec3::new(-hw, y0, z0)).with_uv(Vec2::new(0.0, 0.0)));
        let v1 = g.add_vertex(EditVertex::new(Vec3::new(hw, y0, z0)).with_uv(Vec2::new(1.0, 0.0)));
        let v2 = g.add_vertex(EditVertex::new(Vec3::new(0.0, y1, z0)).with_uv(Vec2::new(0.5, 1.0)));
        let v3 = g.add_vertex(EditVertex::new(Vec3::new(-hw, y0, z1)).with_uv(Vec2::new(0.0, 0.0)));
        let v4 = g.add_vertex(EditVertex::new(Vec3::new(hw, y0, z1)).with_uv(Vec2::new(1.0, 0.0)));
        let v5 = g.add_vertex(EditVertex::new(Vec3::new(0.0, y1, z1)).with_uv(Vec2::new(0.5, 1.0)));
        if sz > 0.0 {
            g.add_face(EditFace::new(vec![v0, v1, v2]).with_region("gable"));
            g.add_face(EditFace::new(vec![v4, v3, v5]).with_region("gable"));
            g.add_face(EditFace::new(vec![v1, v4, v5, v2]).with_region("gable"));
            g.add_face(EditFace::new(vec![v3, v0, v2, v5]).with_region("gable"));
        } else {
            g.add_face(EditFace::new(vec![v1, v0, v2]).with_region("gable"));
            g.add_face(EditFace::new(vec![v3, v4, v5]).with_region("gable"));
            g.add_face(EditFace::new(vec![v4, v1, v2, v5]).with_region("gable"));
            g.add_face(EditFace::new(vec![v0, v3, v5, v2]).with_region("gable"));
        }
        gable_parts.push(g);
    }
    let gable_refs: Vec<&EditableMesh> = gable_parts.iter().collect();
    add_obj(
        &mut scene,
        "gable_walls",
        join_meshes(&gable_refs),
        Transform::IDENTITY,
        plaster_id,
        budgets,
    );

    // 3. Structural oak timber beams, horizontal sill/plate bands, corbel brackets, & X-braces
    let mut beams = Vec::new();
    let mut push_beam = |pos: Vec3, size: Vec3, rot_deg: Vec3| {
        beams.push(
            generate_primitive(
                &PrimitiveSpec::Box {
                    width: size.x,
                    height: size.y,
                    depth: size.z,
                },
                &PrimitiveOptions {
                    transform: Transform::from_euler_deg(pos, rot_deg, Vec3::ONE),
                    ..Default::default()
                },
                budgets,
            )
            .unwrap(),
        );
    };
    // Jetty sill beams all around y=2.34 and eave beams y=4.52
    for y in [2.34_f32, 3.45, 4.52] {
        for sz in [-2.06_f32, 2.06] {
            push_beam(
                Vec3::new(0.0, y, sz),
                Vec3::new(5.06, 0.16, 0.16),
                Vec3::ZERO,
            );
        }
        for sx in [-2.46_f32, 2.46] {
            push_beam(
                Vec3::new(sx, y, 0.0),
                Vec3::new(0.16, 0.16, 4.24),
                Vec3::ZERO,
            );
        }
    }
    // Vertical posts on front/back and sides
    for &x in &[-2.44_f32, -1.22, 0.0, 1.22, 2.44] {
        for sz in [-2.06_f32, 2.06] {
            push_beam(
                Vec3::new(x, 3.44, sz),
                Vec3::new(0.15, 2.30, 0.15),
                Vec3::ZERO,
            );
        }
    }
    for &z in &[-1.34_f32, 0.0, 1.34] {
        for sx in [-2.46_f32, 2.46] {
            push_beam(
                Vec3::new(sx, 3.44, z),
                Vec3::new(0.15, 2.30, 0.15),
                Vec3::ZERO,
            );
        }
    }
    // Diagonal medieval timber braces on corners & gables
    for sz in [-2.06_f32, 2.06] {
        for sx in [-1.83_f32, 1.83] {
            let sign = sx.signum();
            push_beam(
                Vec3::new(sx, 3.44, sz),
                Vec3::new(0.12, 2.38, 0.13),
                Vec3::new(0.0, 0.0, sign * 28.0),
            );
        }
        // Gable king-post and collar tie
        push_beam(
            Vec3::new(0.0, 5.55, sz),
            Vec3::new(0.16, 2.15, 0.16),
            Vec3::ZERO,
        );
        push_beam(
            Vec3::new(0.0, 5.45, sz),
            Vec3::new(2.70, 0.14, 0.16),
            Vec3::ZERO,
        );
    }
    // Carved jetty corbels supporting upper story
    for &x in &[-2.10_f32, -1.05, 0.0, 1.05, 2.10] {
        for sz in [-1.88_f32, 1.88] {
            push_beam(
                Vec3::new(x, 2.14, sz),
                Vec3::new(0.14, 0.34, 0.28),
                Vec3::new(sz.signum() * -18.0, 0.0, 0.0),
            );
        }
    }
    // Ornate gable bargeboards along steep roof pitch
    let pitch_deg = 42.5_f32;
    for sz in [-2.42_f32, 2.42] {
        for sx in [-1.0_f32, 1.0] {
            push_beam(
                Vec3::new(sx * 1.48, 5.42, sz),
                Vec3::new(3.98, 0.20, 0.14),
                Vec3::new(0.0, 0.0, -sx * pitch_deg),
            );
        }
    }
    // Roof ridge beam & wooden roof backing deck (prevents gaps between tiles)
    push_beam(
        Vec3::new(0.0, 6.82, 0.0),
        Vec3::new(0.24, 0.24, 5.08),
        Vec3::ZERO,
    );
    for sx in [-1.0_f32, 1.0] {
        push_beam(
            Vec3::new(sx * 1.48, 5.36, 0.0),
            Vec3::new(3.92, 0.10, 4.90),
            Vec3::new(0.0, 0.0, -sx * pitch_deg),
        );
    }
    let beam_refs: Vec<&EditableMesh> = beams.iter().collect();
    add_obj(
        &mut scene,
        "oak_timber_framing",
        join_meshes(&beam_refs),
        Transform::IDENTITY,
        timber_id,
        budgets,
    );

    // 4. Instanced curved terracotta roof tiles (360 overlapping curved tiles across both slopes!)
    let single_tile = build_parametric_surface(
        8,
        4,
        false,
        false,
        "roof_tile",
        |u, v| {
            let x = (u - 0.5) * 0.26;
            let z = (v - 0.5) * 0.34;
            let arch = (u * PI).sin() * 0.042 + v * 0.015;
            Vec3::new(x, arch, z)
        },
        |u, v| [0.85 + 0.15 * u, 0.80 + 0.15 * v, 0.78, 1.0],
    );
    let mut rng = ChaCha8Rng::seed_from_u64(6060);
    let mut tile_insts = Vec::new();
    let pitch_rad = pitch_deg.to_radians();
    for sx in [-1.0_f32, 1.0] {
        for row in 0..12 {
            let s = 0.20 + row as f32 * 0.31; // along slope from eave to ridge
            let dist_from_ridge = 3.75 - s;
            let x = sx * (dist_from_ridge * pitch_rad.cos() + 0.08);
            let y = 6.76 - dist_from_ridge * pitch_rad.sin() + 0.08;
            let cols = 16;
            for col in 0..cols {
                let z = -2.28 + (col as f32 + if row % 2 == 1 { 0.45 } else { 0.0 }) * 0.30;
                if z.abs() > 2.40 {
                    continue;
                }
                let jitter_rot = rng.random_range(-2.2..2.2);
                let jitter_y = rng.random_range(-0.008..0.008);
                tile_insts.push(Transform::from_euler_deg(
                    Vec3::new(x, y + jitter_y, z),
                    Vec3::new(jitter_rot, 90.0, -sx * (pitch_deg + 4.0)),
                    Vec3::ONE,
                ));
            }
        }
    }
    let tile_oid = add_obj(
        &mut scene,
        "instanced_roof_tiles",
        single_tile,
        Transform::IDENTITY,
        tile_id,
        budgets,
    );
    scene.objects.get_mut(&tile_oid).unwrap().instances = tile_insts;

    // 5. Stone chimney stack rising through right roof pitch
    let chimney = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.72,
                height: 2.8,
                depth: 0.72,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.03,
        1,
        budgets,
    )
    .unwrap();
    let chimney_cap = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.88,
                height: 0.16,
                depth: 0.88,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.02,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "stone_chimney",
        chimney,
        Transform::from_translation(Vec3::new(1.38, 6.20, -0.82)),
        stone_id,
        budgets,
    );
    add_obj(
        &mut scene,
        "chimney_crown",
        chimney_cap,
        Transform::from_translation(Vec3::new(1.38, 7.64, -0.82)),
        stone_id,
        budgets,
    );

    // 6. Arched oak front door + stone arch surround + stone steps + iron strap hinges
    let arch_pts: Vec<Vec3> = (0..=14)
        .map(|i| {
            let a = (i as f32 / 14.0) * PI;
            Vec3::new(0.56 * a.cos(), 1.48 + 0.46 * a.sin(), 1.84)
        })
        .collect();
    let arch_curve = Curve3D::CatmullRom {
        points: arch_pts,
        closed: false,
        tension: 0.1,
    };
    let door_arch = sweep_profile(
        &arch_curve,
        &[
            Vec2::new(-0.14, -0.14),
            Vec2::new(0.14, -0.14),
            Vec2::new(0.14, 0.14),
            Vec2::new(-0.14, 0.14),
        ],
        0.015,
        true,
        true,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "door_stone_arch",
        door_arch,
        Transform::IDENTITY,
        stone_id,
        budgets,
    );

    let door_leaf = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.98,
                height: 1.72,
                depth: 0.10,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.015,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "oak_door",
        door_leaf,
        Transform::from_translation(Vec3::new(0.0, 1.02, 1.80)),
        timber_id,
        budgets,
    );

    // Stone stoop steps
    for s in 0..3 {
        let step = bevel_mesh(
            &generate_primitive(
                &PrimitiveSpec::Box {
                    width: 1.56 + s as f32 * 0.22,
                    height: 0.14,
                    depth: 0.36,
                },
                &PrimitiveOptions::default(),
                budgets,
            )
            .unwrap(),
            0.015,
            1,
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            &format!("door_step_{s}"),
            step,
            Transform::from_translation(Vec3::new(
                0.0,
                0.35 - s as f32 * 0.14,
                2.02 + s as f32 * 0.28,
            )),
            stone_id,
            budgets,
        );
    }

    // 7. Mullioned glowing windows + frames + sills + shutters
    let win_positions = [
        (Vec3::new(-1.35, 1.32, 1.84), 0.0_f32),
        (Vec3::new(1.35, 1.32, 1.84), 0.0),
        (Vec3::new(-1.42, 3.45, 2.08), 0.0),
        (Vec3::new(1.42, 3.45, 2.08), 0.0),
        (Vec3::new(0.0, 3.45, 2.08), 0.0),
        (Vec3::new(0.0, 5.20, 2.04), 0.0),
        (Vec3::new(2.48, 3.45, 0.65), 90.0),
        (Vec3::new(2.48, 3.45, -0.65), 90.0),
        (Vec3::new(-2.48, 3.45, 0.65), -90.0),
    ];
    let win_pane = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.72,
            height: 0.94,
            depth: 0.04,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut win_frame_parts = Vec::new();
    for (p, s) in [
        (Vec3::new(0.0, 0.49, 0.03), Vec3::new(0.84, 0.08, 0.10)),
        (Vec3::new(0.0, -0.49, 0.05), Vec3::new(0.92, 0.10, 0.16)),
        (Vec3::new(-0.38, 0.0, 0.03), Vec3::new(0.08, 0.98, 0.10)),
        (Vec3::new(0.38, 0.0, 0.03), Vec3::new(0.08, 0.98, 0.10)),
        (Vec3::new(0.0, 0.0, 0.04), Vec3::new(0.04, 0.94, 0.05)),
        (Vec3::new(0.0, 0.08, 0.04), Vec3::new(0.74, 0.04, 0.05)),
    ] {
        win_frame_parts.push(
            generate_primitive(
                &PrimitiveSpec::Box {
                    width: s.x,
                    height: s.y,
                    depth: s.z,
                },
                &PrimitiveOptions {
                    transform: Transform::from_translation(p),
                    ..Default::default()
                },
                budgets,
            )
            .unwrap(),
        );
    }
    let wf_refs: Vec<&EditableMesh> = win_frame_parts.iter().collect();
    let win_frame = join_meshes(&wf_refs);
    let win_insts: Vec<Transform> = win_positions
        .iter()
        .map(|(p, ry)| Transform::from_euler_deg(*p, Vec3::new(0.0, *ry, 0.0), Vec3::ONE))
        .collect();
    let wp_oid = add_obj(
        &mut scene,
        "window_panes",
        win_pane,
        Transform::IDENTITY,
        glass_glow_id,
        budgets,
    );
    scene.objects.get_mut(&wp_oid).unwrap().instances = win_insts.clone();
    let wf_oid = add_obj(
        &mut scene,
        "window_frames",
        win_frame,
        Transform::IDENTITY,
        timber_id,
        budgets,
    );
    scene.objects.get_mut(&wf_oid).unwrap().instances = win_insts;

    // 8. Front upper timber balcony + instanced turned balusters + handrail
    let balc_deck = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 2.25,
                height: 0.12,
                depth: 0.96,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.02,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "balcony_deck",
        balc_deck,
        Transform::from_translation(Vec3::new(0.0, 2.38, 2.48)),
        timber_id,
        budgets,
    );

    let balc_rail = generate_primitive(
        &PrimitiveSpec::Box {
            width: 2.28,
            height: 0.08,
            depth: 0.10,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "balcony_front_rail",
        balc_rail,
        Transform::from_translation(Vec3::new(0.0, 3.22, 2.92)),
        timber_id,
        budgets,
    );

    let baluster = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: vec![
                [0.032, 0.0],
                [0.028, 0.14],
                [0.044, 0.38],
                [0.024, 0.62],
                [0.034, 0.80],
            ],
            segments: 12,
            closed: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut bal_insts = Vec::new();
    for i in 0..11 {
        let x = -1.05 + i as f32 * 0.21;
        bal_insts.push(Transform::from_translation(Vec3::new(x, 2.44, 2.92)));
    }
    for s in [-1.05_f32, 1.05] {
        for j in 1..4 {
            let z = 2.92 - j as f32 * 0.24;
            bal_insts.push(Transform::from_translation(Vec3::new(s, 2.44, z)));
        }
    }
    let bal_oid = add_obj(
        &mut scene,
        "balcony_balusters",
        baluster,
        Transform::IDENTITY,
        timber_id,
        budgets,
    );
    scene.objects.get_mut(&bal_oid).unwrap().instances = bal_insts;

    // 9. Hanging wrought-iron lanterns flanking front doorway + real warm point lights
    let bracket_curve = Curve3D::BezierCubic {
        p0: Vec3::new(0.0, 0.0, 0.0),
        p1: Vec3::new(0.0, 0.16, 0.22),
        p2: Vec3::new(0.0, 0.18, 0.36),
        p3: Vec3::new(0.0, 0.06, 0.42),
    };
    let bracket = tube_along_curve(&bracket_curve, 0.018, 10, 0.015, true, budgets).unwrap();
    let lantern_cap = generate_primitive(
        &PrimitiveSpec::Cone {
            radius: 0.13,
            height: 0.14,
            segments: 6,
            capped: true,
        },
        &PrimitiveOptions {
            transform: Transform::from_translation(Vec3::new(0.0, -0.02, 0.42)),
            ..Default::default()
        },
        budgets,
    )
    .unwrap();
    let lantern_cage = join_meshes(&[&bracket, &lantern_cap]);
    let lantern_glass = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.078,
            height: 0.18,
            segments: 6,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for sx in [-1.0_f32, 1.0] {
        let base = Vec3::new(sx * 0.88, 2.02, 1.84);
        add_obj(
            &mut scene,
            &format!("lantern_iron_{sx}"),
            lantern_cage.clone(),
            Transform::from_translation(base),
            iron_id,
            budgets,
        );
        add_obj(
            &mut scene,
            &format!("lantern_core_{sx}"),
            lantern_glass.clone(),
            Transform::from_translation(base + Vec3::new(0.0, -0.17, 0.42)),
            glass_glow_id,
            budgets,
        );
        scene.lights.push(Light {
            name: format!("lantern_light_{sx}"),
            kind: LightKind::Point {
                position: base + Vec3::new(0.0, -0.18, 0.56),
                range: 5.5,
            },
            color: LinearColor::rgb(1.0, 0.70, 0.32),
            intensity: 4.2,
            casts_shadows: false,
            enabled: true,
        });
    }

    // 10. Creeping moss & ivy organic clusters along foundation and courtyard border
    let moss_puff = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.28,
            subdivisions: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut moss_insts = Vec::new();
    for (p, s) in [
        (Vec3::new(-2.32, 0.34, 1.92), Vec3::new(1.3, 0.65, 0.9)),
        (Vec3::new(-1.82, 0.26, 2.02), Vec3::new(1.1, 0.50, 0.7)),
        (Vec3::new(2.26, 0.36, 1.90), Vec3::new(1.2, 0.72, 0.85)),
        (Vec3::new(2.38, 0.82, 1.48), Vec3::new(0.65, 1.25, 0.65)),
        (Vec3::new(-2.38, 0.95, 0.92), Vec3::new(0.55, 1.40, 0.75)),
        (Vec3::new(2.38, 0.34, -1.62), Vec3::new(1.4, 0.60, 1.0)),
    ] {
        moss_insts.push(Transform::from_euler_deg(p, Vec3::ZERO, s));
    }
    let moss_oid = add_obj(
        &mut scene,
        "foundation_moss_ivy",
        moss_puff,
        Transform::IDENTITY,
        moss_id,
        budgets,
    );
    scene.objects.get_mut(&moss_oid).unwrap().instances = moss_insts;

    let desc = StressAssetDescriptor {
        id: "06_architecture".into(),
        title: "Medieval Half-Timbered Tavern".into(),
        target_tri_min: 15_000,
        target_tri_max: 40_000,
        hero_eye: Vec3::new(5.8, 3.6, 7.6),
        hero_target: Vec3::new(0.0, 2.7, 0.2),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(1.85, 2.25, 4.75),
        closeup_target: Vec3::new(0.0, 1.85, 1.85),
        closeup_fov_deg: 36.0,
        secondary_views: vec![(
            "balcony_roof_detail".into(),
            Vec3::new(-4.8, 4.9, 5.4),
            Vec3::new(0.0, 3.9, 0.6),
            36.0,
        )],
        generation_commands: vec![
            "bevel_mesh(stone foundation & plinth) + 32x instanced alternating corner quoins".into(),
            "timber jetty overhang + gable walls + structural oak beams & diagonal braces".into(),
            "build_parametric_surface(curved terracotta tile) x 360 GPU instances on 42.5° pitched roof".into(),
            "sweep_profile(stone arch doorway) + instanced leaded glowing windows + lathed balusters + iron lanterns".into(),
        ],
        workarounds_and_notes: vec![
            "Instanced roof tiles, quoins, window assemblies, and balusters keep unique geometry compact while rendering >35k effective instanced triangles.".into(),
            "Lantern point lights illuminate the façade directly; point-light shadows are not cast (only primary directional sun casts PCF shadows).".into(),
        ],
    };
    (scene, desc)
}

/// Asset 07: Organic Fantasy Dragon Creature (25,000–60,000 tris target).
/// Built via a single unified Smooth-Union SDF Dual-Contouring body fused seamlessly from
/// snout to tail, augmented with curved ribbed wings, swept spiral horns, ivory fangs, claws,
/// dorsal spines, glowing amber eyes, and Voronoi reptilian scale normal maps.
pub fn build_asset_07_organic_creature(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("07_organic_creature");
    scene.apply_lighting_preset(LightingPreset::DramaticCinematic);
    add_backdrop_disk(&mut scene, -0.02, 5.5, "#1E1F24", 0.78, budgets);

    // Materials
    let mut scale_mat = MaterialDefinition::new("obsidian_crimson_dragon_scales");
    scale_mat.roughness = 0.64;
    scale_mat.metallic = 0.04;
    scale_mat.extensions.clearcoat = 0.06;
    scale_mat.extensions.clearcoat_roughness = 0.48;
    scale_mat.uv_scale = Vec2::new(4.2, 4.2);
    attach_procedural_maps(
        &mut scene,
        &mut scale_mat,
        ProceduralTextureKind::Voronoi,
        16.0,
        701,
        0.55,
        LinearColor::from_hex("#2B1316").unwrap(),
        LinearColor::from_hex("#9E2F22").unwrap(),
        512,
        budgets,
    );
    let scale_id = scene.materials.insert_definition(scale_mat);

    let mut wing_mat = MaterialDefinition::new("leathery_wing_membrane");
    wing_mat.roughness = 0.56;
    wing_mat.double_sided = true;
    wing_mat.extensions.subsurface_color = LinearColor::rgb(0.85, 0.22, 0.10);
    wing_mat.extensions.subsurface_strength = 0.45;
    attach_procedural_maps(
        &mut scene,
        &mut wing_mat,
        ProceduralTextureKind::Turbulence,
        10.0,
        702,
        1.6,
        LinearColor::from_hex("#3B1512").unwrap(),
        LinearColor::from_hex("#873422").unwrap(),
        512,
        budgets,
    );
    let wing_id = scene.materials.insert_definition(wing_mat);

    let mut horn_mat = MaterialDefinition::new("corrugated_obsidian_horn");
    horn_mat.base_color = LinearColor::from_hex("#1D1A1C").unwrap();
    horn_mat.roughness = 0.34;
    horn_mat.metallic = 0.12;
    let horn_id = scene.materials.insert_definition(horn_mat);

    let mut ivory_mat = MaterialDefinition::new("dragon_fang_ivory");
    ivory_mat.base_color = LinearColor::from_hex("#EFE3C8").unwrap();
    ivory_mat.roughness = 0.24;
    let ivory_id = scene.materials.insert_definition(ivory_mat);

    let mut eye_mat = MaterialDefinition::new("molten_amber_eye");
    eye_mat.base_color = LinearColor::rgb(1.0, 0.65, 0.08);
    eye_mat.emissive = LinearColor::rgb(1.0, 0.52, 0.05);
    eye_mat.emissive_strength = 3.2;
    eye_mat.roughness = 0.08;
    let eye_id = scene.materials.insert_definition(eye_mat);

    let mut rock_mat = build_preset_material(MaterialPresetKind::Stone);
    rock_mat.name = "basalt_outcrop".into();
    attach_procedural_maps(
        &mut scene,
        &mut rock_mat,
        ProceduralTextureKind::FractalNoise,
        8.0,
        703,
        2.5,
        LinearColor::from_hex("#24262A").unwrap(),
        LinearColor::from_hex("#4E5056").unwrap(),
        256,
        budgets,
    );
    let rock_id = scene.materials.insert_definition(rock_mat);

    // 1. Unified Smooth-Union SDF Dragon Body (torso + chest + S-neck + skull + jaw + limbs + sweeping tail)
    let cap = |a: Vec3, b: Vec3, r: f32| SdfNode::Capsule { a, b, radius: r };
    let sph = |p: Vec3, r: f32| SdfNode::Transform {
        transform: Transform::from_translation(p),
        child: Box::new(SdfNode::Sphere { radius: r }),
    };
    let su = |a: SdfNode, b: SdfNode, k: f32| SdfNode::SmoothUnion {
        a: Box::new(a),
        b: Box::new(b),
        k,
    };

    // Muscular torso & vaulted ribcage
    let mut dragon_sdf = su(
        cap(
            Vec3::new(0.0, 0.88, -0.45),
            Vec3::new(0.0, 1.04, 0.42),
            0.36,
        ),
        sph(Vec3::new(0.0, 1.06, 0.36), 0.42),
        0.22,
    );
    // Serpentine arched neck
    dragon_sdf = su(
        dragon_sdf,
        cap(Vec3::new(0.0, 1.12, 0.50), Vec3::new(0.0, 1.62, 0.72), 0.22),
        0.20,
    );
    dragon_sdf = su(
        dragon_sdf,
        cap(Vec3::new(0.0, 1.62, 0.72), Vec3::new(0.0, 1.92, 0.96), 0.17),
        0.16,
    );
    // Sculpted cranium, heavy snout, brow ridges & roaring lower jaw
    dragon_sdf = su(dragon_sdf, sph(Vec3::new(0.0, 1.96, 1.06), 0.22), 0.14);
    dragon_sdf = su(
        dragon_sdf,
        cap(Vec3::new(0.0, 1.96, 1.12), Vec3::new(0.0, 1.91, 1.56), 0.13),
        0.12,
    );
    dragon_sdf = su(
        dragon_sdf,
        cap(
            Vec3::new(0.0, 1.80, 1.08),
            Vec3::new(0.0, 1.66, 1.48),
            0.095,
        ),
        0.08,
    );
    // Brow ridges
    for sx in [-1.0_f32, 1.0] {
        dragon_sdf = su(
            dragon_sdf,
            cap(
                Vec3::new(sx * 0.13, 2.08, 1.02),
                Vec3::new(sx * 0.11, 2.04, 1.32),
                0.065,
            ),
            0.06,
        );
    }
    // Forelegs & muscular shoulders + hind haunches & shins
    for sx in [-1.0_f32, 1.0] {
        // Foreleg
        dragon_sdf = su(
            dragon_sdf,
            sph(Vec3::new(sx * 0.34, 0.98, 0.38), 0.22),
            0.16,
        );
        dragon_sdf = su(
            dragon_sdf,
            cap(
                Vec3::new(sx * 0.36, 0.92, 0.38),
                Vec3::new(sx * 0.44, 0.48, 0.46),
                0.12,
            ),
            0.10,
        );
        dragon_sdf = su(
            dragon_sdf,
            cap(
                Vec3::new(sx * 0.44, 0.48, 0.46),
                Vec3::new(sx * 0.42, 0.16, 0.62),
                0.095,
            ),
            0.08,
        );
        // Hindleg
        dragon_sdf = su(
            dragon_sdf,
            sph(Vec3::new(sx * 0.30, 0.86, -0.44), 0.24),
            0.18,
        );
        dragon_sdf = su(
            dragon_sdf,
            cap(
                Vec3::new(sx * 0.34, 0.80, -0.46),
                Vec3::new(sx * 0.42, 0.44, -0.66),
                0.13,
            ),
            0.10,
        );
        dragon_sdf = su(
            dragon_sdf,
            cap(
                Vec3::new(sx * 0.42, 0.44, -0.66),
                Vec3::new(sx * 0.38, 0.14, -0.34),
                0.095,
            ),
            0.08,
        );
    }
    // Sweeping sinuous S-curved tail tapering gracefully
    let tail_pts = [
        (Vec3::new(0.0, 0.82, -0.60), 0.25_f32),
        (Vec3::new(0.14, 0.64, -1.05), 0.19),
        (Vec3::new(0.42, 0.38, -1.48), 0.14),
        (Vec3::new(0.76, 0.22, -1.78), 0.10),
        (Vec3::new(1.06, 0.24, -1.52), 0.07),
        (Vec3::new(1.18, 0.36, -1.12), 0.045),
    ];
    for w in tail_pts.windows(2) {
        let r = 0.5 * (w[0].1 + w[1].1);
        dragon_sdf = su(dragon_sdf, cap(w[0].0, w[1].0, r), 0.14);
    }

    let sdf_opts = SdfExtractOptions {
        bounds: Aabb::new(Vec3::new(-1.35, 0.02, -2.05), Vec3::new(1.45, 2.30, 1.80)),
        resolution: [68, 60, 88],
        iso_level: 0.0,
        method: SdfExtractMethod::DualContouring,
    };
    let mut dragon_body =
        extract_sdf_mesh(&dragon_sdf, &sdf_opts, budgets, &CancellationToken::new())
            .expect("extract dragon SDF");
    smooth_taubin(&mut dragon_body, 3, 0.42, -0.44, true);
    bleshy_geometry::sculpt::recompute_normals(&mut dragon_body);
    // Color dorsal-to-ventral scale gradient (warm golden-ochre belly/throat) + isotropic box-projected UVs
    for v in &mut dragon_body.vertices {
        let p = v.position;
        let n = v.normal.unwrap_or(Vec3::Y);
        let belly = ((1.0 - (p.y - 0.55).clamp(0.0, 0.95) / 0.95)
            * (1.0 - (p.x.abs() / 0.36).clamp(0.0, 1.0))
            * ((-n.y * 0.5 + 0.5).max(0.2)))
        .clamp(0.0, 1.0);
        let throat = ((-(p.y - 1.55).powi(2) / 0.22 - p.x.powi(2) / 0.04).exp() * n.z.max(0.0))
            .clamp(0.0, 1.0);
        let vent = (belly + throat * 0.75).clamp(0.0, 1.0);
        v.color = [
            0.84 + 0.16 * vent,
            0.66 + 0.30 * vent,
            0.56 + 0.22 * vent,
            1.0,
        ];
        // Dominant-axis triplanar-style UV assignment eliminates diagonal streaking across snout/limbs
        let ax = n.x.abs();
        let ay = n.y.abs();
        let az = n.z.abs();
        v.uv = if ax >= ay && ax >= az {
            Vec2::new(p.z * 0.55, p.y * 0.55)
        } else if ay >= ax && ay >= az {
            Vec2::new(p.x * 0.55, p.z * 0.55)
        } else {
            Vec2::new(p.x * 0.55, p.y * 0.55)
        };
    }
    add_obj(
        &mut scene,
        "dragon_sdf_body",
        dragon_body,
        Transform::IDENTITY,
        scale_id,
        budgets,
    );

    // 2. Swept corrugated obsidian horns & ear frills + dorsal ridge spines
    let mut horn_parts = Vec::new();
    for sx in [-1.0_f32, 1.0] {
        // Primary swept crown horn
        horn_parts.push(build_tapered_hair_lock(
            vec![
                Vec3::new(sx * 0.13, 2.08, 0.96),
                Vec3::new(sx * 0.24, 2.26, 0.72),
                Vec3::new(sx * 0.32, 2.42, 0.38),
                Vec3::new(sx * 0.28, 2.52, 0.06),
            ],
            0.062,
            0.058,
            18,
            LinearColor::from_hex("#1B1618").unwrap(),
            LinearColor::from_hex("#4A3532").unwrap(),
            "primary_horn",
        ));
        // Secondary cheek spike
        horn_parts.push(build_tapered_hair_lock(
            vec![
                Vec3::new(sx * 0.17, 1.92, 0.94),
                Vec3::new(sx * 0.30, 1.96, 0.76),
                Vec3::new(sx * 0.36, 2.02, 0.56),
            ],
            0.036,
            0.034,
            12,
            LinearColor::from_hex("#1B1618").unwrap(),
            LinearColor::from_hex("#4A3532").unwrap(),
            "cheek_horn",
        ));
    }
    // Dorsal ridge spines from crown down spine to tail
    let spine_anchors = [
        (
            Vec3::new(0.0, 2.04, 0.90),
            Vec3::new(0.0, 0.24, -0.14),
            0.042_f32,
        ),
        (
            Vec3::new(0.0, 1.82, 0.76),
            Vec3::new(0.0, 0.26, -0.16),
            0.046,
        ),
        (
            Vec3::new(0.0, 1.56, 0.60),
            Vec3::new(0.0, 0.28, -0.18),
            0.050,
        ),
        (
            Vec3::new(0.0, 1.38, 0.36),
            Vec3::new(0.0, 0.32, -0.20),
            0.056,
        ),
        (
            Vec3::new(0.0, 1.36, 0.06),
            Vec3::new(0.0, 0.34, -0.20),
            0.058,
        ),
        (
            Vec3::new(0.0, 1.24, -0.26),
            Vec3::new(0.0, 0.30, -0.20),
            0.052,
        ),
        (
            Vec3::new(0.04, 1.04, -0.58),
            Vec3::new(0.02, 0.26, -0.18),
            0.044,
        ),
        (
            Vec3::new(0.16, 0.80, -0.98),
            Vec3::new(0.04, 0.22, -0.16),
            0.038,
        ),
        (
            Vec3::new(0.42, 0.52, -1.42),
            Vec3::new(0.08, 0.18, -0.12),
            0.032,
        ),
    ];
    for (base, dir, w) in spine_anchors {
        horn_parts.push(build_tapered_hair_lock(
            vec![base, base + dir * 0.5, base + dir],
            w,
            w * 0.45,
            8,
            LinearColor::from_hex("#221719").unwrap(),
            LinearColor::from_hex("#6E2822").unwrap(),
            "dorsal_spine",
        ));
    }
    // 12 curved claws across all 4 feet
    for (fx, fz) in [
        (-0.42_f32, 0.66_f32),
        (0.42, 0.66),
        (-0.38, -0.30),
        (0.38, -0.30),
    ] {
        for ci in -1..=1 {
            let ox = ci as f32 * 0.068;
            horn_parts.push(build_tapered_hair_lock(
                vec![
                    Vec3::new(fx + ox, 0.24, fz),
                    Vec3::new(fx + ox * 1.15, 0.23, fz + 0.12),
                    Vec3::new(fx + ox * 1.25, 0.15, fz + 0.22),
                ],
                0.028,
                0.026,
                8,
                LinearColor::from_hex("#1B1718").unwrap(),
                LinearColor::from_hex("#4E4240").unwrap(),
                "claw",
            ));
        }
    }
    let horn_refs: Vec<&EditableMesh> = horn_parts.iter().collect();
    add_obj(
        &mut scene,
        "horns_spines_claws",
        join_meshes(&horn_refs),
        Transform::IDENTITY,
        horn_id,
        budgets,
    );

    // 3. Glowing molten-amber eyes with dark slit pupils + instanced curved ivory fangs
    let eye_mesh = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.056,
            subdivisions: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let slit_mesh = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.016,
            height: 0.072,
            depth: 0.022,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for sx in [-1.0_f32, 1.0] {
        add_obj(
            &mut scene,
            if sx < 0.0 {
                "dragon_eye_l"
            } else {
                "dragon_eye_r"
            },
            eye_mesh.clone(),
            Transform::from_translation(Vec3::new(sx * 0.148, 1.985, 1.22)),
            eye_id,
            budgets,
        );
        add_obj(
            &mut scene,
            if sx < 0.0 {
                "dragon_pupil_l"
            } else {
                "dragon_pupil_r"
            },
            slit_mesh.clone(),
            Transform::from_euler_deg(
                Vec3::new(sx * 0.185, 1.985, 1.255),
                Vec3::new(0.0, sx * 32.0, 0.0),
                Vec3::ONE,
            ),
            horn_id,
            budgets,
        );
    }

    let fang = generate_primitive(
        &PrimitiveSpec::Cone {
            radius: 0.016,
            height: 0.075,
            segments: 8,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut fang_insts = Vec::new();
    for sx in [-1.0_f32, 1.0] {
        for i in 0..5 {
            let t = i as f32 / 4.0;
            let z = 1.20 + t * 0.34;
            let x = sx * (0.105 - t * 0.038);
            let s = if i == 3 { 1.35 } else { 0.85 };
            fang_insts.push(Transform::from_euler_deg(
                Vec3::new(x, 1.84, z),
                Vec3::new(180.0, 0.0, 0.0),
                Vec3::splat(s),
            ));
            fang_insts.push(Transform::from_euler_deg(
                Vec3::new(x * 0.90, 1.75 - t * 0.05, z - 0.03),
                Vec3::new(10.0, 0.0, 0.0),
                Vec3::splat(s * 0.8),
            ));
        }
    }
    let fang_oid = add_obj(
        &mut scene,
        "dragon_fangs",
        fang,
        Transform::IDENTITY,
        ivory_id,
        budgets,
    );
    scene.objects.get_mut(&fang_oid).unwrap().instances = fang_insts;

    // 4. Majestic articulated bat-like swept wing spars + continuous curved wing membranes
    let mut spar_parts = Vec::new();
    let mut mem_parts = Vec::new();
    for sx in [-1.0_f32, 1.0] {
        let shoulder = Vec3::new(sx * 0.28, 1.24, 0.22);
        let elbow = Vec3::new(sx * 0.78, 1.78, -0.08);
        let wrist = Vec3::new(sx * 1.48, 2.36, 0.16);
        let tip1 = Vec3::new(sx * 2.52, 2.08, -0.22);
        let tip2 = Vec3::new(sx * 2.18, 1.38, -0.58);
        let tip3 = Vec3::new(sx * 1.48, 0.96, -0.76);
        let hip = Vec3::new(sx * 0.28, 0.96, -0.42);

        // Leading-edge wing arm & 3 phalange spars
        let lead = Curve3D::CatmullRom {
            points: vec![shoulder, elbow, wrist, tip1],
            closed: false,
            tension: 0.25,
        };
        spar_parts.push(tube_along_curve(&lead, 0.044, 10, 0.02, true, budgets).unwrap());
        for (a, b, r) in [
            (wrist, tip2, 0.026_f32),
            (wrist, tip3, 0.022),
            (elbow, hip, 0.024),
        ] {
            let fc = Curve3D::BezierCubic {
                p0: a,
                p1: a.lerp(b, 0.35) + Vec3::new(0.0, 0.08, 0.04),
                p2: a.lerp(b, 0.70) + Vec3::new(0.0, 0.04, 0.02),
                p3: b,
            };
            spar_parts.push(tube_along_curve(&fc, r, 8, 0.02, true, budgets).unwrap());
        }

        // Smooth curved bat-wing membrane panels spanning between fingers (scalloped trailing edge)
        let eval_lead = |u: f32| -> Vec3 {
            if u < 0.33 {
                shoulder.lerp(elbow, u / 0.33)
            } else if u < 0.66 {
                elbow.lerp(wrist, (u - 0.33) / 0.33)
            } else {
                wrist.lerp(tip1, (u - 0.66) / 0.34)
            }
        };
        let eval_trail = |u: f32| -> Vec3 {
            if u < 0.34 {
                let t = u / 0.34;
                hip.lerp(tip3, t) + Vec3::new(0.0, (t * PI).sin() * 0.14, 0.04)
            } else if u < 0.68 {
                let t = (u - 0.34) / 0.34;
                tip3.lerp(tip2, t) + Vec3::new(0.0, (t * PI).sin() * 0.18, 0.05)
            } else {
                let t = (u - 0.68) / 0.32;
                tip2.lerp(tip1, t) + Vec3::new(0.0, (t * PI).sin() * 0.16, 0.05)
            }
        };
        let mem = build_parametric_surface(
            32,
            18,
            false,
            false,
            "wing_membrane",
            |u, v| {
                let top = eval_lead(u);
                let bot = eval_trail(u);
                let base = top.lerp(bot, v);
                // Aerodynamic camber billow + subtle finger ribs
                let billow = (v * PI).sin() * (u * PI).sin() * 0.12;
                base + Vec3::new(0.0, billow * 0.5, billow)
            },
            |u, v| {
                let thin = (0.55 + 0.45 * v).clamp(0.0, 1.0);
                [0.95 * thin, 0.42 * thin + 0.12 * u, 0.30 * thin, 1.0]
            },
        );
        mem_parts.push(mem);
    }
    let spar_refs: Vec<&EditableMesh> = spar_parts.iter().collect();
    add_obj(
        &mut scene,
        "wing_bone_spars",
        join_meshes(&spar_refs),
        Transform::IDENTITY,
        scale_id,
        budgets,
    );
    let mem_refs: Vec<&EditableMesh> = mem_parts.iter().collect();
    add_obj(
        &mut scene,
        "wing_membranes",
        join_meshes(&mem_refs),
        Transform::IDENTITY,
        wing_id,
        budgets,
    );

    // 5. Basalt rock outcrop perch under claws
    let mut perch = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.95,
            subdivisions: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for v in &mut perch.vertices {
        let p = v.position;
        let n = fbm2(p.x * 2.5 + 1.1, p.z * 2.5 - 0.7, 3);
        v.position = Vec3::new(
            p.x * (1.25 + n * 0.25),
            (p.y * 0.22).max(-0.02) + 0.04,
            p.z * (1.15 + n * 0.22),
        );
    }
    add_obj(
        &mut scene,
        "basalt_perch",
        perch,
        Transform::IDENTITY,
        rock_id,
        budgets,
    );

    let desc = StressAssetDescriptor {
        id: "07_organic_creature".into(),
        title: "Obsidian-Crimson Fantasy Dragon".into(),
        target_tri_min: 25_000,
        target_tri_max: 60_000,
        hero_eye: Vec3::new(2.95, 2.05, 3.65),
        hero_target: Vec3::new(0.05, 1.25, 0.10),
        hero_fov_deg: 38.0,
        closeup_eye: Vec3::new(0.92, 2.15, 2.25),
        closeup_target: Vec3::new(0.0, 1.92, 1.15),
        closeup_fov_deg: 32.0,
        secondary_views: vec![(
            "wing_span_rear".into(),
            Vec3::new(-2.85, 2.25, -3.40),
            Vec3::new(0.05, 1.30, -0.15),
            40.0,
        )],
        generation_commands: vec![
            "extract_sdf_mesh(68x60x88 Dual Contouring Smooth-Union torso+neck+head+jaw+limbs+tail) + smooth_taubin(3)".into(),
            "build_tapered_hair_lock(swept spiral obsidian horns, cheek spikes, 9 dorsal spines, 12 claws)".into(),
            "tube_along_curve(articulated bat-wing spars) + build_parametric_surface(scalloped cambered wing membranes)".into(),
            "procedural Voronoi reptilian scale albedo+normal map + molten amber emissive eyes + 20 instanced ivory fangs".into(),
        ],
        workarounds_and_notes: vec![
            "SDF Dual Contouring yields watertight fused organic anatomy without primitive seams, though UV parametrization relies on angle-chart projection rather than conformal LSCM unwrapping.".into(),
            "Scale normal bump uses seamless Voronoi cells; fine individual overlapping reptile plate geometry would require higher subdivision or displacement baking.".into(),
        ],
    };
    (scene, desc)
}

/// Asset 08: Photorealistic Mechanical Wristwatch (8,000–25,000 tris target).
/// Precision-lathed 316L steel case, curved lugs, sapphire crystal dome, sunburst midnight dial,
/// 12 instanced applied gold indices, faceted dauphine hands, fluted winding crown + pushers,
/// curved saddle-stitched leather strap, and brushed tang buckle.
pub fn build_asset_08_wristwatch(budgets: &ResourceBudgets) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("08_wristwatch");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_backdrop_disk(&mut scene, -0.58, 3.8, "#1A1D24", 0.52, budgets);

    // Extra crisp specular highlight rim light for polished watch metal & crystal
    scene.lights.push(Light {
        name: "bezel_specular_kicker".into(),
        kind: LightKind::Spot {
            position: Vec3::new(-1.8, 2.2, 1.6),
            direction: normalize_safe(Vec3::new(1.8, -2.2, -1.6), Vec3::NEG_Y),
            range: 8.0,
            inner_cone_deg: 22.0,
            outer_cone_deg: 42.0,
        },
        color: LinearColor::rgb(0.95, 0.98, 1.0),
        intensity: 4.5,
        casts_shadows: false,
        enabled: true,
    });

    // Materials
    let mut brushed_steel = build_preset_material(MaterialPresetKind::BrushedSteel);
    brushed_steel.name = "watch_316l_brushed".into();
    brushed_steel.metallic = 0.96;
    brushed_steel.roughness = 0.24;
    brushed_steel.extensions.anisotropy = 0.65;
    attach_procedural_maps(
        &mut scene,
        &mut brushed_steel,
        ProceduralTextureKind::Stripes,
        40.0,
        801,
        0.45,
        LinearColor::from_hex("#C2C7CE").unwrap(),
        LinearColor::from_hex("#DEE3EA").unwrap(),
        512,
        budgets,
    );
    let brushed_id = scene.materials.insert_definition(brushed_steel);

    let mut polished_steel = build_preset_material(MaterialPresetKind::PolishedSteel);
    polished_steel.name = "watch_mirror_bezel".into();
    polished_steel.base_color = LinearColor::from_hex("#E6EBF0").unwrap();
    polished_steel.metallic = 0.99;
    polished_steel.roughness = 0.06;
    let polished_id = scene.materials.insert_definition(polished_steel);

    let mut rose_gold = build_preset_material(MaterialPresetKind::Gold);
    rose_gold.name = "watch_rose_gold_indices".into();
    rose_gold.base_color = LinearColor::from_hex("#E8B97E").unwrap();
    rose_gold.metallic = 0.98;
    rose_gold.roughness = 0.10;
    let gold_id = scene.materials.insert_definition(rose_gold);

    let mut dial_mat = MaterialDefinition::new("sunburst_midnight_dial");
    dial_mat.metallic = 0.68;
    dial_mat.roughness = 0.22;
    dial_mat.extensions.anisotropy = 0.80;
    attach_procedural_maps(
        &mut scene,
        &mut dial_mat,
        ProceduralTextureKind::Gradient,
        4.0,
        802,
        0.25,
        LinearColor::from_hex("#0B1A34").unwrap(),
        LinearColor::from_hex("#1B3C6E").unwrap(),
        512,
        budgets,
    );
    let dial_id = scene.materials.insert_definition(dial_mat);

    let mut subdial_mat = MaterialDefinition::new("guilloche_subdial");
    subdial_mat.base_color = LinearColor::from_hex("#0E2242").unwrap();
    subdial_mat.metallic = 0.55;
    subdial_mat.roughness = 0.30;
    let subdial_id = scene.materials.insert_definition(subdial_mat);

    let mut crimson_mat = MaterialDefinition::new("crimson_seconds_hand");
    crimson_mat.base_color = LinearColor::from_hex("#C9242B").unwrap();
    crimson_mat.metallic = 0.20;
    crimson_mat.roughness = 0.24;
    let crimson_id = scene.materials.insert_definition(crimson_mat);

    let mut lume_mat = MaterialDefinition::new("superluminova_inlay");
    lume_mat.base_color = LinearColor::from_hex("#E9F8EB").unwrap();
    lume_mat.emissive = LinearColor::rgb(0.45, 0.92, 0.72);
    lume_mat.emissive_strength = 0.55;
    lume_mat.roughness = 0.35;
    let lume_id = scene.materials.insert_definition(lume_mat);

    let mut sapphire = MaterialDefinition::new("domed_sapphire_crystal");
    sapphire.base_color = LinearColor::rgb(0.88, 0.95, 1.0);
    sapphire.metallic = 0.0;
    sapphire.roughness = 0.03;
    sapphire.opacity = 0.16;
    sapphire.alpha_mode = AlphaMode::Blend;
    sapphire.extensions.clearcoat = 1.0;
    sapphire.extensions.clearcoat_roughness = 0.02;
    sapphire.extensions.ior = 1.77;
    sapphire.extensions.transmission = 0.92;
    let sapphire_id = scene.materials.insert_definition(sapphire);

    let mut leather = build_preset_material(MaterialPresetKind::Leather);
    leather.name = "espresso_alligator_strap".into();
    leather.roughness = 0.46;
    attach_procedural_maps(
        &mut scene,
        &mut leather,
        ProceduralTextureKind::Voronoi,
        14.0,
        803,
        1.8,
        LinearColor::from_hex("#22130C").unwrap(),
        LinearColor::from_hex("#452718").unwrap(),
        512,
        budgets,
    );
    let leather_id = scene.materials.insert_definition(leather);

    let mut stitch_mat = MaterialDefinition::new("cream_saddle_stitch");
    stitch_mat.base_color = LinearColor::from_hex("#E8DCC4").unwrap();
    stitch_mat.roughness = 0.75;
    let stitch_id = scene.materials.insert_definition(stitch_mat);

    // Watch lies tilted at 34° toward studio camera so dial, bezel, crown, and curved strap read immediately
    let watch_root = scene
        .create_object(
            "watch_assembly",
            None,
            Transform::from_euler_deg(
                Vec3::new(0.0, 0.22, 0.0),
                Vec3::new(56.0, -18.0, 12.0),
                Vec3::ONE,
            ),
            None,
            budgets,
        )
        .unwrap();

    let add_child = |scene: &mut Scene,
                     name: &str,
                     mesh: EditableMesh,
                     tr: Transform,
                     mat: bleshy_core::MaterialId| {
        let mid = scene.add_mesh(bleshy_scene::MeshAsset::from_editable(name, mesh));
        let oid = scene
            .create_object(name, Some(mid), tr, Some(watch_root), budgets)
            .unwrap();
        scene.assign_material(oid, 0, mat).unwrap();
        oid
    };

    // 1. Precision-lathed 316L steel mid-case (outer radius 0.56) + stepped mirror-polished bezel
    let case_mesh = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: vec![
                [0.42, -0.14],
                [0.52, -0.12],
                [0.56, -0.07],
                [0.575, 0.0],
                [0.56, 0.06],
                [0.52, 0.08],
                [0.46, 0.08],
                [0.46, -0.04],
                [0.0, -0.12],
            ],
            segments: 64,
            closed: false,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "watch_midcase",
        case_mesh,
        Transform::IDENTITY,
        brushed_id,
    );

    let bezel_mesh = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: vec![
                [0.555, 0.055],
                [0.548, 0.095],
                [0.515, 0.132],
                [0.472, 0.134],
                [0.462, 0.095],
                [0.462, 0.055],
            ],
            segments: 64,
            closed: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "polished_bezel",
        bezel_mesh,
        Transform::IDENTITY,
        polished_id,
    );

    // 2. Four gracefully curved integrated lugs
    let mut lug_parts = Vec::new();
    for sx in [-1.0_f32, 1.0] {
        for sz in [-1.0_f32, 1.0] {
            let lug = build_parametric_surface(
                10,
                16,
                true,
                true,
                "watch_lug",
                |u, v| {
                    let ang = u * TAU;
                    let z = sz * (0.48 + v * 0.28);
                    let x_center = sx * (0.31 - v * 0.035);
                    let y_center = 0.02 - v * v * 0.13;
                    let w = 0.072 * (1.0 - v * 0.32);
                    let h = 0.055 * (1.0 - v * 0.30);
                    Vec3::new(x_center + ang.cos() * w, y_center + ang.sin() * h, z)
                },
                |_, _| [1.0, 1.0, 1.0, 1.0],
            );
            lug_parts.push(lug);
        }
    }
    let lug_refs: Vec<&EditableMesh> = lug_parts.iter().collect();
    add_child(
        &mut scene,
        "curved_lugs",
        join_meshes(&lug_refs),
        Transform::IDENTITY,
        brushed_id,
    );

    // 3. Sunburst dial plate, recessed guilloché sub-dial at 6 o'clock, minute track chapter ring, date frame
    let dial_disk = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.465,
            height: 0.018,
            segments: 64,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "sunburst_dial",
        dial_disk,
        Transform::from_translation(Vec3::new(0.0, 0.042, 0.0)),
        dial_id,
    );

    let subdial = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.115,
            height: 0.008,
            segments: 36,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "small_seconds_subdial",
        subdial,
        Transform::from_translation(Vec3::new(0.0, 0.052, 0.18)),
        subdial_id,
    );

    let subdial_ring = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.115,
            minor_radius: 0.0045,
            major_segments: 36,
            minor_segments: 8,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "subdial_bezel_ring",
        subdial_ring,
        Transform::from_translation(Vec3::new(0.0, 0.056, 0.18)),
        gold_id,
    );

    // Date aperture gold frame at 3 o'clock
    let date_frame = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.088,
                height: 0.008,
                depth: 0.068,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.002,
        1,
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "date_window_frame",
        date_frame,
        Transform::from_translation(Vec3::new(0.28, 0.053, 0.0)),
        gold_id,
    );

    // 4. 12 instanced faceted applied rose-gold hour markers + luminous tips
    let marker = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.022,
                height: 0.016,
                depth: 0.092,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.003,
        1,
        budgets,
    )
    .unwrap();
    let mut marker_insts = Vec::new();
    for h in 0..12 {
        if h == 3 || h == 6 {
            continue; // date window at 3, subdial at 6
        }
        let ang_deg = h as f32 * 30.0;
        let rad = ang_deg.to_radians();
        let r = 0.375;
        if h == 0 {
            // Double applied baton at 12 o'clock
            for dx in [-0.018_f32, 0.018] {
                marker_insts.push(Transform::from_translation(Vec3::new(dx, 0.056, -r)));
            }
        } else {
            marker_insts.push(Transform::from_euler_deg(
                Vec3::new(rad.sin() * r, 0.056, -rad.cos() * r),
                Vec3::new(0.0, -ang_deg, 0.0),
                Vec3::ONE,
            ));
        }
    }
    let m_oid = add_child(
        &mut scene,
        "applied_hour_markers",
        marker,
        Transform::IDENTITY,
        gold_id,
    );
    scene.objects.get_mut(&m_oid).unwrap().instances = marker_insts;

    // 60 fine minute-track tick indices (instanced)
    let tick = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.005,
            height: 0.004,
            depth: 0.026,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let tick_insts: Vec<Transform> = (0..60)
        .map(|i| {
            let deg = i as f32 * 6.0;
            let rad = deg.to_radians();
            Transform::from_euler_deg(
                Vec3::new(rad.sin() * 0.438, 0.053, -rad.cos() * 0.438),
                Vec3::new(0.0, -deg, 0.0),
                Vec3::new(if i % 5 == 0 { 1.6 } else { 1.0 }, 1.0, 1.0),
            )
        })
        .collect();
    let tk_oid = add_child(
        &mut scene,
        "minute_track_ticks",
        tick,
        Transform::IDENTITY,
        lume_id,
    );
    scene.objects.get_mut(&tk_oid).unwrap().instances = tick_insts;

    // 5. Classic 10:10 faceted Dauphine hands + crimson sweep seconds + pinion cap
    let build_dauphine_hand = |len: f32, half_w: f32, ridge_h: f32| -> EditableMesh {
        let mut m = EditableMesh::empty();
        let v_tail = m.add_vertex(EditVertex::new(Vec3::new(0.0, 0.0, 0.05)));
        let v_left = m.add_vertex(EditVertex::new(Vec3::new(-half_w, 0.0, -0.02)));
        let v_right = m.add_vertex(EditVertex::new(Vec3::new(half_w, 0.0, -0.02)));
        let v_ridge = m.add_vertex(EditVertex::new(Vec3::new(0.0, ridge_h, -0.02)));
        let v_tip = m.add_vertex(EditVertex::new(Vec3::new(0.0, 0.002, -len)));
        m.add_face(EditFace::new(vec![v_left, v_ridge, v_tip]).with_region("hand"));
        m.add_face(EditFace::new(vec![v_ridge, v_right, v_tip]).with_region("hand"));
        m.add_face(EditFace::new(vec![v_tail, v_ridge, v_left]).with_region("hand"));
        m.add_face(EditFace::new(vec![v_tail, v_right, v_ridge]).with_region("hand"));
        m
    };
    add_child(
        &mut scene,
        "hour_hand",
        build_dauphine_hand(0.26, 0.028, 0.014),
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.072, 0.0),
            Vec3::new(0.0, 56.0, 0.0),
            Vec3::ONE,
        ),
        gold_id,
    );
    add_child(
        &mut scene,
        "minute_hand",
        build_dauphine_hand(0.39, 0.022, 0.012),
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.086, 0.0),
            Vec3::new(0.0, -58.0, 0.0),
            Vec3::ONE,
        ),
        gold_id,
    );
    let sec_hand = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.007,
            height: 0.005,
            depth: 0.44,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "seconds_hand",
        sec_hand,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.098, -0.08),
            Vec3::new(0.0, -142.0, 0.0),
            Vec3::ONE,
        ),
        crimson_id,
    );
    let pinion = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.032,
            height: 0.042,
            segments: 20,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "center_pinion",
        pinion,
        Transform::from_translation(Vec3::new(0.0, 0.084, 0.0)),
        gold_id,
    );

    // 6. Fluted knurled winding crown + crown guards + 2 chronograph pushers
    let crown_core = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.072,
            height: 0.088,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let flute = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.010,
            height: 0.082,
            depth: 0.016,
        },
        &PrimitiveOptions {
            transform: Transform::from_translation(Vec3::new(0.072, 0.0, 0.0)),
            ..Default::default()
        },
        budgets,
    )
    .unwrap();
    let flutes = radial_array(&flute, 24, Axis::Y, 360.0, budgets).unwrap();
    let crown = join_meshes(&[&crown_core, &flutes]);
    add_child(
        &mut scene,
        "fluted_winding_crown",
        crown,
        Transform::from_euler_deg(
            Vec3::new(0.61, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 90.0),
            Vec3::ONE,
        ),
        polished_id,
    );
    // Chronograph pushers at 2 o'clock and 4 o'clock
    let pusher = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.036,
            height: 0.11,
            segments: 18,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for ang_deg in [-30.0_f32, 30.0] {
        let r = ang_deg.to_radians();
        add_child(
            &mut scene,
            &format!("chrono_pusher_{}", ang_deg as i32),
            pusher.clone(),
            Transform::from_euler_deg(
                Vec3::new(0.58 * r.cos(), 0.0, 0.58 * r.sin()),
                Vec3::new(0.0, -ang_deg, 90.0),
                Vec3::ONE,
            ),
            polished_id,
        );
    }

    // 7. Domed sapphire glass crystal (rendered after opaque dial!)
    let crystal = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: vec![
                [0.470, 0.112],
                [0.440, 0.145],
                [0.340, 0.168],
                [0.180, 0.182],
                [0.0, 0.186],
            ],
            segments: 64,
            closed: false,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "sapphire_crystal",
        crystal,
        Transform::IDENTITY,
        sapphire_id,
    );

    // 8. Curved padded espresso leather straps + instanced saddle stitches + steel tang buckle
    let mut strap_parts = Vec::new();
    let mut stitch_insts = Vec::new();
    for sz in [-1.0_f32, 1.0] {
        let strap = build_parametric_surface(
            14,
            28,
            true,
            true,
            "leather_strap",
            |u, v| {
                let ang = u * TAU;
                // Curve smoothly down and back around wrist cylinder (radius ~0.62)
                let arc = v * 1.48;
                let z = sz * (0.58 + arc.sin() * 0.64);
                let y = -0.06 - (1.0 - arc.cos()) * 0.60;
                let half_w = 0.235 * (1.0 - v * 0.14);
                let thick = 0.036 + 0.018 * (1.0 - (ang.cos()).abs()).powi(2);
                let tan_z = sz * arc.cos();
                let tan_y = -arc.sin();
                let ny = tan_z.abs();
                let nz = -sz * tan_y;
                Vec3::new(
                    ang.cos() * half_w,
                    y + ang.sin() * thick * ny,
                    z + ang.sin() * thick * nz,
                )
            },
            |_, _| [1.0, 1.0, 1.0, 1.0],
        );
        strap_parts.push(strap);

        // Cream saddle stitches along both edges of strap
        for si in 1..15 {
            let v = si as f32 / 16.0;
            let arc = v * 1.48;
            let z = sz * (0.58 + arc.sin() * 0.64);
            let y = -0.06 - (1.0 - arc.cos()) * 0.60;
            let half_w = 0.20 * (1.0 - v * 0.14);
            let ny = arc.cos();
            let nz = sz * arc.sin();
            for sx in [-1.0_f32, 1.0] {
                stitch_insts.push(Transform::from_euler_deg(
                    Vec3::new(sx * half_w, y + 0.037 * ny, z + 0.037 * nz),
                    Vec3::new(sz * arc.to_degrees(), 0.0, 0.0),
                    Vec3::ONE,
                ));
            }
        }
    }
    let strap_refs: Vec<&EditableMesh> = strap_parts.iter().collect();
    add_child(
        &mut scene,
        "leather_straps",
        join_meshes(&strap_refs),
        Transform::IDENTITY,
        leather_id,
    );

    let stitch_mesh = generate_primitive(
        &PrimitiveSpec::Capsule {
            radius: 0.0055,
            cylinder_height: 0.022,
            segments: 6,
            rings: 4,
        },
        &PrimitiveOptions {
            transform: Transform::from_euler_deg(Vec3::ZERO, Vec3::new(90.0, 0.0, 0.0), Vec3::ONE),
            ..Default::default()
        },
        budgets,
    )
    .unwrap();
    let st_oid = add_child(
        &mut scene,
        "strap_saddle_stitches",
        stitch_mesh,
        Transform::IDENTITY,
        stitch_id,
    );
    scene.objects.get_mut(&st_oid).unwrap().instances = stitch_insts;

    // Brushed steel tang buckle at bottom strap clasp
    let buckle = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.44,
                height: 0.04,
                depth: 0.24,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.008,
        1,
        budgets,
    )
    .unwrap();
    add_child(
        &mut scene,
        "steel_tang_buckle",
        buckle,
        Transform::from_euler_deg(
            Vec3::new(0.0, -0.68, -1.16),
            Vec3::new(-84.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        polished_id,
    );

    let desc = StressAssetDescriptor {
        id: "08_wristwatch".into(),
        title: "Mechanical Chronograph Wristwatch".into(),
        target_tri_min: 8_000,
        target_tri_max: 25_000,
        hero_eye: Vec3::new(0.95, 1.38, 1.92),
        hero_target: Vec3::new(0.0, 0.14, 0.02),
        hero_fov_deg: 34.0,
        closeup_eye: Vec3::new(0.24, 0.68, 0.92),
        closeup_target: Vec3::new(0.02, 0.25, 0.04),
        closeup_fov_deg: 28.0,
        secondary_views: vec![(
            "crown_lug_macro".into(),
            Vec3::new(1.18, 0.48, 0.62),
            Vec3::new(0.28, 0.18, 0.0),
            28.0,
        )],
        generation_commands: vec![
            "generate_primitive(Lathe 64-seg 316L steel midcase + mirror bezel + domed sapphire crystal)".into(),
            "build_parametric_surface(4 curved integrated lugs + wrist-curved padded leather straps)".into(),
            "instanced 12 applied rose-gold hour indices + 60 luminous minute ticks + 56 saddle stitches".into(),
            "radial_array(24-flute winding crown) + faceted dauphine hands + sunburst metallic dial".into(),
        ],
        workarounds_and_notes: vec![
            "Domed sapphire crystal uses Fresnel alpha-blended specular highlight rather than refractive ray-bending or caustic transmission.".into(),
            "Dial numerals/brand micro-engraving are omitted because Bleshy has no procedural typography/glyph extrusion generator in Milestone I.".into(),
        ],
    };
    (scene, desc)
}

/// Asset 09: Natural Woodland Forest Environment.
/// Multi-octave terrain with moss/humus gradient, 5 unique forked-branch trees with instanced
/// botanical foliage clusters, mossy boulders, weathered fallen log with shelf fungi, and 450+
/// instanced curved grass blades & ferns.
pub fn build_asset_09_natural_environment(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("09_natural_environment");
    scene.apply_lighting_preset(LightingPreset::OutdoorDaylight);
    if let Some(sun) = scene.lights.first_mut() {
        sun.kind = LightKind::Directional {
            direction: normalize_safe(Vec3::new(-0.55, -0.72, -0.42), Vec3::NEG_Y),
        };
        sun.color = LinearColor::rgb(1.0, 0.95, 0.84);
        sun.intensity = 3.1;
    }

    // Materials
    let mut terrain_mat = MaterialDefinition::new("forest_floor_soil_moss");
    terrain_mat.roughness = 0.92;
    terrain_mat.uv_scale = Vec2::new(8.0, 8.0);
    attach_procedural_maps(
        &mut scene,
        &mut terrain_mat,
        ProceduralTextureKind::FractalNoise,
        12.0,
        901,
        2.2,
        LinearColor::from_hex("#382B1E").unwrap(),
        LinearColor::from_hex("#4D5B2C").unwrap(),
        512,
        budgets,
    );
    let terrain_id = scene.materials.insert_definition(terrain_mat);

    let mut bark_mat = MaterialDefinition::new("furrowed_oak_bark");
    bark_mat.roughness = 0.88;
    bark_mat.uv_scale = Vec2::new(2.0, 6.0);
    attach_procedural_maps(
        &mut scene,
        &mut bark_mat,
        ProceduralTextureKind::WoodGrain,
        10.0,
        902,
        2.8,
        LinearColor::from_hex("#2B1F16").unwrap(),
        LinearColor::from_hex("#544030").unwrap(),
        512,
        budgets,
    );
    let bark_id = scene.materials.insert_definition(bark_mat);

    let mut leaf_deep_mat = MaterialDefinition::new("woodland_canopy_emerald");
    leaf_deep_mat.roughness = 0.62;
    leaf_deep_mat.double_sided = true;
    leaf_deep_mat.extensions.subsurface_color = LinearColor::rgb(0.42, 0.72, 0.16);
    leaf_deep_mat.extensions.subsurface_strength = 0.42;
    attach_procedural_maps(
        &mut scene,
        &mut leaf_deep_mat,
        ProceduralTextureKind::Voronoi,
        10.0,
        903,
        1.2,
        LinearColor::from_hex("#1F471B").unwrap(),
        LinearColor::from_hex("#4E7D2B").unwrap(),
        256,
        budgets,
    );
    let leaf_deep_id = scene.materials.insert_definition(leaf_deep_mat);

    let mut leaf_warm_mat = MaterialDefinition::new("sunlit_olive_foliage");
    leaf_warm_mat.roughness = 0.58;
    leaf_warm_mat.double_sided = true;
    leaf_warm_mat.extensions.subsurface_color = LinearColor::rgb(0.75, 0.68, 0.18);
    leaf_warm_mat.extensions.subsurface_strength = 0.48;
    attach_procedural_maps(
        &mut scene,
        &mut leaf_warm_mat,
        ProceduralTextureKind::FractalNoise,
        8.0,
        904,
        1.0,
        LinearColor::from_hex("#5D7A22").unwrap(),
        LinearColor::from_hex("#A39C2E").unwrap(),
        256,
        budgets,
    );
    let leaf_warm_id = scene.materials.insert_definition(leaf_warm_mat);

    let mut grass_mat = MaterialDefinition::new("forest_grass_blades");
    grass_mat.base_color = LinearColor::from_hex("#456E25").unwrap();
    grass_mat.roughness = 0.64;
    grass_mat.double_sided = true;
    grass_mat.extensions.subsurface_color = LinearColor::rgb(0.45, 0.80, 0.18);
    grass_mat.extensions.subsurface_strength = 0.35;
    let grass_id = scene.materials.insert_definition(grass_mat);

    let mut boulder_mat = build_preset_material(MaterialPresetKind::Stone);
    boulder_mat.name = "mossy_granite_boulder".into();
    attach_procedural_maps(
        &mut scene,
        &mut boulder_mat,
        ProceduralTextureKind::Turbulence,
        8.0,
        905,
        2.6,
        LinearColor::from_hex("#3B4536").unwrap(),
        LinearColor::from_hex("#767B72").unwrap(),
        512,
        budgets,
    );
    let boulder_id = scene.materials.insert_definition(boulder_mat);

    let mut fungi_mat = MaterialDefinition::new("woodland_shelf_fungi");
    fungi_mat.base_color = LinearColor::from_hex("#C99E67").unwrap();
    fungi_mat.roughness = 0.68;
    let fungi_id = scene.materials.insert_definition(fungi_mat);

    let terrain_h = |x: f32, z: f32| -> f32 {
        let h1 = fbm2(x * 0.22 + 3.1, z * 0.22 - 1.7, 4) * 1.15 - 0.55;
        let creek = (-((x + z * 0.35) * 0.55).powi(2)).exp() * -0.35;
        h1 + creek
    };

    // 1. Undulating 72x72 forest terrain with soil-to-moss vertex shading (z runs +7 -> -7 so du x dv points +Y UP!)
    let terrain = build_parametric_surface(
        72,
        72,
        false,
        false,
        "forest_terrain",
        |u, v| {
            let x = (u - 0.5) * 14.0;
            let z = (0.5 - v) * 14.0;
            Vec3::new(x, terrain_h(x, z), z)
        },
        |u, v| {
            let x = (u - 0.5) * 14.0;
            let z = (0.5 - v) * 14.0;
            let moss = fbm2(x * 0.65 + 7.2, z * 0.65 + 2.4, 3);
            let damp = if terrain_h(x, z) < -0.2 { 0.72 } else { 1.0 };
            [
                (0.70 - 0.25 * moss) * damp,
                (0.66 + 0.28 * moss) * damp,
                (0.52 - 0.16 * moss) * damp,
                1.0,
            ]
        },
    );
    add_obj(
        &mut scene,
        "forest_floor_terrain",
        terrain,
        Transform::IDENTITY,
        terrain_id,
        budgets,
    );

    // 2. Five multi-branched woodland trees + instanced curved botanical leaf clusters
    let mut rng = ChaCha8Rng::seed_from_u64(9090);
    let mut trunk_meshes = Vec::new();
    let mut deep_leaf_insts = Vec::new();
    let mut warm_leaf_insts = Vec::new();

    let tree_specs = [
        (Vec2::new(-3.2, -2.4), 4.6_f32, 0.28_f32, false),
        (Vec2::new(2.9, -2.8), 5.2, 0.32, false),
        (Vec2::new(-4.1, 1.8), 3.9, 0.24, true),
        (Vec2::new(3.6, 1.6), 4.4, 0.26, false),
        (Vec2::new(-0.3, -4.4), 5.6, 0.34, true),
    ];

    for (ti, (pos2, height, base_r, warm)) in tree_specs.iter().enumerate() {
        let base_y = terrain_h(pos2.x, pos2.y) - 0.15;
        let lean_x = rng.random_range(-0.35..0.35);
        let lean_z = rng.random_range(-0.35..0.35);
        let p0 = Vec3::new(pos2.x, base_y, pos2.y);
        let p1 = p0 + Vec3::new(lean_x * 0.3, height * 0.35, lean_z * 0.3);
        let p2 = p0 + Vec3::new(lean_x * 0.8, height * 0.72, lean_z * 0.8);
        let p3 = p0 + Vec3::new(lean_x, *height, lean_z);

        // Tapered trunk via build_tapered_hair_lock (gives smooth organic bark taper!)
        trunk_meshes.push(build_tapered_hair_lock(
            vec![p0, p1, p2, p3],
            *base_r,
            *base_r * 0.92,
            14,
            LinearColor::from_hex("#5E4B3A").unwrap(),
            LinearColor::from_hex("#7A6552").unwrap(),
            &format!("tree_{ti}_trunk"),
        ));
        // 4 flared buttress roots
        for ri in 0..4 {
            let ang = (ri as f32 / 4.0) * TAU + ti as f32 * 0.6;
            trunk_meshes.push(build_tapered_hair_lock(
                vec![
                    p0 + Vec3::new(0.0, 0.45, 0.0),
                    p0 + Vec3::new(ang.cos() * 0.42, 0.16, ang.sin() * 0.42),
                    p0 + Vec3::new(ang.cos() * 0.85, -0.08, ang.sin() * 0.85),
                ],
                base_r * 0.45,
                base_r * 0.38,
                8,
                LinearColor::from_hex("#4A3A2B").unwrap(),
                LinearColor::from_hex("#3A3524").unwrap(),
                "tree_root",
            ));
        }

        // 5 primary diverging boughs + crown leaf cluster instances
        let target_list = if *warm {
            &mut warm_leaf_insts
        } else {
            &mut deep_leaf_insts
        };
        for bi in 0..5 {
            let ang = (bi as f32 / 5.0) * TAU + ti as f32 * 1.1;
            let start = p1.lerp(p3, 0.35 + (bi as f32 / 5.0) * 0.50);
            let reach = 1.15 + rng.random_range(0.0..0.75);
            let lift = 0.65 + rng.random_range(0.0..0.65);
            let mid = start
                + Vec3::new(
                    ang.cos() * reach * 0.5,
                    lift * 0.55,
                    ang.sin() * reach * 0.5,
                );
            let tip = start + Vec3::new(ang.cos() * reach, lift, ang.sin() * reach);
            trunk_meshes.push(build_tapered_hair_lock(
                vec![start, mid, tip],
                base_r * 0.38,
                base_r * 0.34,
                8,
                LinearColor::from_hex("#5C4838").unwrap(),
                LinearColor::from_hex("#6E5845").unwrap(),
                "tree_branch",
            ));

            // Cluster 14 instanced organic leaf-sprays around each branch tip & mid-bough
            for _ in 0..14 {
                let offset = Vec3::new(
                    rng.random_range(-0.82..0.82),
                    rng.random_range(-0.42..0.65),
                    rng.random_range(-0.82..0.82),
                );
                let s = rng.random_range(0.55..1.18);
                target_list.push(Transform::from_euler_deg(
                    tip + offset,
                    Vec3::new(
                        rng.random_range(-35.0..35.0),
                        rng.random_range(0.0..360.0),
                        rng.random_range(-35.0..35.0),
                    ),
                    Vec3::new(s, s * 0.72, s),
                ));
            }
        }
        // Top crown clusters
        for _ in 0..16 {
            let offset = Vec3::new(
                rng.random_range(-0.95..0.95),
                rng.random_range(-0.25..0.75),
                rng.random_range(-0.95..0.95),
            );
            let s = rng.random_range(0.65..1.25);
            target_list.push(Transform::from_euler_deg(
                p3 + offset,
                Vec3::new(
                    rng.random_range(-25.0..25.0),
                    rng.random_range(0.0..360.0),
                    0.0,
                ),
                Vec3::new(s, s * 0.75, s),
            ));
        }
    }
    let trunk_refs: Vec<&EditableMesh> = trunk_meshes.iter().collect();
    add_obj(
        &mut scene,
        "woodland_tree_trunks_branches",
        join_meshes(&trunk_refs),
        Transform::IDENTITY,
        bark_id,
        budgets,
    );

    // Sculpted ruffled botanical leaf cluster mesh (1 single mesh instanced >400 times across canopies!)
    let mut leaf_cluster = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.42,
            subdivisions: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for v in &mut leaf_cluster.vertices {
        let p = v.position;
        let ruffle = 1.0 + 0.24 * (p.x * 9.0).sin() * (p.z * 9.0).cos() + 0.14 * (p.y * 11.0).sin();
        v.position = p * ruffle;
    }
    let ld_oid = add_obj(
        &mut scene,
        "canopy_emerald_clusters",
        leaf_cluster.clone(),
        Transform::IDENTITY,
        leaf_deep_id,
        budgets,
    );
    scene.objects.get_mut(&ld_oid).unwrap().instances = deep_leaf_insts;
    let lw_oid = add_obj(
        &mut scene,
        "canopy_sunlit_clusters",
        leaf_cluster,
        Transform::IDENTITY,
        leaf_warm_id,
        budgets,
    );
    scene.objects.get_mut(&lw_oid).unwrap().instances = warm_leaf_insts;

    // 3. Sculpted mossy granite boulders (instanced with varied scales/rotations)
    let mut boulder = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.65,
            subdivisions: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for v in &mut boulder.vertices {
        let p = v.position;
        let n = fbm2(p.x * 2.8 + 4.1, p.z * 2.8 - 2.3, 3);
        let d = 0.78 + n * 0.48;
        v.position = Vec3::new(p.x * d * 1.2, p.y * d * 0.76, p.z * d);
    }
    let mut rock_insts = Vec::new();
    for &(rx, rz, sc) in &[
        (-1.6_f32, 0.9_f32, 1.15_f32),
        (-2.3, 0.3, 0.72),
        (1.9, -0.6, 1.35),
        (2.5, -1.2, 0.65),
        (0.4, 2.4, 0.85),
        (-0.8, -2.1, 0.92),
        (1.2, 1.8, 0.52),
    ] {
        rock_insts.push(Transform::from_euler_deg(
            Vec3::new(rx, terrain_h(rx, rz) + 0.12 * sc, rz),
            Vec3::new(
                rng.random_range(-12.0..12.0),
                rng.random_range(0.0..360.0),
                rng.random_range(-12.0..12.0),
            ),
            Vec3::splat(sc),
        ));
    }
    let rock_oid = add_obj(
        &mut scene,
        "mossy_boulders",
        boulder,
        Transform::IDENTITY,
        boulder_id,
        budgets,
    );
    scene.objects.get_mut(&rock_oid).unwrap().instances = rock_insts;

    // 4. Weathered fallen log across clearing + instanced shelf fungi
    let log_curve = Curve3D::CatmullRom {
        points: vec![
            Vec3::new(-1.85, terrain_h(-1.85, 2.15) + 0.16, 2.15),
            Vec3::new(-0.65, terrain_h(-0.65, 1.65) + 0.22, 1.65),
            Vec3::new(0.65, terrain_h(0.65, 1.35) + 0.18, 1.35),
            Vec3::new(1.55, terrain_h(1.55, 0.95) + 0.14, 0.95),
        ],
        closed: false,
        tension: 0.2,
    };
    let fallen_log = tube_along_curve(&log_curve, 0.24, 14, 0.02, true, budgets).unwrap();
    add_obj(
        &mut scene,
        "fallen_mossy_log",
        fallen_log,
        Transform::IDENTITY,
        bark_id,
        budgets,
    );

    let shelf_fungus = generate_primitive(
        &PrimitiveSpec::Ellipsoid {
            rx: 0.14,
            ry: 0.032,
            rz: 0.10,
            segments: 12,
            rings: 6,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let fungi_insts: Vec<Transform> = (0..9)
        .map(|i| {
            let t = 0.15 + i as f32 * 0.085;
            let p = log_curve.evaluate(t);
            Transform::from_euler_deg(
                p + Vec3::new(0.0, 0.06 + (i % 2) as f32 * 0.07, 0.22),
                Vec3::new(0.0, rng.random_range(-20.0..20.0), 0.0),
                Vec3::splat(rng.random_range(0.65..1.25)),
            )
        })
        .collect();
    let fg_oid = add_obj(
        &mut scene,
        "log_shelf_fungi",
        shelf_fungus,
        Transform::IDENTITY,
        fungi_id,
        budgets,
    );
    scene.objects.get_mut(&fg_oid).unwrap().instances = fungi_insts;

    // 5. 420 instanced multi-blade curved grass tufts clustered organically across the clearing!
    let mut tuft_blades = Vec::new();
    for bi in 0..5 {
        let ang = (bi as f32 / 5.0) * TAU + 0.3;
        let lean = 0.12 + (bi % 2) as f32 * 0.05;
        let h = 0.36 + (bi % 3) as f32 * 0.07;
        let blade = build_parametric_surface(
            2,
            5,
            false,
            false,
            "grass_blade",
            |u, v| {
                let w = 0.022 * (1.0 - v * 0.90);
                let side = (u - 0.5) * 2.0 * w;
                let fwd = v * v * lean;
                let bx = ang.cos() * fwd - ang.sin() * side + ang.cos() * 0.04;
                let bz = ang.sin() * fwd + ang.cos() * side + ang.sin() * 0.04;
                Vec3::new(bx, v * h, bz)
            },
            |_, v| [0.45 + 0.45 * v, 0.62 + 0.35 * v, 0.28 + 0.22 * v, 1.0],
        );
        tuft_blades.push(blade);
    }
    let tb_refs: Vec<&EditableMesh> = tuft_blades.iter().collect();
    let grass_tuft = join_meshes(&tb_refs);

    let mut grass_insts = Vec::with_capacity(420);
    for _ in 0..420 {
        let r = rng.random_range(0.3..6.2);
        let a = rng.random_range(0.0..TAU);
        let gx = a.cos() * r;
        let gz = a.sin() * r;
        let gy = terrain_h(gx, gz) - 0.02;
        let sc = rng.random_range(0.65..1.45);
        grass_insts.push(Transform::from_euler_deg(
            Vec3::new(gx, gy, gz),
            Vec3::new(0.0, rng.random_range(0.0..360.0), 0.0),
            Vec3::new(sc, sc * rng.random_range(0.8..1.35), sc),
        ));
    }
    let gr_oid = add_obj(
        &mut scene,
        "instanced_grass_tufts",
        grass_tuft,
        Transform::IDENTITY,
        grass_id,
        budgets,
    );
    scene.objects.get_mut(&gr_oid).unwrap().instances = grass_insts;

    let desc = StressAssetDescriptor {
        id: "09_natural_environment".into(),
        title: "Sunlit Woodland Forest Clearing".into(),
        target_tri_min: 15_000,
        target_tri_max: 60_000,
        hero_eye: Vec3::new(4.4, 2.35, 6.4),
        hero_target: Vec3::new(-0.15, 1.45, -0.35),
        hero_fov_deg: 42.0,
        closeup_eye: Vec3::new(0.35, 1.15, 3.65),
        closeup_target: Vec3::new(-0.35, 0.22, 1.55),
        closeup_fov_deg: 36.0,
        secondary_views: vec![(
            "canopy_overview".into(),
            Vec3::new(-5.8, 5.2, 5.8),
            Vec3::new(0.0, 1.8, -0.5),
            44.0,
        )],
        generation_commands: vec![
            "build_parametric_surface(72x72 multi-octave FBM terrain with creek bed & soil-moss vertex blend)".into(),
            "5x forked-branch woodland trees with buttress roots + 420 instanced ruffled foliage canopy clusters".into(),
            "7x instanced displaced mossy granite boulders + tube_along_curve(fallen log) + 9 shelf fungi".into(),
            "420x instanced 5-blade curved grass tufts demonstrating low unique-vertex memory with dense foliage".into(),
        ],
        workarounds_and_notes: vec![
            "Canopy uses instanced ruffled botanical clusters rather than alpha-cutout individual leaf cards; dense instancing keeps unique geometry tiny while expanding rendered triangle throughput.".into(),
            "No wind animation or atmospheric fog scattering pass exists in Milestone I renderer.".into(),
        ],
    };
    (scene, desc)
}

/// Asset 10: Abandoned Futuristic Sci-Fi Corridor (Cinematic Environment).
/// Modular instanced octagonal bulkhead frames, recessed armoured wall bays, industrial floor
/// grating, swept overhead coolant pipes & sagging power cables, sealed armored blast door with
/// frosted viewport & control console, and 12 multi-color cyan/amber cinematic lights.
pub fn build_asset_10_cinematic_environment(
    budgets: &ResourceBudgets,
) -> (Scene, StressAssetDescriptor) {
    let mut scene = Scene::new("10_cinematic_environment");
    scene.apply_lighting_preset(LightingPreset::DramaticCinematic);
    scene.lights.clear(); // Build custom high-contrast multi-light sci-fi corridor lighting!
    scene.environment.sky_zenith = LinearColor::rgb(0.02, 0.04, 0.07);
    scene.environment.sky_horizon = LinearColor::rgb(0.04, 0.08, 0.12);
    scene.environment.ground_color = LinearColor::rgb(0.02, 0.02, 0.03);
    scene.environment.intensity = 0.35;
    scene.environment.ambient_fill = 0.05;

    // Materials
    let mut hull_mat = build_preset_material(MaterialPresetKind::PaintedMetal);
    hull_mat.name = "weathered_bulkhead_steel".into();
    hull_mat.metallic = 0.65;
    hull_mat.roughness = 0.42;
    attach_procedural_maps(
        &mut scene,
        &mut hull_mat,
        ProceduralTextureKind::SurfaceScratches,
        10.0,
        1001,
        1.4,
        LinearColor::from_hex("#232B34").unwrap(),
        LinearColor::from_hex("#45505C").unwrap(),
        512,
        budgets,
    );
    let hull_id = scene.materials.insert_definition(hull_mat);

    let mut floor_mat = build_preset_material(MaterialPresetKind::BrushedSteel);
    floor_mat.name = "industrial_grate_deck".into();
    floor_mat.metallic = 0.84;
    floor_mat.roughness = 0.36;
    floor_mat.uv_scale = Vec2::new(4.0, 14.0);
    attach_procedural_maps(
        &mut scene,
        &mut floor_mat,
        ProceduralTextureKind::Tile,
        8.0,
        1002,
        2.0,
        LinearColor::from_hex("#1B2026").unwrap(),
        LinearColor::from_hex("#394048").unwrap(),
        512,
        budgets,
    );
    let floor_id = scene.materials.insert_definition(floor_mat);

    let mut hazard_mat = MaterialDefinition::new("caution_hazard_trim");
    hazard_mat.roughness = 0.48;
    hazard_mat.metallic = 0.25;
    attach_procedural_maps(
        &mut scene,
        &mut hazard_mat,
        ProceduralTextureKind::Stripes,
        12.0,
        1003,
        0.5,
        LinearColor::from_hex("#16181A").unwrap(),
        LinearColor::from_hex("#C98A16").unwrap(),
        256,
        budgets,
    );
    let hazard_id = scene.materials.insert_definition(hazard_mat);

    let mut pipe_copper = build_preset_material(MaterialPresetKind::Copper);
    pipe_copper.name = "oxidised_coolant_pipe".into();
    pipe_copper.roughness = 0.34;
    pipe_copper.metallic = 0.88;
    let pipe_copper_id = scene.materials.insert_definition(pipe_copper);

    let mut cable_rubber = build_preset_material(MaterialPresetKind::Rubber);
    cable_rubber.name = "insulated_power_cable".into();
    cable_rubber.base_color = LinearColor::from_hex("#14161A").unwrap();
    cable_rubber.roughness = 0.65;
    let cable_id = scene.materials.insert_definition(cable_rubber);

    let mut cyan_led = MaterialDefinition::new("overhead_cyan_strip");
    cyan_led.base_color = LinearColor::rgb(0.42, 0.92, 1.0);
    cyan_led.emissive = LinearColor::rgb(0.32, 0.88, 1.0);
    cyan_led.emissive_strength = 4.6;
    cyan_led.roughness = 0.1;
    let cyan_id = scene.materials.insert_definition(cyan_led);

    let mut amber_led = MaterialDefinition::new("emergency_amber_beacon");
    amber_led.base_color = LinearColor::rgb(1.0, 0.58, 0.14);
    amber_led.emissive = LinearColor::rgb(1.0, 0.46, 0.08);
    amber_led.emissive_strength = 4.2;
    amber_led.roughness = 0.1;
    let amber_id = scene.materials.insert_definition(amber_led);

    let mut frosted_glass = MaterialDefinition::new("reinforced_bay_glass");
    frosted_glass.base_color = LinearColor::rgb(0.45, 0.72, 0.82);
    frosted_glass.roughness = 0.28;
    frosted_glass.opacity = 0.34;
    frosted_glass.alpha_mode = AlphaMode::Blend;
    frosted_glass.extensions.clearcoat = 0.8;
    let glass_id = scene.materials.insert_definition(frosted_glass);

    // Corridor spans Z from +6.0 (camera end) down to -10.0 (armored blast door), width 3.8, height 3.4
    // 1. Industrial catwalk floor deck + recessed cable trench + ceiling deck + side outer shells
    let floor_slab = generate_primitive(
        &PrimitiveSpec::Box {
            width: 3.9,
            height: 0.18,
            depth: 17.0,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "corridor_floor",
        floor_slab,
        Transform::from_translation(Vec3::new(0.0, -0.09, -2.0)),
        floor_id,
        budgets,
    );

    // Raised catwalk grate planks down center + curb trim
    let grate = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 1.65,
                height: 0.06,
                depth: 1.48,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.015,
        1,
        budgets,
    )
    .unwrap();
    let grate_insts: Vec<Transform> = (0..10)
        .map(|i| Transform::from_translation(Vec3::new(0.0, 0.03, 5.2 - i as f32 * 1.60)))
        .collect();
    let gr_oid = add_obj(
        &mut scene,
        "instanced_catwalk_grates",
        grate,
        Transform::IDENTITY,
        floor_id,
        budgets,
    );
    scene.objects.get_mut(&gr_oid).unwrap().instances = grate_insts;

    let ceil_slab = generate_primitive(
        &PrimitiveSpec::Box {
            width: 4.1,
            height: 0.20,
            depth: 17.0,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "corridor_ceiling",
        ceil_slab,
        Transform::from_translation(Vec3::new(0.0, 3.48, -2.0)),
        hull_id,
        budgets,
    );

    for sx in [-1.0_f32, 1.0] {
        let wall = generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.22,
                height: 3.5,
                depth: 17.0,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sx < 0.0 {
                "outer_wall_l"
            } else {
                "outer_wall_r"
            },
            wall,
            Transform::from_translation(Vec3::new(sx * 2.02, 1.72, -2.0)),
            hull_id,
            budgets,
        );
        // Hazard curb strips running along floor-wall edges
        let curb = generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.26,
                height: 0.16,
                depth: 16.4,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sx < 0.0 {
                "hazard_curb_l"
            } else {
                "hazard_curb_r"
            },
            curb,
            Transform::from_translation(Vec3::new(sx * 1.76, 0.08, -2.0)),
            hazard_id,
            budgets,
        );
    }

    // 2. Instanced Heavy Octagonal Structural Bulkhead Frames (9 modular bays)
    let mut rib_parts = Vec::new();
    for (p, s, r) in [
        // Vertical side pillars
        (
            Vec3::new(-1.74, 1.48, 0.0),
            Vec3::new(0.34, 2.30, 0.36),
            Vec3::ZERO,
        ),
        (
            Vec3::new(1.74, 1.48, 0.0),
            Vec3::new(0.34, 2.30, 0.36),
            Vec3::ZERO,
        ),
        // Upper chamfered diagonal struts
        (
            Vec3::new(-1.38, 2.94, 0.0),
            Vec3::new(0.34, 1.06, 0.36),
            Vec3::new(0.0, 0.0, -42.0),
        ),
        (
            Vec3::new(1.38, 2.94, 0.0),
            Vec3::new(0.34, 1.06, 0.36),
            Vec3::new(0.0, 0.0, 42.0),
        ),
        // Ceiling cross-header beam
        (
            Vec3::new(0.0, 3.24, 0.0),
            Vec3::new(2.26, 0.28, 0.38),
            Vec3::ZERO,
        ),
        // Lower chamfered knee gussets
        (
            Vec3::new(-1.62, 0.34, 0.0),
            Vec3::new(0.26, 0.56, 0.34),
            Vec3::new(0.0, 0.0, 26.0),
        ),
        (
            Vec3::new(1.62, 0.34, 0.0),
            Vec3::new(0.26, 0.56, 0.34),
            Vec3::new(0.0, 0.0, -26.0),
        ),
    ] {
        rib_parts.push(
            bevel_mesh(
                &generate_primitive(
                    &PrimitiveSpec::Box {
                        width: s.x,
                        height: s.y,
                        depth: s.z,
                    },
                    &PrimitiveOptions {
                        transform: Transform::from_euler_deg(p, r, Vec3::ONE),
                        ..Default::default()
                    },
                    budgets,
                )
                .unwrap(),
                0.025,
                1,
                budgets,
            )
            .unwrap(),
        );
    }
    let rib_refs: Vec<&EditableMesh> = rib_parts.iter().collect();
    let bulkhead_rib = join_meshes(&rib_refs);
    let rib_insts: Vec<Transform> = (0..9)
        .map(|i| Transform::from_translation(Vec3::new(0.0, 0.0, 5.2 - i as f32 * 1.85)))
        .collect();
    let rb_oid = add_obj(
        &mut scene,
        "instanced_bulkhead_ribs",
        bulkhead_rib,
        Transform::IDENTITY,
        hull_id,
        budgets,
    );
    scene.objects.get_mut(&rb_oid).unwrap().instances = rib_insts;

    // 3. Recessed wall armor tech panels (instanced along both corridor walls)
    let wall_panel = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.14,
                height: 1.42,
                depth: 1.32,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.03,
        1,
        budgets,
    )
    .unwrap();
    let mut panel_insts = Vec::new();
    for i in 0..8 {
        let z = 4.28 - i as f32 * 1.85;
        panel_insts.push(Transform::from_translation(Vec3::new(-1.84, 1.48, z)));
        panel_insts.push(Transform::from_translation(Vec3::new(1.84, 1.48, z)));
    }
    let wp_oid = add_obj(
        &mut scene,
        "instanced_wall_panels",
        wall_panel,
        Transform::IDENTITY,
        floor_id,
        budgets,
    );
    scene.objects.get_mut(&wp_oid).unwrap().instances = panel_insts;

    // 4. Swept overhead coolant pipes + drooping damaged ceiling power cables
    let mut pipe_parts = Vec::new();
    for &(px, py, rad) in &[
        (-1.12_f32, 3.04_f32, 0.075_f32),
        (-0.92, 3.12, 0.052),
        (1.10, 3.04, 0.075),
        (0.92, 3.12, 0.048),
    ] {
        let pc = Curve3D::Polyline {
            points: vec![Vec3::new(px, py, 5.6), Vec3::new(px, py, -9.8)],
            closed: false,
        };
        pipe_parts.push(tube_along_curve(&pc, rad, 12, 0.05, true, budgets).unwrap());
    }
    let pipe_refs: Vec<&EditableMesh> = pipe_parts.iter().collect();
    add_obj(
        &mut scene,
        "overhead_coolant_pipes",
        join_meshes(&pipe_refs),
        Transform::IDENTITY,
        pipe_copper_id,
        budgets,
    );

    let mut cable_parts = Vec::new();
    for &(z0, z1, sx, sag) in &[
        (3.3_f32, 1.5_f32, -1.55_f32, 0.58_f32),
        (-0.4, -2.2, 1.55, 0.72),
        (-4.1, -6.0, -1.52, 0.64),
        (-6.2, -8.1, 1.50, 0.45),
    ] {
        let cc = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sx, 2.75, z0),
                Vec3::new(sx * 0.92, 2.75 - sag * 0.85, z0 * 0.65 + z1 * 0.35),
                Vec3::new(sx * 0.90, 2.75 - sag, 0.5 * (z0 + z1)),
                Vec3::new(sx * 0.94, 2.75 - sag * 0.75, z0 * 0.35 + z1 * 0.65),
                Vec3::new(sx, 2.75, z1),
            ],
            closed: false,
            tension: 0.25,
        };
        cable_parts.push(tube_along_curve(&cc, 0.028, 8, 0.02, true, budgets).unwrap());
    }
    let cab_refs: Vec<&EditableMesh> = cable_parts.iter().collect();
    add_obj(
        &mut scene,
        "sagging_power_cables",
        join_meshes(&cab_refs),
        Transform::IDENTITY,
        cable_id,
        budgets,
    );

    // 5. Far-end Sealed Armored Blast Door + frosted observation glass + security terminal
    let door_frame = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 3.6,
                height: 3.3,
                depth: 0.34,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.04,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "blast_door_wall",
        door_frame,
        Transform::from_translation(Vec3::new(0.0, 1.65, -9.85)),
        hull_id,
        budgets,
    );

    for sx in [-1.0_f32, 1.0] {
        let leaf = bevel_mesh(
            &generate_primitive(
                &PrimitiveSpec::Box {
                    width: 1.08,
                    height: 2.52,
                    depth: 0.24,
                },
                &PrimitiveOptions::default(),
                budgets,
            )
            .unwrap(),
            0.035,
            1,
            budgets,
        )
        .unwrap();
        add_obj(
            &mut scene,
            if sx < 0.0 {
                "blast_leaf_l"
            } else {
                "blast_leaf_r"
            },
            leaf,
            Transform::from_translation(Vec3::new(sx * 0.57, 1.32, -9.58)),
            floor_id,
            budgets,
        );
    }

    // Frosted reinforced glass side bay window
    let bay_glass = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.04,
            height: 1.25,
            depth: 1.24,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "frosted_bay_viewport",
        bay_glass,
        Transform::from_translation(Vec3::new(1.75, 1.62, -3.12)),
        glass_id,
        budgets,
    );

    // Security control pedestal beside blast door
    let console = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.44,
                height: 1.18,
                depth: 0.38,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.03,
        1,
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "security_console",
        console,
        Transform::from_euler_deg(
            Vec3::new(-1.32, 0.59, -8.55),
            Vec3::new(0.0, 26.0, 0.0),
            Vec3::ONE,
        ),
        hull_id,
        budgets,
    );
    let screen = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.36,
            height: 0.24,
            depth: 0.03,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_obj(
        &mut scene,
        "console_screen",
        screen,
        Transform::from_euler_deg(
            Vec3::new(-1.24, 1.24, -8.40),
            Vec3::new(-28.0, 26.0, 0.0),
            Vec3::ONE,
        ),
        cyan_id,
        budgets,
    );

    // 6. Emissive ceiling strips + emergency wall amber sconces + 10 dynamic scene lights!
    let ceil_strip = generate_primitive(
        &PrimitiveSpec::Box {
            width: 1.38,
            height: 0.06,
            depth: 0.20,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let amber_sconce = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.08,
            height: 0.48,
            depth: 0.14,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut cyan_insts = Vec::new();
    let mut amber_insts = Vec::new();
    for i in 0..5 {
        let z = 4.25 - i as f32 * 3.20;
        cyan_insts.push(Transform::from_translation(Vec3::new(0.0, 3.34, z)));
        scene.lights.push(Light {
            name: format!("corridor_cyan_pool_{i}"),
            kind: LightKind::Point {
                position: Vec3::new(0.0, 3.05, z),
                range: 7.5,
            },
            color: LinearColor::rgb(0.45, 0.88, 1.0),
            intensity: if i == 2 { 1.4 } else { 4.2 }, // flickering dim mid-bay
            casts_shadows: false,
            enabled: true,
        });
    }
    for (i, z) in [2.45_f32, -1.25, -4.95, -8.65].into_iter().enumerate() {
        let sx = if i % 2 == 0 { -1.72 } else { 1.72 };
        amber_insts.push(Transform::from_translation(Vec3::new(sx, 1.56, z)));
        scene.lights.push(Light {
            name: format!("emergency_amber_{i}"),
            kind: LightKind::Point {
                position: Vec3::new(sx * 0.85, 1.56, z),
                range: 5.0,
            },
            color: LinearColor::rgb(1.0, 0.48, 0.12),
            intensity: 3.4,
            casts_shadows: false,
            enabled: true,
        });
    }
    // Primary directional shaft casting crisp shadow from overhead maintenance breach near blast door
    scene.lights.push(Light {
        name: "breach_key_shaft".into(),
        kind: LightKind::Directional {
            direction: normalize_safe(Vec3::new(0.24, -0.82, 0.52), Vec3::NEG_Y),
        },
        color: LinearColor::rgb(0.68, 0.88, 1.0),
        intensity: 1.85,
        casts_shadows: true,
        enabled: true,
    });
    let cs_oid = add_obj(
        &mut scene,
        "overhead_cyan_fixtures",
        ceil_strip,
        Transform::IDENTITY,
        cyan_id,
        budgets,
    );
    scene.objects.get_mut(&cs_oid).unwrap().instances = cyan_insts;
    let as_oid = add_obj(
        &mut scene,
        "emergency_amber_sconces",
        amber_sconce,
        Transform::IDENTITY,
        amber_id,
        budgets,
    );
    scene.objects.get_mut(&as_oid).unwrap().instances = amber_insts;

    let desc = StressAssetDescriptor {
        id: "10_cinematic_environment".into(),
        title: "Abandoned Sci-Fi Station Corridor".into(),
        target_tri_min: 12_000,
        target_tri_max: 55_000,
        hero_eye: Vec3::new(0.22, 1.38, 4.95),
        hero_target: Vec3::new(-0.04, 1.32, -9.40),
        hero_fov_deg: 52.0,
        closeup_eye: Vec3::new(0.68, 1.32, -6.15),
        closeup_target: Vec3::new(-0.48, 1.24, -9.15),
        closeup_fov_deg: 46.0,
        secondary_views: vec![(
            "reverse_pipe_perspective".into(),
            Vec3::new(-0.85, 1.15, -7.80),
            Vec3::new(0.25, 2.05, 3.80),
            54.0,
        )],
        generation_commands: vec![
            "9x instanced bevelled octagonal bulkhead frames + 16x instanced recessed wall armor panels".into(),
            "10x instanced catwalk floor grates + hazard trim + sealed double-leaf blast door + console".into(),
            "tube_along_curve(4 overhead copper coolant pipes + 4 sagging power cables)".into(),
            "10 dynamic multi-color cyan/amber corridor point lights + directional shaft + bloom emissives".into(),
        ],
        workarounds_and_notes: vec![
            "Atmospheric volumetric light shafts and screen-space reflections (SSR) are not implemented in Milestone I; glossy metallic deck reflections rely on direct multi-light specular lobes + bloom.".into(),
            "Point lights do not cast per-light shadows (only the primary directional light writes to the PCF shadow map).".into(),
        ],
    };
    (scene, desc)
}
