//! Numerical precision policies, degeneracy guards, and orthonormal basis construction.

use bleshy_core::{BleshyError, BleshyResult};
use glam::{DVec3, Vec3};

/// Standard `f32` geometric epsilon for rendering and vertex comparisons.
pub const EPSILON_F32: f32 = 1e-6;

/// High-precision `f64` geometric epsilon for BSP splits, predicates, and quadrics.
pub const EPSILON_F64: f64 = 1e-10;

/// Check whether all components of a `Vec3` are finite.
#[inline]
#[must_use]
pub fn is_finite_vec3(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Check whether all components of a `DVec3` are finite.
#[inline]
#[must_use]
pub fn is_finite_dvec3(v: DVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Validate a finite `f32` scalar parameter.
#[inline]
pub fn validate_f32(name: &str, value: f32) -> BleshyResult<f32> {
    if !value.is_finite() {
        return Err(BleshyError::invalid_param(
            name,
            format!("{name} must be finite, got {value}"),
        ));
    }
    Ok(value)
}

/// Validate a finite `Vec3` parameter.
#[inline]
pub fn validate_vec3(name: &str, v: Vec3) -> BleshyResult<Vec3> {
    if !is_finite_vec3(v) {
        return Err(BleshyError::invalid_param(
            name,
            format!("{name} contains non-finite values: {v:?}"),
        ));
    }
    Ok(v)
}

/// Safely normalize a `Vec3`, returning `fallback` if length is below `EPSILON_F32` or non-finite.
#[inline]
#[must_use]
pub fn normalize_safe(v: Vec3, fallback: Vec3) -> Vec3 {
    let len_sq = v.length_squared();
    if len_sq.is_finite() && len_sq > EPSILON_F32 * EPSILON_F32 {
        v / len_sq.sqrt()
    } else {
        fallback
    }
}

/// Safely normalize a `DVec3`, returning `fallback` if length is below `EPSILON_F64` or non-finite.
#[inline]
#[must_use]
pub fn normalize_safe_d(v: DVec3, fallback: DVec3) -> DVec3 {
    let len_sq = v.length_squared();
    if len_sq.is_finite() && len_sq > EPSILON_F64 * EPSILON_F64 {
        v / len_sq.sqrt()
    } else {
        fallback
    }
}

/// Branchless orthonormal basis construction (Duff et al., JCGT 2017) from unit normal `n`.
/// Returns `(tangent, bitangent)` such that `(tangent, bitangent, n)` is right-handed.
#[inline]
#[must_use]
pub fn orthonormal_basis(n: Vec3) -> (Vec3, Vec3) {
    let n = normalize_safe(n, Vec3::Y);
    let sign = if n.z >= 0.0 { 1.0_f32 } else { -1.0_f32 };
    let a = -1.0 / (sign + n.z);
    let b = n.x * n.y * a;
    let t = Vec3::new(1.0 + sign * n.x * n.x * a, sign * b, -sign * n.x);
    let bt = Vec3::new(b, sign + n.y * n.y * a, -n.y);
    (t.normalize(), bt.normalize())
}
