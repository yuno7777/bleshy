# Skill: Physically Based Shading (PBR)

## Purpose
Author realistic conductors, dielectrics, fabrics, glass, wood, skin, and hair using Bleshy's energy-conserving Cook-Torrance GGX metallic-roughness PBR pipeline.

## Key Parameter Guidelines
- **Conductors (Metals):** `metallic = 0.94..1.0`, `roughness = 0.08..0.35`, `base_color` represents tinted $F_0$ reflectance (e.g., Gold `#F2B83D`, Copper `#E0704F`, Brushed Steel `#ADB2BA`). Use `anisotropy = 0.6..0.85` for brushed surfaces.
- **Dielectrics (Plastics, Stone, Wood, Ceramic, Fabric):** `metallic = 0.0`. Keep albedo luminance realistic (avoid pure `#FFFFFF` or pure `#000000`). Use `clearcoat` for lacquer/ceramic glaze and `sheen` for cotton/denim/silk.
- **Glass:** `alpha_mode = blend`, `opacity = 0.25..0.35`, `roughness <= 0.06`, `transmission = 0.9`, `double_sided = true`.

## Relevant Commands
- `create_material_from_preset` (all 19 PBR presets), `adjust_pbr`, `set_base_color`, `bake_material`.

## Known Limitations
- Glass uses Fresnel reflection + alpha-blended transmission approximation (no path-traced caustics).
- Skin subsurface scattering uses wrap-diffuse + backlit translucency approximation.
