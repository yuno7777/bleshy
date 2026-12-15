# Bleshy Milestone I.5 — Rendering Stress Test

## 1. Hardware & Backend Configuration

- **CPU:** 13th Gen Intel Core i7-13620H
- **GPU:** NVIDIA GeForce RTX 4060 Laptop GPU (8,188 MiB VRAM)
- **Graphics API Backend:** Vulkan (`wgpu` 31.0, NVIDIA driver `617.42`)
- **OS / RAM:** Windows 11 x86_64, 15.8 GB RAM
- **Build Profile:** `release` (`cargo build --release -p bleshy-cli`)

## 2. Critical Rendering Bugs Found & Fixed in Milestone I.5

1. **P0 Mid-Frame GPU Cache Eviction Panic (`crates/bleshy-render/src/renderer.rs`):** `ensure_gpu_mesh()` previously cleared `mesh_cache` when `len >= 512` *during* draw collection, causing `self.mesh_cache[mkey]` to panic on the 1,000-unique-mesh non-instanced benchmark. **Fixed:** moved stale-entry pruning to pre-frame retention of active scene IDs; added 600-unique-mesh regression test.
2. **P1 Inverted SSAO Depth Prepass (`depth1x_pass`):** Previously reused `shadow_pipeline` (`Face::Front` culling + depth bias). **Fixed:** dedicated `depth_prepass_pipeline` (`Face::Back`, zero bias).
3. **P1 Fake Crease Wireframe Pass:** Previously drew normal-derivative lines invisible on smooth spheres. **Fixed:** true `PrimitiveTopology::LineList` edge wireframe pipeline with cached `wire_ibuf`.
4. **P1 Missing Mipmap Chain & Emissive Texture Binding:** Upgraded GPU texture uploads to full linear-correct mipmap chains, cached offscreen render targets across frames, expanded light UBO from 8 → 16 lights, added `emissive_tex` binding 6, added Radiance `.hdr` export, and instrumented split CPU/GPU/readback/PNG timings.

## 3. Triangle Scalability at 1920×1080 (Standard Preset, Split Timings)

| Workload | Rendered Tris | Draw Calls | Cold Total | Warm Median | CPU Prep | GPU Wait | Readback | PNG Encode |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `10k_tris` | 9,800 | 3 | 62.82 ms | **15.10 ms** | 0.13 ms | 12.74 ms | 1.97 ms | 6.8 ms |
| `100k_tris` | 99,224 | 3 | 68.94 ms | **17.06 ms** | 0.31 ms | 15.17 ms | 1.58 ms | 11.1 ms |
| `500k_tris` | 499,848 | 3 | 72.47 ms | **14.37 ms** | 1.23 ms | 10.88 ms | 2.17 ms | 10.1 ms |
| `1M_tris` | 998,000 | 3 | 90.97 ms | **19.51 ms** | 2.35 ms | 14.66 ms | 2.53 ms | 8.2 ms |
| `5M_tris_instanced` | 4,961,200 | 3 | 46.71 ms | **24.27 ms** | 0.39 ms | 21.20 ms | 1.87 ms | 12.4 ms |
| `10M_tris_instanced` | 9,922,400 | 3 | 22.99 ms | **11.31 ms** | 0.31 ms | 9.24 ms | 1.85 ms | 6.8 ms |

## 4. Resolution × Quality Preset Matrix (100,000 Triangles, Warm Median)

| Resolution | Preset | Render Median | GPU Wait | Readback | PNG Encode | End-to-End w/ PNG |
|---|---|---:|---:|---:|---:|---:|
| 256×256 | Standard | **0.60 ms** | 0.33 ms | 0.02 ms | 0.9 ms | 1.5 ms |
| 512×512 | Standard | **0.95 ms** | 0.49 ms | 0.20 ms | 1.5 ms | 2.4 ms |
| 768×768 | Standard | **1.41 ms** | 0.67 ms | 0.46 ms | 2.3 ms | 3.8 ms |
| 1920×1080 | Preview | **3.02 ms** | 1.23 ms | 1.53 ms | 5.7 ms | 8.6 ms |
| 1920×1080 | Standard | **3.36 ms** | 1.51 ms | 1.59 ms | 6.0 ms | 9.3 ms |
| 1920×1080 | High | **3.37 ms** | 1.52 ms | 1.57 ms | 5.9 ms | 9.3 ms |
| 2560×1440 | Standard | **5.68 ms** | 2.48 ms | 2.88 ms | 9.4 ms | 15.0 ms |
| 3840×2160 (4K) | Preview | **10.78 ms** | 3.93 ms | 6.55 ms | 27.5 ms | 38.9 ms |
| 3840×2160 (4K) | Standard | **11.84 ms** | 5.06 ms | 6.42 ms | 23.8 ms | 35.4 ms |
| 3840×2160 (4K) | High | **11.76 ms** | 4.85 ms | 6.47 ms | 29.5 ms | 41.8 ms |

## 5. Remaining Visual & Architectural Limitations

1. **Analytical IBL Only:** Metallic/chrome reflections sample an analytical studio dome + light specular lobes rather than prefiltered equirectangular HDRI cubemaps (PMREM) or SSR.
2. **Single-Light Shadow Map:** Only the primary directional light writes to the PCF shadow map; point lights and spotlights (`06_architecture` lanterns, `10_cinematic_environment` corridor strips) do not cast shadows.
3. **Approximate Transparency:** Glass (`05_sports_car` canopy, `08_wristwatch` sapphire) uses alpha-blended Fresnel + clearcoat without refractive background distortion, caustics, or OIT sorting.
4. **Per-Draw Bind Group Allocation:** While meshes, textures, and offscreen targets are cached, per-draw instance buffers and material bind groups are still recreated each frame — visible in the 10,000 non-instanced draw benchmark (196.73 ms vs 4.61 ms instanced).
5. **Untested Platforms:** Only Windows 11 + Vulkan (RTX 4060 Laptop) was hardware-verified; DirectX 12, Linux Vulkan, and macOS Metal are compiled/architecturally supported via `wgpu` but remain untested on hardware.
