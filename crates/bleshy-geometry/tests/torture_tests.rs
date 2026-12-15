//! Adversarial numerical & topology torture tests (Milestone I.5 Section 9)
//! covering all 19 edge-case categories plus property-based invariants.

use bleshy_core::{ErrorCode, ResourceBudgets};
use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_geometry::{
    Axis, BooleanOp, BooleanOptions, BooleanTree, Modifier, ModifierStack, RepairOptions,
    catmull_clark, execute_boolean, execute_boolean_tree, extrude_faces, inset_faces, join_meshes,
    repair_mesh, separate_components, transform_mesh, validate_mesh, weld_vertices,
};
use bleshy_math::{Quat, Transform, Vec2, Vec3};
use bleshy_mesh::{
    DecimateOptions, EditFace, EditVertex, EditableMesh, RenderMesh, Submesh, decimate_qem,
    detect_uv_overlaps, unwrap_angle_charts,
};
use proptest::prelude::*;
use std::sync::Arc;

fn unit_cube(offset: Vec3, scale: Vec3) -> EditableMesh {
    let budgets = ResourceBudgets::default();
    generate_primitive(
        &PrimitiveSpec::Box {
            width: scale.x,
            height: scale.y,
            depth: scale.z,
        },
        &PrimitiveOptions {
            transform: Transform::from_translation(offset),
            ..Default::default()
        },
        &budgets,
    )
    .unwrap()
}

#[test]
fn torture_01_exactly_and_nearly_coplanar_booleans() {
    let budgets = ResourceBudgets::default();
    let a = unit_cube(Vec3::ZERO, Vec3::ONE);
    // Exactly coplanar on top/bottom/front/back faces, shifted along X.
    let b_exact = unit_cube(Vec3::new(0.5, 0.0, 0.0), Vec3::ONE);
    for op in [
        BooleanOp::Union,
        BooleanOp::Difference,
        BooleanOp::Intersection,
    ] {
        let (res, rep) = execute_boolean(&a, &b_exact, op, BooleanOptions::default(), &budgets)
            .unwrap_or_else(|e| panic!("exact coplanar {op:?} failed: {e}"));
        assert!(rep.stats.triangle_count > 0, "exact coplanar {op:?} empty");
        assert!(res.to_render_mesh().validate_basic(&budgets).is_ok());
    }

    // Nearly coplanar (1e-5 offset) must either produce valid geometry or clean error, never panic.
    let b_near = unit_cube(Vec3::new(0.5, 1e-5, -1e-5), Vec3::ONE);
    for op in [
        BooleanOp::Union,
        BooleanOp::Difference,
        BooleanOp::Intersection,
    ] {
        let (res, rep) = execute_boolean(&a, &b_near, op, BooleanOptions::default(), &budgets)
            .unwrap_or_else(|e| panic!("nearly coplanar {op:?} failed: {e}"));
        assert!(rep.stats.triangle_count > 0);
        assert!(res.to_render_mesh().validate_basic(&budgets).is_ok());
    }
}

#[test]
fn torture_02_coincident_vertices_and_thin_shells() {
    let budgets = ResourceBudgets::default();
    let mut a = unit_cube(Vec3::ZERO, Vec3::new(1.0, 1e-4, 1.0));
    let before = a.vertices.len();
    // Duplicate every vertex at identical coordinates.
    let dup = a.clone();
    let mut joined = join_meshes(&[&a, &dup]);
    let welded = weld_vertices(&mut joined, 1e-5).unwrap();
    assert!(welded >= before);
    let rm = joined.to_render_mesh();
    assert!(rm.validate_basic(&budgets).is_ok());

    // Thin sheet (0.1 mm thickness) validates cleanly.
    let thin_rm = a.to_render_mesh();
    let vrep = validate_mesh(&thin_rm, false);
    assert!(vrep.valid, "thin box defects: {:?}", vrep.defects);
    // Zero-epsilon welding must not panic.
    let _ = weld_vertices(&mut a, 0.0).unwrap();
}

