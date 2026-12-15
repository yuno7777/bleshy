//! 22 genuinely distinct, physically informed & stylised starter material presets (Section 59).

use crate::coloring::{
    BlendMode, ColorRamp, ColorSource, ColorStop, LayerMask, MaterialLayer, MaterialLayerStack,
};
use crate::material::{AlphaMode, MaterialDefinition, ShadingModel};
use bleshy_math::LinearColor;
use serde::{Deserialize, Serialize};

/// All 22 shipped Milestone I starter material presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPresetKind {
    BrushedSteel,
    PolishedSteel,
    Aluminium,
    Gold,
    Copper,
    PaintedMetal,
    Plastic,
    Rubber,
    Glass,
    Ceramic,
    Wood,
    Stone,
    Concrete,
    Leather,
    Cotton,
    Denim,
    Silk,
    Skin,
    Hair,
    AnimeSkin,
    AnimeHair,
    StylisedClothing,
}

/// Documentation metadata for each starter material preset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetInfo {
    pub kind: MaterialPresetKind,
    pub slug: &'static str,
    pub category: &'static str,
    pub physical_vs_approx: &'static str,
    pub license: &'static str,
    pub summary: &'static str,
}

/// Enumerate all 22 presets with metadata.
#[must_use]
pub fn list_presets() -> Vec<PresetInfo> {
    use MaterialPresetKind::*;
    vec![
        PresetInfo {
            kind: BrushedSteel,
            slug: "brushed_steel",
            category: "metal",
            physical_vs_approx: "PBR + anisotropic brushed highlight",
            license: "Apache-2.0",
            summary: "Anisotropic brushed stainless steel with micro-scratch roughness variation",
        },
        PresetInfo {
            kind: PolishedSteel,
            slug: "polished_steel",
            category: "metal",
            physical_vs_approx: "Physically based GGX conductor",
            license: "Apache-2.0",
            summary: "Mirror-polished chrome/steel conductor (low roughness, high reflectance)",
        },
        PresetInfo {
            kind: Aluminium,
            slug: "aluminium",
            category: "metal",
            physical_vs_approx: "Physically based GGX conductor",
            license: "Apache-2.0",
            summary: "Bead-blasted satin anodized aluminium with subtle grain",
        },
        PresetInfo {
            kind: Gold,
            slug: "gold",
            category: "metal",
            physical_vs_approx: "Physically based GGX conductor",
            license: "Apache-2.0",
            summary: "Warm 24k reflective gold (F0 tinted) with subtle edge wear",
        },
        PresetInfo {
            kind: Copper,
            slug: "copper",
            category: "metal",
            physical_vs_approx: "PBR + crevice oxidation patina layer",
            license: "Apache-2.0",
            summary: "Burnished copper with subtle verdigris oxidation in crevices",
        },
        PresetInfo {
            kind: PaintedMetal,
            slug: "painted_metal",
            category: "metal",
            physical_vs_approx: "PBR clearcoat over dielectric paint + metallic edge wear",
            license: "Apache-2.0",
            summary: "Automotive/industrial lacquered paint with clearcoat and worn metallic edges",
        },
        PresetInfo {
            kind: Plastic,
            slug: "plastic",
            category: "polymer",
            physical_vs_approx: "Physically based dielectric + clearcoat",
            license: "Apache-2.0",
            summary: "Injection-molded satin ABS polymer",
        },
        PresetInfo {
            kind: Rubber,
            slug: "rubber",
            category: "polymer",
            physical_vs_approx: "Physically based rough dielectric",
            license: "Apache-2.0",
            summary: "Matte vulcanized elastomer rubber with micro-speckle roughness",
        },
        PresetInfo {
            kind: Glass,
            slug: "glass",
            category: "dielectric",
            physical_vs_approx: "Fresnel + alpha-blended transmission approximation (no raytraced caustics)",
            license: "Apache-2.0",
            summary: "Clear architectural glass with Fresnel reflections and IOR 1.52",
        },
        PresetInfo {
            kind: Ceramic,
            slug: "ceramic",
            category: "dielectric",
            physical_vs_approx: "PBR glazed dielectric with clearcoat",
            license: "Apache-2.0",
            summary: "Warm glazed stoneware ceramic with glossy clearcoat",
        },
        PresetInfo {
            kind: Wood,
            slug: "wood",
            category: "natural",
            physical_vs_approx: "PBR dielectric + procedural walnut grain & roughness variation",
            license: "Apache-2.0",
            summary: "Oiled American walnut timber with directional grain contrast",
        },
        PresetInfo {
            kind: Stone,
            slug: "stone",
            category: "natural",
            physical_vs_approx: "PBR dielectric + mineral noise & crevice dirt",
            license: "Apache-2.0",
            summary: "Weathered carved limestone with porous roughness and crevice darkening",
        },
        PresetInfo {
            kind: Concrete,
            slug: "concrete",
            category: "natural",
            physical_vs_approx: "PBR matte dielectric + multi-scale aggregate speckle",
            license: "Apache-2.0",
            summary: "Architectural cast concrete with matte roughness and tonal mottling",
        },
        PresetInfo {
            kind: Leather,
            slug: "leather",
            category: "organic",
            physical_vs_approx: "PBR dielectric + pebble grain & worn ridge sheen",
            license: "Apache-2.0",
            summary: "Full-grain saddle leather with darkened creases and buffed ridges",
        },
        PresetInfo {
            kind: Cotton,
            slug: "cotton",
            category: "fabric",
            physical_vs_approx: "PBR matte dielectric + velvet sheen approximation",
            license: "Apache-2.0",
            summary: "Woven matte cotton cloth with soft grazing sheen",
        },
        PresetInfo {
            kind: Denim,
            slug: "denim",
            category: "fabric",
            physical_vs_approx: "PBR + twill weave contrast + grazing sheen",
            license: "Apache-2.0",
            summary: "Indigo twill denim with faded ridges and stitched seam darkening",
        },
        PresetInfo {
            kind: Silk,
            slug: "silk",
            category: "fabric",
            physical_vs_approx: "PBR + anisotropic sheen approximation",
            license: "Apache-2.0",
            summary: "Lustrous satin-weave silk with directional highlights",
        },
        PresetInfo {
            kind: Skin,
            slug: "skin",
            category: "organic",
            physical_vs_approx: "PBR + wrap-diffuse subsurface scattering approximation",
            license: "Apache-2.0",
            summary: "Natural human skin with warm subsurface scatter tint and oil-sheen roughness",
        },
        PresetInfo {
            kind: Hair,
            slug: "hair",
            category: "organic",
            physical_vs_approx: "PBR + anisotropic directional highlight + root-to-tip gradient",
            license: "Apache-2.0",
            summary: "Directional strand hair with root-to-tip tonal depth and anisotropic gloss",
        },
        PresetInfo {
            kind: AnimeSkin,
            slug: "anime_skin",
            category: "stylised",
            physical_vs_approx: "Artistic cel/toon ramp + soft warm shadow tint + rim + outline",
            license: "Apache-2.0",
            summary: "Clean anime cel-shaded skin with warm peach shadow band and crisp outline",
        },
        PresetInfo {
            kind: AnimeHair,
            slug: "anime_hair",
            category: "stylised",
            physical_vs_approx: "Artistic cel/toon ramp + bright angel-ring specular band + gradient",
            license: "Apache-2.0",
            summary: "Stylised anime hair with root-to-tip gradient and sharp specular ribbon",
        },
        PresetInfo {
            kind: StylisedClothing,
            slug: "stylised_clothing",
            category: "stylised",
            physical_vs_approx: "Artistic cel/toon ramp + cloth rim highlight + outline",
            license: "Apache-2.0",
            summary: "Crisp stylised anime/illustrative garment shading with controlled shadow hue shift",
        },
    ]
}

