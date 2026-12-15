//! 21 configurable parametric primitives with predictable topology, outward CCW winding,
//! clean UV coordinates, smooth/flat shading control, and resource budget enforcement.

use bleshy_core::{BleshyError, BleshyResult, ResourceBudgets};
use bleshy_math::{Transform, Vec2, Vec3, normalize_safe};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// Typed parametric specification for all 21 Milestone I primitives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrimitiveSpec {
    Plane {
        width: f32,
        depth: f32,
    },
    Grid {
        width: f32,
        depth: f32,
        seg_x: u32,
        seg_z: u32,
    },
    Cube {
        size: f32,
    },
    Box {
        width: f32,
        height: f32,
        depth: f32,
    },
    RoundedCube {
        width: f32,
        height: f32,
        depth: f32,
        radius: f32,
        segments: u32,
    },
    Sphere {
        radius: f32,
        segments: u32,
        rings: u32,
    },
    UvSphere {
        radius: f32,
        segments: u32,
        rings: u32,
    },
    Icosphere {
        radius: f32,
        subdivisions: u32,
    },
    Cylinder {
        radius: f32,
        height: f32,
        segments: u32,
        capped: bool,
    },
    Cone {
        radius: f32,
        height: f32,
        segments: u32,
        capped: bool,
    },
    TruncatedCone {
        bottom_radius: f32,
        top_radius: f32,
        height: f32,
        segments: u32,
        capped: bool,
    },
    Capsule {
        radius: f32,
        cylinder_height: f32,
        segments: u32,
        rings: u32,
    },
    Torus {
        major_radius: f32,
        minor_radius: f32,
        major_segments: u32,
        minor_segments: u32,
    },
    Tube {
        outer_radius: f32,
        inner_radius: f32,
        height: f32,
        segments: u32,
    },
    Ring {
        outer_radius: f32,
        inner_radius: f32,
        segments: u32,
    },
    Disk {
        radius: f32,
        segments: u32,
    },
    Pyramid {
        width: f32,
        depth: f32,
        height: f32,
    },
    Prism {
        sides: u32,
        radius: f32,
        height: f32,
        capped: bool,
    },
    Ellipsoid {
        rx: f32,
        ry: f32,
        rz: f32,
        segments: u32,
        rings: u32,
    },
    Lathe {
        profile: Vec<[f32; 2]>,
        segments: u32,
        closed: bool,
    },
    Superellipsoid {
        rx: f32,
        ry: f32,
        rz: f32,
        e1: f32,
        e2: f32,
        segments: u32,
        rings: u32,
    },
}

/// Optional generation settings applied to any primitive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrimitiveOptions {
    pub transform: Transform,
    pub smooth: bool,
    pub region: String,
    pub material_slot: u32,
}

impl Default for PrimitiveOptions {
    fn default() -> Self {
        Self {
            transform: Transform::IDENTITY,
            smooth: true,
            region: "default".into(),
            material_slot: 0,
        }
    }
}

