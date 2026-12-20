use bleshy_commands::mcp::{McpSession, handle_mcp_request};
use bleshy_commands::{Command, CommandEngine};
use bleshy_core::{ObjectId, ResourceBudgets};
use bleshy_geometry::{
    AssetCategory, ConflictPolicy, ContactFrame, ContactRelation, DetailQualityTier,
    FlushAlignment, PrimitiveSpec, SemanticAssetSpec, SemanticPartSpec, SpatialConstraint,
    StyleProfile, SurfaceSide,
};
use bleshy_math::{Aabb, Quat, Transform, Vec3};
use bleshy_scene::ContactConflictKind;
use serde_json::{Value, json};
use std::f32::consts::FRAC_PI_4;

fn exec_ok(engine: &mut CommandEngine, cmd: Command) -> Value {
    let resp = engine.execute(cmd);
    assert!(resp.ok, "command failed: {:?}", resp.error);
    resp.data.unwrap_or(Value::Null)
}

fn create_box(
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

fn create_cylinder(
    engine: &mut CommandEngine,
    name: &str,
    radius: f32,
    height: f32,
    pos: [f32; 3],
    parent_id: Option<ObjectId>,
) -> ObjectId {
    let data = exec_ok(
        engine,
        Command::CreatePrimitive {
            name: name.into(),
            spec: PrimitiveSpec::Cylinder {
                radius,
                height,
                segments: 20,
                capped: true,
            },
            transform: Transform::from_translation(Vec3::from_array(pos)),
            smooth: true,
            region: name.into(),
            parent_id,
        },
    );
    serde_json::from_value(data["object_id"].clone()).unwrap()
}

fn world_subtree_aabb(engine: &mut CommandEngine, root: ObjectId) -> Aabb {
    engine.scene.update_world_transforms();
    let mut stack = vec![root];
    let mut aabb = Aabb::EMPTY;
    while let Some(id) = stack.pop() {
        let obj = &engine.scene.objects[&id];
        stack.extend(obj.children.iter().copied());
        if !obj.visible {
            continue;
        }
        let world = obj.world_matrix;
        if let Ok(Some(rm)) = engine.scene.resolve_object_render_mesh(id, &engine.budgets) {
            for &p in &rm.positions {
                aabb.expand_point(world.transform_point3(p));
            }
        }
    }
    aabb
}

fn assert_near(actual: f32, expected: f32, tol: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: expected {expected:.5} +- {tol:.5}, got {actual:.5} (diff {:.5})",
        (actual - expected).abs()
    );
}

#[test]
fn furniture_resize_and_replace_preserve_contacts_and_untouched_parts() {
    let mut engine = CommandEngine::new("furniture_contacts", ResourceBudgets::default());

    let floor = create_box(
        &mut engine,
        "floor",
        [6.0, 0.2, 6.0],
        [0.0, -0.1, 0.0],
        None,
    );
    let back_wall = create_box(
        &mut engine,
        "back_wall",
        [6.0, 3.0, 0.2],
        [0.0, 1.5, -2.0],
        None,
    );
    let leg = create_box(
        &mut engine,
        "table_leg",
        [0.8, 0.7, 0.6],
        [0.0, 0.5, 0.0],
        None,
    );
    let tabletop = create_box(
        &mut engine,
        "tabletop",
        [1.4, 0.08, 0.8],
        [0.0, 1.5, 0.0],
        None,
    );

    // Nested lamp assembly (group with base + stem + shade) placed initially floating.
    let lamp_group = engine
        .scene
        .create_object(
            "lamp_assembly",
            None,
            Transform::from_translation(Vec3::new(0.25, 2.2, 0.0)),
            None,
            &engine.budgets,
        )
        .unwrap();
    let _lamp_base = create_cylinder(
        &mut engine,
        "lamp_base",
        0.10,
        0.06,
        [0.0, 0.03, 0.0],
        Some(lamp_group),
    );
    let _lamp_stem = create_cylinder(
        &mut engine,
        "lamp_stem",
        0.02,
        0.30,
        [0.0, 0.21, 0.0],
        Some(lamp_group),
    );
    let _lamp_shade = create_cylinder(
        &mut engine,
        "lamp_shade",
        0.14,
        0.18,
        [0.0, 0.42, 0.0],
        Some(lamp_group),
    );

    // Bookcase to rest on floor and sit flush against the back wall (+Z face).
    let bookcase = create_box(
        &mut engine,
        "bookcase",
        [1.0, 1.8, 0.36],
        [-1.5, 1.4, -0.5],
        None,
    );

    // Unrelated chair across the room: must never be modified by contact resolution.
    let chair = create_box(
        &mut engine,
        "unconstrained_chair",
        [0.5, 0.9, 0.5],
        [2.1, 0.45, 1.3],
        None,
    );
    let chair_before = engine.scene.objects[&chair].local_transform;

    // Register surface-contact chain: floor <- table_leg <- tabletop <- lamp_assembly
    // and floor + back_wall <- bookcase.
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("leg_on_floor".into()),
            subject: leg,
            target: Some(floor),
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
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("top_on_leg".into()),
            subject: tabletop,
            target: Some(leg),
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
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("lamp_on_top".into()),
            subject: lamp_group,
            target: Some(tabletop),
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
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("bookcase_on_floor".into()),
            subject: bookcase,
            target: Some(floor),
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
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("bookcase_flush_wall".into()),
            subject: bookcase,
            target: Some(back_wall),
            ground_y: None,
            relation: ContactRelation::FlushTo,
            side: Some(SurfaceSide::PosZ),
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
    );

    // Initial check: every contact holds cleanly and chair is untouched.
    assert_near(
        world_subtree_aabb(&mut engine, leg).min.y,
        0.0,
        1e-4,
        "leg bottom",
    );
    assert_near(
        world_subtree_aabb(&mut engine, tabletop).min.y,
        0.70,
        1e-4,
        "tabletop bottom",
    );
    assert_near(
        world_subtree_aabb(&mut engine, lamp_group).min.y,
        0.78,
        1e-4,
        "lamp bottom",
    );
    let bc_bb = world_subtree_aabb(&mut engine, bookcase);
    let wall_bb = world_subtree_aabb(&mut engine, back_wall);
    assert_near(bc_bb.min.y, 0.0, 1e-4, "bookcase bottom");
    assert_near(
        bc_bb.min.z,
        wall_bb.max.z,
        1e-4,
        "bookcase back flush to wall",
    );
    assert_eq!(engine.scene.objects[&chair].local_transform, chair_before);

    // 1. Resize table leg taller (scale.y = 1.5 -> height 1.05m).
    // Leg must stay grounded on floor, tabletop must rise to 1.05, lamp assembly must rise to 1.13.
    let mut leg_tf = engine.scene.objects[&leg].local_transform;
    leg_tf.scale.y = 1.5;
    exec_ok(
        &mut engine,
        Command::TransformObject {
            object_id: leg,
            transform: leg_tf,
        },
    );
    assert_near(
        world_subtree_aabb(&mut engine, leg).min.y,
        0.0,
        1e-4,
        "scaled leg bottom",
    );
    assert_near(
        world_subtree_aabb(&mut engine, leg).max.y,
        1.05,
        1e-4,
        "scaled leg top",
    );
    assert_near(
        world_subtree_aabb(&mut engine, tabletop).min.y,
        1.05,
        1e-4,
        "tabletop after leg resize",
    );
    assert_near(
        world_subtree_aabb(&mut engine, lamp_group).min.y,
        1.13,
        1e-4,
        "lamp after leg resize",
    );
    assert_eq!(engine.scene.objects[&chair].local_transform, chair_before);

    // 2. Replace tabletop with a thicker RoundedCube (height 0.16m) via ReplaceComponent.
    // Tabletop stays resting on leg (1.05..1.21), lamp rises cleanly to 1.21.
    exec_ok(
        &mut engine,
        Command::ReplaceComponent {
            object_id: tabletop,
            spec: PrimitiveSpec::RoundedCube {
                width: 1.6,
                height: 0.16,
                depth: 0.9,
                radius: 0.015,
                segments: 2,
            },
            transform: None,
            smooth: true,
            region: None,
            preserve_contacts: true,
        },
    );
    let top_bb = world_subtree_aabb(&mut engine, tabletop);
    assert_near(top_bb.min.y, 1.05, 1e-4, "replaced tabletop bottom");
    assert_near(top_bb.max.y, 1.21, 1e-4, "replaced tabletop top");
    assert_near(
        world_subtree_aabb(&mut engine, lamp_group).min.y,
        1.21,
        1e-4,
        "lamp after tabletop replace",
    );

    // 3. Replace bookcase with a deeper cabinet (depth 0.60m).
    // Must remain on floor AND flush against back_wall without clipping into the wall!
    exec_ok(
        &mut engine,
        Command::ReplaceComponent {
            object_id: bookcase,
            spec: PrimitiveSpec::Box {
                width: 1.2,
                height: 2.0,
                depth: 0.60,
            },
            transform: None,
            smooth: false,
            region: None,
            preserve_contacts: true,
        },
    );
    let bc_bb2 = world_subtree_aabb(&mut engine, bookcase);
    assert_near(bc_bb2.min.y, 0.0, 1e-4, "replaced bookcase bottom");
    assert_near(
        bc_bb2.min.z,
        wall_bb.max.z,
        1e-4,
        "replaced bookcase flush to wall",
    );
    assert_eq!(engine.scene.objects[&chair].local_transform, chair_before);
}

