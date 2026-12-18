//! Fixed evaluation fixtures. Component IDs refer to the original twenty builders.
use super::*;
use bleshy_math::Quat;
use bleshy_testkit::stress_assets::add_obj;
use std::sync::Arc;

pub(super) type Task = (usize, String, String, usize, usize, f32, f32);
type Builder = fn(&ResourceBudgets) -> (Scene, StressAssetDescriptor);

fn position(
    scene: &mut Scene,
    yaw: f32,
    height: f32,
    base: Vec3,
    budgets: &ResourceBudgets,
) -> BleshyResult<Aabb> {
    let floors: Vec<_> = scene
        .objects
        .values()
        .filter(|o| o.name.contains("studio_floor") || o.name.contains("courtyard_ground"))
        .map(|o| o.id)
        .collect();
    for id in floors {
        scene.delete_object(id)?;
    }
    let bb = hero_subject_bounds(scene, budgets);
    let scale = Vec3::splat(height / bb.size().y);
    let rotation = Quat::from_rotation_y(yaw.to_radians());
    let pivot = bb.center().with_y(bb.min.y);
    let roots: Vec<_> = scene
        .objects
        .values()
        .filter(|o| o.parent.is_none())
        .map(|o| o.id)
        .collect();
    let root = scene.create_object(
        "assembly",
        None,
        Transform {
            translation: base - rotation * (scale * pivot),
            scale,
            rotation,
        },
        None,
        budgets,
    )?;
    for id in roots {
        scene.set_parent(id, Some(root), budgets)?;
    }
    Ok(hero_subject_bounds(scene, budgets))
}

fn table(scene: &mut Scene, width: f32, depth: f32, b: &ResourceBudgets) -> BleshyResult<()> {
    let wood = scene
        .materials
        .insert_definition(build_preset_material(MaterialPresetKind::Wood));
    let mut beam = |name: &str, size: Vec3, p: Vec3| -> BleshyResult<()> {
        let mesh = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: size.x,
                height: size.y,
                depth: size.z,
                radius: 0.012,
                segments: 3,
            },
            &PrimitiveOptions::default(),
            b,
        )?;
        add_obj(
            scene,
            name,
            mesh,
            Transform {
                translation: p,
                ..Transform::default()
            },
            wood,
            b,
        );
        Ok(())
    };
    beam("top", Vec3::new(width, 0.08, depth), Vec3::Y * 0.76)?;
    let x = width * 0.5 - 0.12;
    let z = depth * 0.5 - 0.12;
    for s in [-1., 1.] {
        for t in [-1., 1.] {
            beam(
                "post",
                Vec3::new(0.08, 0.72, 0.08),
                Vec3::new(s * x, 0.36, t * z),
            )?;
        }
        beam(
            "apron",
            Vec3::new(2. * x - 0.08, 0.12, 0.05),
            Vec3::new(0., 0.65, s * z),
        )?;
        beam(
            "rail",
            Vec3::new(0.05, 0.12, 2. * z - 0.08),
            Vec3::new(s * x, 0.65, 0.),
        )?;
    }
    Ok(())
}

pub(super) fn build(
    task: &Task,
    builders: &[Builder],
    b: &ResourceBudgets,
) -> BleshyResult<(Scene, StressAssetDescriptor)> {
    let (id, category, title, a, c, ratio, yaw) = task;
    let (mut scene, mut desc) = builders[a - 1](b);
    let base = if *c == 0 { Vec3::Y * 0.8 } else { Vec3::ZERO };
    let left = position(&mut scene, *yaw, 1., base, b)?;
    if *c == 0 {
        table(
            &mut scene,
            (left.size().x + 0.4) * ratio,
            left.size().z + 0.4,
            b,
        )?;
    } else {
        let (mut other, _) = builders[c - 1](b);
        let bounds = hero_subject_bounds(&mut other, b);
        let rotated = bounds.transformed(bleshy_math::Mat4::from_rotation_y(-yaw.to_radians()));
        let x = left.max.x + 0.08 + 0.5 * rotated.size().x * ratio / bounds.size().y;
        position(&mut other, -yaw, *ratio, Vec3::X * x, b)?;
        // These native fixtures are static, with independently allocated IDs.
        assert!(other.skins.is_empty() && other.animations.is_empty());
        scene.objects.append(&mut other.objects);
        scene.meshes.append(&mut other.meshes);
        scene
            .materials
            .definitions
            .append(&mut other.materials.definitions);
        scene
            .materials
            .instances
            .append(&mut other.materials.instances);
        scene.textures.append(&mut other.textures);
    }
    scene.validate_hierarchy(b)?;
    scene.apply_lighting_preset(LightingPreset::StudioProduct);
    scene.name = title.clone();
    let bb = hero_subject_bounds(&mut scene, b);
    let direction = Vec3::new(0.24, 0.28, 1.).normalize();
    desc.id = format!("{id}_{category}");
    desc.title = title.clone();
    desc.hero_target = bb.center();
    desc.hero_eye = bb.center() + direction * (bb.size().length() * 1.48);
    desc.hero_fov_deg = 34.;
    desc.closeup_target = left.center();
    desc.closeup_eye = left.center() + direction * 1.35;
    desc.closeup_fov_deg = 30.;
    desc.secondary_views.clear();
    desc.generation_commands = vec![serde_json::to_string(task)?];
    desc.workarounds_and_notes =
        vec!["Static procedural assembly, normalized by subject height".into()];
    desc.target_tri_min = 0;
    desc.target_tri_max = b.max_triangles;
    Ok((scene, desc))
}

pub(super) fn clay(
    renderer: &mut HeadlessRenderer,
    source: &Scene,
    b: &ResourceBudgets,
    dir: &Path,
) -> BleshyResult<()> {
    let mut scene = source.clone();
    scene.apply_lighting_preset(LightingPreset::NeutralInspection);
    let mut mat = build_preset_material(MaterialPresetKind::Plastic);
    mat.base_color = LinearColor::rgb(0.58, 0.56, 0.53);
    mat.roughness = 0.85;
    mat.double_sided = true;
    for (id, m) in &mut scene.materials.definitions {
        *m = mat.clone();
        m.id = *id;
    }
    for asset in scene.meshes.values_mut() {
        Arc::make_mut(&mut asset.render).colors.fill([1.; 4]);
    }
    renderer.clear_caches();
    let mut cfg = RenderConfig::from_preset(QualityPreset::Standard);
    cfg.width = 960;
    cfg.height = 540;
    renderer.render_to_png(&mut scene, &cfg, b, &dir.join("clay.png"))?;
    renderer.clear_caches();
    Ok(())
}
