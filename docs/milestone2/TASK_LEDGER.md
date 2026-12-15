# Bleshy Milestone II — Living Task Ledger

| Phase | Workstream | Status | Evidence / Verification Target |
|---|---|---|---|
| **0–1** | Baseline reproduction, privacy check, Sculta/LSCM/MaxRects/CC0 provenance research | **Done** | HEAD `3a23a84`, `isPrivate: true`, 55/55 tests, `RESEARCH_AND_PROVENANCE.md` |
| **4.5A** | BVH-localized booleans, semantic selectors, spatial reasoning, incremental certificates, QEM open-seam guard, `05_sports_car` repair, sparse octree SDF, LSCM UV + MaxRects, scene branching & deltas | **In Progress** | Unit/torture/property tests + BSP-vs-BVH & dense-vs-sparse SDF benchmarks |
| **4.5B** | Pure-Rust multithreaded CPU tile-based software rasterizer + unified `RenderBackend` (`Auto`/`Gpu`/`CpuOnly`) | **Pending** | Explicit `CpuOnly` test proving zero `wgpu` init + CPU benchmark suite |
| **5** | Curve/Sweep/Loft/Revolve/SDF commands, compound materials, parametric recipes, typed pipe DSL, versioned skill library | **Pending** | DSL parser/compiler tests, recipe generation tests, skill retrieval tests |
| **6** | Native JSON-RPC 2.0 MCP server (`bleshy mcp`), declarative DAG workflow engine, offline-safe research tool | **Pending** | End-to-end MCP stdio integration tests + workflow DAG/loop/retry/rollback tests |
| **7** | Closed-loop visual intelligence (`RefinementLoop` Tier 1 + optional Tier 2/3 hooks, Fast/Balanced/High profiles, best-candidate rollback) | **Pending** | Automated reference & text-spec refinement tests (CPU-only + GPU) |
| **8** | Upgraded organic/character assets, rig/skeleton/skinning validation, HDRI equirectangular IBL, GPU MaterialGraph pipelines, bind-group pooling, bounded LRU texture cache | **Pending** | Re-rendered gallery, visual inspection, rigging deformation test, GPU/CPU benchmarks |
| **8.5** | Expanded evaluation + held-out tests, honest Sculta/Meshy comparison, cross-platform CI, final README & Release Readiness Gate | **Pending** | `cargo fmt/clippy/test`, updated gallery, `RELEASE_READINESS_GATE.md` |
