//! BVH-accelerated texture baking (material maps, high-to-low tangent-space normal maps,
//! hemisphere ambient occlusion, height maps, material masks) with UV edge dilation padding,
//! cancellation, progress accounting, and vertex displacement.

use crate::texture::{Texture, height_to_normal_texture};
use bleshy_core::{BleshyResult, CancellationToken, ResourceBudgets, TextureRole};
use bleshy_material::{EvaluatedSurface, MaterialDefinition, SurfaceEvalContext};
use bleshy_math::{Ray, Vec2, Vec3, Vec4, normalize_safe, orthonormal_basis};
use bleshy_mesh::RenderMesh;
use bleshy_spatial::MeshBvh;
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Configuration for texture baking operations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BakeOptions {
    pub width: u32,
    pub height: u32,
    pub padding_px: u32,
    pub max_ray_distance: f32,
    pub cage_offset: f32,
    pub ao_samples: u32,
    pub ao_radius: f32,
    pub seed: u64,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            width: 512,
            height: 512,
            padding_px: 4,
            max_ray_distance: 0.25,
            cage_offset: 0.05,
            ao_samples: 24,
            ao_radius: 0.6,
            seed: 1337,
        }
    }
}

/// Structured report emitted by every bake job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BakeReport {
    pub width: u32,
    pub height: u32,
    pub covered_texels: usize,
    pub missed_rays: usize,
    pub coverage_ratio: f32,
    pub padding_px: u32,
}

/// Complete PBR texture set baked from a procedural/layered `MaterialDefinition`.
#[derive(Debug, Clone)]
pub struct BakedMaterialSet {
    pub base_color: Texture,
    pub metallic_roughness: Texture,
    pub normal: Texture,
    pub report: BakeReport,
}

/// Rasterized UV texel carrying interpolated low-poly surface frame.
#[derive(Clone, Copy)]
struct TexelSample {
    pos: Vec3,
    normal: Vec3,
    tangent: Vec4,
    uv: Vec2,
    curvature: f32,
    material_slot: u32,
    covered: bool,
}

impl Default for TexelSample {
    fn default() -> Self {
        Self {
            pos: Vec3::ZERO,
            normal: Vec3::Y,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
            uv: Vec2::ZERO,
            curvature: 0.0,
            material_slot: 0,
            covered: false,
        }
    }
}

