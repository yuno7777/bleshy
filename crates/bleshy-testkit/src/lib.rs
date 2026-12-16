//! Reproducible procedural asset builders for Phase 2 (Section 25), Phase 3 (Section 44),
//! Phase 4 (Section 63), and Milestone I (Section 70) demonstrations and regression tests.

#![forbid(unsafe_code)]

pub mod heldout_assets;
pub mod material_lab;
pub mod stress_assets;
pub mod stress_assets_env;

use bleshy_core::{CancellationToken, ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    Axis, BooleanOp, BooleanOptions, Curve3D, Modifier, PrimitiveSpec, SdfExtractMethod,
    SdfExtractOptions, SdfNode, bevel_mesh, catmull_clark, execute_boolean, extract_sdf_mesh,
    generate_primitive, inset_faces, radial_array, smooth_taubin, sweep_profile, tube_along_curve,
};
use bleshy_material::{
    ColorRamp, MaterialDefinition, MaterialPresetKind, build_preset_material, list_presets,
};
use bleshy_math::{Aabb, LinearColor, Quat, Transform, Vec2, Vec3};
use bleshy_mesh::{EditableMesh, unwrap_angle_charts};
use bleshy_scene::{LightingPreset, MeshAsset, Scene};
use bleshy_texture::{
    BakeOptions, DisplaceOptions, ProceduralTextureKind, ProceduralTextureSpec,
    bake_ambient_occlusion, bake_high_to_low_normal, displace_mesh_with_texture,
    generate_procedural_texture, height_to_normal_texture,
};
use std::f32::consts::PI;

fn add_part(
    scene: &mut Scene,
    name: &str,
    editable: EditableMesh,
    transform: Transform,
    material: MaterialDefinition,
    budgets: &ResourceBudgets,
) -> bleshy_core::ObjectId {
    let mid = scene.add_mesh(MeshAsset::from_editable(name, editable));
    let mat_id = scene.materials.insert_definition(material);
    let oid = scene
        .create_object(name, Some(mid), transform, None, budgets)
        .expect("create_object");
    scene.assign_material(oid, 0, mat_id).expect("assign_mat");
    oid
}

