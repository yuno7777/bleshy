//! Bounded adversarial fuzz-corpus stress tests + command/evaluation regression tests
//! exercising all 8 fuzz surfaces (GLB/glTF, OBJ, STL, Native Scene JSON, Command JSON,
//! validate_mesh, repair_mesh, execute_boolean) with 2,000+ mutated payloads on stable Rust.

use bleshy_commands::{Command, CommandEngine};
use bleshy_core::ResourceBudgets;
use bleshy_evaluation::{compare_images, compare_images_with_masks};
use bleshy_geometry::{
    BooleanOp, BooleanOptions, PrimitiveSpec, RepairOptions, execute_boolean, repair_mesh,
    validate_mesh,
};
use bleshy_io::{
    import_gltf_from_bytes, import_stl_from_bytes, load_native_scene_from_bytes, parse_obj_str,
};
use bleshy_material::MaterialPresetKind;
use bleshy_math::{LinearColor, Transform, Vec3};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh, RenderMesh};
use bleshy_scene::{Light, LightKind};
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

#[test]
fn fuzz_corpus_parsers_and_geometry_never_panic() {
    let budgets = ResourceBudgets::conservative();
    let mut rng = ChaCha8Rng::seed_from_u64(0xB1E5_4701);

    // 1. Fuzz GLB/glTF, OBJ, STL, Native Scene JSON, and Command JSON with 300 adversarial inputs each.
    for iter in 0..300usize {
        let len = rng.random_range(0..=512);
        let mut bytes = vec![0u8; len];
        for b in &mut bytes {
            *b = rng.random();
        }
        // Inject structured headers on half the iterations to push deeper into parsers.
        if iter % 3 == 0 && bytes.len() >= 12 {
            bytes[0..4].copy_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
            bytes[4..8].copy_from_slice(&2u32.to_le_bytes());
        }
        let _ = import_gltf_from_bytes(&bytes, None, "fuzz", &budgets);
        let _ = import_stl_from_bytes(&bytes, &budgets);
        let _ = load_native_scene_from_bytes(&bytes, &budgets);
        if let Ok(text) = std::str::from_utf8(&bytes) {
            let _ = parse_obj_str(text, &budgets);
            let _ = serde_json::from_str::<Command>(text);
        }
        // Synthesized pseudo-OBJ lines with extreme/negative indices.
        let fake_obj = format!(
            "v {} {} {}\nv {} {} {}\nv {} {} {}\nf {} {} {}\n",
            rng.random_range(-1e6f32..1e6),
            rng.random_range(-1e6f32..1e6),
            rng.random_range(-1e6f32..1e6),
            rng.random_range(-10.0f32..10.0),
            rng.random_range(-10.0f32..10.0),
            rng.random_range(-10.0f32..10.0),
            rng.random_range(-10.0f32..10.0),
            rng.random_range(-10.0f32..10.0),
            rng.random_range(-10.0f32..10.0),
            rng.random_range(-5i32..8),
            rng.random_range(-5i32..8),
            rng.random_range(-5i32..8),
        );
        let _ = parse_obj_str(&fake_obj, &budgets);
    }

    // 2. Fuzz validate_mesh, repair_mesh, and execute_boolean with 250 random degenerate/adversarial meshes.
    for _ in 0..250usize {
        let vcount = rng.random_range(0..=24usize);
        let tcount = rng.random_range(0..=32usize);
        let mut rm = RenderMesh::empty();
        for _ in 0..vcount {
            let p = if rng.random_ratio(1, 20) {
                Vec3::new(f32::NAN, 0.0, f32::INFINITY)
            } else {
                Vec3::new(
                    rng.random_range(-2.0..2.0),
                    rng.random_range(-2.0..2.0),
                    rng.random_range(-2.0..2.0),
                )
            };
            rm.positions.push(p);
        }
        for _ in 0..(tcount * 3) {
            rm.indices.push(rng.random_range(0..=(vcount as u32 + 2)));
        }
        let _ = validate_mesh(&rm, false);
        let mut repair_copy = rm.clone();
        let _ = repair_mesh(&mut repair_copy, &RepairOptions::default());

        // Random small EditableMesh boolean fuzz (strict mode — never panics).
        let mut em_a = EditableMesh::empty();
        let mut em_b = EditableMesh::empty();
        for m in [&mut em_a, &mut em_b] {
            for _ in 0..6 {
                m.add_vertex(EditVertex::new(Vec3::new(
                    rng.random_range(-1.0..1.0),
                    rng.random_range(-1.0..1.0),
                    rng.random_range(-1.0..1.0),
                )));
            }
            for _ in 0..4 {
                m.add_face(EditFace::new(vec![
                    rng.random_range(0..6),
                    rng.random_range(0..6),
                    rng.random_range(0..6),
                ]));
            }
        }
        let _ = execute_boolean(
            &em_a,
            &em_b,
            BooleanOp::Union,
            BooleanOptions {
                allow_sdf_fallback: false,
                ..Default::default()
            },
            &budgets,
        );
    }
}