#[test]
fn equipment_assembly_maintains_front_bezel_dials_and_coplanar_trim_on_resize() {
    let mut engine = CommandEngine::new("equipment_contacts", ResourceBudgets::default());

    let bench = create_box(
        &mut engine,
        "workbench",
        [2.4, 0.10, 1.2],
        [0.0, 0.75, 0.0],
        None,
    );
    let feet = create_box(
        &mut engine,
        "rubber_feet",
        [0.7, 0.04, 0.4],
        [0.0, 0.9, 0.0],
        None,
    );
    let chassis = create_box(
        &mut engine,
        "chassis",
        [0.8, 0.44, 0.48],
        [0.0, 1.3, 0.0],
        None,
    );
    let bezel = create_box(
        &mut engine,
        "front_bezel",
        [0.76, 0.40, 0.04],
        [0.0, 1.3, 0.6],
        None,
    );
    let dial = create_cylinder(
        &mut engine,
        "control_dial",
        0.04,
        0.03,
        [0.22, 1.2, 0.9],
        None,
    );
    // Rotate cylinder so its axis points along +Z (like a front-panel knob).
    let mut dial_tf = engine.scene.objects[&dial].local_transform;
    dial_tf.rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    exec_ok(
        &mut engine,
        Command::TransformObject {
            object_id: dial,
            transform: dial_tf,
        },
    );
    let status_bar = create_box(
        &mut engine,
        "status_bar",
        [0.16, 0.02, 0.02],
        [-0.2, 1.0, 0.8],
        None,
    );

    // feet rests_on bench, chassis rests_on feet, bezel flush_to chassis (+Z, against),
    // dial flush_to bezel (+Z, against), status_bar flush_to bezel (+Z, coplanar).
    for cmd in [
        Command::AddContactConstraint {
            id: Some("feet_on_bench".into()),
            subject: feet,
            target: Some(bench),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: Some(0.0005),
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("chassis_on_feet".into()),
            subject: chassis,
            target: Some(feet),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: Some(0.0005),
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("bezel_on_chassis".into()),
            subject: bezel,
            target: Some(chassis),
            ground_y: None,
            relation: ContactRelation::FlushTo,
            side: Some(SurfaceSide::PosZ),
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: Some(0.0005),
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("dial_on_bezel".into()),
            subject: dial,
            target: Some(bezel),
            ground_y: None,
            relation: ContactRelation::FlushTo,
            side: Some(SurfaceSide::PosZ),
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: Some(0.0005),
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("status_coplanar_bezel".into()),
            subject: status_bar,
            target: Some(bezel),
            ground_y: None,
            relation: ContactRelation::FlushTo,
            side: Some(SurfaceSide::PosZ),
            alignment: FlushAlignment::Coplanar,
            frame: None,
            offset: 0.0,
            tolerance: Some(0.0005),
            resolve: true,
        },
    ] {
        exec_ok(&mut engine, cmd);
    }

    // Resize chassis deeper and taller.
    let mut ch_tf = engine.scene.objects[&chassis].local_transform;
    ch_tf.scale = Vec3::new(1.0, 1.3, 1.5);
    exec_ok(
        &mut engine,
        Command::TransformObject {
            object_id: chassis,
            transform: ch_tf,
        },
    );

    let feet_bb = world_subtree_aabb(&mut engine, feet);
    let ch_bb = world_subtree_aabb(&mut engine, chassis);
    let bez_bb = world_subtree_aabb(&mut engine, bezel);
    let dial_bb = world_subtree_aabb(&mut engine, dial);
    let stat_bb = world_subtree_aabb(&mut engine, status_bar);

    assert_near(feet_bb.min.y, 0.80, 5e-4, "feet on bench");
    assert_near(ch_bb.min.y, feet_bb.max.y, 5e-4, "resized chassis on feet");
    assert_near(
        bez_bb.min.z,
        ch_bb.max.z,
        5e-4,
        "bezel flush against deeper chassis",
    );
    assert_near(
        dial_bb.min.z,
        bez_bb.max.z,
        5e-4,
        "dial flush against bezel",
    );
    assert_near(
        stat_bb.max.z,
        bez_bb.max.z,
        5e-4,
        "status bar coplanar with bezel front",
    );
}

