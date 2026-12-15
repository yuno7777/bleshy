# Bleshy Milestone I Independent Engine Audit

> **Audit Scope:** All 14 workspace crates (~24,689 LOC of Rust), 5 WGSL shaders, `Cargo.lock` dependency graph (267 crates), 29 baseline tests, 11 agent skills, CLI, and Milestone I benchmark claims.  
> **Audit Method:** Direct line-by-line source inspection + `cargo tree` dependency audit + live execution verification on Windows 11 (`i7-13620H`, RTX 4060 Laptop GPU, Vulkan, `rustc 1.98.1`).  
> **Policy:** Distinguish genuinely functional implementations from approximations, untested code paths, security gaps, and missing integrations.

---

## 1. Executive Classification Matrix

| Subsystem / Crate | Status | Summary of Audited Reality |
|---|---|---|
| `bleshy-core` | **Functional with limitations** | Typed UUID IDs, error taxonomy, cancellation token, and budget helpers work cleanly. `ResourceBudgets::max_scene_texture_bytes` is defined (`1 GiB`) but **never enforced** anywhere. |
| `bleshy-math` | **Fully functional** | `glam 0.34.3` wrappers, right-handed `[0,1]` depth camera math, `robust 1.2` Shewchuk predicates, CIE Lab / CIEDE2000 verified by unit + `proptest` suites. |
| `bleshy-spatial` | **Fully functional** | Binned-SAH `MeshBvh`, ray-mesh, occlusion, closest-point, kNN, AABB region, self-intersection, and area-weighted sampling are genuinely implemented and fast (`470 µs` build / 1,280 tris). |
| `bleshy-mesh` — Storage & Half-Edge | **Functional with limitations** | `EditableMesh` + `HalfEdgeTopology` + `earcutr` triangulation + Tipsify + MikkTSpace tangents work cleanly, though half-edge topology is rebuilt on demand rather than maintained incrementally. |
| `bleshy-mesh` — QEM Decimation | **Incorrect / unreliable on edge cases** | **P1:** Lacks topological link-condition check (can create non-manifold fins), does not penalize cross-material or UV-seam collapses, tears flat-shaded split vertices, and unconditionally overwrites hard normals with smooth normals. |
| `bleshy-mesh` — UV Unwrap & Packing | **Functional with limitations** | **P1:** `detect_uv_overlaps` is $O(T^2)$ with no spatial acceleration (hangs on 50k–100k+ meshes); packer is a shelf packer (not true MaxRects despite doc comments) that silently aborts after 16 resize iterations; planar-chart projection distorts organic heads. |
| `bleshy-geometry` — Primitives & Curves | **Functional with limitations** | All 21 primitives, Bézier/Catmull-Rom/B-spline, RMF sweep, loft, revolve, holed extrude, and bicubic patch work. Modeling operations (`bevel_mesh`, `extrude_faces`, `inset_faces`, `collapse_edge`) are lightly tested on complex non-convex/holed meshes. |
| `bleshy-geometry` — Modifiers | **Functional with limitations** | All 13 modifiers execute with stage caching. However, `Scene::resolve_object_render_mesh()` re-runs `eval_em.to_render_mesh()` every render even when cached, and `ensure_gpu_mesh` keys only on `MeshId` (colliding if two objects share a `MeshId` with different modifiers!). |
| `bleshy-geometry` — BSP CSG Booleans | **Functional with limitations** | **P1:** `f64` BSP tree uses unbalanced `polygons[0]` splitter, hard-stops at `MAX_BSP_DEPTH = 48` (risking unsplit internal polygons on high-poly curved meshes), and checks `ResourceBudgets` only *after* BSP expansion. Voxel fallback uses single-ray parity (`<= 16` hits) and is single-threaded. |
| `bleshy-geometry` — SDF & Extraction | **Functional with limitations** | Lipschitz block-pruned Dual Contouring (QEF) and Marching Tetrahedra work reliably on analytical trees; `MarchingTetrahedra` is single-threaded and welds via `1e-4` integer hash. |
| `bleshy-geometry` — Validation & Repair | **Functional with limitations** | **P1:** All 14 defect checks execute. However, `repair_mesh` executes `mesh.submeshes.clear()`, silently destroying multi-material assignments and semantic region names! |
| `bleshy-material` — Core, Layers & Presets | **Functional with limitations** | Definitions, instances, 22 presets, and CPU layer stacking work. `ApplyGradient` / `AddMaterialLayer` only appear in renders if explicitly baked via `BakeMaterial`. |
| `bleshy-material` — `MaterialGraph` | **Partially implemented** | **P1:** CPU evaluation works, but: (a) `bleshy-render` **never compiles or executes** generated WGSL on GPU; (b) `validate()` does not type-check edge `PortType` compatibility; (c) `compile_wgsl()` stubs out middle `ColorRamp` stops, non-checker `PatternKind`s, `BlendMode`s, HSV `ColorAdjust`, and `HeightToNormal`. |
| `bleshy-texture` — Textures & Baking | **Functional with limitations** | 16 deterministic seamless `rayon` generators and BVH baking (albedo, high-to-low normal, AO, height, mask) work. CPU mipmap generation works, but `bleshy-render` **never uploads mip levels** (`mip_level_count: 1`). |
| `bleshy-scene` — Scene & History | **Functional with limitations** | Hierarchy cycle/depth guards and CoW `Arc` undo/redo work. `SceneHistory::checkpoints` has **no cap and no delete API** (unbounded memory growth under sustained workloads). |
| `bleshy-io` — Native, glTF/GLB, OBJ, STL | **Incorrect / security gaps (P0)** | **P0 Security:** `import_gltf_or_glb` delegates to `gltf::import(path)` which resolves external `.gltf` URIs & images without `validate_safe_path` or `ResourceBudgets` checks! **P0 Security:** `load_native_scene` does not validate deserialized parent cycles, hierarchy depth, `EditableMesh` bounds, texture budgets, or `MaterialGraph` cycles! Also glTF import flattens hierarchy and assigns `BaseColor` (sRGB) to imported normal maps; OBJ uses fan triangulation (broken on concave n-gons). |
| `bleshy-render` — Headless `wgpu` + WGSL | **Functional with critical bugs** | **P0/P1 Bug:** `depth1x_pass` (1x depth prepass for MSAA SSAO) reuses `shadow_pipeline`, which has **`cull_mode: Some(Face::Front)`** — rendering *back faces only* into the SSAO depth buffer! **P1:** Wireframe pass (`render_mode == 7`) draws `dpdx(n)` normal discontinuities rather than real triangle edges. **P1:** Offscreen textures, staging buffer, instance buffers, and material bind groups are recreated every frame; `mesh_cache` & `tex_cache` never evict (unbounded VRAM leak in sustained workloads). **P1:** `mat.textures.emissive` is ignored by renderer/shader; no `.hdr` writeback despite doc comments; analytical sky IBL only (no HDR envmap textures). |
| `bleshy-evaluation` — Visual & Color | **Functional with limitations** | **P1:** `ssim` computes global image mean/variance instead of windowed $8\times 8$ SSIM; `extract_silhouette_mask` fails on gradient-sky opaque images (returning `foreground_coverage = 1.0`, inflating Milestone I `silhouette_iou = 0.999` on gradient backgrounds!). CIE Lab / Delta-E 2000 math is sound. |
| `bleshy-commands` & `bleshy-cli` | **Functional with limitations** | **P1 Bug:** `Command::BakeMaterial` attaches baked albedo/MR textures without resetting `base_color = WHITE`, `metallic = 1.0`, `roughness = 1.0`, causing **double-multiplication darkening** in `pbr_main.wgsl`! **P2:** Missing commands for curves/sweeps/lofts, instancing, custom lights, face ops, checkpoint deletion, and batch variable references (`$var`). `ExecutionMetrics.memory_delta_bytes` is hardcoded to `0`. |
| Automated Test Suite | **Untested / insufficient** | Only **29 tests** across ~24.7k LOC. Zero fuzz targets (`cargo-fuzz`), zero GPU golden-image regression tests across scenes, zero adversarial geometry torture tests, zero scalability/leak tests. |
| Pure-Rust Dependency Audit | **Verified** | `cargo tree` confirms **zero C/C++ build scripts** (`cc`, `cmake`, `bindgen`, `cxx`). Only `windows-sys` (Win32 bindings) and `renderdoc-sys` (optional dynamic loader inside `wgpu-hal`) appear as `-sys` crates. `cargo audit` passed with 0 advisories across 267 crates. |

