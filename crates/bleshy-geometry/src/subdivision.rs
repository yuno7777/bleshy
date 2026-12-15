//! Catmull-Clark quad/n-gon subdivision, Loop triangle subdivision, and Laplacian, Taubin
//! (volume-preserving), and feature-aware smoothing — all strictly budget-checked.

use bleshy_core::{BleshyResult, ResourceBudgets};
use bleshy_math::{Vec2, Vec3};
use bleshy_mesh::{EdgeClassification, EditFace, EditVertex, EditableMesh};
use std::collections::HashMap;

/// Catmull-Clark subdivision preserving boundaries, crease sharpness weights, UVs, and regions.
pub fn catmull_clark(
    mesh: &EditableMesh,
    levels: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if levels == 0 {
        return Ok(mesh.clone());
    }
    budgets.check_subdivision(mesh.faces.len(), levels)?;
    let mut current = mesh.clone();
    for _ in 0..levels {
        current = catmull_clark_step(&current, budgets)?;
    }
    Ok(current)
}

fn catmull_clark_step(
    mesh: &EditableMesh,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    let topo = mesh.build_topology();
    let v_count = mesh.vertices.len();
    let f_count = mesh.faces.len();

    let mut out = EditableMesh {
        material_slots: mesh.material_slots.clone(),
        revision: mesh.revision.next(),
        ..EditableMesh::empty()
    };

    // 1. Face points (average of face vertices)
    let mut face_pts = Vec::with_capacity(f_count);
    for face in &mesh.faces {
        let k = face.vertices.len().max(1) as f32;
        let mut p = Vec3::ZERO;
        let mut uv = Vec2::ZERO;
        let mut col = [0.0_f32; 4];
        for &vi in &face.vertices {
            let v = &mesh.vertices[vi as usize];
            p += v.position;
            uv += v.uv;
            for c in 0..4 {
                col[c] += v.color[c];
            }
        }
        face_pts.push(
            out.add_vertex(EditVertex::new(p / k).with_uv(uv / k).with_color([
                col[0] / k,
                col[1] / k,
                col[2] / k,
                col[3] / k,
            ])),
        );
    }

    // 2. Edge points (boundary / hard crease -> midpoint; interior -> average of endpoints + adjacent face points)
    let mut edge_pts: HashMap<(u32, u32), u32> = HashMap::with_capacity(topo.edge_faces.len());
    for (&(a, b), adj_faces) in &topo.edge_faces {
        let va = &mesh.vertices[a as usize];
        let vb = &mesh.vertices[b as usize];
        let mid_p = (va.position + vb.position) * 0.5;
        let mid_uv = (va.uv + vb.uv) * 0.5;
        let mid_col = [
            0.5 * (va.color[0] + vb.color[0]),
            0.5 * (va.color[1] + vb.color[1]),
            0.5 * (va.color[2] + vb.color[2]),
            0.5 * (va.color[3] + vb.color[3]),
        ];
        let is_boundary =
            topo.edge_classifications.get(&(a, b)) == Some(&EdgeClassification::Boundary);
        let crease = mesh.crease_weight(a, b);
        let pos = if is_boundary || adj_faces.len() != 2 || crease >= 1.0 {
            mid_p
        } else {
            let fp0 = out.vertices[face_pts[adj_faces[0] as usize] as usize].position;
            let fp1 = out.vertices[face_pts[adj_faces[1] as usize] as usize].position;
            let smooth_p = (va.position + vb.position + fp0 + fp1) * 0.25;
            smooth_p.lerp(mid_p, crease)
        };
        let id = out.add_vertex(EditVertex::new(pos).with_uv(mid_uv).with_color(mid_col));
        edge_pts.insert((a, b), id);
    }

    // 3. Updated original vertices
    let mut new_orig = Vec::with_capacity(v_count);
    for vi in 0..v_count {
        let v = &mesh.vertices[vi];
        let inc_faces = &topo.vertex_faces[vi];
        let neighbors = &topo.vertex_neighbors[vi];
        let boundary_neighbors: Vec<u32> = neighbors
            .iter()
            .copied()
            .filter(|&nb| {
                let key = if (vi as u32) < nb {
                    (vi as u32, nb)
                } else {
                    (nb, vi as u32)
                };
                topo.edge_classifications.get(&key) == Some(&EdgeClassification::Boundary)
                    || mesh.crease_weight(vi as u32, nb) > 0.5
            })
            .collect();

        let new_pos = if boundary_neighbors.len() == 2 {
            // Smooth boundary/crease rule: 1/8 * (n0 + n1) + 3/4 * P
            let p0 = mesh.vertices[boundary_neighbors[0] as usize].position;
            let p1 = mesh.vertices[boundary_neighbors[1] as usize].position;
            v.position * 0.75 + (p0 + p1) * 0.125
        } else if !boundary_neighbors.is_empty() || inc_faces.is_empty() || neighbors.len() < 3 {
            // Corner or isolated vertex stays pinned
            v.position
        } else {
            let n = neighbors.len() as f32;
            let f_avg: Vec3 = inc_faces
                .iter()
                .map(|&fi| out.vertices[face_pts[fi as usize] as usize].position)
                .sum::<Vec3>()
                / inc_faces.len() as f32;
            let r_avg: Vec3 = neighbors
                .iter()
                .map(|&nb| (v.position + mesh.vertices[nb as usize].position) * 0.5)
                .sum::<Vec3>()
                / n;
            (f_avg + r_avg * 2.0 + v.position * (n - 3.0)) / n
        };
        new_orig.push(out.add_vertex(EditVertex::new(new_pos).with_uv(v.uv).with_color(v.color)));
    }

    // 4. Emit 1 quad per face corner and propagate diminished creases
    for (fi, face) in mesh.faces.iter().enumerate() {
        let k = face.vertices.len();
        let fp = face_pts[fi];
        for i in 0..k {
            let prev = face.vertices[(i + k - 1) % k];
            let cur = face.vertices[i];
            let next = face.vertices[(i + 1) % k];
            let e_prev = edge_pts[&canon(prev, cur)];
            let e_next = edge_pts[&canon(cur, next)];
            out.add_face(EditFace {
                vertices: vec![new_orig[cur as usize], e_next, fp, e_prev],
                material_slot: face.material_slot,
                region: face.region.clone(),
                smooth_group: if face.smooth_group == 0 {
                    1
                } else {
                    face.smooth_group
                },
            });
        }
    }

    // Propagate reduced crease weights across split sub-edges
    for (&(a, b), &w) in &mesh.creases {
        let next_w = (w - 0.25).max(0.0);
        if next_w > 0.0
            && let Some(&ep) = edge_pts.get(&(a, b))
        {
            out.set_crease(new_orig[a as usize], ep, next_w);
            out.set_crease(ep, new_orig[b as usize], next_w);
        }
    }

    budgets.check_vertices(out.vertices.len())?;
    budgets.check_triangles(out.faces.len() * 2)?;
    Ok(out)
}

