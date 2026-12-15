//! Core material definitions, inheritance instances, overrides, and decoupled registry.

use crate::coloring::MaterialLayerStack;
use crate::graph::MaterialGraph;
use bleshy_core::{BleshyError, BleshyResult, MaterialId, RevisionId, TextureId};
use bleshy_math::{LinearColor, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Active shading pipeline for a material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadingModel {
    #[default]
    PbrMetallicRoughness,
    Toon,
    Unlit,
}

/// Alpha handling mode (matches glTF 2.0 conventions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

/// Stylised cel/toon shading parameters (Section 38 & 58).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToonParams {
    pub bands: u32,
    pub shadow_tint: LinearColor,
    pub rim_color: LinearColor,
    pub rim_power: f32,
    pub rim_strength: f32,
    pub specular_threshold: f32,
    pub specular_strength: f32,
    pub outline_width: f32,
    pub outline_color: LinearColor,
}

impl Default for ToonParams {
    fn default() -> Self {
        Self {
            bands: 3,
            shadow_tint: LinearColor::rgb(0.32, 0.28, 0.42),
            rim_color: LinearColor::rgb(1.0, 0.96, 0.92),
            rim_power: 3.0,
            rim_strength: 0.45,
            specular_threshold: 0.88,
            specular_strength: 0.65,
            outline_width: 0.012,
            outline_color: LinearColor::rgb(0.06, 0.05, 0.08),
        }
    }
}

/// Extended artistic & PBR parameters validated incrementally by `bleshy-render`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MaterialExtensions {
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub anisotropy: f32,
    pub sheen_color: LinearColor,
    pub sheen_roughness: f32,
    pub transmission: f32,
    pub ior: f32,
    pub subsurface_color: LinearColor,
    pub subsurface_strength: f32,
}

impl Default for MaterialExtensions {
    fn default() -> Self {
        Self {
            clearcoat: 0.0,
            clearcoat_roughness: 0.1,
            anisotropy: 0.0,
            sheen_color: LinearColor::BLACK,
            sheen_roughness: 0.5,
            transmission: 0.0,
            ior: 1.5,
            subsurface_color: LinearColor::rgb(0.85, 0.25, 0.18),
            subsurface_strength: 0.0,
        }
    }
}

/// Texture bindings attached to a material.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureSlots {
    pub base_color: Option<TextureId>,
    pub normal: Option<TextureId>,
    pub roughness: Option<TextureId>,
    pub metallic: Option<TextureId>,
    pub metallic_roughness: Option<TextureId>,
    pub occlusion: Option<TextureId>,
    pub emissive: Option<TextureId>,
    pub height: Option<TextureId>,
}

/// Full material definition reusable across any number of meshes and objects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialDefinition {
    pub id: MaterialId,
    pub name: String,
    pub shading_model: ShadingModel,
    pub base_color: LinearColor,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: LinearColor,
    pub emissive_strength: f32,
    pub opacity: f32,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub normal_strength: f32,
    pub ao_strength: f32,
    pub uv_scale: Vec2,
    pub uv_offset: Vec2,
    pub uv_rotation_deg: f32,
    pub textures: TextureSlots,
    pub extensions: MaterialExtensions,
    pub toon: ToonParams,
    #[serde(default)]
    pub layers: MaterialLayerStack,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<MaterialGraph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_source: Option<String>,
    pub revision: RevisionId,
}

impl MaterialDefinition {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            id: MaterialId::new(),
            name,
            shading_model: ShadingModel::PbrMetallicRoughness,
            base_color: LinearColor::rgb(0.72, 0.72, 0.72),
            metallic: 0.0,
            roughness: 0.5,
            emissive: LinearColor::BLACK,
            emissive_strength: 0.0,
            opacity: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            normal_strength: 1.0,
            ao_strength: 1.0,
            uv_scale: Vec2::ONE,
            uv_offset: Vec2::ZERO,
            uv_rotation_deg: 0.0,
            textures: TextureSlots::default(),
            extensions: MaterialExtensions::default(),
            toon: ToonParams::default(),
            layers: MaterialLayerStack::default(),
            graph: None,
            preset_source: None,
            revision: RevisionId::ZERO,
        }
    }

    pub fn validate(&self) -> BleshyResult<()> {
        if !(0.0..=1.0).contains(&self.metallic) || !self.metallic.is_finite() {
            return Err(BleshyError::invalid_param(
                "metallic",
                "metallic must be in [0, 1]",
            ));
        }
        if !(0.0..=1.0).contains(&self.roughness) || !self.roughness.is_finite() {
            return Err(BleshyError::invalid_param(
                "roughness",
                "roughness must be in [0, 1]",
            ));
        }
        if !(0.0..=1.0).contains(&self.opacity) || !self.opacity.is_finite() {
            return Err(BleshyError::invalid_param(
                "opacity",
                "opacity must be in [0, 1]",
            ));
        }
        Ok(())
    }
}

