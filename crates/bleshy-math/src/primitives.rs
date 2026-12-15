//! Geometric primitives: AABB, BoundingSphere, Plane, Ray, Segment, and Frustum.

use crate::precision::{EPSILON_F32, normalize_safe};
use glam::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Axis-aligned bounding box in 3D space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Aabb {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    #[inline]
    #[must_use]
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self {
            min: min.min(max),
            max: min.max(max),
        }
    }

    #[must_use]
    pub fn from_points(points: impl IntoIterator<Item = Vec3>) -> Self {
        let mut aabb = Self::EMPTY;
        for p in points {
            aabb.expand_point(p);
        }
        aabb
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    #[inline]
    pub fn expand_point(&mut self, p: Vec3) {
        if p.x.is_finite() && p.y.is_finite() && p.z.is_finite() {
            self.min = self.min.min(p);
            self.max = self.max.max(p);
        }
    }

    #[inline]
    pub fn merge(&mut self, other: &Self) {
        if !other.is_empty() {
            self.min = self.min.min(other.min);
            self.max = self.max.max(other.max);
        }
    }

    #[inline]
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut res = *self;
        res.merge(other);
        res
    }

    #[inline]
    #[must_use]
    pub fn center(&self) -> Vec3 {
        if self.is_empty() {
            Vec3::ZERO
        } else {
            (self.min + self.max) * 0.5
        }
    }

    #[inline]
    #[must_use]
    pub fn size(&self) -> Vec3 {
        if self.is_empty() {
            Vec3::ZERO
        } else {
            (self.max - self.min).max(Vec3::ZERO)
        }
    }

    #[inline]
    #[must_use]
    pub fn half_extents(&self) -> Vec3 {
        self.size() * 0.5
    }

    #[inline]
    #[must_use]
    pub fn surface_area(&self) -> f32 {
        let d = self.size();
        2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
    }

    #[inline]
    #[must_use]
    pub fn volume(&self) -> f32 {
        let d = self.size();
        d.x * d.y * d.z
    }

    #[inline]
    #[must_use]
    pub fn longest_axis(&self) -> usize {
        let d = self.size();
        if d.x >= d.y && d.x >= d.z {
            0
        } else if d.y >= d.z {
            1
        } else {
            2
        }
    }

    #[inline]
    #[must_use]
    pub fn contains_point(&self, p: Vec3) -> bool {
        p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
            && p.z >= self.min.z
            && p.z <= self.max.z
    }

    #[inline]
    #[must_use]
    pub fn intersects_aabb(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
            && self.min.z <= other.max.z
            && self.max.z >= other.min.z
    }

    /// Squared distance from point `p` to the AABB (0 if inside).
    #[inline]
    #[must_use]
    pub fn distance_squared_to_point(&self, p: Vec3) -> f32 {
        let clamped = p.clamp(self.min, self.max);
        (p - clamped).length_squared()
    }

    /// Transform this AABB conservatively by an arbitrary 4x4 matrix.
    #[must_use]
    pub fn transformed(&self, m: Mat4) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        let mut out = Self::EMPTY;
        for dx in [self.min.x, self.max.x] {
            for dy in [self.min.y, self.max.y] {
                for dz in [self.min.z, self.max.z] {
                    out.expand_point(m.transform_point3(Vec3::new(dx, dy, dz)));
                }
            }
        }
        out
    }

    /// Slab ray-AABB intersection returning `(t_enter, t_exit)` within `[t_min, t_max]`.
    #[inline]
    #[must_use]
    pub fn intersect_ray(&self, ray: &Ray, mut t_min: f32, mut t_max: f32) -> Option<(f32, f32)> {
        if self.is_empty() {
            return None;
        }
        for axis in 0..3 {
            let origin = ray.origin[axis];
            let dir = ray.direction[axis];
            if dir.abs() < 1e-12 {
                if origin < self.min[axis] || origin > self.max[axis] {
                    return None;
                }
            } else {
                let inv_d = 1.0 / dir;
                let mut t0 = (self.min[axis] - origin) * inv_d;
                let mut t1 = (self.max[axis] - origin) * inv_d;
                if inv_d < 0.0 {
                    std::mem::swap(&mut t0, &mut t1);
                }
                t_min = t_min.max(t0);
                t_max = t_max.min(t1);
                if t_max < t_min {
                    return None;
                }
            }
        }
        Some((t_min, t_max))
    }

    /// Pad all sides outward by `margin`.
    #[inline]
    #[must_use]
    pub fn padded(&self, margin: f32) -> Self {
        if self.is_empty() {
            Self::EMPTY
        } else {
            Self {
                min: self.min - Vec3::splat(margin),
                max: self.max + Vec3::splat(margin),
            }
        }
    }
}

/// Bounding sphere in 3D space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingSphere {
    pub center: Vec3,
    pub radius: f32,
}

