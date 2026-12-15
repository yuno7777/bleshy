//! Milestone I.5 Section 5: 41-Material Shading Laboratory & Shader Feature Verification.
//!
//! Covers all 41 explicitly requested materials across 5 categories:
//! - 10 Metals
//! - 8 Organic materials
//! - 7 Fabrics
//! - 8 Architectural materials
//! - 8 Synthetic & Specialised materials
//!
//! Every material uses physically grounded parameters, procedural textures/normal maps,
//! extensions (clearcoat, anisotropy, sheen, SSS, transmission/IOR), or Toon shading—never
//! flat base-color-only placeholders.

use crate::stress_assets::{add_obj, attach_procedural_maps, build_parametric_surface};
use bleshy_core::{ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::PrimitiveOptions;
use bleshy_geometry::{PrimitiveSpec, bevel_mesh, generate_primitive};
use bleshy_material::{
    AlphaMode, BlendMode, ColorRamp, ColorSource, LayerMask, MaterialDefinition, MaterialLayer,
    MaterialPresetKind, ShadingModel, ToonParams, build_preset_material,
};
use bleshy_math::{LinearColor, Transform, Vec2, Vec3};
use bleshy_scene::{Light, LightKind, LightingPreset, Scene};
use bleshy_texture::{
    ProceduralTextureKind, ProceduralTextureSpec, generate_procedural_texture,
    height_to_normal_texture,
};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabMaterialInfo {
    pub slug: String,
    pub label: String,
    pub category: String,
    pub fidelity_note: String,
    pub physically_based: bool,
    pub relevant_flat: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwatchGeometry {
    Sphere,
    CurvedClothSaddle,
    FlatTile,
}

/// All 41 Section 5 material catalog descriptors.
#[must_use]
pub fn lab_material_catalog() -> Vec<LabMaterialInfo> {
    vec![
        // --- 10 Metals ---
        info(
            "polished_gold",
            "Polished Gold",
            "Metals",
            "Full GGX conductor Fresnel + metallic IBL reflection.",
            true,
            false,
        ),
        info(
            "brushed_aluminium",
            "Brushed Aluminium",
            "Metals",
            "Anisotropic brushed stripe normal + metallic sheen.",
            true,
            true,
        ),
        info(
            "chrome",
            "Chrome",
            "Metals",
            "Mirror-smooth conductor (roughness 0.03); reflections come from analytical studio dome IBL (no SSR/raytracing).",
            true,
            false,
        ),
        info(
            "stainless_steel",
            "Stainless Steel",
            "Metals",
            "Fine directional brushed micro-scratches + metallic GGX.",
            true,
            true,
        ),
        info(
            "copper",
            "Copper",
            "Metals",
            "Warm conductor F0 reflectance with subtle micro-grain.",
            true,
            false,
        ),
        info(
            "oxidised_copper",
            "Oxidised Copper",
            "Metals",
            "Patina turquoise-copper FBM blend + layered roughness contrast.",
            true,
            true,
        ),
        info(
            "rusted_iron",
            "Rusted Iron",
            "Metals",
            "Voronoi/turbulence oxide pitting normal map + low-metallic rust overcoat.",
            true,
            true,
        ),
        info(
            "painted_steel",
            "Painted Steel",
            "Metals",
            "Clearcoat automotive enamel over metallic base + subtle wear.",
            true,
            true,
        ),
        info(
            "anodised_titanium",
            "Anodised Titanium",
            "Metals",
            "Blue-violet anodized metallic tint + directional anisotropy.",
            true,
            false,
        ),
        info(
            "scratched_metal",
            "Scratched Metal",
            "Metals",
            "Procedural SurfaceScratches height-to-normal + micro-roughness variation.",
            true,
            true,
        ),
        // --- 8 Organic ---
        info(
            "human_skin",
            "Human Skin",
            "Organic",
            "Pore normal map + warm wrap-diffuse SSS approximation (not screen-space/random-walk SSS).",
            false,
            false,
        ),
        info(
            "stylised_anime_skin",
            "Stylised Anime Skin",
            "Organic",
            "Quantised cel bands, cool lavender shadow tint, and controlled rim light.",
            false,
            false,
        ),
        info(
            "silver_hair",
            "Silver Hair",
            "Organic",
            "Anisotropic strand stripes + root-to-tip silver gradient (GGX anisotropy approx., not Marschner BCSDF).",
            false,
            false,
        ),
        info(
            "dark_hair",
            "Dark Hair",
            "Organic",
            "Deep espresso-indigo anisotropic strand normal + shifted highlight sheen.",
            false,
            false,
        ),
        info(
            "leather",
            "Leather",
            "Organic",
            "Voronoi pebble grain albedo/normal + supple sheen.",
            true,
            true,
        ),
        info(
            "bark",
            "Bark",
            "Organic",
            "Deep vertical furrowed wood-grain height-to-normal + matte roughness.",
            true,
            true,
        ),
        info(
            "leaves",
            "Leaves",
            "Organic",
            "Organic vein turbulence + backlit green wrap-SSS approximation.",
            false,
            true,
        ),
        info(
            "reptile_scales",
            "Reptile Scales",
            "Organic",
            "Steep Voronoi scale relief normal map + clearcoat moisture gloss.",
            true,
            true,
        ),
        // --- 7 Fabrics ---
        info(
            "cotton",
            "Cotton",
            "Fabrics",
            "Fine orthogonal FabricWeave normal + matte diffuse sheen.",
            true,
            true,
        ),
        info(
            "denim",
            "Denim",
            "Fabrics",
            "Diagonal indigo twill weave normal + high roughness + subtle fuzz sheen.",
            true,
            true,
        ),
        info(
            "silk",
            "Silk",
            "Fabrics",
            "High sheen + directional anisotropic specular sheen (no full woven microcylinder BRDF).",
            false,
            true,
        ),
        info(
            "velvet",
            "Velvet",
            "Fabrics",
            "Strong grazing-angle Charlie-like sheen lobe + dark core absorption.",
            false,
            true,
        ),
        info(
            "wool",
            "Wool",
            "Fabrics",
            "Coarse knitted FBM loft + warm grazing sheen.",
            true,
            true,
        ),
        info(
            "woven_fabric",
            "Woven Fabric",
            "Fabrics",
            "High-contrast basket-weave procedural albedo & steep normal map.",
            true,
            true,
        ),
        info(
            "embroidered_fabric",
            "Embroidered Fabric",
            "Fabrics",
            "Gold-on-crimson checkerboard/brocade pattern with metallic thread accents.",
            false,
            true,
        ),
        // --- 8 Architectural ---
        info(
            "marble",
            "Marble",
            "Architectural",
            "Domain-warped veined procedural marble + polished clearcoat gloss.",
            true,
            true,
        ),
        info(
            "granite",
            "Granite",
            "Architectural",
            "Speckled multi-mineral quartz/mica grain + subtle mineral specular.",
            true,
            true,
        ),
        info(
            "concrete",
            "Concrete",
            "Architectural",
            "Poured formwork FBM pitting normal + matte roughness 0.90.",
            true,
            true,
        ),
        info(
            "brick",
            "Brick",
            "Architectural",
            "Running-bond mortar-recessed Brick height-to-normal + terracotta clay variation.",
            true,
            true,
        ),
        info(
            "weathered_wood",
            "Weathered Wood",
            "Architectural",
            "Sun-bleached silver-brown grain + deep weathered plank normal.",
            true,
            true,
        ),
        info(
            "polished_wood",
            "Polished Wood",
            "Architectural",
            "Rich mahogany grain under glossy clearcoat lacquer.",
            true,
            true,
        ),
        info(
            "ceramic",
            "Ceramic",
            "Architectural",
            "Smooth kiln-glazed ivory porcelain with sharp clearcoat highlight.",
            true,
            false,
        ),
        info(
            "moss_covered_stone",
            "Moss-Covered Stone",
            "Architectural",
            "Voronoi stone crevices overlaid with damp moss albedo/roughness contrast.",
            true,
            true,
        ),
        // --- 8 Synthetic & Specialised ---
        info(
            "clear_glass",
            "Clear Glass",
            "Synthetic",
            "Alpha-blended Fresnel + clearcoat approximation (no refractive ray bending or caustics).",
            false,
            false,
        ),
        info(
            "frosted_glass",
            "Frosted Glass",
            "Synthetic",
            "Rough micro-blasted translucent blend (no screen-space background blur refraction).",
            false,
            true,
        ),
        info(
            "rubber",
            "Rubber",
            "Synthetic",
            "Fine speckled vulcanized rubber micro-bump + broad diffuse-specular rolloff.",
            true,
            true,
        ),
        info(
            "glossy_plastic",
            "Glossy Plastic",
            "Synthetic",
            "Clean dielectric Fresnel (F0=0.04) + clearcoat gloss over saturated crimson.",
            true,
            false,
        ),
        info(
            "matte_plastic",
            "Matte Plastic",
            "Synthetic",
            "Bead-blasted polymer grain normal + high roughness 0.68.",
            true,
            true,
        ),
        info(
            "carbon_fibre",
            "Carbon Fibre",
            "Synthetic",
            "Tight diagonal FabricWeave charcoal pattern under glossy epoxy clearcoat.",
            true,
            true,
        ),
        info(
            "automotive_paint",
            "Automotive Paint",
            "Synthetic",
            "Metallic emerald-teal flake basecoat + razor-sharp clearcoat lacquer.",
            true,
            false,
        ),
        info(
            "emissive_material",
            "Emissive Material",
            "Synthetic",
            "HDR neon plasma emission triggering post-process bloom.",
            true,
            true,
        ),
    ]
}

fn info(
    slug: &str,
    label: &str,
    category: &str,
    fidelity_note: &str,
    physically_based: bool,
    relevant_flat: bool,
) -> LabMaterialInfo {
    LabMaterialInfo {
        slug: slug.into(),
        label: label.into(),
        category: category.into(),
        fidelity_note: fidelity_note.into(),
        physically_based,
        relevant_flat,
    }
}

/// Build the configured `MaterialDefinition` (and attach procedural textures to `scene`)
/// for any of the 41 Section 5 material slugs.
pub fn build_lab_material(
    scene: &mut Scene,
    slug: &str,
    tex_res: u32,
    budgets: &ResourceBudgets,
) -> MaterialDefinition {
    let mut m = MaterialDefinition::new(slug);
    match slug {
        // --- 10 Metals ---
        "polished_gold" => {
            m = build_preset_material(MaterialPresetKind::Gold);
            m.roughness = 0.08;
        }
        "brushed_aluminium" => {
            m = build_preset_material(MaterialPresetKind::Aluminium);
            m.roughness = 0.28;
            m.extensions.anisotropy = 0.72;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Stripes,
                36.0,
                501,
                0.75,
                LinearColor::from_hex("#C4CAD2").unwrap(),
                LinearColor::from_hex("#E3E8EE").unwrap(),
                tex_res,
                budgets,
            );
        }
        "chrome" => {
            m.base_color = LinearColor::from_hex("#F0F4F8").unwrap();
            m.metallic = 1.0;
            m.roughness = 0.03;
        }
        "stainless_steel" => {
            m = build_preset_material(MaterialPresetKind::BrushedSteel);
            m.metallic = 0.96;
            m.roughness = 0.22;
            m.extensions.anisotropy = 0.55;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::SurfaceScratches,
                18.0,
                502,
                0.55,
                LinearColor::from_hex("#B5BDC6").unwrap(),
                LinearColor::from_hex("#DCE2E8").unwrap(),
                tex_res,
                budgets,
            );
        }
        "copper" => {
            m = build_preset_material(MaterialPresetKind::Copper);
            m.roughness = 0.18;
        }
        "oxidised_copper" => {
            m.metallic = 0.42;
            m.roughness = 0.54;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Turbulence,
                8.0,
                503,
                1.8,
                LinearColor::from_hex("#3E8E7E").unwrap(),
                LinearColor::from_hex("#A85B38").unwrap(),
                tex_res,
                budgets,
            );
            m.layers.layers.push(MaterialLayer {
                name: "verdigris_patina".into(),
                enabled: true,
                opacity: 0.45,
                blend_mode: BlendMode::Normal,
                mask: LayerMask::Noise {
                    frequency: 6.0,
                    threshold: 0.48,
                    softness: 0.25,
                    seed: 503,
                },
                color: Some(ColorSource::Solid {
                    color: LinearColor::from_hex("#4BA692").unwrap(),
                }),
                roughness: Some(0.76),
                metallic: Some(0.15),
                height_bump: 0.0,
            });
        }
        "rusted_iron" => {
            m.metallic = 0.26;
            m.roughness = 0.82;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Voronoi,
                12.0,
                504,
                2.8,
                LinearColor::from_hex("#4A2112").unwrap(),
                LinearColor::from_hex("#9E441A").unwrap(),
                tex_res,
                budgets,
            );
        }
        "painted_steel" => {
            m = build_preset_material(MaterialPresetKind::PaintedMetal);
            m.base_color = LinearColor::from_hex("#224973").unwrap();
            m.metallic = 0.32;
            m.roughness = 0.26;
            m.extensions.clearcoat = 0.78;
            m.extensions.clearcoat_roughness = 0.08;
        }
        "anodised_titanium" => {
            m.base_color = LinearColor::from_hex("#53599A").unwrap();
            m.metallic = 0.94;
            m.roughness = 0.20;
            m.extensions.anisotropy = 0.50;
        }
        "scratched_metal" => {
            m.metallic = 0.92;
            m.roughness = 0.34;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::SurfaceScratches,
                14.0,
                505,
                2.4,
                LinearColor::from_hex("#6E747C").unwrap(),
                LinearColor::from_hex("#BCC3CC").unwrap(),
                tex_res,
                budgets,
            );
        }
        // --- 8 Organic ---
        "human_skin" => {
            m = build_preset_material(MaterialPresetKind::Skin);
            m.roughness = 0.44;
            m.extensions.subsurface_color = LinearColor::rgb(0.92, 0.28, 0.16);
            m.extensions.subsurface_strength = 0.48;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Speckled,
                28.0,
                506,
                0.55,
                LinearColor::from_hex("#D49B7E").unwrap(),
                LinearColor::from_hex("#EAB89C").unwrap(),
                tex_res,
                budgets,
            );
        }
        "stylised_anime_skin" => {
            m = build_preset_material(MaterialPresetKind::AnimeSkin);
            m.shading_model = ShadingModel::Toon;
            m.base_color = LinearColor::from_hex("#F9DFCE").unwrap();
            m.toon = ToonParams {
                bands: 3,
                shadow_tint: LinearColor::from_hex("#C996A8").unwrap(),
                rim_color: LinearColor::from_hex("#FFF5EB").unwrap(),
                rim_power: 3.4,
                rim_strength: 0.42,
                specular_threshold: 0.93,
                specular_strength: 0.25,
                outline_width: 0.008,
                outline_color: LinearColor::from_hex("#38222B").unwrap(),
            };
        }
        "silver_hair" => {
            m.metallic = 0.14;
            m.roughness = 0.26;
            m.extensions.anisotropy = 0.85;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Stripes,
                42.0,
                507,
                1.6,
                LinearColor::from_hex("#A2ACC4").unwrap(),
                LinearColor::from_hex("#EBF0FA").unwrap(),
                tex_res,
                budgets,
            );
        }
        "dark_hair" => {
            m = build_preset_material(MaterialPresetKind::Hair);
            m.metallic = 0.10;
            m.roughness = 0.28;
            m.extensions.anisotropy = 0.85;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Stripes,
                44.0,
                508,
                1.5,
                LinearColor::from_hex("#141219").unwrap(),
                LinearColor::from_hex("#2E2838").unwrap(),
                tex_res,
                budgets,
            );
        }
        "leather" => {
            m = build_preset_material(MaterialPresetKind::Leather);
            m.roughness = 0.48;
            m.extensions.sheen_color = LinearColor::rgb(0.32, 0.22, 0.16);
            m.extensions.sheen_roughness = 0.65;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Voronoi,
                20.0,
                509,
                2.0,
                LinearColor::from_hex("#3B2012").unwrap(),
                LinearColor::from_hex("#693C24").unwrap(),
                tex_res,
                budgets,
            );
        }
        "bark" => {
            m.roughness = 0.90;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::WoodGrain,
                12.0,
                510,
                3.0,
                LinearColor::from_hex("#2A1D14").unwrap(),
                LinearColor::from_hex("#5E4634").unwrap(),
                tex_res,
                budgets,
            );
        }
        "leaves" => {
            m.roughness = 0.52;
            m.extensions.subsurface_color = LinearColor::rgb(0.42, 0.80, 0.16);
            m.extensions.subsurface_strength = 0.52;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Turbulence,
                10.0,
                511,
                1.4,
                LinearColor::from_hex("#22521D").unwrap(),
                LinearColor::from_hex("#5E962E").unwrap(),
                tex_res,
                budgets,
            );
        }
        "reptile_scales" => {
            m.roughness = 0.36;
            m.metallic = 0.06;
            m.extensions.clearcoat = 0.42;
            m.extensions.clearcoat_roughness = 0.24;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Voronoi,
                18.0,
                512,
                3.2,
                LinearColor::from_hex("#1E3824").unwrap(),
                LinearColor::from_hex("#507834").unwrap(),
                tex_res,
                budgets,
            );
        }
        // --- 7 Fabrics ---
        "cotton" => {
            m = build_preset_material(MaterialPresetKind::Cotton);
            m.roughness = 0.88;
            m.extensions.sheen_color = LinearColor::rgb(0.75, 0.72, 0.68);
            m.extensions.sheen_roughness = 0.80;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::FabricWeave,
                22.0,
                513,
                1.4,
                LinearColor::from_hex("#C9C0B4").unwrap(),
                LinearColor::from_hex("#E6DFD5").unwrap(),
                tex_res,
                budgets,
            );
        }
        "denim" => {
            m = build_preset_material(MaterialPresetKind::Denim);
            m.roughness = 0.86;
            m.extensions.sheen_color = LinearColor::rgb(0.40, 0.50, 0.68);
            m.extensions.sheen_roughness = 0.72;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::FabricWeave,
                20.0,
                514,
                1.9,
                LinearColor::from_hex("#1D3354").unwrap(),
                LinearColor::from_hex("#46648C").unwrap(),
                tex_res,
                budgets,
            );
        }
        "silk" => {
            m = build_preset_material(MaterialPresetKind::Silk);
            m.base_color = LinearColor::from_hex("#99284C").unwrap();
            m.roughness = 0.28;
            m.extensions.anisotropy = 0.75;
            m.extensions.sheen_color = LinearColor::rgb(1.0, 0.62, 0.75);
            m.extensions.sheen_roughness = 0.30;
        }
        "velvet" => {
            m.base_color = LinearColor::from_hex("#2E123B").unwrap();
            m.roughness = 0.82;
            m.extensions.sheen_color = LinearColor::rgb(0.84, 0.42, 0.96);
            m.extensions.sheen_roughness = 0.34;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::FractalNoise,
                24.0,
                515,
                0.7,
                LinearColor::from_hex("#220B2E").unwrap(),
                LinearColor::from_hex("#481D5C").unwrap(),
                tex_res,
                budgets,
            );
        }
        "wool" => {
            m.roughness = 0.94;
            m.extensions.sheen_color = LinearColor::rgb(0.82, 0.75, 0.64);
            m.extensions.sheen_roughness = 0.85;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Turbulence,
                18.0,
                516,
                2.2,
                LinearColor::from_hex("#6D5944").unwrap(),
                LinearColor::from_hex("#A38C70").unwrap(),
                tex_res,
                budgets,
            );
        }
        "woven_fabric" => {
            m.roughness = 0.84;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::FabricWeave,
                12.0,
                517,
                2.6,
                LinearColor::from_hex("#754428").unwrap(),
                LinearColor::from_hex("#D4A86A").unwrap(),
                tex_res,
                budgets,
            );
        }
        "embroidered_fabric" => {
            m.roughness = 0.56;
            m.metallic = 0.28;
            m.extensions.sheen_color = LinearColor::rgb(0.95, 0.78, 0.35);
            m.extensions.sheen_roughness = 0.42;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Checker,
                10.0,
                518,
                2.2,
                LinearColor::from_hex("#691220").unwrap(),
                LinearColor::from_hex("#D9A842").unwrap(),
                tex_res,
                budgets,
            );
        }
        // --- 8 Architectural ---
        "marble" => {
            m.roughness = 0.14;
            m.extensions.clearcoat = 0.72;
            m.extensions.clearcoat_roughness = 0.08;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Marble,
                5.0,
                519,
                0.45,
                LinearColor::from_hex("#383E46").unwrap(),
                LinearColor::from_hex("#ECECE8").unwrap(),
                tex_res,
                budgets,
            );
        }
        "granite" => {
            m.roughness = 0.46;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Speckled,
                26.0,
                520,
                1.5,
                LinearColor::from_hex("#34363A").unwrap(),
                LinearColor::from_hex("#9A9894").unwrap(),
                tex_res,
                budgets,
            );
        }
        "concrete" => {
            m = build_preset_material(MaterialPresetKind::Concrete);
            m.roughness = 0.90;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::FractalNoise,
                10.0,
                521,
                1.8,
                LinearColor::from_hex("#686A6B").unwrap(),
                LinearColor::from_hex("#999B9A").unwrap(),
                tex_res,
                budgets,
            );
        }
        "brick" => {
            m.roughness = 0.86;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Brick,
                6.0,
                522,
                2.8,
                LinearColor::from_hex("#5E291D").unwrap(),
                LinearColor::from_hex("#A84B32").unwrap(),
                tex_res,
                budgets,
            );
        }
        "weathered_wood" => {
            m.roughness = 0.86;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::WoodGrain,
                8.0,
                523,
                2.4,
                LinearColor::from_hex("#4E473E").unwrap(),
                LinearColor::from_hex("#8A8072").unwrap(),
                tex_res,
                budgets,
            );
        }
        "polished_wood" => {
            m = build_preset_material(MaterialPresetKind::Wood);
            m.roughness = 0.18;
            m.extensions.clearcoat = 0.88;
            m.extensions.clearcoat_roughness = 0.06;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::WoodGrain,
                7.0,
                524,
                0.85,
                LinearColor::from_hex("#38190B").unwrap(),
                LinearColor::from_hex("#87441E").unwrap(),
                tex_res,
                budgets,
            );
        }
        "ceramic" => {
            m = build_preset_material(MaterialPresetKind::Ceramic);
            m.base_color = LinearColor::from_hex("#EAE7DF").unwrap();
            m.roughness = 0.12;
            m.extensions.clearcoat = 0.90;
            m.extensions.clearcoat_roughness = 0.05;
        }
        "moss_covered_stone" => {
            m.roughness = 0.88;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Voronoi,
                10.0,
                525,
                2.5,
                LinearColor::from_hex("#2E4A20").unwrap(),
                LinearColor::from_hex("#76786E").unwrap(),
                tex_res,
                budgets,
            );
        }
        // --- 8 Synthetic & Specialised ---
        "clear_glass" => {
            m = build_preset_material(MaterialPresetKind::Glass);
            m.base_color = LinearColor::rgb(0.88, 0.96, 1.0);
            m.roughness = 0.03;
            m.opacity = 0.24;
            m.alpha_mode = AlphaMode::Blend;
            m.extensions.clearcoat = 1.0;
            m.extensions.clearcoat_roughness = 0.02;
            m.extensions.ior = 1.52;
            m.extensions.transmission = 0.95;
        }
        "frosted_glass" => {
            m.base_color = LinearColor::rgb(0.84, 0.92, 0.96);
            m.roughness = 0.42;
            m.opacity = 0.56;
            m.alpha_mode = AlphaMode::Blend;
            m.extensions.ior = 1.50;
            m.extensions.transmission = 0.55;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Speckled,
                32.0,
                526,
                0.65,
                LinearColor::from_hex("#C8DCE6").unwrap(),
                LinearColor::from_hex("#EAF4F8").unwrap(),
                tex_res,
                budgets,
            );
        }
        "rubber" => {
            m = build_preset_material(MaterialPresetKind::Rubber);
            m.roughness = 0.72;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::Speckled,
                36.0,
                527,
                0.90,
                LinearColor::from_hex("#141518").unwrap(),
                LinearColor::from_hex("#24262B").unwrap(),
                tex_res,
                budgets,
            );
        }
        "glossy_plastic" => {
            m = build_preset_material(MaterialPresetKind::Plastic);
            m.base_color = LinearColor::from_hex("#CC2438").unwrap();
            m.roughness = 0.14;
            m.extensions.clearcoat = 0.85;
            m.extensions.clearcoat_roughness = 0.06;
        }
        "matte_plastic" => {
            m.roughness = 0.68;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::WhiteNoise,
                40.0,
                528,
                0.45,
                LinearColor::from_hex("#2F6D8F").unwrap(),
                LinearColor::from_hex("#3B7EA3").unwrap(),
                tex_res,
                budgets,
            );
        }
        "carbon_fibre" => {
            m.metallic = 0.24;
            m.roughness = 0.24;
            m.extensions.clearcoat = 0.95;
            m.extensions.clearcoat_roughness = 0.05;
            attach_procedural_maps(
                scene,
                &mut m,
                ProceduralTextureKind::FabricWeave,
                26.0,
                529,
                1.4,
                LinearColor::from_hex("#111317").unwrap(),
                LinearColor::from_hex("#343942").unwrap(),
                tex_res,
                budgets,
            );
        }
        "automotive_paint" => {
            m.base_color = LinearColor::from_hex("#0D685E").unwrap();
            m.metallic = 0.62;
            m.roughness = 0.20;
            m.extensions.clearcoat = 1.0;
            m.extensions.clearcoat_roughness = 0.03;
        }
        "emissive_material" => {
            m.base_color = LinearColor::rgb(0.20, 0.92, 1.0);
            m.emissive = LinearColor::rgb(0.18, 0.85, 1.0);
            m.emissive_strength = 3.8;
            m.roughness = 0.15;
        }
        _ => {
            m.base_color = LinearColor::rgb(0.7, 0.7, 0.7);
        }
    }
    m
}

