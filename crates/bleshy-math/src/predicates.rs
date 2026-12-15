//! Exact adaptive-precision geometric predicates wrapping Shewchuk's `robust` crate.

use glam::{DVec2, DVec3};
use robust::{Coord, Coord3D};

#[inline]
fn c2(p: DVec2) -> Coord<f64> {
    Coord { x: p.x, y: p.y }
}

#[inline]
fn c3(p: DVec3) -> Coord3D<f64> {
    Coord3D {
        x: p.x,
        y: p.y,
        z: p.z,
    }
}

/// Exact 2D orientation predicate.
/// Positive if `(a, b, c)` are CCW, negative if CW, zero if collinear.
#[inline]
#[must_use]
pub fn orient_2d(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    robust::orient2d(c2(a), c2(b), c2(c))
}

/// Exact 3D orientation predicate.
/// Negative if `d` lies above the CCW plane `(a, b, c)` (standard Shewchuk sign convention),
/// positive if below, zero if coplanar.
#[inline]
#[must_use]
pub fn orient_3d(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    robust::orient3d(c3(a), c3(b), c3(c), c3(d))
}

/// Exact 2D incircle predicate.
#[inline]
#[must_use]
pub fn incircle_2d(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> f64 {
    robust::incircle(c2(a), c2(b), c2(c), c2(d))
}

/// Exact 3D insphere predicate.
#[inline]
#[must_use]
pub fn insphere_3d(a: DVec3, b: DVec3, c: DVec3, d: DVec3, e: DVec3) -> f64 {
    robust::insphere(c3(a), c3(b), c3(c), c3(d), c3(e))
}

/// Exact test whether 2D point `p` lies inside or on boundary of triangle `(a, b, c)`.
#[must_use]
pub fn point_in_triangle_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let o1 = orient_2d(a, b, p);
    let o2 = orient_2d(b, c, p);
    let o3 = orient_2d(c, a, p);
    let has_neg = o1 < 0.0 || o2 < 0.0 || o3 < 0.0;
    let has_pos = o1 > 0.0 || o2 > 0.0 || o3 > 0.0;
    !(has_neg && has_pos)
}

/// Check if four 3D points are exactly (or within `tol`) coplanar.
#[must_use]
pub fn are_coplanar(a: DVec3, b: DVec3, c: DVec3, d: DVec3, tol: f64) -> bool {
    orient_3d(a, b, c, d).abs() <= tol
}