/// Generate an `EditableMesh` from `spec` while strictly validating dimensions and `budgets`.
pub fn generate_primitive(
    spec: &PrimitiveSpec,
    options: &PrimitiveOptions,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    options.transform.validate()?;
    let mut mesh = match spec {
        PrimitiveSpec::Plane { width, depth } => gen_grid(*width, *depth, 1, 1, budgets)?,
        PrimitiveSpec::Grid {
            width,
            depth,
            seg_x,
            seg_z,
        } => gen_grid(*width, *depth, *seg_x, *seg_z, budgets)?,
        PrimitiveSpec::Cube { size } => gen_box(*size, *size, *size)?,
        PrimitiveSpec::Box {
            width,
            height,
            depth,
        } => gen_box(*width, *height, *depth)?,
        PrimitiveSpec::RoundedCube {
            width,
            height,
            depth,
            radius,
            segments,
        } => gen_rounded_box(*width, *height, *depth, *radius, *segments, budgets)?,
        PrimitiveSpec::Sphere {
            radius,
            segments,
            rings,
        }
        | PrimitiveSpec::UvSphere {
            radius,
            segments,
            rings,
        } => gen_ellipsoid(*radius, *radius, *radius, *segments, *rings, budgets)?,
        PrimitiveSpec::Icosphere {
            radius,
            subdivisions,
        } => gen_icosphere(*radius, *subdivisions, budgets)?,
        PrimitiveSpec::Cylinder {
            radius,
            height,
            segments,
            capped,
        } => gen_frustum(*radius, *radius, *height, *segments, *capped, budgets)?,
        PrimitiveSpec::Cone {
            radius,
            height,
            segments,
            capped,
        } => gen_frustum(*radius, 0.0, *height, *segments, *capped, budgets)?,
        PrimitiveSpec::TruncatedCone {
            bottom_radius,
            top_radius,
            height,
            segments,
            capped,
        } => gen_frustum(
            *bottom_radius,
            *top_radius,
            *height,
            *segments,
            *capped,
            budgets,
        )?,
        PrimitiveSpec::Capsule {
            radius,
            cylinder_height,
            segments,
            rings,
        } => gen_capsule(*radius, *cylinder_height, *segments, *rings, budgets)?,
        PrimitiveSpec::Torus {
            major_radius,
            minor_radius,
            major_segments,
            minor_segments,
        } => gen_torus(
            *major_radius,
            *minor_radius,
            *major_segments,
            *minor_segments,
            budgets,
        )?,
        PrimitiveSpec::Tube {
            outer_radius,
            inner_radius,
            height,
            segments,
        } => gen_tube(*outer_radius, *inner_radius, *height, *segments, budgets)?,
        PrimitiveSpec::Ring {
            outer_radius,
            inner_radius,
            segments,
        } => gen_ring(*outer_radius, *inner_radius, *segments, budgets)?,
        PrimitiveSpec::Disk { radius, segments } => gen_disk(*radius, *segments, budgets)?,
        PrimitiveSpec::Pyramid {
            width,
            depth,
            height,
        } => gen_pyramid(*width, *depth, *height)?,
        PrimitiveSpec::Prism {
            sides,
            radius,
            height,
            capped,
        } => gen_frustum(*radius, *radius, *height, (*sides).max(3), *capped, budgets)?,
        PrimitiveSpec::Ellipsoid {
            rx,
            ry,
            rz,
            segments,
            rings,
        } => gen_ellipsoid(*rx, *ry, *rz, *segments, *rings, budgets)?,
        PrimitiveSpec::Lathe {
            profile,
            segments,
            closed,
        } => gen_lathe(profile, *segments, *closed, budgets)?,
        PrimitiveSpec::Superellipsoid {
            rx,
            ry,
            rz,
            e1,
            e2,
            segments,
            rings,
        } => gen_superellipsoid(*rx, *ry, *rz, *e1, *e2, *segments, *rings, budgets)?,
    };

    let sg = if options.smooth { 1 } else { 0 };
    let is_flat_default = matches!(
        spec,
        PrimitiveSpec::Cube { .. }
            | PrimitiveSpec::Box { .. }
            | PrimitiveSpec::Pyramid { .. }
            | PrimitiveSpec::Prism { .. }
    );
    let final_sg = if is_flat_default && options.smooth {
        0
    } else {
        sg
    };

    for face in &mut mesh.faces {
        face.region = options.region.clone();
        face.material_slot = options.material_slot;
        if !options.smooth || is_flat_default {
            face.smooth_group = final_sg;
        }
    }

    if options.transform != Transform::IDENTITY {
        for v in &mut mesh.vertices {
            v.position = options.transform.transform_point(v.position);
            if let Some(n) = v.normal {
                v.normal = Some(options.transform.transform_normal(n));
            }
        }
    }

    budgets.check_vertices(mesh.vertices.len())?;
    budgets.check_triangles(mesh.faces.len().saturating_mul(2))?;
    Ok(mesh)
}

fn check_pos(name: &str, v: f32) -> BleshyResult<f32> {
    if !v.is_finite() || v <= 0.0 {
        return Err(BleshyError::invalid_param(
            name,
            format!("{name} must be finite and > 0, got {v}"),
        ));
    }
    Ok(v)
}

fn check_non_neg(name: &str, v: f32) -> BleshyResult<f32> {
    if !v.is_finite() || v < 0.0 {
        return Err(BleshyError::invalid_param(
            name,
            format!("{name} must be finite and >= 0, got {v}"),
        ));
    }
    Ok(v)
}

fn gen_grid(
    width: f32,
    depth: f32,
    seg_x: u32,
    seg_z: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("width", width)?;
    check_pos("depth", depth)?;
    let sx = seg_x.max(1) as usize;
    let sz = seg_z.max(1) as usize;
    budgets.check_vertices((sx + 1).saturating_mul(sz + 1))?;
    budgets.check_triangles(sx.saturating_mul(sz).saturating_mul(2))?;

    let mut mesh = EditableMesh::empty();
    for iz in 0..=sz {
        let vz = iz as f32 / sz as f32;
        let z = (vz - 0.5) * depth;
        for ix in 0..=sx {
            let vx = ix as f32 / sx as f32;
            let x = (vx - 0.5) * width;
            mesh.add_vertex(
                EditVertex::new(Vec3::new(x, 0.0, z))
                    .with_normal(Vec3::Y)
                    .with_uv(Vec2::new(vx, vz)),
            );
        }
    }
    let stride = (sx + 1) as u32;
    for iz in 0..sz as u32 {
        for ix in 0..sx as u32 {
            let a = iz * stride + ix;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            // CCW viewed from +Y
            mesh.add_face(EditFace::new(vec![a, d, c, b]).flat());
        }
    }
    Ok(mesh)
}

