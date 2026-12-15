//! Perspective & orthographic cameras, orbit/pan/zoom controls, automatic AABB framing,
//! and 7 standard inspection viewpoints (Section 30).

use bleshy_math::{
    Aabb, BoundingSphere, Frustum, Mat4, Quat, Vec3, look_at_rh, normalize_safe, orthographic_rh,
    perspective_rh,
};
use serde::{Deserialize, Serialize};

/// Camera projection model.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CameraProjection {
    Perspective { fov_y_deg: f32 },
    Orthographic { ortho_height: f32 },
}

/// Seven standard programmatic inspection poses (Section 30).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    ThreeQuarter,
}

impl InspectionView {
    /// Unit direction vector from target toward camera eye.
    #[must_use]
    pub fn direction_from_target(self) -> Vec3 {
        match self {
            Self::Front => Vec3::new(0.0, 0.0, 1.0),
            Self::Back => Vec3::new(0.0, 0.0, -1.0),
            Self::Left => Vec3::new(-1.0, 0.0, 0.0),
            Self::Right => Vec3::new(1.0, 0.0, 0.0),
            Self::Top => Vec3::new(0.0, 1.0, 0.001).normalize(),
            Self::Bottom => Vec3::new(0.0, -1.0, 0.001).normalize(),
            Self::ThreeQuarter => Vec3::new(0.62, 0.42, 0.78).normalize(),
        }
    }

    #[must_use]
    pub fn up_vector(self) -> Vec3 {
        match self {
            Self::Top => Vec3::NEG_Z,
            Self::Bottom => Vec3::Z,
            _ => Vec3::Y,
        }
    }

    #[must_use]
    pub fn all_standard() -> &'static [Self] {
        &[
            Self::ThreeQuarter,
            Self::Front,
            Self::Right,
            Self::Back,
            Self::Left,
            Self::Top,
        ]
    }
}

/// Programmatic camera pose and optics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub name: String,
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub projection: CameraProjection,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            name: "main".into(),
            position: Vec3::new(2.2, 1.5, 2.8),
            target: Vec3::ZERO,
            up: Vec3::Y,
            projection: CameraProjection::Perspective { fov_y_deg: 40.0 },
            near: 0.05,
            far: 200.0,
        }
    }
}

impl Camera {
    #[must_use]
    pub fn view_matrix(&self) -> Mat4 {
        look_at_rh(self.position, self.target, normalize_safe(self.up, Vec3::Y))
    }

    #[must_use]
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.05);
        match self.projection {
            CameraProjection::Perspective { fov_y_deg } => perspective_rh(
                fov_y_deg.clamp(5.0, 150.0).to_radians(),
                aspect,
                self.near.max(1e-4),
                self.far.max(self.near + 0.1),
            ),
            CameraProjection::Orthographic { ortho_height } => {
                let hh = ortho_height.max(1e-3) * 0.5;
                let hw = hh * aspect;
                orthographic_rh(-hw, hw, -hh, hh, self.near, self.far)
            }
        }
    }

    #[must_use]
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_matrix()
    }

    #[must_use]
    pub fn frustum(&self, aspect: f32) -> Frustum {
        Frustum::from_view_proj(self.view_proj(aspect))
    }

    /// Orbit camera around `self.target` by horizontal `yaw_deg` and vertical `pitch_deg`.
    pub fn orbit(&mut self, yaw_deg: f32, pitch_deg: f32) {
        let offset = self.position - self.target;
        let radius = offset.length().max(1e-3);
        let q_yaw = Quat::from_rotation_y(yaw_deg.to_radians());
        let rotated = q_yaw * offset;
        let right = normalize_safe(rotated.cross(self.up), Vec3::X);
        let q_pitch = Quat::from_axis_angle(right, pitch_deg.to_radians());
        let next = normalize_safe(q_pitch * rotated, Vec3::Z) * radius;
        self.position = self.target + next;
    }

    /// Pan camera and target parallel to the view plane.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let fwd = normalize_safe(self.target - self.position, Vec3::NEG_Z);
        let right = normalize_safe(fwd.cross(self.up), Vec3::X);
        let cam_up = normalize_safe(right.cross(fwd), Vec3::Y);
        let delta = right * dx + cam_up * dy;
        self.position += delta;
        self.target += delta;
    }

    /// Zoom toward/away from target (`factor < 1.0` zooms in, `factor > 1.0` zooms out).
    pub fn zoom(&mut self, factor: f32) {
        let f = factor.clamp(0.05, 20.0);
        let offset = self.position - self.target;
        self.position = self.target + offset * f;
        if let CameraProjection::Orthographic {
            ref mut ortho_height,
        } = self.projection
        {
            *ortho_height = (*ortho_height * f).max(0.05);
        }
    }

    /// Automatically center and distance the camera so `aabb` fills the frame cleanly from `view`.
    pub fn frame_aabb(&mut self, aabb: &Aabb, view: InspectionView, margin: f32) {
        if aabb.is_empty() {
            return;
        }
        let sphere = BoundingSphere::from_aabb(aabb);
        let r = sphere.radius.max(0.05) * margin.max(1.05);
        self.target = sphere.center;
        self.up = view.up_vector();
        let dir = view.direction_from_target();
        let dist = match self.projection {
            CameraProjection::Perspective { fov_y_deg } => {
                let half_fov = (fov_y_deg.clamp(10.0, 140.0) * 0.5).to_radians();
                (r / half_fov.sin()).max(r * 1.4)
            }
            CameraProjection::Orthographic {
                ref mut ortho_height,
            } => {
                *ortho_height = r * 2.1;
                r * 4.0
            }
        };
        self.position = self.target + dir * dist;
        self.near = (dist - r * 2.2).max(0.05);
        self.far = (dist + r * 3.5).max(self.near + 2.0);
    }
}
