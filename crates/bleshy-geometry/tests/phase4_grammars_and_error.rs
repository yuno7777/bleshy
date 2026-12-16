use bleshy_core::ResourceBudgets;
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{
    ArchStructureSpec, BotanicalTreeSpec, DetailFeatureSpec, DetailPlanner, DetailQualityTier,
    PrimitiveSpec, RoofStyle, TerrainPatchSpec, decimate_bounded_surface_error,
    generate_architectural_structure, generate_bevelled_panel, generate_botanical_tree,
    generate_primitive, generate_terrain_patch, measure_surface_error,
};

#[test]
fn detail_planner_ranks_high_utility_details_within_triangle_budget() {
    let features = vec![
        DetailFeatureSpec {
            name: "visor_bezel".into(),
            silhouette_impact: 0.95,
            visibility: 1.0,
            semantic_importance: 0.95,
            estimated_triangles: 800,
        },
        DetailFeatureSpec {
            name: "hidden_rear_screws".into(),
            silhouette_impact: 0.05,
            visibility: 0.10,
            semantic_importance: 0.15,
            estimated_triangles: 2500,
        },
        DetailFeatureSpec {
            name: "cheek_vents".into(),
            silhouette_impact: 0.65,
            visibility: 0.85,
            semantic_importance: 0.70,
            estimated_triangles: 600,
        },
    ];
    let plan = DetailPlanner::plan(&features, DetailQualityTier::Medium, 1_500);
    assert!(plan.admitted.contains(&"visor_bezel".to_string()));
    assert!(plan.admitted.contains(&"cheek_vents".to_string()));
    assert!(plan.deferred.contains(&"hidden_rear_screws".to_string()));
    assert!(plan.allocated_triangles <= 1_500);
}

#[test]
fn grammars_generate_grounded_architecture_botanical_tree_and_eroded_terrain() {
    let budgets = ResourceBudgets::default();

    // 1. Pagoda architecture grammar grounded at y = 0
    let arch = generate_architectural_structure(
        &ArchStructureSpec {
            roof_style: RoofStyle::PagodaCurved,
            stories: 3,
            ..Default::default()
        },
        &budgets,
    )
    .unwrap();
    assert!(arch.len() >= 10);
    let plinth_min_y = arch[0]
        .mesh
        .vertices
        .iter()
        .map(|v| v.position.y + arch[0].transform.translation.y)
        .fold(f32::INFINITY, f32::min);
    assert!(
        plinth_min_y.abs() < 0.02,
        "plinth should ground at y≈0, got {plinth_min_y}"
    );

    // 2. Botanical tree grammar with instanced canopy pads
    let tree = generate_botanical_tree(&BotanicalTreeSpec::default(), &budgets).unwrap();
    assert!(tree.trunk_and_branches.faces.len() > 100);
    assert!(tree.canopy_pad_instances.len() >= 8);

    // 3. Thermal-talus terrain patch
    let terrain = generate_terrain_patch(&TerrainPatchSpec::default(), &budgets).unwrap();
    assert_eq!(terrain.faces.len(), 36 * 36);

    // 4. Scale-proportional bevelled panel
    let panel = generate_bevelled_panel(1.0, 0.5, 0.08, 0.04, &budgets).unwrap();
    assert!(panel.faces.len() > 6);
}

#[test]
fn surface_error_bounded_decimation_respects_rms_budget() {
    let budgets = ResourceBudgets::default();
    let sphere = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 1.0,
            segments: 32,
            rings: 24,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap()
    .to_render_mesh();

    let self_err = measure_surface_error(&sphere, &sphere);
    assert!(self_err.rms_error < 1e-4);

    let (lod, rep, err) = decimate_bounded_surface_error(&sphere, 400, 1.5);
    assert!(lod.triangle_count() < sphere.triangle_count());
    assert!(rep.output_triangles == lod.triangle_count());
    assert!(
        err.normalized_rms_pct <= 1.5,
        "expected bounded RMS <= 1.5%, got {:.3}%",
        err.normalized_rms_pct
    );
}
