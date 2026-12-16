# Bleshy Milestone III — Release Readiness Gate

**Decision:** **READY FOR OWNER REVIEW (PRIVATE REPOSITORY)** — Repository `yuno7777/bleshy` remains **PRIVATE** (`isPrivate: true`). No public release or visibility change has been performed.

---

## 1. Automated Verification Summary

- **Release Test Suite:** `cargo test --workspace --release` — **81 passing, 0 failed, 0 ignored** (up from 55 in M1.5 and 71 in M2).
- **Clippy & Formatting:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings) & `cargo fmt --all -- --check` (clean).
- **Safety Policy:** `#![forbid(unsafe_code)]` verified across all 14 workspace crates.
- **License & Clean-Room Compliance:** Apache-2.0 throughout; zero GPL code copied, translated, vendored, or linked.
- **Real Subprocess Stdio MCP:** Verified via `real_subprocess_stdio_mcp_framing_malformed_recovery_workflows_and_eof` spawning actual `bleshy mcp` binary over OS stdin/stdout pipes.
- **CPU-Only First-Class:** Verified via `cpu_only_backend_renders_all_passes_without_gpu_init`, `studio_session_cpu_first_orbit_zoom_dsl_and_render`, and CLI `--backend cpu` (never initializes `wgpu`).
- **glTF 2.0 Rigging & Animation:** Verified via `roundtrip_glb_skeleton_skin_and_animation_deforms_correctly` (export → import → `AnimationClip::sample_pose` → `apply_linear_blend_skinning`).

---

## 2. Unresolved Risks & Honest Limitations

1. **Artistic Target Gap (Organic Characters):** While Milestone III adds sculpting brushes, FFD lattice, hair clumps/cards, cloth drape, and glTF rigging, automated procedural character scores have **not** yet crossed the proposed 80/100 human-judged benchmark without artist/VLM-guided sculpting sessions. We do not inflate scores to meet targets.
2. **Cross-Platform Bare-Metal Testing:** Windows 11 (x86-64, Vulkan RTX 4060 + CPU-only) is verified locally; Linux and macOS CPU/build pipelines are configured in `.github/workflows/ci.yml` and `.github/workflows/nightly-fuzz.yml`, but bare-metal Linux/macOS GPU validation has not yet run on this workstation.
3. **Optional External Model Integrations:** Tier 2 ONNX external weights, Tier 3 external VLM HTTP calls, and external neural worker models (TRELLIS/TripoSG) remain strictly opt-in and unexecuted locally due to no bundled multi-GB weights or paid API keys.
4. **GPU Rendering Backlog:** Runtime `MaterialGraph` GPU pipeline caching and equirectangular `.hdr` PMREM IBL cubemaps remain queued for Milestone IV.