#[test]
fn torture_03_tiny_triangles_large_and_small_coords_and_degenerates() {
    let budgets = ResourceBudgets::default();
    // Extreme large coordinates (1e5 meters) and tiny coordinates (1e-5 meters).
    for (center, scale) in [
        (Vec3::splat(1e5), Vec3::splat(10.0)),
        (Vec3::splat(1e-5), Vec3::splat(1e-4)),
    ] {
        let m = unit_cube(center, scale);
        let rm = m.to_render_mesh();
        assert!(rm.validate_basic(&budgets).is_ok());
    }

    // Mesh containing degenerate zero-area & tiny sliver triangles plus NaN guard.
    let mut rm = RenderMesh::empty();
    rm.positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.5, 0.0, 0.0), // collinear with 0 and 1
        Vec3::new(0.0, 0.0, 1e-7),
    ];
    rm.indices = vec![0, 1, 2, 0, 3, 1, 0, 4, 0];
    rm.ensure_consistent_attributes();
    let rep = validate_mesh(&rm, false);
    assert!(!rep.valid, "degenerate triangles must be flagged");

    let mut repairable = rm.clone();
    // 2 of 3 tris are degenerate (>0.5 default fraction) -> guardrail refuses silent removal!
    assert!(repair_mesh(&mut repairable, &RepairOptions::default()).is_err());
    // With explicit higher fraction allowance, degenerates are cleanly removed.
    let rrep = repair_mesh(
        &mut repairable,
        &RepairOptions {
            max_removed_face_fraction: 0.9,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rrep.degenerate_faces_removed, 2);
    assert_eq!(repairable.triangle_count(), 1);
}

#[test]
fn torture_04_self_intersections_non_manifold_open_and_disconnected() {
    let budgets = ResourceBudgets::default();
    // Two crossing triangles (self-intersection).
    let mut cross = RenderMesh::empty();
    cross.positions = vec![
        Vec3::new(-1.0, 0.0, -1.0),
        Vec3::new(1.0, 0.0, -1.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 0.5),
    ];
    cross.indices = vec![0, 1, 2, 3, 4, 5];
    cross.ensure_consistent_attributes();
    let vrep = validate_mesh(&cross, true);
    assert!(
        vrep.defects
            .iter()
            .any(|d| d.kind == bleshy_geometry::DefectKind::SelfIntersection)
    );

    // Non-manifold fin: 3 triangles sharing edge (0, 1).
    let mut non_man = EditableMesh::empty();
    let v0 = non_man.add_vertex(EditVertex::new(Vec3::new(0.0, 0.0, 0.0)));
    let v1 = non_man.add_vertex(EditVertex::new(Vec3::new(1.0, 0.0, 0.0)));
    let v2 = non_man.add_vertex(EditVertex::new(Vec3::new(0.5, 1.0, 0.0)));
    let v3 = non_man.add_vertex(EditVertex::new(Vec3::new(0.5, -1.0, 0.0)));
    let v4 = non_man.add_vertex(EditVertex::new(Vec3::new(0.5, 0.0, 1.0)));
    non_man.add_face(EditFace::new(vec![v0, v1, v2]));
    non_man.add_face(EditFace::new(vec![v1, v0, v3]));
    non_man.add_face(EditFace::new(vec![v0, v1, v4]));
    let nm_rep = validate_mesh(&non_man.to_render_mesh(), false);
    assert!(
        nm_rep
            .defects
            .iter()
            .any(|d| d.kind == bleshy_geometry::DefectKind::NonManifoldEdge)
    );

    // Open mesh (plane) rejected by strict boolean (`allow_sdf_fallback = false`) with NonManifoldTopology.
    let plane = generate_primitive(
        &PrimitiveSpec::Plane {
            width: 1.0,
            depth: 1.0,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let cube = unit_cube(Vec3::ZERO, Vec3::ONE);
    let err = execute_boolean(
        &plane,
        &cube,
        BooleanOp::Union,
        BooleanOptions {
            allow_sdf_fallback: false,
            ..Default::default()
        },
        &budgets,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NonManifoldTopology);

    // Disconnected components separated cleanly.
    let c1 = unit_cube(Vec3::new(-2.0, 0.0, 0.0), Vec3::ONE);
    let c2 = unit_cube(Vec3::new(2.0, 0.0, 0.0), Vec3::ONE);
    let combined = join_meshes(&[&c1, &c2]);
    let v_comb = validate_mesh(&combined.to_render_mesh(), false);
    assert_eq!(v_comb.component_count, 2);
    let parts = separate_components(&combined);
    assert_eq!(parts.len(), 2);
}

#[test]
fn torture_05_reversed_winding_mirrored_and_singular_transforms() {
    let mut cube = unit_cube(Vec3::ZERO, Vec3::ONE);
    // Singular transform (zero scale & NaN translation) must return controlled error.
    let zero_scale = Transform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(1.0, 0.0, 1.0),
    };
    assert!(transform_mesh(&mut cube, &zero_scale).is_err());
    let nan_tf = Transform::from_translation(Vec3::new(f32::NAN, 0.0, 0.0));
    assert!(transform_mesh(&mut cube, &nan_tf).is_err());

    // Negative/mirrored scale transform must not produce NaN normals.
    let mut mirrored = cube.clone();
    let mirror_tf = Transform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(-1.0, 1.0, 1.0),
    };
    transform_mesh(&mut mirrored, &mirror_tf).unwrap();
    let rm = mirrored.to_render_mesh();
    assert!(rm.normals.iter().all(|n| n.is_finite() && n.length() > 0.9));

    // Flip half the faces on a cube and verify repair fixes winding consistently.
    let mut bad = cube.to_render_mesh();
    bad.indices.swap(1, 2);
    bad.indices.swap(7, 8);
    let rrep = repair_mesh(&mut bad, &RepairOptions::default()).unwrap();
    assert!(rrep.faces_rewound >= 2);
    let post = validate_mesh(&bad, false);
    assert!(post.valid, "post-repair defects: {:?}", post.defects);
}

