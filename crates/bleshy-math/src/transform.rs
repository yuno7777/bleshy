//! Affine TRS transform with validation, world composition, and normal-matrix handling.

use crate::precision::{EPSILON_F32, is_finite_vec3, normalize_safe};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use glam::{DMat4, DQuat, DVec3, Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Right-handed Y-up TRS transform (`M = T * R * S`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    #[must_use]
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::IDENTITY
        }
    }

    #[must_use]
    pub fn from_rotation(rotation: Quat) -> Self {
        Self {
            rotation: rotation.normalize(),
            ..Self::IDENTITY
        }
    }

    #[must_use]
    pub fn from_scale(scale: Vec3) -> Self {
        Self {
            scale,
            ..Self::IDENTITY
        }
    }

    #[must_use]
    pub fn from_euler_deg(translation: Vec3, euler_xyz_deg: Vec3, scale: Vec3) -> Self {
        let rot = Quat::from_euler(
            glam::EulerRot::XYZ,
            euler_xyz_deg.x.to_radians(),
            euler_xyz_deg.y.to_radians(),
            euler_xyz_deg.z.to_radians(),
        );
        Self {
            translation,
            rotation: rot.normalize(),
            scale,
        }
    }

    /// Validate that all components are finite and the rotation quaternion is non-zero.
    pub fn validate(&self) -> BleshyResult<()> {
        if !is_finite_vec3(self.translation) {
            return Err(BleshyError::invalid_param(
                "translation",
                "transform translation contains non-finite values",
            ));
        }
        if !is_finite_vec3(self.scale) {
            return Err(BleshyError::invalid_param(
                "scale",
                "transform scale contains non-finite values",
            ));
        }
        if self.is_singular() {
            return Err(BleshyError::invalid_param(
                "scale",
                format!("transform has singular near-zero scale {:?}", self.scale),
            ));
        }
        let q = self.rotation;
        if !q.x.is_finite() || !q.y.is_finite() || !q.z.is_finite() || !q.w.is_finite() {
            return Err(BleshyError::invalid_param(
                "rotation",
                "transform rotation quaternion contains non-finite values",
            ));
        }
        if q.length_squared() < EPSILON_F32 * EPSILON_F32 {
            return Err(BleshyError::invalid_param(
                "rotation",
                "transform rotation quaternion has zero length",
            ));
        }
        Ok(())
    }

    /// Check whether this transform has any near-zero scale axis (singular).
    #[must_use]
    pub fn is_singular(&self) -> bool {
        self.scale.x.abs() < EPSILON_F32
            || self.scale.y.abs() < EPSILON_F32
            || self.scale.z.abs() < EPSILON_F32
    }

    /// Column-major 4x4 affine matrix (`T * R * S`).
    #[inline]
    #[must_use]
    pub fn to_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            self.scale,
            self.rotation.normalize(),
            self.translation,
        )
    }

    /// Double-precision 4x4 affine matrix for geometry kernels.
    #[inline]
    #[must_use]
    pub fn to_dmatrix(&self) -> DMat4 {
        let q = self.rotation.normalize();
        DMat4::from_scale_rotation_translation(
            DVec3::new(
                self.scale.x as f64,
                self.scale.y as f64,
                self.scale.z as f64,
            ),
            DQuat::from_xyzw(q.x as f64, q.y as f64, q.z as f64, q.w as f64),
            DVec3::new(
                self.translation.x as f64,
                self.translation.y as f64,
                self.translation.z as f64,
            ),
        )
    }

    /// Construct normal transformation matrix (inverse-transpose of upper 3x3).
    /// Handles non-uniform scale without skewing surface normals.
    #[must_use]
    pub fn normal_matrix(&self) -> Mat3 {
        let m3 = Mat3::from_mat4(self.to_matrix());
        let det = m3.determinant();
        if det.is_finite() && det.abs() > 1e-12 {
            m3.inverse().transpose()
        } else {
            Mat3::from_quat(self.rotation.normalize())
        }
    }

    /// Transform a 3D position.
    #[inline]
    #[must_use]
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.translation + self.rotation.normalize() * (self.scale * p)
    }

    /// Transform a 3D direction vector (ignores translation).
    #[inline]
    #[must_use]
    pub fn transform_vector(&self, v: Vec3) -> Vec3 {
        self.rotation.normalize() * (self.scale * v)
    }

    /// Transform a unit surface normal correctly under non-uniform scaling.
    #[inline]
    #[must_use]
    pub fn transform_normal(&self, n: Vec3) -> Vec3 {
        normalize_safe(self.normal_matrix() * n, Vec3::Y)
    }

    /// Compose parent (`self`) * child (`other`). Note: non-uniform parent scale with
    /// rotated child is accurately captured in `to_matrix()` composition; this helper
    /// approximates TRS composition for standard uniform/axis-aligned hierarchies.
    #[must_use]
    pub fn compose(&self, child: &Self) -> Self {
        let q_parent = self.rotation.normalize();
        let q_child = child.rotation.normalize();
        Self {
            translation: self.transform_point(child.translation),
            rotation: (q_parent * q_child).normalize(),
            scale: self.scale * child.scale,
        }
    }

    /// Invert transform into a 4x4 matrix (exact even for non-uniform scale + rotation).
    pub fn try_inverse_matrix(&self) -> BleshyResult<Mat4> {
        self.validate()?;
        if self.is_singular() {
            return Err(BleshyError::new(
                ErrorCode::NumericalFailure,
                format!(
                    "cannot invert singular transform with scale {:?}",
                    self.scale
                ),
            ));
        }
        Ok(self.to_matrix().inverse())
    }

    /// Exact inverse point transform `(T * R * S)^-1 * p = S^-1 * (R^-1 * (p - T))`.
    pub fn inverse_transform_point(&self, p: Vec3) -> BleshyResult<Vec3> {
        self.validate()?;
        if self.is_singular() {
            return Err(BleshyError::new(
                ErrorCode::NumericalFailure,
                format!(
                    "cannot invert singular transform with scale {:?}",
                    self.scale
                ),
            ));
        }
        let inv_rot = self.rotation.normalize().conjugate();
        let unrotated = inv_rot * (p - self.translation);
        Ok(Vec3::new(
            unrotated.x / self.scale.x,
            unrotated.y / self.scale.y,
            unrotated.z / self.scale.z,
        ))
    }

    /// Invert rigid/uniform-scale TRS transform into another `Transform`.
    /// For non-uniform scale with rotation, use `try_inverse_matrix` or `inverse_transform_point`.
    pub fn try_inverse(&self) -> BleshyResult<Self> {
        self.validate()?;
        if self.is_singular() {
            return Err(BleshyError::new(
                ErrorCode::NumericalFailure,
                format!(
                    "cannot invert singular transform with scale {:?}",
                    self.scale
                ),
            ));
        }
        let inv_scale = Vec3::new(1.0 / self.scale.x, 1.0 / self.scale.y, 1.0 / self.scale.z);
        let inv_rot = self.rotation.normalize().conjugate();
        let inv_trans = inv_rot * (-self.translation) * inv_scale;
        Ok(Self {
            translation: inv_trans,
            rotation: inv_rot,
            scale: inv_scale,
        })
    }

    /// Convert coordinates from right-handed Z-up (CAD/Blender) to Bleshy Y-up.
    #[inline]
    #[must_use]
    pub fn z_up_to_y_up(p: Vec3) -> Vec3 {
        Vec3::new(p.x, p.z, -p.y)
    }

    /// Convert coordinates from Bleshy Y-up to right-handed Z-up.
    #[inline]
    #[must_use]
    pub fn y_up_to_z_up(p: Vec3) -> Vec3 {
        Vec3::new(p.x, -p.z, p.y)
    }
}
