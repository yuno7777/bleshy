# Bleshy Engine Architecture Overview

> **Status:** Milestone I Baseline Architecture (Phases 1–4)

## 1. Architectural Philosophy

Bleshy is designed from first principles as an **agent-native, Rust-first 3D creative infrastructure engine**. Every subsystem adheres to four structural invariants:

1. **Headless-First & Programmatic:** Every modeling, material, texture, lighting, validation, baking, and rendering capability executes deterministically via typed Rust APIs and structured JSON commands—never gated behind a GUI event loop.
2. **Layered Geometry & Material Separation:** Parametric recipes, editable polygon/half-edge topology, implicit SDFs, spatial BVHs, and GPU-ready `RenderMesh` representations coexist cleanly. Material/color edits never force unnecessary geometry regeneration.
3. **Immutable Structural Sharing & Transactional Safety:** Heavy assets (`RenderMesh`, `EditableMesh`, `Texture`) live behind `Arc<T>` with explicit revision counters. Transactions, undo/redo, checkpoints, and rollbacks operate on lightweight scene state snapshots without deep-cloning untouched geometry or textures.
4. **Defense-in-Depth Resource Budgets:** Every potentially unbounded operation (subdivision, SDF extraction, procedural texture generation, shader graph evaluation, scene hierarchy depth, asset parsing) enforces explicit `ResourceBudgets` and `CancellationToken` checks before allocating memory.

---

## 2. Cargo Workspace Topology (Strictly Acyclic DAG)

```text
                       bleshy-cli (CLI binary)
                               │
                        bleshy-commands (Typed Agent Command Engine)
         ┌───────────┬─────────┼─────────┬──────────────┐
         ▼           ▼         ▼         ▼              ▼
    bleshy-render bleshy-io bleshy-scene bleshy-evaluation  bleshy-testkit
         │           │         │              │
         └─────┬─────┴────┬────┴───────┬──────┘
               ▼          ▼            ▼
         bleshy-texture  bleshy-geometry
               │          │
         ┌─────┴─────┐    │
         ▼           ▼    ▼
  bleshy-material  bleshy-mesh   bleshy-spatial
         │           │                │
         └───────────┴───────┬────────┘
                             ▼
                        bleshy-math
                             │
                             ▼
                        bleshy-core
```

### Crate Responsibilities
| Crate | Responsibility | GPU / IO Dependency |
|---|---|---|
| `bleshy-core` | Typed IDs, resource budgets, cancellation, structured errors, execution metrics, future subsystem boundary traits | None |
| `bleshy-math` | `glam` wrappers, `Transform`, `Aabb`, `BoundingSphere`, `Plane`, `Ray`, `Frustum`, `robust` exact predicates, sRGB/Linear/Lab color math | None |
| `bleshy-spatial` | Binned SAH BVH over triangle meshes, ray-mesh, closest-point, region, broad-phase self-intersection, surface sampling | None |
| `bleshy-mesh` | `RenderMesh`, `EditableMesh` + half-edge topology index, tangent generation, UV projection/unwrapping/atlas packing, QEM decimation, cache optimization, mesh statistics | None |
| `bleshy-geometry` | 21 parametric primitives, curves/surfaces (RMF sweep, loft, revolve, extrude), modeling ops, non-destructive modifier stack, BSP+SDF CSG booleans, SDF + Dual Contouring/Marching Cubes, Catmull-Clark/Loop/Taubin, validator & repair | None |
| `bleshy-material` | PBR & stylised material definitions/instances, detailed coloring (gradients/regions/palettes), layered materials, typed `MaterialGraph` (validate + CPU eval + WGSL codegen), 22+ starter material presets | None |
| `bleshy-texture` | Color-space-aware `Texture` store, mipmaps, deterministic procedural texture generators, BVH-accelerated texture baking (albedo, normal, AO, mask, height), vertex displacement | `image` |
| `bleshy-scene` | Hierarchy scene graph, dirty world-transform propagation, cameras & inspection views, lights & presets, instancing, `SceneHistory` transactions/undo/checkpoints | None |
| `bleshy-io` | Safe untrusted-input import/export for Native Bleshy JSON, glTF 2.0, GLB, OBJ, STL with path-traversal and size bounds | `gltf`, `image` |
| `bleshy-render` | Native `wgpu` + WGSL headless renderer: Forward PBR, IBL, shadow mapping, SSAO, transparency, HDR tonemapping/bloom/MSAA/FXAA, stylised toon/outlines, 9 diagnostic passes, contact sheets | `wgpu`, `naga` |
| `bleshy-evaluation` | Deterministic visual evaluation: silhouettes, IoU, PSNR/RMSE/SSIM, heatmaps, seeded K-Means++ palette extraction, CIE Delta-E 2000 region color diagnostics, agent telemetry | `image` |
| `bleshy-commands` | Structured agent command dispatcher (MCP-ready schema), parameter validation, compact JSON summaries | Transitive |
| `bleshy-testkit` | Shared benchmark asset builders, golden geometry/image regression assertions | Dev/Test |
| `bleshy-cli` | End-user and agent CLI (`exec`, `batch`, `info`, `inspect`, `validate`, `convert`, `render`, `demo`) | Binary |

---

## 3. Future Subsystem Boundaries (Milestone II+)

Defined cleanly in `bleshy-core::boundaries` without speculative bloat:
- **`NeuralGeneratorProvider`:** Out-of-process image/text-to-3D worker boundary producing validated GLB artifacts.
- **`VisualCriticProvider`:** External VLM / vision-encoder evaluation plug-in consuming Bleshy's diagnostic render passes and returning structured critique deltas.
- **`SemanticModellerHook`:** High-level domain recipe extension point (e.g., architectural, garment, character part builders) emitting standard `Command` sequences.
- **`RiggingExtension` & `AnimationExtension`:** Skeleton/skin-weight attachment metadata hooks on `SceneObject` without coupling animation solvers into Milestone I.
- **`WorkflowNode`:** Composable DAG node contract for future custom creative pipelines and MCP tool exposure.