impl BoundingSphere {
    #[must_use]
    pub fn new(center: Vec3, radius: f32) -> Self {
        Self {
            center,
            radius: radius.max(0.0),
        }
    }

    #[must_use]
    pub fn from_aabb(aabb: &Aabb) -> Self {
        if aabb.is_empty() {
            return Self::new(Vec3::ZERO, 0.0);
        }
        Self {
            center: aabb.center(),
            radius: aabb.half_extents().length(),
        }
    }

    #[must_use]
    pub fn from_points(points: &[Vec3]) -> Self {
        if points.is_empty() {
            return Self::new(Vec3::ZERO, 0.0);
        }
        let aabb = Aabb::from_points(points.iter().copied());
        let center = aabb.center();
        let mut r2 = 0.0_f32;
        for &p in points {
            r2 = r2.max((p - center).length_squared());
        }
        Self {
            center,
            radius: r2.sqrt(),
        }
    }

    #[inline]
    #[must_use]
    pub fn contains_point(&self, p: Vec3) -> bool {
        (p - self.center).length_squared() <= self.radius * self.radius + EPSILON_F32
    }
}

/// Infinite plane defined by `normal.dot(x) + d = 0`, with unit `normal`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub normal: Vec3,
    pub d: f32,
}

impl Plane {
    #[must_use]
    pub fn from_normal_point(normal: Vec3, point: Vec3) -> Self {
        let n = normalize_safe(normal, Vec3::Y);
        Self {
            normal: n,
            d: -n.dot(point),
        }
    }

    #[must_use]
    pub fn from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<Self> {
        let cross = (b - a).cross(c - a);
        let len = cross.length();
        if len < EPSILON_F32 {
            return None;
        }
        let n = cross / len;
        Some(Self {
            normal: n,
            d: -n.dot(a),
        })
    }

    #[inline]
    #[must_use]
    pub fn signed_distance(&self, p: Vec3) -> f32 {
        self.normal.dot(p) + self.d
    }

    #[inline]
    #[must_use]
    pub fn project_point(&self, p: Vec3) -> Vec3 {
        p - self.normal * self.signed_distance(p)
    }

    #[inline]
    #[must_use]
    pub fn from_vec4(v: Vec4) -> Self {
        let len = Vec3::new(v.x, v.y, v.z).length();
        if len > EPSILON_F32 {
            Self {
                normal: Vec3::new(v.x, v.y, v.z) / len,
                d: v.w / len,
            }
        } else {
            Self {
                normal: Vec3::Y,
                d: 0.0,
            }
        }
    }
}

/// Result of a ray-triangle intersection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub t: f32,
    pub point: Vec3,
    pub barycentric: Vec3,
    pub front_facing: bool,
}

/// Directed 3D ray.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    #[must_use]
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: normalize_safe(direction, Vec3::NEG_Z),
        }
    }

    #[inline]
    #[must_use]
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }

    /// Möller–Trumbore ray-triangle intersection.
    #[inline]
    #[must_use]
    pub fn intersect_triangle(
        &self,
        v0: Vec3,
        v1: Vec3,
        v2: Vec3,
        t_min: f32,
        t_max: f32,
        cull_backface: bool,
    ) -> Option<RayHit> {
        let e1 = v1 - v0;
        let e2 = v2 - v0;
        let pvec = self.direction.cross(e2);
        let det = e1.dot(pvec);
        if cull_backface {
            if det < 1e-8 {
                return None;
            }
        } else if det.abs() < 1e-8 {
            return None;
        }
        let inv_det = 1.0 / det;
        let tvec = self.origin - v0;
        let u = tvec.dot(pvec) * inv_det;
        if !(-1e-6..=1.0 + 1e-6).contains(&u) {
            return None;
        }
        let qvec = tvec.cross(e1);
        let v = self.direction.dot(qvec) * inv_det;
        if v < -1e-6 || u + v > 1.0 + 1e-6 {
            return None;
        }
        let t = e2.dot(qvec) * inv_det;
        if t < t_min || t > t_max {
            return None;
        }
        let u_clamped = u.clamp(0.0, 1.0);
        let v_clamped = v.clamp(0.0, 1.0 - u_clamped);
        let w = (1.0 - u_clamped - v_clamped).max(0.0);
        Some(RayHit {
            t,
            point: self.at(t),
            barycentric: Vec3::new(w, u_clamped, v_clamped),
            front_facing: det > 0.0,
        })
    }

    /// Intersect with an infinite plane.
    #[inline]
    #[must_use]
    pub fn intersect_plane(&self, plane: &Plane) -> Option<f32> {
        let denom = plane.normal.dot(self.direction);
        if denom.abs() < 1e-8 {
            return None;
        }
        let t = -(plane.normal.dot(self.origin) + plane.d) / denom;
        if t >= 0.0 { Some(t) } else { None }
    }

    /// Intersect with a sphere, returning nearest positive hit distance.
    #[inline]
    #[must_use]
    pub fn intersect_sphere(&self, sphere: &BoundingSphere) -> Option<f32> {
        let oc = self.origin - sphere.center;
        let b = oc.dot(self.direction);
        let c = oc.length_squared() - sphere.radius * sphere.radius;
        let disc = b * b - c;
        if disc < 0.0 {
            return None;
        }
        let sqrt_d = disc.sqrt();
        let t0 = -b - sqrt_d;
        if t0 >= 0.0 {
            return Some(t0);
        }
        let t1 = -b + sqrt_d;
        if t1 >= 0.0 { Some(t1) } else { None }
    }
}

