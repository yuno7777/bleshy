# ADR-003: Coordinate, Precision & Colour-Space Conventions

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
Inconsistent handedness, winding order, UV origin, or double-gamma conversion cause silent visual bugs across modeling, baking, glTF I/O, and GPU rendering.

## Decision
Standardize engine-wide on:
- **Right-handed Y-up** coordinates, **1 unit = 1 meter**, **CCW front-face winding**, **OpenGL/glTF +Y normal maps**, **top-left `(0,0)` UV origin**, **`wgpu` `[0, 1]` clip-space depth**.
- **Linear `f32` lighting** in HDR `Rgba16Float` targets; **sRGB** strictly for color textures (`Rgba8UnormSrgb`) and final display PNG encoding; **Linear Data** (`Rgba8Unorm` / `R8Unorm`) for normal, roughness, metallic, AO, height, and mask textures; **Uncontaminated linear outputs** for all diagnostic AI evaluation passes.
- **`f64` internal precision** for predicates (`robust`), BSP plane splits, QEM quadrics, and geometric integrals; validated finite `f32` at render boundaries.

## Consequences
- Zero coordinate-system flips when round-tripping glTF 2.0 / GLB or sampling baked normal maps in WGSL.
- Double-gamma errors are structurally prevented by typing every `Texture` with an explicit `TextureRole` and `ColorSpace`.
