//! Color-space-aware texture storage, mipmaps, 16 deterministic procedural texture generators,
//! BVH-accelerated texture baking (albedo, normal, AO, height, mask), and vertex displacement.

#![forbid(unsafe_code)]

pub mod baking;
pub mod procedural;
pub mod texture;

pub use baking::{
    BakeOptions, BakeReport, BakedMaterialSet, DisplaceOptions, bake_ambient_occlusion,
    bake_height_map, bake_high_to_low_normal, bake_material_maps, bake_material_mask,
    displace_mesh_with_texture,
};
pub use procedural::{ProceduralTextureKind, ProceduralTextureSpec, generate_procedural_texture};
pub use texture::{Texture, TextureFilter, TextureFormat, TextureWrap, height_to_normal_texture};
