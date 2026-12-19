# Bleshy Milestone II — Release Readiness Gate

**Decision:** **READY FOR OWNER REVIEW & PRIVATE TAG** (Repository remains **PRIVATE** at `yuno7777/bleshy` — no public visibility change or automated release performed).

---

## 1. Gate Verification Checklist

| Gate Criterion | Status | Evidence |
|---|---|---|
| Clean-room Apache-2.0 provenance (zero GPL code copied/linked) | **PASS** | `docs/milestone2/RESEARCH_AND_PROVENANCE.md`; zero GPL dependencies in `Cargo.lock` |
| Pure-Rust `#![forbid(unsafe_code)]` across all 14 workspace crates | **PASS** | Enforced at crate root across all 14 crates |
| `cargo fmt --all -- --check` | **PASS** | Verified clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** | 0 warnings across all 14 crates and all integration test targets |
| `cargo test --workspace --release` | **PASS** | **71/71 tests passing**, 0 failures, 0 ignored |
| Explicit `CpuOnly` backend NEVER initializes `wgpu` | **PASS** | `UnifiedRenderer::new(RenderBackend::CpuOnly, ...)` constructs `CpuRasterRenderer` directly; verified by `cpu_only_backend_renders_all_passes_without_gpu_init` + CLI `--backend cpu` |
| CPU vs GPU visual parity verified on actual rendered PNGs | **PASS** | Visually inspected `m2_helmet_cpu_512_cli.png` (7.45 ms) vs `m2_helmet_gpu_512_cli.png` (5.93 ms); caught & fixed GLB `material_slots` fallback on CPU |
| Native JSON-RPC 2.0 stdio MCP server (`bleshy mcp`) end-to-end tested | **PASS** | `mcp_end_to_end_jsonrpc_session_and_compact_schema_footprint` passes (< 6 KB tool schema for 8 tools) |
| Offline-by-default research security (HTTPS-only, allowlist, SSRF guard, secret redaction) | **PASS** | `research_security_allowlist_and_secret_redaction` passes |
| Closed-loop visual refinement accepts improvements & rolls back regressions | **PASS** | `refinement_loop_accepts_improvements_and_rolls_back_regressions` & `text_design_spec_refinement_works_without_reference_image` pass |
| Rig-ready skeleton validation & LBS deformation | **PASS** | `humanoid_rig_validation_and_lbs_elbow_bend_deformation` passes |
| Repository privacy preserved | **PASS** | `yuno7777/bleshy` remains `isPrivate: true`; committed strictly under `yuno7777` |

---

## 2. Known Remaining Limitations (Honest Disclosure)

1. **Cross-platform runtime verification:** Windows 11 (x86-64, Vulkan RTX 4060 + pure-Rust CPU) is verified locally. Linux and macOS CI workflows are configured in `.github/workflows/ci.yml` (including GPU-independent CPU rasterizer tests), but local bare-metal Linux/macOS GPU validation has not yet been executed on this workstation.
2. **CPU Rasterizer Feature Parity:** `CpuRasterRenderer` supports PBR GGX, Toon, directional PCF shadows, bilinear base-color textures, alpha mask/blend, and all 9 diagnostic passes. Screen-space SSAO, bloom, and clearcoat/anisotropy extensions remain GPU-only (`wgpu`) for now.
3. **GPU `MaterialGraph` Runtime Compilation:** `MaterialGraph::compile_wgsl` generates validated WGSL (verified via `naga`), while runtime per-material custom GPU shader pipeline caching is queued for Milestone III alongside HDRI equirectangular PMREM cubemap baking.
4. **Organic Character Artistry:** Procedural/parametric characters (`01_anime_bust`, `02_full_body_character`, `07_organic_creature`) improved with eyelid folds and rig/LBS readiness, but still do not rival pretrained neural 3D generators (Meshy/Tripo) for one-shot organic character detail.