fn gen_box(w: f32, h: f32, d: f32) -> BleshyResult<EditableMesh> {
    check_pos("width", w)?;
    check_pos("height", h)?;
    check_pos("depth", d)?;
    let (hx, hy, hz) = (w * 0.5, h * 0.5, d * 0.5);
    let mut mesh = EditableMesh::empty();
    let corners = [
        Vec3::new(-hx, -hy, hz),
        Vec3::new(hx, -hy, hz),
        Vec3::new(hx, hy, hz),
        Vec3::new(-hx, hy, hz),
        Vec3::new(-hx, -hy, -hz),
        Vec3::new(hx, -hy, -hz),
        Vec3::new(hx, hy, -hz),
        Vec3::new(-hx, hy, -hz),
    ];
    for p in corners {
        mesh.add_vertex(EditVertex::new(p).with_uv(Vec2::new(p.x / w + 0.5, 0.5 - p.y / h)));
    }
    for q in [
        [0, 1, 2, 3], // +Z
        [5, 4, 7, 6], // -Z
        [4, 0, 3, 7], // -X
        [1, 5, 6, 2], // +X
        [3, 2, 6, 7], // +Y
        [4, 5, 1, 0], // -Y
    ] {
        mesh.add_face(EditFace::new(q.to_vec()).flat());
    }
    Ok(mesh)
}

/// Rounded box constructed as a subdivided unit cube projected onto the inner box + radius sphere.
fn gen_rounded_box(
    w: f32,
    h: f32,
    d: f32,
    radius: f32,
    segments: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("width", w)?;
    check_pos("height", h)?;
    check_pos("depth", d)?;
    let max_r = (w.min(h).min(d) * 0.49).max(1e-4);
    let r = check_non_neg("radius", radius)?.min(max_r);
    let seg = segments.clamp(1, 32) as usize;
    let n = seg * 2 + 1;
    budgets.check_vertices(6 * (n + 1) * (n + 1))?;
    budgets.check_triangles(12 * n * n)?;

    let inner = Vec3::new(w * 0.5 - r, h * 0.5 - r, d * 0.5 - r).max(Vec3::ZERO);
    let mut mesh = EditableMesh::empty();
    let mut vert_map: HashMap<[i64; 3], u32> = HashMap::new();

    let faces = [
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
        (Vec3::X, Vec3::NEG_Z, Vec3::Y),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        (Vec3::Y, Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z),
    ];

    let project = |cube_p: Vec3| -> (Vec3, Vec3) {
        let scaled = Vec3::new(cube_p.x * w * 0.5, cube_p.y * h * 0.5, cube_p.z * d * 0.5);
        let clamped = scaled.clamp(-inner, inner);
        let dir = normalize_safe(scaled - clamped, normalize_safe(cube_p, Vec3::Y));
        (clamped + dir * r, dir)
    };

    for (normal, right, up) in faces {
        let mut grid = vec![0u32; (n + 1) * (n + 1)];
        for iy in 0..=n {
            let ty = iy as f32 / n as f32;
            let sy = ty * 2.0 - 1.0;
            for ix in 0..=n {
                let tx = ix as f32 / n as f32;
                let sx = tx * 2.0 - 1.0;
                let cp = normal + right * sx + up * sy;
                let (pos, nrm) = project(cp);
                let key = [
                    (pos.x * 1e4).round() as i64,
                    (pos.y * 1e4).round() as i64,
                    (pos.z * 1e4).round() as i64,
                ];
                let id = *vert_map.entry(key).or_insert_with(|| {
                    mesh.add_vertex(
                        EditVertex::new(pos)
                            .with_normal(nrm)
                            .with_uv(Vec2::new(tx, 1.0 - ty)),
                    )
                });
                grid[iy * (n + 1) + ix] = id;
            }
        }
        for iy in 0..n {
            for ix in 0..n {
                let a = grid[iy * (n + 1) + ix];
                let b = grid[iy * (n + 1) + ix + 1];
                let c = grid[(iy + 1) * (n + 1) + ix + 1];
                let d_idx = grid[(iy + 1) * (n + 1) + ix];
                if a != b && b != c && c != d_idx && d_idx != a {
                    mesh.add_face(EditFace::new(vec![a, b, c, d_idx]));
                }
            }
        }
    }
    Ok(mesh)
}

