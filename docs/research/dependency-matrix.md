# Rust Dependency Decision Matrix

> **Status:** Completed — Phase 1 Research  
> **Project License:** Apache-2.0  
> **Verified Crate Metadata Date:** 2026-12-15 (queried directly via `cargo info` on Rust 1.98.1)

---

## 1. Selection Criteria

Every dependency is evaluated against:
1. **License Compatibility:** Must be Apache-2.0 compatible (Apache-2.0, MIT, BSD-2/3, ISC, Zlib). Zero GPL/LGPL/AGPL dependencies.
2. **Pure Rust Preference:** Avoid C/C++ build-script dependencies (`cc`, `cmake`, `bindgen`) in the core workspace to guarantee frictionless Windows/Linux/macOS cross-platform builds.
3. **Maintenance & API Stability:** Active maintenance, stable Rust support (MSRV $\le 1.89$, well within toolchain `1.98.1`), minimal unsafe surface.
4. **Compile-Time & Dependency Footprint:** Avoid pulling monolithic frameworks when focused crates or clean native implementations suffice.

---

## 2. Decision Matrix

| Category | Evaluated Candidates | Selected | Version | License | Pure Rust | Rationale & Trade-offs |
|---|---|---|---|---|---|---|
| **Math / Linear Algebra** | `glam`, `nalgebra`, `cgmath` | **`glam`** | `0.34.3` | MIT OR Apache-2.0 | Yes | SIMD-accelerated `Vec`/`Mat`/`Quat` in both `f32` and `f64` (`DVec3`/`DMat4`), `bytemuck` & `serde` support, fast compile time, matches `wgpu` conventions. `nalgebra` is heavier and unnecessary for 3D affine graphics. |
| **Robust Geometric Predicates** | `robust`, `geometry-predicates` | **`robust`** | `1.2.0` | MIT OR Apache-2.0 | Yes | Exact Shewchuk adaptive floating-point predicates (`orient2d`, `orient3d`, `incircle`, `insphere`) in tiny zero-dependency Rust. |
| **Polygon Triangulation** | `earcutr`, `spade`, `lyon_tessellation` | **`earcutr`** | `0.5.0` | ISC | Yes | Compact, fast, zero-bloat ear-clipping with hole support; ideal for arbitrary n-gon faces and extruded profiles. |
| **Mesh Processing / Cache Opt** | `meshopt` (C++), `tri-mesh`, native | **Native (`bleshy-mesh`)** | workspace | Apache-2.0 | Yes | `meshopt` compiles C++ via `cc`, adding cross-platform build fragility; `tri-mesh` is triangle-only. Native Rust gives n-gon half-edge topology, Garland-Heckbert QEM, and cache optimization with zero C++ toolchain requirements. |
| **Spatial Acceleration** | `parry3d`, `bvh`, native | **Native (`bleshy-spatial`)** | workspace | Apache-2.0 | Yes | `parry3d` pulls `nalgebra` and physics abstractions. A native `glam`-based binned SAH BVH provides exact barycentric UV interpolation, cage baking queries, and self-intersection diagnostics with zero math-type friction. |
| **GPU Rendering** | `wgpu`, `ash` (Vulkan only), `vulkano` | **`wgpu`** | `31.0.1` | MIT OR Apache-2.0 | Yes | Cross-platform Vulkan, DirectX 12, and Metal abstraction with WebGPU memory safety and headless rendering support. |
| **Shader Compilation / Validation** | `naga`, `shaderc` (C++) | **`naga`** (via `wgpu` / direct) | `31.0.1` | MIT OR Apache-2.0 | Yes | Native WGSL parser/validator enabling offline CPU shader validation tests even on CI runners without GPU drivers. |
| **Async GPU Polling** | `pollster`, `tokio` | **`pollster`** | `1.0.3` | MIT OR Apache-2.0 | Yes | Zero-bloat single-function futures executor for `wgpu` device initialization and buffer readback without pulling `tokio`. |
| **Safe Byte Casting** | `bytemuck`, `zerocopy` | **`bytemuck`** | `1.25.2` | Zlib OR Apache-2.0 OR MIT | Yes | Industry standard `Pod`/`Zeroable` derives for GPU vertex/uniform buffers with zero hand-written unsafe transmutes. |
| **Image Processing** | `image`, `png`, `exr` | **`image`** | `0.25.10` | MIT OR Apache-2.0 | Yes | Pure-Rust PNG/JPEG/HDR/WebP support with explicit `Limits` API to defend against decompression bombs. |
| **glTF 2.0 / GLB I/O** | `gltf`, native exporter | **`gltf` (import) + Native (export)** | `1.4.1` | MIT OR Apache-2.0 | Yes | `gltf` handles spec-compliant glTF/GLB parsing; native JSON+BIN writer guarantees full control over PBR extensions, tangents, and deterministic round-trip output. |
| **OBJ & STL I/O** | `tobj`, `stl_io`, native | **Native (`bleshy-io`)** | workspace | Apache-2.0 | Yes | Small, easily fuzzed pure-Rust parsers with strict line/file-size/triangle-count security guards and zero path-traversal exposure. |
| **Asset Serialization** | `serde`, `serde_json`, `bincode` | **`serde` + `serde_json`** | `1.0.230` / `1.0.157` | MIT OR Apache-2.0 | Yes | Human- and agent-readable JSON for commands, scenes, materials, and reports; clean binary chunking for GLB/mesh payloads. |
| **Parallelism** | `rayon` | **`rayon`** | `1.12.0` | MIT OR Apache-2.0 | Yes | Deterministic-friendly work-stealing data parallelism for procedural textures, SDF evaluation, and BVH texture baking; supports scoped thread pool limits. |
| **Deterministic RNG** | `rand`, `rand_chacha` | **`rand` + `rand_chacha`** | `0.10.5` / `0.10.0` | MIT OR Apache-2.0 | Yes | Cross-platform bit-reproducible ChaCha8 PRNG for procedural textures, AO hemisphere sampling, and K-Means++ palette clustering. |
| **Identifiers** | `uuid` | **`uuid`** | `1.29.3` | Apache-2.0 OR MIT | Yes | Stable v4/v7/deterministic v5 identifiers for assets, objects, meshes, materials, and scenes. |
| **Errors & CLI** | `thiserror`, `clap` | **`thiserror` + `clap`** | `2.0.21` / `4.6.10` | MIT OR Apache-2.0 | Yes | Ergonomic typed errors (`thiserror`) and structured CLI argument parsing (`clap` derive). |
| **Logging & Tracing** | `tracing`, `tracing-subscriber` | **`tracing` + `tracing-subscriber`** | `0.1.45` / `0.3.24` | MIT | Yes | Structured spans and machine-readable logs for execution timing and diagnostics. |
| **Benchmarking** | `criterion` | **`criterion`** | `0.8.2` | Apache-2.0 OR MIT | Yes | Statistical micro/macro benchmarking with JSON output and regression detection. |
| **Property & Fuzz Testing** | `proptest`, `cargo-fuzz` | **`proptest`** (+ fuzz targets) | `1.12.0` | MIT OR Apache-2.0 | Yes | Shrinking property tests for math, topology invariants, serialization, and parser resilience. |
| **Physics Integration** | `rapier3d` | **Deferred (Milestone II+)** | — | Apache-2.0 | Yes | Explicitly excluded from Milestone I (Section 74); `bleshy-spatial` and `bleshy-core` boundaries leave clean integration seams. |
| **Windowing** | `winit` | **Deferred (Milestone II+)** | — | Apache-2.0 | Yes | Milestone I prioritizes headless GPU rendering (`wgpu` offscreen targets); desktop studio UI belongs to a later milestone. |
| **Texture Compression** | `bcndecode`, `basis-universal` | **Deferred (Milestone II+)** | — | — | — | `basis-universal` requires C++; Milestone I uses uncompressed RGBA8/RGBA16F GPU textures with explicit memory accounting and mipmaps. |

---

## 3. Native / Unsafe Audit Summary

- **C/C++ Dependencies in Core:** **Zero.** Every direct dependency in Milestone I compiles purely with `rustc`.
- **Unsafe Code Policy:** `#![forbid(unsafe_code)]` is enabled across all pure-logic crates (`bleshy-core`, `bleshy-math`, `bleshy-mesh`, `bleshy-spatial`, `bleshy-geometry`, `bleshy-material`, `bleshy-texture`, `bleshy-scene`, `bleshy-io`, `bleshy-evaluation`, `bleshy-commands`, `bleshy-cli`). Even `bleshy-render` uses safe `wgpu` + `bytemuck` APIs without hand-written `unsafe` blocks.
- **License Audit:** All direct dependencies use Apache-2.0, MIT, ISC, or Zlib licenses, fully compatible with Bleshy's Apache-2.0 license.
