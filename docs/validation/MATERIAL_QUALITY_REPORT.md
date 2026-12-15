# Bleshy Milestone I.5 — Material & Shading Quality Report

## 1. 41-Material Shading Laboratory Summary (Section 5)

All **41 distinct materials** across 5 categories were generated procedurally and rendered under identical neutral calibration lighting on Standard Spheres, Curved Cloth/Saddle surfaces, and Flat Tiles (for the 29 relevant architectural/fabric/metal surfaces), plus a 12-material Dramatic Lighting comparison and 3 dedicated shader calibration scenes (`out/validation/materials/`):

| Category | Count | Physically Based | Artistic / Approx | Materials Tested |
|---|---:|---:|---:|---|
| Metals | 10 | 10 | 0 | Polished Gold, Brushed Aluminium, Chrome, Stainless Steel, Copper, Oxidised Copper, Rusted Iron, Painted Steel, Anodised Titanium, Scratched Metal |
| Organic | 8 | 3 | 5 | Human Skin, Stylised Anime Skin, Silver Hair, Dark Hair, Leather, Bark, Leaves, Reptile Scales |
| Fabrics | 7 | 4 | 3 | Cotton, Denim, Silk, Velvet, Wool, Woven Fabric, Embroidered Fabric |
| Architectural | 8 | 8 | 0 | Marble, Granite, Concrete, Brick, Weathered Wood, Polished Wood, Ceramic, Moss-Covered Stone |
| Synthetic & Specialised | 8 | 6 | 2 | Clear Glass, Frosted Glass, Rubber, Glossy Plastic, Matte Plastic, Carbon Fibre, Automotive Paint, Emissive Material |
| **Total** | **41** | **31** | **10** | All rendered in `material_lab_spheres_neutral.png`, `material_lab_curved_neutral.png`, `material_lab_flat_tiles.png`, `material_lab_dramatic.png` |

## 2. Shader Calibration & Feature Verification

- **5×5 Roughness × Metallic Grid (`roughness_metallic_5x5.png`):** Monotonic roughness broadening from `0.05` → `0.95` and smooth dielectric-to-conductor Fresnel transition from `0.0` → `1.0`.
- **Shader Extensions Strip (`shader_extensions_strip.png`):** Confirmed active GPU differentiation across Normal Bump, Clearcoat, Anisotropy, Sheen, Wrap-SSS, Fresnel Glass, and HDR Bloom Emissive.
- **Mipmap & Texture Filtering Horizon (`mipmap_filtering_horizon.png`):** Linear-correct mipmap chain uploaded to `wgpu` eliminates far-horizon checker moiré aliasing compared to pre-I.5 single-mip uploads.

## 3. Honest Classification of Unsupported / Approximate Effects

| Feature | Current Implementation Status | Honest Limitation |
|---|---|---|
| **Material Graph GPU Execution** | **CPU-bake + `naga`-validated WGSL codegen only** | `MaterialGraph::compile_wgsl()` emits valid WGSL for patterns, blends, ramps, and height-to-normal, but `bleshy-render` does **not** yet dynamically compile per-graph GPU fragment pipelines; runtime rendering uses baked textures or standard PBR uniforms. |
| **Clear & Frosted Glass** | **Artistic approximation** | Uses alpha-blended Fresnel + clearcoat (`AlphaMode::Blend`); no screen-space background refraction, dispersion, thickness absorption, or frosted blur. |
| **Subsurface Scattering (Skin / Leaves)** | **Artistic approximation** | Wrap-diffuse backlit tinting only; no screen-space separable SSS or thickness maps. |
| **Hair Shading** | **Artistic approximation** | GGX anisotropic highlight + strand stripe normal map; not a dual-lobe Marschner hair BCSDF. |
| **Baked Material Fix (AUD-06)** | **Fixed in Milestone I.5** | `Command::BakeMaterial` and `ApplyProceduralTexture` previously multiplied baked maps by scalar `base_color`/`metallic`/`roughness`, double-darkening assets. Scalar multipliers are now neutralized to `1.0`/WHITE when maps are attached. |
