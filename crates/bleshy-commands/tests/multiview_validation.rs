use bleshy_commands::mcp::{McpSession, handle_mcp_request};
use bleshy_commands::multiview_eval::{
    MultiViewDefectSeverity, MultiViewEvalConfig, MultiViewEvalReport,
};
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{ObjectId, ResourceBudgets};
use bleshy_geometry::{ContactRelation, FlushAlignment, PrimitiveSpec};
use bleshy_math::{Transform, Vec3};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use bleshy_render::RenderBackend;
use bleshy_scene::{InspectionView, MeshAsset};
use serde_json::{Value, json};

fn exec_ok(engine: &mut CommandEngine, cmd: Command) -> Value {
    let resp = engine.execute(cmd);
    assert!(resp.ok, "command failed: {:?}", resp.error);
    resp.data.unwrap_or(Value::Null)
}

fn add_box(
    engine: &mut CommandEngine,
    name: &str,
    size: [f32; 3],
    pos: [f32; 3],
    parent_id: Option<ObjectId>,
) -> ObjectId {
    let data = exec_ok(
        engine,
        Command::CreatePrimitive {
            name: name.into(),
            spec: PrimitiveSpec::Box {
                width: size[0],
                height: size[1],
                depth: size[2],
            },
            transform: Transform::from_translation(Vec3::from_array(pos)),
            smooth: false,
            region: name.into(),
            parent_id,
        },
    );
    serde_json::from_value(data["object_id"].clone()).unwrap()
}

/// Build a unit box centered at origin with one face omitted (e.g. missing back `-Z` or bottom `-Y`).
fn box_missing_face(omit_face: &str) -> EditableMesh {
    let mut em = EditableMesh::empty();
    let h = 0.5_f32;
    let corners = [
        Vec3::new(-h, -h, -h), // 0: L B K
        Vec3::new(h, -h, -h),  // 1: R B K
        Vec3::new(h, h, -h),   // 2: R T K
        Vec3::new(-h, h, -h),  // 3: L T K
        Vec3::new(-h, -h, h),  // 4: L B F
        Vec3::new(h, -h, h),   // 5: R B F
        Vec3::new(h, h, h),    // 6: R T F
        Vec3::new(-h, h, h),   // 7: L T F
    ];
    for p in corners {
        em.add_vertex(EditVertex::new(p));
    }
    let faces = [
        ("front", vec![4, 5, 6, 7]),
        ("back", vec![1, 0, 3, 2]),
        ("right", vec![5, 1, 2, 6]),
        ("left", vec![0, 4, 7, 3]),
        ("top", vec![3, 7, 6, 2]),
        ("bottom", vec![0, 1, 5, 4]),
    ];
    for (label, verts) in faces {
        if label != omit_face {
            em.add_face(EditFace::new(verts));
        }
    }
    bleshy_geometry::sculpt::recompute_normals(&mut em);
    em
}

