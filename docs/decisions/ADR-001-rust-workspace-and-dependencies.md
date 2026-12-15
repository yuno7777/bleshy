# ADR-001: Pure-Rust Modular Cargo Workspace & Dependency Discipline

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
Bleshy needs fast cold starts, cross-platform builds on Windows/Linux/macOS (x86-64 & ARM64), Apache-2.0 licensing, and strict isolation between CPU-only geometry logic and GPU rendering.

## Decision
1. Organize Bleshy into a 14-crate strictly acyclic Cargo workspace (`bleshy-core`, `bleshy-math`, `bleshy-spatial`, `bleshy-mesh`, `bleshy-geometry`, `bleshy-material`, `bleshy-texture`, `bleshy-scene`, `bleshy-io`, `bleshy-render`, `bleshy-evaluation`, `bleshy-commands`, `bleshy-testkit`, `bleshy-cli`).
2. Enforce **zero C/C++ build dependencies** in core crates (prefer pure-Rust crates: `glam`, `robust`, `earcutr`, `wgpu`, `naga`, `image`, `gltf`, `serde`, `rayon`).
3. Enforce `#![forbid(unsafe_code)]` across workspace crates.
4. Keep `bleshy-geometry`, `bleshy-mesh`, `bleshy-spatial`, `bleshy-material`, and `bleshy-scene` completely free of `wgpu` dependencies so headless CPU geometry tests compile and pass on GPU-less CI runners.

## Consequences
- Fast incremental compilation and clean dependency boundaries.
- Pure-Rust CSG/decimation/BVH/cache optimization require careful unit and property testing rather than delegating to C++ FFI libraries (`meshopt`, `manifold-cpp`).
- 100% Apache-2.0 compatible dependency graph.
