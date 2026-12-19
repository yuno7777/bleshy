# <picture><source media="(prefers-color-scheme: dark)" srcset="docs/showcase/wordmark-dark.svg"><img src="docs/showcase/wordmark-light.svg" alt="Bleshy" width="168" height="40"></picture>

A Rust-native 3D generation and editing engine for people and AI agents. Describe an object or environment, edit its parts in Bleshy Studio, and export a GLB. Native generation runs locally without an account, a model download or a cloud service.

[**Download Windows x64 · v0.2.0 Alpha**](https://github.com/yuno7777/bleshy/releases/download/v0.2.0-alpha/Bleshy-v0.2.0-alpha-windows-x64.zip) · [Release notes and checksums](https://github.com/yuno7777/bleshy/releases/tag/v0.2.0-alpha) · [Quick start](docs/START_HERE.md) · [MCP](docs/INTEGRATION.md)

<p align="center">
  <a href="https://cdn.jsdelivr.net/gh/yuno7777/bleshy@main/docs/showcase/walkthrough.mp4">
    <img src="docs/showcase/video.jpg" width="100%" alt="Watch the 48-second Bleshy walkthrough of local generation, part editing, MCP and GLB export">
  </a>
</p>

<p align="center">
  <a href="https://cdn.jsdelivr.net/gh/yuno7777/bleshy@main/docs/showcase/walkthrough.mp4">Watch the walkthrough (48 seconds)</a> &middot;
  <a href="docs/showcase/studio.png">Full-resolution Studio screenshot</a>
</p>

## Scene chat

Select a part in Studio, open **Chat** and ask for a new finish. Preview the change before accepting it. [Set up Codex or an OpenAI API key](docs/milestone7/README.md#scene-chat-experimental) in Settings. Chat is optional and experimental.

## Install with your AI agent

Copy this into a coding agent that can run local commands and configure MCP servers. It sets up the Windows app and gives the agent a small modelling task to verify the connection.

```text
Install Bleshy v0.2.0-alpha for me and connect it to this agent over stdio.

1. Check my OS, CPU architecture and existing Bleshy installation. On Windows
   x64, use only https://github.com/yuno7777/bleshy/releases/tag/v0.2.0-alpha
   Download Bleshy-v0.2.0-alpha-windows-x64.zip and SHA256SUMS.txt. Match the
   ZIP's SHA-256 to its entry before extraction. Stop on a mismatch.
   On another platform, show me the source build instructions instead.
2. Extract to a versioned folder under my local application data. Reuse a
   verified installation. Keep my projects, settings and older versions.
   Don't use admin rights, install optional models or enable cloud services.
3. Use this client's supported MCP setup method. Register "bleshy" with the
   absolute path to Bleshy.exe and one argument, --mcp. Preserve other servers.
   Back up settings before editing. If you cannot change this client, give me
   its exact configuration and any reload step, then say what remains untested.
4. Check that this client lists bleshy_discover and bleshy_exec. Use them to
   create a walnut radio at Standard quality. Inspect its editable parts.
   Save a native .bscene.json project and export a .glb in a new demo folder.
5. Verify both files exist, tell me how to open them and report the install
   path, connection status and any step you couldn't complete.
```

Prefer manual setup? [Connect a stdio client](docs/START_HERE.md#mcp-over-standard-input-and-output) or launch Studio directly.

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

## Try these prompts

| Goal | Ask your connected agent |
| --- | --- |
| Edit a room | Generate a modern bedroom. Put a television opposite the bed, then show me a night view. |
| Explore variations | Make five matching teal chairs with different backrests. Save the recipe for the second one. |
| Refine one part | Create a portable oscilloscope in Draft. Upgrade it to Standard, then refine the housing to High. Save both versions. |

These are instructions for an agent. In Studio, start with the subject in Create and apply edits one at a time.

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

[Documentation](docs/README.md) · [CLI reference](docs/CLI_REFERENCE.md) · [MCP, Rust and recipes](docs/INTEGRATION.md) · [Architecture](docs/architecture/overview.md)

## Build from source

Use rustup with the [pinned toolchain](rust-toolchain.toml). Windows needs MSVC C++ Build Tools and the Windows SDK. On Ubuntu install build-essential, pkg-config, libxkbcommon-dev, libwayland-dev, libx11-dev and libssl-dev. On macOS install Xcode Command Line Tools.

```sh
cargo build --locked --release -p bleshy-cli -p bleshy-desktop
cargo test --workspace --locked
```

The source build produces `target/release/bleshy-desktop` and `target/release/bleshy`, with .exe on Windows. Windows x64 is the tested desktop. Linux and macOS have CI coverage and no verified desktop runtime in this Alpha. Studio needs graphics support. Headless CPU rendering works independently.

## What stays local?

Bleshy can generate, edit and export offline. The MCP client starts a local process and communicates through standard input and output. An external AI provider may still receive your prompts or tool results. Check your client's privacy settings before using private references.

## Troubleshooting

- **The agent cannot find Bleshy.** Use the absolute executable path. The packaged desktop takes `--mcp` and the CLI takes `mcp`. Reload the client and list tools again.
- **Studio is empty after an agent creates a scene.** Each process has its own scene. Ask the agent to save a native project and open that file in Studio.
- **A description fails or gives the wrong object.** Start with a short subject such as `walnut radio`. Add details in a second step. Changing quality alone will not add an unsupported object category.

## Measurements and limits

On one Windows laptop with an RTX 4060 and 16 GB RAM, 23 of 26 briefs produced editable exports. Median generation took 18.77 ms across successes. All 23 passed independent GLB validation. This measures structure and latency, not visual accuracy. The benchmark precedes a vertex-cache correction. See [method, failed cases and resource data](docs/alpha/HANDOFF.md).

Unsupported subjects can fail or lose details. Rooms can repeat layouts. High and Studio may look similar at room scale. The viewport approximates materials. Reconstruction and neural workers are experimental. Long editing sessions need further testing.

[Roadmap](ROADMAP.md) · [Contribute](CONTRIBUTING.md) · [Security](SECURITY.md) · [Apache-2.0](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