/// Loop subdivision for triangle meshes (triangulates non-triangle faces first) using Warren weights.
pub fn loop_subdivide(
    mesh: &EditableMesh,
    levels: u32,
    budgets: &ResourceBudgets,
) -> BleshyResult<EditableMesh> {
    if levels == 0 {
        return Ok(mesh.clone());
    }
    budgets.check_subdivision(mesh.faces.len(), levels)?;
    // Ensure triangle topology first via RenderMesh roundtrip if any n-gon exists.
    let mut current = if mesh.faces.iter().any(|f| f.vertices.len() != 3) {
        EditableMesh::from_render_mesh(&mesh.to_render_mesh())
    } else {
        mesh.clone()
    };

    for _ in 0..levels {
        current = loop_step(&current, budgets)?;
    }
    Ok(current)
}

fn loop_step(mesh: &EditableMesh, budgets: &ResourceBudgets) -> BleshyResult<EditableMesh> {
    let topo = mesh.build_topology();
    let vcount = mesh.vertices.len();
    let mut out = EditableMesh {
        material_slots: mesh.material_slots.clone(),
        revision: mesh.revision.next(),
        ..EditableMesh::empty()
    };

    // Even vertices (updated original vertices)
    let mut even_ids = Vec::with_capacity(vcount);
    for vi in 0..vcount {
        let v = &mesh.vertices[vi];
        let neighbors = &topo.vertex_neighbors[vi];
        let b_nbs: Vec<u32> = neighbors
            .iter()
            .copied()
            .filter(|&nb| {
                topo.edge_classifications.get(&canon(vi as u32, nb))
                    == Some(&EdgeClassification::Boundary)
            })
            .collect();
        let pos = if b_nbs.len() == 2 {
            v.position * 0.75
                + (mesh.vertices[b_nbs[0] as usize].position
                    + mesh.vertices[b_nbs[1] as usize].position)
                    * 0.125
        } else if !b_nbs.is_empty() || neighbors.is_empty() {
            v.position
        } else {
            let n = neighbors.len();
            let beta = if n == 3 {
                3.0 / 16.0
            } else {
                3.0 / (8.0 * n as f32)
            };
            let sum: Vec3 = neighbors
                .iter()
                .map(|&nb| mesh.vertices[nb as usize].position)
                .sum();
            v.position * (1.0 - n as f32 * beta) + sum * beta
        };
        even_ids.push(out.add_vertex(EditVertex::new(pos).with_uv(v.uv).with_color(v.color)));
    }

    // Odd vertices (one per edge)
    let mut odd_ids: HashMap<(u32, u32), u32> = HashMap::with_capacity(topo.edge_faces.len());
    for (&(a, b), adj_faces) in &topo.edge_faces {
        let va = &mesh.vertices[a as usize];
        let vb = &mesh.vertices[b as usize];
        let pos = if adj_faces.len() == 2 {
            let opp0 = opposite_vertex(&mesh.faces[adj_faces[0] as usize].vertices, a, b);
            let opp1 = opposite_vertex(&mesh.faces[adj_faces[1] as usize].vertices, a, b);
            if let (Some(o0), Some(o1)) = (opp0, opp1) {
                (va.position + vb.position) * 0.375
                    + (mesh.vertices[o0 as usize].position + mesh.vertices[o1 as usize].position)
                        * 0.125
            } else {
                (va.position + vb.position) * 0.5
            }
        } else {
            (va.position + vb.position) * 0.5
        };
        let uv = (va.uv + vb.uv) * 0.5;
        let id = out.add_vertex(EditVertex::new(pos).with_uv(uv).with_color(va.color));
        odd_ids.insert((a, b), id);
    }

    // Split each triangle into 4
    for face in &mesh.faces {
        if face.vertices.len() != 3 {
            continue;
        }
        let (a, b, c) = (face.vertices[0], face.vertices[1], face.vertices[2]);
        let ea = even_ids[a as usize];
        let eb = even_ids[b as usize];
        let ec = even_ids[c as usize];
        let o_ab = odd_ids[&canon(a, b)];
        let o_bc = odd_ids[&canon(b, c)];
        let o_ca = odd_ids[&canon(c, a)];
        for tri in [
            [ea, o_ab, o_ca],
            [eb, o_bc, o_ab],
            [ec, o_ca, o_bc],
            [o_ab, o_bc, o_ca],
        ] {
            out.add_face(EditFace {
                vertices: tri.to_vec(),
                material_slot: face.material_slot,
                region: face.region.clone(),
                smooth_group: 1,
            });
        }
    }

    budgets.check_vertices(out.vertices.len())?;
    budgets.check_triangles(out.faces.len())?;
    Ok(out)
}

