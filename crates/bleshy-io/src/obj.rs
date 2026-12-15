//! Pure-Rust Wavefront OBJ importer & exporter with strict size/budget validation.

use crate::{read_bounded_bytes, validate_safe_path};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use bleshy_math::{Vec2, Vec3};
use bleshy_mesh::{RenderMesh, Submesh};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// Export a `RenderMesh` to Wavefront OBJ preserving positions, UVs, normals, and submesh groups.
pub fn export_obj(mesh: &RenderMesh, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    let mut out = String::with_capacity(mesh.vertex_count() * 48 + mesh.triangle_count() * 24);
    out.push_str("# Exported by Bleshy\n");
    for p in &mesh.positions {
        let _ = writeln!(out, "v {:.6} {:.6} {:.6}", p.x, p.y, p.z);
    }
    for uv in &mesh.uvs {
        // Flip V to standard OBJ bottom-left UV origin.
        let _ = writeln!(out, "vt {:.6} {:.6}", uv.x, 1.0 - uv.y);
    }
    for n in &mesh.normals {
        let _ = writeln!(out, "vn {:.6} {:.6} {:.6}", n.x, n.y, n.z);
    }
    let has_uv = mesh.uvs.len() == mesh.positions.len();
    let has_n = mesh.normals.len() == mesh.positions.len();

    let submeshes = if mesh.submeshes.is_empty() {
        vec![Submesh {
            index_offset: 0,
            index_count: mesh.indices.len() as u32,
            material_slot: 0,
            region: "default".into(),
        }]
    } else {
        mesh.submeshes.clone()
    };

    for sub in &submeshes {
        let _ = writeln!(out, "g {}", sub.region);
        let start = sub.index_offset as usize;
        let end = (start + sub.index_count as usize).min(mesh.indices.len());
        for tri in mesh.indices[start..end].chunks_exact(3) {
            let (a, b, c) = (tri[0] + 1, tri[1] + 1, tri[2] + 1);
            match (has_uv, has_n) {
                (true, true) => {
                    let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
                }
                (true, false) => {
                    let _ = writeln!(out, "f {a}/{a} {b}/{b} {c}/{c}");
                }
                (false, true) => {
                    let _ = writeln!(out, "f {a}//{a} {b}//{b} {c}//{c}");
                }
                (false, false) => {
                    let _ = writeln!(out, "f {a} {b} {c}");
                }
            }
        }
    }
    std::fs::write(path, out)?;
    Ok(())
}

/// Import a Wavefront OBJ file safely into a validated `RenderMesh`.
pub fn import_obj(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<RenderMesh> {
    let bytes = read_bounded_bytes(path, budgets)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        BleshyError::new(ErrorCode::SerializationError, "OBJ file is not valid UTF-8")
    })?;
    parse_obj_str(text, budgets)
}