/// Rasterize low-poly mesh UV triangles onto a `(width x height)` texel buffer.
fn rasterize_uv_surface(mesh: &RenderMesh, width: u32, height: u32) -> (Vec<TexelSample>, usize) {
    let w = width as usize;
    let h = height as usize;
    let mut grid = vec![TexelSample::default(); w * h];
    let vcount = mesh.positions.len();
    if vcount == 0 || mesh.indices.len() < 3 || mesh.uvs.len() != vcount {
        return (grid, 0);
    }

    // Estimate per-vertex discrete mean curvature from normal-vs-centroid deviation.
    let curvatures = estimate_vertex_curvatures(mesh);

    let submeshes = if mesh.submeshes.is_empty() {
        vec![bleshy_mesh::Submesh {
            index_offset: 0,
            index_count: mesh.indices.len() as u32,
            material_slot: 0,
            region: "default".into(),
        }]
    } else {
        mesh.submeshes.clone()
    };

    let mut covered = 0usize;
    for sub in &submeshes {
        let start = sub.index_offset as usize;
        let end = (start + sub.index_count as usize).min(mesh.indices.len());
        for tri in mesh.indices[start..end].chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let uv0 = mesh.uvs[i0];
            let uv1 = mesh.uvs[i1];
            let uv2 = mesh.uvs[i2];
            let p0 = Vec2::new(uv0.x * w as f32, uv0.y * h as f32);
            let p1 = Vec2::new(uv1.x * w as f32, uv1.y * h as f32);
            let p2 = Vec2::new(uv2.x * w as f32, uv2.y * h as f32);

            let min_x = (p0.x.min(p1.x).min(p2.x).floor() as i32).clamp(0, w as i32 - 1);
            let max_x = (p0.x.max(p1.x).max(p2.x).ceil() as i32).clamp(0, w as i32 - 1);
            let min_y = (p0.y.min(p1.y).min(p2.y).floor() as i32).clamp(0, h as i32 - 1);
            let max_y = (p0.y.max(p1.y).max(p2.y).ceil() as i32).clamp(0, h as i32 - 1);

            let area = edge_fn(p0, p1, p2);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;

            for py in min_y..=max_y {
                for px in min_x..=max_x {
                    let pt = Vec2::new(px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = edge_fn(p1, p2, pt) * inv_area;
                    let w1 = edge_fn(p2, p0, pt) * inv_area;
                    let w2 = edge_fn(p0, p1, pt) * inv_area;
                    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                        let idx = py as usize * w + px as usize;
                        if !grid[idx].covered {
                            covered += 1;
                        }
                        let pos = mesh.positions[i0] * w0
                            + mesh.positions[i1] * w1
                            + mesh.positions[i2] * w2;
                        let n0 = mesh.normals.get(i0).copied().unwrap_or(Vec3::Y);
                        let n1 = mesh.normals.get(i1).copied().unwrap_or(Vec3::Y);
                        let n2 = mesh.normals.get(i2).copied().unwrap_or(Vec3::Y);
                        let t0 = mesh
                            .tangents
                            .get(i0)
                            .copied()
                            .unwrap_or(Vec4::new(1.0, 0.0, 0.0, 1.0));
                        let t1 = mesh
                            .tangents
                            .get(i1)
                            .copied()
                            .unwrap_or(Vec4::new(1.0, 0.0, 0.0, 1.0));
                        let t2 = mesh
                            .tangents
                            .get(i2)
                            .copied()
                            .unwrap_or(Vec4::new(1.0, 0.0, 0.0, 1.0));
                        let tan_xyz = normalize_safe(
                            Vec3::new(t0.x, t0.y, t0.z) * w0
                                + Vec3::new(t1.x, t1.y, t1.z) * w1
                                + Vec3::new(t2.x, t2.y, t2.z) * w2,
                            Vec3::X,
                        );
                        grid[idx] = TexelSample {
                            pos,
                            normal: normalize_safe(n0 * w0 + n1 * w1 + n2 * w2, Vec3::Y),
                            tangent: Vec4::new(tan_xyz.x, tan_xyz.y, tan_xyz.z, t0.w.signum()),
                            uv: uv0 * w0 + uv1 * w1 + uv2 * w2,
                            curvature: curvatures[i0] * w0
                                + curvatures[i1] * w1
                                + curvatures[i2] * w2,
                            material_slot: sub.material_slot,
                            covered: true,
                        };
                    }
                }
            }
        }
    }
    (grid, covered)
}

#[inline]
fn edge_fn(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (c.x - a.x) * (b.y - a.y) - (c.y - a.y) * (b.x - a.x)
}