fn gen_ellipsoid(
    rx: f32,
    ry: f32,
    rz: f32,
    segments: u32,
    rings: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("rx", rx)?;
    check_pos("ry", ry)?;
    check_pos("rz", rz)?;
    let seg = segments.max(6) as usize;
    let rng = rings.max(4) as usize;
    budgets.check_vertices((rng + 1) * (seg + 1))?;
    budgets.check_triangles(rng * seg * 2)?;

    let mut mesh = EditableMesh::empty();
    let north = mesh.add_vertex(
        EditVertex::new(Vec3::new(0.0, ry, 0.0))
            .with_normal(Vec3::Y)
            .with_uv(Vec2::new(0.5, 0.0)),
    );
    let mut ring_verts = Vec::with_capacity(rng - 1);
    for r in 1..rng {
        let v = r as f32 / rng as f32;
        let phi = v * PI;
        let (sp, cp) = phi.sin_cos();
        let mut row = Vec::with_capacity(seg);
        for s in 0..seg {
            let u = s as f32 / seg as f32;
            let theta = u * TAU;
            let (st, ct) = theta.sin_cos();
            let pos = Vec3::new(rx * sp * ct, ry * cp, rz * sp * st);
            let nrm = normalize_safe(
                Vec3::new(pos.x / (rx * rx), pos.y / (ry * ry), pos.z / (rz * rz)),
                Vec3::Y,
            );
            row.push(
                mesh.add_vertex(
                    EditVertex::new(pos)
                        .with_normal(nrm)
                        .with_uv(Vec2::new(u, v)),
                ),
            );
        }
        ring_verts.push(row);
    }
    let south = mesh.add_vertex(
        EditVertex::new(Vec3::new(0.0, -ry, 0.0))
            .with_normal(Vec3::NEG_Y)
            .with_uv(Vec2::new(0.5, 1.0)),
    );

    // Top cap triangles (CCW outward: north -> next -> cur because theta advances from +X toward +Z).
    for s in 0..seg {
        let next = (s + 1) % seg;
        mesh.add_face(EditFace::new(vec![
            north,
            ring_verts[0][next],
            ring_verts[0][s],
        ]));
    }
    // Middle quad bands
    for r in 0..ring_verts.len().saturating_sub(1) {
        for s in 0..seg {
            let next = (s + 1) % seg;
            let a = ring_verts[r][s];
            let b = ring_verts[r][next];
            let c = ring_verts[r + 1][next];
            let d = ring_verts[r + 1][s];
            mesh.add_face(EditFace::new(vec![a, b, c, d]));
        }
    }
    // Bottom cap triangles
    let last = ring_verts.len() - 1;
    for s in 0..seg {
        let next = (s + 1) % seg;
        mesh.add_face(EditFace::new(vec![
            south,
            ring_verts[last][s],
            ring_verts[last][next],
        ]));
    }
    Ok(mesh)
}

fn gen_icosphere(
    radius: f32,
    subdivisions: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("radius", radius)?;
    if subdivisions > budgets.max_subdivision_level {
        return Err(BleshyError::budget_exceeded(
            format!("icosphere subdivisions {subdivisions} exceeds max_subdivision_level"),
            "lower subdivisions",
        ));
    }
    let expected_tris = 20usize.saturating_mul(4usize.saturating_pow(subdivisions));
    budgets.check_triangles(expected_tris)?;

    let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let mut dirs: Vec<Vec3> = vec![
        Vec3::new(-1.0, phi, 0.0),
        Vec3::new(1.0, phi, 0.0),
        Vec3::new(-1.0, -phi, 0.0),
        Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi),
        Vec3::new(0.0, 1.0, phi),
        Vec3::new(0.0, -1.0, -phi),
        Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0),
        Vec3::new(phi, 0.0, 1.0),
        Vec3::new(-phi, 0.0, -1.0),
        Vec3::new(-phi, 0.0, 1.0),
    ]
    .into_iter()
    .map(Vec3::normalize)
    .collect();

    let mut tris: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];

    for _ in 0..subdivisions {
        let mut cache: HashMap<(u32, u32), u32> = HashMap::new();
        let mut midpoint = |a: u32, b: u32, dirs: &mut Vec<Vec3>| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            *cache.entry(key).or_insert_with(|| {
                let mid = (dirs[a as usize] + dirs[b as usize]).normalize();
                let id = dirs.len() as u32;
                dirs.push(mid);
                id
            })
        };
        let mut next = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let ab = midpoint(a, b, &mut dirs);
            let bc = midpoint(b, c, &mut dirs);
            let ca = midpoint(c, a, &mut dirs);
            next.push([a, ab, ca]);
            next.push([b, bc, ab]);
            next.push([c, ca, bc]);
            next.push([ab, bc, ca]);
        }
        tris = next;
    }

    let mut mesh = EditableMesh::empty();
    for d in dirs {
        let u = d.z.atan2(d.x) / TAU + 0.5;
        let v = d.y.clamp(-1.0, 1.0).acos() / PI;
        mesh.add_vertex(
            EditVertex::new(d * radius)
                .with_normal(d)
                .with_uv(Vec2::new(u, v)),
        );
    }
    for [a, b, c] in tris {
        mesh.add_face(EditFace::new(vec![a, b, c]));
    }
    Ok(mesh)
}