fn add_studio_floor(scene: &mut Scene, y: f32, budgets: &ResourceBudgets) {
    let floor = generate_primitive(
        &PrimitiveSpec::Disk {
            radius: 4.5,
            segments: 48,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut mat = MaterialDefinition::new("studio_cyclorama");
    mat.base_color = LinearColor::from_hex("#2B2F38").unwrap();
    mat.roughness = 0.68;
    mat.metallic = 0.05;
    add_part(
        scene,
        "studio_floor",
        floor,
        Transform::from_translation(Vec3::new(0.0, y, 0.0)),
        mat,
        budgets,
    );
}

/// Phase 2.1 / 4.1: Rounded CNC mechanical enclosure with CSG bay, bevelled bezel, brass fasteners & emissive LED.
pub fn build_mechanical_enclosure(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("mechanical_enclosure");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_studio_floor(&mut scene, -0.36, budgets);

    let body = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 1.5,
            height: 0.64,
            depth: 1.0,
            radius: 0.08,
            segments: 3,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let cutter = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.95,
            height: 0.34,
            depth: 0.4,
        },
        &PrimitiveOptions {
            transform: Transform::from_translation(Vec3::new(-0.12, 0.04, 0.42)),
            ..Default::default()
        },
        budgets,
    )
    .unwrap();
    let (chassis, _) = execute_boolean(
        &body,
        &cutter,
        BooleanOp::Difference,
        BooleanOptions::default(),
        budgets,
    )
    .unwrap_or((
        body,
        bleshy_geometry::BooleanReport {
            op: BooleanOp::Difference,
            used_fallback: false,
            used_bvh_localization: false,
            localized_lhs_tris: 0,
            localized_rhs_tris: 0,
            passthrough_tris: 0,
            warnings: vec![],
            stats: bleshy_mesh::RenderMesh::empty().compute_stats(),
        },
    ));

    let mut steel = build_preset_material(MaterialPresetKind::BrushedSteel);
    if let Ok(scratches) = generate_procedural_texture(
        &ProceduralTextureSpec {
            name: "brushed_height".into(),
            kind: ProceduralTextureKind::SurfaceScratches,
            role: TextureRole::Height,
            width: 256,
            height: 256,
            scale: 12.0,
            ..Default::default()
        },
        budgets,
    ) && let Ok(nm) = height_to_normal_texture(&scratches, 1.4, budgets)
    {
        steel.textures.normal = Some(scene.add_texture(nm));
        steel.normal_strength = 0.45;
    }
    add_part(
        &mut scene,
        "chassis",
        chassis,
        Transform::IDENTITY,
        steel,
        budgets,
    );

    // Painted navy face-plate inside front recess
    let mut faceplate = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.90,
            height: 0.30,
            depth: 0.06,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let _ = inset_faces(&mut faceplate, &[0], 0.12, -0.02);
    add_part(
        &mut scene,
        "faceplate",
        faceplate,
        Transform::from_translation(Vec3::new(-0.12, 0.04, 0.30)),
        build_preset_material(MaterialPresetKind::PaintedMetal),
        budgets,
    );

    // Knurled rotary dial + emissive status ring
    let dial = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.14,
            height: 0.14,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "rotary_dial",
        dial,
        Transform::from_euler_deg(
            Vec3::new(0.50, 0.04, 0.50),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        build_preset_material(MaterialPresetKind::Copper),
        budgets,
    );

    let led_ring = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.16,
            minor_radius: 0.015,
            major_segments: 28,
            minor_segments: 10,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut led_mat = MaterialDefinition::new("status_led");
    led_mat.base_color = LinearColor::rgb(0.05, 0.78, 0.96);
    led_mat.emissive = LinearColor::rgb(0.12, 0.85, 1.0);
    led_mat.emissive_strength = 3.2;
    add_part(
        &mut scene,
        "status_ring",
        led_ring,
        Transform::from_euler_deg(
            Vec3::new(0.50, 0.04, 0.50),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        led_mat,
        budgets,
    );

    // Top cooling fins via linear array
    let fin = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.04,
            height: 0.07,
            depth: 0.72,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let fins = bleshy_geometry::linear_array(&fin, 10, Vec3::new(0.10, 0.0, 0.0), budgets).unwrap();
    add_part(
        &mut scene,
        "heatsink_fins",
        fins,
        Transform::from_translation(Vec3::new(-0.45, 0.35, 0.0)),
        build_preset_material(MaterialPresetKind::Aluminium),
        budgets,
    );

    // Rubber feet
    let foot = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.08,
            height: 0.06,
            segments: 16,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for (i, pos) in [
        Vec3::new(-0.56, -0.33, 0.34),
        Vec3::new(0.56, -0.33, 0.34),
        Vec3::new(-0.56, -0.33, -0.34),
        Vec3::new(0.56, -0.33, -0.34),
    ]
    .into_iter()
    .enumerate()
    {
        add_part(
            &mut scene,
            &format!("foot_{i}"),
            foot.clone(),
            Transform::from_translation(pos),
            build_preset_material(MaterialPresetKind::Rubber),
            budgets,
        );
    }

    scene
}

/// Phase 2.2: Sci-fi helmet / robotic head unit.
pub fn build_scifi_helmet(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("scifi_helmet");
    scene.apply_lighting_preset(LightingPreset::DramaticCinematic);
    add_studio_floor(&mut scene, -0.68, budgets);

    // Smooth lathed helmet shell
    let shell_profile = vec![
        [0.42, -0.55],
        [0.56, -0.32],
        [0.64, -0.05],
        [0.63, 0.25],
        [0.54, 0.50],
        [0.36, 0.68],
        [0.16, 0.76],
        [0.0, 0.78],
    ];
    let dome = generate_primitive(
        &PrimitiveSpec::Lathe {
            profile: shell_profile,
            segments: 32,
            closed: false,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "helmet_shell",
        dome,
        Transform::IDENTITY,
        build_preset_material(MaterialPresetKind::Ceramic),
        budgets,
    );

    // Recessed gold reflective visor
    let visor = generate_primitive(
        &PrimitiveSpec::Superellipsoid {
            rx: 0.56,
            ry: 0.24,
            rz: 0.54,
            e1: 0.55,
            e2: 0.65,
            segments: 28,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut visor_mat = build_preset_material(MaterialPresetKind::Gold);
    visor_mat.roughness = 0.08;
    add_part(
        &mut scene,
        "visor",
        visor,
        Transform::from_translation(Vec3::new(0.0, 0.08, 0.18)),
        visor_mat,
        budgets,
    );

    // Sculpted jaw guard + dorsal crest
    let jaw = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.72,
            height: 0.28,
            depth: 0.62,
            radius: 0.06,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "jaw_guard",
        jaw,
        Transform::from_euler_deg(
            Vec3::new(0.0, -0.36, 0.22),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        build_preset_material(MaterialPresetKind::PaintedMetal),
        budgets,
    );

    let crest_curve = Curve3D::BezierCubic {
        p0: Vec3::new(0.0, 0.36, 0.55),
        p1: Vec3::new(0.0, 0.88, 0.30),
        p2: Vec3::new(0.0, 0.90, -0.35),
        p3: Vec3::new(0.0, 0.15, -0.66),
    };
    let crest = sweep_profile(
        &crest_curve,
        &[
            Vec2::new(-0.04, -0.05),
            Vec2::new(0.04, -0.05),
            Vec2::new(0.02, 0.07),
            Vec2::new(-0.02, 0.07),
        ],
        0.015,
        true,
        true,
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "dorsal_crest",
        crest,
        Transform::IDENTITY,
        build_preset_material(MaterialPresetKind::BrushedSteel),
        budgets,
    );

    // Twin ear comms pods + cyan emissive ring
    let pod = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.17,
            height: 0.14,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for sx in [-1.0_f32, 1.0_f32] {
        add_part(
            &mut scene,
            if sx < 0.0 { "ear_pod_l" } else { "ear_pod_r" },
            pod.clone(),
            Transform::from_euler_deg(
                Vec3::new(sx * 0.64, -0.04, -0.02),
                Vec3::new(0.0, 0.0, 90.0),
                Vec3::ONE,
            ),
            build_preset_material(MaterialPresetKind::PolishedSteel),
            budgets,
        );
    }

    // Neck collar stand
    let collar = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.46,
            top_radius: 0.38,
            height: 0.18,
            segments: 28,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "neck_collar",
        collar,
        Transform::from_translation(Vec3::new(0.0, -0.58, 0.0)),
        build_preset_material(MaterialPresetKind::Rubber),
        budgets,
    );

    scene
}

/// Phase 2.3 / 4.2: Fabric-covered mid-century modern armchair with walnut frame & procedural weave.
pub fn build_armchair_furniture(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("modern_armchair");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_studio_floor(&mut scene, 0.0, budgets);

    let mut wood = build_preset_material(MaterialPresetKind::Wood);
    if let Ok(wt) = generate_procedural_texture(
        &ProceduralTextureSpec {
            name: "walnut_grain".into(),
            kind: ProceduralTextureKind::WoodGrain,
            role: TextureRole::BaseColor,
            width: 256,
            height: 256,
            scale: 6.0,
            ramp: Some(ColorRamp::two_stop(
                LinearColor::from_hex("#452513").unwrap(),
                LinearColor::from_hex("#87522E").unwrap(),
            )),
            ..Default::default()
        },
        budgets,
    ) {
        wood.textures.base_color = Some(scene.add_texture(wt));
    }

    let mut fabric = build_preset_material(MaterialPresetKind::Denim);
    if let Ok(weave) = generate_procedural_texture(
        &ProceduralTextureSpec {
            name: "denim_weave".into(),
            kind: ProceduralTextureKind::FabricWeave,
            role: TextureRole::Height,
            width: 256,
            height: 256,
            scale: 10.0,
            ..Default::default()
        },
        budgets,
    ) && let Ok(wn) = height_to_normal_texture(&weave, 1.8, budgets)
    {
        fabric.textures.normal = Some(scene.add_texture(wn));
        fabric.normal_strength = 0.6;
    }

    // Tapered walnut legs
    let leg = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.025,
            top_radius: 0.042,
            height: 0.44,
            segments: 16,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    for (i, (pos, rot)) in [
        (Vec3::new(-0.36, 0.21, 0.34), Vec3::new(7.0, 0.0, -6.0)),
        (Vec3::new(0.36, 0.21, 0.34), Vec3::new(7.0, 0.0, 6.0)),
        (Vec3::new(-0.36, 0.21, -0.34), Vec3::new(-9.0, 0.0, -6.0)),
        (Vec3::new(0.36, 0.21, -0.34), Vec3::new(-9.0, 0.0, 6.0)),
    ]
    .into_iter()
    .enumerate()
    {
        add_part(
            &mut scene,
            &format!("leg_{i}"),
            leg.clone(),
            Transform::from_euler_deg(pos, rot, Vec3::ONE),
            wood.clone(),
            budgets,
        );
    }

    // Plush subdivided seat & angled backrest cushions
    let seat_base = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.78,
            height: 0.18,
            depth: 0.72,
            radius: 0.06,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let seat = catmull_clark(&seat_base, 1, budgets).unwrap();
    add_part(
        &mut scene,
        "seat_cushion",
        seat,
        Transform::from_translation(Vec3::new(0.0, 0.48, 0.02)),
        fabric.clone(),
        budgets,
    );

    let back_base = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.76,
            height: 0.62,
            depth: 0.16,
            radius: 0.06,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let back = catmull_clark(&back_base, 1, budgets).unwrap();
    add_part(
        &mut scene,
        "back_cushion",
        back,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.84, -0.30),
            Vec3::new(-14.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        fabric,
        budgets,
    );

    // Swept walnut armrests via RMF curve tubes
    for sx in [-1.0_f32, 1.0_f32] {
        let arm_curve = Curve3D::CatmullRom {
            points: vec![
                Vec3::new(sx * 0.42, 0.42, 0.34),
                Vec3::new(sx * 0.43, 0.68, 0.32),
                Vec3::new(sx * 0.43, 0.70, -0.02),
                Vec3::new(sx * 0.42, 0.66, -0.34),
                Vec3::new(sx * 0.40, 0.44, -0.36),
            ],
            closed: false,
            tension: 0.25,
        };
        let arm = tube_along_curve(&arm_curve, 0.036, 14, 0.012, true, budgets).unwrap();
        add_part(
            &mut scene,
            if sx < 0.0 { "armrest_l" } else { "armrest_r" },
            arm,
            Transform::IDENTITY,
            wood.clone(),
            budgets,
        );
    }

    scene
}

/// Phase 2.4: Classical limestone architectural archway with curved arch sweep & cornice.
pub fn build_architectural_archway(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("architectural_archway");
    scene.apply_lighting_preset(LightingPreset::OutdoorDaylight);
    add_studio_floor(&mut scene, 0.0, budgets);

    let stone = build_preset_material(MaterialPresetKind::Stone);
    let plinth = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.48,
                height: 0.24,
                depth: 0.48,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap(),
        0.025,
        1,
        budgets,
    )
    .unwrap();
    let shaft = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.16,
            height: 1.5,
            segments: 24,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();

    for sx in [-1.0_f32, 1.0_f32] {
        let x = sx * 0.78;
        add_part(
            &mut scene,
            &format!("plinth_{sx}"),
            plinth.clone(),
            Transform::from_translation(Vec3::new(x, 0.12, 0.0)),
            stone.clone(),
            budgets,
        );
        add_part(
            &mut scene,
            &format!("column_{sx}"),
            shaft.clone(),
            Transform::from_translation(Vec3::new(x, 0.98, 0.0)),
            stone.clone(),
            budgets,
        );
        add_part(
            &mut scene,
            &format!("capital_{sx}"),
            plinth.clone(),
            Transform::from_translation(Vec3::new(x, 1.78, 0.0)),
            stone.clone(),
            budgets,
        );
    }

    // Semi-circular arch swept along curve
    let arch_pts: Vec<Vec3> = (0..=16)
        .map(|i| {
            let a = (i as f32 / 16.0) * PI;
            Vec3::new(0.78 * a.cos(), 1.84 + 0.78 * a.sin(), 0.0)
        })
        .collect();
    let arch_curve = Curve3D::CatmullRom {
        points: arch_pts,
        closed: false,
        tension: 0.1,
    };
    let arch = sweep_profile(
        &arch_curve,
        &[
            Vec2::new(-0.18, -0.20),
            Vec2::new(0.18, -0.20),
            Vec2::new(0.18, 0.20),
            Vec2::new(-0.18, 0.20),
        ],
        0.015,
        true,
        true,
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "arch_vault",
        arch,
        Transform::IDENTITY,
        stone.clone(),
        budgets,
    );

    let keystone = bevel_mesh(
        &generate_primitive(
            &PrimitiveSpec::Box {
                width: 0.28,
                height: 0.34,
                depth: 0.48,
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
    add_part(
        &mut scene,
        "keystone",
        keystone,
        Transform::from_translation(Vec3::new(0.0, 2.66, 0.0)),
        build_preset_material(MaterialPresetKind::Concrete),
        budgets,
    );

    scene
}

/// Phase 2.5: Decorative geometric radial-array twisted metallic pavilion sculpture.
pub fn build_decorative_structure(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("decorative_lattice");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_studio_floor(&mut scene, -0.05, budgets);

    let rib_curve = Curve3D::BezierCubic {
        p0: Vec3::new(0.62, 0.0, 0.0),
        p1: Vec3::new(0.72, 0.55, 0.35),
        p2: Vec3::new(0.32, 1.15, 0.48),
        p3: Vec3::new(0.14, 1.55, 0.0),
    };
    let rib = tube_along_curve(&rib_curve, 0.032, 10, 0.015, true, budgets).unwrap();
    let lattice = radial_array(&rib, 12, Axis::Y, 360.0, budgets).unwrap();
    add_part(
        &mut scene,
        "brass_ribs",
        lattice,
        Transform::IDENTITY,
        build_preset_material(MaterialPresetKind::Gold),
        budgets,
    );

    let core = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.28,
            minor_radius: 0.06,
            major_segments: 32,
            minor_segments: 14,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "inner_ring",
        core,
        Transform::from_translation(Vec3::new(0.0, 0.78, 0.0)),
        build_preset_material(MaterialPresetKind::Copper),
        budgets,
    );

    let plinth = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.78,
            height: 0.12,
            segments: 36,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "plinth",
        plinth,
        Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
        build_preset_material(MaterialPresetKind::Ceramic),
        budgets,
    );

    scene
}

/// Phase 2.6: Curved organic sculptural vessel generated via Smooth-Union SDF + Dual Contouring.
pub fn build_organic_sdf_vessel(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("organic_sdf_vessel");
    scene.apply_lighting_preset(LightingPreset::SoftPortrait);
    add_studio_floor(&mut scene, -0.78, budgets);

    let sdf = SdfNode::Difference {
        a: Box::new(SdfNode::SmoothUnion {
            a: Box::new(SdfNode::SmoothUnion {
                a: Box::new(SdfNode::Sphere { radius: 0.58 }),
                b: Box::new(SdfNode::Transform {
                    transform: Transform::from_translation(Vec3::new(0.0, 0.52, 0.0)),
                    child: Box::new(SdfNode::Cylinder {
                        radius: 0.24,
                        half_height: 0.36,
                    }),
                }),
                k: 0.24,
            }),
            b: Box::new(SdfNode::Transform {
                transform: Transform::from_euler_deg(
                    Vec3::new(0.45, 0.25, 0.0),
                    Vec3::new(0.0, 0.0, 15.0),
                    Vec3::ONE,
                ),
                child: Box::new(SdfNode::Torus {
                    major_radius: 0.28,
                    minor_radius: 0.065,
                }),
            }),
            k: 0.12,
        }),
        b: Box::new(SdfNode::Transform {
            transform: Transform::from_translation(Vec3::new(0.0, 0.65, 0.0)),
            child: Box::new(SdfNode::Cylinder {
                radius: 0.15,
                half_height: 0.45,
            }),
        }),
    };

    let mut vessel = extract_sdf_mesh(
        &sdf,
        &SdfExtractOptions {
            bounds: Aabb::new(Vec3::new(-0.9, -0.75, -0.9), Vec3::new(1.0, 1.05, 0.9)),
            resolution: [38, 38, 38],
            iso_level: 0.0,
            method: SdfExtractMethod::DualContouring,
        },
        budgets,
        &CancellationToken::new(),
    )
    .unwrap();
    smooth_taubin(&mut vessel, 3, 0.35, 0.37, false);
    add_part(
        &mut scene,
        "organic_vessel",
        vessel,
        Transform::IDENTITY,
        build_preset_material(MaterialPresetKind::Ceramic),
        budgets,
    );

    scene
}

/// Phase 2.7 / 3.8 / 4.5: Exploratory multi-component stylised character bust (PBR or Anime Toon).
pub fn build_stylised_character_bust(stylised_anime: bool, budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new(if stylised_anime {
        "stylised_bust_anime"
    } else {
        "stylised_bust_pbr"
    });
    scene.apply_lighting_preset(if stylised_anime {
        LightingPreset::StylisedCharacter
    } else {
        LightingPreset::SoftPortrait
    });
    add_studio_floor(&mut scene, -0.72, budgets);

    let skin = build_preset_material(if stylised_anime {
        MaterialPresetKind::AnimeSkin
    } else {
        MaterialPresetKind::Skin
    });
    let hair = build_preset_material(if stylised_anime {
        MaterialPresetKind::AnimeHair
    } else {
        MaterialPresetKind::Hair
    });
    let jacket = build_preset_material(if stylised_anime {
        MaterialPresetKind::StylisedClothing
    } else {
        MaterialPresetKind::Denim
    });
    let trim = build_preset_material(MaterialPresetKind::Gold);

    // Head cranium + subtly tapered chin via superellipsoid
    let head = generate_primitive(
        &PrimitiveSpec::Superellipsoid {
            rx: 0.25,
            ry: 0.31,
            rz: 0.27,
            e1: 0.92,
            e2: 0.92,
            segments: 28,
            rings: 20,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "head",
        head,
        Transform::from_translation(Vec3::new(0.0, 0.32, 0.0)),
        skin.clone(),
        budgets,
    );

    // Subtle sculpted nose & ears
    let nose = generate_primitive(
        &PrimitiveSpec::Cone {
            radius: 0.036,
            height: 0.095,
            segments: 12,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "nose",
        nose,
        Transform::from_euler_deg(
            Vec3::new(0.0, 0.28, 0.265),
            Vec3::new(72.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        skin.clone(),
        budgets,
    );

    // Stylised dark eyes with glossy specular highlights
    let eye = generate_primitive(
        &PrimitiveSpec::Sphere {
            radius: 0.034,
            segments: 16,
            rings: 12,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut eye_mat = MaterialDefinition::new("eye_iris");
    eye_mat.base_color = LinearColor::from_hex("#1B2848").unwrap();
    eye_mat.roughness = 0.08;
    eye_mat.extensions.clearcoat = 1.0;
    for sx in [-1.0_f32, 1.0_f32] {
        add_part(
            &mut scene,
            if sx < 0.0 { "eye_l" } else { "eye_r" },
            eye.clone(),
            Transform::from_translation(Vec3::new(sx * 0.095, 0.33, 0.235)),
            eye_mat.clone(),
            budgets,
        );
    }

    // Neck + draped jacket bust shoulders
    let neck = generate_primitive(
        &PrimitiveSpec::Cylinder {
            radius: 0.095,
            height: 0.22,
            segments: 20,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "neck",
        neck,
        Transform::from_translation(Vec3::new(0.0, 0.0, -0.02)),
        skin,
        budgets,
    );

    let torso = generate_primitive(
        &PrimitiveSpec::Superellipsoid {
            rx: 0.44,
            ry: 0.34,
            rz: 0.24,
            e1: 0.65,
            e2: 0.85,
            segments: 28,
            rings: 18,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "jacket_torso",
        torso,
        Transform::from_translation(Vec3::new(0.0, -0.34, -0.02)),
        jacket.clone(),
        budgets,
    );

    // Collar + metallic trim brooch
    let collar = generate_primitive(
        &PrimitiveSpec::Torus {
            major_radius: 0.145,
            minor_radius: 0.042,
            major_segments: 24,
            minor_segments: 12,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "jacket_collar",
        collar,
        Transform::from_euler_deg(
            Vec3::new(0.0, -0.07, 0.0),
            Vec3::new(12.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        jacket,
        budgets,
    );
    let clasp = generate_primitive(
        &PrimitiveSpec::Sphere {
            radius: 0.045,
            segments: 16,
            rings: 12,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "metallic_clasp",
        clasp,
        Transform::from_translation(Vec3::new(0.0, -0.14, 0.19)),
        trim,
        budgets,
    );

    // Hair crown + 9 sculpted curved hair locks via RMF tubes!
    let crown = generate_primitive(
        &PrimitiveSpec::Ellipsoid {
            rx: 0.275,
            ry: 0.28,
            rz: 0.295,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "hair_crown",
        crown,
        Transform::from_translation(Vec3::new(0.0, 0.40, -0.04)),
        hair.clone(),
        budgets,
    );

    for i in 0..9 {
        let ang = -2.2 + (i as f32 / 8.0) * 4.4;
        let (sa, ca) = ang.sin_cos();
        let lock_curve = Curve3D::BezierCubic {
            p0: Vec3::new(sa * 0.10, 0.64, -ca * 0.10 - 0.02),
            p1: Vec3::new(sa * 0.28, 0.52, -ca * 0.28),
            p2: Vec3::new(sa * 0.32, 0.24, -ca * 0.30),
            p3: Vec3::new(sa * 0.27, -0.04, -ca * 0.26),
        };
        let lock = tube_along_curve(&lock_curve, 0.068, 10, 0.02, true, budgets).unwrap();
        add_part(
            &mut scene,
            &format!("hair_lock_{i}"),
            lock,
            Transform::IDENTITY,
            hair.clone(),
            budgets,
        );
    }

    // Front swept bangs
    for (idx, sx) in [-0.14_f32, -0.04, 0.06, 0.15].into_iter().enumerate() {
        let bang = Curve3D::BezierCubic {
            p0: Vec3::new(sx * 0.4, 0.62, 0.08),
            p1: Vec3::new(sx * 1.0, 0.56, 0.24),
            p2: Vec3::new(sx * 1.15, 0.44, 0.29),
            p3: Vec3::new(sx * 0.9, 0.34, 0.27),
        };
        let lock = tube_along_curve(&bang, 0.045, 10, 0.015, true, budgets).unwrap();
        add_part(
            &mut scene,
            &format!("bang_{idx}"),
            lock,
            Transform::IDENTITY,
            hair.clone(),
            budgets,
        );
    }

    // Pedestal base
    let base = generate_primitive(
        &PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.36,
            top_radius: 0.28,
            height: 0.14,
            segments: 28,
            capped: true,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    add_part(
        &mut scene,
        "bust_pedestal",
        base,
        Transform::from_translation(Vec3::new(0.0, -0.65, 0.0)),
        build_preset_material(MaterialPresetKind::Stone),
        budgets,
    );

    scene
}

/// Phase 3: Rough vs Polished material calibration row + Glass transparency + HDR Metals.
pub fn build_pbr_calibration_scene(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("pbr_material_calibration");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_studio_floor(&mut scene, -0.52, budgets);

    let sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.42,
            segments: 32,
            rings: 22,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("calib_sphere", sphere));

    let presets = [
        (MaterialPresetKind::PolishedSteel, -2.0, 0.0),
        (MaterialPresetKind::Gold, -1.0, 0.0),
        (MaterialPresetKind::Copper, 0.0, 0.0),
        (MaterialPresetKind::PaintedMetal, 1.0, 0.0),
        (MaterialPresetKind::Glass, 2.0, 0.0),
    ];
    for (kind, x, z) in presets {
        let mat_id = scene
            .materials
            .insert_definition(build_preset_material(kind));
        let oid = scene
            .create_object(
                format!("{kind:?}"),
                Some(mid),
                Transform::from_translation(Vec3::new(x, 0.0, z)),
                None,
                budgets,
            )
            .unwrap();
        scene.assign_material(oid, 0, mat_id).unwrap();
    }
    scene
}

/// Phase 3: 100-instance geometry stress scene verifying GPU instanced batching.
pub fn build_instanced_stress_scene(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("instanced_stress_100");
    scene.apply_lighting_preset(LightingPreset::OutdoorDaylight);
    add_studio_floor(&mut scene, -0.4, budgets);

    let elem = generate_primitive(
        &PrimitiveSpec::RoundedCube {
            width: 0.45,
            height: 0.45,
            depth: 0.45,
            radius: 0.07,
            segments: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("instanced_cube", elem));
    let mat_id = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::Gold));
    let oid = scene
        .create_object(
            "cube_grid_100",
            Some(mid),
            Transform::IDENTITY,
            None,
            budgets,
        )
        .unwrap();
    scene.assign_material(oid, 0, mat_id).unwrap();

    let mut instances = Vec::with_capacity(100);
    for gz in 0..10 {
        for gx in 0..10 {
            let fx = (gx as f32 - 4.5) * 0.72;
            let fz = (gz as f32 - 4.5) * 0.72;
            let wave = ((gx as f32 * 0.6).sin() + (gz as f32 * 0.6).cos()) * 0.35;
            instances.push(Transform {
                translation: Vec3::new(fx, wave.max(0.0), fz),
                rotation: Quat::from_rotation_y((gx + gz) as f32 * 0.25),
                scale: Vec3::new(1.0, 0.6 + (wave + 0.7) * 0.8, 1.0),
            });
        }
    }
    scene.objects.get_mut(&oid).unwrap().instances = instances;
    scene
}

/// Phase 4: High-poly sculpted sphere baked onto low-poly UV sphere (proves high-to-low normal + AO baking).
pub fn build_baked_high_to_low_scene(
    budgets: &ResourceBudgets,
) -> (Scene, bleshy_texture::BakeReport) {
    let mut scene = Scene::new("high_to_low_baked_asset");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_studio_floor(&mut scene, -0.68, budgets);

    let mut low = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.58,
            subdivisions: 2,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap()
    .to_render_mesh();
    unwrap_angle_charts(&mut low, 55.0, 512, 4);

    let mut high = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 0.58,
            subdivisions: 4,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap()
    .to_render_mesh();
    let bump = generate_procedural_texture(
        &ProceduralTextureSpec {
            name: "sculpt_voronoi".into(),
            kind: ProceduralTextureKind::Voronoi,
            role: TextureRole::Height,
            width: 256,
            height: 256,
            scale: 6.0,
            ..Default::default()
        },
        budgets,
    )
    .unwrap();
    displace_mesh_with_texture(
        &mut high,
        &bump,
        None,
        &DisplaceOptions {
            strength: 0.09,
            mid_level: 0.4,
            direction: None,
        },
    );

    let opts = BakeOptions {
        width: 512,
        height: 512,
        padding_px: 4,
        max_ray_distance: 0.22,
        cage_offset: 0.12,
        ao_samples: 16,
        ao_radius: 0.5,
        seed: 77,
    };
    let cancel = CancellationToken::new();
    let (normal_map, report) =
        bake_high_to_low_normal(&low, &high, &opts, budgets, &cancel).unwrap();
    let (ao_map, _) = bake_ambient_occlusion(&low, &opts, budgets, &cancel).unwrap();

    let n_id = scene.add_texture(normal_map);
    let ao_id = scene.add_texture(ao_map);
    let mut mat = build_preset_material(MaterialPresetKind::Copper);
    mat.textures.normal = Some(n_id);
    mat.textures.occlusion = Some(ao_id);
    mat.normal_strength = 1.25;

    let low_mid = scene.add_mesh(MeshAsset::from_render("low_poly_baked", low));
    let mat_id = scene.materials.insert_definition(mat);
    let oid = scene
        .create_object(
            "baked_copper_orb",
            Some(low_mid),
            Transform::IDENTITY,
            None,
            budgets,
        )
        .unwrap();
    scene.assign_material(oid, 0, mat_id).unwrap();

    // Non-destructive modifier showcase: add subtle Smooth disabled vs ready
    let _ = scene.objects.get_mut(&oid).unwrap().modifiers.push(
        "subtle_scale",
        Modifier::Transform {
            transform: Transform::IDENTITY,
        },
        budgets,
    );
    scene
        .objects
        .get_mut(&oid)
        .unwrap()
        .modifiers
        .remove(0)
        .ok();

    (scene, report)
}

/// Phase 4: Complete 22-material starter library showcase grid (all 22 presets in one render).
pub fn build_22_material_library_showcase(budgets: &ResourceBudgets) -> Scene {
    let mut scene = Scene::new("material_library_22_presets");
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    add_studio_floor(&mut scene, -0.5, budgets);

    let sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.36,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("preset_orb", sphere));

    for (idx, info) in list_presets().into_iter().enumerate() {
        let col = (idx % 6) as f32 - 2.5;
        let row = (idx / 6) as f32 - 1.5;
        let mat_id = scene
            .materials
            .insert_definition(build_preset_material(info.kind));
        let oid = scene
            .create_object(
                info.slug,
                Some(mid),
                Transform::from_translation(Vec3::new(col * 0.92, 0.0, row * 0.92)),
                None,
                budgets,
            )
            .unwrap();
        scene.assign_material(oid, 0, mat_id).unwrap();
    }
    scene
}

/// Build all 10 Milestone I.5 Artistic Quality Stress-Test assets in canonical order.
pub fn all_stress_assets(
    budgets: &ResourceBudgets,
) -> Vec<(Scene, stress_assets::StressAssetDescriptor)> {
    vec![
        stress_assets::build_asset_01_anime_bust(budgets),
        stress_assets::build_asset_02_full_body_character(budgets),
        stress_assets::build_asset_03_advanced_helmet(budgets),
        stress_assets::build_asset_04_mechanical_robot(budgets),
        stress_assets::build_asset_05_sports_car(budgets),
        stress_assets_env::build_asset_06_architecture(budgets),
        stress_assets_env::build_asset_07_organic_creature(budgets),
        stress_assets_env::build_asset_08_wristwatch(budgets),
        stress_assets_env::build_asset_09_natural_environment(budgets),
        stress_assets_env::build_asset_10_cinematic_environment(budgets),
    ]
}
