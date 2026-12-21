//! Security, untrusted-input, hierarchy, and format fidelity tests for `bleshy-io`
//! (regression coverage for AUD-01, AUD-02, concave OBJ earcutr, and malformed STL).

use bleshy_core::{ColorSpace, ErrorCode, ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_io::{
    export_glb, import_gltf_from_bytes, import_gltf_or_glb, import_stl_from_bytes,
    load_native_scene, load_native_scene_from_bytes, parse_obj_str, save_native_scene,
};
use bleshy_material::MaterialDefinition;
use bleshy_math::{Transform, Vec3};
use bleshy_scene::{MeshAsset, Scene};
use bleshy_texture::Texture;

#[test]
fn gltf_rejects_external_traversal_and_remote_uris() {
    let budgets = ResourceBudgets::default();
    let traversal_gltf = br#"{
        "asset": { "version": "2.0" },
        "buffers": [{ "uri": "../../../../etc/passwd", "byteLength": 16 }]
    }"#;
    let err = import_gltf_from_bytes(traversal_gltf, None, "bad", &budgets).unwrap_err();
    assert_eq!(err.code, ErrorCode::SecurityViolation);

    let remote_gltf = br#"{
        "asset": { "version": "2.0" },
        "buffers": [{ "uri": "https://evil.example/payload.bin", "byteLength": 16 }]
    }"#;
    let err2 = import_gltf_from_bytes(remote_gltf, None, "bad_remote", &budgets).unwrap_err();
    assert_eq!(err2.code, ErrorCode::SecurityViolation);
}

#[test]
fn native_scene_rejects_deserialized_hierarchy_cycle_and_oob_editable_indices() {
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("cycle_test");
    let a = scene
        .create_object("a", None, Transform::IDENTITY, None, &budgets)
        .unwrap();
    let b = scene
        .create_object("b", None, Transform::IDENTITY, Some(a), &budgets)
        .unwrap();
    // Forge a cycle directly in serialized JSON (bypassing `set_parent`).
    scene.objects.get_mut(&a).unwrap().parent = Some(b);
    let bytes = serde_json::to_vec(&scene).unwrap();
    let err = load_native_scene_from_bytes(&bytes, &budgets).unwrap_err();
    assert_eq!(err.code, ErrorCode::HierarchyCycle);

    // Forge out-of-bounds EditableMesh face index.
    let mut scene2 = Scene::new("oob_test");
    let mut em = bleshy_mesh::EditableMesh::empty();
    em.add_vertex(bleshy_mesh::EditVertex::new(Vec3::ZERO));
    em.add_face(bleshy_mesh::EditFace::new(vec![0, 1, 99]));
    scene2.add_mesh(MeshAsset {
        id: bleshy_core::MeshId::new(),
        name: "bad".into(),
        editable: Some(std::sync::Arc::new(em)),
        render: std::sync::Arc::new(bleshy_mesh::RenderMesh::empty()),
        revision: bleshy_core::RevisionId::ZERO,
    });
    let bytes2 = serde_json::to_vec(&scene2).unwrap();
    let err2 = load_native_scene_from_bytes(&bytes2, &budgets).unwrap_err();
    assert_eq!(err2.code, ErrorCode::InvalidGeometry);
}