/// Standard Laplacian smoothing (with optional boundary pinning).
pub fn smooth_laplacian(
    mesh: &mut EditableMesh,
    iterations: u32,
    lambda: f32,
    preserve_boundary: bool,
) {
    let topo = mesh.build_topology();
    let vcount = mesh.vertices.len();
    let pinned = boundary_mask(vcount, &topo, preserve_boundary);
    let lam = lambda.clamp(-0.9, 0.9);
    let mut scratch = vec![Vec3::ZERO; vcount];

    for _ in 0..iterations {
        for vi in 0..vcount {
            if pinned[vi] || topo.vertex_neighbors[vi].is_empty() {
                scratch[vi] = mesh.vertices[vi].position;
                continue;
            }
            let avg: Vec3 = topo.vertex_neighbors[vi]
                .iter()
                .map(|&nb| mesh.vertices[nb as usize].position)
                .sum::<Vec3>()
                / topo.vertex_neighbors[vi].len() as f32;
            scratch[vi] = mesh.vertices[vi].position.lerp(avg, lam);
        }
        for (v, p) in mesh.vertices.iter_mut().zip(&scratch) {
            v.position = *p;
        }
    }
    mesh.revision = mesh.revision.next();
}

/// Volume-preserving Taubin smoothing alternating shrink (`lambda > 0`) and inflate (`mu < -lambda`).
pub fn smooth_taubin(
    mesh: &mut EditableMesh,
    iterations: u32,
    lambda: f32,
    mu: f32,
    preserve_boundary: bool,
) {
    for _ in 0..iterations {
        smooth_laplacian(mesh, 1, lambda.abs().clamp(0.01, 0.7), preserve_boundary);
        smooth_laplacian(mesh, 1, -mu.abs().clamp(0.02, 0.75), preserve_boundary);
    }
}

