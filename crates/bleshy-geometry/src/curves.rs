//! Curves (Polyline, Cubic Bézier, Catmull-Rom, Clamped B-Spline), arc-length & adaptive
//! curvature sampling, twist-free Rotation-Minimizing Frames (RMF), and surface generators
//! (profile sweep, loft, revolve, 2D polygon extrusion with holes, parametric patch, tube, ribbon).

use bleshy_core::{BleshyError, BleshyResult, ResourceBudgets};
use bleshy_math::{Vec2, Vec3, normalize_safe, orthonormal_basis};
use bleshy_mesh::{EditFace, EditVertex, EditableMesh};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Curve family supported by Bleshy's parametric modeling engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Curve3D {
    Polyline {
        points: Vec<Vec3>,
        closed: bool,
    },
    BezierCubic {
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
    },
    CatmullRom {
        points: Vec<Vec3>,
        closed: bool,
        tension: f32,
    },
    BSpline {
        control_points: Vec<Vec3>,
        degree: usize,
    },
}

/// Oriented orthonormal frame along a 3D space curve (computed via double-reflection RMF).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveFrame {
    pub position: Vec3,
    pub tangent: Vec3,
    pub normal: Vec3,
    pub binormal: Vec3,
    pub t: f32,
}

impl Curve3D {
    /// Evaluate position at normalized parameter `t ∈ [0, 1]`.
    #[must_use]
    pub fn evaluate(&self, t: f32) -> Vec3 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Polyline { points, closed } => {
                if points.is_empty() {
                    return Vec3::ZERO;
                }
                if points.len() == 1 {
                    return points[0];
                }
                let segs = if *closed {
                    points.len()
                } else {
                    points.len() - 1
                };
                let u = t * segs as f32;
                let idx = (u.floor() as usize).min(segs - 1);
                let frac = u - idx as f32;
                let a = points[idx % points.len()];
                let b = points[(idx + 1) % points.len()];
                a.lerp(b, frac)
            }
            Self::BezierCubic { p0, p1, p2, p3 } => {
                let u = 1.0 - t;
                *p0 * (u * u * u)
                    + *p1 * (3.0 * u * u * t)
                    + *p2 * (3.0 * u * t * t)
                    + *p3 * (t * t * t)
            }
            Self::CatmullRom {
                points,
                closed,
                tension,
            } => {
                let n = points.len();
                if n == 0 {
                    return Vec3::ZERO;
                }
                if n == 1 {
                    return points[0];
                }
                let segs = if *closed { n } else { n - 1 };
                let u = t * segs as f32;
                let i = (u.floor() as usize).min(segs - 1);
                let f = u - i as f32;
                let get = |k: isize| -> Vec3 {
                    if *closed {
                        points[k.rem_euclid(n as isize) as usize]
                    } else {
                        points[k.clamp(0, n as isize - 1) as usize]
                    }
                };
                let p0 = get(i as isize - 1);
                let p1 = get(i as isize);
                let p2 = get(i as isize + 1);
                let p3 = get(i as isize + 2);
                let s = (1.0 - tension.clamp(0.0, 1.0)) * 0.5;
                let m1 = (p2 - p0) * s;
                let m2 = (p3 - p1) * s;
                let f2 = f * f;
                let f3 = f2 * f;
                p1 * (2.0 * f3 - 3.0 * f2 + 1.0)
                    + m1 * (f3 - 2.0 * f2 + f)
                    + p2 * (-2.0 * f3 + 3.0 * f2)
                    + m2 * (f3 - f2)
            }
            Self::BSpline {
                control_points,
                degree,
            } => {
                let n = control_points.len();
                if n == 0 {
                    return Vec3::ZERO;
                }
                let p = (*degree).clamp(1, n.saturating_sub(1).max(1));
                if n <= 1 {
                    return control_points[0];
                }
                // Clamped uniform knot vector of length n + p + 1.
                let m = n + p;
                let mut knots = vec![0.0_f32; m + 1];
                let inner = n - p;
                for (k, slot) in knots.iter_mut().enumerate() {
                    if k <= p {
                        *slot = 0.0;
                    } else if k >= n {
                        *slot = 1.0;
                    } else {
                        *slot = (k - p) as f32 / inner as f32;
                    }
                }
                if t >= 1.0 {
                    return *control_points.last().unwrap();
                }
                // Cox-de Boor evaluation.
                let mut span = p;
                while span + 1 < n && knots[span + 1] <= t {
                    span += 1;
                }
                let mut d: Vec<Vec3> = (0..=p).map(|j| control_points[span + j - p]).collect();
                for r in 1..=p {
                    for j in (r..=p).rev() {
                        let ki = span + j - p;
                        let denom = knots[ki + p + 1 - r] - knots[ki];
                        let alpha = if denom.abs() > 1e-8 {
                            (t - knots[ki]) / denom
                        } else {
                            0.0
                        };
                        d[j] = d[j - 1].lerp(d[j], alpha);
                    }
                }
                d[p]
            }
        }
    }

    #[must_use]
    pub fn tangent(&self, t: f32) -> Vec3 {
        let eps = 1e-4;
        let t0 = (t - eps).max(0.0);
        let t1 = (t + eps).min(1.0);
        normalize_safe(self.evaluate(t1) - self.evaluate(t0), Vec3::X)
    }

    /// Adaptive curvature-aware sampling subdividing segments whose midpoint deviates
    /// from the chord by more than `tolerance` (capped by `max_samples`).
    #[must_use]
    pub fn sample_adaptive(
        &self,
        tolerance: f32,
        min_samples: usize,
        max_samples: usize,
    ) -> Vec<f32> {
        let min_s = min_samples.max(2);
        let max_s = max_samples.max(min_s);
        let mut ts: Vec<f32> = (0..min_s).map(|i| i as f32 / (min_s - 1) as f32).collect();
        let tol_sq = tolerance.max(1e-5).powi(2);

        let mut i = 0usize;
        while i + 1 < ts.len() && ts.len() < max_s {
            let t0 = ts[i];
            let t1 = ts[i + 1];
            let tm = 0.5 * (t0 + t1);
            let p0 = self.evaluate(t0);
            let p1 = self.evaluate(t1);
            let pm = self.evaluate(tm);
            let mid = (p0 + p1) * 0.5;
            if (pm - mid).length_squared() > tol_sq && (t1 - t0) > 1e-4 {
                ts.insert(i + 1, tm);
            } else {
                i += 1;
            }
        }
        ts
    }

    /// Approximate arc length via piecewise chord summation.
    #[must_use]
    pub fn arc_length(&self, steps: usize) -> f32 {
        let n = steps.max(4);
        let mut prev = self.evaluate(0.0);
        let mut len = 0.0_f32;
        for i in 1..=n {
            let cur = self.evaluate(i as f32 / n as f32);
            len += (cur - prev).length();
            prev = cur;
        }
        len
    }
}

