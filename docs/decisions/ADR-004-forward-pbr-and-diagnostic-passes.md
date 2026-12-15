# ADR-004: Multi-Pass Forward PBR + Stylised + Diagnostic Renderer

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
Bleshy requires high-fidelity metallic-roughness PBR, anisotropic/clearcoat/sheen/skin/hair material presets, transparent glass, stylised toon shading with outlines, hardware MSAA, headless operation on consumer GPUs (8 GB VRAM), and clean diagnostic passes for AI evaluation.

## Decision
Implement a **Forward PBR & Stylised multi-pass renderer** on `wgpu` 31 + WGSL:
- Directional/spot shadow map pass with PCF soft filtering.
- Depth/normal prepass + bilateral SSAO pass.
- Main HDR `Rgba16Float` pass supporting 1x/4x MSAA, opaque PBR + stylised toon + inverted-hull outlines + back-to-front sorted transparency in a unified frame graph.
- Configurable post-processing pass (bloom, exposure, white balance, ACES/AgX/Reinhard tonemapping, FXAA) that is **completely bypassed** for diagnostic evaluation passes (`UnlitBaseColor`, `Depth`, `WorldNormals`, `ObjectId`, `MaterialId`, `SilhouetteMask`, `Wireframe`, `AmbientOcclusion`).

## Consequences
- Clean MSAA, transparency, and mixed PBR/stylised materials without G-buffer bloat or deferred compromises.
- Designed with bind-group modularity so Clustered Forward+ light culling can be dropped in cleanly when future scenes require hundreds of point/spot lights.
