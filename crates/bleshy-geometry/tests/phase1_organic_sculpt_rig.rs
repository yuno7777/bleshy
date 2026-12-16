use bleshy_core::ResourceBudgets;
use bleshy_geometry::{
    AnatomicalHeadParams, BrushFalloff, ClothPanelSpec, FfdLattice, HairClumpSpec, HandParams,
    PrimitiveSpec, SculptBrushKind, SculptStroke, adaptive_subdivide_by_curvature,
    apply_sculpt_stroke, generate_articulated_hand, generate_draped_cloth_panel,
    generate_hair_cards, generate_hair_clumps, generate_primitive, generate_stylised_head,
    primitives::PrimitiveOptions, quad_dominant_retopologize,
};
use bleshy_math::Vec3;

#[test]
fn sculpt_brushes_symmetry_mask_undo_and_ffd_lattice() {
    let budgets = ResourceBudgets::default();
    let mut sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 1.0,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let orig_pos: Vec<Vec3> = sphere.vertices.iter().map(|v| v.position).collect();

    // Bilateral X-symmetry Grab stroke
    let delta = apply_sculpt_stroke(
        &mut sphere,
        &SculptStroke {
            kind: SculptBrushKind::Grab,
            center: Vec3::new(0.8, 0.2, 0.2),
            delta: Vec3::new(0.2, 0.0, 0.0),
            radius: 0.6,
            strength: 0.8,
            falloff: BrushFalloff::Smooth,
            symmetry_x: true,
            mask: None,
        },
    )
    .unwrap();
    assert!(!delta.modified_vertices.is_empty());
    // Verify symmetric modification on both +X and -X sides
    assert!(delta.modified_vertices.iter().any(|(_, _, p)| p.x > 0.5));
    assert!(delta.modified_vertices.iter().any(|(_, _, p)| p.x < -0.5));

    // Exact O(affected) undo restores original positions
    delta.undo(&mut sphere);
    for (v, &o) in sphere.vertices.iter().zip(orig_pos.iter()) {
        assert!((v.position - o).length() < 1e-6);
    }

    // Test Inflate, Smooth, Crease, Flatten brushes + mask freezing
    let mask = vec![1.0_f32; sphere.vertices.len()];
    let frozen = apply_sculpt_stroke(
        &mut sphere,
        &SculptStroke {
            kind: SculptBrushKind::Inflate,
            center: Vec3::new(0.0, 1.0, 0.0),
            delta: Vec3::ZERO,
            radius: 0.8,
            strength: 1.0,
            falloff: BrushFalloff::Linear,
            symmetry_x: false,
            mask: Some(mask),
        },
    )
    .unwrap();
    assert!(
        frozen.modified_vertices.is_empty(),
        "fully masked mesh must not move"
    );

    for kind in [
        SculptBrushKind::Inflate,
        SculptBrushKind::Smooth,
        SculptBrushKind::Crease,
        SculptBrushKind::Flatten,
    ] {
        let d = apply_sculpt_stroke(
            &mut sphere,
            &SculptStroke {
                kind,
                center: Vec3::new(0.0, 0.9, 0.3),
                delta: Vec3::ZERO,
                radius: 0.6,
                strength: 0.5,
                falloff: BrushFalloff::Smooth,
                symmetry_x: false,
                mask: None,
            },
        )
        .unwrap();
        assert!(!d.modified_vertices.is_empty());
    }

    // FFD Lattice deformation
    let bounds = sphere.to_render_mesh().aabb();
    let mut lattice = FfdLattice::new(bounds, [2, 3, 2]);
    lattice.set_offset(0, 2, 0, Vec3::new(0.0, 0.4, 0.0));
    lattice.set_offset(1, 2, 1, Vec3::new(0.0, 0.4, 0.0));
    let l_delta = lattice.deform_mesh(&mut sphere);
    assert!(!l_delta.modified_vertices.is_empty());
}