/// Compute twist-free Rotation-Minimizing Frames (Wang et al. double reflection method).
#[must_use]
pub fn rotation_minimizing_frames(curve: &Curve3D, ts: &[f32]) -> Vec<CurveFrame> {
    if ts.is_empty() {
        return Vec::new();
    }
    let mut frames = Vec::with_capacity(ts.len());
    let p0 = curve.evaluate(ts[0]);
    let t0 = curve.tangent(ts[0]);
    let (n0, b0) = orthonormal_basis(t0);
    frames.push(CurveFrame {
        position: p0,
        tangent: t0,
        normal: n0,
        binormal: b0,
        t: ts[0],
    });

    for &t in &ts[1..] {
        let prev = *frames.last().unwrap();
        let pos = curve.evaluate(t);
        let tan = curve.tangent(t);
        let v1 = pos - prev.position;
        let c1 = v1.length_squared();
        let (r_l, t_l) = if c1 > 1e-10 {
            let r_l = prev.normal - v1 * (2.0 / c1 * v1.dot(prev.normal));
            let t_l = prev.tangent - v1 * (2.0 / c1 * v1.dot(prev.tangent));
            (r_l, t_l)
        } else {
            (prev.normal, prev.tangent)
        };
        let v2 = tan - t_l;
        let c2 = v2.length_squared();
        let next_n = if c2 > 1e-10 {
            normalize_safe(r_l - v2 * (2.0 / c2 * v2.dot(r_l)), prev.normal)
        } else {
            normalize_safe(r_l - tan * tan.dot(r_l), prev.normal)
        };
        let next_b = normalize_safe(tan.cross(next_n), prev.binormal);
        frames.push(CurveFrame {
            position: pos,
            tangent: tan,
            normal: next_n,
            binormal: next_b,
            t,
        });
    }
    frames
}

