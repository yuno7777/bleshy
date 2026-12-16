<p align="center">
  <b>bleshy</b><br>
  <b>An open-source, agent-native 3D engine written from scratch in pure Rust and WGSL.</b><br>
  Parametric geometry, non-destructive modifiers, headless PBR rendering and deterministic visual inspection.<br>
  No Blender, no Python, no C/C++ build dependencies, no cloud lock-in.
</p>

<table align="center">
  <tr>
    <td align="center" width="25%"><h3>3.4 ms</h3>GPU 1080p PBR (100k tris)<br><sub>7.45 ms pure-Rust CPU @ 512² (no GPU)</sub></td>
    <td align="center" width="25%"><h3>43×</h3>faster drawing 10,000 instances<br><sub>4.6 ms instanced, 197 ms separate</sub></td>
    <td align="center" width="25%"><h3>11 ms</h3>for 10,000 BVH rays on 5M tris<br><sub>binned-SAH pure-Rust acceleration</sub></td>
    <td align="center" width="25%"><h3>8 tools</h3>native stdio MCP + pipe DSL<br><sub>&lt; 6 KB tool schema, 18 ms 7-step DSL</sub></td>
  </tr>
</table>

<p align="center">
  <img alt="Pure Rust + WGSL" src="https://img.shields.io/badge/Rust_1.89+-WGSL_%7C_wgpu_31-232326?labelColor=111114">
  <img alt="No unsafe code" src="https://img.shields.io/badge/unsafe_code-forbidden-232326?labelColor=111114">
  <img alt="Windows 11 verified" src="https://img.shields.io/badge/Windows_11-Vulkan_verified-3d3d44?labelColor=111114">
  <img alt="Linux and macOS" src="https://img.shields.io/badge/Linux_%7C_macOS-wgpu_arch_(untested)-232326?labelColor=111114">
  <a href="LICENSE"><img alt="Apache-2.0 license" src="https://img.shields.io/badge/license-Apache--2.0-3d3d44?labelColor=111114"></a>
</p>

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Built for agents, not clicks</b><br>
      Native JSON-RPC 2.0 stdio MCP server (<code>bleshy mcp</code>), parameterized pipe DSL,
      editable DAG workflows, sculpting brushes &amp; FFD lattice, anatomical/hair/cloth builders,
      glTF 2.0 skinning &amp; animations, local Tier 2 visual evaluation, and optional neural worker IPC.
    </td>
    <td width="33%" valign="top">
      <b>CPU-first &amp; GPU-native Rust</b><br>
      14 crates with <code>#![forbid(unsafe_code)]</code>, zero C/C++ build scripts,
      pure-Rust CPU tile rasterizer with normal mapping (<code>--backend cpu</code>, zero GPU init),
      lightweight CPU-first studio (<code>bleshy studio</code>), and native <code>wgpu</code> + WGSL PBR.
    </td>
    <td width="33%" valign="top">
      <b>Local-first and open source</b><br>
      No mandatory accounts, no subscriptions, no telemetry, no neural model required for Milestone I.
      Apache-2.0 licensed, every line here to read and benchmark yourself.
    </td>
  </tr>
</table>

## How fast

<img alt="Bleshy release benchmarks: 1080p PBR in 3.36 ms, 4K in 11.84 ms, 43x faster GPU instancing, 10,000 BVH rays on 5M triangles in 10.91 ms" src="docs/readme/benchmarks.png" width="100%">

A 100,000-triangle scene renders headlessly at 1920×1080 (Standard PBR with PCF shadows, SSAO, MSAA and ACES tone mapping)
in **3.36 ms** warm median (**9.3 ms** including PNG encoding), and at 4K (3840×2160) in **11.84 ms**. Drawing 10,000 instances
takes **4.61 ms** (3 draw calls across shadow, depth and main passes) against **196.73 ms** for 10,000 individual draw calls.
Every number comes from the built-in release benchmark harness (`bleshy validate-suite benchmarks`), so you can reproduce them on your own GPU.

