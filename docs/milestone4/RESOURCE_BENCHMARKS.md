# Bleshy Milestone IV: Hardware, Memory & Rendering Resource Benchmarks

## 1. Measured Hardware & Software Configuration

- **OS:** Windows 11 (x86-64)
- **CPU:** 13th Gen Intel Core i7-13620H
- **System RAM:** 16 GB
- **GPU:** NVIDIA GeForce RTX 4060 Laptop GPU (8 GB VRAM, Vulkan backend via `wgpu 31`)
- **Compiler:** `rustc 1.98.1` (`--release` profile, `#![forbid(unsafe_code)]` across all 14 crates)
- **Other Platforms:** Linux (Vulkan/CPU) and macOS (Metal/CPU) are targeted via `wgpu` + GitHub Actions CI workflows; hardware benchmarks below are Windows 11 verified only.

## 2. Full 20-Asset Release Suite Resource Profile (`out/milestone4/reports/assets_summary.json`)

| Metric (across all 20 assets at `1920×1080` High Vulkan) | Minimum | Median | Maximum |
|---|--:|--:|--:|
| **Asset Generation Time** | `1.3 ms` (`18_mecha_drone`) | `102.4 ms` | `1,261.9 ms` (`06_architecture`) |
| **1080p High Vulkan End-to-End Render** (incl. GPU wait + readback) | `23.6 ms` (`01_anime_bust`) | `71.2 ms` | `207.5 ms` (`06_architecture`) |
| **Process Working-Set RAM** | `219.6 MiB` | `222.8 MiB` | **`226.8 MiB`** (`09_natural_environment`, 205k tris) |
| **Unique Triangles** | `2,224` (`06`, `14`) | `13,094` | `43,476` (`02_full_body_character`) |
| **Effective Instanced Triangles** | `2,224` (`14`) | `15,692` | `205,172` (`09_natural_environment`) |

**Key Resource Finding:** Peak working-set RAM across the entire 20-asset suite — including 1080p HDR render targets, PCF shadow maps, 512px procedural textures, and GLB + native `.bscene.json` export — stayed strictly between **`219.6 MiB` and `226.8 MiB`**, comfortably inside both the `constrained_4gb()` (`4 GB` host RAM budget) and `constrained_8gb()` profiles!

## 3. Pure-Rust CPU-Only Backend Verification (`--backend cpu`, Zero `wgpu` Init)

Verified directly on Milestone IV native `.bscene.json` exports (`512×512`, `QualityPreset::Standard`, ray-cast PCF shadows + normal mapping + PBR/toon):

| Scene | Triangles | Texture Memory | CPU Prepare | Tile Rasterize | PNG Encode | Total End-to-End |
|---|--:|--:|--:|--:|--:|--:|
| `15_heldout_pagoda_shrine` | 3,160 | 2.50 MiB | 5.52 ms | 9.58 ms | 1.97 ms | **15.10 ms** |
| `03_advanced_helmet` | 15,304 | 4.00 MiB | 4.70 ms | 18.84 ms | 3.35 ms | **23.54 ms** |

## 4. Runtime `MaterialGraph` GPU Pipeline & HDRI IBL Overhead

- **Bounded GPU Pipeline Cache:** `HeadlessRenderer::graph_pipelines` caps runtime-compiled `MaterialGraph` pipelines at **32 cached entries**, preventing unbounded VRAM/shader-cache growth under untrusted agent graphs.
- **Equirectangular HDRI IBL:** Uses a 5-tap roughness-spread kernel on GPU (`pbr_main.wgsl`) and bilinear equirectangular lookup on CPU (`cpu_raster.rs`), verified in `runtime_material_graph_and_equirectangular_hdri_ibl_work_on_cpu_and_gpu` (`1.81s` total across all 5 render unit tests including GPU context creation).
- **Constrained Memory Profiles:** `ResourceBudgets::constrained_4gb()` and `ResourceBudgets::constrained_8gb()` enforce explicit caps on texture dimensions, triangle budgets, subdivision growth, SDF grid cells, and GPU texture cache LRU eviction (`256 MiB` default).