---

## 2. Specific Verification of Reported Milestone I Claims

1. **Do rendering timings include GPU completion and readback?**
   - **Verified YES (with reporting gap):** `HeadlessRenderer::render_scene()` starts `Instant::now()` before culling/uploads, submits to `wgpu::Queue`, calls `staging.slice(..).map_async()`, blocks on `device.poll(wgpu::PollType::wait_indefinitely())`, copies all padded rows into CPU `Vec<u8>`, constructs `RgbaImage`, and *then* stops the timer (`renderer.rs:1376-1427`).
   - **Gap:** `render_duration_ms` conflates CPU setup/upload, GPU execution, and staging readback into one number, and `render_to_png()` excludes PNG encoding time from `meta.render_duration_ms`. Milestone I.5 will split and report all phases separately (`cpu_prepare_ms`, `gpu_wait_ms`, `readback_copy_ms`, `png_encode_ms`, `total_ms`).
2. **Are `MaterialGraph` features actually used by the GPU renderer?**
   - **Verified NO:** `MaterialGraph::compile_wgsl()` is only called in a unit test (`bleshy-render`). Live renders never compile or bind graph shaders; graphs only take effect if manually baked to CPU textures via `bake_material_maps()`.
3. **Are claimed pure-Rust dependencies accurate?**
   - **Verified YES:** Zero native C/C++ libraries compiled (`cargo tree` verified).