pub fn parse_obj_str(text: &str, budgets: &ResourceBudgets) -> BleshyResult<RenderMesh> {
    let mut raw_pos: Vec<Vec3> = Vec::new();
    let mut raw_uv: Vec<Vec2> = Vec::new();
    let mut raw_norm: Vec<Vec3> = Vec::new();

    let mut mesh = RenderMesh::empty();
    let mut vert_map: HashMap<(u32, u32, u32), u32> = HashMap::new();
    let mut cur_region = "default".to_string();
    let mut sub_start = 0u32;

    let flush_submesh = |mesh: &mut RenderMesh, start: &mut u32, region: &str| {
        let now = mesh.indices.len() as u32;
        if now > *start {
            mesh.submeshes.push(Submesh {
                index_offset: *start,
                index_count: now - *start,
                material_slot: 0,
                region: region.to_string(),
            });
            *start = now;
        }
    };

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(tag) = parts.next() else { continue };
        match tag {
            "v" => {
                let x = parse_f32(parts.next())?;
                let y = parse_f32(parts.next())?;
                let z = parse_f32(parts.next())?;
                raw_pos.push(Vec3::new(x, y, z));
                budgets.check_vertices(raw_pos.len())?;
            }
            "vt" => {
                let u = parse_f32(parts.next())?;
                let v = 1.0 - parse_f32(parts.next())?;
                raw_uv.push(Vec2::new(u, v));
            }
            "vn" => {
                let x = parse_f32(parts.next())?;
                let y = parse_f32(parts.next())?;
                let z = parse_f32(parts.next())?;
                raw_norm.push(Vec3::new(x, y, z).normalize_or_zero());
            }
            "g" | "o" => {
                flush_submesh(&mut mesh, &mut sub_start, &cur_region);
                cur_region = parts.next().unwrap_or("default").to_string();
            }
            "f" => {
                let mut face_verts = Vec::new();
                for tok in parts {
                    let mut segs = tok.split('/');
                    let pi = resolve_obj_idx(segs.next(), raw_pos.len())?;
                    let ti = segs
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(|s| resolve_obj_idx(Some(s), raw_uv.len()))
                        .transpose()?;
                    let ni = segs
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(|s| resolve_obj_idx(Some(s), raw_norm.len()))
                        .transpose()?;
                    let key = (
                        pi as u32,
                        ti.map_or(u32::MAX, |v| v as u32),
                        ni.map_or(u32::MAX, |v| v as u32),
                    );
                    let id = *vert_map.entry(key).or_insert_with(|| {
                        let nid = mesh.positions.len() as u32;
                        mesh.positions.push(raw_pos[pi]);
                        mesh.uvs.push(ti.map_or(Vec2::ZERO, |i| raw_uv[i]));
                        mesh.normals.push(ni.map_or(Vec3::ZERO, |i| raw_norm[i]));
                        mesh.colors.push([1.0, 1.0, 1.0, 1.0]);
                        nid
                    });
                    face_verts.push(id);
                }
                if face_verts.len() == 3 {
                    mesh.indices
                        .extend_from_slice(&[face_verts[0], face_verts[1], face_verts[2]]);
                    budgets.check_triangles(mesh.triangle_count())?;
                } else if face_verts.len() > 3 {
                    // Project polygon onto Newell normal plane and triangulate with earcutr (handles concave n-gons).
                    let k = face_verts.len();
                    let mut normal = Vec3::ZERO;
                    for i in 0..k {
                        let p0 = mesh.positions[face_verts[i] as usize];
                        let p1 = mesh.positions[face_verts[(i + 1) % k] as usize];
                        normal.x += (p0.y - p1.y) * (p0.z + p1.z);
                        normal.y += (p0.z - p1.z) * (p0.x + p1.x);
                        normal.z += (p0.x - p1.x) * (p0.y + p1.y);
                    }
                    let n = bleshy_math::normalize_safe(normal, Vec3::Y);
                    let (u_ax, v_ax) = bleshy_math::orthonormal_basis(n);
                    let origin = mesh.positions[face_verts[0] as usize];
                    let mut coords = Vec::with_capacity(k * 2);
                    for &vi in &face_verts {
                        let d = mesh.positions[vi as usize] - origin;
                        coords.push(d.dot(u_ax) as f64);
                        coords.push(d.dot(v_ax) as f64);
                    }
                    match earcutr::earcut(&coords, &[], 2) {
                        Ok(tris) if tris.len() >= 3 => {
                            for tri in tris.chunks_exact(3) {
                                mesh.indices.push(face_verts[tri[0]]);
                                mesh.indices.push(face_verts[tri[1]]);
                                mesh.indices.push(face_verts[tri[2]]);
                            }
                        }
                        _ => {
                            for i in 1..(k - 1) {
                                mesh.indices.push(face_verts[0]);
                                mesh.indices.push(face_verts[i]);
                                mesh.indices.push(face_verts[i + 1]);
                            }
                        }
                    }
                    budgets.check_triangles(mesh.triangle_count())?;
                }
            }
            _ => {}
        }
    }
    flush_submesh(&mut mesh, &mut sub_start, &cur_region);
    if raw_norm.is_empty() {
        mesh.recompute_smooth_normals();
    }
    mesh.ensure_consistent_attributes();
    mesh.validate_basic(budgets)?;
    Ok(mesh)
}

fn parse_f32(tok: Option<&str>) -> BleshyResult<f32> {
    let s =
        tok.ok_or_else(|| BleshyError::new(ErrorCode::SerializationError, "missing float in OBJ"))?;
    let v: f32 = s.parse().map_err(|_| {
        BleshyError::new(
            ErrorCode::SerializationError,
            format!("invalid float '{s}'"),
        )
    })?;
    if !v.is_finite() {
        return Err(BleshyError::new(
            ErrorCode::InvalidGeometry,
            "non-finite float in OBJ",
        ));
    }
    Ok(v)
}

fn resolve_obj_idx(tok: Option<&str>, len: usize) -> BleshyResult<usize> {
    let s =
        tok.ok_or_else(|| BleshyError::new(ErrorCode::SerializationError, "missing OBJ index"))?;
    let raw: isize = s.parse().map_err(|_| {
        BleshyError::new(
            ErrorCode::SerializationError,
            format!("invalid index '{s}'"),
        )
    })?;
    let idx = if raw > 0 {
        (raw - 1) as usize
    } else if raw < 0 {
        (len as isize + raw) as usize
    } else {
        return Err(BleshyError::new(
            ErrorCode::InvalidGeometry,
            "OBJ index 0 is invalid",
        ));
    };
    if idx >= len {
        return Err(BleshyError::new(
            ErrorCode::InvalidGeometry,
            format!("OBJ index {raw} out of bounds (len={len})"),
        ));
    }
    Ok(idx)
}
