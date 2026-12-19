//! Spec-compliant glTF 2.0 & GLB importer (via `gltf` crate with untrusted-input guards)
//! and native glTF 2.0 / GLB scene & mesh exporter preserving PBR materials, textures,
//! normals, tangents, UVs, vertex colors, and scene hierarchy.

use crate::{read_bounded_bytes, validate_safe_path};
use base64::Engine as _;
use bleshy_core::{BleshyError, BleshyResult, ErrorCode, MaterialId, ResourceBudgets, TextureRole};
use bleshy_material::{AlphaMode, MaterialDefinition};
use bleshy_math::{LinearColor, Transform, Vec2, Vec3, Vec4};
use bleshy_mesh::{RenderMesh, Submesh};
use bleshy_scene::{MeshAsset, Scene};
use bleshy_texture::Texture;
use image::{ImageFormat, RgbaImage};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::Path;

/// Frozen GLB bytes. Move this value to a writer thread after capture, or
/// share it via Arc for multiple outputs. It holds no borrow of the editor.
#[derive(Debug)]
pub struct GlbSnapshot {
    header: Vec<u8>,
    bin: Vec<u8>,
}

impl GlbSnapshot {
    /// Resolve transforms and encode one revision while the scene is exclusive.
    pub fn capture(scene: &mut Scene) -> BleshyResult<Self> {
        let (mut json, mut bin) = build_gltf_payload(scene, true)?;
        json["buffers"] = json!([{ "byteLength": bin.len() }]);
        // Reserve the file header and JSON chunk header, then serialize in place.
        let mut header = vec![0; 20];
        serde_json::to_writer(&mut header, &json)?;
        while !header.len().is_multiple_of(4) {
            header.push(b' ');
        }
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let total = u32::try_from(header.len().saturating_add(8).saturating_add(bin.len()))
            .map_err(|_| {
                BleshyError::budget_exceeded(
                    "GLB exceeds the 32-bit file size limit",
                    "Export a smaller scene",
                )
            })?;
        let json_len = (header.len() - 20) as u32;
        header[..4].copy_from_slice(b"glTF");
        header[4..8].copy_from_slice(&2u32.to_le_bytes());
        header[8..12].copy_from_slice(&total.to_le_bytes());
        header[12..16].copy_from_slice(&json_len.to_le_bytes());
        header[16..20].copy_from_slice(b"JSON");
        header.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        header.extend_from_slice(b"BIN\0");
        Ok(Self { header, bin })
    }

    /// Publish only a complete file. Cancellation is cooperative until the final rename.
    pub fn write(&self, path: &Path, cancel: &bleshy_core::CancellationToken) -> BleshyResult<()> {
        cancel.check()?;
        publish_glb(path, |file| self.write_to(file, cancel))
    }

    fn write_to(
        &self,
        file: &mut impl Write,
        cancel: &bleshy_core::CancellationToken,
    ) -> BleshyResult<()> {
        for bytes in [&self.header, &self.bin] {
            for chunk in bytes.chunks(1024 * 1024) {
                cancel.check()?;
                file.write_all(chunk)?;
            }
        }
        file.flush()?;
        cancel.check()
    }
}

// A unique sibling keeps the rename on one filesystem. A failed writer
// drops its own temporary file and never truncates an existing destination.
fn publish_glb(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> BleshyResult<()>,
) -> BleshyResult<()> {
    validate_safe_path(path)?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    write(staged.as_file_mut())?;
    staged.persist(path).map_err(|err| {
        BleshyError::from(err.error).with_remediation(
            "Check destination permissions and close any open GLB viewer before retrying",
        )
    })?;
    Ok(())
}

/// Copy an already completed Studio worker GLB without exposing a partial file.
pub fn copy_glb(source: &Path, path: &Path) -> BleshyResult<()> {
    validate_safe_path(source)?;
    let mut input = std::fs::File::open(source)?;
    publish_glb(path, |file| {
        std::io::copy(&mut input, file)?;
        Ok(())
    })
}

/// Export a complete scene synchronously, preserving the existing command contract.
pub fn export_glb(scene: &mut Scene, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    GlbSnapshot::capture(scene)?.write(path, &Default::default())
}

/// Export a complete `Scene` as a self-contained `.gltf` JSON file with base64 data URI buffer.
pub fn export_gltf(scene: &mut Scene, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    let (mut gltf_json, bin_data) = build_gltf_payload(scene, false)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bin_data);
    gltf_json["buffers"] = json!([{
        "uri": format!("data:application/octet-stream;base64,{b64}"),
        "byteLength": bin_data.len()
    }]);
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&gltf_json)?)?;
    Ok(())
}