#[test]
fn bake_material_neutralizes_scalar_multipliers_and_new_commands_work() {
    let mut engine = CommandEngine::new("audit_regression", ResourceBudgets::default());
    let r_prim = engine.execute(Command::CreatePrimitive {
        name: "panel".into(),
        spec: PrimitiveSpec::Cube { size: 1.0 },
        transform: Transform::IDENTITY,
        smooth: true,
        region: "panel".into(),
        parent_id: None,
    });
    assert!(r_prim.ok);
    assert!(
        r_prim.metrics.memory_delta_bytes > 0,
        "memory_delta_bytes must report real scene growth"
    );
    let oid: bleshy_core::ObjectId =
        serde_json::from_value(r_prim.data.unwrap()["object_id"].clone()).unwrap();

    let r_mat = engine.execute(Command::CreateMaterialFromPreset {
        name: Some("paint".into()),
        preset: MaterialPresetKind::PaintedMetal,
    });
    let mid: bleshy_core::MaterialId =
        serde_json::from_value(r_mat.data.unwrap()["material_id"].clone()).unwrap();
    assert!(
        engine
            .execute(Command::AssignMaterial {
                object_id: oid,
                slot: 0,
                material_id: mid,
            })
            .ok
    );

    // AUD-06 regression: BakeMaterial must neutralize scalar base_color/metallic/roughness to WHITE/1/1.
    let r_bake = engine.execute(Command::BakeMaterial {
        object_id: oid,
        material_id: mid,
        resolution: 64,
    });
    assert!(r_bake.ok);
    let resolved = engine.scene.materials.resolve(mid).unwrap();
    assert_eq!(resolved.base_color, LinearColor::WHITE);
    assert!((resolved.metallic - 1.0).abs() < 1e-6);
    assert!((resolved.roughness - 1.0).abs() < 1e-6);
    assert!(resolved.textures.base_color.is_some());

    // Test SetInstances, AddLight, CreateCheckpoint + DeleteCheckpoint.
    assert!(
        engine
            .execute(Command::SetInstances {
                object_id: oid,
                transforms: vec![
                    Transform::from_translation(Vec3::new(-1.0, 0.0, 0.0)),
                    Transform::from_translation(Vec3::new(1.0, 0.0, 0.0)),
                ],
            })
            .ok
    );
    assert_eq!(engine.scene.objects[&oid].instances.len(), 2);

    assert!(
        engine
            .execute(Command::AddLight {
                light: Light {
                    name: "accent_point".into(),
                    kind: LightKind::Point {
                        position: Vec3::new(0.0, 2.0, 1.0),
                        range: 8.0,
                    },
                    color: LinearColor::rgb(0.2, 0.8, 1.0),
                    intensity: 4.0,
                    casts_shadows: false,
                    enabled: true,
                },
            })
            .ok
    );

    let r_chk = engine.execute(Command::CreateCheckpoint {
        label: "temp_chk".into(),
    });
    let cid: bleshy_core::CheckpointId =
        serde_json::from_value(r_chk.data.unwrap()["checkpoint_id"].clone()).unwrap();
    assert!(
        engine
            .execute(Command::DeleteCheckpoint { checkpoint_id: cid })
            .ok
    );
    assert!(
        !engine
            .execute(Command::RestoreCheckpoint { checkpoint_id: cid })
            .ok
    );
}

#[test]
fn evaluation_windowed_ssim_and_explicit_mask_iou() {
    use image::{Rgba, RgbaImage};
    // Two 64x64 images with identical global mean & variance (checkerboard vs inverted checkerboard),
    // where broken global SSIM gives ~0.0 or inflated values while windowed SSIM clearly catches inversion.
    let mut a = RgbaImage::new(64, 64);
    let mut b = RgbaImage::new(64, 64);
    for y in 0..64 {
        for x in 0..64 {
            let white = ((x / 8) + (y / 8)) % 2 == 0;
            a.put_pixel(
                x,
                y,
                if white {
                    Rgba([240, 240, 240, 255])
                } else {
                    Rgba([20, 20, 20, 255])
                },
            );
            b.put_pixel(
                x,
                y,
                if !white {
                    Rgba([240, 240, 240, 255])
                } else {
                    Rgba([20, 20, 20, 255])
                },
            );
        }
    }
    let self_rep = compare_images(&a, &a);
    assert!((self_rep.ssim - 1.0).abs() < 1e-4);
    let inv_rep = compare_images(&a, &b);
    assert!(
        inv_rep.ssim < 0.2,
        "windowed SSIM must catch inverted pattern"
    );

    // Explicit mask IoU ignores gradient background.
    let mut m1 = vec![false; 64 * 64];
    let mut m2 = vec![false; 64 * 64];
    for y in 16..48 {
        for x in 16..48 {
            m1[y * 64 + x] = true;
        }
        for x in 24..56 {
            m2[y * 64 + x] = true;
        }
    }
    let m_rep = compare_images_with_masks(&a, &a, &m1, &m2);
    // Overlap width = 24, union width = 40 -> IoU = 24/40 = 0.60
    assert!((m_rep.silhouette_iou - 0.6).abs() < 1e-3);
}