#[test]
fn glb_roundtrip_preserves_linear_normal_map_role() {
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("norm_roundtrip");
    let em = generate_primitive(
        &PrimitiveSpec::Cube { size: 1.0 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("cube", em));
    let oid = scene
        .create_object("cube", Some(mid), Transform::IDENTITY, None, &budgets)
        .unwrap();
    let nm = Texture::new_rgba8(
        "normal_test",
        TextureRole::Normal,
        4,
        4,
        [128, 128, 255, 255].repeat(16),
        &budgets,
    )
    .unwrap();
    let nm_id = scene.add_texture(nm);
    let mut mat = MaterialDefinition::new("with_normal");
    mat.textures.normal = Some(nm_id);
    let mat_id = scene.materials.insert_definition(mat);
    scene.assign_material(oid, 0, mat_id).unwrap();

    let path = std::env::temp_dir().join("bleshy_normal_role_test.glb");
    export_glb(&mut scene, &path).unwrap();
    let re = import_gltf_or_glb(&path, &budgets).unwrap();
    assert_eq!(re.textures.len(), 1);
    let tex = re.textures.values().next().unwrap();
    assert_eq!(tex.role, TextureRole::Normal);
    assert_eq!(tex.color_space, ColorSpace::Linear);
}

#[test]
fn obj_concave_ngon_uses_earcutr_without_overshoot() {
    let budgets = ResourceBudgets::default();
    // L-shaped concave 6-gon in XY plane: area = 3.0 (not 4.0!).
    let obj = "\
v 0 0 0
v 2 0 0
v 2 1 0
v 1 1 0
v 1 2 0
v 0 2 0
f 1 2 3 4 5 6
";
    let rm = parse_obj_str(obj, &budgets).unwrap();
    assert_eq!(rm.triangle_count(), 4);
    let area = rm.compute_stats().surface_area;
    assert!(
        (area - 3.0).abs() < 1e-4,
        "concave L-shape area must be 3.0, got {area}"
    );
}

#[test]
fn stl_rejects_malformed_and_nan_inputs_cleanly() {
    let budgets = ResourceBudgets::default();
    // Bogus huge binary triangle count with truncated buffer.
    let mut bad_bin = vec![0u8; 90];
    bad_bin[80..84].copy_from_slice(&999_999u32.to_le_bytes());
    assert!(import_stl_from_bytes(&bad_bin, &budgets).is_err());

    // ASCII STL with NaN coordinate.
    let nan_ascii = b"solid bad\nfacet normal 0 0 1\nouter loop\nvertex NaN 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid\n";
    assert!(import_stl_from_bytes(nan_ascii, &budgets).is_err());
}

#[test]
fn native_scene_rejects_malformed_contact_constraints_and_duplicate_ids() {
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("bad_contacts");
    let a = scene
        .create_object("a", None, Transform::IDENTITY, None, &budgets)
        .unwrap();
    let b = scene
        .create_object("b", None, Transform::IDENTITY, None, &budgets)
        .unwrap();

    // Negative tolerance injected directly into serialized JSON.
    let mut bad_tol = scene.clone();
    bad_tol.contact_solver.tolerance = -0.5;
    let bytes = serde_json::to_vec(&bad_tol).unwrap();
    assert_eq!(
        load_native_scene_from_bytes(&bytes, &budgets)
            .unwrap_err()
            .code,
        ErrorCode::InvalidParameter
    );

    // Duplicate constraint IDs injected into serialized JSON.
    let mut dup = scene.clone();
    let c = bleshy_scene::SurfaceContactConstraint {
        id: "dup_id".into(),
        subject: a,
        target: bleshy_scene::ContactTarget::Object { object_id: b },
        constraint: bleshy_scene::ContactConstraintKind::RestsOn {
            offset: 0.0,
            frame: bleshy_geometry::ContactFrame::World,
        },
        tolerance: None,
        enabled: true,
    };
    dup.contact_constraints.push(c.clone());
    dup.contact_constraints.push(c);
    let dup_bytes = serde_json::to_vec(&dup).unwrap();
    assert_eq!(
        load_native_scene_from_bytes(&dup_bytes, &budgets)
            .unwrap_err()
            .code,
        ErrorCode::InvalidParameter
    );
}

#[test]
fn binary_bscene_roundtrip_is_bit_exact_compact_and_rejects_malformed_chunks() {
    let budgets = ResourceBudgets::default();
    let mut scene = Scene::new("binary_roundtrip");
    let sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.6,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("sphere", sphere));
    let _oid = scene
        .create_object("sphere", Some(mid), Transform::IDENTITY, None, &budgets)
        .unwrap();

    let mut tex = bleshy_texture::Texture::solid_1x1(
        "albedo",
        bleshy_core::TextureRole::BaseColor,
        [200, 120, 80, 255],
    );
    tex.generate_mipmaps();
    let tid = scene.add_texture(tex);

    let dir = std::env::temp_dir().join(format!("bleshy_bin_scene_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin_path = dir.join("test.bscene");
    let json_path = dir.join("test.bscene.json");
    save_native_scene(&scene, &bin_path).unwrap();
    save_native_scene(&scene, &json_path).unwrap();

    let bin_bytes = std::fs::read(&bin_path).unwrap();
    let json_bytes = std::fs::read(&json_path).unwrap();
    assert!(
        bin_bytes.len() < json_bytes.len(),
        "binary .bscene ({}) must be smaller than JSON ({})",
        bin_bytes.len(),
        json_bytes.len()
    );

    let loaded = load_native_scene(&bin_path, &budgets).unwrap();
    assert_eq!(loaded.objects.len(), scene.objects.len());
    assert_eq!(
        loaded.meshes[&mid].render.positions,
        scene.meshes[&mid].render.positions
    );
    assert_eq!(
        loaded.meshes[&mid].render.indices,
        scene.meshes[&mid].render.indices
    );
    assert_eq!(loaded.textures[&tid].data, scene.textures[&tid].data);

    // Truncated binary payload must return structured SerializationError (never panic).
    let truncated = &bin_bytes[..bin_bytes.len() - 10];
    assert_eq!(
        load_native_scene_from_bytes(truncated, &budgets)
            .unwrap_err()
            .code,
        ErrorCode::SerializationError
    );
    assert_eq!(
        load_native_scene_from_bytes(b"BLSH\x01\x00\x00\x00\xff\xff", &budgets)
            .unwrap_err()
            .code,
        ErrorCode::SerializationError
    );

    let _ = std::fs::remove_dir_all(&dir);
}