#[test]
fn clean_grounded_assembly_passes_all_six_views_and_preserves_scene() {
    let mut engine = CommandEngine::new("clean_desk", ResourceBudgets::default());
    let base = add_box(&mut engine, "base", [1.0, 0.4, 0.8], [0.0, 0.2, 0.0], None);
    let top = add_box(&mut engine, "top", [1.2, 0.1, 0.9], [0.0, 0.45, 0.0], None);
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("base_ground".into()),
            subject: base,
            target: None,
            ground_y: Some(0.0),
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
    );
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("top_on_base".into()),
            subject: top,
            target: Some(base),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
    );

    let scene_before = serde_json::to_vec(&engine.scene).unwrap();
    let hist_before = engine.history.entries().len();

    let out_dir = std::env::temp_dir().join(format!("bleshy_mv_clean_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);

    let data = exec_ok(
        &mut engine,
        Command::ValidateMultiView(MultiViewEvalConfig {
            resolution: 128,
            backend: RenderBackend::CpuOnly,
            output_dir: Some(out_dir.clone()),
            prefix: Some("clean_desk".into()),
            contact_sheet: true,
            ..Default::default()
        }),
    );
    let report: MultiViewEvalReport = serde_json::from_value(data).unwrap();

    // Scene and history must remain byte-for-byte unchanged!
    assert_eq!(serde_json::to_vec(&engine.scene).unwrap(), scene_before);
    assert_eq!(engine.history.entries().len(), hist_before);

    // Standardized 6 viewpoints: three_quarter, front, back, left, right, bottom.
    assert_eq!(report.views.len(), 6);
    let view_kinds: Vec<InspectionView> = report.views.iter().map(|v| v.view).collect();
    assert!(view_kinds.contains(&InspectionView::ThreeQuarter));
    assert!(view_kinds.contains(&InspectionView::Front));
    assert!(view_kinds.contains(&InspectionView::Back));
    assert!(view_kinds.contains(&InspectionView::Left));
    assert!(view_kinds.contains(&InspectionView::Right));
    assert!(view_kinds.contains(&InspectionView::Bottom));

    assert!(
        report.passed,
        "clean grounded assembly should pass, score={:.1}, defects={:?}",
        report.aggregate_score, report.defects
    );
    assert!(report.aggregate_score >= 85.0);
    assert_eq!(report.detached_components.len(), 0);
    assert_eq!(report.unintended_intersections.len(), 0);
    assert_eq!(report.hidden_defect_count, 0);
    assert_eq!(report.backend, "cpu_tile_raster");

    // Visual contact sheet and per-view PNGs written cleanly.
    let sheet_path = report
        .contact_sheet_path
        .as_ref()
        .expect("contact sheet path");
    assert!(sheet_path.exists());
    let sheet_img = image::open(sheet_path).unwrap().to_rgba8();
    assert!(sheet_img.width() >= 128 * 3);
    assert!(sheet_img.height() >= 128 * 2);

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn detects_detached_part_hidden_behind_primary_facade() {
    let mut engine = CommandEngine::new("hidden_detached", ResourceBudgets::default());
    // Large solid front screen/wall completely occluding a floating cube tucked behind it (-Z).
    let _facade = add_box(
        &mut engine,
        "main_facade",
        [2.0, 2.0, 0.3],
        [0.0, 1.0, 0.0],
        None,
    );
    let stray = add_box(
        &mut engine,
        "hidden_stray_part",
        [0.25, 0.25, 0.25],
        [0.0, 1.0, -0.85],
        None,
    );

    let data = exec_ok(
        &mut engine,
        Command::ValidateMultiView(MultiViewEvalConfig {
            resolution: 128,
            backend: RenderBackend::CpuOnly,
            ..Default::default()
        }),
    );
    let report: MultiViewEvalReport = serde_json::from_value(data).unwrap();

    assert!(
        !report.passed,
        "detached floating part must fail validation"
    );
    assert!(
        report
            .detached_components
            .iter()
            .any(|d| d.object_id == stray && d.nearest_gap_m > 0.4),
        "expected stray part in detached_components: {:?}",
        report.detached_components
    );
    let hidden_defect = report
        .defects
        .iter()
        .find(|d| d.code == "detached_component" && d.objects.contains(&stray))
        .expect("detached_component defect");
    assert!(
        hidden_defect.hidden_from_primary,
        "floating part behind facade must be flagged as hidden_from_primary: {hidden_defect:?}"
    );
    assert!(report.hidden_defect_count >= 1);
    assert!(
        hidden_defect.views.contains(&InspectionView::Back)
            || hidden_defect.views.contains(&InspectionView::Left)
            || hidden_defect.views.contains(&InspectionView::Right),
        "non-primary views must reveal hidden detached part: {:?}",
        hidden_defect.views
    );
}

#[test]
fn detects_incomplete_back_and_unsealed_underside_hidden_from_primary_camera() {
    for (omit, expected_view) in [
        ("back", InspectionView::Back),
        ("bottom", InspectionView::Bottom),
    ] {
        let mut engine = CommandEngine::new(format!("missing_{omit}"), ResourceBudgets::default());
        let open_mesh = box_missing_face(omit);
        let mid = engine
            .scene
            .add_mesh(MeshAsset::from_editable(format!("open_{omit}"), open_mesh));
        let _oid = engine
            .scene
            .create_object(
                format!("open_{omit}"),
                Some(mid),
                Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
                None,
                &engine.budgets,
            )
            .unwrap();

        let data = exec_ok(
            &mut engine,
            Command::ValidateMultiView(MultiViewEvalConfig {
                resolution: 128,
                backend: RenderBackend::CpuOnly,
                ..Default::default()
            }),
        );
        let report: MultiViewEvalReport = serde_json::from_value(data).unwrap();

        assert!(
            !report.passed,
            "missing {omit} face must fail multi-view validation (score={:.1}, defects={:?})",
            report.aggregate_score, report.defects
        );
        assert!(
            report.hidden_defect_count >= 1,
            "missing {omit} face must be flagged as hidden from primary camera: {:?}",
            report.defects
        );
        assert!(
            report.defects.iter().any(|d| {
                d.hidden_from_primary
                    && d.views.contains(&expected_view)
                    && (d.code == "unsealed_boundary_hole" || d.code == "incomplete_view_surface")
            }),
            "expected hidden hole/incomplete surface on {expected_view:?}, got {:?}",
            report.defects
        );
    }
}

#[test]
fn detects_unintended_intersections_without_false_positives_on_non_intersecting_aabbs() {
    // 1. Genuine deep mesh penetration must be caught.
    let mut bad_engine = CommandEngine::new("intersecting", ResourceBudgets::default());
    let a = add_box(
        &mut bad_engine,
        "cabinet",
        [1.0, 1.0, 0.6],
        [0.0, 0.5, 0.0],
        None,
    );
    let b = add_box(
        &mut bad_engine,
        "colliding_box",
        [0.6, 0.6, 0.6],
        [0.25, 0.5, 0.0],
        None,
    );

    let bad_data = exec_ok(
        &mut bad_engine,
        Command::ValidateMultiView(MultiViewEvalConfig {
            resolution: 96,
            backend: RenderBackend::CpuOnly,
            ..Default::default()
        }),
    );
    let bad_report: MultiViewEvalReport = serde_json::from_value(bad_data).unwrap();
    assert!(
        bad_report
            .unintended_intersections
            .iter()
            .any(|i| (i.object_a == a && i.object_b == b) || (i.object_a == b && i.object_b == a)),
        "deep mesh collision must be detected: {:?}",
        bad_report.unintended_intersections
    );
    assert!(
        bad_report
            .defects
            .iter()
            .any(|d| d.code == "unintended_intersection")
    );

    // 2. Clean touching parts (0 penetration) must have ZERO unintended intersections.
    let mut clean_engine = CommandEngine::new("touching_only", ResourceBudgets::default());
    let _left = add_box(
        &mut clean_engine,
        "left",
        [0.6, 0.6, 0.6],
        [-0.3, 0.3, 0.0],
        None,
    );
    let _right = add_box(
        &mut clean_engine,
        "right",
        [0.6, 0.6, 0.6],
        [0.3, 0.3, 0.0],
        None,
    );
    let clean_data = exec_ok(
        &mut clean_engine,
        Command::ValidateMultiView(MultiViewEvalConfig {
            resolution: 96,
            backend: RenderBackend::CpuOnly,
            ..Default::default()
        }),
    );
    let clean_report: MultiViewEvalReport = serde_json::from_value(clean_data).unwrap();
    assert!(
        clean_report.unintended_intersections.is_empty(),
        "clean flush contact must not trigger intersection false positives: {:?}",
        clean_report.unintended_intersections
    );

    // 3. Concave/L-shaped mesh whose AABB encloses a nested cube with >15% overlap volume,
    //    yet zero actual triangle intersection (verifies narrow-phase BVH eliminates AABB false positives).
    let mut concave_engine = CommandEngine::new("concave_no_hit", ResourceBudgets::default());
    let mut l_mesh = EditableMesh::empty();
    // Build a closed L-shaped prism by combining two touching axis-aligned arms in one mesh:
    // vertical arm x in [-0.5, -0.2], y in [0.0, 1.0], z in [-0.4, 0.4]
    // horizontal arm x in [-0.2, 0.5], y in [0.0, 0.25], z in [-0.4, 0.4]
    let add_box_to_em = |em: &mut EditableMesh, min: Vec3, max: Vec3| {
        let base = em.vertices.len() as u32;
        let pts = [
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, max.y, min.z),
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, max.y, max.z),
            Vec3::new(min.x, max.y, max.z),
        ];
        for p in pts {
            em.add_vertex(EditVertex::new(p));
        }
        for f in [
            [4u32, 5, 6, 7],
            [1, 0, 3, 2],
            [5, 1, 2, 6],
            [0, 4, 7, 3],
            [3, 7, 6, 2],
            [0, 1, 5, 4],
        ] {
            em.add_face(EditFace::new(f.iter().map(|&i| base + i).collect()));
        }
    };
    add_box_to_em(
        &mut l_mesh,
        Vec3::new(-0.5, 0.0, -0.4),
        Vec3::new(-0.2, 1.0, 0.4),
    );
    add_box_to_em(
        &mut l_mesh,
        Vec3::new(-0.2, 0.0, -0.4),
        Vec3::new(0.5, 0.25, 0.4),
    );
    bleshy_geometry::sculpt::recompute_normals(&mut l_mesh);
    let l_mid = concave_engine
        .scene
        .add_mesh(MeshAsset::from_editable("l_bracket", l_mesh));
    let _l_oid = concave_engine
        .scene
        .create_object(
            "l_bracket",
            Some(l_mid),
            Transform::IDENTITY,
            None,
            &concave_engine.budgets,
        )
        .unwrap();
    // Place a cube cleanly inside the empty pocket [0.05..0.45, 0.26..0.76, -0.2..0.2] — 100% inside L's AABB!
    let _nested = add_box(
        &mut concave_engine,
        "nested_prop",
        [0.4, 0.5, 0.4],
        [0.25, 0.51, 0.0],
        None,
    );
    let concave_data = exec_ok(
        &mut concave_engine,
        Command::ValidateMultiView(MultiViewEvalConfig {
            resolution: 96,
            backend: RenderBackend::CpuOnly,
            ..Default::default()
        }),
    );
    let concave_report: MultiViewEvalReport = serde_json::from_value(concave_data).unwrap();
    assert!(
        concave_report.unintended_intersections.is_empty(),
        "non-intersecting prop inside concave AABB must not trigger false intersection: {:?}",
        concave_report.unintended_intersections
    );
}

