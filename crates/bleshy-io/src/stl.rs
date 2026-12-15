//! Binary and ASCII STL importer & binary STL exporter with strict triangle budget limits.

use crate::{read_bounded_bytes, validate_safe_path};
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, ResourceBudgets};
use bleshy_math::{Vec3, is_finite_vec3, triangle_normal};
use bleshy_mesh::RenderMesh;
use std::path::Path;

/// Export `RenderMesh` to compact binary STL format.
pub fn export_stl_binary(mesh: &RenderMesh, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    let tcount = mesh.triangle_count();
    let mut buf = Vec::with_capacity(84 + tcount * 50);
    let mut header = [0u8; 80];
    let banner = b"Bleshy Binary STL Export";
    header[..banner.len()].copy_from_slice(banner);
    buf.extend_from_slice(&header);
    buf.extend_from_slice(&(tcount as u32).to_le_bytes());

    for tri in mesh.indices.chunks_exact(3) {
        let a = mesh.positions[tri[0] as usize];
        let b = mesh.positions[tri[1] as usize];
        let c = mesh.positions[tri[2] as usize];
        let n = triangle_normal(a, b, c);
        for v in [n, a, b, c] {
            buf.extend_from_slice(&v.x.to_le_bytes());
            buf.extend_from_slice(&v.y.to_le_bytes());
            buf.extend_from_slice(&v.z.to_le_bytes());
        }
        buf.extend_from_slice(&0u16.to_le_bytes());
    }
    std::fs::write(path, buf)?;
    Ok(())
}

/// Import binary or ASCII STL with upfront triangle-count and finiteness validation.
pub fn import_stl(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<RenderMesh> {
    let bytes = read_bounded_bytes(path, budgets)?;
    import_stl_from_bytes(&bytes, budgets)
}

/// Parse an in-memory binary or ASCII STL slice enforcing `ResourceBudgets`.
pub fn import_stl_from_bytes(bytes: &[u8], budgets: &ResourceBudgets) -> BleshyResult<RenderMesh> {
    budgets.check_file_size(bytes.len())?;
    if bytes.len() >= 84 {
        let tri_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if 84usize.saturating_add(tri_count.saturating_mul(50)) == bytes.len() {
            return parse_stl_binary(bytes, tri_count, budgets);
        }
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| BleshyError::new(ErrorCode::SerializationError, "malformed STL file"))?;
    parse_stl_ascii(text, budgets)
}

fn parse_stl_binary(
    bytes: &[u8],
    tri_count: usize,
    budgets: &ResourceBudgets,
) -> BleshyResult<RenderMesh> {
    budgets.check_triangles(tri_count)?;
    let mut mesh = RenderMesh::empty();
    mesh.positions
        .reserve(tri_count.saturating_mul(3).min(budgets.max_vertices));
    mesh.normals
        .reserve(tri_count.saturating_mul(3).min(budgets.max_vertices));
    mesh.indices.reserve(tri_count.saturating_mul(3));

    let read_vec = |off: usize| -> BleshyResult<Vec3> {
        let x = f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        let y = f32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
        let z = f32::from_le_bytes(bytes[off + 8..off + 12].try_into().unwrap());
        let v = Vec3::new(x, y, z);
        if !is_finite_vec3(v) {
            return Err(BleshyError::new(
                ErrorCode::InvalidGeometry,
                "non-finite vertex in STL",
            ));
        }
        Ok(v)
    };

    for t in 0..tri_count {
        let base = 84 + t * 50;
        let a = read_vec(base + 12)?;
        let b = read_vec(base + 24)?;
        let c = read_vec(base + 36)?;
        let n = triangle_normal(a, b, c);
        let idx = mesh.positions.len() as u32;
        mesh.positions.extend_from_slice(&[a, b, c]);
        mesh.normals.extend_from_slice(&[n, n, n]);
        mesh.indices.extend_from_slice(&[idx, idx + 1, idx + 2]);
    }
    mesh.deduplicate_vertices(1e-6);
    budgets.check_vertices(mesh.vertex_count())?;
    mesh.ensure_consistent_attributes();
    Ok(mesh)
}

fn parse_stl_ascii(text: &str, budgets: &ResourceBudgets) -> BleshyResult<RenderMesh> {
    if text.contains('\0') || !text.trim_start().starts_with("solid") {
        return Err(BleshyError::new(
            ErrorCode::SerializationError,
            "malformed STL: not valid binary size and missing ASCII 'solid' header",
        ));
    }
    let mut mesh = RenderMesh::empty();
    let mut tri_buf = Vec::with_capacity(3);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("vertex") {
            let mut p = rest.split_whitespace();
            let x: f32 = p
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| BleshyError::new(ErrorCode::SerializationError, "bad STL vertex"))?;
            let y: f32 = p
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| BleshyError::new(ErrorCode::SerializationError, "bad STL vertex"))?;
            let z: f32 = p
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| BleshyError::new(ErrorCode::SerializationError, "bad STL vertex"))?;
            let v = Vec3::new(x, y, z);
            if !is_finite_vec3(v) {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGeometry,
                    "non-finite ASCII STL vertex",
                ));
            }
            tri_buf.push(v);
            if tri_buf.len() == 3 {
                let idx = mesh.positions.len() as u32;
                let n = triangle_normal(tri_buf[0], tri_buf[1], tri_buf[2]);
                mesh.positions.extend_from_slice(&tri_buf);
                mesh.normals.extend_from_slice(&[n, n, n]);
                mesh.indices.extend_from_slice(&[idx, idx + 1, idx + 2]);
                tri_buf.clear();
                budgets.check_triangles(mesh.triangle_count())?;
            }
        }
    }
    mesh.deduplicate_vertices(1e-6);
    budgets.check_vertices(mesh.vertex_count())?;
    mesh.ensure_consistent_attributes();
    Ok(mesh)
}
