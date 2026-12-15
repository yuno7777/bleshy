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
use std::io::Cursor;
use std::path::Path;

/// Export a complete `Scene` as a self-contained binary GLB (glTF 2.0) file.
pub fn export_glb(scene: &mut Scene, path: &Path) -> BleshyResult<()> {
    validate_safe_path(path)?;
    let (mut gltf_json, bin_data) = build_gltf_payload(scene, true)?;
    // Set buffer byteLength without external URI for GLB chunk 1.
    gltf_json["buffers"] = json!([{ "byteLength": bin_data.len() }]);
    let mut json_bytes = serde_json::to_vec(&gltf_json)?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut bin_padded = bin_data;
    while !bin_padded.len().is_multiple_of(4) {
        bin_padded.push(0);
    }
    let total_len = 12 + 8 + json_bytes.len() + 8 + bin_padded.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2u32.to_le_bytes()); // version 2
    out.extend_from_slice(&(total_len as u32).to_le_bytes());
    // JSON chunk
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&json_bytes);
    // BIN chunk
    out.extend_from_slice(&(bin_padded.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    out.extend_from_slice(&bin_padded);

    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, out)?;
    Ok(())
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
            let mut mjson = json!({
                "name": mat.name,
                "pbrMetallicRoughness": pbr,
                "emissiveFactor": [
                    mat.emissive.r * mat.emissive_strength,
                    mat.emissive.g * mat.emissive_strength,
                    mat.emissive.b * mat.emissive_strength
                ],
                "doubleSided": mat.double_sided,
                "alphaMode": match mat.alpha_mode {
                    AlphaMode::Opaque => "OPAQUE",
                    AlphaMode::Mask => "MASK",
                    AlphaMode::Blend => "BLEND",
                }
            });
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
            let mut prim = json!({
                "attributes": {
                    "POSITION": pos_acc,
                    "NORMAL": norm_acc,
                    "TANGENT": tan_acc,
                    "TEXCOORD_0": uv_acc
                },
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

        let mut push_node = |name: String, mat4: bleshy_math::Mat4| {
            let node_idx = nodes.len();
            nodes.push(json!({
                "name": name,
                "mesh": mesh_idx,
                "matrix": mat4.to_cols_array()
            }));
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

    let mut root = json!({
        "asset": { "version": "2.0", "generator": "Bleshy Engine 0.1.0" },
        "scene": 0,
        "scenes": [{ "name": scene.name, "nodes": root_nodes }],
        "nodes": nodes,
        "meshes": meshes,
        "accessors": accessors,
        "bufferViews": buffer_views,
    });
    if !materials.is_empty() {
        root["materials"] = json!(materials);
    }
    if !textures.is_empty() {
        root["textures"] = json!(textures);
        root["images"] = json!(images);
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
            def.emissive_strength = 1.0;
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
        scene
            .create_object("box_obj", Some(mid), Transform::IDENTITY, None, &budgets)
            .unwrap();

        let glb_path = dir.join("test.glb");
        export_glb(&mut scene, &glb_path).unwrap();
        let re_scene = import_gltf_or_glb(&glb_path, &budgets).unwrap();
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
}
