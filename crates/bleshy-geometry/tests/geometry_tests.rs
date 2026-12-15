use bleshy_core::{CancellationToken, ErrorCode, ResourceBudgets};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::*;
use bleshy_math::{Aabb, Transform, Vec2, Vec3};
use std::sync::Arc;

#[test]
fn all_21_primitives_generate_valid_geometry() {
    let budgets = ResourceBudgets::default();
    let opts = PrimitiveOptions::default();
    let specs = vec![
        PrimitiveSpec::Plane {
            width: 2.0,
            depth: 2.0,
        },
        PrimitiveSpec::Grid {
            width: 2.0,
            depth: 2.0,
            seg_x: 4,
            seg_z: 4,
        },
        PrimitiveSpec::Cube { size: 1.0 },
        PrimitiveSpec::Box {
            width: 1.2,
            height: 0.8,
            depth: 0.6,
        },
        PrimitiveSpec::RoundedCube {
            width: 1.0,
            height: 1.0,
            depth: 1.0,
            radius: 0.15,
            segments: 2,
        },
        PrimitiveSpec::Sphere {
            radius: 0.5,
            segments: 16,
            rings: 12,
        },
        PrimitiveSpec::UvSphere {
            radius: 0.5,
            segments: 16,
            rings: 12,
        },
        PrimitiveSpec::Icosphere {
            radius: 0.5,
            subdivisions: 2,
        },
        PrimitiveSpec::Cylinder {
            radius: 0.4,
            height: 1.2,
            segments: 16,
            capped: true,
        },
        PrimitiveSpec::Cone {
            radius: 0.4,
            height: 1.0,
            segments: 16,
            capped: true,
        },
        PrimitiveSpec::TruncatedCone {
            bottom_radius: 0.5,
            top_radius: 0.25,
            height: 1.0,
            segments: 16,
            capped: true,
        },
        PrimitiveSpec::Capsule {
            radius: 0.3,
            cylinder_height: 0.8,
            segments: 16,
            rings: 6,
        },
        PrimitiveSpec::Torus {
            major_radius: 0.6,
            minor_radius: 0.2,
            major_segments: 20,
            minor_segments: 12,
        },
        PrimitiveSpec::Tube {
            outer_radius: 0.5,
            inner_radius: 0.3,
            height: 1.0,
            segments: 16,
        },
        PrimitiveSpec::Ring {
            outer_radius: 0.5,
            inner_radius: 0.25,
            segments: 16,
        },
        PrimitiveSpec::Disk {
            radius: 0.5,
            segments: 16,
        },
        PrimitiveSpec::Pyramid {
            width: 1.0,
            depth: 1.0,
            height: 1.2,
        },
        PrimitiveSpec::Prism {
            sides: 6,
            radius: 0.5,
            height: 1.0,
            capped: true,
        },
        PrimitiveSpec::Ellipsoid {
            rx: 0.6,
            ry: 0.4,
            rz: 0.3,
            segments: 16,
            rings: 10,
        },
        PrimitiveSpec::Lathe {
            profile: vec![
                [0.0, -0.5],
                [0.4, -0.3],
                [0.25, 0.2],
                [0.35, 0.5],
                [0.0, 0.5],
            ],
            segments: 16,
            closed: false,
        },
        PrimitiveSpec::Superellipsoid {
            rx: 0.5,
            ry: 0.5,
            rz: 0.5,
            e1: 0.5,
            e2: 0.5,
            segments: 16,
            rings: 12,
        },
    ];
    for (idx, spec) in specs.iter().enumerate() {
        let em = generate_primitive(spec, &opts, &budgets)
            .unwrap_or_else(|e| panic!("primitive {idx} failed: {e}"));
        let rm = em.to_render_mesh();
        assert!(rm.triangle_count() >= 2, "primitive {idx} empty");
        let report = validate_mesh(&rm, false);
        assert!(
            report.valid,
            "primitive {idx} invalid: {:?}",
            report.defects
        );
    }
}