<details>
<summary><b>Every measurement, and how it was taken</b></summary>

#### Headless PBR rendering by resolution (100,000 triangles, Standard preset)

Median of 5 warm runs after a cold warm-up, measured on one machine (**13th Gen Intel Core i7-13620H, 16 GB RAM, NVIDIA GeForce RTX 4060 Laptop 8 GB, Vulkan, Windows 11, release build**). Total time includes CPU submission, full GPU completion wait, and staging buffer readback; PNG encode is reported separately.

| Resolution | Render median | GPU wait | Readback | PNG encode | End-to-end w/ PNG |
|---|--:|--:|--:|--:|--:|
| 256 × 256 | **0.60 ms** | 0.33 ms | 0.02 ms | 0.9 ms | 1.5 ms |
| 512 × 512 | **0.95 ms** | 0.49 ms | 0.20 ms | 1.5 ms | 2.4 ms |
| 768 × 768 | **1.41 ms** | 0.67 ms | 0.46 ms | 2.3 ms | 3.8 ms |
| 1920 × 1080 | **3.36 ms** | 1.51 ms | 1.59 ms | 6.0 ms | 9.3 ms |
| 2560 × 1440 | **5.68 ms** | 2.48 ms | 2.88 ms | 9.4 ms | 15.0 ms |
| 3840 × 2160 (4K) | **11.84 ms** | 5.06 ms | 6.42 ms | 23.8 ms | 35.4 ms |

#### Triangle & instancing scalability

| Workload | Triangles | Draw calls | Warm median |
|---|--:|--:|--:|
| 10,000 tris (1080p Standard) | 9,800 | 3 | 15.10 ms |
| 1,000,000 tris (1080p Standard) | 998,000 | 3 | 19.51 ms |
| 10,000,000 instanced tris (1080p Standard) | 9,922,400 | 3 | **11.31 ms** |
| 1,000 instances (720p Standard) | 192,000 | 3 (vs 3,000) | **1.96 ms** (vs 15.91 ms) |
| 10,000 instances (720p Standard) | 1,920,000 | 3 (vs 30,000) | **4.61 ms** (vs 196.73 ms) |
| 50,000 instances (720p Standard) | 9,600,000 | 3 | **24.88 ms** |

#### CPU geometry, BVH & serialization (warm median)

| Triangles | Mesh RAM | Generate | Validate | BVH build | 10,000 rays | QEM 50% decimate | GLB export |
|--:|--:|--:|--:|--:|--:|--:|--:|
| 960 | 0.04 MiB | 0.06 ms | 0.29 ms | 0.36 ms | 4.05 ms | 0.8 ms | 10.8 ms |
| 9,800 | 0.41 MiB | 1.13 ms | 6.66 ms | 4.03 ms | 5.12 ms | 8.7 ms | 11.3 ms |
| 99,224 | 4.16 MiB | 10.66 ms | 74.99 ms | 47.41 ms | 5.71 ms | 107.5 ms | 14.1 ms |
| 499,848 | 20.97 MiB | 39.68 ms | 406.88 ms | 240.21 ms | 7.03 ms | 809.3 ms | 25.8 ms |
| 998,000 | 41.88 MiB | 92.27 ms | 951.94 ms | 498.52 ms | 7.74 ms | — | — |
| 4,995,224 | 209.61 MiB | 457.52 ms | 6,408.09 ms | 2,848.71 ms | **10.91 ms** | — | — |

#### Incremental editing & sustained execution

- **Single-edit latency (768×768 on multi-part helmet):** move object `0.005 ms` CPU + `1.97 ms` re-render; change color `0.017 ms` + `2.84 ms`; checkpoint rollback `0.023 ms`.
- **Sustained 60-cycle workload** (generate, texture, render, save/load, undo/redo, checkpoint create/delete): process working-set RAM moved from `400.46 MiB` to `400.90 MiB` (**+0.44 MiB** net drift after cache clear).