/// Feature-aware smoothing that pins boundaries and attenuates displacement across sharp dihedral creases.
pub fn smooth_feature_aware(
    mesh: &mut EditableMesh,
    iterations: u32,
    lambda: f32,
    crease_angle_deg: f32,
    preserve_boundary: bool,
) {
    let topo = mesh.build_topology();
    let vcount = mesh.vertices.len();
    let pinned = boundary_mask(vcount, &topo, preserve_boundary);
    let cos_crease = crease_angle_deg.clamp(5.0, 175.0).to_radians().cos();
    let face_normals: Vec<Vec3> = (0..mesh.faces.len())
        .map(|fi| mesh.face_normal(fi))
        .collect();

    // Mark vertices sitting on sharp dihedral edges so their movement stays constrained.
    let mut sharp_vert = vec![false; vcount];
    for (&(a, b), adj) in &topo.edge_faces {
        if adj.len() == 2
            && face_normals[adj[0] as usize].dot(face_normals[adj[1] as usize]) < cos_crease
        {
            sharp_vert[a as usize] = true;
            sharp_vert[b as usize] = true;
        }
    }

    let lam = lambda.clamp(0.01, 0.6);
    let mut scratch = vec![Vec3::ZERO; vcount];
    for _ in 0..iterations {
        for vi in 0..vcount {
            if pinned[vi] || topo.vertex_neighbors[vi].is_empty() {
                scratch[vi] = mesh.vertices[vi].position;
                continue;
            }
            let factor = if sharp_vert[vi] { lam * 0.1 } else { lam };
            let avg: Vec3 = topo.vertex_neighbors[vi]
                .iter()
                .map(|&nb| mesh.vertices[nb as usize].position)
                .sum::<Vec3>()
                / topo.vertex_neighbors[vi].len() as f32;
            scratch[vi] = mesh.vertices[vi].position.lerp(avg, factor);
        }
        for (v, p) in mesh.vertices.iter_mut().zip(&scratch) {
            v.position = *p;
        }
    }
    mesh.revision = mesh.revision.next();
}

fn boundary_mask(vcount: usize, topo: &bleshy_mesh::HalfEdgeTopology, preserve: bool) -> Vec<bool> {
    let mut mask = vec![false; vcount];
    if preserve {
        for (&(a, b), &cls) in &topo.edge_classifications {
            if cls == EdgeClassification::Boundary {
                mask[a as usize] = true;
                mask[b as usize] = true;
            }
        }
    }
    mask
}

#[inline]
fn canon(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

fn opposite_vertex(verts: &[u32], a: u32, b: u32) -> Option<u32> {
    verts.iter().copied().find(|&v| v != a && v != b)
}
