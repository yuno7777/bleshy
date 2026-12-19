# <picture><source media="(prefers-color-scheme: dark)" srcset="docs/showcase/wordmark-dark.svg"><img src="docs/showcase/wordmark-light.svg" alt="Bleshy" width="168" height="40"></picture>

A Rust-native 3D generation and editing engine for people and AI agents. Describe an object or environment, edit its parts in Bleshy Studio, and export a GLB. Native generation runs locally without an account, a model download or a cloud service.

[**Download Windows x64 · v0.1.0 Alpha**](https://github.com/yuno7777/bleshy/releases/download/v0.1.0-alpha/Bleshy-v0.1.0-alpha-windows-x64.zip) · [Release notes and checksums](https://github.com/yuno7777/bleshy/releases/tag/v0.1.0-alpha) · [Quick start](docs/START_HERE.md) · [MCP](docs/INTEGRATION.md)

![Bleshy Studio showing an editable connected apartment and the scene hierarchy](docs/showcase/studio.png)

## From a description to an editable scene

Extract the unsigned Windows ZIP and open **Bleshy.exe**. Enter **electronics workshop**, select Standard and choose **Generate locally**. Orbit the scene, select a part and use the scope menu to move its entire assembly. Try **move desk closer to the window** in Local edit. Review the proposed change, save a native project, then export GLB.

![CPU renders of a radio, compressor, chair, oscilloscope, workshop, bedroom, campsite and research station](docs/showcase/gallery.jpg)

The procedural generator recognizes a bounded vocabulary. It assembles named components with materials and parent transforms. The views above are actual Bleshy renders from the [frozen Alpha trials](docs/alpha/HANDOFF.md).

| Choose | For |
| --- | --- |
| Draft | Checking proportions and layout |
| Lightweight | Simplified construction on modest hardware |
| Standard | Everyday modelling and materials |
| High | Extra hardware, surface detail and refinement |
| Studio | The finest available detail within the profile limits |

Style, use and optimization are separate choices. You can change detail on a selection. [Compare the five levels](docs/INTEGRATION.md#quality-and-editing).

## Use an agent or script

Launch `bleshy-cli.exe mcp` over stdio or set your client's command to the full path of Bleshy.exe with `["--mcp"]`. Call `bleshy_discover`, then send this argument to `bleshy_exec`.

```json
{"command":{"op":"generate","intent":"walnut radio","quality":"high"}}
```

Run `bleshy-cli.exe batch example.json` from the extracted folder to save a project and GLB. From Rust, submit the same typed command through `CommandEngine`.

```rust
use bleshy_commands::CommandEngine;
let mut engine = CommandEngine::new("Demo", Default::default());
let command = serde_json::from_str(r#"{"op":"generate","intent":"desk lamp"}"#).unwrap();
assert!(engine.execute(command).ok);
```

[Documentation](docs/README.md) | [CLI reference](docs/CLI_REFERENCE.md) · [MCP, Rust and recipes](docs/INTEGRATION.md) · [Architecture](docs/architecture/overview.md)

## Build from source

Use rustup with the [pinned toolchain](rust-toolchain.toml). Windows needs MSVC C++ Build Tools and the Windows SDK. On Ubuntu install build-essential, pkg-config, libxkbcommon-dev, libwayland-dev, libx11-dev and libssl-dev. On macOS install Xcode Command Line Tools.

```sh
cargo build --locked --release -p bleshy-cli -p bleshy-desktop
cargo test --workspace --locked
```

The source build produces `target/release/bleshy-desktop` and `target/release/bleshy`, with .exe on Windows. Windows x64 is the tested desktop. Linux and macOS have CI coverage and no verified desktop runtime in this Alpha. Studio needs graphics support. Headless CPU rendering works independently.

## Measurements and limits

On one Windows laptop with an RTX 4060 and 16 GB RAM, 23 of 26 briefs produced editable exports. Median generation took 18.77 ms across successes. All 23 passed independent GLB validation. This measures structure and latency, not visual accuracy. The benchmark precedes a vertex-cache correction. See [method, failed cases and resource data](docs/alpha/HANDOFF.md).

Unsupported subjects can fail or lose details. Rooms can repeat layouts. High and Studio may look similar at room scale. The viewport approximates materials. Reconstruction and neural workers are experimental. Long editing sessions need further testing.

[Roadmap](ROADMAP.md) · [Contribute](CONTRIBUTING.md) · [Security](SECURITY.md) · [Apache-2.0](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