fn gen_frustum(
    r_bottom: f32,
    r_top: f32,
    height: f32,
    segments: u32,
    capped: bool,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_non_neg("bottom_radius", r_bottom)?;
    check_non_neg("top_radius", r_top)?;
    if r_bottom + r_top <= 1e-6 {
        return Err(BleshyError::invalid_param(
            "radius",
            "at least one radius must be > 0",
        ));
    }
    check_pos("height", height)?;
    let seg = segments.max(3) as usize;
    budgets.check_triangles(seg * 4)?;

    let half_h = height * 0.5;
    let mut mesh = EditableMesh::empty();

    if r_top <= 1e-6 {
        // Pure cone
        let apex = mesh.add_vertex(
            EditVertex::new(Vec3::new(0.0, half_h, 0.0))
                .with_normal(Vec3::Y)
                .with_uv(Vec2::new(0.5, 0.0)),
        );
        let mut base_ring = Vec::with_capacity(seg);
        for s in 0..seg {
            let u = s as f32 / seg as f32;
            let (st, ct) = (u * TAU).sin_cos();
            let pos = Vec3::new(r_bottom * ct, -half_h, r_bottom * st);
            let nrm = normalize_safe(Vec3::new(ct * height, r_bottom, st * height), Vec3::X);
            base_ring.push(
                mesh.add_vertex(
                    EditVertex::new(pos)
                        .with_normal(nrm)
                        .with_uv(Vec2::new(u, 1.0)),
                ),
            );
        }
        for s in 0..seg {
            let next = (s + 1) % seg;
            mesh.add_face(EditFace::new(vec![apex, base_ring[next], base_ring[s]]));
        }
        if capped {
            let center = mesh.add_vertex(
                EditVertex::new(Vec3::new(0.0, -half_h, 0.0))
                    .with_normal(Vec3::NEG_Y)
                    .with_uv(Vec2::splat(0.5)),
            );
            for s in 0..seg {
                let next = (s + 1) % seg;
                mesh.add_face(EditFace::new(vec![center, base_ring[s], base_ring[next]]).flat());
            }
        }
        return Ok(mesh);
    }

    let mut bot_ring = Vec::with_capacity(seg);
    let mut top_ring = Vec::with_capacity(seg);
    let slope_y = (r_bottom - r_top) / height;
    for s in 0..seg {
        let u = s as f32 / seg as f32;
        let (st, ct) = (u * TAU).sin_cos();
        let nrm = normalize_safe(Vec3::new(ct, slope_y, st), Vec3::X);
        bot_ring.push(
            mesh.add_vertex(
                EditVertex::new(Vec3::new(r_bottom * ct, -half_h, r_bottom * st))
                    .with_normal(nrm)
                    .with_uv(Vec2::new(u, 1.0)),
            ),
        );
        top_ring.push(
            mesh.add_vertex(
                EditVertex::new(Vec3::new(r_top * ct, half_h, r_top * st))
                    .with_normal(nrm)
                    .with_uv(Vec2::new(u, 0.0)),
            ),
        );
    }

    for s in 0..seg {
        let next = (s + 1) % seg;
        // Outward CCW around +Y
        mesh.add_face(EditFace::new(vec![
            top_ring[s],
            top_ring[next],
            bot_ring[next],
            bot_ring[s],
        ]));
    }
    if capped {
        let top_c = mesh.add_vertex(
            EditVertex::new(Vec3::new(0.0, half_h, 0.0))
                .with_normal(Vec3::Y)
                .with_uv(Vec2::splat(0.5)),
        );
        let bot_c = mesh.add_vertex(
            EditVertex::new(Vec3::new(0.0, -half_h, 0.0))
                .with_normal(Vec3::NEG_Y)
                .with_uv(Vec2::splat(0.5)),
        );
        for s in 0..seg {
            let next = (s + 1) % seg;
            mesh.add_face(EditFace::new(vec![top_c, top_ring[next], top_ring[s]]).flat());
            if r_bottom > 1e-6 {
                mesh.add_face(EditFace::new(vec![bot_c, bot_ring[s], bot_ring[next]]).flat());
            }
        }
    }
    Ok(mesh)
}