Full raw JSON and validation analysis are in [docs/validation/PERFORMANCE_RESULTS.md](docs/validation/PERFORMANCE_RESULTS.md).

</details>

## What it does

- **Geometry.** 21 parametric primitives, Bézier/Catmull-Rom/B-spline curves, RMF sweeps/lofts/revolves, half-edge editable topology, 12 non-destructive modifiers, Catmull-Clark & Loop subdivision, Taubin smoothing, SDF Dual Contouring, BSP/SDF CSG booleans, QEM decimation, and mesh validation/repair.
- **Rendering.** Native `wgpu` + WGSL headless PBR renderer (Cook-Torrance GGX, clearcoat, anisotropy, sheen, wrap-SSS, Fresnel glass), analytical IBL, PCF directional shadows, depth SSAO, HDR bloom/ACES/AgX tone mapping, MSAA/FXAA, stylised toon shading + outlines, Radiance `.hdr` output, and 9 diagnostic passes (wireframe `LineList`, world normals, depth, object/material ID, silhouette mask, AO).
- **Materials & textures.** 22 built-in presets (plus 41-material laboratory), 16 deterministic seamless procedural texture generators with Sobel height-to-normal, typed `MaterialGraph` with `naga`-validated WGSL codegen, UV unwrapping/packing, MikkTSpace-style tangents, and BVH high-to-low normal & AO baking.
- **Scene, I/O & commands.** Hierarchical scene graph with GPU instancing, transactional checkpoints + undo/redo, hardened glTF 2.0 / GLB / OBJ / STL / `.bscene.json` import/export, deterministic visual evaluation (windowed SSIM, Mask IoU, CIE Lab ΔE2000), and a structured JSON CLI.

<details>
<summary><b>Known limitations (Milestone I / I.5)</b></summary>

Bleshy is early and deliberately honest about what is not finished yet:

- **Artistic ceiling:** Pure procedural/parametric geometry scores well on hard-surface products and architecture, but does not yet approach sculpted character fidelity (see [docs/validation/ARTISTIC_QUALITY_REPORT.md](docs/validation/ARTISTIC_QUALITY_REPORT.md)).
- **Command surface gaps:** Curve sweeps, lofts, revolves, and SDF composite trees exist in `bleshy-geometry` but are not yet exposed as JSON `Command` variants in `bleshy-commands`.
- **Rendering approximations:** Reflections use analytical studio dome IBL (no HDRI PMREM cubemaps yet); only the primary directional light casts shadows; glass and SSS are real-time approximations; `MaterialGraph` executes via CPU texture baking rather than live per-graph GPU fragment pipelines.
- **Organic UVs & exact CSG:** Organic SDF meshes rely on angle-chart planar UVs (no conformal LSCM yet); exact BSP CSG is superlinear above 10k faces and falls back to voxel SDF.
- **Platform verification:** GPU rendering has been hardware-tested on Windows 11 + Vulkan (RTX 4060 Laptop). Linux Vulkan, Windows DX12, and macOS Metal are architecturally targeted via `wgpu` but not yet hardware-verified.

</details>

## Build from source