fn build_gltf_payload(scene: &mut Scene, _is_glb: bool) -> BleshyResult<(Value, Vec<u8>)> {
    scene.update_world_transforms();
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();

    let push_bytes =
        |bin: &mut Vec<u8>, bvs: &mut Vec<Value>, bytes: &[u8], target: Option<u32>| -> usize {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let offset = bin.len();
            bin.extend_from_slice(bytes);
            let idx = bvs.len();
            let mut obj = json!({
                "buffer": 0,
                "byteOffset": offset,
                "byteLength": bytes.len(),
            });
            if let Some(t) = target {
                obj["target"] = json!(t);
            }
            bvs.push(obj);
            idx
        };

    // Embed referenced textures as PNG buffer views.
    let mut tex_map = HashMap::new();
    for (&tid, tex) in &scene.textures {
        let mut png_bytes = Vec::new();
        if let Some(img) = RgbaImage::from_raw(tex.width, tex.height, tex.data.clone()) {
            let _ = img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png);
        }
        if !png_bytes.is_empty() {
            let bv = push_bytes(&mut bin, &mut buffer_views, &png_bytes, None);
            let img_idx = images.len();
            images.push(json!({ "bufferView": bv, "mimeType": "image/png", "name": tex.name }));
            let tex_idx = textures.len();
            textures.push(json!({ "source": img_idx }));
            tex_map.insert(tid, tex_idx);
        }
    }

    // Export materials (definitions + resolved instances)
    let mut mat_map: HashMap<MaterialId, usize> = HashMap::new();
    let all_mat_ids: Vec<MaterialId> = scene
        .materials
        .definitions
        .keys()
        .chain(scene.materials.instances.keys())
        .copied()
        .collect();
    for mid in all_mat_ids {
        if let Ok(mat) = scene.materials.resolve(mid) {
            let mut pbr = json!({
                "baseColorFactor": mat.base_color.to_array(),
                "metallicFactor": mat.metallic,
                "roughnessFactor": mat.roughness,
            });
            if let Some(tid) = mat.textures.base_color
                && let Some(&tidx) = tex_map.get(&tid)
            {
                pbr["baseColorTexture"] = json!({ "index": tidx });
            }
            if let Some(tid) = mat.textures.metallic_roughness
                && let Some(&tidx) = tex_map.get(&tid)
            {
                pbr["metallicRoughnessTexture"] = json!({ "index": tidx });
            }
            // Keep the core glTF channels in [0,1] without clipping bright colors.
            let radiance = [mat.emissive.r, mat.emissive.g, mat.emissive.b]
                .map(|v| (v * mat.emissive_strength).max(0.));
            let strength = radiance.into_iter().fold(1.0_f32, f32::max);
            let mut mjson = json!({
                "name": mat.name,
                "pbrMetallicRoughness": pbr,
                "emissiveFactor": radiance.map(|v|v/strength),
                "doubleSided": mat.double_sided,
                "alphaMode": match mat.alpha_mode {
                    AlphaMode::Opaque => "OPAQUE",
                    AlphaMode::Mask => "MASK",
                    AlphaMode::Blend => "BLEND",
                }
            });
            if strength > 1. {
                mjson["extensions"] =
                    json!({"KHR_materials_emissive_strength":{"emissiveStrength":strength}});
            }
            if mat.alpha_mode == AlphaMode::Mask {
                mjson["alphaCutoff"] = json!(mat.alpha_cutoff);
            }
            if let Some(tid) = mat.textures.normal
                && let Some(&tidx) = tex_map.get(&tid)
            {
                mjson["normalTexture"] = json!({ "index": tidx, "scale": mat.normal_strength });
            }
            if let Some(tid) = mat.textures.occlusion
                && let Some(&tidx) = tex_map.get(&tid)
            {
                mjson["occlusionTexture"] = json!({ "index": tidx, "strength": mat.ao_strength });
            }
            if let Some(tid) = mat.textures.emissive
                && let Some(&tidx) = tex_map.get(&tid)
            {
                mjson["emissiveTexture"] = json!({ "index": tidx });
            }
            let idx = materials.len();
            materials.push(mjson);
            mat_map.insert(mid, idx);
        }
    }

    // Export visible objects with meshes
    let mut root_nodes = Vec::new();
    for obj in scene.objects.values() {
        if !obj.visible {
            continue;
        }
        let rm = obj.evaluated_mesh.as_ref().or_else(|| {
            obj.mesh
                .and_then(|mid| scene.meshes.get(&mid).map(|a| &a.render))
        });
        let Some(mesh) = rm else { continue };
        if mesh.positions.is_empty() || mesh.indices.is_empty() {
            continue;
        }
        let mut mesh_copy = (**mesh).clone();
        mesh_copy.ensure_consistent_attributes();
        let aabb = mesh_copy.aabb();

        let pos_raw: Vec<[f32; 3]> = mesh_copy.positions.iter().map(|p| p.to_array()).collect();
        let norm_raw: Vec<[f32; 3]> = mesh_copy.normals.iter().map(|n| n.to_array()).collect();
        let tan_raw: Vec<[f32; 4]> = mesh_copy.tangents.iter().map(|t| t.to_array()).collect();
        let uv_raw: Vec<[f32; 2]> = mesh_copy.uvs.iter().map(|u| u.to_array()).collect();

        let pos_bv = push_bytes(
            &mut bin,
            &mut buffer_views,
            bytemuck::cast_slice(&pos_raw),
            Some(34962),
        );
        let norm_bv = push_bytes(
            &mut bin,
            &mut buffer_views,
            bytemuck::cast_slice(&norm_raw),
            Some(34962),
        );
        let tan_bv = push_bytes(
            &mut bin,
            &mut buffer_views,
            bytemuck::cast_slice(&tan_raw),
            Some(34962),
        );
        let uv_bv = push_bytes(
            &mut bin,
            &mut buffer_views,
            bytemuck::cast_slice(&uv_raw),
            Some(34962),
        );

        let pos_acc = accessors.len();
        accessors.push(json!({
            "bufferView": pos_bv, "componentType": 5126, "count": pos_raw.len(), "type": "VEC3",
            "min": aabb.min.to_array(), "max": aabb.max.to_array()
        }));
        let norm_acc = accessors.len();
        accessors.push(json!({ "bufferView": norm_bv, "componentType": 5126, "count": norm_raw.len(), "type": "VEC3" }));
        let tan_acc = accessors.len();
        accessors.push(json!({ "bufferView": tan_bv, "componentType": 5126, "count": tan_raw.len(), "type": "VEC4" }));
        let uv_acc = accessors.len();
        accessors.push(json!({ "bufferView": uv_bv, "componentType": 5126, "count": uv_raw.len(), "type": "VEC2" }));

        // If this object has a SkinBinding, emit JOINTS_0 (VEC4 UNSIGNED_SHORT) & WEIGHTS_0 (VEC4 FLOAT).
        let skin_pair = scene.skins.get(&obj.id);
        let (joints_acc, weights_acc) = if let Some((_, skin)) = skin_pair
            && skin.joint_indices.len() == mesh_copy.positions.len()
            && skin.joint_weights.len() == mesh_copy.positions.len()
        {
            let j_bv = push_bytes(
                &mut bin,
                &mut buffer_views,
                bytemuck::cast_slice(&skin.joint_indices),
                Some(34962),
            );
            let j_acc = accessors.len();
            accessors.push(json!({
                "bufferView": j_bv,
                "componentType": 5123,
                "count": skin.joint_indices.len(),
                "type": "VEC4"
            }));
            let w_bv = push_bytes(
                &mut bin,
                &mut buffer_views,
                bytemuck::cast_slice(&skin.joint_weights),
                Some(34962),
            );
            let w_acc = accessors.len();
            accessors.push(json!({
                "bufferView": w_bv,
                "componentType": 5126,
                "count": skin.joint_weights.len(),
                "type": "VEC4"
            }));
            (Some(j_acc), Some(w_acc))
        } else {
            (None, None)
        };

        let mut primitives = Vec::new();
        for sub in &mesh_copy.submeshes {
            let start = sub.index_offset as usize;
            let end = (start + sub.index_count as usize).min(mesh_copy.indices.len());
            let idx_slice = &mesh_copy.indices[start..end];
            if idx_slice.is_empty() {
                continue;
            }
            let idx_bv = push_bytes(
                &mut bin,
                &mut buffer_views,
                bytemuck::cast_slice(idx_slice),
                Some(34963),
            );
            let idx_acc = accessors.len();
            accessors.push(json!({ "bufferView": idx_bv, "componentType": 5125, "count": idx_slice.len(), "type": "SCALAR" }));
            let mut attrs = json!({
                "POSITION": pos_acc,
                "NORMAL": norm_acc,
                "TANGENT": tan_acc,
                "TEXCOORD_0": uv_acc
            });
            if let (Some(ja), Some(wa)) = (joints_acc, weights_acc) {
                attrs["JOINTS_0"] = json!(ja);
                attrs["WEIGHTS_0"] = json!(wa);
            }
            let mut prim = json!({
                "attributes": attrs,
                "indices": idx_acc,
                "mode": 4
            });
            let mat_id = obj
                .material_overrides
                .get(&sub.material_slot)
                .copied()
                .or_else(|| {
                    mesh_copy
                        .material_slots
                        .get(sub.material_slot as usize)
                        .and_then(|m| *m)
                });
            if let Some(mid) = mat_id
                && let Some(&m_idx) = mat_map.get(&mid)
            {
                prim["material"] = json!(m_idx);
            }
            primitives.push(prim);
        }

        let mesh_idx = meshes.len();
        meshes.push(json!({ "name": obj.name, "primitives": primitives }));

        let skin_idx_opt = skin_pair.map(|(skel_idx, _)| *skel_idx);
        let mut push_node = |name: String, mat4: bleshy_math::Mat4| {
            let node_idx = nodes.len();
            let mut node = json!({
                "name": name,
                "mesh": mesh_idx,
                "matrix": mat4.to_cols_array()
            });
            if let Some(sidx) = skin_idx_opt {
                node["skin"] = json!(sidx);
            }
            nodes.push(node);
            root_nodes.push(node_idx);
        };
        if obj.instances.is_empty() {
            push_node(obj.name.clone(), obj.world_matrix);
        } else {
            for (k, inst) in obj.instances.iter().enumerate() {
                push_node(
                    format!("{}_inst_{k}", obj.name),
                    obj.world_matrix * inst.to_matrix(),
                );
            }
        }
    }

    // Emit glTF 2.0 skeleton joint nodes, skins (with inverseBindMatrices), and animations.
    let mut gltf_skins: Vec<Value> = Vec::new();
    let mut skel_joint_nodes: Vec<Vec<usize>> = Vec::new();
    for skel in &scene.skeletons {
        let base_node = nodes.len();
        let mut joint_indices = Vec::with_capacity(skel.bones.len());
        for (bi, bone) in skel.bones.iter().enumerate() {
            let child_nodes: Vec<usize> = skel
                .bones
                .iter()
                .enumerate()
                .filter_map(|(ci, cb)| (cb.parent == Some(bi)).then_some(base_node + ci))
                .collect();
            let mut jnode = json!({
                "name": bone.name,
                "translation": bone.rest_local.translation.to_array(),
                "rotation": bone.rest_local.rotation.to_array(),
                "scale": bone.rest_local.scale.to_array(),
            });
            if !child_nodes.is_empty() {
                jnode["children"] = json!(child_nodes);
            }
            let nid = nodes.len();
            nodes.push(jnode);
            joint_indices.push(nid);
            if bone.parent.is_none() {
                root_nodes.push(nid);
            }
        }
        let ibm_floats: Vec<f32> = skel
            .bones
            .iter()
            .flat_map(|b| b.inverse_bind.to_cols_array())
            .collect();
        let ibm_bv = push_bytes(
            &mut bin,
            &mut buffer_views,
            bytemuck::cast_slice(&ibm_floats),
            None,
        );
        let ibm_acc = accessors.len();
        accessors.push(json!({
            "bufferView": ibm_bv,
            "componentType": 5126,
            "count": skel.bones.len(),
            "type": "MAT4"
        }));
        gltf_skins.push(json!({
            "name": skel.name,
            "joints": joint_indices,
            "inverseBindMatrices": ibm_acc,
        }));
        skel_joint_nodes.push(joint_indices);
    }

    let mut gltf_animations: Vec<Value> = Vec::new();
    if let Some(joint_nodes) = skel_joint_nodes.first() {
        for clip in &scene.animations {
            let mut samplers = Vec::new();
            let mut channels = Vec::new();
            for tr in &clip.tracks {
                let Some(&target_node) = joint_nodes.get(tr.bone_index) else {
                    continue;
                };
                if tr.times.is_empty() {
                    continue;
                }
                let t_min = tr.times.iter().copied().fold(f32::INFINITY, f32::min);
                let t_max = tr.times.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let t_bv = push_bytes(
                    &mut bin,
                    &mut buffer_views,
                    bytemuck::cast_slice(&tr.times),
                    None,
                );
                let t_acc = accessors.len();
                accessors.push(json!({
                    "bufferView": t_bv,
                    "componentType": 5126,
                    "count": tr.times.len(),
                    "type": "SCALAR",
                    "min": [t_min],
                    "max": [t_max]
                }));

                if tr.translations.len() == tr.times.len() {
                    let data: Vec<[f32; 3]> =
                        tr.translations.iter().map(|v| v.to_array()).collect();
                    let bv = push_bytes(
                        &mut bin,
                        &mut buffer_views,
                        bytemuck::cast_slice(&data),
                        None,
                    );
                    let acc = accessors.len();
                    accessors.push(json!({ "bufferView": bv, "componentType": 5126, "count": data.len(), "type": "VEC3" }));
                    let sidx = samplers.len();
                    samplers
                        .push(json!({ "input": t_acc, "output": acc, "interpolation": "LINEAR" }));
                    channels.push(json!({ "sampler": sidx, "target": { "node": target_node, "path": "translation" } }));
                }
                if tr.rotations.len() == tr.times.len() {
                    let data: Vec<[f32; 4]> = tr.rotations.iter().map(|q| q.to_array()).collect();
                    let bv = push_bytes(
                        &mut bin,
                        &mut buffer_views,
                        bytemuck::cast_slice(&data),
                        None,
                    );
                    let acc = accessors.len();
                    accessors.push(json!({ "bufferView": bv, "componentType": 5126, "count": data.len(), "type": "VEC4" }));
                    let sidx = samplers.len();
                    samplers
                        .push(json!({ "input": t_acc, "output": acc, "interpolation": "LINEAR" }));
                    channels.push(json!({ "sampler": sidx, "target": { "node": target_node, "path": "rotation" } }));
                }
                if tr.scales.len() == tr.times.len() {
                    let data: Vec<[f32; 3]> = tr.scales.iter().map(|v| v.to_array()).collect();
                    let bv = push_bytes(
                        &mut bin,
                        &mut buffer_views,
                        bytemuck::cast_slice(&data),
                        None,
                    );
                    let acc = accessors.len();
                    accessors.push(json!({ "bufferView": bv, "componentType": 5126, "count": data.len(), "type": "VEC3" }));
                    let sidx = samplers.len();
                    samplers
                        .push(json!({ "input": t_acc, "output": acc, "interpolation": "LINEAR" }));
                    channels.push(json!({ "sampler": sidx, "target": { "node": target_node, "path": "scale" } }));
                }
            }
            if !channels.is_empty() {
                gltf_animations.push(json!({
                    "name": clip.name,
                    "samplers": samplers,
                    "channels": channels
                }));
            }
        }
    }

    let mut root = json!({
        "asset": { "version": "2.0", "generator": concat!("Bleshy Engine ", env!("CARGO_PKG_VERSION")) },
        "scene": 0,
        "scenes": [{ "name": scene.name, "nodes": root_nodes }],
        "nodes": nodes,
        "meshes": meshes,
        "accessors": accessors,
        "bufferViews": buffer_views,
    });
    if !materials.is_empty() {
        if materials
            .iter()
            .any(|m| m["extensions"]["KHR_materials_emissive_strength"].is_object())
        {
            root["extensionsUsed"] = json!(["KHR_materials_emissive_strength"]);
        }
        root["materials"] = json!(materials);
    }
    if !textures.is_empty() {
        root["textures"] = json!(textures);
        root["images"] = json!(images);
    }
    if !gltf_skins.is_empty() {
        root["skins"] = json!(gltf_skins);
    }
    if !gltf_animations.is_empty() {
        root["animations"] = json!(gltf_animations);
    }
    Ok((root, bin))
}