fn gen_capsule(
    radius: f32,
    cylinder_height: f32,
    segments: u32,
    rings: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("radius", radius)?;
    check_non_neg("cylinder_height", cylinder_height)?;
    let seg = segments.max(6) as usize;
    let hemi = rings.max(3) as usize;
    let half_h = cylinder_height * 0.5;
    let mut profile = Vec::with_capacity(hemi * 2 + 2);
    // Bottom pole -> equator -> top pole
    for i in 0..=hemi {
        let a = -PI * 0.5 + (i as f32 / hemi as f32) * (PI * 0.5);
        profile.push([radius * a.cos(), -half_h + radius * a.sin()]);
    }
    for i in 0..=hemi {
        let a = (i as f32 / hemi as f32) * (PI * 0.5);
        profile.push([radius * a.cos(), half_h + radius * a.sin()]);
    }
    gen_lathe(&profile, seg as u32, false, budgets)
}

fn gen_torus(
    major_r: f32,
    minor_r: f32,
    major_seg: u32,
    minor_seg: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("major_radius", major_r)?;
    check_pos("minor_radius", minor_r)?;
    let maj = major_seg.max(6) as usize;
    let min = minor_seg.max(4) as usize;
    budgets.check_vertices(maj * min)?;
    budgets.check_triangles(maj * min * 2)?;

    let mut mesh = EditableMesh::empty();
    for i in 0..maj {
        let u = i as f32 / maj as f32;
        let (su, cu) = (u * TAU).sin_cos();
        for j in 0..min {
            let v = j as f32 / min as f32;
            let (sv, cv) = (v * TAU).sin_cos();
            let r = major_r + minor_r * cv;
            let pos = Vec3::new(r * cu, minor_r * sv, r * su);
            let nrm = Vec3::new(cv * cu, sv, cv * su).normalize();
            mesh.add_vertex(
                EditVertex::new(pos)
                    .with_normal(nrm)
                    .with_uv(Vec2::new(u, v)),
            );
        }
    }
    for i in 0..maj {
        let ni = (i + 1) % maj;
        for j in 0..min {
            let nj = (j + 1) % min;
            let a = (i * min + j) as u32;
            let b = (ni * min + j) as u32;
            let c = (ni * min + nj) as u32;
            let d = (i * min + nj) as u32;
            mesh.add_face(EditFace::new(vec![a, d, c, b]));
        }
    }
    Ok(mesh)
}

fn gen_tube(
    outer_r: f32,
    inner_r: f32,
    height: f32,
    segments: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("outer_radius", outer_r)?;
    check_pos("inner_radius", inner_r)?;
    if inner_r >= outer_r {
        return Err(BleshyError::invalid_param(
            "inner_radius",
            "inner_radius must be < outer_radius",
        ));
    }
    check_pos("height", height)?;
    let hh = height * 0.5;
    let profile = vec![[inner_r, -hh], [outer_r, -hh], [outer_r, hh], [inner_r, hh]];
    gen_lathe(&profile, segments.max(6), true, budgets)
}

fn gen_ring(
    outer_r: f32,
    inner_r: f32,
    segments: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("outer_radius", outer_r)?;
    check_pos("inner_radius", inner_r)?;
    if inner_r >= outer_r {
        return Err(BleshyError::invalid_param(
            "inner_radius",
            "inner_radius must be < outer_radius",
        ));
    }
    let seg = segments.max(6) as usize;
    budgets.check_triangles(seg * 2)?;
    let mut mesh = EditableMesh::empty();
    for s in 0..seg {
        let a = (s as f32 / seg as f32) * TAU;
        let (sa, ca) = a.sin_cos();
        mesh.add_vertex(
            EditVertex::new(Vec3::new(inner_r * ca, 0.0, inner_r * sa))
                .with_normal(Vec3::Y)
                .with_uv(Vec2::new(
                    0.5 + 0.5 * (inner_r / outer_r) * ca,
                    0.5 + 0.5 * (inner_r / outer_r) * sa,
                )),
        );
        mesh.add_vertex(
            EditVertex::new(Vec3::new(outer_r * ca, 0.0, outer_r * sa))
                .with_normal(Vec3::Y)
                .with_uv(Vec2::new(0.5 + 0.5 * ca, 0.5 + 0.5 * sa)),
        );
    }
    for s in 0..seg {
        let ns = (s + 1) % seg;
        let i0 = (s * 2) as u32;
        let o0 = i0 + 1;
        let i1 = (ns * 2) as u32;
        let o1 = i1 + 1;
        mesh.add_face(EditFace::new(vec![i0, i1, o1, o0]).flat());
    }
    Ok(mesh)
}