#[test]
fn torture_06_nested_booleans_budget_guard_and_complex_modifier_stack() {
    let budgets = ResourceBudgets::default();
    let a = unit_cube(Vec3::ZERO, Vec3::splat(1.2));
    let b = unit_cube(Vec3::new(0.4, 0.2, 0.0), Vec3::splat(0.9));
    let c = unit_cube(Vec3::new(0.0, 0.0, 0.35), Vec3::new(0.5, 0.5, 1.5));

    let tree = BooleanTree::Node {
        op: BooleanOp::Difference,
        left: Box::new(BooleanTree::Node {
            op: BooleanOp::Union,
            left: Box::new(BooleanTree::Leaf(a)),
            right: Box::new(BooleanTree::Leaf(b)),
        }),
        right: Box::new(BooleanTree::Leaf(c)),
    };
    let (res, reports) = execute_boolean_tree(&tree, BooleanOptions::default(), &budgets).unwrap();
    assert_eq!(reports.len(), 2);
    assert!(res.to_render_mesh().triangle_count() >= 12);

    // Mid-BSP polygon budget guard must return BudgetExceeded rather than OOMing.
    let s1 = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 1.0,
            subdivisions: 3,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let s2 = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 1.0,
            subdivisions: 3,
        },
        &PrimitiveOptions {
            transform: Transform::from_translation(Vec3::new(0.5, 0.0, 0.0)),
            ..Default::default()
        },
        &budgets,
    )
    .unwrap();
    let tiny_budget = ResourceBudgets {
        max_triangles: 1500,
        ..ResourceBudgets::default()
    };
    let b_err = execute_boolean(
        &s1,
        &s2,
        BooleanOp::Union,
        BooleanOptions {
            allow_sdf_fallback: false,
            ..Default::default()
        },
        &tiny_budget,
    )
    .unwrap_err();
    assert_eq!(b_err.code, ErrorCode::BudgetExceeded);

    // Complex 6-stage non-destructive modifier stack + incremental dirty cache check.
    let base = Arc::new(unit_cube(Vec3::ZERO, Vec3::new(0.6, 1.4, 0.6)));
    let mut stack = ModifierStack::new();
    stack
        .push(
            "subdiv",
            Modifier::Subdivision {
                levels: 1,
                catmull_clark: true,
            },
            &budgets,
        )
        .unwrap();
    stack
        .push(
            "taper",
            Modifier::Taper {
                axis: Axis::Y,
                factor: -0.25,
            },
            &budgets,
        )
        .unwrap();
    stack
        .push(
            "twist",
            Modifier::Twist {
                axis: Axis::Y,
                angle_deg: 35.0,
            },
            &budgets,
        )
        .unwrap();
    stack
        .push(
            "bend",
            Modifier::Bend {
                axis: Axis::Y,
                bend_axis: Axis::X,
                angle_deg: 20.0,
            },
            &budgets,
        )
        .unwrap();
    stack
        .push(
            "lattice",
            Modifier::Lattice {
                corner_offsets: [
                    Vec3::ZERO,
                    Vec3::new(0.05, 0.0, 0.0),
                    Vec3::ZERO,
                    Vec3::ZERO,
                    Vec3::ZERO,
                    Vec3::ZERO,
                    Vec3::ZERO,
                    Vec3::new(0.0, 0.1, 0.0),
                ],
            },
            &budgets,
        )
        .unwrap();
    let v0 = stack.version();
    let out1 = stack.evaluate(&base, &budgets).unwrap();
    let out2 = stack.evaluate(&base, &budgets).unwrap();
    assert!(
        Arc::ptr_eq(&out1, &out2),
        "cached modifier output should reuse Arc"
    );
    stack
        .update_modifier(
            2,
            Modifier::Twist {
                axis: Axis::Y,
                angle_deg: 60.0,
            },
        )
        .unwrap();
    assert_ne!(stack.version(), v0);
    let out3 = stack.evaluate(&base, &budgets).unwrap();
    assert!(!Arc::ptr_eq(&out1, &out3));
    assert!(out3.to_render_mesh().validate_basic(&budgets).is_ok());
}

