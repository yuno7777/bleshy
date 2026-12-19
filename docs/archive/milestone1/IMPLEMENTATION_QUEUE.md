# Bleshy Milestone I Implementation Queue

Ordered execution batches for Milestone I (Phases 1–4):

- [x] **Batch 1.1:** Ecosystem audit, computational geometry research, neural model research, dependency matrix, architecture specifications, ADRs.
- [x] **Batch 1.2:** Root repository files (Apache-2.0 `LICENSE`, `README.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, toolchain/lint/audit configs, GitHub Actions CI), Cargo workspace scaffold, `bleshy-core` & `bleshy-math` crates + baseline Criterion benchmark harness.
- [x] **Batch 2.1:** `bleshy-spatial` (binned SAH BVH, ray-mesh, closest-point, self-intersection, surface sampling) and `bleshy-mesh` (`RenderMesh`, `EditableMesh` + half-edge topology, MikkTSpace-compatible tangents, UV projection/charting/MaxRects atlas packing, QEM decimation, cache optimization, `MeshStats`).
- [x] **Batch 2.2:** `bleshy-geometry` — 21 parametric primitives, curves & surfaces (RMF sweep, loft, revolve, extrude), core modeling ops, non-destructive modifier stack (13 modifiers), Catmull-Clark/Loop/Taubin/bilateral smoothing, SDF + Dual Contouring & Marching Tetrahedra, BSP+SDF CSG booleans, validation & repair.
- [x] **Batch 2.3:** `bleshy-material` (core definitions, instances, coloring, layers, typed `MaterialGraph` with CPU eval + WGSL codegen, 22 presets) and `bleshy-texture` (color-space textures, mipmaps, 16 deterministic procedural generators, BVH texture baking, displacement).
- [x] **Batch 2.4:** `bleshy-scene` (scene graph, cameras, inspection views, lighting presets, `SceneHistory` transactions/undo/checkpoints), `bleshy-io` (Native JSON, glTF 2.0/GLB, OBJ, STL with security checks), `bleshy-evaluation` (silhouettes, IoU, PSNR/SSIM, heatmaps, K-Means++ palette + Delta-E 2000 reference analysis).
- [x] **Batch 3.1:** `bleshy-render` — `wgpu` 31 + WGSL headless GPU renderer (PBR metallic-roughness + clearcoat/sheen/anisotropy/subsurface, procedural & HDR IBL, PCF shadow maps, SSAO, transparency, HDR tonemapping + bloom + MSAA/FXAA, stylised toon + outlines, 9 diagnostic render passes, contact sheet generator, `naga` shader validation tests).
- [x] **Batch 4.1:** `bleshy-commands`, `bleshy-testkit`, `bleshy-cli`, 11 foundational agent skills in `skills/`, security/property/regression test suites, Criterion benchmarks.
- [x] **Batch 4.2:** Execute Phase 2/3/4 demonstration galleries & full 19-step Milestone I integration pipeline on local RTX 4060 GPU; visually verify rendered PNGs & diagnostic passes; record reproducible metrics in `docs/benchmarks/RESULTS.md` and `docs/PROGRESS.md`.