/// Sweep a 2D closed or open cross-section profile along `curve` using twist-free RMF frames.
pub fn sweep_profile(
    curve: &Curve3D,
    profile_2d: &[Vec2],
    tolerance: f32,
    closed_profile: bool,
    cap_ends: bool,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if profile_2d.len() < 2 {
        return Err(BleshyError::invalid_param(
            "profile_2d",
            "profile needs >= 2 points",
        ));
    }
    let ts = curve.sample_adaptive(tolerance, 8, 256);
    let frames = rotation_minimizing_frames(curve, &ts);
    let pcount = profile_2d.len();
    budgets.check_vertices(frames.len() * pcount)?;
    budgets.check_triangles(frames.len() * pcount * 2)?;

    let mut mesh = EditableMesh::empty();
    let mut rings = Vec::with_capacity(frames.len());
    for (fi, frame) in frames.iter().enumerate() {
        let v = fi as f32 / (frames.len() - 1).max(1) as f32;
        let mut ring = Vec::with_capacity(pcount);
        for (pi, &pt) in profile_2d.iter().enumerate() {
            let u = pi as f32 / pcount as f32;
            let world = frame.position + frame.normal * pt.x + frame.binormal * pt.y;
            ring.push(mesh.add_vertex(EditVertex::new(world).with_uv(Vec2::new(u, v))));
        }
        rings.push(ring);
    }

    let segs = if closed_profile { pcount } else { pcount - 1 };
    for r in 0..rings.len().saturating_sub(1) {
        for s in 0..segs {
            let ns = (s + 1) % pcount;
            mesh.add_face(EditFace::new(vec![
                rings[r][s],
                rings[r][ns],
                rings[r + 1][ns],
                rings[r + 1][s],
            ]));
        }
    }

    if cap_ends && closed_profile && pcount >= 3 && rings.len() >= 2 {
        let mut start_cap = rings[0].clone();
        start_cap.reverse();
        mesh.add_face(EditFace::new(start_cap).flat());
        mesh.add_face(EditFace::new(rings.last().unwrap().clone()).flat());
    }
    Ok(mesh)
}

/// Generate tubular geometry of radius `radius` along `curve`.
pub fn tube_along_curve(
    curve: &Curve3D,
    radius: f32,
    radial_segments: u32,
    tolerance: f32,
    cap_ends: bool,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(BleshyError::invalid_param(
            "radius",
            "tube radius must be > 0",
        ));
    }
    let seg = radial_segments.max(4) as usize;
    let profile: Vec<Vec2> = (0..seg)
        .map(|i| {
            let a = (i as f32 / seg as f32) * TAU;
            Vec2::new(radius * a.cos(), radius * a.sin())
        })
        .collect();
    sweep_profile(curve, &profile, tolerance, true, cap_ends, budgets)
}

/// Generate a flat ribbon strip of `width` following `curve` RMF frames.
pub fn ribbon_along_curve(
    curve: &Curve3D,
    width: f32,
    tolerance: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let hw = width * 0.5;
    sweep_profile(
        curve,
        &[Vec2::new(-hw, 0.0), Vec2::new(hw, 0.0)],
        tolerance,
        false,
        false,
        budgets,
    )
}

