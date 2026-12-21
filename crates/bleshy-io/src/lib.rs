//! Security-hardened asset and scene I/O: native `.bscene.json`/`.basset.json`,
//! glTF 2.0, GLB, OBJ, and binary/ASCII STL with path-traversal and size budget guards.

#![forbid(unsafe_code)]

pub mod gltf_io;
pub mod godot;
pub mod native;
pub mod obj;
pub mod stl;

use bleshy_core::{BleshyError, BleshyResult, CoordinateSystem, ErrorCode, ResourceBudgets};
use bleshy_math::Transform;
use bleshy_mesh::RenderMesh;
use std::path::{Component, Path};

pub use gltf_io::{
    GlbSnapshot, copy_glb, export_glb, export_gltf, import_gltf_from_bytes, import_gltf_or_glb,
};
pub use native::{
    load_native_asset, load_native_scene, load_native_scene_from_bytes, save_native_asset,
    save_native_scene,
};
pub use obj::{export_obj, import_obj, parse_obj_str};
pub use stl::{export_stl_binary, import_stl, import_stl_from_bytes};

/// Reject null bytes and parent-directory (`..`) path traversal components on untrusted paths.
pub fn validate_safe_path(path: &Path) -> BleshyResult<()> {
    let raw = path.to_string_lossy();
    if raw.contains('\0') {
        return Err(BleshyError::security("path contains NUL byte"));
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(BleshyError::security(format!(
                "path '{}' contains disallowed parent traversal ('..')",
                raw
            )));
        }
    }
    Ok(())
}

/// Convert a mesh between Z-up and Y-up coordinate conventions and apply uniform unit scaling.
pub fn convert_coordinates(
    mesh: &mut RenderMesh,
    from: CoordinateSystem,
    to: CoordinateSystem,
    unit_scale: f32,
) {
    let s = if unit_scale.is_finite() && unit_scale > 0.0 {
        unit_scale
    } else {
        1.0
    };
    let convert_v = |v: bleshy_math::Vec3| -> bleshy_math::Vec3 {
        match (from, to) {
            (CoordinateSystem::RightHandedZUp, CoordinateSystem::RightHandedYUp) => {
                Transform::z_up_to_y_up(v)
            }
            (CoordinateSystem::RightHandedYUp, CoordinateSystem::RightHandedZUp) => {
                Transform::y_up_to_z_up(v)
            }
            _ => v,
        }
    };
    for p in &mut mesh.positions {
        *p = convert_v(*p) * s;
    }
    for n in &mut mesh.normals {
        *n = convert_v(*n).normalize_or_zero();
    }
    mesh.generate_tangents();
}

/// Read file bytes while enforcing `ResourceBudgets::max_import_file_bytes`.
pub(crate) fn read_bounded_bytes(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<Vec<u8>> {
    validate_safe_path(path)?;
    let meta = std::fs::metadata(path)?;
    budgets.check_file_size(meta.len() as usize)?;
    let data = std::fs::read(path)?;
    budgets.check_file_size(data.len())?;
    Ok(data)
}

/// Format auto-detection based on file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetFormat {
    Glb,
    Gltf,
    Obj,
    Stl,
    NativeAsset,
    NativeScene,
}

impl AssetFormat {
    pub fn from_path(path: &Path) -> BleshyResult<Self> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if name.ends_with(".bscene.json") || ext == "bscene" {
            return Ok(Self::NativeScene);
        }
        if name.ends_with(".basset.json") {
            return Ok(Self::NativeAsset);
        }
        match ext.as_str() {
            "glb" => Ok(Self::Glb),
            "gltf" => Ok(Self::Gltf),
            "obj" => Ok(Self::Obj),
            "stl" => Ok(Self::Stl),
            "json" => Ok(Self::NativeAsset),
            _ => Err(BleshyError::new(
                ErrorCode::UnsupportedFormat,
                format!("unsupported asset extension '.{ext}'"),
            )),
        }
    }
}