/// Sparse parameter overrides applied on top of a parent `MaterialDefinition`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialOverrides {
    pub base_color: Option<LinearColor>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    pub emissive: Option<LinearColor>,
    pub emissive_strength: Option<f32>,
    pub opacity: Option<f32>,
    pub normal_strength: Option<f32>,
    pub shading_model: Option<ShadingModel>,
}

/// Material instance inheriting a parent definition with sparse overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInstance {
    pub id: MaterialId,
    pub name: String,
    pub parent: MaterialId,
    pub overrides: MaterialOverrides,
    pub revision: RevisionId,
}

/// Shared decoupled registry storing base material definitions and inheriting instances.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MaterialLibrary {
    pub definitions: BTreeMap<MaterialId, MaterialDefinition>,
    pub instances: BTreeMap<MaterialId, MaterialInstance>,
}

impl MaterialLibrary {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_definition(&mut self, def: MaterialDefinition) -> MaterialId {
        let id = def.id;
        self.definitions.insert(id, def);
        id
    }

    pub fn create_instance(
        &mut self,
        name: impl Into<String>,
        parent: MaterialId,
        overrides: MaterialOverrides,
    ) -> BleshyResult<MaterialId> {
        if !self.definitions.contains_key(&parent) && !self.instances.contains_key(&parent) {
            return Err(BleshyError::not_found("parent material", parent));
        }
        let id = MaterialId::new();
        self.instances.insert(
            id,
            MaterialInstance {
                id,
                name: name.into(),
                parent,
                overrides,
                revision: RevisionId::ZERO,
            },
        );
        Ok(id)
    }

    /// Resolve a `MaterialId` (definition or nested instance chain up to depth 8) into a concrete definition.
    pub fn resolve(&self, id: MaterialId) -> BleshyResult<MaterialDefinition> {
        self.resolve_depth(id, 0)
    }

    fn resolve_depth(&self, id: MaterialId, depth: usize) -> BleshyResult<MaterialDefinition> {
        if depth > 8 {
            return Err(BleshyError::invalid_param(
                "material_id",
                "material instance inheritance depth exceeded 8",
            ));
        }
        if let Some(def) = self.definitions.get(&id) {
            return Ok(def.clone());
        }
        if let Some(inst) = self.instances.get(&id) {
            let mut resolved = self.resolve_depth(inst.parent, depth + 1)?;
            resolved.id = inst.id;
            resolved.name = inst.name.clone();
            if let Some(c) = inst.overrides.base_color {
                resolved.base_color = c;
            }
            if let Some(m) = inst.overrides.metallic {
                resolved.metallic = m.clamp(0.0, 1.0);
            }
            if let Some(r) = inst.overrides.roughness {
                resolved.roughness = r.clamp(0.0, 1.0);
            }
            if let Some(e) = inst.overrides.emissive {
                resolved.emissive = e;
            }
            if let Some(es) = inst.overrides.emissive_strength {
                resolved.emissive_strength = es.max(0.0);
            }
            if let Some(o) = inst.overrides.opacity {
                resolved.opacity = o.clamp(0.0, 1.0);
            }
            if let Some(ns) = inst.overrides.normal_strength {
                resolved.normal_strength = ns.max(0.0);
            }
            if let Some(sm) = inst.overrides.shading_model {
                resolved.shading_model = sm;
            }
            resolved.revision = RevisionId(resolved.revision.value().max(inst.revision.value()));
            return Ok(resolved);
        }
        Err(BleshyError::not_found("material", id))
    }

    pub fn get_definition_mut(&mut self, id: MaterialId) -> BleshyResult<&mut MaterialDefinition> {
        self.definitions
            .get_mut(&id)
            .ok_or_else(|| BleshyError::not_found("material definition", id))
    }
}