/// Build a single-material inspection scene on a Sphere, Curved Saddle Cloth, or Flat Tile
/// under identical neutral (or dramatic) lighting for unbiased side-by-side comparison.
pub fn build_single_material_swatch_scene(
    slug: &str,
    geom: SwatchGeometry,
    dramatic: bool,
    tex_res: u32,
    budgets: &ResourceBudgets,
) -> Scene {
    let mut scene = Scene::new(format!("swatch_{slug}"));
    scene.apply_lighting_preset(if dramatic {
        LightingPreset::DramaticCinematic
    } else {
        LightingPreset::NeutralInspection
    });
    if !dramatic {
        // Consistent controlled studio calibration environment
        scene.environment.sky_zenith = LinearColor::rgb(0.40, 0.48, 0.62);
        scene.environment.sky_horizon = LinearColor::rgb(0.76, 0.78, 0.82);
        scene.environment.ground_color = LinearColor::rgb(0.18, 0.18, 0.20);
        scene.environment.intensity = 1.0;
    }

    // Subtle checkered neutral calibration plinth behind/underneath transparent or glossy swatches
    let floor = generate_primitive(
        &PrimitiveSpec::Disk {
            radius: 2.6,
            segments: 36,
        },
        &PrimitiveOptions::default(),
        budgets,
    )
    .unwrap();
    let mut floor_mat = MaterialDefinition::new("calibration_base");
    floor_mat.roughness = 0.78;
    if let Ok(chk) = generate_procedural_texture(
        &ProceduralTextureSpec {
            name: "calib_checker".into(),
            kind: ProceduralTextureKind::Checker,
            role: TextureRole::BaseColor,
            width: 256,
            height: 256,
            scale: 8.0,
            ramp: Some(ColorRamp::two_stop(
                LinearColor::from_hex("#232730").unwrap(),
                LinearColor::from_hex("#383E4B").unwrap(),
            )),
            ..Default::default()
        },
        budgets,
    ) {
        floor_mat.textures.base_color = Some(scene.add_texture(chk));
        floor_mat.base_color = LinearColor::WHITE;
    }
    let floor_id = scene.materials.insert_definition(floor_mat);
    add_obj(
        &mut scene,
        "calib_floor",
        floor,
        Transform::from_translation(Vec3::new(0.0, -0.68, 0.0)),
        floor_id,
        budgets,
    );

    let mat = build_lab_material(&mut scene, slug, tex_res, budgets);
    let mat_id = scene.materials.insert_definition(mat);

    match geom {
        SwatchGeometry::Sphere => {
            let sphere = generate_primitive(
                &PrimitiveSpec::UvSphere {
                    radius: 0.64,
                    segments: 48,
                    rings: 32,
                },
                &PrimitiveOptions::default(),
                budgets,
            )
            .unwrap();
            add_obj(
                &mut scene,
                "material_sphere",
                sphere,
                Transform::IDENTITY,
                mat_id,
                budgets,
            );
        }
        SwatchGeometry::CurvedClothSaddle => {
            // Double-curved hyperbolic ribbon/drape surface exposing grazing Fresnel, sheen & folds
            let drape = build_parametric_surface(
                36,
                36,
                false,
                false,
                "curved_swatch",
                |u, v| {
                    let x = (u - 0.5) * 1.25;
                    let y = (v - 0.5) * 1.15;
                    let z = 0.24 * (u * PI * 2.0).sin() * (v * PI).sin()
                        + 0.14 * ((u - 0.5).powi(2) - (v - 0.5).powi(2));
                    Vec3::new(x, y, z)
                },
                |_, _| [1.0, 1.0, 1.0, 1.0],
            );
            add_obj(
                &mut scene,
                "material_curved_drape",
                drape,
                Transform::from_euler_deg(
                    Vec3::new(0.0, 0.02, 0.0),
                    Vec3::new(-14.0, 18.0, 0.0),
                    Vec3::ONE,
                ),
                mat_id,
                budgets,
            );
        }
        SwatchGeometry::FlatTile => {
            let tile = bevel_mesh(
                &generate_primitive(
                    &PrimitiveSpec::Box {
                        width: 1.15,
                        height: 1.15,
                        depth: 0.14,
                    },
                    &PrimitiveOptions::default(),
                    budgets,
                )
                .unwrap(),
                0.025,
                2,
                budgets,
            )
            .unwrap();
            add_obj(
                &mut scene,
                "material_flat_tile",
                tile,
                Transform::from_euler_deg(Vec3::ZERO, Vec3::new(-16.0, 18.0, 0.0), Vec3::ONE),
                mat_id,
                budgets,
            );
        }
    }
    scene
}

