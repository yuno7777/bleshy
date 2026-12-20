//! Native Bleshy JSON serialization for scenes (`.bscene.json`) and standalone assets (`.basset.json`).

use crate::{read_bounded_bytes, validate_safe_path};
use bleshy_core::{AssetId, BleshyError, BleshyResult, ErrorCode, FORMAT_VERSION, ResourceBudgets};
use bleshy_material::MaterialDefinition;
use bleshy_mesh::{EditableMesh, RenderMesh};
use bleshy_scene::Scene;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Native standalone asset container preserving both editable and render geometry plus materials.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeAsset {
    pub format_version: u32,
    pub id: AssetId,
    pub name: String,
    pub editable: Option<EditableMesh>,
    pub render: RenderMesh,
    pub materials: Vec<MaterialDefinition>,
}

pub fn save_native_scene(scene: &Scene, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    let json = serde_json::to_string_pretty(scene)?;
    std::fs::write(path, json)?;
    Ok(())
}

pub fn load_native_scene(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<Scene> {
    let bytes = read_bounded_bytes(path, budgets)?;
    load_native_scene_from_bytes(&bytes, budgets)
}

/// Deserialize and strictly validate an in-memory `.bscene.json` byte slice.
pub fn load_native_scene_from_bytes(
    bytes: &[u8],
    budgets: &ResourceBudgets,
) -> BleshyResult<Scene> {
    budgets.check_file_size(bytes.len())?;
    let mut scene: Scene = serde_json::from_slice(bytes)?;
    if scene.format_version > FORMAT_VERSION {
        return Err(BleshyError::new(
            ErrorCode::UnsupportedFormat,
            format!(
                "scene format_version {} is newer than supported version {FORMAT_VERSION}",
                scene.format_version
            ),
        ));
    }
    for asset in scene.meshes.values() {
        asset.render.validate_basic(budgets)?;
        if let Some(ref em) = asset.editable {
            validate_editable_bounds(em, budgets)?;
        }
    }
    let mut total_tex_bytes = 0usize;
    for tex in scene.textures.values() {
        budgets.check_texture_dimensions(tex.width, tex.height, 4)?;
        let expected = (tex.width as usize)
            .checked_mul(tex.height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| BleshyError::budget_exceeded("texture byte overflow", "check file"))?;
        if tex.data.len() != expected {
            return Err(BleshyError::new(
                ErrorCode::SerializationError,
                format!(
                    "texture '{}' byte buffer length {} does not match {}x{} RGBA8 ({expected})",
                    tex.name,
                    tex.data.len(),
                    tex.width,
                    tex.height
                ),
            ));
        }
        total_tex_bytes = total_tex_bytes.saturating_add(tex.memory_bytes());
        if total_tex_bytes > budgets.max_scene_texture_bytes {
            return Err(BleshyError::budget_exceeded(
                "deserialized scene exceeds max_scene_texture_bytes",
                "reduce texture resolutions",
            ));
        }
    }
    for def in scene.materials.definitions.values() {
        def.validate()?;
        if let Some(ref graph) = def.graph {
            let _ = graph.validate(budgets)?;
        }
    }
    scene.validate_hierarchy(budgets)?;
    bleshy_scene::validate_scene_contact_constraints(&scene)?;
    scene.update_world_transforms();
    Ok(scene)
}

fn validate_editable_bounds(em: &EditableMesh, budgets: &ResourceBudgets) -> BleshyResult<()> {
    budgets.check_vertices(em.vertices.len())?;
    budgets.check_triangles(em.faces.len().saturating_mul(2))?;
    let vlen = em.vertices.len() as u32;
    for (vi, v) in em.vertices.iter().enumerate() {
        if !bleshy_math::is_finite_vec3(v.position) {
            return Err(BleshyError::new(
                ErrorCode::InvalidGeometry,
                format!("editable vertex[{vi}] has non-finite position"),
            ));
        }
    }
    for (fi, f) in em.faces.iter().enumerate() {
        for &idx in &f.vertices {
            if idx >= vlen {
                return Err(BleshyError::new(
                    ErrorCode::InvalidGeometry,
                    format!("editable face[{fi}] references out-of-bounds vertex {idx}"),
                ));
            }
        }
    }
    Ok(())
}

pub fn save_native_asset(asset: &NativeAsset, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    let json = serde_json::to_string_pretty(asset)?;
    std::fs::write(path, json)?;
    Ok(())
}

pub fn load_native_asset(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<NativeAsset> {
    let bytes = read_bounded_bytes(path, budgets)?;
    let asset: NativeAsset = serde_json::from_slice(&bytes)?;
    if asset.format_version > FORMAT_VERSION {
        return Err(BleshyError::new(
            ErrorCode::UnsupportedFormat,
            format!(
                "asset format_version {} exceeds {FORMAT_VERSION}",
                asset.format_version
            ),
        ));
    }
    asset.render.validate_basic(budgets)?;
    Ok(asset)
}
