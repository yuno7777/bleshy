# Bleshy Milestone II — Execution Task Ledger

| Phase | Track | Status | Commit | Key Verification |
|---|---|---|---|---|
| **0–1** | Discovery, Sculta GPL clean-room research, LSCM/MaxRects/DC/CC0 provenance | **DONE** | `b8baed9` | `docs/milestone2/RESEARCH_AND_PROVENANCE.md` |
| **4.5A** | BVH-localized CSG, sparse octree DC, LSCM + MaxRects UV, semantic selectors, spatial reasoning, revision certificates, QEM open-seam guard, `05_sports_car` fix, CoW branches + `SceneDelta` | **DONE** | `b8baed9` | 6/6 `phase45a_hardening` tests + 11/11 torture tests |
| **4.5B** | Pure-Rust multithreaded 32×32 CPU tile rasterizer (`cpu_raster.rs`), `UnifiedRenderer` (`Auto/Gpu/CpuOnly`), CLI `--backend` | **DONE** | `f65ad12` | `cpu_only_backend_renders_all_passes_without_gpu_init`; 7.45 ms @ 512×512 CPU |
| **5** | 8 parametric recipes, typed pipe-style DSL (`dsl.rs`), retrievable versioned skill index (`skills.rs`), extended curve/UV/LOD/material commands | **DONE** | `d8cc14c` | 3/3 `phase5_dsl_recipes` tests; 18.18 ms 7-step DSL end-to-end |
| **6** | Native JSON-RPC 2.0 stdio MCP server (`bleshy mcp`, 8 compact tools), declarative DAG workflow engine (`workflow.rs`), offline-safe research/provenance module (`research.rs`) | **DONE** | `dcf71cb` | 3/3 `phase6_mcp_workflows_research` tests (< 6 KB schema) |
| **7** | Closed-loop visual intelligence (`refinement.rs`): Tier 1 deterministic + Tier 2/3 trait hooks, reference & text-spec goals, checkpoint acceptance/rollback, unobserved-view warnings | **DONE** | `b7adb66` | 3/3 `bleshy-evaluation` tests |
| **8** | Rig-ready skeleton + LBS deformation (`rig.rs`), 256 MiB bounded LRU GPU texture cache, anime bust facial detail upgrade | **DONE** | `1d8cf82` | `humanoid_rig_validation_and_lbs_elbow_bend_deformation`, 7/7 `bleshy-render` tests |
| **8.5** | Release build & 71/71 release tests, CPU vs GPU release benchmarks & visual QA (fixed GLB `material_slots` on CPU), CI update, competitive & readiness reports, README update | **DONE** | *(final commit)* | 71/71 release tests, 0 clippy warnings, repo remains private |