/// Loft a smooth surface across an ordered sequence of 3D profile rings (equal vertex count).
pub fn loft_profiles(
    profiles: &[Vec<Vec3>],
    closed_ring: bool,
    cap_ends: bool,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if profiles.len() < 2 {
        return Err(BleshyError::invalid_param(
            "profiles",
            "loft requires >= 2 profiles",
        ));
    }
    let pcount = profiles[0].len();
    if pcount < 2 || profiles.iter().any(|p| p.len() != pcount) {
        return Err(BleshyError::invalid_param(
            "profiles",
            "all loft profiles must share identical vertex count >= 2",
        ));
    }
    budgets.check_vertices(profiles.len() * pcount)?;
    budgets.check_triangles(profiles.len() * pcount * 2)?;

    let mut mesh = EditableMesh::empty();
    let mut rings = Vec::with_capacity(profiles.len());
    for (ri, prof) in profiles.iter().enumerate() {
        let v = ri as f32 / (profiles.len() - 1) as f32;
        let mut ring = Vec::with_capacity(pcount);
        for (pi, &pos) in prof.iter().enumerate() {
            let u = pi as f32 / pcount as f32;
            ring.push(mesh.add_vertex(EditVertex::new(pos).with_uv(Vec2::new(u, v))));
        }
        rings.push(ring);
    }
    let segs = if closed_ring { pcount } else { pcount - 1 };
    for r in 0..rings.len() - 1 {
        for s in 0..segs {
            let ns = (s + 1) % pcount;
            mesh.add_face(EditFace::new(vec![
                rings[r][s],
                rings[r][ns],
                rings[r + 1][ns],
                rings[r + 1][s],
            ]));
        }
    }
    if cap_ends && closed_ring && pcount >= 3 {
        let mut first = rings[0].clone();
        first.reverse();
        mesh.add_face(EditFace::new(first).flat());
        mesh.add_face(EditFace::new(rings.last().unwrap().clone()).flat());
    }
    Ok(mesh)
}

/// Revolve a 2D `[radius, y]` profile around `+Y` by `angle_deg` (`360.0` for full closed revolution).
pub fn revolve_profile(
    profile: &[[f32; 2]],
    segments: u32,
    angle_deg: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if profile.len() < 2 {
        return Err(BleshyError::invalid_param(
            "profile",
            "revolve needs >= 2 points",
        ));
    }
    let seg = segments.max(3) as usize;
    let full = angle_deg.abs() >= 359.99;
    let cols = if full { seg } else { seg + 1 };
    budgets.check_vertices(profile.len() * cols)?;
    budgets.check_triangles(profile.len() * seg * 2)?;

    let mut mesh = EditableMesh::empty();
    let total_rad = angle_deg.clamp(-360.0, 360.0).to_radians();
    let mut grid = Vec::with_capacity(profile.len());
    for (pi, &[r, y]) in profile.iter().enumerate() {
        let v = pi as f32 / (profile.len() - 1) as f32;
        let mut row = Vec::with_capacity(cols);
        for s in 0..cols {
            let u = s as f32 / seg as f32;
            let (st, ct) = (u * total_rad).sin_cos();
            row.push(mesh.add_vertex(
                EditVertex::new(Vec3::new(r * ct, y, r * st)).with_uv(Vec2::new(u, v)),
            ));
        }
        grid.push(row);
    }
    for pi in 0..profile.len() - 1 {
        for s in 0..seg {
            let ns = if full { (s + 1) % seg } else { s + 1 };
            mesh.add_face(EditFace::new(vec![
                grid[pi][s],
                grid[pi][ns],
                grid[pi + 1][ns],
                grid[pi + 1][s],
            ]));
        }
    }
    Ok(mesh)
}