#[test]
fn architectural_stack_updates_columns_beam_roof_and_annex_on_replacement() {
    let mut engine = CommandEngine::new("architecture_contacts", ResourceBudgets::default());

    let plinth = create_box(
        &mut engine,
        "plinth",
        [4.0, 0.4, 3.0],
        [0.0, 0.9, 0.0],
        None,
    );
    let col_l = create_cylinder(&mut engine, "col_left", 0.16, 2.4, [-1.5, 2.0, 0.0], None);
    let col_r = create_cylinder(&mut engine, "col_right", 0.16, 2.4, [1.5, 2.0, 0.0], None);
    let lintel = create_box(
        &mut engine,
        "lintel",
        [3.8, 0.30, 0.50],
        [0.0, 4.0, 0.0],
        None,
    );
    let roof = create_box(&mut engine, "roof", [4.4, 0.25, 3.4], [0.0, 5.0, 0.0], None);
    let annex = create_box(
        &mut engine,
        "annex_plinth",
        [2.0, 0.4, 3.0],
        [4.0, 0.9, 0.0],
        None,
    );

    for cmd in [
        Command::AddContactConstraint {
            id: Some("plinth_ground".into()),
            subject: plinth,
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
        Command::AddContactConstraint {
            id: Some("col_l_on_plinth".into()),
            subject: col_l,
            target: Some(plinth),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("col_r_on_plinth".into()),
            subject: col_r,
            target: Some(plinth),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("lintel_on_col".into()),
            subject: lintel,
            target: Some(col_l),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("roof_on_lintel".into()),
            subject: roof,
            target: Some(lintel),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
        Command::AddContactConstraint {
            id: Some("annex_ground".into()),
            subject: annex,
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
        Command::AddContactConstraint {
            id: Some("annex_flush_plinth".into()),
            subject: annex,
            target: Some(plinth),
            ground_y: None,
            relation: ContactRelation::FlushTo,
            side: Some(SurfaceSide::PosX),
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: true,
        },
    ] {
        exec_ok(&mut engine, cmd);
    }

    // Replace left column with a 3.2m tall column and widen plinth to 5.0m.
    exec_ok(
        &mut engine,
        Command::ReplaceComponent {
            object_id: col_l,
            spec: PrimitiveSpec::Cylinder {
                radius: 0.20,
                height: 3.2,
                segments: 24,
                capped: true,
            },
            transform: None,
            smooth: true,
            region: None,
            preserve_contacts: true,
        },
    );
    exec_ok(
        &mut engine,
        Command::ReplaceComponent {
            object_id: plinth,
            spec: PrimitiveSpec::Box {
                width: 5.0,
                height: 0.6,
                depth: 3.0,
            },
            transform: None,
            smooth: false,
            region: None,
            preserve_contacts: true,
        },
    );

    let plinth_bb = world_subtree_aabb(&mut engine, plinth);
    let col_l_bb = world_subtree_aabb(&mut engine, col_l);
    let lintel_bb = world_subtree_aabb(&mut engine, lintel);
    let roof_bb = world_subtree_aabb(&mut engine, roof);
    let annex_bb = world_subtree_aabb(&mut engine, annex);

    assert_near(plinth_bb.min.y, 0.0, 1e-4, "plinth grounded");
    assert_near(col_l_bb.min.y, 0.6, 1e-4, "column on thicker plinth");
    assert_near(lintel_bb.min.y, 3.8, 1e-4, "lintel on taller column");
    assert_near(roof_bb.min.y, 4.1, 1e-4, "roof on raised lintel");
    assert_near(
        annex_bb.min.x,
        plinth_bb.max.x,
        1e-4,
        "annex flush against widened plinth",
    );
}

#[test]
fn nested_rotated_and_non_uniformly_scaled_assemblies_resolve_accurately() {
    let mut engine = CommandEngine::new("nested_transforms", ResourceBudgets::default());

    // Rotated + non-uniformly scaled parent room.
    let room = engine
        .scene
        .create_object(
            "rotated_room",
            None,
            Transform {
                translation: Vec3::new(3.0, 1.0, -2.0),
                rotation: Quat::from_rotation_y(FRAC_PI_4),
                scale: Vec3::new(1.5, 0.5, 2.0),
            },
            None,
            &engine.budgets,
        )
        .unwrap();

    // Another differently rotated/scaled group holding the child prop.
    let prop_zone = engine
        .scene
        .create_object(
            "prop_zone",
            None,
            Transform {
                translation: Vec3::new(-1.0, 0.25, 0.5),
                rotation: Quat::from_rotation_y(-0.6),
                scale: Vec3::new(2.0, 0.8, 0.5),
            },
            None,
            &engine.budgets,
        )
        .unwrap();

    let wall = create_box(
        &mut engine,
        "wall",
        [2.0, 4.0, 0.2],
        [0.0, 2.0, 0.0],
        Some(room),
    );
    let pedestal = create_box(
        &mut engine,
        "pedestal",
        [1.0, 1.0, 1.0],
        [0.0, 0.5, 0.5],
        Some(room),
    );

    // Prop inside prop_zone with rotated wall target (TargetLocal frame) + resting on pedestal.
    let cabinet = create_box(
        &mut engine,
        "cabinet",
        [0.4, 0.6, 0.4],
        [1.0, 3.0, 1.0],
        Some(prop_zone),
    );
    // Match cabinet's world rotation to wall's world rotation so its back face is parallel to wall.
    let mut cab_tf = engine.scene.objects[&cabinet].local_transform;
    cab_tf.rotation = Quat::from_rotation_y(0.6 + FRAC_PI_4);
    exec_ok(
        &mut engine,
        Command::TransformObject {
            object_id: cabinet,
            transform: cab_tf,
        },
    );

    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("cab_on_pedestal".into()),
            subject: cabinet,
            target: Some(pedestal),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: Some(ContactFrame::World),
            offset: 0.0,
            tolerance: Some(1e-4),
            resolve: true,
        },
    );
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("cab_flush_wall".into()),
            subject: cabinet,
            target: Some(wall),
            ground_y: None,
            relation: ContactRelation::FlushTo,
            side: Some(SurfaceSide::PosZ),
            alignment: FlushAlignment::Against,
            frame: Some(ContactFrame::TargetLocal),
            offset: 0.0,
            tolerance: Some(1e-4),
            resolve: true,
        },
    );

    let ped_bb = world_subtree_aabb(&mut engine, pedestal);
    let cab_bb = world_subtree_aabb(&mut engine, cabinet);
    assert_near(
        cab_bb.min.y,
        ped_bb.max.y,
        1e-4,
        "nested cabinet resting on scaled pedestal",
    );

    // Verify flush contact along rotated wall's actual world +Z normal.
    engine.scene.update_world_transforms();
    let wall_normal = (engine.scene.objects[&wall]
        .world_matrix
        .transform_vector3(Vec3::Z))
    .normalize();
    let wall_rm = engine
        .scene
        .resolve_object_render_mesh(wall, &engine.budgets)
        .unwrap()
        .unwrap();
    let cab_rm = engine
        .scene
        .resolve_object_render_mesh(cabinet, &engine.budgets)
        .unwrap()
        .unwrap();
    let wall_wm = engine.scene.objects[&wall].world_matrix;
    let cab_wm = engine.scene.objects[&cabinet].world_matrix;
    let wall_front = wall_rm
        .positions
        .iter()
        .map(|&p| wall_wm.transform_point3(p).dot(wall_normal))
        .fold(f32::NEG_INFINITY, f32::max);
    let cab_back = cab_rm
        .positions
        .iter()
        .map(|&p| cab_wm.transform_point3(p).dot(wall_normal))
        .fold(f32::INFINITY, f32::min);
    assert_near(
        cab_back,
        wall_front,
        1e-4,
        "cabinet flush against 45-deg rotated wall",
    );

    // Verify child resting on its own parent assembly (subject is descendant of target) does not self-loop.
    let desk_root = engine
        .scene
        .create_object(
            "desk_root",
            None,
            Transform::IDENTITY,
            None,
            &engine.budgets,
        )
        .unwrap();
    let _desk_top = create_box(
        &mut engine,
        "desk_top",
        [1.4, 0.08, 0.7],
        [0.0, 0.76, 0.0],
        Some(desk_root),
    );
    let _desk_hutch = create_box(
        &mut engine,
        "desk_hutch",
        [1.4, 0.60, 0.16],
        [0.0, 1.10, -0.27],
        Some(desk_root),
    );
    let mug = create_cylinder(
        &mut engine,
        "mug",
        0.05,
        0.10,
        [0.2, 1.4, 0.15],
        Some(desk_root),
    );

    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("mug_on_desk".into()),
            subject: mug,
            target: Some(desk_root),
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
    // Mug is at z=0.15 (over desk_top y=0.80, NOT over desk_hutch at z=-0.27 y=1.40).
    assert_near(
        world_subtree_aabb(&mut engine, mug).min.y,
        0.80,
        1e-4,
        "mug lands on desk_top, not hutch",
    );
}