Requires [Rust](https://rustup.rs) 1.89+ (tested on 1.98.1). No C/C++ toolchain, Python, or Blender installation is required.

```bash
git clone https://github.com/yuno7777/bleshy.git
cd bleshy
cargo build --release -p bleshy-cli
```

Quick commands:

```bash
# Inspect hardware adapters, presets, and supported formats
./target/release/bleshy info

# Run the full Milestone I.5 stress test, 41-material lab, benchmarks, and HTML gallery
./target/release/bleshy validate-suite all --out out/validation

# Render any GLB / OBJ / STL / .bscene.json headlessly to PNG
./target/release/bleshy render model.glb -o preview.png --width 1280 --height 720
```

## Under the hood

<details>
<summary><b>Project layout (14 crates)</b></summary>

| Crate | Responsibility |
|---|---|
| `crates/bleshy-core` | Stable UUID handles, coordinate/color conventions, structured errors, resource budgets |
| `crates/bleshy-math` | `glam`-backed vectors/matrices/quaternions, transforms, rays, planes, CIE Lab / ΔE2000 |
| `crates/bleshy-spatial` | Binned-SAH `MeshBvh`, ray intersection, closest-point, k-NN, self-intersection, surface sampling |
| `crates/bleshy-mesh` | `EditableMesh`, half-edge topology, `RenderMesh`, QEM decimation, UV unwrapping/packing, tangents |
| `crates/bleshy-geometry` | 21 primitives, curves/sweeps/lofts, modeling ops, modifier stack, subdivision, SDFs, booleans, validation/repair |
| `crates/bleshy-material` | PBR & Toon materials, layered coloring, typed `MaterialGraph` + WGSL codegen, 22 starter presets |
| `crates/bleshy-texture` | Color-space-tagged textures, mipmaps, 16 procedural generators, BVH normal/AO baking, displacement |
| `crates/bleshy-scene` | Scene graph, dirty transform propagation, cameras, 16-light system, 6 lighting presets, checkpoints & undo/redo |
| `crates/bleshy-io` | Security-hardened glTF 2.0 / GLB, OBJ (`earcutr`), STL, and native `.bscene.json` import/export |
| `crates/bleshy-evaluation` | Windowed 8×8 SSIM, Mask IoU, difference heatmaps, K-Means++ CIE Lab palette analysis, agent telemetry |
| `crates/bleshy-render` | Headless `wgpu` + WGSL renderer (PBR, toon, outlines, shadows, SSAO, bloom, 9 diagnostic passes, `.hdr`) |
| `crates/bleshy-commands` | Structured JSON command engine, transactions, checkpoints, and token-efficient summaries |
| `crates/bleshy-testkit` | Reproducible procedural demo assets, 10 Milestone I.5 stress assets, and 41-material shading laboratory |
| `crates/bleshy-cli` | `bleshy` CLI (`info`, `exec`, `batch`, `inspect`, `validate`, `convert`, `render`, `demo`, `validate-suite`) |

</details>

<details>
<summary><b>Validation, tests and security</b></summary>

- **55 automated tests** across all 14 crates (`cargo test --workspace`), including 19-case geometry torture tests, `proptest` topological invariants, I/O security tests, and 2,000+ seeded adversarial fuzz inputs.
- **8 `cargo-fuzz` targets** in `fuzz/` covering GLB/glTF, OBJ, STL, native JSON, command JSON, validation, repair, and booleans.
- **11 Milestone I.5 audit & benchmark reports** in [docs/validation/](docs/validation/MILESTONE_II_READINESS.md), including an independent code audit, honest artistic scoring, and a `CONDITIONALLY READY` Milestone II gate decision.

</details>

## Status

Milestone I (Phases 1–4: research, geometry engine, headless GPU renderer, materials/textures) and Milestone I.5 (independent audit, 10-asset artistic stress test, 41-material lab, release scalability benchmarks, and targeted P0/P1 bug fixes) are complete. Milestone II (MCP server, curve/SDF command exposure, conformal UVs, HDRI PMREM IBL, and semantic modeling) has not started yet.

## Thanks

Built on the Rust graphics and geometry ecosystem: [wgpu](https://wgpu.rs), [naga](https://github.com/gfx-rs/wgpu/tree/trunk/naga), [glam](https://github.com/bitshifter/glam-rs), [rayon](https://github.com/rayon-rs/rayon), [earcutr](https://github.com/donbright/earcutr-rs), [gltf](https://github.com/gltf-rs/gltf), [image](https://github.com/image-rs/image), [serde](https://serde.rs), [proptest](https://github.com/proptest-rs/proptest) and [criterion](https://github.com/bheisler/criterion.rs).

## License

Apache-2.0, see [LICENSE](LICENSE).
