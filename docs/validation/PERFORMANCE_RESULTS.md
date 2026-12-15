# Bleshy Milestone I.5 — Release Performance & Scalability Results

> **Test Machine (Detected Automatically):** 13th Gen Intel Core i7-13620H · 15.8 GB System RAM · NVIDIA GeForce RTX 4060 Laptop GPU (8,188 MiB VRAM) · Vulkan (`wgpu` 31.0, NVIDIA driver `617.42`) · Windows 11 x86_64 · `release` profile.
> **Raw Data:** `out/validation/benchmarks/benchmarks_full.json`.

## 1. Instancing Scalability (Section 8.3 — 1280×720 Standard)

| Instances | Instanced Draws | Instanced Median | Non-Instanced Draws | Non-Instanced Median | Speedup |
|---:|---:|---:|---:|---:|---:|
| 100 | 3 | **1.60 ms** | 300 | 2.50 ms | 1.6× |
| 1,000 | 3 | **1.96 ms** | 3,000 | 15.91 ms | **8.1×** |
| 10,000 | 3 | **4.61 ms** | 30,000 | 196.73 ms | **42.7×** |
| 50,000 | 3 | **24.88 ms** | Skipped (budget) | — | — |

## 2. Texture Scalability (Section 8.4 — 512² → 8192²)

| Resolution | Default Budget Allowed | GPU Mipmapped | Procedural Gen (med) | Material Bake (med) | Cold Upload + Render | Warm Cached Render (med) |
|---|---:|---:|---:|---:|---:|---:|
| 512×512 | Yes | 1.3 MiB | 31.73 ms | 26.8 ms | 22.56 ms | **2.51 ms** |
| 1024×1024 | Yes | 5.3 MiB | 120.12 ms | 109.1 ms | 80.86 ms | **3.10 ms** |
| 2048×2048 | Yes | 21.3 MiB | 471.48 ms | 406.9 ms | 302.21 ms | **4.71 ms** |
| 4096×4096 | Yes | 85.3 MiB | 1,879.71 ms | — | 1,200.32 ms | **4.76 ms** |
| 8192×8192 | No (requires override) | 341.3 MiB | 7,890.86 ms | — | 6,543.50 ms | **2.19 ms** |

## 3. Incremental Editing Latency (Section 8.5 — 768×768 Standard on `03_advanced_helmet`)

| Isolated Single Edit | CPU Edit Latency | Re-Render Latency | GPU Mesh Cache Preserved |
|---|---:|---:|---:|
| `move_one_object` | **0.005 ms** | **1.97 ms** | Yes |
| `change_object_color` | **0.017 ms** | **2.84 ms** | Yes |
| `change_material_roughness` | **0.012 ms** | **3.36 ms** | Yes |
| `update_one_modifier` | **0.007 ms** | **2.78 ms** | Re-uploaded modified mesh only |
| `edit_small_geometry_region` (20 verts) | **0.025 ms** | **3.02 ms** | Re-uploaded modified mesh only |
| `change_one_light` | **0.000 ms** | **3.23 ms** | Yes |
| `change_camera_position` | **0.001 ms** | **4.13 ms** | Yes |
| `checkpoint_rollback` | **0.023 ms** | — | — |

## 4. Sustained 60-Cycle Workload (Section 8.6)

60 consecutive cycles of `CreateScene → CreatePrimitive → ApplyProceduralTexture → CreateCheckpoint → AdjustPbr → Undo → Redo → DeleteCheckpoint → Save/Load Native JSON → Render 512×512`:

| Cycle | Cycle Time | Process RAM (WorkingSet64) | GPU VRAM Used (`nvidia-smi`) | GPU Mesh Cache | GPU Tex Cache |
|---:|---:|---:|---:|---:|---:|
| Start | — | 400.46 MiB | — | 0 MiB | 0 MiB |
| 10 | 213.6 ms | 407.73 MiB | 1,060 MiB | 0.33 MiB | 6.67 MiB |
| 20 | 303.1 ms | 407.75 MiB | 1,045 MiB | 0.66 MiB | 13.33 MiB |
| 30 | 161.3 ms | 407.75 MiB | 1,050 MiB | 0.99 MiB | 20.00 MiB |
| 40 | 155.1 ms | 407.75 MiB | 1,052 MiB | 1.32 MiB | 26.67 MiB |
| 50 | 138.3 ms | 407.81 MiB | 1,056 MiB | 1.64 MiB | 33.33 MiB |
| 60 | 158.8 ms | **407.82 MiB** | 1,099 MiB | 1.97 MiB | 40.00 MiB |
| Post-Clear | — | **400.90 MiB** (+0.44 MiB net) | — | **0 MiB** | **0 MiB** |

**Finding:** Host CPU RAM remained completely flat (+0.44 MiB net drift over 60 full cycles). However, `tex_cache` retained textures from prior disposed scenes until `max_scene_texture_bytes` (1 GiB) or `clear_caches()` was called — adding an LRU byte eviction policy (e.g. 256 MiB soft cap) is tracked as P2.
