use bleshy_core::{ObjectId, ResourceBudgets};
use bleshy_geometry::primitives::{PrimitiveSpec, generate_primitive};
use bleshy_io::godot::{Collision, export_godot_prop};
use bleshy_math::{Aabb, Mat4, Transform, Vec3};
use bleshy_scene::{MeshAsset, Scene};

fn assembly() -> (Scene, ObjectId, ObjectId) {
    let mut scene = Scene::new("fixture");
    let budgets = ResourceBudgets::default();
    let cube = generate_primitive(
        &PrimitiveSpec::Cube { size: 1. },
        &Default::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("cube", cube));
    let transform = Transform::from_euler_deg(
        Vec3::new(7., 4., 1.),
        Vec3::new(0., 90., 0.),
        Vec3::splat(2.),
    );
    let parent = scene
        .create_object("base", Some(mid), transform, None, &budgets)
        .unwrap();
    let child = scene
        .create_object(
            "brace-colonly",
            Some(mid),
            Transform::from_translation(Vec3::Y),
            Some(parent),
            &budgets,
        )
        .unwrap();
    scene.objects.get_mut(&child).unwrap().instances = vec![
        Transform::from_translation(-2. * Vec3::X),
        Transform::from_translation(2. * Vec3::X),
    ];
    (scene, parent, child)
}

#[test]
fn selected_instances_share_the_ground_pivot_with_collision_geometry() {
    let (scene, _, child) = assembly();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("braces.glb");
    let report = export_godot_prop(
        &scene,
        &path,
        Some(child),
        Collision::PartBoxes,
        &Default::default(),
    )
    .unwrap();
    assert_eq!(report.visual_nodes, 2);
    assert_eq!(report.collision_triangles, 24);
    assert!(Vec3::from(report.pivot).abs_diff_eq(Vec3::new(7., 5., 1.), 1e-5));
    assert!(Vec3::from(report.size).abs_diff_eq(Vec3::new(2., 2., 10.), 1e-5));
    let glb = gltf::Gltf::open(path).unwrap();
    let mut visuals = Aabb::EMPTY;
    let mut proxy = Aabb::EMPTY;
    for node in glb.nodes() {
        let world = Mat4::from_cols_array_2d(&node.transform().matrix());
        let bounds = if node.name() == Some("Collision-colonly") {
            &mut proxy
        } else {
            assert!(!node.name().unwrap().contains("-colonly"));
            &mut visuals
        };
        for primitive in node.mesh().unwrap().primitives() {
            let reader = primitive.reader(|_| glb.blob.as_deref());
            for point in reader.read_positions().unwrap() {
                bounds.expand_point(world.transform_point3(Vec3::from(point)));
            }
        }
    }
    for bounds in [visuals, proxy] {
        assert!(bounds.min.abs_diff_eq(Vec3::new(-1., 0., -5.), 1e-5));
        assert!(bounds.max.abs_diff_eq(Vec3::new(1., 2., 5.), 1e-5));
    }
}

#[test]
fn invalid_or_over_budget_props_never_publish() {
    let (mut scene, parent, child) = assembly();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prop.glb");
    let mode = Collision::PartBoxes;
    let tight = ResourceBudgets {
        max_triangles: 47,
        ..Default::default()
    };
    // Two instanced cubes plus two collision boxes require 48 triangles.
    assert!(export_godot_prop(&scene, &path, Some(child), mode, &tight).is_err());
    let budgets = ResourceBudgets::default();
    let obj = dir.path().join("prop.obj");
    assert!(export_godot_prop(&scene, &obj, None, mode, &budgets).is_err());
    assert!(!obj.exists());
    scene.objects.get_mut(&parent).unwrap().visible = false;
    assert!(export_godot_prop(&scene, &path, Some(child), mode, &budgets).is_err());
    scene.objects.get_mut(&parent).unwrap().visible = true;
    scene.objects.get_mut(&child).unwrap().instances = vec![Transform::IDENTITY; 257];
    assert!(export_godot_prop(&scene, &path, Some(child), mode, &budgets).is_err());
    assert!(!path.exists());
}