/// Finite 3D line segment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: Vec3,
    pub end: Vec3,
}

impl Segment {
    #[must_use]
    pub const fn new(start: Vec3, end: Vec3) -> Self {
        Self { start, end }
    }

    #[must_use]
    pub fn length(&self) -> f32 {
        (self.end - self.start).length()
    }

    #[must_use]
    pub fn closest_point(&self, p: Vec3) -> Vec3 {
        let ab = self.end - self.start;
        let denom = ab.length_squared();
        if denom < EPSILON_F32 * EPSILON_F32 {
            return self.start;
        }
        let t = ((p - self.start).dot(ab) / denom).clamp(0.0, 1.0);
        self.start + ab * t
    }

    #[must_use]
    pub fn distance_to_point(&self, p: Vec3) -> f32 {
        (p - self.closest_point(p)).length()
    }
}

/// Right-handed look-at view matrix (`+Y` up, camera looking down `-Z`).
#[must_use]
pub fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = normalize_safe(target - eye, Vec3::NEG_Z);
    let r = normalize_safe(f.cross(up), Vec3::X);
    let u = r.cross(f);
    Mat4::from_cols(
        Vec4::new(r.x, u.x, -f.x, 0.0),
        Vec4::new(r.y, u.y, -f.y, 0.0),
        Vec4::new(r.z, u.z, -f.z, 0.0),
        Vec4::new(-r.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Right-handed perspective projection mapping `[near, far]` into `wgpu` `[0.0, 1.0]` NDC depth.
#[must_use]
pub fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let inv_range = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(f / aspect.max(1e-4), 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far * inv_range, -1.0),
        Vec4::new(0.0, 0.0, near * far * inv_range, 0.0),
    )
}

/// Right-handed orthographic projection mapping `[near, far]` into `wgpu` `[0.0, 1.0]` NDC depth.
#[must_use]
pub fn orthographic_rh(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    let rml = (right - left).max(1e-5);
    let tmb = (top - bottom).max(1e-5);
    let fmn = (far - near).max(1e-5);
    Mat4::from_cols(
        Vec4::new(2.0 / rml, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / tmb, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -1.0 / fmn, 0.0),
        Vec4::new(
            -(right + left) / rml,
            -(top + bottom) / tmb,
            -near / fmn,
            1.0,
        ),
    )
}

/// View frustum composed of 6 inward-pointing planes (`[left, right, bottom, top, near, far]`)
/// following `wgpu` `[0, 1]` NDC clip-space depth conventions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frustum {
    pub planes: [Plane; 6],
}

impl Frustum {
    /// Extract 6 inward-pointing frustum planes from a `view_proj` matrix (`wgpu` Z in `[0, 1]`).
    #[must_use]
    pub fn from_view_proj(m: Mat4) -> Self {
        let row0 = m.row(0);
        let row1 = m.row(1);
        let row2 = m.row(2);
        let row3 = m.row(3);
        Self {
            planes: [
                Plane::from_vec4(row3 + row0), // Left:   x >= -w
                Plane::from_vec4(row3 - row0), // Right:  x <= w
                Plane::from_vec4(row3 + row1), // Bottom: y >= -w
                Plane::from_vec4(row3 - row1), // Top:    y <= w
                Plane::from_vec4(row2),        // Near:   z >= 0 (wgpu [0, 1])
                Plane::from_vec4(row3 - row2), // Far:    z <= w
            ],
        }
    }

    #[must_use]
    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        if aabb.is_empty() {
            return false;
        }
        for plane in &self.planes {
            let p_vertex = Vec3::new(
                if plane.normal.x >= 0.0 {
                    aabb.max.x
                } else {
                    aabb.min.x
                },
                if plane.normal.y >= 0.0 {
                    aabb.max.y
                } else {
                    aabb.min.y
                },
                if plane.normal.z >= 0.0 {
                    aabb.max.z
                } else {
                    aabb.min.z
                },
            );
            if plane.signed_distance(p_vertex) < 0.0 {
                return false;
            }
        }
        true
    }

    #[must_use]
    pub fn intersects_sphere(&self, sphere: &BoundingSphere) -> bool {
        for plane in &self.planes {
            if plane.signed_distance(sphere.center) < -sphere.radius {
                return false;
            }
        }
        true
    }
}
