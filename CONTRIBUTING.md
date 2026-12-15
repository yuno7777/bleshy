# Contributing to Bleshy

Bleshy is an open-source, Apache-2.0 licensed, agent-native 3D creative infrastructure engine written in Rust and WGSL.

## Engineering Standards
1. **Pure Rust & Safe Code:** Keep core crates `#![forbid(unsafe_code)]` with zero mandatory C/C++ build dependencies.
2. **Honesty & Benchmarks:** Never fabricate metrics, suppress errors, or disable failing tests. Record hardware, backend, resolution, and git revision alongside benchmark runs.
3. **Agent-First Capabilities:** Every new modeling, material, or rendering feature must be accessible through typed Rust APIs and structured JSON commands in `bleshy-commands`.
4. **Tests & Lints:** Before opening a PR, run:
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
5. **Licenses:** All new dependencies must be Apache-2.0 compatible (Apache-2.0, MIT, BSD-2/3, ISC, Zlib) and documented in `docs/research/dependency-matrix.md`.
