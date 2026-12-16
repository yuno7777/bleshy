# Bleshy Milestone III — Phase 0 Baseline Audit

**Date:** 2026-12-16  
**Hardware:** 13th Gen Intel Core i7-13620H, 16 GB RAM, NVIDIA GeForce RTX 4060 Laptop (8 GB VRAM), Windows 11, Rust 1.98.1 (`--release`)  
**Audited Baseline Commit:** `bd29998` (Milestone II)

---

## 1. Independent Verification of Reported Milestone II Claims

| Reported Claim | Verification Status | Measured Result |
|---|---|---|
| 71 passing tests across 14 crates | **VERIFIED** | `cargo test --workspace --release`: **71 passed, 0 failed** |
| `#![forbid(unsafe_code)]` workspace-wide | **VERIFIED** | Enforced in root `Cargo.toml` `[workspace.lints.rust]` and all 14 crates |
| CPU-only `512²` render without `wgpu` init | **VERIFIED** | `cpu_only_backend_renders_all_passes_without_gpu_init` passes; `7.45 ms` @ 512² on 1,928-tri helmet |
| `05_sports_car` topology fix from M2 | **REGRESSION FOUND & FIXED** | Initial M3 baseline re-run revealed `cabin_greenhouse_glass` still had 49 `NaN` vertices (`(1.0 * PI).sin()` is `-8.74e-8` in `f32`, so `.powf(0.65)` produced `NaN`), causing 96 degenerate tris & 48 non-manifold edges. Fixed with `.max(0.0).powf(0.65)`. |
| Organic character visual quality (`01_anime_bust`) | **HONEST GAP CONFIRMED** | Visual inspection of `out/m3_baseline/assets/01_anime_bust/hero.png` shows washed-out flat toon skin, obscured eye iris readability, and jagged flat hair strips — directly motivating Milestone III Phase 1 (sculpting brushes, adaptive subdiv, hair clumps/cards, cloth drape, anatomical components). |

---

## 2. Baseline 10-Asset Metrics (Pre-Phase-1)

| Asset | Valid (Post-NaN Fix) | Unique Tris | Non-Manifold | Degenerate | Gen (ms) | Hero 1080p GPU (ms) |
|---|---|---:|---:|---:|---:|---:|
| `01_anime_bust` | Yes | 35,198 | 0 | 0 | 35.1 | 25.4 |
| `02_full_body_character` | Yes | 38,308 | 0 | 0 | 51.7 | 27.8 |
| `03_advanced_helmet` | Yes | 12,404 | 0 | 0 | 114.8 | 60.2 |
| `04_mechanical_robot` | Yes | 12,768 | 0 | 0 | 59.6 | 53.8 |
| `05_sports_car` | **Fixed** (was 49 NaN) | 26,228 | 0 | 0 | 96.5 | 55.5 |
| `06_architecture` | Yes | 2,224 | 0 | 0 | 1,228.4 | 152.3 |
| `07_organic_creature` | Yes | 26,378 | 0 | 0 | 1,220.8 | 90.8 |
| `08_wristwatch` | Yes | 7,052 | 0 | 0 | 940.3 | 127.1 |
| `09_natural_environment` | Yes | 17,672 | 0 | 0 | 1,237.8 | 174.0 |
| `10_cinematic_environment` | Yes | 2,276 | 0 | 0 | 439.3 | 114.9 |

---

## 3. Milestone III Priorities Identified from Audit

1. **Organic & Artistic Modelling (Phase 1):** Add real sculpting brushes (grab, smooth, inflate, crease, flatten + mask/falloff/symmetry + FFD lattice), curvature-aware adaptive subdivision & quad-dominant retopology, anatomical character components (head/jaw/nose/lips/eyelids/ears/hands/fingers), layered hair clumps/cards & cloth panels/drape, and full glTF 2.0 skeleton/skin/animation round-trip.
2. **Real Visual Intelligence (Phase 2):** Upgrade Tier 2 from a trait stub into a real local visual feature/descriptor & ONNX-ready evaluator with content-hashed caching, plus an optional opt-in provider-neutral HTTP multimodal critic (Tier 3) and defect-to-DSL auto-correction loop.
3. **Real Agent & MCP Ergonomics (Phase 3):** Extend DSL with variables/selectors/compound ops/bounded repair, add editable MCP workflow CRUD + durable state, and test real subprocess stdio MCP framing, EOF, cancellation, and concurrency.
4. **Optional Neural Worker & Live Research (Phases 4–5):** Versioned isolated subprocess neural worker protocol + real opt-in HTTPS research/asset retrieval with SSRF/redirect/size guards and persistent content-addressed cache.
5. **Native Studio & Rendering Polish (Phases 6–7):** Minimal pure-Rust desktop shell with CPU-first viewport, runtime `MaterialGraph` GPU pipelines, HDRI equirectangular import, CPU normal mapping, and 4 GB / 8 GB constrained CPU profiles.
