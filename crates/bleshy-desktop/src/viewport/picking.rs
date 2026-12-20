//! Exact 3D raycast picking and world-to-screen projection matching `bleshy_scene::Camera`.

use bleshy_core::ObjectId;
use bleshy_math::{Aabb, Mat4, Transform, Vec3};
use bleshy_scene::Camera;
use eframe::egui::{self, Pos2, Rect, vec2};
use serde_json::Value;
use std::collections::HashSet;

/// Per-part geometry and hierarchy metadata kept for sub-pixel raycast picking,
/// component selection (vertex/edge/face), and transform scope gizmos.
#[derive(Debug, Default)]
pub struct PickMesh {
    pub object_id: Option<ObjectId>,
    pub targets: Vec<(String, Value, Transform)>,
    pub points: Vec<Vec3>,
    pub faces: Vec<Vec<u32>>,
    pub aabb: Aabb,
    pub center: Vec3,
    pub editable: bool,
}

impl PickMesh {
    pub fn recompute_bounds(&mut self) {
        let mut aabb = Aabb::EMPTY;
        for &p in &self.points {
            aabb.expand_point(p);
        }
        self.aabb = aabb;
        self.center = if aabb.is_empty() {
            Vec3::ZERO
        } else {
            aabb.center()
        };
    }
}

/// Generate a world-space picking ray `(origin, unit_dir)` from a pointer position in `rect`,
/// matching both Perspective and Orthographic projections of `camera`.
#[must_use]
pub fn camera_ray(camera: &Camera, rect: Rect, pos: Pos2) -> Option<(Vec3, Vec3)> {
    let w = rect.width();
    let h = rect.height();
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let u = ((pos.x - rect.left()) / w).clamp(0.0, 1.0);
    let v = ((pos.y - rect.top()) / h).clamp(0.0, 1.0);
    let ndc_x = u * 2.0 - 1.0;
    let ndc_y = 1.0 - v * 2.0;

    let vp = camera.view_proj(w / h);
    if vp.determinant().abs() < 1e-12 {
        return None;
    }
    let inv_vp = vp.inverse();

    let near_h = inv_vp * bleshy_math::Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_h = inv_vp * bleshy_math::Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    if near_h.w.abs() < 1e-6 || far_h.w.abs() < 1e-6 {
        return None;
    }
    let near_p = near_h.truncate() / near_h.w;
    let far_p = far_h.truncate() / far_h.w;
    let dir = (far_p - near_p).normalize_or_zero();
    if dir.length_squared() < 0.5 {
        return None;
    }
    Some((near_p, dir))
}

/// Project a 3D world-space point into viewport logical screen coordinates inside `rect`.
#[must_use]
pub fn project_point(view_proj: Mat4, rect: Rect, world: Vec3) -> Option<Pos2> {
    let clip = view_proj * world.extend(1.0);
    if clip.w <= 1e-5 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    let x = rect.left() + (ndc.x * 0.5 + 0.5) * rect.width();
    let y = rect.top() + (0.5 - ndc.y * 0.5) * rect.height();
    Some(egui::pos2(x, y))
}

/// Slab-method ray vs AABB test returning `Some(t_near)` if intersected in front of ray origin.
#[must_use]
pub fn ray_aabb(origin: Vec3, inv_dir: Vec3, aabb: &Aabb) -> Option<f32> {
    if aabb.is_empty() {
        return None;
    }
    let t0 = (aabb.min - origin) * inv_dir;
    let t1 = (aabb.max - origin) * inv_dir;
    let tmin_v = t0.min(t1);
    let tmax_v = t0.max(t1);
    let tmin = tmin_v.x.max(tmin_v.y).max(tmin_v.z);
    let tmax = tmax_v.x.min(tmax_v.y).min(tmax_v.z);
    if tmax >= tmin.max(0.0) {
        Some(tmin.max(0.0))
    } else {
        None
    }
}