4. **Are `ResourceBudgets` enforced consistently?**
   - **Verified PARTIALLY:** Enforced in primitives, subdivision, SDF, texture creation, and OBJ/STL/file-size checks; **bypassed** in `gltf::import` external URIs, `load_native_scene` deserialized graphs/hierarchies/textures, BSP mid-split expansion, and total scene texture memory (`max_scene_texture_bytes`).
5. **Were Milestone I's `silhouette_iou = 0.999` and baked asset renders accurate?**
   - **Caught two real defects in Milestone I's own report:**
     - `silhouette_iou = 0.999` on `step12` vs `step16` had `foreground_coverage = 1.0` because `extract_silhouette_mask` compared opaque sky-gradient pixels against the 4-corner average (matching almost nothing as background).
     - `step12_baseline_three_quarter.png` rendered darker than `PaintedMetal`'s target `#3C4B68` because `Command::BakeMaterial` double-multiplied `base_color * baked_albedo_tex`.

---

## 3. Immediate P0 / P1 Findings Scheduled for Targeted Correction in Milestone I.5

Before running the 10-asset artistic stress test, 41-material lab, and scalability torture suites (Section 15), the following narrowly scoped, high-impact bugs should be fixed with regression tests so we evaluate Bleshy's real architecture rather than preventable defects:

| ID | Severity | Finding | Targeted Fix |
|---|---|---|---|
| `AUD-01` | **P0** | `load_native_scene` allows deserialized hierarchy cycles, depth violations, invalid `EditableMesh` indices, and unbounded textures/graphs | Add strict post-deserialize validation in `bleshy-io::native` |
| `AUD-02` | **P0** | `import_gltf_or_glb` uses `gltf::import(path)` which resolves untrusted external `.gltf` URIs & unbounded images | Parse via `gltf::Gltf::from_slice` on bounded bytes, reject/validate external URIs with `validate_safe_path`, decode images with `image::Limits` + `ResourceBudgets`, preserve hierarchy & linear normal-map `TextureRole` |
| `AUD-03` | **P1** | `depth1x_pass` for MSAA SSAO uses `shadow_pipeline` (`Face::Front` culling + depth bias) | Add dedicated `depth_prepass_pipeline` (`Face::Back`, zero bias) and count draw calls accurately |
| `AUD-04` | **P1** | Wireframe pass (`render_mode == 7`) draws `dpdx(n)` creases instead of triangle wireframe edges | Render true triangle wireframe overlay (barycentric edge distance or dedicated line-list wireframe overlay) so topology is genuinely inspectable on curved surfaces |
| `AUD-05` | **P1** | `renderer.rs` never uploads texture mipmaps, leaks GPU caches indefinitely, reallocates offscreen targets every frame, ignores `emissive` textures, and lacks timing breakdown | Upload full mipmap chains, cache & resize offscreen targets, add LRU/clear cache management + VRAM tracking, bind emissive texture (or emissive channel), and emit split CPU/GPU/readback/PNG timing metrics |
| `AUD-06` | **P1** | `Command::BakeMaterial` double-multiplies `base_color`, `metallic`, `roughness` with baked textures | Neutralize scalar factors (`base_color = WHITE`, `metallic = 1.0`, `roughness = 1.0`) when attaching baked PBR maps |
| `AUD-07` | **P1** | `Scene::resolve_object_render_mesh` re-triangulates cached modifiers every frame & `mesh_cache` collides on shared `MeshId` | Cache `evaluated_mesh` by `(mesh_revision, modifier_revision)` and key GPU mesh cache by `(MeshId, ObjectId)` or unique evaluated revision ID |
| `AUD-08` | **P1** | `decimate_qem` lacks link-condition guard, material/UV-seam penalties, and destroys hard normals | Add link-condition check + material/UV boundary preservation + crease-angle normal preservation |
| `AUD-09` | **P1** | `detect_uv_overlaps` is $O(T^2)$ (hangs at 100k tris) and shelf packer silently drops UVs if >16 retries | Replace `detect_uv_overlaps` with 2D spatial hash grid $O(T)$, fix shelf/MaxRects growth loop to always converge |
| `AUD-10` | **P1** | `repair_mesh` clears `mesh.submeshes` destroying multi-material slots | Preserve per-triangle `(material_slot, region)` across repair |
| `AUD-11` | **P1** | `MaterialGraph::validate()` skips `PortType` checking; `compile_wgsl()` stubs patterns/blends/ramps | Enforce `PortType` compatibility in `validate()` and emit real WGSL for all `PatternKind`, `BlendMode`, multi-stop `ColorRamp`, and `ColorAdjust` |
| `AUD-12` | **P1** | `bleshy-evaluation` global SSIM + opaque gradient silhouette failure | Implement true windowed $8\times 8$ SSIM and explicit silhouette-mask comparison API (`compare_images_with_masks`) |
| `AUD-13` | **P1** | `bleshy-geometry` BSP boolean mid-split budget check & `SceneHistory` unbounded checkpoints + missing `delete_checkpoint` | Enforce mid-BSP triangle budget guard + add `delete_checkpoint` & `max_checkpoints` cap |
| `AUD-14` | **P2** | `bleshy-commands` lacks batch variable refs, instancing, curves/lofts/sweeps, custom lights, face ops, checkpoint deletion | Extend `Command` with key agent ergonomics commands without breaking existing Milestone I JSON schemas |

