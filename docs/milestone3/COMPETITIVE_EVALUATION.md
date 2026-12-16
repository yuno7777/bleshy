# Bleshy Milestone III — Competitive Evaluation & Artistic Audit

**Date:** 2026-12-16  
**Hardware:** 13th Gen Intel Core i7-13620H, 16 GB RAM, NVIDIA GeForce RTX 4060 Laptop (8 GB VRAM), Windows 11, Rust 1.98.1 (`--release`)

---

## 1. Honest Shipped vs Partial vs Blocked Matrix

| Milestone III Track | Status | Evidence & Honest Scope |
|---|---|---|
| **0. Baseline Audit & Regression Fix** | **SHIPPED** | Independently reproduced 71/71 M2 tests, regenerated all 10 stress assets, caught & fixed 49 `NaN` vertices on `05_sports_car` greenhouse (`(v * PI).sin().max(0.0).powf(0.65)`). |
| **1. Sculpting, Retopo, Hair/Cloth, glTF Rig** | **SHIPPED** | 5 sculpt brushes (`Grab/Smooth/Inflate/Crease/Flatten`) + falloff + mask + X-symmetry + O(affected) undo; FFD Bezier lattice; curvature-aware adaptive subdivision; greedy feature-preserving quad-dominant retopology; parametric anatomical head (8 parts), 5-finger hand (6 parts), tapered hair clumps & cards, gravity-relaxed draped cloth panels; full glTF 2.0 `skins` (`JOINTS_0`/`WEIGHTS_0`/`inverseBindMatrices`) + `animations` round-trip verified with LBS deformation. |
| **2. Visual Intelligence (Tier 1/2/3)** | **SHIPPED (Local Tier 1+2 + Guarded Tier 3 Protocol)** | Real 96-dim local Tier 2 descriptor (2×2 HOG + spatial RGB + 8-sector silhouette) with FNV-1a content-hashed cache; opt-in `GuardedCriticAdapter` + structured JSON parser; defect-to-DSL correction mapper; plateau rollback guard. *Partial:* External live VLM HTTP call & external ONNX weights are opt-in and not executed against paid APIs or multi-GB downloads in CI. |
| **3. Agent Intelligence & Subprocess MCP** | **SHIPPED** | Parameterized pipe DSL (`param`/`$var` + `repair` stage), MCP workflow CRUD registry (`create/update/list/get/validate/run/delete`), revision-keyed `delta` & paginated `scene` inspect, and real OS subprocess stdio MCP test (`bleshy mcp`) verifying framing, `-32700` malformed recovery, and clean EOF shutdown. *Partial:* Multi-LLM live API pass@k benchmarks require external API credentials (not simulated). |
| **4. Optional Neural Worker IPC** | **SHIPPED (Protocol + Native GLB Refinement)** | Versioned JSON-RPC 2.0 subprocess IPC protocol (`NEURAL_PROTOCOL_VERSION = "1.0.0"`), audited license catalog (TRELLIS MIT, TripoSG MIT, Hunyuan3D flagged non-permissive), and `ingest_and_refine_neural_glb` (repair + QEM budget + LSCM UV + provenance). *Partial:* No multi-GB neural weights downloaded or executed locally. |
| **5. Research & Asset Intelligence** | **SHIPPED (Offline-Safe + Content Cache)** | HTTPS-only domain allowlist, SSRF guard, secret redaction, `[UNTRUSTED_EXTERNAL_DATA]` framing, `LicenseDisposition` classifier, and persistent content-addressed `ResearchCache`. *Partial:* Live external web fetch remains opt-in (`allow_network = false` default). |
| **6. Native Studio Foundation** | **SHIPPED** | `bleshy studio` (`StudioSession` + zero-dep `127.0.0.1` monochrome workbench) with CPU-first viewport (`RenderBackend::CpuOnly` default, zero `wgpu` init), orbit/pan/zoom, camera presets, shaded/wireframe/normals/depth modes, live DSL editor, hierarchy, undo/redo, and real RAM/render-ms telemetry. |
| **7. Rendering, CPU Normals & CI** | **SHIPPED (CPU Normals + 4/8 GB Budgets + Nightly Fuzz CI)** | Tangent-space normal mapping in `CpuRasterRenderer`, `ResourceBudgets::constrained_4gb()` & `constrained_8gb()`, and `.github/workflows/nightly-fuzz.yml` for nightly parser/torture fuzzing + private cross-platform artifacts. *Partial:* Runtime custom GPU `MaterialGraph` pipeline caching and equirectangular HDRI PMREM remain queued for Milestone IV. |

---

## 2. Honest Competitive Comparison (No Fabricated External Scores)

| Dimension | Bleshy (Milestone III) | Sculta (`wrong-nebula/sculta`) | Blender + MCP Bridge | Cloud Neural (Meshy / Tripo) |
|---|---|---|---|---|
| **License** | **Apache-2.0** (permissive) | GPL-3.0-or-later | GPL-2.0+ | Proprietary SaaS |
| **Core Footprint** | Pure Rust (`#![forbid(unsafe_code)]`), 0 C/C++ deps | Rust | ~1 GB C/C++/Python install | Cloud GPU API |
| **CPU-Only Headless** | **7.45 ms @ 512²** (zero `wgpu` init) + CPU normals | Supported | Slow startup / Cycles CPU | Unavailable locally |
| **GPU Headless PBR** | **3.36 ms @ 1080p** (100k tris), 9 diagnostic passes | Lightweight preview | Full Eevee / Cycles | Cloud only |
| **Agent Interface** | Native stdio MCP (8 tools, `<6 KB`), param pipe DSL, editable DAG workflows | MCP + DSL | Python scripting / addons | REST API |
| **Organic Character Artistry** | **Honest Gap:** Sculpt/FFD/hair/cloth/rig foundations shipped, but procedural characters still trail Blender manual sculpting & Meshy/Tripo neural one-shots (target 80+/100 not yet claimed) | Procedural | Industry-leading manual artistry | Industry-leading one-shot organic generation |
| **Editability & Rigging** | Editable meshes, FFD, QEM, LSCM UVs, glTF 2.0 skins & animations | Procedural | Full production rigging | Dense unrigged triangles (auto-rig add-on) |
