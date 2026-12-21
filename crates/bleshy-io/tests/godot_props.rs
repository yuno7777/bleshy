use bleshy_core::{ObjectId, ResourceBudgets};
use bleshy_geometry::primitives::{PrimitiveSpec, generate_primitive};
use bleshy_io::godot::{Collision, export_godot_lods, export_godot_prop};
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

#[test]
fn lod_bundle_keeps_instances_aligned_and_collision_independent() {
    let (mut scene, _, child) = assembly();
    let budgets = ResourceBudgets::default();
    let sphere = generate_primitive(
        &PrimitiveSpec::Sphere {
            radius: 0.5,
            segments: 32,
            rings: 16,
        },
        &Default::default(),
        &budgets,
    )
    .unwrap();
    let mid = scene.add_mesh(MeshAsset::from_editable("sphere", sphere));
    let node = scene.objects.get_mut(&child).unwrap();
    node.mesh = Some(mid);
    node.name = "untrusted\"]\nscript = ExtResource(\"1\")".into();
    let before = serde_json::to_value(&scene).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bundle");
    let report = export_godot_lods(
        &scene,
        &path,
        Some(child),
        Collision::PartBoxes,
        Some([5., 15.]),
        &budgets,
    )
    .unwrap();
    assert_eq!(report.levels.len(), 3);
    assert_eq!(report.levels[1].begin, 5.);
    assert_eq!(report.levels[2].begin, 15.);
    assert_eq!(report.levels[2].end, 0.);
    assert_eq!(report.prop.visual_nodes, 2);
    assert!(Vec3::from(report.prop.pivot).abs_diff_eq(Vec3::new(7., 5., 1.), 1e-4));
    let mut previous = usize::MAX;
    let mut transforms = None;
    for level in &report.levels {
        let glb = gltf::Gltf::open(path.join(&level.file)).unwrap();
        let poses: Vec<_> = glb.nodes().map(|node| node.transform().matrix()).collect();
        assert_eq!(poses.len(), 2);
        assert_eq!(transforms.get_or_insert(poses.clone()), &poses);
        assert_eq!(glb.meshes().count(), 1);
        let triangles = glb
            .nodes()
            .map(|node| {
                node.mesh()
                    .unwrap()
                    .primitives()
                    .map(|p| p.indices().unwrap().count() / 3)
                    .sum::<usize>()
            })
            .sum::<usize>();
        assert!(triangles > 0 && triangles < previous);
        assert_eq!(level.triangles, triangles);
        previous = triangles;
    }
    let wrapper = std::fs::read_to_string(path.join("prop.tscn")).unwrap();
    assert_eq!(wrapper.matches("type=\"StaticBody3D\"").count(), 1);
    assert_eq!(wrapper.matches("type=\"CollisionShape3D\"").count(), 2);
    assert_eq!(wrapper.matches("custom_aabb =").count(), 6);
    assert!(!wrapper.contains("script"));
    assert!(!wrapper.contains("res://"));
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(
        manifest,
        serde_json::from_slice::<serde_json::Value>(&serde_json::to_vec(&report).unwrap()).unwrap()
    );
    let second = dir.path().join("repeat");
    export_godot_lods(
        &scene,
        &second,
        Some(child),
        Collision::PartBoxes,
        Some([5., 15.]),
        &budgets,
    )
    .unwrap();
    for level in report.levels {
        assert!(
            std::fs::read(path.join(&level.file)).unwrap()
                == std::fs::read(second.join(&level.file)).unwrap(),
            "non-repeatable {}",
            level.file
        );
    }
    assert_eq!(serde_json::to_value(&scene).unwrap(), before);
}

#[test]
fn lod_bundle_rejects_invalid_requests_and_never_replaces_a_directory() {
    let (scene, _, child) = assembly();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prop");
    let export = |distances, budgets: &ResourceBudgets| {
        export_godot_lods(
            &scene,
            &path,
            Some(child),
            Collision::Box,
            distances,
            budgets,
        )
    };
    for invalid in [
        [0., 2.],
        [3., 2.],
        [2., 2.],
        [f32::NAN, 5.],
        [1., f32::INFINITY],
    ] {
        assert!(export(Some(invalid), &Default::default()).is_err());
    }
    assert!(
        export(
            None,
            &ResourceBudgets {
                max_triangles: 20,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(!path.exists());
    let report = export(None, &Default::default()).unwrap();
    assert_eq!(
        report.levels.len(),
        1,
        "tiny boxes should not be damaged or duplicated"
    );
    assert_eq!(report.levels[0].end, 0.);
    let file = path.join("prop.tscn");
    std::fs::write(&file, "edited").unwrap();
    assert!(export(None, &Default::default()).is_err());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "edited");
}
