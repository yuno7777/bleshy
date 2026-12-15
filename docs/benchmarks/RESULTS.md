# Bleshy Benchmark Results — Milestone I

> **Policy (Section 3.9):** Every figure below is directly measured on local hardware from the compiled `release` / `bench` binaries. Nothing is extrapolated or fabricated.

## 1. Reference Hardware & Software Profile

- **OS:** Microsoft Windows 11 Home (`10.0.26300`, `x86_64`)
- **CPU:** 13th Gen Intel Core i7-13620H (10 cores / 16 threads)
- **System RAM:** 16 GB (15.8 GB usable)
- **GPU:** NVIDIA GeForce RTX 4060 Laptop GPU (8,188 MiB VRAM, Driver `617.42`)
- **Graphics Backend:** `wgpu 31.0.1` — `Vulkan` (also detected: `Dx12`, `Gl`, CPU `Microsoft Basic Render Driver`)
- **Rust Toolchain:** `rustc 1.98.1` (`stable-x86_64-pc-windows-msvc`)
- **Crate Version:** `bleshy 0.1.0` (Milestone I, Phases 1–4)
- **Unverified Platforms:** Linux (`Vulkan`) and macOS (`Metal`) are configured in `.github/workflows/ci.yml` but have **not** been hardware-benchmarked in this session.

---

## 2. Criterion Micro-Benchmarks (`--quick`, release profile)

Commands:
```powershell
cargo bench -p bleshy-math --bench math_bench -- --quick
cargo bench -p bleshy-geometry --bench geometry_bench -- --quick
```

| Crate | Benchmark | Lower Bound | Median | Upper Bound |
|---|---|---|---|---|
| `bleshy-math` | `ray_triangle_intersect` | `47.27 ns` | **`47.71 ns`** | `47.82 ns` |
| `bleshy-math` | `closest_point_triangle` | `26.91 ns` | **`27.05 ns`** | `27.60 ns` |
| `bleshy-math` | `ciede2000` | `325.46 ns` | **`325.56 ns`** | `325.98 ns` |
| `bleshy-geometry` | `primitive_icosphere_subdiv3` (1,280 tris) | `708.07 µs` | **`710.65 µs`** | `711.30 µs` |
| `bleshy-geometry` | `bvh_build_1280_tris` (binned SAH) | `466.09 µs` | **`470.24 µs`** | `486.86 µs` |
| `bleshy-geometry` | `qem_decimate_1280_to_300` (`f64` QEM) | `2.78 ms` | **`2.84 ms`** | `2.86 ms` |
| `bleshy-geometry` | `sdf_dual_contouring_24_cubed` (QEF extraction) | `6.19 ms` | **`6.30 ms`** | `6.33 ms` |

---

## 3. Phase 2 Geometry Demonstration Benchmarks (`bleshy demo phase2`)

Command: `.\target\release\bleshy.exe demo phase2 --out out\phase2`

| Asset | Objects | Vertices | Triangles | Generation Time | Exported GLB |
|---|---:|---:|---:|---:|---|
| `mechanical_enclosure` | 10 | 3,534 | 1,882 | `8.94 ms` | `out/phase2/mechanical_enclosure.glb` |
| `scifi_helmet` | 8 | 1,591 | 1,968 | `0.72 ms` | `out/phase2/scifi_helmet.glb` |
| `modern_armchair` | 9 | 2,252 | 3,368 | `13.41 ms` | `out/phase2/modern_armchair.glb` |
| `architectural_archway` | 9 | 836 | 576 | `0.45 ms` | `out/phase2/architectural_archway.glb` |
| `decorative_structure` | 4 | 2,080 | 2,960 | `2.92 ms` | `out/phase2/decorative_structure.glb` |
| `organic_sdf_vessel` (Dual Contouring) | 2 | 3,718 | 7,196 | `65.58 ms` | `out/phase2/organic_sdf_vessel.glb` |
| `character_bust_exploratory`* | 24 | 4,073 | 6,660 | `2.50 ms` | `out/phase2/character_bust_exploratory.glb` |

\* Exploratory multi-component procedural geometry demo — not a neural character generator.

---

## 4. Phase 3 GPU Rendering Benchmarks (`bleshy demo phase3`)

Command: `.\target\release\bleshy.exe demo phase3 --out out\phase3`
- **GPU Adapter Cold-Start (Vulkan device + pipelines):** `428 ms`
- **Quality Preset:** `standard` (4x MSAA, 2048² PCF shadow map, depth SSAO, HDR bloom, ACES tonemapping)