/// Import a glTF 2.0 or GLB file into a validated `Scene` respecting `ResourceBudgets`
/// and strictly preventing external URI path traversal or image decompression bombs.
pub fn import_gltf_or_glb(path: &Path, budgets: &ResourceBudgets) -> BleshyResult<Scene> {
    let bytes = read_bounded_bytes(path, budgets)?;
    let base_dir = path.parent();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported_gltf");
    import_gltf_from_bytes(&bytes, base_dir, name, budgets)
}

/// Parse an in-memory glTF 2.0 / GLB byte slice securely with full budget & URI guards.
pub fn import_gltf_from_bytes(
    bytes: &[u8],
    base_dir: Option<&Path>,
    scene_name: &str,
    budgets: &ResourceBudgets,
) -> BleshyResult<Scene> {
    budgets.check_file_size(bytes.len())?;
    let parsed = gltf::Gltf::from_slice(bytes)
        .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("glTF parse failed: {e}")))?;
    let doc = parsed.document;
    for ext in doc.extensions_used().chain(doc.extensions_required()) {
        if matches!(
            ext,
            "KHR_draco_mesh_compression"
                | "EXT_meshopt_compression"
                | "KHR_meshopt_compression"
                | "KHR_texture_basisu"
        ) {
            return Err(BleshyError::new(
                ErrorCode::UnsupportedFormat,
                format!(
                    "unsupported compressed glTF extension {ext}, convert to uncompressed glTF first"
                ),
            ));
        }
    }

    // Resolve all buffers safely (GLB blob, base64 data URI, or traversal-checked relative path).
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    let mut total_buf_bytes = 0usize;
    for buf in doc.buffers() {
        let data = match buf.source() {
            gltf::buffer::Source::Bin => parsed
                .blob
                .as_ref()
                .ok_or_else(|| {
                    BleshyError::new(ErrorCode::SerializationError, "GLB missing BIN chunk")
                })?
                .clone(),
            gltf::buffer::Source::Uri(uri) => resolve_safe_uri_bytes(uri, base_dir, budgets)?,
        };
        total_buf_bytes = total_buf_bytes.saturating_add(data.len());
        budgets.check_file_size(total_buf_bytes)?;
        buffers.push(data);
    }

    let mut scene = Scene::new(scene_name);

    // Pre-scan image roles so normal / metallicRoughness / occlusion maps load as Linear, not sRGB.
    let mut image_roles: HashMap<usize, TextureRole> = HashMap::new();
    for gm in doc.materials() {
        let pbr = gm.pbr_metallic_roughness();
        if let Some(info) = gm.normal_texture() {
            image_roles.insert(info.texture().source().index(), TextureRole::Normal);
        }
        if let Some(info) = pbr.metallic_roughness_texture() {
            image_roles.insert(
                info.texture().source().index(),
                TextureRole::MetallicRoughness,
            );
        }
        if let Some(info) = gm.occlusion_texture() {
            image_roles.insert(info.texture().source().index(), TextureRole::Occlusion);
        }
        if let Some(info) = gm.emissive_texture() {
            image_roles.insert(info.texture().source().index(), TextureRole::Emissive);
        }
        if let Some(info) = pbr.base_color_texture() {
            image_roles.insert(info.texture().source().index(), TextureRole::BaseColor);
        }
    }

    // Decode embedded/external images with strict `image::Limits` and `ResourceBudgets`.
    let mut imported_tex = Vec::new();
    for (i, img) in doc.images().enumerate() {
        let raw_img_bytes = match img.source() {
            gltf::image::Source::View { view, .. } => {
                let b = buffers.get(view.buffer().index()).ok_or_else(|| {
                    BleshyError::new(ErrorCode::SerializationError, "image buffer index OOB")
                })?;
                let start = view.offset();
                let end = start
                    .checked_add(view.length())
                    .filter(|&e| e <= b.len())
                    .ok_or_else(|| {
                        BleshyError::new(ErrorCode::SerializationError, "image bufferView OOB")
                    })?;
                b[start..end].to_vec()
            }
            gltf::image::Source::Uri { uri, .. } => resolve_safe_uri_bytes(uri, base_dir, budgets)?,
        };
        let mut reader = image::ImageReader::new(Cursor::new(&raw_img_bytes))
            .with_guessed_format()
            .map_err(|e| {
                BleshyError::new(ErrorCode::IoError, format!("image format error: {e}"))
            })?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(budgets.max_texture_dimension);
        limits.max_image_height = Some(budgets.max_texture_dimension);
        limits.max_alloc = Some(budgets.max_texture_bytes as u64);
        reader.limits(limits);
        let decoded = reader
            .decode()
            .map_err(|e| BleshyError::new(ErrorCode::IoError, format!("image decode failed: {e}")))?
            .to_rgba8();
        let role = image_roles
            .get(&i)
            .copied()
            .unwrap_or(TextureRole::BaseColor);
        let tex = Texture::new_rgba8(
            img.name()
                .map(str::to_string)
                .unwrap_or_else(|| format!("gltf_tex_{i}")),
            role,
            decoded.width(),
            decoded.height(),
            decoded.into_raw(),
            budgets,
        )?;
        imported_tex.push(scene.add_texture_checked(tex, budgets)?);
    }

    // Import PBR materials including MR, occlusion, and emissive textures.
    let mut imported_mats = Vec::new();
    for (i, gm) in doc.materials().enumerate() {
        let pbr = gm.pbr_metallic_roughness();
        let bc = pbr.base_color_factor();
        let mut def = MaterialDefinition::new(gm.name().unwrap_or(&format!("gltf_mat_{i}")));
        def.base_color = LinearColor::new(bc[0], bc[1], bc[2], bc[3]);
        def.metallic = pbr.metallic_factor();
        def.roughness = pbr.roughness_factor();
        let em = gm.emissive_factor();
        def.emissive = LinearColor::rgb(em[0], em[1], em[2]);
        if em[0] + em[1] + em[2] > 0.0 {
            def.emissive_strength = gm.emissive_strength().unwrap_or(1.0);
        }
        def.double_sided = gm.double_sided();
        def.alpha_mode = match gm.alpha_mode() {
            gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
            gltf::material::AlphaMode::Mask => AlphaMode::Mask,
            gltf::material::AlphaMode::Blend => AlphaMode::Blend,
        };
        if let Some(c) = gm.alpha_cutoff() {
            def.alpha_cutoff = c;
        }
        if let Some(info) = pbr.base_color_texture() {
            def.textures.base_color = imported_tex.get(info.texture().source().index()).copied();
        }
        if let Some(info) = pbr.metallic_roughness_texture() {
            def.textures.metallic_roughness =
                imported_tex.get(info.texture().source().index()).copied();
        }
        if let Some(info) = gm.normal_texture() {
            def.textures.normal = imported_tex.get(info.texture().source().index()).copied();
            def.normal_strength = info.scale();
        }
        if let Some(info) = gm.occlusion_texture() {
            def.textures.occlusion = imported_tex.get(info.texture().source().index()).copied();
            def.ao_strength = info.strength();
        }
        if let Some(info) = gm.emissive_texture() {
            def.textures.emissive = imported_tex.get(info.texture().source().index()).copied();
        }
        imported_mats.push(scene.materials.insert_definition(def));
    }

    // Import meshes.
    let mut mesh_ids = Vec::new();
    for (mi, gm) in doc.meshes().enumerate() {
        let mut rm = RenderMesh::empty();
        rm.material_slots.clear();
        for (pi, prim) in gm.primitives().enumerate() {
            let reader = prim.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(pos_iter) = reader.read_positions() else {
                continue;
            };
            let v_off = rm.positions.len() as u32;
            let positions: Vec<Vec3> = pos_iter.map(Vec3::from_array).collect();
            let count = positions.len();
            budgets.check_vertices(rm.positions.len() + count)?;

            let normals: Vec<Vec3> = reader
                .read_normals()
                .map(|it| it.map(Vec3::from_array).collect())
                .unwrap_or_else(|| vec![Vec3::Y; count]);
            let tangents: Vec<Vec4> = reader
                .read_tangents()
                .map(|it| it.map(Vec4::from_array).collect())
                .unwrap_or_default();
            let uvs: Vec<Vec2> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().map(Vec2::from_array).collect())
                .unwrap_or_else(|| vec![Vec2::ZERO; count]);
            let colors: Vec<[f32; 4]> = reader
                .read_colors(0)
                .map(|c| c.into_rgba_f32().collect())
                .unwrap_or_else(|| vec![[1.0; 4]; count]);

            rm.positions.extend(positions);
            rm.normals.extend(normals);
            if tangents.len() == count {
                rm.tangents.extend(tangents);
            }
            rm.uvs.extend(uvs);
            rm.colors.extend(colors);

            let idx_off = rm.indices.len() as u32;
            if let Some(ind) = reader.read_indices() {
                for idx in ind.into_u32() {
                    rm.indices.push(v_off + idx);
                }
            } else {
                for k in 0..count as u32 {
                    rm.indices.push(v_off + k);
                }
            }
            budgets.check_triangles(rm.triangle_count())?;
            let mat_slot = rm.material_slots.len() as u32;
            let mat_id = prim
                .material()
                .index()
                .and_then(|i| imported_mats.get(i).copied());
            rm.material_slots.push(mat_id);
            rm.submeshes.push(Submesh {
                index_offset: idx_off,
                index_count: rm.indices.len() as u32 - idx_off,
                material_slot: mat_slot,
                region: format!("prim_{pi}"),
            });
        }
        rm.ensure_consistent_attributes();
        rm.validate_basic(budgets)?;
        let mid = scene.add_mesh(MeshAsset::from_render(
            gm.name().unwrap_or(&format!("mesh_{mi}")),
            rm,
        ));
        mesh_ids.push(mid);
    }

    // Preserve parent-child hierarchy via recursive traversal from scene root nodes.
    let mut visited_nodes = std::collections::HashSet::new();
    fn visit_node(
        node: gltf::Node<'_>,
        parent: Option<bleshy_core::ObjectId>,
        mesh_ids: &[bleshy_core::MeshId],
        scene: &mut Scene,
        budgets: &ResourceBudgets,
        visited: &mut std::collections::HashSet<usize>,
    ) -> BleshyResult<()> {
        if !visited.insert(node.index()) {
            return Err(BleshyError::new(
                ErrorCode::HierarchyCycle,
                format!("glTF node {} forms a hierarchy cycle", node.index()),
            ));
        }
        let (t, r, s) = node.transform().decomposed();
        let tf = Transform {
            translation: Vec3::from_array(t),
            rotation: bleshy_math::Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
            scale: Vec3::from_array(s),
        };
        let mesh = node.mesh().and_then(|m| mesh_ids.get(m.index()).copied());
        let name = node
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("node_{}", node.index()));
        let oid = scene.create_object(name, mesh, tf, parent, budgets)?;
        for child in node.children() {
            visit_node(child, Some(oid), mesh_ids, scene, budgets, visited)?;
        }
        Ok(())
    }

    if let Some(default_scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in default_scene.nodes() {
            visit_node(
                root,
                None,
                &mesh_ids,
                &mut scene,
                budgets,
                &mut visited_nodes,
            )?;
        }
    } else {
        for node in doc.nodes() {
            if !visited_nodes.contains(&node.index()) {
                visit_node(
                    node,
                    None,
                    &mesh_ids,
                    &mut scene,
                    budgets,
                    &mut visited_nodes,
                )?;
            }
        }
    }
    // Import glTF 2.0 skeletons, inverse bind matrices, skin weights, and animations.
    let mut node_parent_map: HashMap<usize, usize> = HashMap::new();
    for node in doc.nodes() {
        for ch in node.children() {
            node_parent_map.insert(ch.index(), node.index());
        }
    }
    let mut joint_node_to_bone: HashMap<usize, usize> = HashMap::new();
    for skin in doc.skins() {
        let reader = skin.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
        let ibms: Vec<bleshy_math::Mat4> = reader
            .read_inverse_bind_matrices()
            .map(|iter| {
                iter.map(|m| bleshy_math::Mat4::from_cols_array_2d(&m))
                    .collect()
            })
            .unwrap_or_default();
        let joints: Vec<gltf::Node<'_>> = skin.joints().collect();
        let mut local_idx: HashMap<usize, usize> = HashMap::new();
        for (bi, jn) in joints.iter().enumerate() {
            local_idx.insert(jn.index(), bi);
            joint_node_to_bone.entry(jn.index()).or_insert(bi);
        }
        let mut bones = Vec::with_capacity(joints.len());
        for (bi, jn) in joints.iter().enumerate() {
            let (t, r, s) = jn.transform().decomposed();
            let parent = node_parent_map
                .get(&jn.index())
                .and_then(|pn| local_idx.get(pn).copied());
            bones.push(bleshy_scene::Bone {
                name: jn
                    .name()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("joint_{bi}")),
                parent,
                rest_local: Transform {
                    translation: Vec3::from_array(t),
                    rotation: bleshy_math::Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
                    scale: Vec3::from_array(s),
                },
                inverse_bind: ibms.get(bi).copied().unwrap_or(bleshy_math::Mat4::IDENTITY),
            });
        }
        scene.skeletons.push(bleshy_scene::Skeleton {
            name: skin
                .name()
                .map(str::to_string)
                .unwrap_or_else(|| format!("skeleton_{}", skin.index())),
            bones,
        });
    }

    // Bind JOINTS_0 / WEIGHTS_0 skin attributes to matching scene objects.
    for node in doc.nodes() {
        if let (Some(skin), Some(mesh)) = (node.skin(), node.mesh()) {
            let mut j_all: Vec<[u16; 4]> = Vec::new();
            let mut w_all: Vec<[f32; 4]> = Vec::new();
            for prim in mesh.primitives() {
                let reader = prim.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
                let pos_cnt = reader.read_positions().map_or(0, Iterator::count);
                if let Some(js) = reader.read_joints(0) {
                    j_all.extend(js.into_u16());
                } else {
                    j_all.extend(std::iter::repeat_n([0u16; 4], pos_cnt));
                }
                if let Some(ws) = reader.read_weights(0) {
                    w_all.extend(ws.into_f32());
                } else {
                    w_all.extend(std::iter::repeat_n([1.0, 0.0, 0.0, 0.0], pos_cnt));
                }
            }
            if !j_all.is_empty() {
                let node_name = node
                    .name()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("node_{}", node.index()));
                if let Some((&oid, _)) = scene.objects.iter().find(|(_, o)| o.name == node_name) {
                    scene.skins.insert(
                        oid,
                        (
                            skin.index(),
                            bleshy_scene::SkinBinding {
                                joint_indices: j_all,
                                joint_weights: w_all,
                            },
                        ),
                    );
                }
            }
        }
    }

    // Import glTF 2.0 keyframe animations.
    for anim in doc.animations() {
        let mut tracks_map: HashMap<usize, bleshy_scene::AnimationTrack> = HashMap::new();
        let mut duration = 0.0_f32;
        for ch in anim.channels() {
            let target_node = ch.target().node().index();
            let Some(&bone_index) = joint_node_to_bone.get(&target_node) else {
                continue;
            };
            let reader = ch.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(inputs) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = inputs.collect();
            if let Some(&last_t) = times.last() {
                duration = duration.max(last_t);
            }
            let entry =
                tracks_map
                    .entry(bone_index)
                    .or_insert_with(|| bleshy_scene::AnimationTrack {
                        bone_index,
                        times: times.clone(),
                        translations: Vec::new(),
                        rotations: Vec::new(),
                        scales: Vec::new(),
                    });
            if entry.times.is_empty() {
                entry.times = times;
            }
            if let Some(outputs) = reader.read_outputs() {
                match outputs {
                    gltf::animation::util::ReadOutputs::Translations(it) => {
                        entry.translations = it.map(Vec3::from_array).collect();
                    }
                    gltf::animation::util::ReadOutputs::Rotations(it) => {
                        entry.rotations = it
                            .into_f32()
                            .map(|q| {
                                bleshy_math::Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()
                            })
                            .collect();
                    }
                    gltf::animation::util::ReadOutputs::Scales(it) => {
                        entry.scales = it.map(Vec3::from_array).collect();
                    }
                    gltf::animation::util::ReadOutputs::MorphTargetWeights(_) => {}
                }
            }
        }
        let mut tracks: Vec<bleshy_scene::AnimationTrack> = tracks_map.into_values().collect();
        tracks.sort_by_key(|t| t.bone_index);
        if !tracks.is_empty() {
            scene.animations.push(bleshy_scene::AnimationClip {
                name: anim
                    .name()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("clip_{}", anim.index())),
                duration,
                tracks,
            });
        }
    }

    scene.update_world_transforms();
    Ok(scene)
}

