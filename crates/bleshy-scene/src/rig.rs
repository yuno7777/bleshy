//! Rig-ready skeleton hierarchy, bone-weight skin validation, and CPU Linear-Blend Skinning (LBS)
//! deformation for character and articulated mechanical assets.

use bleshy_core::{BleshyError, BleshyResult, ErrorCode};
use bleshy_math::{Mat3, Mat4, Transform, Vec3, normalize_safe};
use bleshy_mesh::RenderMesh;
use serde::{Deserialize, Serialize};

/// Single bone in a hierarchical skeleton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub rest_local: Transform,
    pub inverse_bind: Mat4,
}

/// Hierarchical skeleton with rest-pose inverse bind matrices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skeleton {
    pub name: String,
    pub bones: Vec<Bone>,
}

impl Skeleton {
    /// Validate that parent references are in-bounds and strictly acyclic.
    pub fn validate(&self) -> BleshyResult<()> {
        let n = self.bones.len();
        for (i, b) in self.bones.iter().enumerate() {
            let mut cur = b.parent;
            let mut hops = 0usize;
            while let Some(p) = cur {
                if p >= n {
                    return Err(BleshyError::invalid_param(
                        "bone.parent",
                        format!("bone '{}' references out-of-bounds parent {p}", b.name),
                    ));
                }
                if p == i || hops > n {
                    return Err(BleshyError::new(
                        ErrorCode::HierarchyCycle,
                        format!(
                            "cycle detected in skeleton '{}' at bone '{}'",
                            self.name, b.name
                        ),
                    ));
                }
                cur = self.bones[p].parent;
                hops += 1;
            }
        }
        Ok(())
    }

    /// Compute inverse bind matrices from the current `rest_local` bone transforms.
    pub fn compute_inverse_binds(&mut self) -> BleshyResult<()> {
        self.validate()?;
        let rest_locals: Vec<Transform> = self.bones.iter().map(|b| b.rest_local).collect();
        let world = self.evaluate_world_matrices(&rest_locals)?;
        for (b, wm) in self.bones.iter_mut().zip(world) {
            b.inverse_bind = wm.inverse();
        }
        Ok(())
    }

    /// Evaluate world-space bone matrices for `local_poses` (must match `self.bones.len()`).
    pub fn evaluate_world_matrices(&self, local_poses: &[Transform]) -> BleshyResult<Vec<Mat4>> {
        if local_poses.len() != self.bones.len() {
            return Err(BleshyError::invalid_param(
                "local_poses",
                format!(
                    "expected {} bone poses, got {}",
                    self.bones.len(),
                    local_poses.len()
                ),
            ));
        }
        let n = self.bones.len();
        let mut world: Vec<Option<Mat4>> = vec![None; n];
        fn resolve(
            idx: usize,
            bones: &[Bone],
            poses: &[Transform],
            world: &mut [Option<Mat4>],
        ) -> Mat4 {
            if let Some(m) = world[idx] {
                return m;
            }
            let local = poses[idx].to_matrix();
            let m = match bones[idx].parent {
                Some(p) => resolve(p, bones, poses, world) * local,
                None => local,
            };
            world[idx] = Some(m);
            m
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push(resolve(i, &self.bones, local_poses, &mut world));
        }
        Ok(out)
    }