/// Build the dedicated Section 5 Shader Feature Test scenes:
/// 1. 5x5 Roughness x Metallic calibration matrix
/// 2. Extensions showcase (Fresnel, Clearcoat, Anisotropy, Sheen, SSS, Glass, Emissive)
/// 3. Receding tiled checkerboard plane verifying trilinear mipmap filtering & UV seam stability
pub fn build_shader_feature_test_scenes(
    budgets: &ResourceBudgets,
) -> Vec<(String, Scene, Vec3, Vec3)> {
    let mut out = Vec::new();

    // 1. 5x5 Roughness x Metallic grid
    {
        let mut s = Scene::new("feature_pbr_grid");
        s.apply_lighting_preset(LightingPreset::StudioProduct);
        let sphere = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: 0.34,
                segments: 36,
                rings: 24,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        for row in 0..5 {
            for col in 0..5 {
                let mut m = MaterialDefinition::new(format!("rm_{row}_{col}"));
                m.base_color = LinearColor::from_hex("#D9A84E").unwrap();
                m.metallic = row as f32 / 4.0;
                m.roughness = 0.05 + (col as f32 / 4.0) * 0.90;
                let mid = s.materials.insert_definition(m);
                add_obj(
                    &mut s,
                    &format!("sph_{row}_{col}"),
                    sphere.clone(),
                    Transform::from_translation(Vec3::new(
                        (col as f32 - 2.0) * 0.84,
                        (row as f32 - 2.0) * 0.84,
                        0.0,
                    )),
                    mid,
                    budgets,
                );
            }
        }
        out.push((
            "roughness_metallic_5x5".into(),
            s,
            Vec3::new(0.0, 0.0, 5.4),
            Vec3::ZERO,
        ));
    }

    // 2. Shader extensions strip (Normal bump, Clearcoat, Anisotropy, Sheen, SSS, Transmission, Gradient)
    {
        let mut s = Scene::new("feature_extensions_strip");
        s.apply_lighting_preset(LightingPreset::DramaticCinematic);
        s.lights.push(Light {
            name: "back_sss_rim".into(),
            kind: LightKind::Point {
                position: Vec3::new(0.0, 0.8, -2.5),
                range: 10.0,
            },
            color: LinearColor::rgb(1.0, 0.88, 0.72),
            intensity: 8.0,
            casts_shadows: false,
            enabled: true,
        });
        let sphere = generate_primitive(
            &PrimitiveSpec::UvSphere {
                radius: 0.44,
                segments: 40,
                rings: 28,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        let slugs = [
            "scratched_metal",
            "automotive_paint",
            "brushed_aluminium",
            "velvet",
            "human_skin",
            "clear_glass",
            "emissive_material",
        ];
        for (i, slug) in slugs.iter().enumerate() {
            let m = build_lab_material(&mut s, slug, 256, budgets);
            let mid = s.materials.insert_definition(m);
            add_obj(
                &mut s,
                slug,
                sphere.clone(),
                Transform::from_translation(Vec3::new((i as f32 - 3.0) * 1.05, 0.0, 0.0)),
                mid,
                budgets,
            );
        }
        out.push((
            "shader_extensions_strip".into(),
            s,
            Vec3::new(0.0, 0.65, 6.2),
            Vec3::ZERO,
        ));
    }

    // 3. Mipmap & texture filtering receding plane test
    {
        let mut s = Scene::new("feature_mipmap_filtering");
        s.apply_lighting_preset(LightingPreset::NeutralInspection);
        let plane = generate_primitive(
            &PrimitiveSpec::Grid {
                width: 6.0,
                depth: 22.0,
                seg_x: 4,
                seg_z: 16,
            },
            &PrimitiveOptions::default(),
            budgets,
        )
        .unwrap();
        let mut m = MaterialDefinition::new("mipmap_checker_test");
        m.roughness = 0.65;
        m.uv_scale = Vec2::new(4.0, 14.0);
        if let Ok(chk) = generate_procedural_texture(
            &ProceduralTextureSpec {
                name: "mip_checker".into(),
                kind: ProceduralTextureKind::Checker,
                role: TextureRole::BaseColor,
                width: 512,
                height: 512,
                scale: 16.0,
                ramp: Some(ColorRamp::two_stop(
                    LinearColor::from_hex("#141820").unwrap(),
                    LinearColor::from_hex("#E8ECF2").unwrap(),
                )),
                ..Default::default()
            },
            budgets,
        ) {
            let h = height_to_normal_texture(&chk, 1.0, budgets).ok();
            m.textures.base_color = Some(s.add_texture(chk));
            if let Some(nm) = h {
                m.textures.normal = Some(s.add_texture(nm));
            }
            m.base_color = LinearColor::WHITE;
        }
        let mid = s.materials.insert_definition(m);
        add_obj(
            &mut s,
            "receding_checker_plane",
            plane,
            Transform::from_translation(Vec3::new(0.0, 0.0, -7.0)),
            mid,
            budgets,
        );
        out.push((
            "mipmap_filtering_horizon".into(),
            s,
            Vec3::new(0.0, 0.65, 3.2),
            Vec3::new(0.0, 0.0, -10.0),
        ));
    }

    out
}
