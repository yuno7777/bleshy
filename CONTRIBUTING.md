# Contributing to Bleshy

Start with the [build instructions](README.md#build-from-source). Use rustup and the checked-in lockfile. Clone the repository, create a topic branch and run the smallest test that covers your change.

| Area | Starting point |
| --- | --- |
| Typed commands and MCP discovery | [Commands](crates/bleshy-commands/src/lib.rs) and [tools](crates/bleshy-commands/src/mcp.rs) |
| Construction and profiles | [Generator](crates/bleshy-commands/src/generation.rs) and [limits](crates/bleshy-core/src/profile.rs) |
| Scene, topology and interchange | [Scene](crates/bleshy-scene), [mesh](crates/bleshy-mesh), [I/O](crates/bleshy-io) |
| Materials and rendering | [Materials](crates/bleshy-material), [textures](crates/bleshy-texture), [renderer](crates/bleshy-render) |
| Applications | [Studio](crates/bleshy-desktop) and [CLI](crates/bleshy-cli) |

For new construction logic, extend a reusable module and test several subjects, seeds and budgets. Retain stable names and editable components. For surface work include neutral and shaded views, color space, UV and export checks. For a [recipe](docs/alpha/LEDGER.md), document provenance, deterministic parameters and cost limits. Add MCP functionality through the shared dispatcher with compact discovery, validation, rollback and subprocess tests.

## Before submitting

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo doc --locked --workspace --no-deps
python docs/release/links.py
```

GPU integration tests require an adapter. For CPU testing use the two test commands in [CI](.github/workflows/ci.yml). Report skipped checks. Keep unsafe code forbidden. Add a regression test for fixes and never silence a failure to pass CI.

Open a focused pull request describing user impact, reproduction and tests. Include before and after renders for visible changes. Record hardware, profile, seed and commit for performance claims. Do not commit private projects, weights, build outputs, credentials or unlicensed references. Contributions are submitted under Apache-2.0. Include third-party source, redistribution rights and notices.

Use the issue forms for bugs, generation failures and features. Follow the [conduct policy](CODE_OF_CONDUCT.md) and [private security process](SECURITY.md).
