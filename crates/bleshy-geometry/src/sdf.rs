//! Signed Distance Fields (SDF) with analytical primitives, smooth CSG, domain repetition &
//! deformations, tetrahedron gradients, and memory-budgeted Dual Contouring (QEF sharp-feature)
//! & Marching Tetrahedra (watertight smooth) surface extraction.

use bleshy_core::{BleshyResult, CancellationToken, ResourceBudgets};
use bleshy_math::{Aabb, Quat, Transform, Vec2, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Composable analytical SDF scene tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SdfNode {
    Sphere {
        radius: f32,
    },
    Box {
        half_extents: Vec3,
    },
    RoundedBox {
        half_extents: Vec3,
        radius: f32,
    },
    Capsule {
        a: Vec3,
        b: Vec3,
        radius: f32,
    },
    Cylinder {
        radius: f32,
        half_height: f32,
    },
    Torus {
        major_radius: f32,
        minor_radius: f32,
    },
    Plane {
        normal: Vec3,
        offset: f32,
    },
    Transform {
        transform: Transform,
        child: Box<SdfNode>,
    },
    Union {
        a: Box<SdfNode>,
        b: Box<SdfNode>,
    },
    Intersection {
        a: Box<SdfNode>,
        b: Box<SdfNode>,
    },
    Difference {
        a: Box<SdfNode>,
        b: Box<SdfNode>,
    },
    SmoothUnion {
        a: Box<SdfNode>,
        b: Box<SdfNode>,
        k: f32,
    },
    SmoothSubtraction {
        a: Box<SdfNode>,
        b: Box<SdfNode>,
        k: f32,
    },
    SmoothIntersection {
        a: Box<SdfNode>,
        b: Box<SdfNode>,
        k: f32,
    },
    Repeat {
        spacing: Vec3,
        limit: Vec3,
        child: Box<SdfNode>,
    },
    Twist {
        strength: f32,
        child: Box<SdfNode>,
    },
    Bend {
        strength: f32,
        child: Box<SdfNode>,
    },
}

impl SdfNode {
    /// Evaluate signed distance at `p` (`< 0` inside, `0` surface, `> 0` outside).
    #[must_use]
    pub fn evaluate(&self, p: Vec3) -> f32 {
        match self {
            Self::Sphere { radius } => p.length() - *radius,
            Self::Box { half_extents } => {
                let q = p.abs() - *half_extents;
                q.max(Vec3::ZERO).length() + q.x.max(q.y.max(q.z)).min(0.0)
            }
            Self::RoundedBox {
                half_extents,
                radius,
            } => {
                let inner = (*half_extents - Vec3::splat(*radius)).max(Vec3::ZERO);
                let q = p.abs() - inner;
                q.max(Vec3::ZERO).length() + q.x.max(q.y.max(q.z)).min(0.0) - *radius
            }
            Self::Capsule { a, b, radius } => {
                let pa = p - *a;
                let ba = *b - *a;
                let h = (pa.dot(ba) / ba.length_squared().max(1e-8)).clamp(0.0, 1.0);
                (pa - ba * h).length() - *radius
            }
            Self::Cylinder {
                radius,
                half_height,
            } => {
                let d = Vec2::new(
                    Vec2::new(p.x, p.z).length() - *radius,
                    p.y.abs() - *half_height,
                );
                d.x.max(d.y).min(0.0) + d.max(Vec2::ZERO).length()
            }
            Self::Torus {
                major_radius,
                minor_radius,
            } => {
                let q = Vec2::new(Vec2::new(p.x, p.z).length() - *major_radius, p.y);
                q.length() - *minor_radius
            }
            Self::Plane { normal, offset } => normalize_safe(*normal, Vec3::Y).dot(p) + *offset,
            Self::Transform { transform, child } => {
                let local = transform.inverse_transform_point(p).unwrap_or(p);
                let min_s = transform
                    .scale
                    .x
                    .abs()
                    .min(transform.scale.y.abs())
                    .min(transform.scale.z.abs());
                child.evaluate(local) * min_s.max(1e-5)
            }
            Self::Union { a, b } => a.evaluate(p).min(b.evaluate(p)),
            Self::Intersection { a, b } => a.evaluate(p).max(b.evaluate(p)),
            Self::Difference { a, b } => a.evaluate(p).max(-b.evaluate(p)),
            Self::SmoothUnion { a, b, k } => smin(a.evaluate(p), b.evaluate(p), *k),
            Self::SmoothSubtraction { a, b, k } => -smin(-a.evaluate(p), b.evaluate(p), *k),
            Self::SmoothIntersection { a, b, k } => -smin(-a.evaluate(p), -b.evaluate(p), *k),
            Self::Repeat {
                spacing,
                limit,
                child,
            } => {
                let s = spacing.max(Vec3::splat(1e-4));
                let id = (p / s).round().clamp(-*limit, *limit);
                child.evaluate(p - s * id)
            }
            Self::Twist { strength, child } => {
                let q = Quat::from_rotation_y(*strength * p.y);
                child.evaluate(q * p)
            }
            Self::Bend { strength, child } => {
                let (s, c) = (*strength * p.x).sin_cos();
                let q = Vec3::new(c * p.x - s * p.y, s * p.x + c * p.y, p.z);
                child.evaluate(q)
            }
        }
    }

    /// 4-tap tetrahedral finite-difference gradient (outward unit surface normal).
    #[must_use]
    pub fn gradient(&self, p: Vec3) -> Vec3 {
        let h = 1e-3_f32;
        let k0 = Vec3::new(1.0, -1.0, -1.0);
        let k1 = Vec3::new(-1.0, -1.0, 1.0);
        let k2 = Vec3::new(-1.0, 1.0, -1.0);
        let k3 = Vec3::new(1.0, 1.0, 1.0);
        let g = k0 * self.evaluate(p + k0 * h)
            + k1 * self.evaluate(p + k1 * h)
            + k2 * self.evaluate(p + k2 * h)
            + k3 * self.evaluate(p + k3 * h);
        normalize_safe(g, Vec3::Y)
    }
}

/// Polynomial smooth minimum (`k > 0`).
#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1e-6 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// Surface extraction algorithm for SDFs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SdfExtractMethod {
    /// Lipschitz block-pruned Dual Contouring with QEF sharp-feature vertex placement (quads).
    #[default]
    DualContouring,
    /// Hierarchical sparse narrow-band octree Dual Contouring with recursive Lipschitz pruning.
    SparseOctreeDualContouring,
    /// Unambiguous watertight Marching Tetrahedra isosurface extraction (triangles).
    MarchingTetrahedra,
}