/// Construct a fully configured `MaterialDefinition` for any of the 22 starter presets.
#[must_use]
pub fn build_preset_material(kind: MaterialPresetKind) -> MaterialDefinition {
    use MaterialPresetKind::*;
    let mut m = MaterialDefinition::new(format!("{kind:?}"));
    m.preset_source = Some(format!("{kind:?}"));

    match kind {
        BrushedSteel => {
            m.name = "Brushed Steel".into();
            m.base_color = LinearColor::rgb(0.68, 0.70, 0.73);
            m.metallic = 0.96;
            m.roughness = 0.30;
            m.extensions.anisotropy = 0.78;
            m.layers = single_layer(MaterialLayer {
                name: "micro_scratches".into(),
                enabled: true,
                opacity: 0.35,
                blend_mode: BlendMode::Multiply,
                mask: LayerMask::Noise {
                    frequency: 28.0,
                    threshold: 0.55,
                    softness: 0.25,
                    seed: 11,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(0.84, 0.86, 0.88),
                }),
                roughness: Some(0.42),
                metallic: None,
                height_bump: -0.08,
            });
        }
        PolishedSteel => {
            m.name = "Polished Steel".into();
            m.base_color = LinearColor::rgb(0.82, 0.84, 0.87);
            m.metallic = 1.0;
            m.roughness = 0.08;
        }
        Aluminium => {
            m.name = "Aluminium".into();
            m.base_color = LinearColor::rgb(0.77, 0.79, 0.81);
            m.metallic = 0.94;
            m.roughness = 0.24;
            m.extensions.anisotropy = 0.25;
        }
        Gold => {
            m.name = "Gold".into();
            m.base_color = LinearColor::rgb(0.95, 0.72, 0.24);
            m.metallic = 1.0;
            m.roughness = 0.14;
            m.layers = single_layer(MaterialLayer {
                name: "subtle_buffing".into(),
                enabled: true,
                opacity: 0.22,
                blend_mode: BlendMode::Normal,
                mask: LayerMask::EdgeWear {
                    curvature_threshold: 0.25,
                    sharpness: 2.0,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(1.0, 0.82, 0.36),
                }),
                roughness: Some(0.08),
                metallic: None,
                height_bump: 0.0,
            });
        }
        Copper => {
            m.name = "Copper".into();
            m.base_color = LinearColor::rgb(0.88, 0.44, 0.31);
            m.metallic = 0.98;
            m.roughness = 0.22;
            m.layers = single_layer(MaterialLayer {
                name: "oxidation_patina".into(),
                enabled: true,
                opacity: 0.45,
                blend_mode: BlendMode::Normal,
                mask: LayerMask::CreviceDirt {
                    curvature_threshold: 0.12,
                    intensity: 2.5,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(0.18, 0.44, 0.38),
                }),
                roughness: Some(0.72),
                metallic: Some(0.15),
                height_bump: 0.05,
            });
        }
        PaintedMetal => {
            m.name = "Painted Metal".into();
            m.base_color = LinearColor::from_hex("#1E4E79").unwrap();
            m.metallic = 0.12;
            m.roughness = 0.24;
            m.extensions.clearcoat = 0.85;
            m.extensions.clearcoat_roughness = 0.08;
            m.layers = single_layer(MaterialLayer {
                name: "chipped_metal_edges".into(),
                enabled: true,
                opacity: 0.65,
                blend_mode: BlendMode::Normal,
                mask: LayerMask::EdgeWear {
                    curvature_threshold: 0.32,
                    sharpness: 3.0,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(0.72, 0.74, 0.77),
                }),
                roughness: Some(0.28),
                metallic: Some(0.95),
                height_bump: -0.05,
            });
        }
        Plastic => {
            m.name = "ABS Plastic".into();
            m.base_color = LinearColor::from_hex("#D84A38").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.32;
            m.extensions.clearcoat = 0.3;
            m.extensions.clearcoat_roughness = 0.18;
        }
        Rubber => {
            m.name = "Vulcanized Rubber".into();
            m.base_color = LinearColor::from_hex("#232529").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.84;
            m.layers = single_layer(MaterialLayer {
                name: "elastomer_dust".into(),
                enabled: true,
                opacity: 0.25,
                blend_mode: BlendMode::Screen,
                mask: LayerMask::Noise {
                    frequency: 18.0,
                    threshold: 0.5,
                    softness: 0.35,
                    seed: 33,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(0.12, 0.13, 0.14),
                }),
                roughness: Some(0.92),
                metallic: None,
                height_bump: 0.04,
            });
        }
        Glass => {
            m.name = "Clear Glass".into();
            m.base_color = LinearColor::new(0.86, 0.95, 0.97, 0.28);
            m.metallic = 0.0;
            m.roughness = 0.04;
            m.opacity = 0.28;
            m.alpha_mode = AlphaMode::Blend;
            m.double_sided = true;
            m.extensions.transmission = 0.92;
            m.extensions.ior = 1.52;
            m.extensions.clearcoat = 1.0;
            m.extensions.clearcoat_roughness = 0.02;
        }
        Ceramic => {
            m.name = "Glazed Ceramic".into();
            m.base_color = LinearColor::from_hex("#EDE8DC").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.16;
            m.extensions.clearcoat = 0.9;
            m.extensions.clearcoat_roughness = 0.06;
        }
        Wood => {
            m.name = "Walnut Wood".into();
            m.base_color = LinearColor::from_hex("#6E4427").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.52;
            m.extensions.clearcoat = 0.2;
            m.extensions.clearcoat_roughness = 0.35;
            m.layers = single_layer(MaterialLayer {
                name: "wood_grain_bands".into(),
                enabled: true,
                opacity: 0.55,
                blend_mode: BlendMode::Multiply,
                mask: LayerMask::Noise {
                    frequency: 9.0,
                    threshold: 0.48,
                    softness: 0.28,
                    seed: 77,
                },
                color: Some(ColorSource::NoiseVariation {
                    color_a: LinearColor::from_hex("#452714").unwrap(),
                    color_b: LinearColor::from_hex("#8D5B34").unwrap(),
                    frequency: 14.0,
                    seed: 78,
                }),
                roughness: Some(0.64),
                metallic: None,
                height_bump: -0.06,
            });
        }
        Stone => {
            m.name = "Carved Limestone".into();
            m.base_color = LinearColor::from_hex("#9E988C").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.86;
            m.layers = MaterialLayerStack {
                layers: vec![
                    MaterialLayer {
                        name: "mineral_mottle".into(),
                        enabled: true,
                        opacity: 0.45,
                        blend_mode: BlendMode::Overlay,
                        mask: LayerMask::Noise {
                            frequency: 12.0,
                            threshold: 0.45,
                            softness: 0.3,
                            seed: 91,
                        },
                        color: Some(ColorSource::Solid {
                            color: LinearColor::rgb(0.42, 0.40, 0.36),
                        }),
                        roughness: Some(0.92),
                        metallic: None,
                        height_bump: -0.1,
                    },
                    MaterialLayer {
                        name: "crevice_grime".into(),
                        enabled: true,
                        opacity: 0.5,
                        blend_mode: BlendMode::Multiply,
                        mask: LayerMask::CreviceDirt {
                            curvature_threshold: 0.08,
                            intensity: 2.2,
                        },
                        color: Some(ColorSource::Solid {
                            color: LinearColor::rgb(0.28, 0.27, 0.24),
                        }),
                        roughness: Some(0.95),
                        metallic: None,
                        height_bump: 0.0,
                    },
                ],
            };
        }
        Concrete => {
            m.name = "Cast Concrete".into();
            m.base_color = LinearColor::from_hex("#848688").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.90;
            m.layers = single_layer(MaterialLayer {
                name: "aggregate_speckle".into(),
                enabled: true,
                opacity: 0.35,
                blend_mode: BlendMode::Multiply,
                mask: LayerMask::Noise {
                    frequency: 24.0,
                    threshold: 0.5,
                    softness: 0.25,
                    seed: 105,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(0.55, 0.56, 0.57),
                }),
                roughness: Some(0.95),
                metallic: None,
                height_bump: -0.05,
            });
        }
        Leather => {
            m.name = "Saddle Leather".into();
            m.base_color = LinearColor::from_hex("#5A321E").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.46;
            m.extensions.sheen_color = LinearColor::rgb(0.32, 0.18, 0.11);
            m.extensions.sheen_roughness = 0.6;
            m.layers = MaterialLayerStack {
                layers: vec![
                    MaterialLayer {
                        name: "pebble_grain".into(),
                        enabled: true,
                        opacity: 0.4,
                        blend_mode: BlendMode::Multiply,
                        mask: LayerMask::Noise {
                            frequency: 32.0,
                            threshold: 0.5,
                            softness: 0.2,
                            seed: 201,
                        },
                        color: Some(ColorSource::Solid {
                            color: LinearColor::rgb(0.45, 0.24, 0.14),
                        }),
                        roughness: Some(0.58),
                        metallic: None,
                        height_bump: -0.08,
                    },
                    MaterialLayer {
                        name: "buffed_ridges".into(),
                        enabled: true,
                        opacity: 0.35,
                        blend_mode: BlendMode::Screen,
                        mask: LayerMask::EdgeWear {
                            curvature_threshold: 0.18,
                            sharpness: 2.0,
                        },
                        color: Some(ColorSource::Solid {
                            color: LinearColor::rgb(0.28, 0.16, 0.09),
                        }),
                        roughness: Some(0.30),
                        metallic: None,
                        height_bump: 0.0,
                    },
                ],
            };
        }
        Cotton => {
            m.name = "Woven Cotton".into();
            m.base_color = LinearColor::from_hex("#C9C2B6").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.88;
            m.extensions.sheen_color = LinearColor::rgb(0.85, 0.83, 0.78);
            m.extensions.sheen_roughness = 0.75;
        }
        Denim => {
            m.name = "Indigo Denim".into();
            m.base_color = LinearColor::from_hex("#2B4162").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.82;
            m.extensions.sheen_color = LinearColor::rgb(0.42, 0.54, 0.72);
            m.extensions.sheen_roughness = 0.68;
            m.layers = single_layer(MaterialLayer {
                name: "faded_twill_wear".into(),
                enabled: true,
                opacity: 0.4,
                blend_mode: BlendMode::Screen,
                mask: LayerMask::EdgeWear {
                    curvature_threshold: 0.15,
                    sharpness: 2.2,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::rgb(0.28, 0.36, 0.48),
                }),
                roughness: Some(0.76),
                metallic: None,
                height_bump: 0.02,
            });
        }
        Silk => {
            m.name = "Satin Silk".into();
            m.base_color = LinearColor::from_hex("#9E2A4B").unwrap();
            m.metallic = 0.05;
            m.roughness = 0.28;
            m.extensions.anisotropy = 0.65;
            m.extensions.sheen_color = LinearColor::rgb(0.95, 0.55, 0.68);
            m.extensions.sheen_roughness = 0.35;
        }
        Skin => {
            m.name = "Human Skin".into();
            m.base_color = LinearColor::from_hex("#DDA688").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.44;
            m.extensions.subsurface_color = LinearColor::rgb(0.92, 0.28, 0.16);
            m.extensions.subsurface_strength = 0.55;
            m.extensions.clearcoat = 0.12;
            m.extensions.clearcoat_roughness = 0.32;
            m.layers = single_layer(MaterialLayer {
                name: "skin_tonal_variation".into(),
                enabled: true,
                opacity: 0.25,
                blend_mode: BlendMode::Overlay,
                mask: LayerMask::Noise {
                    frequency: 10.0,
                    threshold: 0.5,
                    softness: 0.4,
                    seed: 301,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::from_hex("#C9836B").unwrap(),
                }),
                roughness: Some(0.52),
                metallic: None,
                height_bump: -0.02,
            });
        }
        Hair => {
            m.name = "Natural Hair".into();
            m.base_color = LinearColor::from_hex("#3A251B").unwrap();
            m.metallic = 0.0;
            m.roughness = 0.34;
            m.extensions.anisotropy = 0.85;
            m.extensions.sheen_color = LinearColor::rgb(0.45, 0.30, 0.22);
            m.extensions.sheen_roughness = 0.45;
            m.layers = single_layer(MaterialLayer {
                name: "root_to_tip_gradient".into(),
                enabled: true,
                opacity: 0.75,
                blend_mode: BlendMode::Normal,
                mask: LayerMask::Constant { value: 1.0 },
                color: Some(ColorSource::LinearGradient {
                    ramp: ColorRamp {
                        stops: vec![
                            ColorStop {
                                position: 0.0,
                                color: LinearColor::from_hex("#22140E").unwrap(),
                            },
                            ColorStop {
                                position: 0.55,
                                color: LinearColor::from_hex("#452B1E").unwrap(),
                            },
                            ColorStop {
                                position: 1.0,
                                color: LinearColor::from_hex("#6E4934").unwrap(),
                            },
                        ],
                    },
                    angle_deg: 90.0,
                    object_space: true,
                }),
                roughness: None,
                metallic: None,
                height_bump: 0.0,
            });
        }
        AnimeSkin => {
            m.name = "Anime Skin".into();
            m.shading_model = ShadingModel::Toon;
            m.base_color = LinearColor::from_hex("#FFE0CC").unwrap();
            m.roughness = 0.55;
            m.toon.bands = 2;
            m.toon.shadow_tint = LinearColor::from_hex("#D99482").unwrap();
            m.toon.rim_color = LinearColor::rgb(1.0, 0.94, 0.88);
            m.toon.rim_strength = 0.25;
            m.toon.specular_strength = 0.15;
            m.toon.outline_width = 0.008;
            m.toon.outline_color = LinearColor::from_hex("#59342B").unwrap();
        }
        AnimeHair => {
            m.name = "Anime Hair".into();
            m.shading_model = ShadingModel::Toon;
            m.base_color = LinearColor::from_hex("#3D5AA6").unwrap();
            m.roughness = 0.25;
            m.toon.bands = 3;
            m.toon.shadow_tint = LinearColor::from_hex("#222F66").unwrap();
            m.toon.rim_color = LinearColor::from_hex("#99CCFF").unwrap();
            m.toon.rim_strength = 0.65;
            m.toon.specular_threshold = 0.82;
            m.toon.specular_strength = 0.92;
            m.toon.outline_width = 0.011;
            m.toon.outline_color = LinearColor::from_hex("#141A36").unwrap();
            m.layers = single_layer(MaterialLayer {
                name: "anime_hair_gradient".into(),
                enabled: true,
                opacity: 0.85,
                blend_mode: BlendMode::Normal,
                mask: LayerMask::Constant { value: 1.0 },
                color: Some(ColorSource::LinearGradient {
                    ramp: ColorRamp::two_stop(
                        LinearColor::from_hex("#26397A").unwrap(),
                        LinearColor::from_hex("#6E9BE8").unwrap(),
                    ),
                    angle_deg: 90.0,
                    object_space: true,
                }),
                roughness: None,
                metallic: None,
                height_bump: 0.0,
            });
        }
        StylisedClothing => {
            m.name = "Stylised Clothing".into();
            m.shading_model = ShadingModel::Toon;
            m.base_color = LinearColor::from_hex("#C93B4B").unwrap();
            m.roughness = 0.72;
            m.toon.bands = 3;
            m.toon.shadow_tint = LinearColor::from_hex("#6B1E36").unwrap();
            m.toon.rim_color = LinearColor::from_hex("#FFCCD5").unwrap();
            m.toon.rim_strength = 0.35;
            m.toon.specular_strength = 0.12;
            m.toon.outline_width = 0.012;
            m.toon.outline_color = LinearColor::from_hex("#2B111C").unwrap();
        }
    }

    m
}

