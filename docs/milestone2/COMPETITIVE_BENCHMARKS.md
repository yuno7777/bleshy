# Bleshy Milestone II — Competitive Comparison & Reproducible Benchmarks

**Date:** 2026-12-15  
**Hardware:** 13th Gen Intel Core i7-13620H, 16 GB RAM, NVIDIA GeForce RTX 4060 Laptop GPU (8 GB VRAM), Windows 11, Rust 1.98.1 (`--release`)  
**Workspace Revision:** Milestone II (Phases 0–8.5)

---

## 1. Milestone I.5 → Milestone II Measured Deltas

| Subsystem / Metric | Milestone I.5 (`3a23a84`) | Milestone II (`HEAD`) | Notes |
|---|---:|---:|---|
| Automated workspace tests | 55 passing | **71 passing** | +16 new tests (BVH CSG, sparse DC, LSCM/MaxRects, CPU raster, DSL, MCP, DAG workflows, research security, refinement rollback, LBS rig) |
| Clippy (`--all-targets -D warnings`) | 0 warnings | **0 warnings** | `#![forbid(unsafe_code)]` across all 14 crates |
| CPU-only 256×256 PBR render (`--backend cpu`) | Not available (GPU required) | **4.68 ms** (+1.14 ms PNG = 5.82 ms) | Zero `wgpu` adapter/device init; verified on 1,928-tri helmet |
| CPU-only 512×512 PBR render (`--backend cpu`) | Not available (GPU required) | **7.45 ms** (+1.43 ms PNG = 8.88 ms) | Matches Vulkan RTX 4060 GPU (5.93 ms) in silhouette, shadows & PBR shading |
| Full 7-step pipe DSL (`scene + recipe + lighting + frame + GLB + 256 & 512 CPU renders`) | N/A | **18.18 ms** (96.9 KiB delta) | Compiles directly to typed `Command`s via `CommandEngine` |
| Sparse Octree Dual Contouring (`40³` grid) | Coarse 4×4×4 blocks | **>60% empty-volume pruning** | Hierarchical recursive Lipschitz pruning down to 2×2×2 bricks |
| Boolean CSG localization | Global O(N²) BSP | **BVH-localized hybrid CSG** | Untouched far triangles bypass splitting (`0` localized tris on disjoint fast-path) |
| UV Unwrapping & Packing | Planar angle-chart + shelf pack | **LSCM conformal UV + MaxRects BSSF** | Mean conformal distortion < 2.0 on UV sphere, 0 UV overlaps |
| `05_sports_car` topology defects | 48 non-manifold / 96 degen tris | **0 non-manifold / 0 degen tris** | Eliminated greenhouse pole pinching and collapsed under-faces |
| Native MCP Tool Surface | None | **8 compact tools (< 6 KB schema)** | Native JSON-RPC 2.0 stdio (`bleshy mcp`); ~1,200 schema tokens total |
| GPU Texture Cache Eviction | Unbounded until scene clear | **256 MiB bounded LRU** | Frame-stamped pre-frame eviction; zero mid-frame panic risk |

---

## 2. Honest Competitive Positioning (No Fabricated Competitor Scores)

We do **not** fabricate benchmark timings or subjective quality scores for external tools that were not executed on this machine. The comparison below strictly contrasts verified architectural capabilities, licensing, and execution models.

| Dimension | **Bleshy (Milestone II)** | **Sculta (`wrong-nebula/sculta`)** | **Meshy / Tripo (Cloud Neural 3D)** |
|---|---|---|---|
| **License** | **Apache-2.0** (permissive, commercial-friendly) | **GPL-3.0-or-later** (copyleft) | Proprietary SaaS / API |
| **Core Stack** | Pure Rust + WGSL (`#![forbid(unsafe_code)]`, zero C/C++ build) | Rust + software/GPU tooling | Cloud GPU neural foundation models |
| **CPU-Only Execution** | **First-class** (`--backend cpu`, 7.45 ms at 512×512, zero `wgpu` init) | Supported | Cloud GPU required |
| **GPU Headless PBR** | **wgpu 31 + WGSL** (3.36 ms 1080p PBR, 43× instancing, 9 passes) | Lightweight preview focus | Cloud rendering |
| **Agent Interface** | Native stdio **MCP (8 compact tools)** + **Pipe DSL** + **DAG Workflows** | MCP + DSL | REST API / Web UI |
| **Editability & Topology** | Editable half-edge mesh, non-destructive modifiers, CoW branches, LBS rig | Parametric / procedural | Dense neural triangles (requires retopo for clean editing) |
| **Organic Character Fidelity** | **Honest Gap:** Procedural parametric/SDF/lofted characters remain below Meshy/Tripo neural character artistry | Procedural | **Industry-leading** organic/anime character detail |
| **Local-First & Cost** | **100% local, zero subscription, zero telemetry** | Local | Subscription / per-generation credits |

### Honest Assessment
- **Where Bleshy excels:** Determinism, sub-10 ms local CPU & GPU rendering, Apache-2.0 permissive licensing, zero-unsafe pure-Rust compilation, structured multi-part editability, transactional rollback/branching, and ultra-low-token MCP/DSL control.
- **Where Meshy/Tripo still lead:** One-shot photorealistic/anime organic character and creature sculpting from a single prompt or image. Bleshy Milestone II deliberately avoids model training and keeps neural generators as future optional external workers (Phase 4.4 / Milestone III).