#[test]
fn tolerances_and_conflict_detection_cover_cycles_overconstrained_locks_and_reject_policy() {
    let mut engine = CommandEngine::new("conflicts", ResourceBudgets::default());

    // 1. Configurable tolerance: object within loose tolerance is NOT moved; tight tolerance snaps it.
    let slab = create_box(&mut engine, "slab", [1.0, 0.2, 1.0], [0.0, 0.1, 0.0], None);
    let block = create_box(
        &mut engine,
        "block",
        [0.4, 0.4, 0.4],
        [0.0, 0.408, 0.0],
        None,
    ); // 8mm gap above slab (0.208 vs 0.200)
    let before_tf = engine.scene.objects[&block].local_transform;

    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("loose_rest".into()),
            subject: block,
            target: Some(slab),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: Some(0.01), // 10mm tolerance -> 8mm gap is acceptable
            resolve: true,
        },
    );
    assert_eq!(
        engine.scene.objects[&block].local_transform, before_tf,
        "block within tolerance must not be moved"
    );

    // Solve with stricter override (0.001m) -> snaps cleanly onto slab.
    let solve = exec_ok(
        &mut engine,
        Command::SolveContactConstraints {
            tolerance: Some(0.001),
            max_iterations: None,
            fail_on_conflict: true,
        },
    );
    assert_eq!(solve["converged"], true);
    assert_near(
        world_subtree_aabb(&mut engine, block).min.y,
        0.20,
        1e-4,
        "snapped with tight tol",
    );

    // 2. Overconstrained conflict: contradictory heights roll back conflicting object, keep valid sibling solved.
    let low_table = create_box(
        &mut engine,
        "low_table",
        [1.0, 0.4, 1.0],
        [3.0, 0.2, 0.0],
        None,
    );
    let high_shelf = create_box(
        &mut engine,
        "high_shelf",
        [1.0, 0.2, 1.0],
        [3.0, 1.6, 0.0],
        None,
    );
    let conflicted = create_box(
        &mut engine,
        "conflicted_box",
        [0.3, 0.3, 0.3],
        [3.0, 1.0, 0.0],
        None,
    );
    let conflicted_start = engine.scene.objects[&conflicted].local_transform;

    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("c_low".into()),
            subject: conflicted,
            target: Some(low_table),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: false,
        },
    );
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("c_high".into()),
            subject: conflicted,
            target: Some(high_shelf),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: false,
        },
    );
    let report = exec_ok(
        &mut engine,
        Command::SolveContactConstraints {
            tolerance: None,
            max_iterations: None,
            fail_on_conflict: false,
        },
    );
    assert_eq!(report["converged"], false);
    let conflicts: Vec<bleshy_scene::ContactConflict> =
        serde_json::from_value(report["conflicts"].clone()).unwrap();
    assert!(
        conflicts
            .iter()
            .any(|c| c.kind == ContactConflictKind::Overconstrained),
        "expected Overconstrained conflict, got {conflicts:?}"
    );
    assert_eq!(
        engine.scene.objects[&conflicted].local_transform, conflicted_start,
        "conflicting object must roll back cleanly instead of drifting"
    );

    // Fail-on-conflict rejects cleanly.
    let rejected = engine.execute(Command::SolveContactConstraints {
        tolerance: None,
        max_iterations: None,
        fail_on_conflict: true,
    });
    assert!(!rejected.ok);

    // Clean up overconstrained test constraints.
    exec_ok(
        &mut engine,
        Command::RemoveContactConstraint {
            constraint_id: "c_low".into(),
        },
    );
    exec_ok(
        &mut engine,
        Command::RemoveContactConstraint {
            constraint_id: "c_high".into(),
        },
    );

    // 3. Dependency cycle detection: A rests_on B and B rests_on A.
    let cyc_a = create_box(
        &mut engine,
        "cyc_a",
        [0.4, 0.4, 0.4],
        [-3.0, 0.5, 0.0],
        None,
    );
    let cyc_b = create_box(
        &mut engine,
        "cyc_b",
        [0.4, 0.4, 0.4],
        [-3.0, 1.5, 0.0],
        None,
    );
    let cyc_a_tf = engine.scene.objects[&cyc_a].local_transform;
    let cyc_b_tf = engine.scene.objects[&cyc_b].local_transform;
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("a_on_b".into()),
            subject: cyc_a,
            target: Some(cyc_b),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: false,
        },
    );
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("b_on_a".into()),
            subject: cyc_b,
            target: Some(cyc_a),
            ground_y: None,
            relation: ContactRelation::RestsOn,
            side: None,
            alignment: FlushAlignment::Against,
            frame: None,
            offset: 0.0,
            tolerance: None,
            resolve: false,
        },
    );
    let cyc_report = exec_ok(
        &mut engine,
        Command::SolveContactConstraints {
            tolerance: None,
            max_iterations: None,
            fail_on_conflict: false,
        },
    );
    assert_eq!(cyc_report["converged"], false);
    let cyc_conflicts: Vec<bleshy_scene::ContactConflict> =
        serde_json::from_value(cyc_report["conflicts"].clone()).unwrap();
    assert!(
        cyc_conflicts
            .iter()
            .any(|c| c.kind == ContactConflictKind::DependencyCycle),
        "expected DependencyCycle, got {cyc_conflicts:?}"
    );
    assert_eq!(engine.scene.objects[&cyc_a].local_transform, cyc_a_tf);
    assert_eq!(engine.scene.objects[&cyc_b].local_transform, cyc_b_tf);
    exec_ok(
        &mut engine,
        Command::RemoveContactConstraint {
            constraint_id: "a_on_b".into(),
        },
    );
    exec_ok(
        &mut engine,
        Command::RemoveContactConstraint {
            constraint_id: "b_on_a".into(),
        },
    );

    // 4. Locked subject conflict + Reject conflict policy atomic rollback.
    let base = create_box(
        &mut engine,
        "locked_base",
        [1.0, 0.2, 1.0],
        [0.0, 0.1, 4.0],
        None,
    );
    let top = create_box(
        &mut engine,
        "locked_top",
        [0.4, 0.4, 0.4],
        [0.0, 0.4, 4.0],
        None,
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
    exec_ok(
        &mut engine,
        Command::EditRegion {
            object_id: top,
            action: "lock".into(),
            face: 0,
            amount: 0.0,
            vertices: vec![],
        },
    );
    exec_ok(
        &mut engine,
        Command::ConfigureContactSolver {
            tolerance: None,
            max_iterations: None,
            auto_resolve: Some(true),
            conflict_policy: Some(ConflictPolicy::Reject),
        },
    );
    let base_before = engine.scene.objects[&base].local_transform;
    let hist_before = engine.history.entries().len();
    let failed_move = engine.execute(Command::TransformObject {
        object_id: base,
        transform: Transform::from_translation(Vec3::new(0.0, 0.8, 4.0)),
    });
    assert!(
        !failed_move.ok,
        "Reject policy must fail when locked subject would break contact"
    );
    assert_eq!(engine.scene.objects[&base].local_transform, base_before);
    assert_eq!(engine.history.entries().len(), hist_before);
}