fn single_layer(layer: MaterialLayer) -> MaterialLayerStack {
    MaterialLayerStack {
        layers: vec![layer],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{GraphNodeKind, MaterialGraph};
    use bleshy_core::{ErrorCode, ResourceBudgets};

    #[test]
    fn all_22_presets_validate_and_are_distinct() {
        let infos = list_presets();
        assert_eq!(infos.len(), 22);
        let mut names = std::collections::HashSet::new();
        for info in infos {
            let mat = build_preset_material(info.kind);
            mat.validate().unwrap();
            assert!(names.insert(mat.name.clone()));
        }
    }

    #[test]
    fn material_graph_cycle_detection_folding_and_wgsl() {
        let budgets = ResourceBudgets::default();
        let mut g = MaterialGraph::default();
        let c1 = g.add_node(GraphNodeKind::ConstScalar { value: 0.25 });
        let c2 = g.add_node(GraphNodeKind::ConstScalar { value: 0.5 });
        let add = g.add_node(GraphNodeKind::Add);
        g.connect(c1, add, "a");
        g.connect(c2, add, "b");
        g.outputs.roughness = Some(add);

        let order = g.validate(&budgets).unwrap();
        let eval = g.evaluate_cpu(
            &order,
            &crate::coloring::SurfaceEvalContext {
                uv: bleshy_math::Vec2::splat(0.5),
                object_pos: bleshy_math::Vec3::ZERO,
                world_pos: bleshy_math::Vec3::ZERO,
                normal: bleshy_math::Vec3::Y,
                curvature: 0.0,
                region: "default",
            },
            crate::coloring::EvaluatedSurface {
                base_color: LinearColor::WHITE,
                metallic: 0.0,
                roughness: 0.5,
                emissive: LinearColor::BLACK,
                ao: 1.0,
                opacity: 1.0,
                height: 0.0,
            },
        );
        assert!((eval.roughness - 0.75).abs() < 1e-5);
        assert_eq!(g.fold_constants(), 1);

        let wgsl = g.compile_wgsl(&budgets).unwrap();
        assert!(wgsl.contains("fn eval_material_graph"));

        // Introduce a real 2-node cycle (c1 -> add -> c1) and verify rejection
        g.connect(c1, add, "a");
        g.connect(add, c1, "a");
        let err = g.validate(&budgets).unwrap_err();
        assert_eq!(err.code, ErrorCode::GraphCycle);
    }
}
