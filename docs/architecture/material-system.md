# Material, Colouring, Texture & Shader Graph Architecture

> **Status:** Normative Specification — Phase 4

## 1. Material Decoupling & Reuse

Materials live in an independent `MaterialLibrary` indexed by `MaterialId`, completely decoupled from geometry:
- **`MaterialDefinition`:** Base template (shading model, PBR/stylised factors, texture bindings, optional `MaterialLayerStack`, optional `MaterialGraph`).
- **`MaterialInstance`:** Inherits a parent `MaterialId` and stores sparse `MaterialOverrides` (e.g., overriding only `base_color` or `roughness` for a jacket variant without duplicating textures or graphs).
- **Per-Submesh & Per-Region Assignment:** Meshes support multiple material slots and semantic face region tags (`"jacket"`, `"skin"`, `"hair"`, `"trim"`), enabling commands such as *"change only the jacket colour"* without modifying geometry.

---

## 2. Detailed Colouring & Layered Materials

### Colour Sources
1. Solid linear color / hex / sRGB input.
2. Per-vertex color attributes.
3. Parametric gradients (linear, radial, multi-stop) evaluated in UV or object space (e.g., hair root-to-tip).
4. Curvature- and height-driven procedural coloring (e.g., darkening crevices/seams, highlighting worn edges).
5. Noise- and pattern-modulated coloring (world/object/UV/triplanar projection).
6. Texture-mapped coloring.

### Layered Composition (`MaterialLayerStack`)
Ordered stack of `MaterialLayer` entries above a base material:
- **Channels:** Optional overrides for `base_color`, `roughness`, `metallic`, `normal_bump`, `emissive`.
- **Blend Modes:** `Normal`, `Multiply`, `Screen`, `Overlay`, `Add`, `SoftLight`.
- **Masks:** `Constant`, `HeightRange`, `CurvatureEdges`, `CreviceAo`, `ProceduralNoise`, `Pattern`, `Texture`, `RegionTag`.
- **Execution:** Evaluates deterministically on CPU into baked PBR textures (cached by content hash + resolution) OR binds directly as uniform/baked maps to `bleshy-render`.

---

## 3. Typed Procedural Material Graph (`MaterialGraph`)

A directed acyclic graph (DAG) with strict port types (`Scalar`, `Vec2`, `Vec3`, `Color`, `Normal`):
- **Validation:** Rejects type mismatches, missing inputs, cycles (Kahn's topological sort), and graphs exceeding `ResourceBudgets::max_graph_nodes` (default 256) or `max_graph_depth` (default 32).
- **Optimization:** Performs constant folding on pure constant subgraphs before evaluation or codegen.
- **Dual Backends:**
  1. **Deterministic CPU Evaluator:** Used for baking procedural materials into tileable/UV-mapped PBR texture sets (`albedo`, `metallic`, `roughness`, `normal`, `emissive`, `ao`) with zero GPU driver variance.
  2. **Safe WGSL Code Generator:** Emits bounded, loop-free WGSL material evaluation snippets validated via `naga`—never permitting arbitrary user-supplied raw shader injection to escape resource bounds.

---

## 4. UV, Normal & Texture Baking Pipeline

1. **UV Mapping:** Analytical primitive UVs, planar/cylindrical/spherical/box projections, and automatic normal-cluster chart unwrapping + MaxRects atlas packing with configurable pixel padding (default 4 px) and overlap verification.
2. **Tangent Space:** MikkTSpace-compatible orthogonalized tangent frames (`[f32; 4]` with handedness `w`) respecting UV seams and mirrored UVs.
3. **BVH-Accelerated Baking (`bleshy-texture::baking`):**
   - Rasterizes each low-poly UV triangle in parallel (`rayon`), interpolating world position, geometric normal, and tangent frame.
   - **High-to-Low Normal Baking:** Casts bidirectional cage rays against the high-poly `MeshBvh` within `max_ray_distance`, transforms high-poly shading normal into low-poly tangent space, tracks missed rays explicitly in `BakeReport`, and applies iterative edge dilation padding to prevent mipmap seams.
   - **Ambient Occlusion Baking:** Cosine-weighted stratified hemisphere ray-casting against self `MeshBvh` using seeded ChaCha8 sampling.
   - **Albedo / Material / Mask / Height Baking:** Evaluates layered materials, graphs, or high-poly displacement offsets into deterministic RGBA8/R8 maps.

---

## 5. Starter Material Library (22 Presets)

Every shipped preset in `bleshy-material::presets` defines physically informed PBR parameters, procedural micro-detail recipes (grain, weave, scratches, pores, anisotropy, sheen, clearcoat, or cel ramps), and reproducible preview builders:
- **Metals:** `BrushedSteel`, `PolishedSteel`, `Aluminium`, `Gold`, `Copper`, `PaintedMetal`
- **Polymers & Elastomers:** `Plastic`, `Rubber`
- **Dielectrics & Architectural:** `Glass`, `Ceramic`, `Wood`, `Stone`, `Concrete`
- **Soft & Organic:** `Leather`, `Cotton`, `Denim`, `Silk`, `Skin`, `Hair`
- **Stylised / Anime:** `AnimeSkin`, `AnimeHair`, `StylisedClothing`