#[test]
fn integrates_surface_contact_validation_and_mcp_multiview_inspect() {
    let mut session = McpSession::new(ResourceBudgets::default());
    // Create a scene where a contact constraint is intentionally violated (auto_resolve=false).
    let setup = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "bleshy_exec",
                "arguments": {
                    "commands": [
                        {"op": "create_scene", "name": "contact_violation"},
                        {"op": "configure_contact_solver", "auto_resolve": false},
                        {"op": "create_primitive", "name": "table", "spec": {"kind": "box", "width": 1.2, "height": 0.7, "depth": 0.8}, "transform": {"translation": [0.0, 0.35, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0], "scale": [1.0, 1.0, 1.0]}},
                        {"op": "create_primitive", "name": "lamp", "spec": {"kind": "box", "width": 0.3, "height": 0.4, "depth": 0.3}, "transform": {"translation": [0.0, 1.3, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0], "scale": [1.0, 1.0, 1.0]}}
                    ]
                }
            }
        }),
    )
    .unwrap();
    assert_eq!(setup["result"]["isError"], json!(false), "{setup}");
    let table_id = session.engine.scene.find_object_by_name("table").unwrap();
    let lamp_id = session.engine.scene.find_object_by_name("lamp").unwrap();

    // Add an unresolved rests_on constraint (lamp floats 0.4m above table).
    let add_c = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "bleshy_exec",
                "arguments": {
                    "command": {
                        "op": "add_contact_constraint",
                        "id": "lamp_on_table",
                        "subject": lamp_id,
                        "target": table_id,
                        "relation": "rests_on",
                        "resolve": false
                    }
                }
            }
        }),
    )
    .unwrap();
    assert_eq!(add_c["result"]["isError"], json!(false), "{add_c}");

    // Inspect via MCP bleshy_inspect mode="multiview".
    let mv = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "bleshy_inspect",
                "arguments": {
                    "mode": "multiview",
                    "resolution": 96,
                    "backend": "cpu"
                }
            }
        }),
    )
    .unwrap();
    assert_eq!(mv["result"]["isError"], json!(false), "{mv}");
    let body: Value =
        serde_json::from_str(mv["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let report: MultiViewEvalReport = serde_json::from_value(body["data"].clone()).unwrap();
    assert!(!report.passed);
    assert!(
        report
            .defects
            .iter()
            .any(|d| d.code == "surface_contact_violation"
                && d.severity == MultiViewDefectSeverity::Critical),
        "expected surface_contact_violation defect: {:?}",
        report.defects
    );

    // Solve contacts -> multi-view validation now passes cleanly!
    exec_ok(
        &mut session.engine,
        Command::SolveContactConstraints {
            tolerance: None,
            max_iterations: None,
            fail_on_conflict: true,
        },
    );
    let mv_after = exec_ok(
        &mut session.engine,
        Command::ValidateMultiView(MultiViewEvalConfig {
            resolution: 96,
            backend: RenderBackend::CpuOnly,
            ..Default::default()
        }),
    );
    let report_after: MultiViewEvalReport = serde_json::from_value(mv_after).unwrap();
    assert!(
        report_after.passed,
        "after solving contacts, multi-view validation should pass: {:?}",
        report_after.defects
    );
}

fn assert_fitted(engine: &mut CommandEngine, count: usize) {
    let report = engine
        .scene
        .evaluate_contact_constraints(&engine.budgets, Some(1e-5))
        .unwrap();
    assert_eq!(report.statuses.len(), count);
    assert!(
        report.converged
            && report
                .statuses
                .iter()
                .all(|s| s.satisfied && s.has_footprint_overlap != Some(false)),
        "{report:?}"
    );
}

#[test]
fn chair_posts_keep_flat_caps_and_splay_when_retessellated() {
    let mut engine = CommandEngine::new("caps", Default::default());
    exec_ok(
        &mut engine,
        serde_json::from_value(json!({
            "op":"generate", "intent":"wooden chair", "quality":"standard"
        }))
        .unwrap(),
    );
    let leg = engine
        .scene
        .objects
        .values()
        .find(|o| o.name.ends_with("/leg_1"))
        .unwrap()
        .id;
    for quality in ["lightweight", "studio"] {
        exec_ok(
            &mut engine,
            serde_json::from_value(json!({
                "op":"set_generation_profile", "object_id":leg, "quality":quality
            }))
            .unwrap(),
        );
        engine.scene.update_world_transforms();
        let world = engine.scene.objects[&leg].world_matrix;
        let mesh = engine
            .scene
            .resolve_object_render_mesh(leg, &engine.budgets)
            .unwrap()
            .unwrap();
        // Every vertex belongs to a level ring. Their centres must still be
        // offset horizontally even after rebuilding only this leg.
        let mut ends = [Vec::new(), Vec::new()];
        for &p in &mesh.positions {
            let p = world.transform_point3(p);
            let end = usize::from(p.y > 0.2);
            let plane = [0.3875 * 0.15, 0.3875][end];
            assert!((p.y - plane).abs() < 1e-5, "{p:?}");
            ends[end].push(p);
        }
        let [bottom, top] = ends.map(|ring| {
            assert!(ring.len() >= 3);
            ring.iter().sum::<Vec3>() / ring.len() as f32
        });
        assert!((top - bottom).with_y(0.).length() > 0.075);
        assert_fitted(&mut engine, 8);
    }

    let before = engine.scene.objects[&leg].mesh;
    for bad in ["invalid", "NaN", "1e20", "-2"] {
        engine
            .scene
            .objects
            .get_mut(&leg)
            .unwrap()
            .metadata
            .insert("post_rake".into(), bad.into());
        let response = engine.execute(
            serde_json::from_value(json!({
                "op":"set_generation_profile", "object_id":leg, "quality":"standard"
            }))
            .unwrap(),
        );
        assert!(!response.ok);
        assert_eq!(engine.scene.objects[&leg].mesh, before);
    }
}

#[test]
fn generated_joints_survive_quality_changes_and_repeated_support_edits() {
    for (intent, support, count) in [
        ("wooden chair", "apron", 8),
        ("round table", "top", 8),
        ("modern desk", "top", 8),
        ("retro oscilloscope", "faceplate", 1),
        ("patient monitor", "housing", 4),
    ] {
        let mut engine = CommandEngine::new(intent, Default::default());
        let root = exec_ok(
            &mut engine,
            serde_json::from_value(json!({
                "op":"generate", "intent":intent, "quality":"draft"
            }))
            .unwrap(),
        )["root_id"]
            .clone();
        assert_fitted(&mut engine, count);
        let joints = engine.scene.contact_constraints.clone();
        exec_ok(
            &mut engine,
            serde_json::from_value(json!({
                "op":"set_generation_profile", "object_id":root, "quality":"high"
            }))
            .unwrap(),
        );
        assert_eq!(engine.scene.contact_constraints, joints);
        assert_fitted(&mut engine, count);
        let id = engine
            .scene
            .objects
            .values()
            .find(|o| o.name.ends_with(&format!("/{support}_1")))
            .unwrap()
            .id;
        let original = engine.scene.objects[&id].local_transform;
        let child = joints
            .iter()
            .find(|j| j.target == bleshy_scene::ContactTarget::Object { object_id: id })
            .unwrap()
            .subject;
        let before = engine.scene.objects[&child].local_transform;
        for scale in [1.3, 0.8, 1.] {
            let mut transform = original;
            if support == "faceplate" {
                transform.scale.z = scale;
            } else {
                transform.scale.y = scale;
            }
            exec_ok(
                &mut engine,
                Command::TransformObject {
                    object_id: id,
                    transform,
                },
            );
            assert_fitted(&mut engine, count);
            let moved = engine.scene.objects[&child]
                .local_transform
                .translation
                .distance(before.translation);
            assert_eq!(moved > 1e-5, scale != 1., "{intent} at scale {scale}");
        }
    }
}

#[test]
fn regression_benchmark_validates_procedural_furniture_and_equipment() {
    for intent in [
        "wooden chair",
        "retro oscilloscope",
        "wooden cabinet",
        "modern desk",
        "patient monitor",
    ] {
        for quality in ["draft", "lightweight", "standard", "high", "studio"] {
            let mut engine = CommandEngine::new(intent, ResourceBudgets::default());
            exec_ok(
                &mut engine,
                serde_json::from_value(json!({
                    "op": "generate",
                    "intent": intent,
                    "quality": quality,
                    "seed": 42
                }))
                .unwrap(),
            );
            let data = exec_ok(
                &mut engine,
                Command::ValidateMultiView(MultiViewEvalConfig {
                    resolution: 128,
                    backend: RenderBackend::CpuOnly,
                    ..Default::default()
                }),
            );
            let report: MultiViewEvalReport = serde_json::from_value(data).unwrap();
            assert_eq!(report.views.len(), 6);
            assert!(
                report.passed && report.aggregate_score >= 95.0,
                "procedural '{intent}' at {quality} must pass multi-view gate >= 95.0 (got {:.1}): {:?}",
                report.aggregate_score,
                report.defects
            );
            assert!(
                report.detached_components.is_empty(),
                "procedural '{intent}' must have zero detached components: {:?}",
                report.detached_components
            );
            assert!(
                report.unintended_intersections.is_empty(),
                "procedural '{intent}' must have zero unintended intersections: {:?}",
                report.unintended_intersections
            );
            assert!(
                !report
                    .defects
                    .iter()
                    .any(|d| d.severity == MultiViewDefectSeverity::Critical),
                "procedural '{intent}' must have zero critical defects: {:?}",
                report.defects
            );
            assert!(
                report.elapsed_ms < 10_000.0,
                "CPU multi-view eval on '{intent}' should stay fast (took {:.1}ms)",
                report.elapsed_ms
            );
        }
    }
}

#[test]
fn dsl_validate_multiview_and_invalid_config_rejection() {
    let mut engine = CommandEngine::new("dsl_mv", ResourceBudgets::default());
    // Empty scene must fail cleanly.
    let empty_resp = engine.execute(Command::ValidateMultiView(MultiViewEvalConfig {
        resolution: 96,
        backend: RenderBackend::CpuOnly,
        ..Default::default()
    }));
    assert!(!empty_resp.ok);

    // Invalid resolution and path traversal must be rejected before running.
    let bad_res = engine.execute(Command::ValidateMultiView(MultiViewEvalConfig {
        resolution: 16,
        ..Default::default()
    }));
    assert!(!bad_res.ok);

    let bad_path = engine.execute(Command::ValidateMultiView(MultiViewEvalConfig {
        output_dir: Some(std::path::PathBuf::from("../escape_dir")),
        ..Default::default()
    }));
    assert!(!bad_path.ok);

    // DSL validate_multiview executes end-to-end cleanly and returns a passing 6-view report.
    let (responses, bindings) = bleshy_commands::dsl::execute_dsl(
        &mut engine,
        "scene \"dsl_mv_ok\"\nbox 1.0 0.6 0.8 as base | move 0 0.3 0\nbox 0.4 0.3 0.4 as top | move 0 0.8 0 | rests_on base\nvalidate_multiview 96 cpu",
    )
    .expect("execute_dsl must succeed");
    assert!(bindings.contains_key("base") && bindings.contains_key("top"));
    let last = responses.last().expect("validate_multiview response");
    assert!(
        last.ok,
        "validate_multiview DSL command failed: {:?}",
        last.error
    );
    let rep: MultiViewEvalReport = serde_json::from_value(last.data.clone().unwrap()).unwrap();
    assert_eq!(rep.views.len(), 6);
    assert!(
        rep.passed,
        "clean DSL assembly should pass: {:?}",
        rep.defects
    );
}

#[test]
#[ignore = "opt-in release benchmark for CPU vs GPU multi-view validation"]
fn bench_multiview_validation_cpu_and_gpu() {
    let intents = [
        "wooden chair",
        "retro oscilloscope",
        "wooden cabinet",
        "modern desk",
    ];
    println!("\n=== Multi-View Validation Benchmark ===");
    for intent in intents {
        let mut engine = CommandEngine::new(intent, ResourceBudgets::default());
        let t_gen = std::time::Instant::now();
        exec_ok(
            &mut engine,
            serde_json::from_value(json!({
                "op": "generate",
                "intent": intent,
                "quality": "standard",
                "seed": 42
            }))
            .unwrap(),
        );
        let gen_ms = t_gen.elapsed().as_secs_f64() * 1000.0;

        for (label, res, backend) in [
            ("cpu_128", 128u32, RenderBackend::CpuOnly),
            ("cpu_256", 256u32, RenderBackend::CpuOnly),
            ("auto_256", 256u32, RenderBackend::Auto),
        ] {
            // Warmup + 3 timed trials
            let _ = exec_ok(
                &mut engine,
                Command::ValidateMultiView(MultiViewEvalConfig {
                    resolution: res,
                    backend,
                    ..Default::default()
                }),
            );
            let mut times = Vec::new();
            let mut last_rep: Option<MultiViewEvalReport> = None;
            for _ in 0..3 {
                let data = exec_ok(
                    &mut engine,
                    Command::ValidateMultiView(MultiViewEvalConfig {
                        resolution: res,
                        backend,
                        ..Default::default()
                    }),
                );
                let rep: MultiViewEvalReport = serde_json::from_value(data).unwrap();
                times.push(rep.elapsed_ms);
                last_rep = Some(rep);
            }
            let mean_ms = times.iter().sum::<f64>() / times.len() as f64;
            let rep = last_rep.unwrap();
            println!(
                "intent={intent:20} mode={label:8} backend={:15} gen_ms={gen_ms:6.2} mv_mean_ms={mean_ms:7.2} score={:5.1} passed={} objs={} tris={} defects={} hidden={}",
                rep.backend,
                rep.aggregate_score,
                rep.passed,
                rep.total_objects,
                rep.total_triangles,
                rep.defects.len(),
                rep.hidden_defect_count
            );
        }
    }
}