#[test]
fn repeated_edits_persistence_undo_dsl_and_mcp_stay_drift_free() {
    let mut session = McpSession::new(ResourceBudgets::default());

    // Build via DSL using rests_on and flush_to stages!
    let dsl_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "bleshy_exec",
            "arguments": {
                "dsl": "scene \"mcp_contacts\"\nbox 3.0 0.2 2.0 as floor | move 0 -0.1 0\nbox 3.0 2.4 0.2 as wall | move 0 1.2 -1.0\nbox 1.0 0.7 0.6 as desk | move 0 1.5 0 | rests_on floor | flush_to wall front\nbox 0.3 0.4 0.3 as monitor | move 0 2.5 0 | rests_on desk"
            }
        }
    });
    let dsl_resp = handle_mcp_request(&mut session, &dsl_req).unwrap();
    assert_eq!(dsl_resp["result"]["isError"], json!(false), "{dsl_resp}");

    // Inspect contacts via MCP bleshy_inspect mode="contacts".
    let inspect_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "bleshy_inspect",
            "arguments": { "mode": "contacts" }
        }
    });
    let inspect_resp = handle_mcp_request(&mut session, &inspect_req).unwrap();
    assert_eq!(
        inspect_resp["result"]["isError"],
        json!(false),
        "{inspect_resp}"
    );
    let body: Value = serde_json::from_str(
        inspect_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(body["data"]["converged"], json!(true));
    assert_eq!(body["data"]["statuses"].as_array().unwrap().len(), 3);

    // 20 repeated resize & replace edits on desk and monitor: zero drift!
    let desk_id = session.engine.scene.find_object_by_name("desk").unwrap();
    let monitor_id = session.engine.scene.find_object_by_name("monitor").unwrap();
    let wall_id = session.engine.scene.find_object_by_name("wall").unwrap();

    for i in 0..20 {
        let scale_y = 0.75 + (i % 5) as f32 * 0.22;
        let scale_z = 0.8 + (i % 4) as f32 * 0.25;
        let mut tf = session.engine.scene.objects[&desk_id].local_transform;
        tf.scale = Vec3::new(1.0, scale_y, scale_z);
        exec_ok(
            &mut session.engine,
            Command::TransformObject {
                object_id: desk_id,
                transform: tf,
            },
        );
        if i % 4 == 0 {
            exec_ok(
                &mut session.engine,
                Command::ReplaceComponent {
                    object_id: monitor_id,
                    spec: PrimitiveSpec::Box {
                        width: 0.35 + (i as f32 * 0.01),
                        height: 0.30 + (i % 3) as f32 * 0.08,
                        depth: 0.12,
                    },
                    transform: None,
                    smooth: false,
                    region: None,
                    preserve_contacts: true,
                },
            );
        }
    }

    let desk_bb = world_subtree_aabb(&mut session.engine, desk_id);
    let mon_bb = world_subtree_aabb(&mut session.engine, monitor_id);
    let wall_bb = world_subtree_aabb(&mut session.engine, wall_id);
    assert_near(desk_bb.min.y, 0.0, 1e-4, "desk grounded after 20 edits");
    assert_near(
        desk_bb.min.z,
        wall_bb.max.z,
        1e-4,
        "desk flush to wall after 20 edits",
    );
    assert_near(
        mon_bb.min.y,
        desk_bb.max.y,
        1e-4,
        "monitor on desk after 20 edits",
    );

    // Persistence round-trip (.bscene.json) preserves constraints and continues auto-resolving!
    let temp_scene = std::env::temp_dir().join(format!(
        "bleshy_contacts_roundtrip_{}.bscene.json",
        std::process::id()
    ));
    exec_ok(
        &mut session.engine,
        Command::SaveScene {
            path: temp_scene.clone(),
        },
    );
    let mut loaded_engine = CommandEngine::new("reloaded", ResourceBudgets::default());
    exec_ok(
        &mut loaded_engine,
        Command::LoadScene {
            path: temp_scene.clone(),
        },
    );
    let _ = std::fs::remove_file(&temp_scene);

    assert_eq!(loaded_engine.scene.contact_constraints.len(), 3);
    // Replace desk after reload -> monitor must still follow!
    exec_ok(
        &mut loaded_engine,
        Command::ReplaceComponent {
            object_id: desk_id,
            spec: PrimitiveSpec::Box {
                width: 1.5,
                height: 1.1,
                depth: 0.8,
            },
            transform: Some(Transform::IDENTITY),
            smooth: false,
            region: None,
            preserve_contacts: true,
        },
    );
    let desk_bb_after = world_subtree_aabb(&mut loaded_engine, desk_id);
    let mon_bb_after = world_subtree_aabb(&mut loaded_engine, monitor_id);
    assert_near(desk_bb_after.min.y, 0.0, 1e-4, "reloaded desk grounded");
    assert_near(
        mon_bb_after.min.y,
        desk_bb_after.max.y,
        1e-4,
        "reloaded monitor rests on replaced desk",
    );

    // Undo restores prior geometry and transforms atomically.
    exec_ok(&mut loaded_engine, Command::Undo);
    let desk_bb_undo = world_subtree_aabb(&mut loaded_engine, desk_id);
    let mon_bb_undo = world_subtree_aabb(&mut loaded_engine, monitor_id);
    assert_near(
        desk_bb_undo.max.y,
        desk_bb.max.y,
        1e-4,
        "undo restores desk",
    );
    assert_near(
        mon_bb_undo.min.y,
        mon_bb.min.y,
        1e-4,
        "undo restores monitor",
    );
}

