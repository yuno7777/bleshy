# Bleshy

**Bleshy** is an open-source, Apache-2.0 licensed, agent-native 3D creation, shading, and headless GPU rendering engine built in pure Rust and WGSL.

> **Current Milestone:** Milestone I — Engine Foundation (Phases 1–4)

## Architecture Highlights
- **100% Pure-Rust Core + WGSL Shaders:** Zero mandatory Python, Node.js, Blender, Unity, Unreal, or C/C++ build dependencies. `#![forbid(unsafe_code)]` across engine crates.
- **Agent-First Structured Interface:** Typed JSON commands (`bleshy-commands` / `bleshy` CLI), stable prefixed UUID identifiers, compact machine-readable summaries, copy-on-write transactions, undo/redo, named checkpoints, and actionable error codes designed for future MCP exposure.
- **Layered Geometry Engine:** 21 configurable primitives, curves/surfaces (RMF sweep, loft, revolve, extrude), editable polygon/half-edge modeling, 13 non-destructive modifiers, BSP + SDF CSG booleans, Lipschitz-pruned Dual Contouring & Marching Cubes SDF extraction, Catmull-Clark/Loop/Taubin subdivision & smoothing, binned SAH BVH spatial queries, QEM decimation, and structured topology validation & repair.
- **Native `wgpu` Headless GPU Renderer:** HDR Forward PBR (Cook-Torrance GGX, clearcoat, sheen, anisotropy, subsurface approximations), procedural/HDR IBL, PCF shadow mapping, SSAO, transparency, ACES/AgX/Reinhard tonemapping, bloom, MSAA/FXAA, stylised toon shading + outlines, contact sheets, and 9 uncontaminated diagnostic render passes (`FinalColor`, `UnlitBaseColor`, `Depth`, `WorldNormals`, `ObjectId`, `MaterialId`, `SilhouetteMask`, `Wireframe`, `AmbientOcclusion`).
- **Materials, Textures & Baking:** Decoupled material library with inheritance/instances, layered materials, typed `MaterialGraph` (CPU evaluator + validated WGSL codegen), deterministic procedural textures, UV unwrapping & MaxRects atlas packing, MikkTSpace-compatible tangents, BVH-accelerated normal/AO/albedo/height baking, 22 starter presets, and CIE Lab/Delta-E 2000 reference colour analysis.

## Quick Start

### Prerequisites
- **Rust:** Stable toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml) (`1.98.1` or newer).
- **GPU (for Phase 3/4 rendering):** DirectX 12 (Windows), Vulkan (Windows/Linux), or Metal (macOS) compatible adapter via `wgpu`. CPU-only geometry, material, IO, shader validation, and evaluation tests run without GPU hardware.

### Build & Test
```powershell
# Run formatting and lint checks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Run all tests (CPU + GPU headless tests when GPU is present)
cargo test --workspace

# Run Criterion benchmarks
cargo bench

# Inspect engine capabilities and GPU adapter
cargo run --release -p bleshy-cli -- info

# Run the complete 19-step Milestone I integration pipeline
cargo run --release -p bleshy-cli -- demo milestone1 --out out/milestone1
```

## Platform Verification Status
- **Verified on Hardware:** Windows 11 (`x86_64`, Intel Core i7-13620H, NVIDIA GeForce RTX 4060 Laptop GPU 8 GB VRAM, `rustc 1.98.1`).
- **CI-Configured (Not Locally Hardware-Verified):** Linux (`x86_64`/`ARM64`) and macOS (`ARM64`/`x86_64`). See [`docs/KNOWN_LIMITATIONS.md`](docs/KNOWN_LIMITATIONS.md).

## Documentation Map
- **Research:** [`docs/research/ecosystem-audit.md`](docs/research/ecosystem-audit.md) | [`docs/research/geometry-algorithms.md`](docs/research/geometry-algorithms.md) | [`docs/research/neural-generation.md`](docs/research/neural-generation.md) | [`docs/research/dependency-matrix.md`](docs/research/dependency-matrix.md)
- **Architecture:** [`docs/architecture/overview.md`](docs/architecture/overview.md) | [`docs/architecture/data-model.md`](docs/architecture/data-model.md) | [`docs/architecture/command-system.md`](docs/architecture/command-system.md) | [`docs/architecture/rendering.md`](docs/architecture/rendering.md) | [`docs/architecture/material-system.md`](docs/architecture/material-system.md)
- **ADRs:** [`docs/decisions/`](docs/decisions/)
- **Benchmarks & Tracking:** [`docs/benchmarks/methodology.md`](docs/benchmarks/methodology.md) | [`docs/benchmarks/RESULTS.md`](docs/benchmarks/RESULTS.md) | [`docs/PROGRESS.md`](docs/PROGRESS.md) | [`docs/KNOWN_LIMITATIONS.md`](docs/KNOWN_LIMITATIONS.md)
- **Agent Skills:** [`skills/`](skills/)

## License
Licensed under the [Apache License, Version 2.0](LICENSE).