fn gen_disk(radius: f32, segments: u32, budgets: &ResourceBudgets) -> BleshyResult<EditableMesh> {
    check_pos("radius", radius)?;
    let seg = segments.max(6) as usize;
    budgets.check_triangles(seg)?;
    let mut mesh = EditableMesh::empty();
    let center = mesh.add_vertex(
        EditVertex::new(Vec3::ZERO)
            .with_normal(Vec3::Y)
            .with_uv(Vec2::splat(0.5)),
    );
    let mut ring = Vec::with_capacity(seg);
    for s in 0..seg {
        let a = (s as f32 / seg as f32) * TAU;
        let (sa, ca) = a.sin_cos();
        ring.push(
            mesh.add_vertex(
                EditVertex::new(Vec3::new(radius * ca, 0.0, radius * sa))
                    .with_normal(Vec3::Y)
                    .with_uv(Vec2::new(0.5 + 0.5 * ca, 0.5 + 0.5 * sa)),
            ),
        );
    }
    for s in 0..seg {
        let ns = (s + 1) % seg;
        mesh.add_face(EditFace::new(vec![center, ring[ns], ring[s]]).flat());
    }
    Ok(mesh)
}

fn gen_pyramid(w: f32, d: f32, h: f32) -> BleshyResult<EditableMesh> {
    check_pos("width", w)?;
    check_pos("depth", d)?;
    check_pos("height", h)?;
    let (hx, hz, hy) = (w * 0.5, d * 0.5, h * 0.5);
    let mut mesh = EditableMesh::empty();
    let b0 = mesh.add_vertex(EditVertex::new(Vec3::new(-hx, -hy, hz)).with_uv(Vec2::new(0.0, 1.0)));
    let b1 = mesh.add_vertex(EditVertex::new(Vec3::new(hx, -hy, hz)).with_uv(Vec2::new(1.0, 1.0)));
    let b2 = mesh.add_vertex(EditVertex::new(Vec3::new(hx, -hy, -hz)).with_uv(Vec2::new(1.0, 0.0)));
    let b3 =
        mesh.add_vertex(EditVertex::new(Vec3::new(-hx, -hy, -hz)).with_uv(Vec2::new(0.0, 0.0)));
    let apex =
        mesh.add_vertex(EditVertex::new(Vec3::new(0.0, hy, 0.0)).with_uv(Vec2::new(0.5, 0.5)));

    mesh.add_face(EditFace::new(vec![b0, b3, b2, b1]).flat()); // bottom (-Y)
    mesh.add_face(EditFace::new(vec![b0, b1, apex]).flat());
    mesh.add_face(EditFace::new(vec![b1, b2, apex]).flat());
    mesh.add_face(EditFace::new(vec![b2, b3, apex]).flat());
    mesh.add_face(EditFace::new(vec![b3, b0, apex]).flat());
    Ok(mesh)
}

