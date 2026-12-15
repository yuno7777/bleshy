use bleshy_core::{CancellationToken, ResourceBudgets};
use bleshy_geometry::{
    BooleanOp, BooleanOptions, PrimitiveSpec, SdfExtractMethod, SdfExtractOptions, SdfNode,
    SemanticSelector, SurfaceTopologyClass, analyze_assembly_craftsmanship, certify_mesh,
    compute_cross_section, compute_obb, estimate_min_wall_thickness, evaluate_selector,
    execute_boolean, extract_sdf_mesh_with_stats, generate_primitive, primitives::PrimitiveOptions,
};
use bleshy_math::{Aabb, Transform, Vec3};
use bleshy_mesh::{DecimateOptions, decimate_qem, unwrap_lscm_charts};

#[test]
fn bvh_localized_boolean_preserves_far_triangles_and_matches_ops() {
    let budgets = ResourceBudgets::default();
    let opts = PrimitiveOptions::default();
    let base = generate_primitive(
        &PrimitiveSpec::Box {
            width: 2.0,
            height: 1.0,
            depth: 2.0,
        },
        &opts,
        &budgets,
    )
    .unwrap();
    let mut cutter = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.5,
            height: 1.4,
            depth: 0.5,
        },
        &opts,
        &budgets,
    )
    .unwrap();
    for v in &mut cutter.vertices {
        v.position += Vec3::new(0.4, 0.0, 0.4);
    }

    let (diff_mesh, report) = execute_boolean(
        &base,
        &cutter,
        BooleanOp::Difference,
        BooleanOptions::default(),
        &budgets,
    )
    .unwrap();
    assert!(report.used_bvh_localization);
    assert!(diff_mesh.faces.len() >= 12);

    // Disjoint union fast-path: zero localized triangles, 100% passthrough.
    let mut far_box = generate_primitive(
        &PrimitiveSpec::Box {
            width: 0.5,
            height: 0.5,
            depth: 0.5,
        },
        &opts,
        &budgets,
    )
    .unwrap();
    for v in &mut far_box.vertices {
        v.position += Vec3::new(10.0, 0.0, 0.0);
    }
    let (_, disj_rep) = execute_boolean(
        &base,
        &far_box,
        BooleanOp::Union,
        BooleanOptions::default(),
        &budgets,
    )
    .unwrap();
    assert_eq!(disj_rep.localized_lhs_tris, 0);
    assert_eq!(disj_rep.localized_rhs_tris, 0);
    assert!(disj_rep.passthrough_tris > 0);
}

#[test]
fn sparse_octree_dc_prunes_empty_space_and_produces_mesh() {
    let budgets = ResourceBudgets::default();
    let cancel = CancellationToken::new();
    let sdf = SdfNode::SmoothUnion {
        k: 0.25,
        a: Box::new(SdfNode::Sphere { radius: 0.7 }),
        b: Box::new(SdfNode::Transform {
            transform: Transform::from_translation(Vec3::new(0.6, 0.0, 0.0)),
            child: Box::new(SdfNode::Box {
                half_extents: Vec3::splat(0.45),
            }),
        }),
    };
    let opts = SdfExtractOptions {
        bounds: Aabb::new(Vec3::splat(-2.0), Vec3::splat(2.0)),
        resolution: [40, 40, 40],
        iso_level: 0.0,
        method: SdfExtractMethod::SparseOctreeDualContouring,
    };
    let (mesh, stats) = extract_sdf_mesh_with_stats(&sdf, &opts, &budgets, &cancel).unwrap();
    assert!(mesh.faces.len() > 100);
    assert!(
        stats.pruned_fraction > 0.60,
        "sparse octree should prune >60% of empty volume, got {}",
        stats.pruned_fraction
    );
    assert!(stats.evaluated_cells < stats.dense_cells);
}