    /// Build a basic 7-bone humanoid spine + head + arm rig for validation and skinning tests.
    #[must_use]
    pub fn humanoid_basic() -> Self {
        let mut skel = Self {
            name: "humanoid_basic".into(),
            bones: vec![
                Bone {
                    name: "hips".into(),
                    parent: None,
                    rest_local: Transform::from_translation(Vec3::new(0.0, 0.95, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
                Bone {
                    name: "spine".into(),
                    parent: Some(0),
                    rest_local: Transform::from_translation(Vec3::new(0.0, 0.25, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
                Bone {
                    name: "chest".into(),
                    parent: Some(1),
                    rest_local: Transform::from_translation(Vec3::new(0.0, 0.25, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
                Bone {
                    name: "neck".into(),
                    parent: Some(2),
                    rest_local: Transform::from_translation(Vec3::new(0.0, 0.16, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
                Bone {
                    name: "head".into(),
                    parent: Some(3),
                    rest_local: Transform::from_translation(Vec3::new(0.0, 0.14, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
                Bone {
                    name: "upper_arm_r".into(),
                    parent: Some(2),
                    rest_local: Transform::from_translation(Vec3::new(0.20, 0.10, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
                Bone {
                    name: "forearm_r".into(),
                    parent: Some(5),
                    rest_local: Transform::from_translation(Vec3::new(0.28, 0.0, 0.0)),
                    inverse_bind: Mat4::IDENTITY,
                },
            ],
        };
        let _ = skel.compute_inverse_binds();
        skel
    }
}

/// Per-vertex 4-influence skinning weights binding a `RenderMesh` to a `Skeleton`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinBinding {
    pub joint_indices: Vec<[u16; 4]>,
    pub joint_weights: Vec<[f32; 4]>,
}

/// Structured validation summary for a `SkinBinding`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinValidationReport {
    pub valid: bool,
    pub vertex_count: usize,
    pub unnormalized_vertices: usize,
    pub out_of_range_joints: usize,
    pub negative_weights: usize,
}

impl SkinBinding {
    /// Validate bone indices, non-negativity, and weight normalization (`sum ≈ 1.0`).
    #[must_use]
    pub fn validate(&self, vertex_count: usize, bone_count: usize) -> SkinValidationReport {
        if self.joint_indices.len() != vertex_count || self.joint_weights.len() != vertex_count {
            return SkinValidationReport {
                valid: false,
                vertex_count,
                unnormalized_vertices: vertex_count,
                out_of_range_joints: 0,
                negative_weights: 0,
            };
        }
        let mut unnorm = 0usize;
        let mut oor = 0usize;
        let mut neg = 0usize;
        for (ji, jw) in self.joint_indices.iter().zip(self.joint_weights.iter()) {
            let mut sum = 0.0_f32;
            for k in 0..4 {
                if jw[k] < -1e-5 || !jw[k].is_finite() {
                    neg += 1;
                }
                if jw[k] > 1e-6 && (ji[k] as usize) >= bone_count {
                    oor += 1;
                }
                sum += jw[k];
            }
            if (sum - 1.0).abs() > 1e-3 {
                unnorm += 1;
            }
        }
        SkinValidationReport {
            valid: unnorm == 0 && oor == 0 && neg == 0,
            vertex_count,
            unnormalized_vertices: unnorm,
            out_of_range_joints: oor,
            negative_weights: neg,
        }
    }

    /// Normalize all per-vertex weights so each vertex sums to `1.0`.
    pub fn normalize(&mut self) {
        for jw in &mut self.joint_weights {
            let sum: f32 = jw.iter().map(|w| w.max(0.0)).sum();
            if sum > 1e-6 {
                for w in jw.iter_mut() {
                    *w = w.max(0.0) / sum;
                }
            } else {
                *jw = [1.0, 0.0, 0.0, 0.0];
            }
        }
    }
}

/// Apply Linear-Blend Skinning (LBS) to `mesh` using `skeleton`, `skin`, and `local_poses`.
pub fn apply_linear_blend_skinning(
    mesh: &RenderMesh,
    skeleton: &Skeleton,
    skin: &SkinBinding,
    local_poses: &[Transform],
) -> BleshyResult<RenderMesh> {
    skeleton.validate()?;
    let vrep = skin.validate(mesh.positions.len(), skeleton.bones.len());
    if !vrep.valid {
        return Err(BleshyError::invalid_param(
            "skin",
            format!(
                "invalid skin binding (unnormalized={}, out_of_range={}, negative={})",
                vrep.unnormalized_vertices, vrep.out_of_range_joints, vrep.negative_weights
            ),
        ));
    }

    let world = skeleton.evaluate_world_matrices(local_poses)?;
    let skin_mats: Vec<Mat4> = world
        .iter()
        .zip(skeleton.bones.iter())
        .map(|(w, b)| *w * b.inverse_bind)
        .collect();

    let mut out = mesh.clone();
    let has_normals = out.normals.len() == out.positions.len();

    for i in 0..out.positions.len() {
        let p = mesh.positions[i].extend(1.0);
        let n = if has_normals {
            mesh.normals[i]
        } else {
            Vec3::Y
        };
        let ji = skin.joint_indices[i];
        let jw = skin.joint_weights[i];

        let mut blended_p = Vec3::ZERO;
        let mut blended_n = Vec3::ZERO;
        for k in 0..4 {
            let w = jw[k];
            if w <= 1e-6 {
                continue;
            }
            let m = skin_mats[ji[k] as usize];
            blended_p += (m * p).truncate() * w;
            if has_normals {
                blended_n += (Mat3::from_mat4(m) * n) * w;
            }
        }
        out.positions[i] = blended_p;
        if has_normals {
            out.normals[i] = normalize_safe(blended_n, Vec3::Y);
        }
    }
    out.revision = out.revision.next();
    Ok(out)
}

/// Per-bone keyframe animation track (translations, rotations, scales sampled by `times`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTrack {
    pub bone_index: usize,
    pub times: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub translations: Vec<Vec3>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rotations: Vec<bleshy_math::Quat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scales: Vec<Vec3>,
}

/// Named keyframe animation clip targeting a `Skeleton`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationClip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<AnimationTrack>,
}

impl AnimationClip {
    /// Sample local bone transforms at `time_sec` (clamped to `[0, duration]`) using linear / slerp interpolation.
    #[must_use]
    pub fn sample_pose(&self, skeleton: &Skeleton, time_sec: f32) -> Vec<Transform> {
        let mut pose: Vec<Transform> = skeleton.bones.iter().map(|b| b.rest_local).collect();
        let t = time_sec.clamp(0.0, self.duration.max(0.0));
        for tr in &self.tracks {
            if tr.bone_index >= pose.len() || tr.times.is_empty() {
                continue;
            }
            let (i0, i1, alpha) = find_keyframe(&tr.times, t);
            if tr.translations.len() == tr.times.len() {
                pose[tr.bone_index].translation =
                    tr.translations[i0].lerp(tr.translations[i1], alpha);
            }
            if tr.rotations.len() == tr.times.len() {
                pose[tr.bone_index].rotation = tr.rotations[i0].slerp(tr.rotations[i1], alpha);
            }
            if tr.scales.len() == tr.times.len() {
                pose[tr.bone_index].scale = tr.scales[i0].lerp(tr.scales[i1], alpha);
            }
        }
        pose
    }
}

fn find_keyframe(times: &[f32], t: f32) -> (usize, usize, f32) {
    if times.len() == 1 || t <= times[0] {
        return (0, 0, 0.0);
    }
    let last = times.len() - 1;
    if t >= times[last] {
        return (last, last, 0.0);
    }
    for i in 0..last {
        if t >= times[i] && t <= times[i + 1] {
            let dt = (times[i + 1] - times[i]).max(1e-6);
            return (i, i + 1, ((t - times[i]) / dt).clamp(0.0, 1.0));
        }
    }
    (last, last, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bleshy_math::Quat;

    #[test]
    fn humanoid_rig_validation_and_lbs_elbow_bend_deformation() {
        let skel = Skeleton::humanoid_basic();
        assert!(skel.validate().is_ok());
        assert_eq!(skel.bones.len(), 7);

        // Two vertices on the forearm (bone 6) and upper arm (bone 5)
        let mut mesh = RenderMesh::empty();
        mesh.positions = vec![
            Vec3::new(0.20, 1.55, 0.0), // shoulder (bone 5)
            Vec3::new(0.48, 1.55, 0.0), // elbow (50/50 blend)
            Vec3::new(0.76, 1.55, 0.0), // wrist (bone 6)
        ];
        mesh.normals = vec![Vec3::Y; 3];
        mesh.indices = vec![0, 1, 2];

        let skin = SkinBinding {
            joint_indices: vec![[5, 0, 0, 0], [5, 6, 0, 0], [6, 0, 0, 0]],
            joint_weights: vec![
                [1.0, 0.0, 0.0, 0.0],
                [0.5, 0.5, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
            ],
        };
        assert!(skin.validate(3, skel.bones.len()).valid);

        // Bend forearm_r (bone 6) by +90 deg around Z
        let mut pose: Vec<Transform> = skel.bones.iter().map(|b| b.rest_local).collect();
        pose[6].rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);

        let deformed = apply_linear_blend_skinning(&mesh, &skel, &skin, &pose).unwrap();
        // Shoulder stays fixed; wrist rotates upward (+Y) by ~0.28m
        assert!((deformed.positions[0] - mesh.positions[0]).length() < 1e-4);
        assert!(
            deformed.positions[2].y > mesh.positions[2].y + 0.20,
            "wrist should lift upward under +90 deg elbow bend: {:?}",
            deformed.positions[2]
        );
    }
}