#[test]
fn semantic_compiler_supports_rests_on_and_flush_to_constraints() {
    let mut engine = CommandEngine::new("semantic_contacts", ResourceBudgets::default());
    let spec = SemanticAssetSpec {
        name: "console_unit".into(),
        category: AssetCategory::HardSurfaceProduct,
        style: StyleProfile::IndustrialCad,
        quality: DetailQualityTier::Low,
        seed: 7,
        target_height: None,
        max_triangles: Some(12_000),
        parts: vec![
            SemanticPartSpec::Primitive {
                name: "plinth".into(),
                spec: PrimitiveSpec::Box {
                    width: 1.0,
                    height: 0.2,
                    depth: 0.6,
                },
                transform: Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
                material: "painted_metal".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "body".into(),
                spec: PrimitiveSpec::Box {
                    width: 0.9,
                    height: 0.5,
                    depth: 0.5,
                },
                transform: Transform::from_translation(Vec3::new(0.0, 1.8, 0.0)),
                material: "brushed_steel".into(),
                intentional_open_surface: false,
            },
            SemanticPartSpec::Primitive {
                name: "faceplate".into(),
                spec: PrimitiveSpec::Box {
                    width: 0.8,
                    height: 0.4,
                    depth: 0.04,
                },
                transform: Transform::from_translation(Vec3::new(0.0, 0.45, 0.9)),
                material: "plastic".into(),
                intentional_open_surface: false,
            },
        ],
        constraints: vec![
            SpatialConstraint::GroundContact {
                part: "plinth".into(),
                ground_y: 0.0,
                hard: true,
            },
            SpatialConstraint::RestsOn {
                part: "body".into(),
                support: "plinth".into(),
                offset: 0.0,
                tolerance: Some(1e-4),
                hard: true,
            },
            SpatialConstraint::FlushTo {
                part: "faceplate".into(),
                target: "body".into(),
                side: SurfaceSide::PosZ,
                alignment: FlushAlignment::Against,
                offset: 0.0,
                tolerance: Some(1e-4),
                hard: true,
            },
        ],
    };

    let data = exec_ok(&mut engine, Command::CompileSemanticAsset { spec });
    assert_eq!(data["converged"], json!(true));
    let plinth = engine
        .scene
        .find_object_by_name("console_unit_plinth")
        .unwrap();
    let body = engine
        .scene
        .find_object_by_name("console_unit_body")
        .unwrap();
    let plate = engine
        .scene
        .find_object_by_name("console_unit_faceplate")
        .unwrap();

    let p_bb = world_subtree_aabb(&mut engine, plinth);
    let b_bb = world_subtree_aabb(&mut engine, body);
    let f_bb = world_subtree_aabb(&mut engine, plate);
    assert_near(p_bb.min.y, 0.0, 1e-3, "plinth grounded");
    assert_near(b_bb.min.y, p_bb.max.y, 1e-3, "body rests on plinth");
    assert_near(f_bb.min.z, b_bb.max.z, 1e-3, "faceplate flush against body");
}

