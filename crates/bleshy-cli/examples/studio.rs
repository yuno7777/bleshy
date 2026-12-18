//! Offline CPU lighting study for portrait.bscene.json in hm08 coordinates.
//! Uses the same triangle BVH as the engine. No image input or external renderer.
use bleshy_math::{Ray, Vec3};
use bleshy_spatial::MeshBvh;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
struct Settings {
    folder: PathBuf,
    #[arg(long, default_value_t = 512)]
    size: usize,
    #[arg(long, default_value_t = 12)]
    samples: usize,
    #[arg(long, default_value_t = 0.12)]
    yaw: f32,
    #[arg(long)]
    clay: bool,
}
struct Studio {
    tree: MeshBvh,
    indices: Vec<u32>,
    normals: Vec<Vec3>,
    colors: Vec<Vec3>,
    groups: Vec<u8>,
}
fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as f32 / u32::MAX as f32
}
impl Studio {
    fn trace(&self, ray: Ray, seed: &mut u32, clay: bool) -> Vec3 {
        let Some(hit) = self.tree.ray_intersect(&ray, 0.01, 30., false) else {
            return Vec3::splat(if clay { 0.012 } else { 0.061 });
        };
        let i = 3 * hit.tri_index;
        let interp = |data: &[Vec3]| {
            (0..3)
                .map(|k| data[self.indices[i + k] as usize] * hit.barycentric[k])
                .sum::<Vec3>()
        };
        let mut n = interp(&self.normals).normalize_or_zero();
        let v = -ray.direction;
        if n.dot(v) < 0. {
            n = -n;
        }
        let p = hit.point;
        let group = self.groups[hit.tri_index];
        let mut albedo = interp(&self.colors);
        let mut gloss = 0.055;
        let mut coat = 0.;
        let mut power = 43.;
        if clay {
            albedo = Vec3::splat(0.46);
        } else if group == 1 {
            // Fine streaks follow the azimuth of a straight fringe.
            let a = p.x.atan2(p.z - 0.54);
            let phase = 680. * a + 3. * (p.y * 3. + 8. * a).sin() + 0.8 * (a * 74.).sin();
            let streak = 0.92
                + 0.34 * phase.cos()
                + 0.21 * (phase * 0.471).sin()
                + 0.21 * (phase * 1.81).cos();
            albedo *= streak * (1.0 + (7.9 - p.y).clamp(0., 2.));
            gloss = 0.30 * streak;
            power = 21.;
        } else if group == 2 {
            gloss = 0.38;
            power = 168.;
        } else if group == 3 {
            let grain =
                (p.x * 781. + (p.y * 549.).sin() * 3.).sin() * (p.y * 811. + p.z * 621.).cos();
            // Masks in local bust space keep the pore field continuous across UV seams.
            let patch = |x: f32, y: f32, w: f32, h: f32| {
                (-((p.x.abs() - x) / w).powi(2) - ((p.y - y) / h).powi(2)).exp()
                    * ((p.z - 0.91) * 3.).clamp(0., 1.)
            };
            let nose = patch(0.083, 6.94, 0.125, 0.128);
            let socket = patch(0.31, 7.29, 0.177, 0.125);
            let arc = 0.078 * (1. - ((p.x.abs() - 0.317) / 0.157).powi(2)).max(0.).sqrt();
            let lid = patch(0.315, 7.284 + arc, 0.148, 0.029);
            let fold = patch(0.315, 7.316 + arc, 0.14, 0.009);
            let bow = 6.721 + 0.019 * (-((p.x.abs() - 0.068) / 0.049).powi(2)).exp()
                - 0.046 * (p.x / 0.22).powi(2);
            let roll = patch(0., bow, 0.19, 0.012);
            let mouth = patch(0., 6.626, 0.202, 0.079);
            let lines = (p.x * 388. + 2.4 * (p.x * 97. + p.y * 29.).sin()).sin();
            let variation = (p.x * 52. + p.z * 83.).sin() * (p.y * 72. + p.x * 27.).sin();
            albedo *= Vec3::new(
                1. + 0.06 * nose,
                1. - 0.205 * nose - 0.11 * socket,
                1. - 0.12 * nose + 0.05 * socket,
            );
            albedo *= 1. + 0.12 * roll - 0.32 * fold
                + 0.084 * grain
                + 0.044 * variation
                + 0.086 * lines * mouth;
            let oil =
                (0.76 * nose + 0.82 * lid + mouth + 0.25 * patch(0., 7.55, 0.32, 0.21)).min(1.);
            gloss = 0.114 + 0.18 * oil + grain * 0.036;
            power = 34. + oil * 60.;
            coat = 0.34 * oil;
            let micro = Vec3::new(grain + lines * mouth, variation * grain, 0.);
            n = (n + micro * 0.047).normalize();
        }
        let mut jitter = || Vec3::new(random(seed), random(seed), random(seed)) * 2. - Vec3::ONE;
        let origin = p + n * 0.0015;
        let visibility = |dir: Vec3, distance| {
            if self
                .tree
                .ray_occluded(&Ray::new(origin, dir), 0.001, distance)
            {
                0.
            } else {
                1.
            }
        };
        let sky = (n + jitter().normalize_or_zero()).normalize_or_zero();
        let ao = visibility(sky, 0.58);
        let mut color = albedo * (0.049 + 0.22 * ao);
        for (dir, tint, radius) in [
            (
                Vec3::new(-0.91, 0.44, 0.9),
                Vec3::new(1.76, 1.57, 1.37),
                0.32,
            ),
            (
                Vec3::new(0.92, 0.31, -0.15),
                Vec3::new(0.85, 0.93, 1.12),
                0.25,
            ),
        ] {
            let l = (dir + radius * jitter()).normalize();
            let facing = n.dot(l);
            if facing < -0.16 {
                continue;
            }
            let vis = visibility(l, 6.);
            let half = (v + l).normalize_or_zero();
            let spec = if group == 1 && !clay {
                let tangent = Vec3::Y - n * n.y;
                (1. - tangent.normalize_or_zero().dot(half).powi(2))
                    .max(0.)
                    .powf(power)
                    * 0.46
            } else {
                n.dot(half).max(0.).powf(power)
            };
            let diffuse = (facing + 0.16).max(0.) / 1.16;
            color += tint
                * (albedo * diffuse * (vis * 0.94 + 0.06)
                    + Vec3::splat(
                        (gloss * spec + coat * n.dot(half).max(0.).powi(212))
                            * vis
                            * facing.max(0.),
                    ));
        }
        color
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let opt = Settings::parse();
    let size = opt.size;
    if !(64..=2048).contains(&size) || !(1..=256).contains(&opt.samples) || !opt.yaw.is_finite() {
        return Err("invalid size, samples or yaw".into());
    }
    let scene = bleshy_io::load_native_scene(
        &opt.folder.join("portrait.bscene.json"),
        &Default::default(),
    )?;
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut colors = Vec::new();
    let mut normals = Vec::new();
    let mut groups = Vec::new();
    for obj in scene.objects.values() {
        let Some(id) = obj.mesh else { continue };
        let mesh = &scene.meshes.get(&id).ok_or("missing mesh")?.render;
        let group = match obj.name.as_str() {
            "swept_bob" => 1,
            "sclera" | "iris" => 2,
            "hm08_face" => 3,
            s if s.starts_with("wisp") => 1,
            _ => 0,
        };
        if opt.clay && group == 1 {
            continue;
        }
        let base = scene
            .materials
            .resolve(
                *obj.material_overrides
                    .get(&0)
                    .ok_or("expected portrait material")?,
            )?
            .base_color;
        let offset = positions.len() as u32;
        for (i, p) in mesh.positions.iter().enumerate() {
            positions.push(obj.local_transform.to_matrix().transform_point3(*p));
            normals.push(*mesh.normals.get(i).ok_or("missing normals")?);
            let c = mesh.colors.get(i).copied().unwrap_or([1.; 4]);
            colors.push(Vec3::new(base.r * c[0], base.g * c[1], base.b * c[2]));
        }
        indices.extend(mesh.indices.iter().map(|i| i + offset));
        groups.extend(std::iter::repeat_n(group, mesh.indices.len() / 3));
    }
    let studio = &Studio {
        tree: MeshBvh::build(&positions, &indices),
        indices,
        colors,
        normals,
        groups,
    };
    let mut pixels = vec![0u8; size * size * 3];
    let forward = Vec3::new(-opt.yaw.sin(), 0., -opt.yaw.cos());
    let right = forward.cross(Vec3::Y);
    let camera = Vec3::new(0., 7.19, 0.83) - forward * 8.5;
    std::thread::scope(|scope| {
        let rows = size.div_ceil(12);
        for (chunk, part) in pixels.chunks_mut(rows * size * 3).enumerate() {
            let samples = opt.samples;
            let clay = opt.clay;
            scope.spawn(move || {
                for (i, rgb) in part.chunks_exact_mut(3).enumerate() {
                    let mut seed = (1 + i + chunk * rows * size) as u32;
                    let mut sum = Vec3::ZERO;
                    for _ in 0..samples {
                        let x = (i % size) as f32 + random(&mut seed);
                        let y = (chunk * rows + i / size) as f32 + random(&mut seed);
                        let d = forward * 8.5
                            + 3.51
                                * ((x / size as f32 - 0.5) * right
                                    + (0.5 - y / size as f32) * Vec3::Y);
                        sum += studio.trace(Ray::new(camera, d), &mut seed, clay);
                    }
                    for k in 0..3 {
                        let v = sum[k] / samples as f32;
                        rgb[k] = ((v / (1. + 0.44 * v)).powf(1. / 2.2) * 255.) as u8;
                    }
                }
            });
        }
    });
    image::save_buffer(
        opt.folder
            .join(if opt.clay { "sculpt.png" } else { "studio.png" }),
        &pixels,
        size as u32,
        size as u32,
        image::ColorType::Rgb8,
    )?;
    Ok(())
}
