//! Native Bleshy serialization for scenes (compact `.bscene.json` and binary `.bscene`)
//! and standalone assets (`.basset.json`).

use crate::{read_bounded_bytes, validate_safe_path};
use bleshy_core::{
    AssetId, BleshyError, BleshyResult, ErrorCode, FORMAT_VERSION, MeshId, ResourceBudgets,
    TextureId,
};
use bleshy_material::MaterialDefinition;
use bleshy_mesh::{EditableMesh, RenderMesh};
use bleshy_scene::Scene;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

const BINARY_SCENE_MAGIC: &[u8; 8] = b"BLSH\x01\x00\x00\x00";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct ByteRange {
    offset: u64,
    len: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MeshBinChunk {
    id: MeshId,
    positions: ByteRange,
    normals: ByteRange,
    tangents: ByteRange,
    uvs: ByteRange,
    colors: ByteRange,
    indices: ByteRange,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TexBinChunk {
    id: TextureId,
    data: ByteRange,
    mipmaps: Vec<(u32, u32, ByteRange)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BinarySceneHeader {
    scene: Scene,
    meshes: Vec<MeshBinChunk>,
    textures: Vec<TexBinChunk>,
}

/// Encode `scene` into Bleshy's compact little-endian binary `.bscene` container:
/// raw vertex/index/texture payloads stored via zero-copy `bytemuck` slices with a compact JSON manifest.
pub fn encode_binary_scene(scene: &Scene) -> BleshyResult<Vec<u8>> {
    let mut shell = scene.clone();
    let mut blob: Vec<u8> = Vec::new();
    let mut push_bytes = |bytes: &[u8]| -> ByteRange {
        // Align to 4 bytes for clean little-endian f32/u32 reads.
        let pad = (4 - (blob.len() % 4)) % 4;
        blob.resize(blob.len() + pad, 0);
        let offset = blob.len() as u64;
        blob.extend_from_slice(bytes);
        ByteRange {
            offset,
            len: bytes.len() as u64,
        }
    };

    let mut mesh_chunks = Vec::with_capacity(shell.meshes.len());
    for (&mid, asset) in &mut shell.meshes {
        let rm = &asset.render;
        let positions = push_bytes(bytemuck::cast_slice(&rm.positions));
        let normals = push_bytes(bytemuck::cast_slice(&rm.normals));
        let tangents = push_bytes(bytemuck::cast_slice(&rm.tangents));
        let uvs = push_bytes(bytemuck::cast_slice(&rm.uvs));
        let colors = push_bytes(bytemuck::cast_slice(&rm.colors));
        let indices = push_bytes(bytemuck::cast_slice(&rm.indices));
        mesh_chunks.push(MeshBinChunk {
            id: mid,
            positions,
            normals,
            tangents,
            uvs,
            colors,
            indices,
        });
        let mut stripped = (**rm).clone();
        stripped.positions.clear();
        stripped.normals.clear();
        stripped.tangents.clear();
        stripped.uvs.clear();
        stripped.colors.clear();
        stripped.indices.clear();
        asset.render = Arc::new(stripped);
    }

    let mut tex_chunks = Vec::with_capacity(shell.textures.len());
    for (&tid, tex_arc) in &mut shell.textures {
        let data = push_bytes(&tex_arc.data);
        let mut mipmaps = Vec::with_capacity(tex_arc.mipmaps.len());
        for m in &tex_arc.mipmaps {
            mipmaps.push((m.width, m.height, push_bytes(&m.data)));
        }
        tex_chunks.push(TexBinChunk {
            id: tid,
            data,
            mipmaps,
        });
        let mut stripped = (**tex_arc).clone();
        stripped.data.clear();
        stripped.mipmaps.clear();
        *tex_arc = Arc::new(stripped);
    }

    let header = BinarySceneHeader {
        scene: shell,
        meshes: mesh_chunks,
        textures: tex_chunks,
    };
    let header_json = serde_json::to_vec(&header)?;
    let mut out = Vec::with_capacity(16 + header_json.len() + blob.len());
    out.extend_from_slice(BINARY_SCENE_MAGIC);
    out.extend_from_slice(&(header_json.len() as u64).to_le_bytes());
    out.extend_from_slice(&header_json);
    out.extend_from_slice(&blob);
    Ok(out)
}

fn slice_range(blob: &[u8], range: ByteRange, elem_size: usize) -> BleshyResult<&[u8]> {
    let start = usize::try_from(range.offset).map_err(|_| {
        BleshyError::new(
            ErrorCode::SerializationError,
            "binary chunk offset overflow",
        )
    })?;
    let len = usize::try_from(range.len).map_err(|_| {
        BleshyError::new(
            ErrorCode::SerializationError,
            "binary chunk length overflow",
        )
    })?;
    let end = start.checked_add(len).ok_or_else(|| {
        BleshyError::new(ErrorCode::SerializationError, "binary chunk end overflow")
    })?;
    if end > blob.len() || (elem_size > 1 && len % elem_size != 0) {
        return Err(BleshyError::new(
            ErrorCode::SerializationError,
            format!(
                "invalid binary scene chunk range {start}..{end} (blob={})",
                blob.len()
            ),
        ));
    }
    Ok(&blob[start..end])
}

fn decode_pod_vec<T: bytemuck::Pod>(blob: &[u8], range: ByteRange) -> BleshyResult<Vec<T>> {
    let bytes = slice_range(blob, range, std::mem::size_of::<T>())?;
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    Ok(bytemuck::pod_collect_to_vec(bytes))
}

fn decode_binary_scene(bytes: &[u8]) -> BleshyResult<Scene> {
    if bytes.len() < 16 {
        return Err(BleshyError::new(
            ErrorCode::SerializationError,
            "truncated binary .bscene header",
        ));
    }
    let header_len = u64::from_le_bytes(bytes[8..16].try_into().unwrap()) as usize;
    let blob_start = 16usize.checked_add(header_len).ok_or_else(|| {
        BleshyError::new(
            ErrorCode::SerializationError,
            "binary scene header length overflow",
        )
    })?;
    if blob_start > bytes.len() {
        return Err(BleshyError::new(
            ErrorCode::SerializationError,
            "truncated binary .bscene manifest",
        ));
    }
    let header: BinarySceneHeader = serde_json::from_slice(&bytes[16..blob_start])?;
    let blob = &bytes[blob_start..];
    let mut scene = header.scene;

    for chunk in header.meshes {
        let asset = scene.meshes.get_mut(&chunk.id).ok_or_else(|| {
            BleshyError::new(
                ErrorCode::SerializationError,
                format!("binary mesh chunk references unknown mesh {}", chunk.id),
            )
        })?;
        let mut rm = (*asset.render).clone();
        rm.positions = decode_pod_vec(blob, chunk.positions)?;
        rm.normals = decode_pod_vec(blob, chunk.normals)?;
        rm.tangents = decode_pod_vec(blob, chunk.tangents)?;
        rm.uvs = decode_pod_vec(blob, chunk.uvs)?;
        rm.colors = decode_pod_vec(blob, chunk.colors)?;
        rm.indices = decode_pod_vec(blob, chunk.indices)?;
        asset.render = Arc::new(rm);
    }

    for chunk in header.textures {
        let tex_arc = scene.textures.get_mut(&chunk.id).ok_or_else(|| {
            BleshyError::new(
                ErrorCode::SerializationError,
                format!(
                    "binary texture chunk references unknown texture {}",
                    chunk.id
                ),
            )
        })?;
        let mut tex = (**tex_arc).clone();
        tex.data = slice_range(blob, chunk.data, 1)?.to_vec();
        tex.mipmaps = Vec::with_capacity(chunk.mipmaps.len());
        for (mw, mh, mr) in chunk.mipmaps {
            tex.mipmaps.push(bleshy_texture::texture::MipLevel {
                width: mw,
                height: mh,
                data: slice_range(blob, mr, 1)?.to_vec(),
            });
        }
        *tex_arc = Arc::new(tex);
    }

    Ok(scene)
}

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
    let is_binary = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bscene"));
    if is_binary {
        let bin = encode_binary_scene(scene)?;
        std::fs::write(path, bin)?;
    } else {
        let json = serde_json::to_vec(scene)?;
        std::fs::write(path, json)?;
    }
    Ok(())
}

pub fn load_native_scene(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<Scene> {
    let bytes = read_bounded_bytes(path, budgets)?;
    load_native_scene_from_bytes(&bytes, budgets)
}

/// Deserialize and strictly validate an in-memory `.bscene.json` or binary `.bscene` byte slice.
pub fn load_native_scene_from_bytes(
    bytes: &[u8],
    budgets: &ResourceBudgets,
) -> BleshyResult<Scene> {
    budgets.check_file_size(bytes.len())?;
    let mut scene: Scene = if bytes.starts_with(BINARY_SCENE_MAGIC) {
        decode_binary_scene(bytes)?
    } else {
        serde_json::from_slice(bytes)?
    };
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
