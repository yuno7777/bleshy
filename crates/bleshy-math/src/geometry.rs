//! Triangle geometry utilities, barycentric coordinates, closest-point projection, and interpolation.

use crate::precision::{EPSILON_F32, normalize_safe};
use glam::Vec3;

/// Compute barycentric coordinates `(w, u, v)` of point `p` with respect to triangle `(a, b, c)`
/// such that `p ≈ w*a + u*b + v*c` and `w + u + v = 1`.
#[must_use]
pub fn barycentric_coords(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let v0 = b - a;
    let v1 = c - a;
    let v2 = p - a;
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() < 1e-12 {
        return Vec3::new(1.0, 0.0, 0.0);
    }
    let inv = 1.0 / denom;
    let u = (d11 * d20 - d01 * d21) * inv;
    let v = (d00 * d21 - d01 * d20) * inv;
    let w = 1.0 - u - v;
    Vec3::new(w, u, v)
}

/// Exact closest point on triangle `(a, b, c)` to query point `p` (Ericson Voronoi region test).
/// Returns `(closest_point, barycentric_coords)`.
#[must_use]
pub fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, Vec3) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Vec3::new(1.0, 0.0, 0.0));
    }

    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Vec3::new(0.0, 1.0, 0.0));
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, Vec3::new(1.0 - v, v, 0.0));
    }

    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Vec3::new(0.0, 0.0, 1.0));
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, Vec3::new(1.0 - w, 0.0, w));
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, Vec3::new(0.0, 1.0 - w, w));
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let u = (1.0 - v - w).max(0.0);
    (a + ab * v + ac * w, Vec3::new(u, v, w))
}

/// Area of a 3D triangle.
#[inline]
#[must_use]
pub fn triangle_area(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    0.5 * (b - a).cross(c - a).length()
}

/// Unit face normal of CCW triangle `(a, b, c)`.
#[inline]
#[must_use]
pub fn triangle_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    normalize_safe((b - a).cross(c - a), Vec3::Y)
}

/// Triangle aspect ratio: `longest_edge / (2 * inradius)` normalized so equilateral = 1.0.
/// Returns `f32::INFINITY` for degenerate zero-area triangles.
#[must_use]
pub fn triangle_aspect_ratio(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let e0 = (b - a).length();
    let e1 = (c - b).length();
    let e2 = (a - c).length();
    let max_e = e0.max(e1).max(e2);
    let area = triangle_area(a, b, c);
    if area < EPSILON_F32 * 1e-3 || max_e < EPSILON_F32 {
        return f32::INFINITY;
    }
    let semi = 0.5 * (e0 + e1 + e2);
    let inradius = area / semi;
    // For equilateral triangle: max_e / (2 * sqrt(3) * inradius) == 1.0
    max_e / (2.0 * 3.0_f32.sqrt() * inradius)
}

/// Linear interpolation.
#[inline]
#[must_use]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Hermite smoothstep on `[edge0, edge1]`.
#[inline]
#[must_use]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < EPSILON_F32 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Remap scalar from `[in_min, in_max]` to `[out_min, out_max]` (unclamped if `clamp` is false).
#[inline]
#[must_use]
pub fn remap(value: f32, in_min: f32, in_max: f32, out_min: f32, out_max: f32, clamp: bool) -> f32 {
    let span = in_max - in_min;
    if span.abs() < EPSILON_F32 {
        return out_min;
    }
    let mut t = (value - in_min) / span;
    if clamp {
        t = t.clamp(0.0, 1.0);
    }
    lerp(out_min, out_max, t)
}