#[test]
fn torture_07_invalid_uvs_overlapping_islands_and_multi_material_repair() {
    let mut rm = unit_cube(Vec3::ZERO, Vec3::ONE).to_render_mesh();
    // Corrupt one UV with NaN -> validator must catch InvalidUvs.
    rm.uvs[0] = Vec2::new(f32::NAN, 0.5);
    let vrep = validate_mesh(&rm, false);
    assert!(
        vrep.defects
            .iter()
            .any(|d| d.kind == bleshy_geometry::DefectKind::InvalidUvs)
    );

    // Overlapping UV strips (crossed triangles whose centroids don't fall inside each other!).
    let mut ov = RenderMesh::empty();
    ov.positions = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, 0.1, 0.0),
        Vec3::new(0.45, -0.5, 0.0),
        Vec3::new(0.55, -0.5, 0.0),
        Vec3::new(0.5, 0.5, 0.0),
    ];
    ov.uvs = vec![
        Vec2::new(0.0, 0.48),
        Vec2::new(1.0, 0.48),
        Vec2::new(0.5, 0.52),
        Vec2::new(0.48, 0.0),
        Vec2::new(0.52, 0.0),
        Vec2::new(0.5, 1.0),
    ];
    ov.indices = vec![0, 1, 2, 3, 4, 5];
    ov.ensure_consistent_attributes();
    assert!(
        detect_uv_overlaps(&ov, 16) > 0,
        "2D spatial grid must detect crossed thin UV triangles"
    );

    // Clean unwrap produces zero overlaps.
    let mut clean = unit_cube(Vec3::ZERO, Vec3::ONE).to_render_mesh();
    let pack = unwrap_angle_charts(&mut clean, 45.0, 512, 4);
    assert_eq!(pack.overlapping_triangle_pairs, 0);
    assert!(pack.utilization > 0.1);

    // Multi-material repair_mesh must preserve distinct material slots (AUD-10 regression test).
    let mut mm = RenderMesh::empty();
    let c1 = unit_cube(Vec3::ZERO, Vec3::ONE).to_render_mesh();
    let c2 = unit_cube(Vec3::new(2.0, 0.0, 0.0), Vec3::ONE).to_render_mesh();
    mm.positions.extend(&c1.positions);
    mm.normals.extend(&c1.normals);
    mm.uvs.extend(&c1.uvs);
    mm.colors.extend(&c1.colors);
    mm.indices.extend(&c1.indices);
    mm.submeshes.push(Submesh {
        index_offset: 0,
        index_count: c1.indices.len() as u32,
        material_slot: 0,
        region: "left_box".into(),
    });
    let off_v = mm.positions.len() as u32;
    let off_i = mm.indices.len() as u32;
    mm.positions.extend(&c2.positions);
    mm.normals.extend(&c2.normals);
    mm.uvs.extend(&c2.uvs);
    mm.colors.extend(&c2.colors);
    mm.indices.extend(c2.indices.iter().map(|&i| i + off_v));
    mm.submeshes.push(Submesh {
        index_offset: off_i,
        index_count: c2.indices.len() as u32,
        material_slot: 1,
        region: "right_box".into(),
    });
    mm.material_slots = vec![None, None];
    repair_mesh(&mut mm, &RepairOptions::default()).unwrap();
    assert_eq!(mm.submeshes.len(), 2, "repair_mesh must preserve submeshes");
    assert_eq!(mm.submeshes[0].material_slot, 0);
    assert_eq!(mm.submeshes[1].material_slot, 1);
    assert_eq!(mm.submeshes[0].region, "left_box");
    assert_eq!(mm.submeshes[1].region, "right_box");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_catmull_clark_preserves_closed_euler_characteristic(w in 0.2f32..5.0, h in 0.2f32..5.0, d in 0.2f32..5.0) {
        let budgets = ResourceBudgets::default();
        let cube = unit_cube(Vec3::ZERO, Vec3::new(w, h, d));
        let sub = catmull_clark(&cube, 1, &budgets).unwrap();
        let topo = sub.build_topology();
        prop_assert_eq!(topo.euler_characteristic(&sub), 2);
        prop_assert_eq!(topo.boundary_edge_count(), 0);
        prop_assert_eq!(topo.non_manifold_edge_count(), 0);
    }

    #[test]
    fn prop_extrude_and_inset_stay_valid_manifold(dist in 0.05f32..1.5, inset_t in 0.1f32..0.7) {
        let budgets = ResourceBudgets::default();
        let mut cube = unit_cube(Vec3::ZERO, Vec3::ONE);
        inset_faces(&mut cube, &[0], inset_t, 0.0).unwrap();
        extrude_faces(&mut cube, &[0], dist).unwrap();
        let topo = cube.build_topology();
        prop_assert_eq!(topo.boundary_edge_count(), 0);
        prop_assert_eq!(topo.non_manifold_edge_count(), 0);
        prop_assert!(cube.to_render_mesh().validate_basic(&budgets).is_ok());
    }

    #[test]
    fn prop_qem_decimation_never_creates_non_manifold_edges(target_ratio in 0.25f32..0.85) {
        let budgets = ResourceBudgets::default();
        let sphere = generate_primitive(
            &PrimitiveSpec::Icosphere { radius: 1.0, subdivisions: 2 },
            &PrimitiveOptions::default(),
            &budgets,
        ).unwrap().to_render_mesh();
        let target = ((sphere.triangle_count() as f32) * target_ratio) as usize;
        let (dec, _) = decimate_qem(&sphere, DecimateOptions {
            target_triangles: target.max(20),
            ..Default::default()
        });
        let stats = dec.compute_stats();
        prop_assert_eq!(stats.non_manifold_edges, 0);
        prop_assert_eq!(stats.boundary_edges, 0);
    }
}

#[test]
fn regression_join_meshes_deduplicates_unassigned_material_slot_zero() {
    let a = unit_cube(Vec3::new(-1.0, 0.0, 0.0), Vec3::ONE);
    let b = unit_cube(Vec3::new(1.0, 0.0, 0.0), Vec3::ONE);
    let c = unit_cube(Vec3::new(3.0, 0.0, 0.0), Vec3::ONE);
    let joined = join_meshes(&[&a, &b, &c]);
    assert_eq!(joined.material_slots.len(), 1);
    assert!(joined.faces.iter().all(|f| f.material_slot == 0));
}