/// Statistics describing sparse vs dense SDF cell evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SdfExtractStats {
    pub dense_cells: u64,
    pub evaluated_cells: u64,
    pub active_surface_cells: u64,
    pub pruned_fraction: f32,
}

/// Parameters controlling SDF extraction bounds and resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SdfExtractOptions {
    pub bounds: Aabb,
    pub resolution: [u32; 3],
    pub iso_level: f32,
    pub method: SdfExtractMethod,
}

impl Default for SdfExtractOptions {
    fn default() -> Self {
        Self {
            bounds: Aabb::new(Vec3::splat(-1.5), Vec3::splat(1.5)),
            resolution: [36, 36, 36],
            iso_level: 0.0,
            method: SdfExtractMethod::DualContouring,
        }
    }
}

/// Extract an `EditableMesh` from `sdf` respecting `budgets` and `cancel`.
pub fn extract_sdf_mesh(
    sdf: &SdfNode,
    options: &SdfExtractOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<EditableMesh> {
    let (mesh, _) = extract_sdf_mesh_with_stats(sdf, options, budgets, cancel)?;
    Ok(mesh)
}

/// Extract an `EditableMesh` and sparse-pruning statistics from `sdf`.
pub fn extract_sdf_mesh_with_stats(
    sdf: &SdfNode,
    options: &SdfExtractOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(EditableMesh, SdfExtractStats)> {
    let [nx, ny, nz] = options.resolution;
    budgets.check_sdf_grid(nx, ny, nz)?;
    cancel.check()?;

    match options.method {
        SdfExtractMethod::DualContouring => extract_dual_contouring(sdf, options, budgets, cancel),
        SdfExtractMethod::SparseOctreeDualContouring => {
            extract_sparse_octree_dc(sdf, options, budgets, cancel)
        }
        SdfExtractMethod::MarchingTetrahedra => {
            let mesh = extract_marching_tetrahedra(sdf, options, budgets, cancel)?;
            let dense = u64::from(nx) * u64::from(ny) * u64::from(nz);
            let stats = SdfExtractStats {
                dense_cells: dense,
                evaluated_cells: dense,
                active_surface_cells: mesh.faces.len() as u64,
                pruned_fraction: 0.0,
            };
            Ok((mesh, stats))
        }
    }
}

fn extract_dual_contouring(
    sdf: &SdfNode,
    options: &SdfExtractOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(EditableMesh, SdfExtractStats)> {
    let [nx, ny, nz] = options.resolution;
    let size = options.bounds.size().max(Vec3::splat(1e-4));
    let step = Vec3::new(size.x / nx as f32, size.y / ny as f32, size.z / nz as f32);
    let min = options.bounds.min;
    let iso = options.iso_level;
    let block_diag = step.length() * 4.5;

    // Coarse 4x4x4 Lipschitz block pruning skips empty space without dense 3D allocation.
    let bx_n = nx.div_ceil(4);
    let by_n = ny.div_ceil(4);
    let bz_n = nz.div_ceil(4);
    let mut blocks = Vec::new();
    for bz in 0..bz_n {
        for by in 0..by_n {
            for bx in 0..bx_n {
                let c = min
                    + Vec3::new(
                        (bx * 4 + 2) as f32 * step.x,
                        (by * 4 + 2) as f32 * step.y,
                        (bz * 4 + 2) as f32 * step.z,
                    );
                if (sdf.evaluate(c) - iso).abs() <= block_diag {
                    blocks.push((bx, by, bz));
                }
            }
        }
    }
    cancel.check()?;
    let evaluated_cells = (blocks.len() as u64) * 64;
    let dense_cells = u64::from(nx) * u64::from(ny) * u64::from(nz);
    let (mesh, active) = dual_contour_from_blocks(sdf, options, &blocks, 4, budgets, cancel)?;
    let pruned_fraction = if dense_cells > 0 {
        1.0 - (evaluated_cells.min(dense_cells) as f32 / dense_cells as f32)
    } else {
        0.0
    };
    Ok((
        mesh,
        SdfExtractStats {
            dense_cells,
            evaluated_cells: evaluated_cells.min(dense_cells),
            active_surface_cells: active as u64,
            pruned_fraction,
        },
    ))
}

/// Hierarchical sparse narrow-band octree Dual Contouring.
/// Recursively subdivides octree nodes from root down to `2x2x2` leaf bricks, pruning any
/// subtree where `|sdf(center) - iso| > half_diagonal * 1.15`.
fn extract_sparse_octree_dc(
    sdf: &SdfNode,
    options: &SdfExtractOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(EditableMesh, SdfExtractStats)> {
    let [nx, ny, nz] = options.resolution;
    let size = options.bounds.size().max(Vec3::splat(1e-4));
    let step = Vec3::new(size.x / nx as f32, size.y / ny as f32, size.z / nz as f32);
    let min = options.bounds.min;
    let iso = options.iso_level;

    let max_dim = nx.max(ny).max(nz).next_power_of_two().max(2);
    let mut leaf_bricks: Vec<(u32, u32, u32)> = Vec::new();
    let mut stack: Vec<(u32, u32, u32, u32)> = vec![(0, 0, 0, max_dim)];

    while let Some((ox, oy, oz, span)) = stack.pop() {
        if ox >= nx || oy >= ny || oz >= nz {
            continue;
        }
        let ex = (ox + span).min(nx);
        let ey = (oy + span).min(ny);
        let ez = (oz + span).min(nz);
        let center = min
            + Vec3::new(
                (ox + ex) as f32 * 0.5 * step.x,
                (oy + ey) as f32 * 0.5 * step.y,
                (oz + ez) as f32 * 0.5 * step.z,
            );
        let half_ext = Vec3::new(
            (ex - ox) as f32 * 0.5 * step.x,
            (ey - oy) as f32 * 0.5 * step.y,
            (ez - oz) as f32 * 0.5 * step.z,
        );
        // Lipschitz conservative radius (factor 1.25 accounts for non-unit gradients under scaling/bend).
        let bound = half_ext.length() * 1.25 + step.length();
        if (sdf.evaluate(center) - iso).abs() > bound {
            continue;
        }
        if span <= 2 {
            leaf_bricks.push((ox / 2, oy / 2, oz / 2));
        } else {
            let half = span / 2;
            for dz in [0, half] {
                for dy in [0, half] {
                    for dx in [0, half] {
                        stack.push((ox + dx, oy + dy, oz + dz, half));
                    }
                }
            }
        }
    }
    cancel.check()?;

    let dense_cells = u64::from(nx) * u64::from(ny) * u64::from(nz);
    let evaluated_cells = (leaf_bricks.len() as u64) * 8;
    let (mesh, active) = dual_contour_from_blocks(sdf, options, &leaf_bricks, 2, budgets, cancel)?;
    let pruned_fraction = if dense_cells > 0 {
        1.0 - (evaluated_cells.min(dense_cells) as f32 / dense_cells as f32)
    } else {
        0.0
    };
    Ok((
        mesh,
        SdfExtractStats {
            dense_cells,
            evaluated_cells: evaluated_cells.min(dense_cells),
            active_surface_cells: active as u64,
            pruned_fraction,
        },
    ))
}

fn dual_contour_from_blocks(
    sdf: &SdfNode,
    options: &SdfExtractOptions,
    blocks: &[(u32, u32, u32)],
    block_size: u32,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<(EditableMesh, usize)> {
    let [nx, ny, nz] = options.resolution;
    let size = options.bounds.size().max(Vec3::splat(1e-4));
    let step = Vec3::new(size.x / nx as f32, size.y / ny as f32, size.z / nz as f32);
    let min = options.bounds.min;
    let iso = options.iso_level;

    // Evaluate active cells in parallel via rayon to find QEF vertex placements.
    let cell_verts: Vec<((u32, u32, u32), Vec3, Vec3)> = blocks
        .par_iter()
        .flat_map(|&(bx, by, bz)| {
            let mut local = Vec::new();
            let x0 = bx * block_size;
            let y0 = by * block_size;
            let z0 = bz * block_size;
            let x1 = (x0 + block_size).min(nx);
            let y1 = (y0 + block_size).min(ny);
            let z1 = (z0 + block_size).min(nz);
            for z in z0..z1 {
                for y in y0..y1 {
                    for x in x0..x1 {
                        let base = min + Vec3::new(x as f32, y as f32, z as f32) * step;
                        let mut vals = [0.0_f32; 8];
                        let mut mask = 0u8;
                        for corner in 0..8 {
                            let off = Vec3::new(
                                if (corner & 1) != 0 { step.x } else { 0.0 },
                                if (corner & 2) != 0 { step.y } else { 0.0 },
                                if (corner & 4) != 0 { step.z } else { 0.0 },
                            );
                            let d = sdf.evaluate(base + off) - iso;
                            vals[corner] = d;
                            if d < 0.0 {
                                mask |= 1 << corner;
                            }
                        }
                        if mask == 0 || mask == 255 {
                            continue;
                        }
                        let (pos, norm) = solve_cell_qef(sdf, base, step, &vals);
                        local.push(((x, y, z), pos, norm));
                    }
                }
            }
            local
        })
        .collect();

    cancel.check()?;
    budgets.check_vertices(cell_verts.len())?;

    let mut mesh = EditableMesh::empty();
    let mut cell_to_vert: HashMap<(u32, u32, u32), u32> = HashMap::with_capacity(cell_verts.len());
    for (cell, pos, norm) in cell_verts {
        let uv = Vec2::new(
            ((pos.x - min.x) / size.x).clamp(0.0, 1.0),
            ((pos.y - min.y) / size.y).clamp(0.0, 1.0),
        );
        let id = mesh.add_vertex(EditVertex::new(pos).with_normal(norm).with_uv(uv));
        cell_to_vert.insert(cell, id);
    }

    // Emit dual quads across every sign-changing interior grid edge.
    let keys: Vec<(u32, u32, u32)> = cell_to_vert.keys().copied().collect();
    for (x, y, z) in keys {
        let p = min + Vec3::new(x as f32, y as f32, z as f32) * step;
        let v000 = sdf.evaluate(p) - iso < 0.0;

        // Edge along +X: shared by (x, y-1, z-1), (x, y, z-1), (x, y, z), (x, y-1, z)
        if y > 0 && z > 0 {
            let v100 = sdf.evaluate(p + Vec3::new(step.x, 0.0, 0.0)) - iso < 0.0;
            if v000 != v100
                && let (Some(&a), Some(&b), Some(&c), Some(&d)) = (
                    cell_to_vert.get(&(x, y - 1, z - 1)),
                    cell_to_vert.get(&(x, y, z - 1)),
                    cell_to_vert.get(&(x, y, z)),
                    cell_to_vert.get(&(x, y - 1, z)),
                )
            {
                let q = if v000 {
                    vec![a, b, c, d]
                } else {
                    vec![a, d, c, b]
                };
                mesh.add_face(EditFace::new(q));
            }
        }
        // Edge along +Y
        if x > 0 && z > 0 {
            let v010 = sdf.evaluate(p + Vec3::new(0.0, step.y, 0.0)) - iso < 0.0;
            if v000 != v010
                && let (Some(&a), Some(&b), Some(&c), Some(&d)) = (
                    cell_to_vert.get(&(x - 1, y, z - 1)),
                    cell_to_vert.get(&(x - 1, y, z)),
                    cell_to_vert.get(&(x, y, z)),
                    cell_to_vert.get(&(x, y, z - 1)),
                )
            {
                let q = if v000 {
                    vec![a, b, c, d]
                } else {
                    vec![a, d, c, b]
                };
                mesh.add_face(EditFace::new(q));
            }
        }
        // Edge along +Z
        if x > 0 && y > 0 {
            let v001 = sdf.evaluate(p + Vec3::new(0.0, 0.0, step.z)) - iso < 0.0;
            if v000 != v001
                && let (Some(&a), Some(&b), Some(&c), Some(&d)) = (
                    cell_to_vert.get(&(x - 1, y - 1, z)),
                    cell_to_vert.get(&(x, y - 1, z)),
                    cell_to_vert.get(&(x, y, z)),
                    cell_to_vert.get(&(x - 1, y, z)),
                )
            {
                let q = if v000 {
                    vec![a, b, c, d]
                } else {
                    vec![a, d, c, b]
                };
                mesh.add_face(EditFace::new(q));
            }
        }
    }

    let active_cells = cell_to_vert.len();
    budgets.check_triangles(mesh.faces.len() * 2)?;
    Ok((mesh, active_cells))
}

const CUBE_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

/// Regularized QEF vertex solver (Levenberg-Marquardt damped normal equations) clamped to cell AABB.
fn solve_cell_qef(sdf: &SdfNode, base: Vec3, step: Vec3, vals: &[f32; 8]) -> (Vec3, Vec3) {
    let corner_pos = |c: usize| -> Vec3 {
        base + Vec3::new(
            if (c & 1) != 0 { step.x } else { 0.0 },
            if (c & 2) != 0 { step.y } else { 0.0 },
            if (c & 4) != 0 { step.z } else { 0.0 },
        )
    };

    let mut mass_point = Vec3::ZERO;
    let mut avg_n = Vec3::ZERO;
    let mut hits = Vec::new();
    for &(c0, c1) in &CUBE_EDGES {
        let d0 = vals[c0];
        let d1 = vals[c1];
        if (d0 < 0.0) != (d1 < 0.0) {
            let t = (d0 / (d0 - d1)).clamp(0.0, 1.0);
            let p = corner_pos(c0).lerp(corner_pos(c1), t);
            let n = sdf.gradient(p);
            mass_point += p;
            avg_n += n;
            hits.push((p, n));
        }
    }
    if hits.is_empty() {
        return (base + step * 0.5, Vec3::Y);
    }
    mass_point /= hits.len() as f32;
    let norm = normalize_safe(avg_n, Vec3::Y);

    // Build damped 3x3 normal equation (A^T A + reg*I) dx = A^T b around mass_point.
    let reg = 0.05_f64;
    let mut ata = [[reg, 0.0, 0.0], [0.0, reg, 0.0], [0.0, 0.0, reg]];
    let mut atb = [0.0_f64; 3];
    for &(p, n) in &hits {
        let rel = p - mass_point;
        let rhs = n.dot(rel) as f64;
        let nv = [n.x as f64, n.y as f64, n.z as f64];
        for r in 0..3 {
            atb[r] += nv[r] * rhs;
            for c in 0..3 {
                ata[r][c] += nv[r] * nv[c];
            }
        }
    }

    let dx = solve_3x3(ata, atb)
        .map(|v| Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32))
        .unwrap_or(Vec3::ZERO);
    let pos = (mass_point + dx).clamp(base, base + step);
    (pos, norm)
}

fn solve_3x3(m: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-10 {
        return None;
    }
    let inv = 1.0 / det;
    let x = (b[0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (b[1] * m[2][2] - m[1][2] * b[2])
        + m[0][2] * (b[1] * m[2][1] - m[1][1] * b[2]))
        * inv;
    let y = (m[0][0] * (b[1] * m[2][2] - m[1][2] * b[2])
        - b[0] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * b[2] - b[1] * m[2][0]))
        * inv;
    let z = (m[0][0] * (m[1][1] * b[2] - b[1] * m[2][1])
        - m[0][1] * (m[1][0] * b[2] - b[1] * m[2][0])
        + b[0] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))
        * inv;
    (x.is_finite() && y.is_finite() && z.is_finite()).then_some([x, y, z])
}

/// Kuhn 6-tetrahedra cube decomposition (guaranteed unambiguous watertight isosurface).
const KUHN_TETS: [[usize; 4]; 6] = [
    [0, 5, 1, 6],
    [0, 1, 2, 6],
    [0, 2, 3, 6],
    [0, 3, 7, 6],
    [0, 7, 4, 6],
    [0, 4, 5, 6],
];

fn extract_marching_tetrahedra(
    sdf: &SdfNode,
    options: &SdfExtractOptions,
    budgets: &ResourceBudgets,
    cancel: &CancellationToken,
) -> BleshyResult<EditableMesh> {
    let [nx, ny, nz] = options.resolution;
    let size = options.bounds.size().max(Vec3::splat(1e-4));
    let step = Vec3::new(size.x / nx as f32, size.y / ny as f32, size.z / nz as f32);
    let min = options.bounds.min;
    let iso = options.iso_level;
    let block_diag = step.length() * 4.5;

    let mut mesh = EditableMesh::empty();
    let mut vert_cache: HashMap<[i64; 3], u32> = HashMap::new();
    let mut add_welded = |p: Vec3, mesh: &mut EditableMesh| -> u32 {
        let key = [
            (p.x * 1e4).round() as i64,
            (p.y * 1e4).round() as i64,
            (p.z * 1e4).round() as i64,
        ];
        *vert_cache.entry(key).or_insert_with(|| {
            let n = sdf.gradient(p);
            let uv = Vec2::new(
                ((p.x - min.x) / size.x).clamp(0.0, 1.0),
                ((p.y - min.y) / size.y).clamp(0.0, 1.0),
            );
            mesh.add_vertex(EditVertex::new(p).with_normal(n).with_uv(uv))
        })
    };

    let bx_n = nx.div_ceil(4);
    let by_n = ny.div_ceil(4);
    let bz_n = nz.div_ceil(4);

    for bz in 0..bz_n {
        cancel.check()?;
        for by in 0..by_n {
            for bx in 0..bx_n {
                let c = min
                    + Vec3::new(
                        (bx * 4 + 2) as f32 * step.x,
                        (by * 4 + 2) as f32 * step.y,
                        (bz * 4 + 2) as f32 * step.z,
                    );
                if (sdf.evaluate(c) - iso).abs() > block_diag {
                    continue;
                }
                for z in (bz * 4)..((bz + 1) * 4).min(nz) {
                    for y in (by * 4)..((by + 1) * 4).min(ny) {
                        for x in (bx * 4)..((bx + 1) * 4).min(nx) {
                            let base = min + Vec3::new(x as f32, y as f32, z as f32) * step;
                            // Standard cube corner layout for Kuhn decomposition
                            let pts = [
                                base,
                                base + Vec3::new(step.x, 0.0, 0.0),
                                base + Vec3::new(step.x, step.y, 0.0),
                                base + Vec3::new(0.0, step.y, 0.0),
                                base + Vec3::new(0.0, 0.0, step.z),
                                base + Vec3::new(step.x, 0.0, step.z),
                                base + Vec3::new(step.x, step.y, step.z),
                                base + Vec3::new(0.0, step.y, step.z),
                            ];
                            let mut vals = [0.0_f32; 8];
                            let mut inside_cnt = 0usize;
                            for i in 0..8 {
                                vals[i] = sdf.evaluate(pts[i]) - iso;
                                if vals[i] < 0.0 {
                                    inside_cnt += 1;
                                }
                            }
                            if inside_cnt == 0 || inside_cnt == 8 {
                                continue;
                            }
                            for tet in KUHN_TETS {
                                let mut ins = [0usize; 4];
                                let mut outs = [0usize; 4];
                                let (mut ni, mut no) = (0, 0);
                                for idx in tet {
                                    if vals[idx] < 0.0 {
                                        ins[ni] = idx;
                                        ni += 1;
                                    } else {
                                        outs[no] = idx;
                                        no += 1;
                                    }
                                }
                                let interp = |i: usize, j: usize| -> Vec3 {
                                    let t = (vals[i] / (vals[i] - vals[j])).clamp(0.0, 1.0);
                                    pts[i].lerp(pts[j], t)
                                };
                                let mut emit = |p0: Vec3, p1: Vec3, p2: Vec3| {
                                    // Orient CCW against outward SDF gradient.
                                    let g = sdf.gradient((p0 + p1 + p2) / 3.0);
                                    let (a, b, c) = if (p1 - p0).cross(p2 - p0).dot(g) >= 0.0 {
                                        (p0, p1, p2)
                                    } else {
                                        (p0, p2, p1)
                                    };
                                    let ia = add_welded(a, &mut mesh);
                                    let ib = add_welded(b, &mut mesh);
                                    let ic = add_welded(c, &mut mesh);
                                    if ia != ib && ib != ic && ic != ia {
                                        mesh.add_face(EditFace::new(vec![ia, ib, ic]));
                                    }
                                };
                                match (ni, no) {
                                    (1, 3) => emit(
                                        interp(ins[0], outs[0]),
                                        interp(ins[0], outs[1]),
                                        interp(ins[0], outs[2]),
                                    ),
                                    (3, 1) => emit(
                                        interp(outs[0], ins[0]),
                                        interp(outs[0], ins[1]),
                                        interp(outs[0], ins[2]),
                                    ),
                                    (2, 2) => {
                                        let p00 = interp(ins[0], outs[0]);
                                        let p01 = interp(ins[0], outs[1]);
                                        let p10 = interp(ins[1], outs[0]);
                                        let p11 = interp(ins[1], outs[1]);
                                        emit(p00, p01, p11);
                                        emit(p00, p11, p10);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    budgets.check_vertices(mesh.vertices.len())?;
    budgets.check_triangles(mesh.faces.len())?;
    Ok(mesh)
}