---

## 5. Post-Audit Resolution Status (Milestone I.5 Corrective Pass)

| Finding | Status | Verification |
|---|---|---|
| `AUD-01` (Native deserialization) | **Fixed** | `security_io_tests.rs` (cyclic hierarchy, OOB indices, texture budget, graph cycle) |
| `AUD-02` (glTF/OBJ/STL hardening) | **Fixed** | `security_io_tests.rs` + `earcutr` concave OBJ + ASCII STL NUL rejection |
| `AUD-03` (SSAO `depth1x_pass`) | **Fixed** | Dedicated `depth_prepass_pipeline` (`Face::Back`, zero bias) |
| `AUD-04` (True LineList wireframe) | **Fixed** | `render_tests.rs` smooth-sphere wireframe edge coverage check |
| `AUD-05` (Mipmaps, target cache, 16 lights, emissive map, `.hdr`, split timings) | **Fixed** | `render_tests.rs` + Section 8 release benchmark telemetry |
| `AUD-06` (`BakeMaterial` scalar doubling) | **Fixed** | Scalar `base_color/metallic/roughness` neutralized when maps attach |
| `AUD-07` (Shared `MeshId` modifier GPU cache) | **Fixed** | `render_tests.rs` shared-MeshId modifier isolation check |
| `AUD-08` (QEM link-condition & creases) | **Mostly Fixed** | 0 non-manifold on watertight meshes; 4–36 nm remain on open multi-part sheets (P2) |
| `AUD-09` (O(T) UV overlap grid + packer) | **Fixed** | 64×64 spatial grid + 48 shelf-packer retries |
| `AUD-10` (`repair_mesh` submeshes / components / holes) | **Fixed** | `torture_tests.rs` (preserves submeshes, welded BFS components, 1-tri guard) |
| `AUD-11` (`MaterialGraph` types & WGSL codegen) | **Partially Fixed** | Strict type checks + full WGSL validated by `naga`; **still CPU-bake-only on GPU (P1)** |
| `AUD-12` (Windowed 8×8 SSIM + masked compare) | **Fixed** | `compare_images_with_masks` used across all 5 Section 6 reference comparisons |
| `AUD-13` (Mid-BSP budget, checkpoints, singular scale) | **Fixed** | `torture_tests.rs` verifies `BudgetExceeded` and zero-scale rejection |
| `AUD-14` (Agent commands) | **Partially Fixed** | Added `SetInstances`, `SetParent`, `AddLight`, `DeleteCheckpoint`, `BakeHighToLowNormal`, `BakeAmbientOcclusion`; curves/SDF commands remain P1 for Milestone II |
| `NEW-01` (P0 `mesh_cache` mid-frame eviction panic at ≥512 meshes) | **Fixed** | Discovered in Bench 8.3; moved pruning to pre-frame active retention + 600-mesh regression test |
| `NEW-02` (P1 `join_meshes` orphaned `None` material slots) | **Fixed** | Discovered in visual audit of Assets 01–10; deduplicated `Option<MaterialId>` slots + regression test |
