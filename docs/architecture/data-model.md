# Core Data Model & Engine Conventions

> **Status:** Normative Specification — Milestone I  
> **Schema Version:** `FORMAT_VERSION = 1`

---

## 1. Stable Typed Identifiers

Every engine entity uses a strongly typed wrapper around a 128-bit UUID (`uuid::Uuid`) serialized as a prefixed string (e.g., `"obj_..."`, `"mesh_..."`, `"mat_..."`) so AI agents and humans can never accidentally pass a `MaterialId` where an `ObjectId` is expected:

- `AssetId` (`ast_<uuid>`)
- `SceneId` (`scn_<uuid>`)
- `ObjectId` (`obj_<uuid>`)
- `MeshId` (`msh_<uuid>`)
- `MaterialId` (`mat_<uuid>`)
- `TextureId` (`tex_<uuid>`)
- `OperationId` (`op_<uuid>`)
- `CheckpointId` (`chk_<uuid>`)
- `RevisionId` (`u64` monotonic per-resource/scene counter)

Identifiers remain stable across incremental geometry modifications, modifier edits, material changes, and serialization round-trips.

---

## 2. Ownership, Lifetimes & Sharing

- **Asset Stores:** Scenes own typed registries (`HashMap<MeshId, MeshEntry>`, `HashMap<MaterialId, MaterialEntry>`, `HashMap<TextureId, Arc<Texture>>`).
- **Copy-on-Write (`Arc<T>`):** `RenderMesh`, `EditableMesh`, and `Texture` are wrapped in `Arc`. Multiple `SceneObject` instances reference the same `MeshId` or `MaterialId` without duplicating vertex/pixel buffers. Editing a shared resource increments its `RevisionId`, allowing the GPU renderer to lazily re-upload only dirty buffers.
- **Dirty Propagation:** `SceneObject` maintains a `world_transform_dirty: bool` flag; modifying any parent's local `Transform` marks the subtree dirty and recalculates cached world matrices on demand.

---

## 3. Spatial & Mathematical Conventions

| Convention | Bleshy Standard | Rationale |
|---|---|---|
| **Coordinate System** | **Right-handed, Y-up** (`+X` right, `+Y` up, `+Z` forward/towards camera in default inspection pose) | Direct 1:1 parity with glTF 2.0 and `wgpu`/OpenGL-style right-handed world space. |
| **Linear Units** | **1.0 unit = 1.0 meter** | Standard PBR lighting attenuation and glTF 2.0 interoperability. |
| **Angles** | Radians internally; degrees clearly named (`fov_y_deg`, `angle_deg`) at command/CLI boundaries | Eliminates silent degree/radian confusion for agents. |
| **Matrix Layout** | Column-major (`glam::Mat4`), column vectors ($v' = M v$) | Native WGSL `mat4x4<f32>` layout without CPU transpose overhead. |
| **Transform Composition** | `M = T * R * S` (Scale first, then Quaternion Rotation, then Translation) | Standard affine TRS decomposition; validated finite and non-singular when inverting. |
| **Vertex Winding** | **Counter-clockwise (CCW)** front faces when viewed from outside | glTF 2.0 & `wgpu::FrontFace::Ccw` standard. |
| **Surface Normals** | Outward-pointing unit vectors (`|n| = 1`); normal-map convention is **OpenGL/glTF (+Y up green channel)** | Direct compatibility with glTF 2.0 normal maps; tangent `w ∈ {-1, +1}` defines bitangent $B = w \cdot (N \times T)$. |
| **Clip-Space Depth** | **`[0.0, 1.0]`** (`near -> 0.0`, `far -> 1.0`) via right-handed perspective `Mat4::perspective_rh` | Exact `wgpu` / Vulkan / DirectX 12 / Metal NDC depth range. |
| **UV Coordinates** | Origin `(0.0, 0.0)` at **top-left** of image (`+U` right, `+V` down), matching `wgpu` & glTF 2.0 | Eliminates vertical texture flips between baking, GPU sampling, and glTF export. |

---

## 4. Colour Space Conventions

| Data Type | Storage Space | GPU Format | Shader Space |
|---|---|---|---|
| Base Color / Albedo / Emissive Textures | **sRGB** (IEC 61966-2-1) | `Rgba8UnormSrgb` | Linear (hardware decoded) |
| Material Factor Colors (`base_color`, `emissive`) | **Linear RGB** (`[f32; 4]`) | Uniform `vec4<f32>` | Linear |
| Normal, Roughness, Metallic, AO, Height, Mask Textures | **Linear Data** | `Rgba8Unorm` / `R8Unorm` | Linear (no gamma decode!) |
| HDR Lighting / Render Target | **Linear HDR** | `Rgba16Float` | Linear |
| Final PNG Display Output | **sRGB** (after exposure + tonemapping) | `Rgba8UnormSrgb` / encoded sRGB | Display sRGB |
| Diagnostic Passes (Normals, Depth, IDs, Mask) | **Linear / Exact** (zero tonemapping or gamma) | `Rgba8Unorm` / `Rgba16Float` | Uncontaminated data |

---

## 5. Precision Policy

- **Render buffers & GPU uniforms:** `f32` (`Vec3`, `Mat4`).
- **Sensitive geometry kernels** (BSP plane splits, QEM 4×4 matrix inversion, exact predicates via `robust`, volume/area accumulation, curve arc-length integration): `f64` (`DVec3`, `DMat4`), converted to validated finite `f32` on render-mesh emission.
- **Degeneracy Guard:** Any `NaN` or `±Inf` coordinate, transform component, or color factor is rejected with `ErrorCode::InvalidParameter`.
