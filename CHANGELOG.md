# Changelog

## Unreleased

- Eliminate viewport edge stair-stepping ("zig-zags") and motion softness across light and dark themes: resolve 4x MSAA per-sample after tone-mapping and sRGB encoding, add a post-tonemap display-sRGB FXAA 3.11 edge-span pass (zero-blur on 4x MSAA, crisp fallback on 1x), add geometric specular antialiasing and 16x anisotropic filtering, mask bloom and SSAO cleanly away from silhouettes and bright backdrops, keep 4x MSAA and native resolution active during Balanced GPU camera movement until rendering falls behind, present 1:1 physical-pixel frames without bilinear softening, and run automated screenshot captures off-screen without stealing focus.

- Improve generated surface detail in Standard, High and Studio. New material textures retain finer grain in exported assets. Studio aligns the viewport to physical pixels and the GPU filters textures along oblique surfaces.

- Export static Godot props with up to three distance-based detail levels from Studio, Rust, CLI batches and MCP. One collision body stays active across all levels. The existing single-GLB export remains the default.

- Fit generated chair and table legs to their feet and supports, seat instrument displays and handles, and align Studio power leads with their connectors. New assemblies retain editable surface contacts. Six-view regression tests cover five assets across all five quality profiles.

- Improve storage, memory, texture, and CLI efficiency: compact little-endian binary `.bscene` scene format (auto-detected alongside backwards-compatible `.bscene.json`), copy-on-write `Arc<Scene>` snapshots in `SceneHistory`, LUT-accelerated gradient noise + `rayon`-parallel mipmap & height-to-normal synthesis, and lazy `--probe-gpu` adapter enumeration in `bleshy info`.

- Improve rendering and multi-view throughput: reuse `CommandEngine`'s persistent `HeadlessRenderer` across `validate_multi_view` and avoid full-scene clones in `render_view`/`render_multi_angle`, parallelize 6-view CPU rasterization with `rayon`, add configurable LRU mesh & texture VRAM cache caps, and align CPU/GPU instance draw parity.

- Improve Studio responsiveness and viewport smoothness: persistent resident worker daemon (`--worker-daemon`) with warm in-memory scene reuse and rollback-on-error, dirty-keyed GPU shadow-map caching, 2-slot interactive/settled render target pooling with reusable RGBA readback buffers, and BVH-accelerated sub-pixel viewport picking.

- Export a 360° PNG turntable from Studio's Cinema workspace or `render_turntable` in CLI batches and MCP. The camera circles the visible asset without changing your saved scene.

- Add standardized multi-view generation validation (`validate_multi_view`, `bleshy validate --multiview`, `bleshy_inspect` `mode: "multiview"`, and DSL `validate_multiview`) combining 6-view visual metrics (front, rear, left/right side, three-quarter and underside) with 3D detached-component, BVH mesh-intersection, boundary-hole, surface-contact, and primary-camera hidden-defect detection, aggregate score breakdowns, optional contact sheets, and CPU-first execution with optional GPU acceleration.

- Add lightweight deterministic surface-contact constraints (`rests_on` and `flush_to`) with automatic contact preservation across resizing, transforms, mesh edits and `replace_component`, configurable tolerances, conflict detection, `.bscene.json` persistence, and shared Rust, DSL, CLI and MCP support.

- Export static props for Godot from Studio's Game workspace, MCP or CLI batches. Choose a single collision box or per-part boxes, with a ground-level pivot and selection-only materials.

- Studio's Create panel now offers six creative presets and workspaces for game assets, cinematic stills and seeded environments. CLI, MCP and JSON workflows share the same generation defaults. Studio preserves scene lights during edits and can render 16:9 PNGs.

- Studio chat can preview selected-part movement, resizing and bevels, plus lighting and layout changes in generated environments. Accept or reject each proposal before it changes the scene.

- Studio streams plain-text Codex replies. Only completed turns enter local history, and finish proposals still require review.

## 0.2.0-alpha

- Studio now offers experimental scene chat using Codex with a ChatGPT sign-in or a session-only OpenAI API key. Select a provider in Settings, then preview a suggested finish on the selected part.

- Windows CI and packaging now check the example and MCP entry points with temporary profiles and a system-only PATH. Maintainers can also verify Studio's default first launch.

- MCP now flags failed engine operations with `isError`. Failed command batches report the failing index and skipped count, and malformed batches identify the invalid item before execution.

- Fixed checkpoint and candidate restores leaking undo steps or losing redo history during transactions. Finish the active transaction before undoing, redoing or switching branches.

- GLB exports and Studio GLB copies now replace the destination only after writing a complete file. Rust callers can move a frozen `GlbSnapshot` to a writer thread while editing or restoring the scene.

- Added `bleshy_inspect` mode `changes` for bounded object ID and field summaries. The existing `delta` mode now also recognizes edits to names, locks, metadata, instances and modifiers.

- Fixed direct edits bypassing a parent region's lock. Region inspection now includes inherited locks, and rejected edits leave pending transaction changes intact.

- Added semantic IDs to `inspect_regions`. Native detail upgrades now recognize renamed groups and parts by construction role, preserving existing object IDs and edits.

- Fixed room additions that silently placed furniture opposite the bed when another target was requested. Unsupported or ambiguous `opposite` placements now return an error before changing the scene.

## 0.1.0-alpha

First public preview of Studio, procedural objects and environments, five generation profiles, editable scene groups, MCP, recipe replay and GLB export. The mesh optimizer now rejects candidate orders that increase cache misses. See [release notes](docs/RELEASE.md).

## Development history

## [0.1.0] - 2026-12-15 (Milestone I: Engine Foundation)
### Added
- **Phase 1:** Ecosystem & competitor audit, computational geometry algorithm research, neural 3D integration spec, Rust dependency & license matrix, architecture specifications, 5 ADRs, Cargo workspace, GitHub Actions CI, Criterion benchmark harness.
- **Phase 2:** Native Rust geometry engine (`bleshy-core`, `bleshy-math`, `bleshy-spatial`, `bleshy-mesh`, `bleshy-geometry`, `bleshy-scene`, `bleshy-io`, `bleshy-commands`, `bleshy-cli`) — 21 primitives, curves/surfaces, modeling ops, 13 non-destructive modifiers, BSP+SDF CSG booleans, SDF + Dual Contouring/Marching Cubes, Catmull-Clark/Loop/Taubin subdivision & smoothing, SAH BVH, QEM decimation, validation & repair, scene graph, copy-on-write transactions/undo/checkpoints, glTF 2.0/GLB/OBJ/STL/native I/O.
- **Phase 3:** Native `wgpu` 31 + WGSL headless GPU rendering engine (`bleshy-render`, `bleshy-evaluation`) — Forward PBR metallic-roughness + extended surface models, IBL, PCF shadow maps, SSAO, transparency, HDR tonemapping/bloom/MSAA/FXAA, stylised toon shading + outlines, 9 diagnostic render passes, contact sheets, deterministic visual evaluation.
- **Phase 4:** Materials, detailed colouring, deterministic procedural textures, typed `MaterialGraph` (CPU eval + WGSL codegen), UV mapping & MaxRects atlas packing, MikkTSpace-compatible tangents, BVH-accelerated texture baking, layered materials, 22 starter material presets, CIE Lab/Delta-E 2000 reference colour analysis, 11 foundational agent skills, and full 19-step Milestone I integration pipeline.
