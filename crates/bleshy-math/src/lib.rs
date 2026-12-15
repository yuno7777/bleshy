//! Mathematical foundation for Bleshy: vectors, matrices, quaternions, affine transforms,
//! geometric primitives, intersections, frustum culling, exact Shewchuk predicates, and
//! perceptual color-space mathematics (sRGB, Linear, CIE XYZ/Lab, CIEDE2000).

#![forbid(unsafe_code)]

pub mod color;
pub mod geometry;
pub mod precision;
pub mod predicates;
pub mod primitives;
pub mod transform;

pub use glam::{
    Affine3A, DMat3, DMat4, DQuat, DVec2, DVec3, DVec4, IVec2, IVec3, Mat2, Mat3, Mat4, Quat,
    UVec2, UVec3, Vec2, Vec3, Vec4,
};

pub use color::{
    LabColor, LinearColor, SrgbColor, delta_e_2000, hsv_to_rgb, linear_rgb_to_lab, linear_to_srgb,
    luminance, rgb_to_hsv, srgb_to_linear,
};
pub use geometry::{
    barycentric_coords, closest_point_on_triangle, lerp, remap, smoothstep, triangle_area,
    triangle_aspect_ratio, triangle_normal,
};
pub use precision::{
    EPSILON_F32, EPSILON_F64, is_finite_dvec3, is_finite_vec3, normalize_safe, normalize_safe_d,
    orthonormal_basis, validate_f32, validate_vec3,
};
pub use predicates::{
    are_coplanar, incircle_2d, insphere_3d, orient_2d, orient_3d, point_in_triangle_2d,
};
pub use primitives::{
    Aabb, BoundingSphere, Frustum, Plane, Ray, RayHit, Segment, look_at_rh, orthographic_rh,
    perspective_rh,
};
pub use transform::Transform;