#[test]
fn adaptive_subdivision_and_quad_dominant_retopology() {
    let budgets = ResourceBudgets::default();
    let sphere = generate_primitive(
        &PrimitiveSpec::Icosphere {
            radius: 1.0,
            subdivisions: 2,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap();
    let before = sphere.faces.len();
    let subdiv = adaptive_subdivide_by_curvature(&sphere, 10.0, 0.0, &budgets).unwrap();
    assert!(subdiv.faces.len() > before);

    let (retopo, rep) = quad_dominant_retopologize(&subdiv, 35.0);
    assert!(rep.quad_faces > 0);
    assert!(rep.quad_fraction > 0.5);
    assert_eq!(retopo.faces.len(), rep.output_faces);
}

#[test]
fn anatomical_head_hand_hair_clumps_cards_and_cloth_drape() {
    let budgets = ResourceBudgets::default();

    let head_parts = generate_stylised_head(&AnatomicalHeadParams::default(), &budgets).unwrap();
    assert!(head_parts.len() >= 11); // cranium_jaw, 2x (sclera, iris, eyelid, brow, ear), neck
    // Verify outward +Z iris normals (no backface-culled irises!)
    for p in head_parts.iter().filter(|p| p.region == "iris") {
        let avg_nz: f32 = p
            .mesh
            .vertices
            .iter()
            .filter_map(|v| v.normal.map(|n| n.z))
            .sum::<f32>()
            / p.mesh.vertices.len().max(1) as f32;
        assert!(
            avg_nz > 0.7,
            "iris '{}' normals must point +Z outward, got avg_nz={avg_nz:.3}",
            p.name
        );
    }

    // Scalp-capped hair eliminates bald spots & maintains skull clearance
    let hair_params = bleshy_geometry::ScalpHairParams::default();
    let hair_parts = bleshy_geometry::generate_scalp_capped_hair(&hair_params, &budgets).unwrap();
    assert_eq!(hair_parts.len(), 2); // scalp_cap + layered_locks
    assert!(hair_parts[0].mesh.faces.len() > 200);

    // Verify front face vertices on cranium_jaw have outward +Z normals (no inverted winding!)
    let front_nz: Vec<f32> = head_parts[0]
        .mesh
        .vertices
        .iter()
        .filter(|v| v.position.z > 0.08)
        .filter_map(|v| v.normal.map(|n| n.z))
        .collect();
    assert!(!front_nz.is_empty());
    let avg_face_nz = front_nz.iter().sum::<f32>() / front_nz.len() as f32;
    assert!(
        avg_face_nz > 0.3,
        "cranium_jaw front face normals must point +Z outward, got {avg_face_nz:.3}"
    );

    // Skeleton-guided continuous humanoid body grounded near y = 0 (torso + 2x arms/hands/legs/feet)
    let body_parts = bleshy_geometry::generate_skeleton_guided_body(
        &bleshy_geometry::HumanoidBodyParams::default(),
        &budgets,
    )
    .unwrap();
    assert_eq!(body_parts.len(), 9);
    let min_y = body_parts
        .iter()
        .flat_map(|p| p.mesh.vertices.iter().map(|v| v.position.y))
        .fold(f32::INFINITY, f32::min);
    assert!(min_y.abs() < 0.02, "feet should ground at y≈0, got {min_y}");

    let hand_parts = generate_articulated_hand(&HandParams::default(), &budgets).unwrap();
    assert_eq!(hand_parts.len(), 6); // palm + 5 individual fingers

    let clumps_spec = vec![HairClumpSpec {
        name: "fringe_lock_0".into(),
        guide_points: vec![
            Vec3::new(0.0, 0.25, 0.08),
            Vec3::new(0.03, 0.18, 0.13),
            Vec3::new(0.05, 0.10, 0.12),
        ],
        root_width: 0.035,
        tip_width: 0.006,
        thickness: 0.014,
    }];
    let clumps = generate_hair_clumps(&clumps_spec, &budgets).unwrap();
    assert_eq!(clumps.len(), 1);
    assert!(clumps[0].mesh.faces.len() > 20);

    let cards = generate_hair_cards(&clumps_spec);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].mesh.faces.len(), 8);

    let mut cloth = generate_draped_cloth_panel(&ClothPanelSpec::default(), &budgets).unwrap();
    assert!(cloth.mesh.faces.len() == 16 * 20);

    // Cloth-body collision push-out removes all penetrations
    let colliders = [bleshy_geometry::BodyColliderEllipsoid {
        center: Vec3::new(0.0, 0.32, 0.0),
        radii: Vec3::new(0.14, 0.16, 0.10),
    }];
    let before_pen = bleshy_geometry::count_cloth_body_penetrations(&cloth.mesh, &colliders);
    assert!(before_pen > 0);
    let pushed =
        bleshy_geometry::resolve_cloth_body_penetrations(&mut cloth.mesh, &colliders, 0.008);
    assert!(pushed >= before_pen);
    assert_eq!(
        bleshy_geometry::count_cloth_body_penetrations(&cloth.mesh, &colliders),
        0
    );
}
