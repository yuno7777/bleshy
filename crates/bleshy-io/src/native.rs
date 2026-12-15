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
    let mut scene: Scene = serde_json::from_slice(&bytes)?;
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
    }
    scene.update_world_transforms();
    Ok(scene)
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