#[test]
fn hierarchy_missing_geometry_delete_undo_edit_region_and_generation_profile_edges() {
    let mut engine = CommandEngine::new("edges", ResourceBudgets::default());

    // 1. HierarchyConflict: parent constrained to its own child.
    let parent = create_box(
        &mut engine,
        "parent",
        [1.0, 0.5, 1.0],
        [0.0, 0.25, 0.0],
        None,
    );
    let child = create_box(
        &mut engine,
        "child",
        [0.4, 0.4, 0.4],
        [0.0, 0.7, 0.0],
        Some(parent),
    );
    let data = exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("bad_hier".into()),
            subject: parent,
            target: Some(child),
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
    let rep: bleshy_scene::ContactSolveReport =
        serde_json::from_value(data["resolution"].clone()).unwrap();
    assert!(!rep.converged);
    assert_eq!(
        rep.conflicts[0].kind,
        ContactConflictKind::HierarchyConflict
    );
    exec_ok(
        &mut engine,
        Command::RemoveContactConstraint {
            constraint_id: "bad_hier".into(),
        },
    );

    // 2. MissingGeometry: empty group target produces clean JSON-roundtrippable report (no Inf/NaN).
    let empty_group = engine
        .scene
        .create_object(
            "empty_group",
            None,
            Transform::IDENTITY,
            None,
            &engine.budgets,
        )
        .unwrap();
    let box_a = create_box(&mut engine, "box_a", [0.5, 0.5, 0.5], [2.0, 1.0, 0.0], None);
    let miss = exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("missing_geom".into()),
            subject: box_a,
            target: Some(empty_group),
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
    let miss_rep: bleshy_scene::ContactSolveReport =
        serde_json::from_value(miss["resolution"].clone()).unwrap();
    assert_eq!(
        miss_rep.conflicts[0].kind,
        ContactConflictKind::MissingGeometry
    );
    assert_eq!(miss_rep.statuses[0].residual, None);
    exec_ok(
        &mut engine,
        Command::RemoveContactConstraint {
            constraint_id: "missing_geom".into(),
        },
    );

    // 3. EditRegion vertex move on support automatically lifts resting object.
    let support = create_box(
        &mut engine,
        "edit_support",
        [1.0, 0.4, 1.0],
        [-4.0, 0.2, 0.0],
        None,
    );
    let rider = create_box(
        &mut engine,
        "edit_rider",
        [0.4, 0.3, 0.4],
        [-4.0, 1.5, 0.0],
        None,
    );
    exec_ok(
        &mut engine,
        Command::AddContactConstraint {
            id: Some("rider_on_support".into()),
            subject: rider,
            target: Some(support),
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
    assert_near(
        world_subtree_aabb(&mut engine, rider).min.y,
        0.4,
        1e-4,
        "rider initial",
    );
    // Lift all vertices of support upward by +0.25 via EditRegion move_y.
    let support_mid = engine.scene.objects[&support].mesh.unwrap();
    let vcount = engine.scene.meshes[&support_mid]
        .editable
        .as_ref()
        .unwrap()
        .vertices
        .len();
    let all_verts: Vec<u32> = (0..vcount as u32).collect();
    exec_ok(
        &mut engine,
        Command::EditRegion {
            object_id: support,
            action: "move_y".into(),
            face: 0,
            amount: 0.25,
            vertices: all_verts,
        },
    );
    assert_near(
        world_subtree_aabb(&mut engine, rider).min.y,
        0.65,
        1e-4,
        "rider lifted after EditRegion move_y",
    );

    // 4. DeleteObject prunes referencing constraints, and Undo restores both object and constraint.
    exec_ok(&mut engine, Command::DeleteObject { object_id: support });
    assert!(engine.scene.contact_constraints.is_empty());
    exec_ok(&mut engine, Command::Undo);
    assert_eq!(engine.scene.contact_constraints.len(), 1);
    assert!(engine.scene.objects.contains_key(&support));

    // 5. Generated asset + SetGenerationProfile upgrade preserves contact of an attached prop.
    let mut gen_engine = CommandEngine::new("gen_contacts", ResourceBudgets::default());
    let gen_data = exec_ok(
        &mut gen_engine,
        serde_json::from_value(json!({
            "op": "generate",
            "intent": "industrial desk",
            "quality": "draft",
            "seed": 7
        }))
        .unwrap(),
    );
    let desk_root: ObjectId = serde_json::from_value(gen_data["root_id"].clone()).unwrap();
    let prop = create_box(
        &mut gen_engine,
        "test_probe",
        [0.2, 0.2, 0.2],
        [0.0, 2.5, 0.0],
        None,
    );
    exec_ok(
        &mut gen_engine,
        Command::AddContactConstraint {
            id: Some("probe_on_desk".into()),
            subject: prop,
            target: Some(desk_root),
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
    exec_ok(
        &mut gen_engine,
        serde_json::from_value(json!({
            "op": "set_generation_profile",
            "object_id": desk_root,
            "quality": "standard"
        }))
        .unwrap(),
    );
    let list_after = exec_ok(
        &mut gen_engine,
        Command::ListContactConstraints {
            object_id: Some(prop),
        },
    );
    assert_eq!(list_after["converged"], json!(true));
    assert_eq!(list_after["statuses"][0]["satisfied"], json!(true));
}

#[test]
fn deterministic_solver_handles_200_part_assembly_quickly() {
    let build_and_solve = || -> (Vec<Vec3>, bleshy_scene::ContactSolveReport) {
        let mut engine = CommandEngine::new("stress_200", ResourceBudgets::default());
        let floor = create_box(
            &mut engine,
            "floor",
            [40.0, 0.2, 40.0],
            [0.0, -0.1, 0.0],
            None,
        );
        let wall = create_box(
            &mut engine,
            "wall",
            [40.0, 6.0, 0.2],
            [0.0, 3.0, -4.0],
            None,
        );
        let mut ids = Vec::with_capacity(200);
        // 40 stacks of 5 parts each (200 objects, 240 constraints: rests_on chains + flush_to wall).
        for col in 0..40 {
            let x = (col as f32 - 19.5) * 0.9;
            let mut prev = floor;
            for tier in 0..5 {
                let id = create_box(
                    &mut engine,
                    &format!("part_{col}_{tier}"),
                    [0.5, 0.35, 0.4],
                    [x, 3.5 + tier as f32 * 0.6, -1.0],
                    None,
                );
                ids.push(id);
                engine
                    .scene
                    .add_contact_constraint(bleshy_scene::SurfaceContactConstraint {
                        id: format!("rest_{col}_{tier}"),
                        subject: id,
                        target: bleshy_scene::ContactTarget::Object { object_id: prev },
                        constraint: bleshy_scene::ContactConstraintKind::RestsOn {
                            offset: 0.0,
                            frame: ContactFrame::World,
                        },
                        tolerance: None,
                        enabled: true,
                    })
                    .unwrap();
                if tier == 0 {
                    engine
                        .scene
                        .add_contact_constraint(bleshy_scene::SurfaceContactConstraint {
                            id: format!("flush_{col}"),
                            subject: id,
                            target: bleshy_scene::ContactTarget::Object { object_id: wall },
                            constraint: bleshy_scene::ContactConstraintKind::FlushTo {
                                side: SurfaceSide::PosZ,
                                alignment: FlushAlignment::Against,
                                offset: 0.0,
                                frame: ContactFrame::TargetLocal,
                            },
                            tolerance: None,
                            enabled: true,
                        })
                        .unwrap();
                }
                prev = id;
            }
        }
        let report = engine
            .scene
            .solve_contact_constraints(&engine.budgets, None, None)
            .unwrap();
        let positions: Vec<Vec3> = ids
            .iter()
            .map(|id| engine.scene.objects[id].local_transform.translation)
            .collect();
        (positions, report)
    };

    let (pos_a, rep_a) = build_and_solve();
    let (pos_b, rep_b) = build_and_solve();
    assert!(
        rep_a.converged,
        "expected convergence: {:?}",
        rep_a.conflicts
    );
    assert_eq!(
        rep_a.iterations_used, 1,
        "acyclic chains must converge in 1 pass"
    );
    assert_eq!(rep_a.resolved_objects.len(), 200);
    assert!(rep_a.max_residual <= 1e-4);
    assert_eq!(
        pos_a, pos_b,
        "solver output must be bit-for-bit deterministic"
    );
    assert_eq!(rep_a.iterations_used, rep_b.iterations_used);
}

#[test]
#[ignore = "opt-in performance benchmark; run with --release -- --ignored --nocapture"]
fn bench_contact_solver_scaling() {
    use std::time::Instant;
    let budgets = ResourceBudgets::default();

    for &(stacks, tiers) in &[(2usize, 5usize), (20, 5), (100, 5)] {
        let mut engine = CommandEngine::new("bench", budgets.clone());
        let floor = create_box(
            &mut engine,
            "floor",
            [200.0, 0.2, 200.0],
            [0.0, -0.1, 0.0],
            None,
        );
        let wall = create_box(
            &mut engine,
            "wall",
            [200.0, 6.0, 0.2],
            [0.0, 3.0, -4.0],
            None,
        );
        let mut moving_ids = Vec::with_capacity(stacks * tiers);
        for col in 0..stacks {
            let x = col as f32 * 0.9;
            let mut prev = floor;
            for tier in 0..tiers {
                let id = create_box(
                    &mut engine,
                    &format!("p_{col}_{tier}"),
                    [0.5, 0.35, 0.4],
                    [x, 0.2 + tier as f32 * 0.35, -3.7],
                    None,
                );
                moving_ids.push(id);
                engine
                    .scene
                    .add_contact_constraint(bleshy_scene::SurfaceContactConstraint {
                        id: format!("r_{col}_{tier}"),
                        subject: id,
                        target: bleshy_scene::ContactTarget::Object { object_id: prev },
                        constraint: bleshy_scene::ContactConstraintKind::RestsOn {
                            offset: 0.0,
                            frame: ContactFrame::World,
                        },
                        tolerance: None,
                        enabled: true,
                    })
                    .unwrap();
                if tier == 0 {
                    engine
                        .scene
                        .add_contact_constraint(bleshy_scene::SurfaceContactConstraint {
                            id: format!("f_{col}"),
                            subject: id,
                            target: bleshy_scene::ContactTarget::Object { object_id: wall },
                            constraint: bleshy_scene::ContactConstraintKind::FlushTo {
                                side: SurfaceSide::PosZ,
                                alignment: FlushAlignment::Against,
                                offset: 0.0,
                                frame: ContactFrame::TargetLocal,
                            },
                            tolerance: None,
                            enabled: true,
                        })
                        .unwrap();
                }
                prev = id;
            }
        }
        let n_constraints = engine.scene.contact_constraints.len();
        // Warm up once
        let _ = engine
            .scene
            .solve_contact_constraints(&budgets, None, None)
            .unwrap();

        let trials = 25usize;
        let mut samples_us = Vec::with_capacity(trials);
        for t in 0..trials {
            // Perturb base tier of every stack (simulating resize/transform edit)
            for col in 0..stacks {
                let id = moving_ids[col * tiers];
                let obj = engine.scene.objects.get_mut(&id).unwrap();
                obj.local_transform.scale.y = 0.8 + (t % 5) as f32 * 0.15;
                engine.scene.mark_subtree_dirty(id);
            }
            let t0 = Instant::now();
            let rep = engine
                .scene
                .solve_contact_constraints(&budgets, None, None)
                .unwrap();
            let elapsed_us = t0.elapsed().as_secs_f64() * 1e6;
            assert!(rep.converged);
            samples_us.push(elapsed_us);
        }
        samples_us.sort_by(|a, b| a.total_cmp(b));
        let mean_us = samples_us.iter().sum::<f64>() / samples_us.len() as f64;
        let p50_us = samples_us[samples_us.len() / 2];
        let p95_us = samples_us[(samples_us.len() * 95) / 100];
        println!(
            "BENCH objects={} constraints={} mean={:.1}us p50={:.1}us p95={:.1}us",
            moving_ids.len(),
            n_constraints,
            mean_us,
            p50_us,
            p95_us
        );
    }
}