| Render | Resolution | Instances | Triangles | Draw Calls | Texture Memory | GPU Render Time |
|---|---|---:|---:|---:|---:|---:|
| `pbr_calibration_and_glass` | 768×768 | 6 | 6,768 | 11 | `0 B` | **`7.64 ms`** |
| `mechanical_enclosure_shadows` | 768×768 | 10 | 1,882 | 20 | `256 KiB` | **`3.33 ms`** |
| `scifi_helmet_cinematic` | 768×768 | 8 | 1,968 | 16 | `256 KiB` | **`2.63 ms`** |
| `instanced_stress_100` (instancing) | 768×768 | 101 | 30,048 | **4** | `256 KiB` | **`2.40 ms`** |
| `stylised_toon_bust` (toon + outlines) | 768×768 | 24 | 6,660 | 67 | `256 KiB` | **`3.01 ms`** |
| `bust_turnaround` (6 views + 3×2 contact sheet) | 6 × 512×512 | 24 | 6,660 | 48 / view | `256 KiB` | **`36.69 ms` total** (`1.61–2.51 ms` / view) |

---

## 5. Phase 4 Material, Procedural Texture & Baking Benchmarks (`bleshy demo phase4`)

Command: `.\target\release\bleshy.exe demo phase4 --out out\phase4`
- **GPU Adapter Cold-Start:** `440 ms`
- **High-to-Low Tangent-Space Normal Bake (512×512, 4 px dilation padding):**
  - Covered texels: `115,412` (`44.03%` UV atlas coverage)
  - Missed projection rays: **`0`**

| Demonstration | Resolution | Triangles | Draw Calls | Texture Memory | Render Time |
|---|---|---:|---:|---:|---:|
| `material_library_22_presets` (22 presets) | 768×768 | 15,888 | 48 | `0 B` | **`7.19 ms`** |
| `fabric_wood_armchair` (woven fabric + wood grain) | 768×768 | 3,368 | 18 | `512 KiB` | **`3.41 ms`** |
| `architectural_archway` (limestone + brick) | 768×768 | 576 | 18 | `512 KiB` | **`3.41 ms`** |
| `decorative_gold_lattice` (radial array gold) | 768×768 | 2,960 | 8 | `512 KiB` | **`2.56 ms`** |
| `organic_sdf_ceramic_vessel` (marble SDF ceramic) | 768×768 | 7,196 | 4 | `512 KiB` | **`3.26 ms`** |
| `high_to_low_normal_baked_orb` (368-tri low-poly) | 768×768 | 368 | 4 | `2.50 MiB` | **`3.31 ms`** |

---

## 6. Milestone I 19-Step End-to-End Integration Pipeline (`bleshy demo milestone1`)

Command: `.\target\release\bleshy.exe demo milestone1 --out out\milestone1`

### Agent & Execution Telemetry

| Metric | Measured Value |
|---|---|
| Commands executed | `36` (`0` failed, `1` corrective checkpoint rollback) |
| Total end-to-end wall time (incl. cold GPU init + I/O) | **`875.44 ms`** |
| Total serialized command JSON payload | `5,101 bytes` (~1,275 input tokens) |
| Total structured response JSON payload | `21,269 bytes` (~5,318 output tokens) |
| Estimated total req + resp tokens | **`6,593 tokens`** |
| Polygon optimization (Step 5 QEM decimation) | `1,200 -> 900 tris` (`0.996 ms`) |
| Procedural texture generation (`SurfaceScratches` 512²) | `71.62 ms` |
| Material PBR map baking (512², 30.1% coverage) | `51.71 ms` |
| Baseline 768×768 4x MSAA PBR render (warm / cold) | `2.3–2.6 ms` warm / `13.0 ms` first frame (`477 ms` incl. GPU init) |
| 6-view turnaround + contact sheet (512×512) | `24.56 ms` (`23.8 ms` GPU) |
| Diagnostic passes (WorldNormals, Depth, ObjectId, SilhouetteMask, Wireframe — 512²) | `1.0–1.4 ms` GPU each |
| Incremental material color edit (`#B52B37`) | `0.007 ms` (no mesh rebuild) |
| Checkpoint rollback verification (baseline vs restored PNG) | **`RMSE = 0.0`**, **`SSIM = 1.0`** (bit-exact recovery) |
| Visual comparison (modified crimson vs blue-grey baseline) | `SSIM = 0.861`, `Silhouette IoU = 0.999`, `RMSE = 0.1500`, `PSNR = 16.48 dB` |
| Regional CIE Lab / Delta-E 2000 analysis (`chassis`) | `Delta-E 2000 = 3.22`, `Delta L* = +4.5`, suggested `["adjust_base_color"]` |

---

## 7. Automated Test Suite Summary (`cargo test --workspace`)

- **Total Tests Executed:** `29` passed, `0` failed, `0` ignored across all 14 workspace crates.
- **Static & Lint Checks:** `cargo fmt --all -- --check` (pass), `cargo clippy --workspace --all-targets -- -D warnings` (pass), `cargo doc --workspace --no-deps` (pass, 0 warnings).
- **Security & Dependency Audit:** `cargo audit` scanned `Cargo.lock` (267 dependencies against 1,650 RustSec advisories) — **0 vulnerabilities**.
- **Unsafe Code:** `#![forbid(unsafe_code)]` enforced on all 14 workspace crates.
