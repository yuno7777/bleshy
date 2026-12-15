use bleshy_core::{CancellationToken, ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_material::{MaterialPresetKind, build_preset_material};
use bleshy_texture::*;

#[test]
fn procedural_textures_mipmaps_and_baking_pipeline() {
    let budgets = ResourceBudgets::default();
    let cancel = CancellationToken::new();

    // Determinism across all 16 procedural kinds (quick 64x64 check)
    let kinds = [
        ProceduralTextureKind::WhiteNoise,
        ProceduralTextureKind::ValueNoise,
        ProceduralTextureKind::GradientNoise,
        ProceduralTextureKind::FractalNoise,
        ProceduralTextureKind::Voronoi,
        ProceduralTextureKind::Turbulence,
        ProceduralTextureKind::Checker,
        ProceduralTextureKind::Stripes,
        ProceduralTextureKind::Brick,
        ProceduralTextureKind::Tile,
        ProceduralTextureKind::Gradient,
        ProceduralTextureKind::Marble,
        ProceduralTextureKind::WoodGrain,
        ProceduralTextureKind::FabricWeave,
        ProceduralTextureKind::SurfaceScratches,
        ProceduralTextureKind::Speckled,
    ];
    for k in kinds {
        let spec = ProceduralTextureSpec {
            kind: k,
            width: 32,
            height: 32,
            ..Default::default()
        };
        let t1 = generate_procedural_texture(&spec, &budgets).unwrap();
        let t2 = generate_procedural_texture(&spec, &budgets).unwrap();
        assert_eq!(t1.data, t2.data, "non-deterministic procedural kind {k:?}");
    }

    let mut wood = generate_procedural_texture(
        &ProceduralTextureSpec {
            kind: ProceduralTextureKind::WoodGrain,
            role: TextureRole::Height,
            width: 64,
            height: 64,
            ..Default::default()
        },
        &budgets,
    )
    .unwrap();
    wood.generate_mipmaps();
    assert_eq!(wood.mipmaps.len(), 6);
    let nrm = height_to_normal_texture(&wood, 2.0, &budgets).unwrap();
    assert_eq!(nrm.role, TextureRole::Normal);

    // High-to-low normal bake + AO bake + material bake
    let low = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.5,
            segments: 12,
            rings: 8,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap()
    .to_render_mesh();
    let high = generate_primitive(
        &PrimitiveSpec::UvSphere {
            radius: 0.52,
            segments: 24,
            rings: 16,
        },
        &PrimitiveOptions::default(),
        &budgets,
    )
    .unwrap()
    .to_render_mesh();

    let opts = BakeOptions {
        width: 64,
        height: 64,
        ao_samples: 8,
        ..Default::default()
    };
    let (baked_n, n_rep) = bake_high_to_low_normal(&low, &high, &opts, &budgets, &cancel).unwrap();
    assert!(n_rep.coverage_ratio > 0.5);
    assert_eq!(baked_n.width, 64);

    let (_ao, ao_rep) = bake_ambient_occlusion(&low, &opts, &budgets, &cancel).unwrap();
    assert!(ao_rep.coverage_ratio > 0.5);

    let mat = build_preset_material(MaterialPresetKind::Copper);
    let set = bake_material_maps(&low, &mat, &opts, &budgets, &cancel).unwrap();
    assert_eq!(set.base_color.width, 64);
}