fn estimate_vertex_curvatures(mesh: &RenderMesh) -> Vec<f32> {
    let n = mesh.positions.len();
    let mut sum_pos = vec![Vec3::ZERO; n];
    let mut counts = vec![0u32; n];
    for tri in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < n && b < n && c < n {
            sum_pos[a] += mesh.positions[b] + mesh.positions[c];
            counts[a] += 2;
            sum_pos[b] += mesh.positions[a] + mesh.positions[c];
            counts[b] += 2;
            sum_pos[c] += mesh.positions[a] + mesh.positions[b];
            counts[c] += 2;
        }
    }
    (0..n)
        .map(|i| {
            if counts[i] == 0 {
                return 0.0;
            }
            let lap = mesh.positions[i] - sum_pos[i] / counts[i] as f32;
            let norm = mesh.normals.get(i).copied().unwrap_or(Vec3::Y);
            (lap.dot(norm) * 8.0).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Bake layered + graph procedural `MaterialDefinition` across a mesh's UV atlas into PBR maps.
pub fn bake_material_maps(
    mesh: &RenderMesh,
    material: &MaterialDefinition,
    options: &BakeOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<BakedMaterialSet> {
    budgets.check_texture_dimensions(options.width, options.height, 4)?;
    cancel.check()?;
    let graph_order = match &material.graph {
        Some(g) => Some(g.validate(budgets)?),
        None => None,
    };
    let (grid, covered) = rasterize_uv_surface(mesh, options.width, options.height);
    let total = (options.width * options.height) as usize;

    let mut albedo = vec![0u8; total * 4];
    let mut mr = vec![0u8; total * 4];
    let mut height_buf = vec![128u8; total * 4];
    let mut mask = vec![false; total];

    let rows: Vec<(Vec<u8>, Vec<u8>, Vec<u8>, Vec<bool>)> = (0..options.height as usize)
        .into_par_iter()
        .map(|y| {
            let w = options.width as usize;
            let mut ra = vec![0u8; w * 4];
            let mut rmr = vec![0u8; w * 4];
            let mut rh = vec![128u8; w * 4];
            let mut rm = vec![false; w];
            for x in 0..w {
                let sample = grid[y * w + x];
                if !sample.covered {
                    continue;
                }
                rm[x] = true;
                let ctx = SurfaceEvalContext {
                    uv: sample.uv,
                    object_pos: sample.pos,
                    world_pos: sample.pos,
                    normal: sample.normal,
                    curvature: sample.curvature,
                    region: "default",
                };
                let mut surf = EvaluatedSurface {
                    base_color: material.base_color,
                    metallic: material.metallic,
                    roughness: material.roughness,
                    emissive: material.emissive,
                    ao: 1.0,
                    opacity: material.opacity,
                    height: 0.0,
                };
                if let (Some(g), Some(ord)) = (&material.graph, &graph_order) {
                    surf = g.evaluate_cpu(ord, &ctx, surf);
                }
                surf = material.layers.evaluate(surf, &ctx);

                let srgb = surf.base_color.to_srgb_u8();
                let off = x * 4;
                ra[off..off + 4].copy_from_slice(&[srgb.r, srgb.g, srgb.b, srgb.a]);
                // glTF metallicRoughness packing: G = roughness, B = metallic, R = ao
                let r_u8 = (surf.roughness.clamp(0.04, 1.0) * 255.0).round() as u8;
                let m_u8 = (surf.metallic.clamp(0.0, 1.0) * 255.0).round() as u8;
                let ao_u8 = (surf.ao.clamp(0.0, 1.0) * 255.0).round() as u8;
                rmr[off..off + 4].copy_from_slice(&[ao_u8, r_u8, m_u8, 255]);
                let h_u8 = ((surf.height * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                rh[off..off + 4].copy_from_slice(&[h_u8, h_u8, h_u8, 255]);
            }
            (ra, rmr, rh, rm)
        })
        .collect();

    let w = options.width as usize;
    for (y, (ra, rmr, rh, rm)) in rows.into_iter().enumerate() {
        albedo[y * w * 4..(y + 1) * w * 4].copy_from_slice(&ra);
        mr[y * w * 4..(y + 1) * w * 4].copy_from_slice(&rmr);
        height_buf[y * w * 4..(y + 1) * w * 4].copy_from_slice(&rh);
        mask[y * w..(y + 1) * w].copy_from_slice(&rm);
    }

    dilate_padding(
        &mut albedo,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );
    dilate_padding(
        &mut mr,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );
    dilate_padding(
        &mut height_buf,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );

    let base_color = Texture::new_rgba8(
        format!("{}_albedo", material.name),
        TextureRole::BaseColor,
        options.width,
        options.height,
        albedo,
        budgets,
    )?;
    let metallic_roughness = Texture::new_rgba8(
        format!("{}_mr", material.name),
        TextureRole::MetallicRoughness,
        options.width,
        options.height,
        mr,
        budgets,
    )?;
    let height_tex = Texture::new_rgba8(
        format!("{}_height", material.name),
        TextureRole::Height,
        options.width,
        options.height,
        height_buf,
        budgets,
    )?;
    let normal = height_to_normal_texture(&height_tex, 2.0, budgets)?;

    Ok(BakedMaterialSet {
        base_color,
        metallic_roughness,
        normal,
        report: BakeReport {
            width: options.width,
            height: options.height,
            covered_texels: covered,
            missed_rays: 0,
            coverage_ratio: covered as f32 / total.max(1) as f32,
            padding_px: options.padding_px,
        },
    })
}

/// High-poly to low-poly tangent-space normal map baking via cage-offset BVH raycasting.
pub fn bake_high_to_low_normal(
    low_poly: &RenderMesh,
    high_poly: &RenderMesh,
    options: &BakeOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(Texture, BakeReport)> {
    budgets.check_texture_dimensions(options.width, options.height, 4)?;
    cancel.check()?;
    let bvh = MeshBvh::build(&high_poly.positions, &high_poly.indices);
    let (grid, covered) = rasterize_uv_surface(low_poly, options.width, options.height);
    let w = options.width as usize;
    let h = options.height as usize;

    let rows: Vec<(Vec<u8>, Vec<bool>, usize)> = (0..h)
        .into_par_iter()
        .map(|y| {
            let mut row = vec![0u8; w * 4];
            let mut rmask = vec![false; w];
            let mut missed = 0usize;
            for x in 0..w {
                let s = grid[y * w + x];
                let off = x * 4;
                if !s.covered {
                    row[off..off + 4].copy_from_slice(&[128, 128, 255, 255]);
                    continue;
                }
                rmask[x] = true;
                // Cast inward from cage-extruded origin toward surface along -normal.
                let origin = s.pos + s.normal * options.cage_offset;
                let ray = Ray::new(origin, -s.normal);
                let hit = bvh
                    .ray_intersect(
                        &ray,
                        0.0,
                        options.cage_offset + options.max_ray_distance,
                        false,
                    )
                    .or_else(|| {
                        // Fallback outward ray if high-poly bulges slightly outside cage.
                        let rev = Ray::new(s.pos - s.normal * options.cage_offset, s.normal);
                        bvh.ray_intersect(
                            &rev,
                            0.0,
                            options.cage_offset + options.max_ray_distance,
                            false,
                        )
                    });

                let ts_normal = if let Some(h) = hit {
                    let i0 = high_poly.indices[h.tri_index * 3] as usize;
                    let i1 = high_poly.indices[h.tri_index * 3 + 1] as usize;
                    let i2 = high_poly.indices[h.tri_index * 3 + 2] as usize;
                    let hn = normalize_safe(
                        high_poly.normals[i0] * h.barycentric.x
                            + high_poly.normals[i1] * h.barycentric.y
                            + high_poly.normals[i2] * h.barycentric.z,
                        h.normal,
                    );
                    let t = Vec3::new(s.tangent.x, s.tangent.y, s.tangent.z);
                    let b = normalize_safe(s.normal.cross(t) * s.tangent.w, Vec3::Y);
                    normalize_safe(Vec3::new(hn.dot(t), hn.dot(b), hn.dot(s.normal)), Vec3::Z)
                } else {
                    missed += 1;
                    Vec3::Z
                };
                row[off] = ((ts_normal.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                row[off + 1] = ((ts_normal.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                row[off + 2] = ((ts_normal.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                row[off + 3] = 255;
            }
            (row, rmask, missed)
        })
        .collect();

    let mut data = vec![0u8; w * h * 4];
    let mut mask = vec![false; w * h];
    let mut missed_total = 0usize;
    for (y, (row, rm, missed)) in rows.into_iter().enumerate() {
        data[y * w * 4..(y + 1) * w * 4].copy_from_slice(&row);
        mask[y * w..(y + 1) * w].copy_from_slice(&rm);
        missed_total += missed;
    }
    dilate_padding(
        &mut data,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );

    let tex = Texture::new_rgba8(
        "baked_normal",
        TextureRole::Normal,
        options.width,
        options.height,
        data,
        budgets,
    )?;
    Ok((
        tex,
        BakeReport {
            width: options.width,
            height: options.height,
            covered_texels: covered,
            missed_rays: missed_total,
            coverage_ratio: covered as f32 / (w * h).max(1) as f32,
            padding_px: options.padding_px,
        },
    ))
}

/// Bake cosine-weighted hemisphere ambient occlusion via self-mesh BVH raycasting.
pub fn bake_ambient_occlusion(
    mesh: &RenderMesh,
    options: &BakeOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(Texture, BakeReport)> {
    budgets.check_texture_dimensions(options.width, options.height, 4)?;
    cancel.check()?;
    let bvh = MeshBvh::build(&mesh.positions, &mesh.indices);
    let (grid, covered) = rasterize_uv_surface(mesh, options.width, options.height);
    let w = options.width as usize;
    let h = options.height as usize;
    let samples = options.ao_samples.clamp(4, 128);

    let rows: Vec<(Vec<u8>, Vec<bool>)> = (0..h)
        .into_par_iter()
        .map(|y| {
            let mut rng = ChaCha8Rng::seed_from_u64(options.seed ^ ((y as u64 + 1) * 0x9E37_79B9));
            let mut row = vec![255u8; w * 4];
            let mut rmask = vec![false; w];
            for x in 0..w {
                let s = grid[y * w + x];
                if !s.covered {
                    continue;
                }
                rmask[x] = true;
                let (t_ax, b_ax) = orthonormal_basis(s.normal);
                let origin = s.pos + s.normal * 1e-3;
                let mut occluded = 0u32;
                for _ in 0..samples {
                    // Malley's cosine-weighted hemisphere sampling
                    let r1: f32 = rng.random();
                    let r2: f32 = rng.random();
                    let r = r1.sqrt();
                    let phi = r2 * TAU;
                    let lx = r * phi.cos();
                    let ly = r * phi.sin();
                    let lz = (1.0 - r1).max(0.0).sqrt();
                    let dir = normalize_safe(t_ax * lx + b_ax * ly + s.normal * lz, s.normal);
                    if bvh.ray_occluded(&Ray::new(origin, dir), 1e-3, options.ao_radius) {
                        occluded += 1;
                    }
                }
                let vis = (1.0 - occluded as f32 / samples as f32).clamp(0.0, 1.0);
                let v = (vis * 255.0).round() as u8;
                let off = x * 4;
                row[off..off + 4].copy_from_slice(&[v, v, v, 255]);
            }
            (row, rmask)
        })
        .collect();

    let mut data = vec![255u8; w * h * 4];
    let mut mask = vec![false; w * h];
    for (y, (row, rm)) in rows.into_iter().enumerate() {
        data[y * w * 4..(y + 1) * w * 4].copy_from_slice(&row);
        mask[y * w..(y + 1) * w].copy_from_slice(&rm);
    }
    dilate_padding(
        &mut data,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );

    let tex = Texture::new_rgba8(
        "baked_ao",
        TextureRole::Occlusion,
        options.width,
        options.height,
        data,
        budgets,
    )?;
    Ok((
        tex,
        BakeReport {
            width: options.width,
            height: options.height,
            covered_texels: covered,
            missed_rays: 0,
            coverage_ratio: covered as f32 / (w * h).max(1) as f32,
            padding_px: options.padding_px,
        },
    ))
}

/// Bake signed height difference from `high_poly` onto `low_poly` UV space.
pub fn bake_height_map(
    low_poly: &RenderMesh,
    high_poly: &RenderMesh,
    options: &BakeOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(Texture, BakeReport)> {
    budgets.check_texture_dimensions(options.width, options.height, 4)?;
    cancel.check()?;
    let bvh = MeshBvh::build(&high_poly.positions, &high_poly.indices);
    let (grid, covered) = rasterize_uv_surface(low_poly, options.width, options.height);
    let w = options.width as usize;
    let h = options.height as usize;

    let mut data = vec![128u8; w * h * 4];
    let mut mask = vec![false; w * h];
    let mut missed = 0usize;

    for (idx, s) in grid.iter().enumerate() {
        if !s.covered {
            continue;
        }
        mask[idx] = true;
        let origin = s.pos + s.normal * options.cage_offset;
        let ray = Ray::new(origin, -s.normal);
        let norm_h = if let Some(hit) = bvh.ray_intersect(
            &ray,
            0.0,
            options.cage_offset + options.max_ray_distance,
            false,
        ) {
            let signed_dist = (hit.point - s.pos).dot(s.normal);
            (signed_dist / options.max_ray_distance.max(1e-4) * 0.5 + 0.5).clamp(0.0, 1.0)
        } else {
            missed += 1;
            0.5
        };
        let v = (norm_h * 255.0).round() as u8;
        let off = idx * 4;
        data[off..off + 4].copy_from_slice(&[v, v, v, 255]);
    }
    dilate_padding(
        &mut data,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );
    let tex = Texture::new_rgba8(
        "baked_height",
        TextureRole::Height,
        options.width,
        options.height,
        data,
        budgets,
    )?;
    Ok((
        tex,
        BakeReport {
            width: options.width,
            height: options.height,
            covered_texels: covered,
            missed_rays: missed,
            coverage_ratio: covered as f32 / (w * h).max(1) as f32,
            padding_px: options.padding_px,
        },
    ))
}

/// Bake deterministic per-material-slot mask texture for region-aware coloring and compositing.
pub fn bake_material_mask(
    mesh: &RenderMesh,
    options: &BakeOptions,
    budgets: &ResourceBudgets,
) -> BleshyResult<(Texture, BakeReport)> {
    budgets.check_texture_dimensions(options.width, options.height, 4)?;
    let (grid, covered) = rasterize_uv_surface(mesh, options.width, options.height);
    let w = options.width as usize;
    let h = options.height as usize;
    let mut data = vec![0u8; w * h * 4];
    let mut mask = vec![false; w * h];
    for (idx, s) in grid.iter().enumerate() {
        if !s.covered {
            continue;
        }
        mask[idx] = true;
        let id = s.material_slot + 1;
        let off = idx * 4;
        data[off] = ((id * 73) % 251 + 4) as u8;
        data[off + 1] = ((id * 151) % 251 + 4) as u8;
        data[off + 2] = ((id * 211) % 251 + 4) as u8;
        data[off + 3] = 255;
    }
    dilate_padding(
        &mut data,
        &mask,
        options.width,
        options.height,
        options.padding_px,
    );
    let tex = Texture::new_rgba8(
        "baked_mask",
        TextureRole::Mask,
        options.width,
        options.height,
        data,
        budgets,
    )?;
    Ok((
        tex,
        BakeReport {
            width: options.width,
            height: options.height,
            covered_texels: covered,
            missed_rays: 0,
            coverage_ratio: covered as f32 / (w * h).max(1) as f32,
            padding_px: options.padding_px,
        },
    ))
}

/// Vertex displacement options (Section 56).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DisplaceOptions {
    pub strength: f32,
    pub mid_level: f32,
    /// If `Some(dir)`, displace along fixed world/object direction; else along vertex normal.
    pub direction: Option<Vec3>,
}

impl Default for DisplaceOptions {
    fn default() -> Self {
        Self {
            strength: 0.05,
            mid_level: 0.5,
            direction: None,
        }
    }
}

/// Displace mesh vertices using a height texture and optional scalar mask texture.
pub fn displace_mesh_with_texture(
    mesh: &mut RenderMesh,
    height_tex: &Texture,
    mask_tex: Option<&Texture>,
    options: &DisplaceOptions,
) {
    mesh.ensure_consistent_attributes();
    let dir_override = options.direction.map(|d| normalize_safe(d, Vec3::Y));
    for i in 0..mesh.positions.len() {
        let uv = mesh.uvs[i];
        let h = height_tex.sample(uv).r - options.mid_level;
        let m = mask_tex.map_or(1.0, |mt| mt.sample(uv).r);
        let dir = dir_override.unwrap_or(mesh.normals[i]);
        mesh.positions[i] += dir * (h * options.strength * m);
    }
    mesh.recompute_smooth_normals();
    mesh.generate_tangents();
}

/// Iterative 8-neighbor UV gutter dilation preventing mipmap seam bleeding.
fn dilate_padding(data: &mut [u8], initial_mask: &[bool], width: u32, height: u32, passes: u32) {
    let w = width as usize;
    let h = height as usize;
    let mut mask = initial_mask.to_vec();
    let mut next_data = data.to_vec();
    let mut next_mask = mask.clone();

    for _ in 0..passes {
        let mut changed = false;
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if mask[idx] {
                    continue;
                }
                let mut acc = [0u32; 4];
                let mut cnt = 0u32;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if nx >= 0 && nx < w as i32 && ny >= 0 && ny < h as i32 {
                            let nidx = ny as usize * w + nx as usize;
                            if mask[nidx] {
                                let off = nidx * 4;
                                for c in 0..4 {
                                    acc[c] += data[off + c] as u32;
                                }
                                cnt += 1;
                            }
                        }
                    }
                }
                if let Some(nz) = std::num::NonZeroU32::new(cnt) {
                    let off = idx * 4;
                    for c in 0..4 {
                        next_data[off + c] = (acc[c] / nz.get()) as u8;
                    }
                    next_mask[idx] = true;
                    changed = true;
                }
            }
        }
        data.copy_from_slice(&next_data);
        mask.copy_from_slice(&next_mask);
        if !changed {
            break;
        }
    }
}
