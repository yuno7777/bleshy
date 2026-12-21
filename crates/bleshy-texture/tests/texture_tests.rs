use bleshy_core::{CancellationToken, ResourceBudgets, TextureRole};
use bleshy_geometry::primitives::{PrimitiveOptions, PrimitiveSpec, generate_primitive};
use bleshy_material::{MaterialPresetKind, build_preset_material};
use bleshy_texture::*;

#[test]
fn wood_grain_has_directional_fibres_and_wraps_cleanly() {
    let wood = generate_procedural_texture(
        &ProceduralTextureSpec {
            kind: ProceduralTextureKind::WoodGrain,
            role: TextureRole::Height,
            width: 256,
            height: 256,
            scale: 5.,
            seed: 42,
            ..Default::default()
        },
        &ResourceBudgets::default(),
    )
    .unwrap();
    let sample = |x: usize, y: usize| wood.data[((y % 256) * 256 + x % 256) * 4];
    let (mut across, mut along, mut seam, mut ridges) = (0u32, 0u32, 0u32, 0u32);
    for y in 0..256 {
        for x in 0..256 {
            let a = sample(x, y);
            let b = sample(x + 1, y);
            across += u32::from(a.abs_diff(b));
            along += u32::from(a.abs_diff(sample(x, y + 1)));
            ridges += u32::from(a > b && sample(x + 2, y) > b);
        }
        seam += u32::from(sample(255, y).abs_diff(sample(0, y)));
    }
    assert!(
        ridges > 14 * 256,
        "only {} distinct grain lines per row",
        ridges / 256
    );
    assert!(across > 2 * along, "grain should run along the board");
    assert!(seam * 256 < 2 * across, "visible wrap seam");
}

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

#[test]
#[ignore = "opt-in release benchmark for 4K procedural texture synthesis and mipmaps"]
fn bench_procedural_texture_4k_and_mipmaps() {
    let budgets = ResourceBudgets::default();
    let spec = ProceduralTextureSpec {
        name: "bench_4k".into(),
        kind: ProceduralTextureKind::FractalNoise,
        role: TextureRole::BaseColor,
        width: 4096,
        height: 4096,
        seed: 42,
        scale: 8.0,
        octaves: 5,
        domain_warp: 0.0,
        ramp: None,
    };
    let t0 = std::time::Instant::now();
    let mut tex = generate_procedural_texture(&spec, &budgets).unwrap();
    let gen_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = std::time::Instant::now();
    tex.generate_mipmaps();
    let mip_ms = t1.elapsed().as_secs_f64() * 1000.0;
    println!(
        "TEX_4K: gen_ms={gen_ms:.2} mipmaps_ms={mip_ms:.2} levels={}",
        tex.mipmaps.len()
    );
}
