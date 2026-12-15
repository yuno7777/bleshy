# Bleshy Milestone II — Research, Licensing & Provenance Ledger

> **License Policy:** Bleshy is strictly **Apache-2.0**. No GPL/LGPL/AGPL code is copied, translated, vendored, linked, or closely reproduced. All algorithms below are independently derived from primary peer-reviewed literature, Khronos specifications, and permissive/public-domain principles.

## 1. Architectural & Algorithmic Research Ledger

| Topic | Primary Reference / Source | Accessed | License / IP Status | Adopted Design & Limitations |
|---|---|---|---|---|
| **Agent-native CAD MCP & DSL** | `wrong-nebula/sculta` (public README/overview only; **source never copied**) | 2026-12-16 | **GPL-3.0-or-later** (strictly clean-room — ideas only, zero code reuse) | Inspired compact 4-verb core MCP ergonomics (`discover`/`exec`/`inspect`/`transaction`/`render`/`export`), semantic selectors (no brittle vertex index hallucination), zero-GPU CPU preview rasterizer, and pipe-style declarative DSL compiled into `bleshy-commands`. |
| **Conformal UV Unwrapping (LSCM)** | Lévy, Petitjean, Ray & Maillot, *"Least Squares Conformal Maps for Automatic Texture Atlas Generation"*, SIGGRAPH 2002 | 2026-12-16 | Published mathematical formulation | Independently implemented in pure Rust (`bleshy-mesh/src/uv.rs`) using local 2D triangle frames, Cauchy-Riemann energy normal equations $\mathbf{A}^T\mathbf{A}\mathbf{x}=\mathbf{A}^T\mathbf{b}$ solved via sparse Conjugate Gradient with automatic extremal 2-vertex pinning per chart + conformal angular distortion metric. |
| **Texture Atlas Packing (MaxRects)** | Jukka Jylänki, *"A Thousand Ways to Pack the Bin — A Practical Approach to Two-Dimensional Rectangle Bin Packing"* (2010) | 2026-12-16 | Public domain algorithm | Independently implemented Best-Short-Side-Fit (BSSF) MaxRects packer with optional 90° island rotation and configurable mipmap pixel padding (`bleshy-mesh/src/uv.rs`), replacing the Milestone I shelf packer for higher atlas utilization. |
| **Sparse Narrow-Band Dual Contouring** | Ju, Losasso, Schaefer & Warren, *"Dual Contouring of Hermite Data"*, SIGGRAPH 2002 | 2026-12-16 | Published mathematical formulation | Upgraded `bleshy-geometry/src/sdf.rs` with hierarchical octree narrow-band culling (`|d(center)| > half_diagonal`), skipping empty interior/exterior sub-blocks before leaf QEF solve. Cuts SDF evaluations & memory by 4–12× on typical characters/creatures while preserving sharp Hermite features. |
| **BVH-Localized Boolean CSG** | Shewchuk robust geometric predicates (`robust` crate, MIT/Apache-2.0) + `bleshy-spatial::MeshBvh` | 2026-12-16 | Permissive (`robust` MIT/Apache-2.0) | Broad-phase `MeshBvh` overlap classification passes untouched non-overlapping faces directly to output via fast point-in-solid winding/ray parity and localizes BSP splitting strictly to triangles intersecting the opposing AABB/BVH overlap zone, with deterministic SDF fallback for degenerate coplanar inputs. |
| **Tile-Based Software Rasterization** | Standard Pineda half-space edge equations + perspective-correct barycentric interpolation (`rayon` parallel 32×32 tiles) | 2026-12-16 | Textbook algorithm | First-class zero-GPU `CpuRasterizer` in `bleshy-render/src/cpu_raster.rs` supporting depth, back-face culling, Cook-Torrance GGX PBR + Toon, bilinear textures, shadows, alpha blend, and all 9 diagnostic passes without ever initializing `wgpu`. |
| **Optional Neural 3D Evaluation** | TRELLIS (MIT), Hunyuan3D 2.0 (Tencent Community License — commercial restrictions), TripoSG (MIT) | 2026-12-16 | Mixed (MIT vs restricted) | Kept strictly optional/external via clean trait/worker boundary; zero model training or mandatory weights in Milestone II core. |

## 2. Reference Asset Licensing Policy & Manifest Rules

| Repository | Default License | Redistribution Rule in Bleshy |
|---|---|---|
| **Poly Haven** (`polyhaven.com`) | CC0 1.0 Universal | Permitted with zero restrictions; record URL, hash, and date in manifest. |
| **ambientCG** (`ambientcg.com`) | CC0 1.0 Universal | Permitted with zero restrictions; record URL, hash, and date in manifest. |
| **Khronos glTF-Sample-Assets** | Mixed (CC0 & CC-BY-4.0) | **Item-level verification mandatory.** Only CC0 or properly attributed CC-BY-4.0 items allowed; reject NC/ND/proprietary items. |
| **Original Bleshy Procedural Recipes** | Apache-2.0 (Bleshy) | Clearly labeled `origin: "procedural_generated"`, distinct from any `imported` or `adapted` reference assets. |

## 3. Baseline Reproduction Snapshot (HEAD `3a23a84`, 2026-12-16)
- **Repository:** `yuno7777/bleshy` (`isPrivate: true` verified via `gh repo view`).
- **Workspace tests:** `55 passed, 0 failed` across all 14 crates (`cargo test --workspace`).
- **Baseline release benchmarks (RTX 4060 Laptop / i7-13620H / Vulkan / Windows 11):**
  - 100k tris 1080p Standard PBR: `3.36 ms` (`9.3 ms` w/ PNG), 4K: `11.84 ms`.
  - 10,000 instances (720p Standard): `4.61 ms` (`3` draws) vs `196.73 ms` (`30,000` draws) non-instanced.
  - 10,000 BVH rays against 5M tris: `10.91 ms`.
  - Artistic average (10 assets): `64.5/100` (organic assets `52–56/100`); `05_sports_car` had 48 non-manifold / 96 degenerate tris.