#[test]
fn semantic_selectors_and_spatial_craftsmanship_work() {
    let budgets = ResourceBudgets::default();
    let opts = PrimitiveOptions::default();
    let box_mesh = generate_primitive(
        &PrimitiveSpec::Box {
            width: 2.0,
            height: 1.0,
            depth: 1.0,
        },
        &opts,
        &budgets,
    )
    .unwrap()
    .to_render_mesh();

    let top = evaluate_selector(&box_mesh, &SemanticSelector::Top { threshold: 0.9 });
    assert!(!top.triangle_indices.is_empty());
    let sharp = evaluate_selector(
        &box_mesh,
        &SemanticSelector::SharpEdges {
            min_angle_deg: 60.0,
        },
    );
    assert!(!sharp.edge_pairs.is_empty());

    let obb = compute_obb(&box_mesh.positions);
    assert!(obb.half_extents.x > 0.4 || obb.half_extents.y > 0.4 || obb.half_extents.z > 0.4);
    let slice = compute_cross_section(&box_mesh, Vec3::ZERO, Vec3::Y);
    assert!(!slice.segments.is_empty());
    assert!(slice.perimeter > 3.0);
    let wall = estimate_min_wall_thickness(&box_mesh, 16);
    assert!(wall.is_some());

    // Floating part detection in assembly craftsmanship report.
    let float_aabb = Aabb::new(Vec3::new(-0.5, 4.0, -0.5), Vec3::new(0.5, 5.0, 0.5));
    let report = analyze_assembly_craftsmanship(
        &[
            ("base".to_string(), box_mesh.aabb()),
            ("floating_cap".to_string(), float_aabb),
        ],
        &box_mesh,
        0.05,
    );
    assert!(report.floating_parts.contains(&"floating_cap".to_string()));
}

#[test]
fn geometry_certificate_distinguishes_closed_vs_intentional_open() {
    let budgets = ResourceBudgets::default();
    let opts = PrimitiveOptions::default();
    let cube = generate_primitive(&PrimitiveSpec::Cube { size: 1.0 }, &opts, &budgets)
        .unwrap()
        .to_render_mesh();
    let cert_closed = certify_mesh(&cube, false, true);
    assert_eq!(cert_closed.surface_class, SurfaceTopologyClass::ClosedSolid);
    assert!(cert_closed.certified_clean);

    let grid = generate_primitive(
        &PrimitiveSpec::Grid {
            width: 2.0,
            depth: 2.0,
            seg_x: 4,
            seg_z: 4,
        },
        &opts,
        &budgets,
    )
    .unwrap()
    .to_render_mesh();
    let cert_open = certify_mesh(&grid, true, false);
    assert_eq!(
        cert_open.surface_class,
        SurfaceTopologyClass::IntentionalOpenSurface
    );
    assert!(cert_open.certified_clean);
    let cert_strict = certify_mesh(&grid, false, false);
    assert_eq!(cert_strict.surface_class, SurfaceTopologyClass::BrokenSolid);
}

#[test]
fn lscm_uv_unwrap_and_maxrects_pack_low_distortion() {
    let budgets = ResourceBudgets::default();
    let opts = PrimitiveOptions::default();
    let mut sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 1.0,
            segments: 16,
            rings: 12,
        },
        &opts,
        &budgets,
    )
    .unwrap()
    .to_render_mesh();
    let report = unwrap_lscm_charts(&mut sphere, 45.0, 1024, 4);
    assert!(report.chart_count >= 2);
    assert!(
        report.mean_conformal_distortion < 2.0,
        "LSCM conformal distortion too high: {}",
        report.mean_conformal_distortion
    );
    assert_eq!(report.atlas.overlapping_triangle_pairs, 0);
}

#[test]
fn qem_decimation_preserves_open_sheet_manifoldness() {
    let budgets = ResourceBudgets::default();
    let opts = PrimitiveOptions::default();
    let grid = generate_primitive(
        &PrimitiveSpec::Grid {
            width: 4.0,
            depth: 4.0,
            seg_x: 12,
            seg_z: 12,
        },
        &opts,
        &budgets,
    )
    .unwrap()
    .to_render_mesh();
    let (dec, _) = decimate_qem(
        &grid,
        DecimateOptions {
            target_triangles: 80,
            ..Default::default()
        },
    );
    let stats = dec.compute_stats();
    assert_eq!(
        stats.non_manifold_edges, 0,
        "QEM must not introduce non-manifold edges on open sheets"
    );
}