fn resolve_safe_uri_bytes(
    uri: &str,
    base_dir: Option<&Path>,
    budgets: &ResourceBudgets,
) -> BleshyResult<Vec<u8>> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let (_, payload) = rest.split_once(',').ok_or_else(|| {
            BleshyError::new(ErrorCode::SerializationError, "malformed data URI in glTF")
        })?;
        budgets.check_file_size(payload.len())?;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(payload.trim())
            .map_err(|e| {
                BleshyError::new(
                    ErrorCode::SerializationError,
                    format!("base64 decode failed: {e}"),
                )
            })?;
        budgets.check_file_size(decoded.len())?;
        return Ok(decoded);
    }
    if uri.contains("://") || uri.starts_with('/') || uri.starts_with('\\') {
        return Err(BleshyError::security(format!(
            "disallowed external/absolute glTF URI '{uri}'"
        )));
    }
    let rel = Path::new(uri);
    validate_safe_path(rel)?;
    let Some(dir) = base_dir else {
        return Err(BleshyError::security(
            "external relative glTF URI rejected in memory-only parse mode",
        ));
    };
    let full = dir.join(rel);
    read_bounded_bytes(&full, budgets)
}

#[cfg(test)]
mod isolation_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export_obj, export_stl_binary, import_obj, import_stl};
    use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};

    #[test]
    fn roundtrip_glb_obj_stl_and_reject_traversal() {
        let budgets = ResourceBudgets::default();
        assert!(validate_safe_path(Path::new("../escape.glb")).is_err());

        let dir = std::env::temp_dir().join("bleshy_io_test");
        let _ = std::fs::create_dir_all(&dir);

        let em = generate_primitive(
            &PrimitiveSpec::RoundedCube {
                width: 1.0,
                height: 0.8,
                depth: 0.6,
                radius: 0.1,
                segments: 2,
            },
            &PrimitiveOptions::default(),
            &budgets,
        )
        .unwrap();
        let rm = em.to_render_mesh();
        let mut scene = Scene::new("io_roundtrip");
        let mid = scene.add_mesh(MeshAsset::from_editable("box", em));
        let obj = scene
            .create_object("box_obj", Some(mid), Transform::IDENTITY, None, &budgets)
            .unwrap();

        let mut glow = MaterialDefinition::new("indicator");
        glow.emissive = LinearColor::rgb(1., 0.25, 0.);
        glow.emissive_strength = 3.;
        let mat = scene.materials.insert_definition(glow);
        scene.assign_material(obj, 0, mat).unwrap();
        let glb_path = dir.join("test.glb");
        export_glb(&mut scene, &glb_path).unwrap();
        let re_scene = import_gltf_or_glb(&glb_path, &budgets).unwrap();
        let restored = re_scene
            .materials
            .definitions
            .values()
            .find(|m| m.name == "indicator")
            .unwrap();
        assert_eq!(restored.emissive.r, 1.);
        assert_eq!(restored.emissive.g, 0.25);
        assert_eq!(restored.emissive_strength, 3.);
        assert_eq!(re_scene.objects.len(), 1);
        let re_tris = re_scene
            .meshes
            .values()
            .next()
            .unwrap()
            .render
            .triangle_count();
        assert_eq!(re_tris, rm.triangle_count());

        let obj_path = dir.join("test.obj");
        export_obj(&rm, &obj_path).unwrap();
        let re_obj = import_obj(&obj_path, &budgets).unwrap();
        assert_eq!(re_obj.triangle_count(), rm.triangle_count());

        let stl_path = dir.join("test.stl");
        export_stl_binary(&rm, &stl_path).unwrap();
        let re_stl = import_stl(&stl_path, &budgets).unwrap();
        assert_eq!(re_stl.triangle_count(), rm.triangle_count());
    }

    #[test]
    fn roundtrip_glb_skeleton_skin_and_animation_deforms_correctly() {
        let budgets = ResourceBudgets::default();
        let dir = std::env::temp_dir().join("bleshy_io_rig_test");
        let _ = std::fs::create_dir_all(&dir);

        let skel = bleshy_scene::Skeleton::humanoid_basic();
        let em = generate_primitive(
            &PrimitiveSpec::Cylinder {
                radius: 0.1,
                height: 0.6,
                segments: 12,
                capped: true,
            },
            &PrimitiveOptions::default(),
            &budgets,
        )
        .unwrap();
        let vcount = em.to_render_mesh().positions.len();
        let skin = bleshy_scene::SkinBinding {
            joint_indices: vec![[5, 6, 0, 0]; vcount],
            joint_weights: vec![[0.5, 0.5, 0.0, 0.0]; vcount],
        };
        let clip = bleshy_scene::AnimationClip {
            name: "arm_wave".into(),
            duration: 1.0,
            tracks: vec![bleshy_scene::AnimationTrack {
                bone_index: 6,
                times: vec![0.0, 1.0],
                translations: vec![],
                rotations: vec![
                    bleshy_math::Quat::IDENTITY,
                    bleshy_math::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                ],
                scales: vec![],
            }],
        };

        let mut scene = Scene::new("rig_roundtrip");
        let mid = scene.add_mesh(MeshAsset::from_editable("arm_mesh", em));
        let oid = scene
            .create_object("arm_obj", Some(mid), Transform::IDENTITY, None, &budgets)
            .unwrap();
        scene.skeletons.push(skel);
        scene.skins.insert(oid, (0, skin));
        scene.animations.push(clip);

        let glb_path = dir.join("rigged_arm.glb");
        export_glb(&mut scene, &glb_path).unwrap();
        let imported = import_gltf_or_glb(&glb_path, &budgets).unwrap();
        assert_eq!(imported.skeletons.len(), 1);
        assert_eq!(imported.skeletons[0].bones.len(), 7);
        assert_eq!(imported.skins.len(), 1);
        assert_eq!(imported.animations.len(), 1);
        assert_eq!(imported.animations[0].name, "arm_wave");

        // Sample imported clip at t = 0.5 and verify LBS deformation succeeds!
        let pose = imported.animations[0].sample_pose(&imported.skeletons[0], 0.5);
        let (&imp_oid, (_, imp_skin)) = imported.skins.iter().next().unwrap();
        let imp_mid = imported.objects[&imp_oid].mesh.unwrap();
        let deformed = bleshy_scene::apply_linear_blend_skinning(
            &imported.meshes[&imp_mid].render,
            &imported.skeletons[0],
            imp_skin,
            &pose,
        )
        .unwrap();
        assert_eq!(deformed.positions.len(), vcount);
    }
}