/// Extrude a 2D outer polygon (with optional inner holes) along `+Y` by `height` using `earcutr`.
pub fn extrude_polygon_2d(
    outer: &[Vec2],
    holes: &[Vec<Vec2>],
    height: f32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if outer.len() < 3 || !height.is_finite() || height <= 0.0 {
        return Err(BleshyError::invalid_param(
            "outer/height",
            "extrude requires >= 3 outer vertices and height > 0",
        ));
    }
    let total_pts: usize = outer.len() + holes.iter().map(Vec::len).sum::<usize>();
    budgets.check_vertices(total_pts * 2)?;

    let mut flat = Vec::with_capacity(total_pts * 2);
    let mut hole_indices = Vec::with_capacity(holes.len());
    let mut loops: Vec<&[Vec2]> = Vec::with_capacity(1 + holes.len());
    loops.push(outer);
    for p in outer {
        flat.push(p.x as f64);
        flat.push(p.y as f64);
    }
    for hole in holes {
        if hole.len() < 3 {
            continue;
        }
        hole_indices.push(flat.len() / 2);
        loops.push(hole);
        for p in hole {
            flat.push(p.x as f64);
            flat.push(p.y as f64);
        }
    }

    let tris = earcutr::earcut(&flat, &hole_indices, 2).map_err(|_| {
        BleshyError::invalid_param("outer", "failed to triangulate 2D extrusion polygon")
    })?;
    let mut mesh = EditableMesh::empty();
    let half_h = height * 0.5;
    let mut min_xy = Vec2::splat(f32::INFINITY);
    let mut max_xy = Vec2::splat(f32::NEG_INFINITY);
    for l in &loops {
        for &p in *l {
            min_xy = min_xy.min(p);
            max_xy = max_xy.max(p);
        }
    }
    let span = (max_xy - min_xy).max(Vec2::splat(1e-4));

    // Bottom vertices [0..total_pts], Top vertices [total_pts..2*total_pts]
    for l in &loops {
        for &p in *l {
            let uv = (p - min_xy) / span;
            mesh.add_vertex(EditVertex::new(Vec3::new(p.x, -half_h, p.y)).with_uv(uv));
        }
    }
    for l in &loops {
        for &p in *l {
            let uv = (p - min_xy) / span;
            mesh.add_vertex(EditVertex::new(Vec3::new(p.x, half_h, p.y)).with_uv(uv));
        }
    }

    // Determine winding of top cap (+Y outward)
    let off = total_pts as u32;
    for tri in tris.chunks_exact(3) {
        let (a, b, c) = (tri[0] as u32, tri[1] as u32, tri[2] as u32);
        let pa = mesh.vertices[(a + off) as usize].position;
        let pb = mesh.vertices[(b + off) as usize].position;
        let pc = mesh.vertices[(c + off) as usize].position;
        if (pb - pa).cross(pc - pa).y >= 0.0 {
            mesh.add_face(EditFace::new(vec![a + off, b + off, c + off]).flat());
            mesh.add_face(EditFace::new(vec![a, c, b]).flat());
        } else {
            mesh.add_face(EditFace::new(vec![a + off, c + off, b + off]).flat());
            mesh.add_face(EditFace::new(vec![a, b, c]).flat());
        }
    }

    // Side walls around outer loop & holes
    let mut base = 0u32;
    for (li, l) in loops.iter().enumerate() {
        let k = l.len() as u32;
        // Signed 2D area to ensure outward normals on outer vs inner hole walls
        let mut area2 = 0.0_f32;
        for i in 0..l.len() {
            let p0 = l[i];
            let p1 = l[(i + 1) % l.len()];
            area2 += p0.x * p1.y - p1.x * p0.y;
        }
        let flip = (li == 0 && area2 < 0.0) || (li > 0 && area2 > 0.0);
        for i in 0..k {
            let j = (i + 1) % k;
            let b0 = base + i;
            let b1 = base + j;
            let t0 = b0 + off;
            let t1 = b1 + off;
            if flip {
                mesh.add_face(EditFace::new(vec![b0, b1, t1, t0]).flat());
            } else {
                mesh.add_face(EditFace::new(vec![b0, t0, t1, b1]).flat());
            }
        }
        base += k;
    }
    Ok(mesh)
}

/// Evaluate a parametric bicubic Bézier surface patch from a 4×4 control point grid.
pub fn parametric_patch(
    control_grid: &[[Vec3; 4]; 4],
    seg_u: u32,
    seg_v: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let su = seg_u.max(2) as usize;
    let sv = seg_v.max(2) as usize;
    budgets.check_vertices((su + 1) * (sv + 1))?;
    budgets.check_triangles(su * sv * 2)?;

    let bernstein = |t: f32| -> [f32; 4] {
        let u = 1.0 - t;
        [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t]
    };

    let mut mesh = EditableMesh::empty();
    for iv in 0..=sv {
        let v = iv as f32 / sv as f32;
        let bv = bernstein(v);
        for iu in 0..=su {
            let u = iu as f32 / su as f32;
            let bu = bernstein(u);
            let mut p = Vec3::ZERO;
            for j in 0..4 {
                for i in 0..4 {
                    p += control_grid[j][i] * (bu[i] * bv[j]);
                }
            }
            mesh.add_vertex(EditVertex::new(p).with_uv(Vec2::new(u, v)));
        }
    }
    let stride = (su + 1) as u32;
    for iv in 0..sv as u32 {
        for iu in 0..su as u32 {
            let a = iv * stride + iu;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            mesh.add_face(EditFace::new(vec![a, b, c, d]));
        }
    }
    Ok(mesh)
}
