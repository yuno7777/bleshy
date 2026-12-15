# GPU Rendering Engine Architecture (`bleshy-render`)

> **Status:** Normative Specification — Phase 3

## 1. Selected Rendering Architecture: Multi-Pass Forward+ / Forward PBR + Diagnostic Pipeline

Bleshy uses a **modern HDR Forward PBR + Stylised renderer on `wgpu` (Vulkan / DX12 / Metal) and WGSL**, supplemented by dedicated shadow, SSAO, outline, bloom/post-process, and clean uncontaminated diagnostic passes.

### Why Forward Rendering Over Deferred for Milestone I?
See [ADR-004](../decisions/ADR-004-forward-pbr-and-diagnostic-passes.md) for full rationale:
- Native hardware **MSAA** without deferred G-buffer resolve complexity.
- Seamless **mixed shading models** in the same scene (metallic-roughness PBR, anisotropic/clearcoat/sheen, transparent Fresnel glass, and stylised toon/cel shading with inverted-hull outlines).
- Clean **alpha-blended transparency** sorted back-to-front with identical lighting equations to opaque surfaces.
- Low VRAM footprint well within the 8 GB RTX 4060 budget even at 4K headless output.
- Extension path to **Clustered Forward+** (compute light-grid culling) when scenes scale to hundreds of dynamic lights in Milestone II+.

---

## 2. Frame Graph (Headless & Interactive-Ready)

```text
[1] Shadow Pass (Depth32Float, 1024/2048/4096)
        │  Directional / Spot shadow map with depth bias + normal offset
        ▼
[2] Depth + View-Normal Prepass (Optional for SSAO)
        │  Outputs linear depth & view-space normals
        ▼
[3] SSAO + Bilateral Blur Pass (R8Unorm / Rgba8Unorm)
        │  16-tap hemisphere kernel + depth-aware blur
        ▼
[4] Main HDR Lighting Pass (Rgba16Float + MSAA 1x/4x + Depth32Float)
        ├── Opaque PBR Meshes (Cook-Torrance GGX + IBL + PCF Shadows + SSAO)
        ├── Opaque Stylised Toon Meshes (Quantized Ramp + Rim + Stylised Specular)
        ├── Inverted-Hull Outline Pass (Back-face extruded silhouette for toon meshes)
        ├── Sky / Environment Background or Transparent Alpha Clear
        └── Transparent Meshes (Back-to-front sorted alpha blend / glass Fresnel)
        ▼
[5] Post-Processing Pass (Configurable / Disableable)
        ├── Bright-Pass Bloom Extract + Separable Gaussian Blur (optional)
        ├── Exposure + White Balance + Tone Mapping (ACES Filmic / AgX / Reinhard / None)
        ├── Optional FXAA pass (when MSAA=1x)
        └── Linear -> sRGB Display Output (Rgba8UnormSrgb) -> PNG / HDR Readback
```

### Diagnostic Evaluation Passes (Bypass Post-Processing!)
Rendered via dedicated WGSL pipelines directly to linear `Rgba8Unorm` (or `Rgba16Float` for raw depth):
1. `FinalColor`: Full lit + post-processed render.
2. `UnlitBaseColor`: Pure albedo + vertex color without lighting/shadows/tonemapping.
3. `Depth`: Linearized normalized depth $d = \text{clamp}\left(\frac{z_{\text{view}} - z_{\text{near}}}{z_{\text{far}} - z_{\text{near}}}, 0, 1\right)$ encoded across grayscale RGB (white = near or near = 0, explicitly documented: `0.0 = near, 1.0 = far`, background = `1.0`).
4. `WorldNormals`: Unit world normal $n \in [-1,1]^3$ mapped to $0.5 n + 0.5 \in [0,1]^3$.
5. `ObjectId`: Deterministic 24-bit flat RGB encoding of scene object slot index (`index + 1`, background `0x000000`).
6. `MaterialId`: Deterministic 24-bit flat RGB encoding of material slot index.
7. `SilhouetteMask`: Exact binary mask (`255,255,255,255` foreground, `0,0,0,0` background).
8. `Wireframe`: Clean edge-overlay / barycentric topology inspection view on shaded gray base.
9. `AmbientOcclusion`: Isolated SSAO / baked AO visibility factor.

---

## 3. Physically Based Shading Model (WGSL)

- **Microfacet Specular BRDF:** $f_s = \frac{D(\mathbf{h}) \, G(\mathbf{l}, \mathbf{v}) \, F(\mathbf{v}, \mathbf{h})}{4 (\mathbf{n}\cdot\mathbf{l})(\mathbf{n}\cdot\mathbf{v})}$
  - **NDF $D$:** GGX / Trowbridge-Reitz with roughness remapping $\alpha = \max(\text{roughness}^2, 0.002)$ to prevent specular division-by-zero.
  - **Geometry $G$:** Height-correlated Smith-GGX visibility term.
  - **Fresnel $F$:** Schlick approximation with $F_0 = \text{mix}(0.04 \cdot \mathbf{1}, \text{albedo}, \text{metallic})$.
- **Diffuse BRDF:** Energy-conserving Lambertian $f_d = (1 - F)(1 - \text{metallic}) \frac{\text{albedo}}{\pi}$.
- **Extended Artistic Surface Terms (Validated Incrementally):**
  - **Clearcoat:** Secondary dielectric GGX lobe ($F_0 = 0.04$, configurable intensity & roughness).
  - **Sheen:** Charlie / inverted-Gaussian grazing velvet sheen for fabrics (cotton, denim, silk).
  - **Anisotropy:** Tangential roughness stretch along surface tangent/bitangent for brushed metal & hair.
  - **Subsurface Approximation:** Wrap-diffuse + back-lit view-dependent translucency tint for skin.
- **Image-Based Lighting (IBL):**
  - Procedural studio/sky HDR dome OR loaded equirectangular HDR environment map with rotation angle.
  - Multi-tap / roughness-modulated environment reflection lookup + cosine-weighted hemispherical diffuse irradiance + Schlick roughness Fresnel so smooth metals reflect crisp studio highlights and rough surfaces receive soft ambient fill.

---

## 4. Resource Budgets & Quality Presets

| Preset | Resolution Default | Shadow Map | MSAA | SSAO | Bloom |
|---|---|---|---|---|---|
| `Preview` (Fast Agent Loop) | `512×512` | `1024²` | `1x` | Off | Off |
| `Standard` (Default) | `1024×1024` | `2048²` | `4x` | On | Subtle |
| `High` (Showcase / Final) | `1920×1080` | `4096²` | `4x` | On | On |
| `Diagnostic` (AI Eval) | `512×512` | Off | `1x` | Pass-only | Off |
