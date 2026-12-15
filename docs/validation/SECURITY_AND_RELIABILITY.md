# Bleshy Milestone I.5 — Security, Reliability & Fuzzing Report

## 1. Security Hardening Verified in Milestone I.5

| Attack Surface | Pre-I.5 Vulnerability | Milestone I.5 Fix & Verification |
|---|---|---|
| **Native `.bscene.json` deserialization (`AUD-01`)** | Accepted cyclic parent graphs, out-of-bounds mesh indices, mismatched texture byte buffers, and cyclic material graphs | `load_native_scene_from_bytes` now validates hierarchy cycles/depth (`Scene::validate_hierarchy`), index bounds, texture byte/dimension budgets, and `MaterialGraph::validate()` |
| **glTF / GLB importer (`AUD-02`)** | Used `gltf::import(path)` directly without external URI sandboxing or image dimension limits | Replaced with `gltf::Gltf::from_slice`; rejects `..`, absolute paths, and remote `http(s)://` URIs; enforces `image::Limits` + `ResourceBudgets` |
| **OBJ & STL parsers** | Concave n-gons failed fan triangulation; ASCII STL accepted binary NUL garbage as 0-tri valid mesh | Upgraded OBJ triangulation to `earcutr`; rejected NUL bytes and missing `solid` header in ASCII STL; deduplicated vertices before checking `max_vertices` |
| **Unbounded BSP / Checkpoint / Texture Growth** | BSP splitting could exceed `max_triangles` mid-recursion; `SceneHistory` checkpoints were unbounded | Added mid-BSP polygon budget guard, `Scene::add_texture_checked`, `max_checkpoints` cap, and `Transform::validate()` singular zero-scale rejection |
| **GPU Mid-Frame Cache Panic (P0)** | `ensure_gpu_mesh` cleared `mesh_cache` mid-frame at 512 meshes, panicking on 1,000-mesh scenes | Moved cache pruning to pre-frame active-scene retention; verified with 600-unique-mesh regression test + 10,000-draw stress test |

## 2. Dependency & Unsafe-Code Audit

- **`#![forbid(unsafe_code)]`** enforced across all 14 workspace crates (`Cargo.toml` `[workspace.lints.rust] unsafe_code = "forbid"`).
- **`cargo tree` audit:** Zero C/C++ native build scripts (`cc`, `cmake`, `bindgen`) in the entire dependency graph. Only platform FFI bindings (`windows-sys`, `renderdoc-sys` transitive from `wgpu`).
- **License compatibility:** All direct dependencies are Apache-2.0, MIT, BSD, ISC, or Zlib compatible with Bleshy's Apache-2.0 license.

## 3. Expanded Automated Test & Fuzz Coverage (Section 10)

- **Workspace tests expanded from 29 → 55 passing tests** across all 14 crates (`0 failures`, `0 warnings` under `cargo clippy --workspace --all-targets -- -D warnings`).
- **Property-based testing (`proptest`):** 3 geometry invariant suites (`prop_subdivide_preserves_euler_characteristic`, `prop_extrude_and_inset_stay_valid_manifold`, `prop_qem_decimation_never_creates_non_manifold_edges`).
- **Fuzzing infrastructure (`fuzz/` crate):** 8 dedicated `cargo-fuzz` targets (`fuzz_gltf_glb`, `fuzz_obj`, `fuzz_stl`, `fuzz_native_scene`, `fuzz_command_json`, `fuzz_validate_mesh`, `fuzz_repair_mesh`, `fuzz_boolean_ops`), plus a deterministic **2,000+ input adversarial fuzz corpus test** (`crates/bleshy-commands/tests/fuzz_corpus_tests.rs`) executed on every `cargo test` run (verified zero panics).
- *Note:* Continuous libFuzzer/cargo-fuzz nightly sessions on Linux x86-64 remain to be wired into GitHub Actions (Windows libFuzzer support requires nightly + LLVM sanitizers).