/// Revolve a 2D `[radius, y]` profile around the `+Y` axis.
fn gen_lathe(
    profile: &[[f32; 2]],
    segments: u32,
    closed: bool,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if profile.len() < 2 {
        return Err(BleshyError::invalid_param(
            "profile",
            "lathe profile requires at least 2 [radius, y] points",
        ));
    }
    let seg = segments.max(6) as usize;
    let p_len = profile.len();
    budgets.check_vertices(p_len * seg)?;
    budgets.check_triangles(p_len * seg * 2)?;

    let mut mesh = EditableMesh::empty();
    enum Ring {
        Pole(u32),
        Loop(Vec<u32>),
    }
    let mut rings = Vec::with_capacity(p_len);
    for (pi, &[r, y]) in profile.iter().enumerate() {
        let v = pi as f32 / (p_len - 1).max(1) as f32;
        if r.abs() < 1e-5 {
            let id =
                mesh.add_vertex(EditVertex::new(Vec3::new(0.0, y, 0.0)).with_uv(Vec2::new(0.5, v)));
            rings.push(Ring::Pole(id));
        } else {
            let mut row = Vec::with_capacity(seg);
            for s in 0..seg {
                let u = s as f32 / seg as f32;
                let (st, ct) = (u * TAU).sin_cos();
                row.push(mesh.add_vertex(
                    EditVertex::new(Vec3::new(r * ct, y, r * st)).with_uv(Vec2::new(u, v)),
                ));
            }
            rings.push(Ring::Loop(row));
        }
    }

    let step_count = if closed { p_len } else { p_len - 1 };
    for pi in 0..step_count {
        let ni = (pi + 1) % p_len;
        match (&rings[pi], &rings[ni]) {
            (Ring::Pole(p), Ring::Loop(r)) => {
                for s in 0..seg {
                    let ns = (s + 1) % seg;
                    mesh.add_face(EditFace::new(vec![*p, r[s], r[ns]]));
                }
            }
            (Ring::Loop(r), Ring::Pole(p)) => {
                for s in 0..seg {
                    let ns = (s + 1) % seg;
                    mesh.add_face(EditFace::new(vec![*p, r[ns], r[s]]));
                }
            }
            (Ring::Loop(r0), Ring::Loop(r1)) => {
                for s in 0..seg {
                    let ns = (s + 1) % seg;
                    // Outward CCW when profile ascends in +Y around +Y axis.
                    mesh.add_face(EditFace::new(vec![r0[s], r1[s], r1[ns], r0[ns]]));
                }
            }
            (Ring::Pole(_), Ring::Pole(_)) => {}
        }
    }
    Ok(mesh)
}

fn signed_pow(x: f32, e: f32) -> f32 {
    x.signum() * x.abs().powf(e)
}

fn gen_superellipsoid(
    rx: f32,
    ry: f32,
    rz: f32,
    e1: f32,
    e2: f32,
    segments: u32,
    rings: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    check_pos("rx", rx)?;
    check_pos("ry", ry)?;
    check_pos("rz", rz)?;
    let e1 = e1.clamp(0.1, 4.0);
    let e2 = e2.clamp(0.1, 4.0);
    let seg = segments.max(8) as usize;
    let rng = rings.max(6) as usize;
    budgets.check_vertices((rng + 1) * (seg + 1))?;
    budgets.check_triangles(rng * seg * 2)?;

    let mut mesh = EditableMesh::empty();
    let north =
        mesh.add_vertex(EditVertex::new(Vec3::new(0.0, ry, 0.0)).with_uv(Vec2::new(0.5, 0.0)));
    let mut ring_verts = Vec::with_capacity(rng - 1);
    for r in 1..rng {
        let v = r as f32 / rng as f32;
        let eta = PI * 0.5 - v * PI; // +pi/2 to -pi/2
        let (se, ce) = eta.sin_cos();
        let c_e1 = signed_pow(ce, e1);
        let s_e1 = signed_pow(se, e1);
        let mut row = Vec::with_capacity(seg);
        for s in 0..seg {
            let u = s as f32 / seg as f32;
            let omega = u * TAU - PI;
            let (so, co) = omega.sin_cos();
            let pos = Vec3::new(
                rx * c_e1 * signed_pow(co, e2),
                ry * s_e1,
                rz * c_e1 * signed_pow(so, e2),
            );
            row.push(mesh.add_vertex(EditVertex::new(pos).with_uv(Vec2::new(u, v))));
        }
        ring_verts.push(row);
    }
    let south =
        mesh.add_vertex(EditVertex::new(Vec3::new(0.0, -ry, 0.0)).with_uv(Vec2::new(0.5, 1.0)));

    for s in 0..seg {
        let ns = (s + 1) % seg;
        mesh.add_face(EditFace::new(vec![
            north,
            ring_verts[0][ns],
            ring_verts[0][s],
        ]));
    }
    for r in 0..ring_verts.len().saturating_sub(1) {
        for s in 0..seg {
            let ns = (s + 1) % seg;
            mesh.add_face(EditFace::new(vec![
                ring_verts[r][s],
                ring_verts[r][ns],
                ring_verts[r + 1][ns],
                ring_verts[r + 1][s],
            ]));
        }
    }
    let last = ring_verts.len() - 1;
    for s in 0..seg {
        let ns = (s + 1) % seg;
        mesh.add_face(EditFace::new(vec![
            south,
            ring_verts[last][s],
            ring_verts[last][ns],
        ]));
    }
    Ok(mesh)
}