/// Möller–Trumbore ray-triangle intersection (two-sided so thin/open meshes remain pickable).
#[must_use]
fn ray_triangle(origin: Vec3, dir: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<f32> {
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let h = dir.cross(e2);
    let a = e1.dot(h);
    if a.abs() < 1e-7 {
        return None;
    }
    let f = 1.0 / a;
    let s = origin - v0;
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * dir.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * e2.dot(q);
    (t > 1e-5).then_some(t)
}

/// Intersect ray with all visible meshes using AABB pruning + Möller–Trumbore tests.
/// Returns `(part_index, face_index, world_hit_point)` for the closest hit.
#[must_use]
pub fn pick_scene(
    meshes: &[PickMesh],
    hidden: &HashSet<usize>,
    origin: Vec3,
    dir: Vec3,
) -> Option<(usize, usize, Vec3)> {
    let inv_dir = Vec3::new(
        if dir.x.abs() > 1e-8 { 1.0 / dir.x } else { 1e8 },
        if dir.y.abs() > 1e-8 { 1.0 / dir.y } else { 1e8 },
        if dir.z.abs() > 1e-8 { 1.0 / dir.z } else { 1e8 },
    );

    let mut candidates: Vec<(f32, usize)> = Vec::new();
    for (i, m) in meshes.iter().enumerate() {
        if hidden.contains(&i) {
            continue;
        }
        if let Some(t_box) = ray_aabb(origin, inv_dir, &m.aabb) {
            candidates.push((t_box, i));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut best_t = f32::INFINITY;
    let mut best_hit: Option<(usize, usize)> = None;

    for (t_box, i) in candidates {
        if t_box > best_t {
            break;
        }
        let m = &meshes[i];
        for (face_idx, face) in m.faces.iter().enumerate() {
            if face.len() < 3 {
                continue;
            }
            let Some(&p0) = m.points.get(face[0] as usize) else {
                continue;
            };
            for k in 2..face.len() {
                let (Some(&p1), Some(&p2)) = (
                    m.points.get(face[k - 1] as usize),
                    m.points.get(face[k] as usize),
                ) else {
                    continue;
                };
                if let Some(t) = ray_triangle(origin, dir, p0, p1, p2)
                    && t < best_t
                {
                    best_t = t;
                    best_hit = Some((i, face_idx));
                }
            }
        }
    }

    best_hit.map(|(part, face)| (part, face, origin + dir * best_t))
}

/// Select the closest vertex, edge, or full face on an editable mesh in screen space.
#[must_use]
pub fn pick_component(
    mesh: &PickMesh,
    face_idx: usize,
    mode: usize,
    view_proj: Mat4,
    rect: Rect,
    pointer: Pos2,
) -> Vec<u32> {
    if !mesh.editable || mode == 0 {
        return Vec::new();
    }
    let Some(face) = mesh.faces.get(face_idx) else {
        return Vec::new();
    };
    if mode == 3 {
        return face.clone();
    }
    let pt = |k: u32| {
        mesh.points
            .get(k as usize)
            .and_then(|&w| project_point(view_proj, rect, w))
            .map(|p| vec2(p.x, p.y))
    };
    let cursor = vec2(pointer.x, pointer.y);
    let mut best = f32::INFINITY;
    let mut picked = Vec::new();
    for k in 0..face.len() {
        let a = face[k];
        let b = face[(k + 1) % face.len()];
        let (Some(pa), Some(pb)) = (pt(a), pt(b)) else {
            continue;
        };
        let d = if mode == 2 {
            let ab = pb - pa;
            let t = ((cursor - pa).dot(ab) / ab.length_sq().max(1e-4)).clamp(0.0, 1.0);
            (pa + ab * t - cursor).length()
        } else {
            (pa - cursor).length()
        };
        if d < best {
            best = d;
            picked = if mode == 1 { vec![a] } else { vec![a, b] };
        }
    }
    picked
}