#[test]
fn curves_extrude_with_hole_and_rmf_sweep() {
    let budgets = ResourceBudgets::default();
    let curve = Curve3D::BezierCubic {
        p0: Vec3::new(0.0, 0.0, 0.0),
        p1: Vec3::new(0.5, 1.0, 0.0),
        p2: Vec3::new(1.5, 1.0, 1.0),
        p3: Vec3::new(2.0, 0.0, 1.0),
    };
    let tube = tube_along_curve(&curve, 0.1, 10, 0.02, true, &budgets).unwrap();
    assert!(tube.to_render_mesh().triangle_count() > 80);

    // 2D square with square hole extruded along Y
    let outer = vec![
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    let hole = vec![
        Vec2::new(-0.4, -0.4),
        Vec2::new(-0.4, 0.4),
        Vec2::new(0.4, 0.4),
        Vec2::new(0.4, -0.4),
    ];
    let plate = extrude_polygon_2d(&outer, &[hole], 0.25, &budgets).unwrap();
    let stats = plate.to_render_mesh().compute_stats();
    assert_eq!(stats.boundary_edges, 0);
    // Expected volume = (2*2 - 0.8*0.8) * 0.25 = 3.36 * 0.25 = 0.84
    assert!((stats.volume.unwrap() - 0.84).abs() < 0.05);
}

#[test]
fn modeling_modifiers_subdivision_and_budget_guard() {
    let budgets = ResourceBudgets::default();
    let mut cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 1.0 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    extrude_faces(&mut cube, &[4], 0.5).unwrap();
    inset_faces(&mut cube, &[4], 0.25, 0.1).unwrap();
    assert!(cube.faces.len() > 10);

    let beveled = bevel_mesh(&cube, 0.05, 2, &budgets).unwrap();
    assert!(beveled.faces.len() > cube.faces.len());

    // Non-destructive modifier stack caching
    let base = Arc::new(
        generate_primitive(
            &PrimitiveSpec::Cube { size: 1.0 },
            &PrimitiveOptions::default(),
            &budgets,
        )
        .unwrap(),
    );
    let mut stack = ModifierStack::new();
    stack
        .push(
            "bevel",
            Modifier::Bevel {
                width: 0.08,
                segments: 1,
            },
            &budgets,
        )
        .unwrap();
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
                factor: -0.2,
            },
            &budgets,
        )
        .unwrap();
    let res1 = stack.evaluate(&base, &budgets).unwrap();
    let res2 = stack.evaluate(&base, &budgets).unwrap();
    assert!(
        Arc::ptr_eq(&res1, &res2),
        "unchanged stack must hit stage cache"
    );

    // Budget must block runaway subdivision
    let tight = ResourceBudgets::conservative();
    let err = catmull_clark(&res1, 4, &tight).unwrap_err();
    assert_eq!(err.code, ErrorCode::BudgetExceeded);
}

#[test]
fn sdf_dual_contouring_and_marching_tets_and_csg() {
    let budgets = ResourceBudgets::default();
    let cancel = CancellationToken::new();
    let sdf = SdfNode::SmoothUnion {
        a: Box::new(SdfNode::RoundedBox {
            half_extents: Vec3::splat(0.55),
            radius: 0.1,
        }),
        b: Box::new(SdfNode::Transform {
            transform: Transform::from_translation(Vec3::new(0.45, 0.2, 0.0)),
            child: Box::new(SdfNode::Sphere { radius: 0.45 }),
        }),
        k: 0.15,
    };
    let dc = extract_sdf_mesh(
        &sdf,
        &SdfExtractOptions {
            bounds: Aabb::new(Vec3::splat(-1.2), Vec3::splat(1.2)),
            resolution: [20, 20, 20],
            iso_level: 0.0,
            method: SdfExtractMethod::DualContouring,
        },
        &budgets,
        &cancel,
    )
    .unwrap();
    assert!(dc.to_render_mesh().triangle_count() > 200);

    let mt = extract_sdf_mesh(
        &SdfNode::Sphere { radius: 0.6 },
        &SdfExtractOptions {
            bounds: Aabb::new(Vec3::splat(-0.9), Vec3::splat(0.9)),
            resolution: [14, 14, 14],
            iso_level: 0.0,
            method: SdfExtractMethod::MarchingTetrahedra,
        },
        &budgets,
        &cancel,
    )
    .unwrap();
    assert!(mt.to_render_mesh().triangle_count() > 200);

    // Exact BSP CSG Difference (Cube - offset Cube)
    let a = generate_primitive(
        &PrimitiveSpec::Cube { size: 1.0 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let b = generate_primitive(
        &PrimitiveSpec::Cube { size: 0.7 },
        &PrimitiveOptions {
            transform: Transform::from_translation(Vec3::new(0.35, 0.35, 0.35)),
            ..Default::default()
        },
        &budgets,
    )
    .unwrap();
    let (diff, rep) = execute_boolean(
        &a,
        &b,
        BooleanOp::Difference,
        BooleanOptions::default(),
        &budgets,
    )
    .unwrap();
    assert!(!rep.used_fallback);
    assert!(diff.to_render_mesh().triangle_count() > 12);
    // Expected volume: 1.0 - (0.5 - 0.0)^3 = 1 - 0.5^3 = 0.875
    if let Some(vol) = rep.stats.volume {
        assert!(
            (vol - 0.875).abs() < 0.08,
            "unexpected CSG difference volume: {vol}"
        );
    }
}

#[test]
fn validator_and_repair_fix_winding_and_holes() {
    let budgets = ResourceBudgets::default();
    let cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 1.0 },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let mut rm = cube.to_render_mesh();
    // Corrupt: flip one triangle and drop one triangle (create hole) + add degenerate tri
    rm.indices.swap(1, 2);
    rm.indices.truncate(rm.indices.len() - 3);
    rm.indices.extend_from_slice(&[0, 0, 1]);

    let before = validate_mesh(&rm, false);
    assert!(!before.valid);
    let rep = repair_mesh(&mut rm, &RepairOptions::default()).unwrap();
    assert_eq!(rep.degenerate_faces_removed, 1);
    assert!(rep.holes_filled >= 1);
    let after = validate_mesh(&rm, false);
    assert!(
        after.valid,
        "repaired mesh still invalid: {:?}",
        after.defects
    );
}
