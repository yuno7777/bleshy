# Bleshy Milestone I.5 — Prioritized Fixes & Remaining Technical Debt

## Resolved During Milestone I.5

| ID | Severity | Issue | Resolution |
|---|---|---|---|
| `FIX-01` | **P0** | Mid-frame `mesh_cache.clear()` panic at ≥512 unique meshes | Moved pruning to pre-frame active-scene retention + 600-mesh regression test |
| `FIX-02` | **P0** | Native `.bscene.json` & glTF/GLB importers lacked strict hierarchy/URI/bounds validation | Hardened `native.rs`, `gltf_io.rs`, `obj.rs` (`earcutr`), and `stl.rs` + security tests |
| `FIX-03` | **P1** | `join_meshes` created orphaned `None` material slots `1..N`, turning joined parts flat white | Deduplicated identical `Option<MaterialId>` slots in `join_meshes` + regression test |
| `FIX-04` | **P1** | `depth1x_pass` used front-face shadow pipeline + bias for SSAO depth | Added dedicated `depth_prepass_pipeline` (`Face::Back`, zero bias) |
| `FIX-05` | **P1** | Fake crease wireframe invisible on smooth geometry | Replaced with true `PrimitiveTopology::LineList` edge wireframe pass |
| `FIX-06` | **P1** | `Command::BakeMaterial` double-multiplied scalar color/roughness/metallic | Neutralized scalar multipliers on baked/procedural attachment |
| `FIX-07` | **P1** | Missing mipmap chains, offscreen target recreation, 8-light cap, missing emissive texture slot | Added linear mipmaps, cached targets, 16-light UBO, binding 6 emissive map, `.hdr` export, split timings |
| `FIX-08` | **P1** | Shared `MeshId` modifier cache collisions & `repair_mesh` wiping multi-material submeshes | Keyed GPU cache by `(MeshId, Option<ObjectId>)`, preserved submeshes, fixed connected components & hole filling |

---

## Remaining Open Items (Prioritized for Milestone II Entry)

### P0 — Critical Correctness / Security
- *None currently open on tested Windows 11 + Vulkan configuration.* (Cross-platform GPU verification on Linux Vulkan, DirectX 12, and macOS Metal remains required before claiming cross-platform production readiness.)

### P1 — Major Blockers for Artistic Quality & Agent Modeling
1. **Expose Curves, Lofts, Sweeps, Revolves & SDF Composite Trees in `bleshy-commands`:** Today these geometry capabilities live only in Rust (`bleshy-geometry`), blocking AI agents from authoring organic or curved assets via JSON/MCP commands.
2. **Replace Exact BSP CSG with Predicated Manifold Mesh Boolean Engine:** Current BSP is superlinear above 10k faces and falls back to voxel SDF (softening CAD edges).
3. **Conformal Organic UV Unwrapping (LSCM/ABF++) & MaxRects Atlas Packing:** Current angle-chart planar projection + shelf packer causes visible seam distortion on organic SDF characters and creatures.
4. **HDRI Equirectangular PMREM Environment Maps + Multi-Light Shadows:** Analytical studio dome IBL limits photorealism on chrome, glass, and automotive paint; point/spot lights currently cast no shadows.
5. **Runtime GPU Material Graph Pipeline Compilation:** `MaterialGraph::compile_wgsl()` validates with `naga` but is not yet bound as a live GPU pipeline in `bleshy-render` (CPU-bake fallback only).

### P2 — Important Performance & Usability Improvements
6. **Per-Draw Bind Group & Instance Buffer Pooling:** Eliminates per-frame allocation overhead seen at 10,000 non-instanced draws (196.7 ms).
7. **LRU GPU Texture Cache Eviction:** Add a configurable soft VRAM cap (e.g. 256 MiB) so long-running headless batch servers don't accumulate unused scene textures up to the 1 GiB hard cap.
8. **QEM Open-Seam Non-Manifold Prevention:** Fix the 4–36 non-manifold edges still appearing when aggressively decimating multi-component open sheets (`01_anime_bust`, `04_mechanical_robot`).
9. **Compound Semantic Commands & Compact JSON Mode:** Add `DefineAndAssignMaterial`, optional `parent_id` on `CreatePrimitive`, and `compact_response` to cut agent token overhead by another 40–60%.
10. **Anime Facial Shadow-Mask Maps & SDF Narrow-Band Octree:** Needed to elevate character assets from ~54/100 toward studio-grade stylised fidelity.

### P3 — Optional Enhancements
11. **Screen-Space Refraction & Separable SSS:** Upgrade approximate alpha-blended glass and wrap-diffuse skin.
12. **Procedural Typography / Micro-Engraving Generator:** Needed for product-grade watch dials, gauges, and decals.
13. **Nightly Linux `cargo-fuzz` CI Job:** Automate continuous libFuzzer runs over the 8 `fuzz/` targets.
