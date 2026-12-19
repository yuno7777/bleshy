# Bleshy

Create an editable 3D scene from a short description, adjust individual parts and export a GLB. Bleshy runs locally in a native Rust desktop app or through a headless command engine. The built-in generator uses a limited vocabulary and deterministic construction rules. It needs no account, model download or inference service.

**Private release candidate Â· Windows x64 tested Â· Apache-2.0**

![Bedroom in the native editor with a grouped object list and transform controls](docs/release/studio.png)

## Try it

Extract the Windows preview ZIP into a writable folder. Start **Bleshy.exe** for Studio. The headless executable in the package is **bleshy-cli.exe**. No install step is required.

1. In Create, enter `modern bedroom`, `industrial workshop`, `forest campsite by a river` or `walnut radio`. Choose **Generate locally**.
2. Orbit in the viewport. In Model, expand a section or filter by part name. Select a part and adjust its local transform or finish.
3. For a room, enter `move desk closer to window` or `add clutter to desk` in Local edit. Review the proposed change, preview it and accept or discard it.
4. Save the native project for future edits. Use Render to check the lighting and textures. Export GLB for interchange.

The live viewport approximates materials. The render and exported file can differ from the editing view. The Windows preview is unsigned and is being tested privately.

## Choose detail in the composer

Use the five stops above Style. Drag the thumb or focus it and use the left and right arrows. Standard is the default. The choice persists locally. Style, Purpose, Optimize and generation route have separate controls. Advanced includes automatic or uniform detail and a triangle ceiling. In a generated scene, select a mesh and open **Change detail** to adjust the part or its parent group.

| Level | Construction | Texture side | Triangle ceiling |
| --- | --- | ---: | ---: |
| Draft | Block out the silhouette and key supports | Flat | 12,000 |
| Lightweight | Simple panels, fewer decorative parts | 32 | 30,000 |
| Standard | Balanced edge treatment, controls and textures | 64 | 100,000 |
| High | Finer fittings, selective vents and graduations | 128 | 180,000 |
| Studio | Detailed surfaces, service fasteners and display markings | 256 | 300,000 |

[Five-profile comparison](docs/release/profiles.jpg) ? [Measured costs](docs/release/profiles.json) ? [Light theme](docs/release/light.png)

## What the generator makes

![Product, furniture and machine trials including front and neutral clay views](docs/release/candidate-0.jpg)

![Eight environment studies with front and neutral clay views](docs/release/candidate-30.jpg)

[Full pilot, previous outputs and failures](docs/release/README.md) Â· [Architecture and game props](docs/release/candidate-15.jpg) Â· [Studio controls](docs/milestone7/README.md)

## Build from source

Use Rust 1.95 or newer with Cargo. On Windows use the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK. Run from the repository root.

```sh
cargo build --locked --release -p bleshy-desktop -p bleshy-cli
cargo test --locked -p bleshy-commands -p bleshy-desktop
```

Windows builds produce `target/release/bleshy-desktop.exe` and `target/release/bleshy.exe`. Linux and macOS use the same Cargo commands and omit the extension. On Ubuntu install build-essential, pkg-config, libxkbcommon-dev, libwayland-dev, libx11-dev and libssl-dev first. On macOS install Xcode Command Line Tools. These two platforms have **not been verified for this candidate**. A compatible graphics driver is needed for Studio. CPU rendering is available headlessly.

## Connect an agent

Use a local stdio MCP client. Point the command at the extracted CLI or the compiled headless binary. Replace the example path with its actual location.

```json
{"mcpServers":{"bleshy":{"command":"<path-to-bleshy-cli>","args":["mcp"]}}}
```

Use `tools/list` for discovery. Call `bleshy_exec` with these arguments in one session. Replace the placeholder with the returned root ID.

```json
{"command":{"op":"generate_asset","intent":"modern office","seed":41,"density":2,"max_triangles":100000}}
```
```json
{"command":{"op":"refine_scene","root_id":"<root_id>","intent":"move desk closer to window"}}
```
```json
{"command":{"op":"export_asset","path":"office.glb"}}
```

Discover the profile defaults with `{"op":"generation_profiles"}`. Set `detailed` to true for the ceilings or include `object_id` to inspect a selection. The Rust type is `bleshy_core::GenerationProfile`. The same command objects work in CLI batch files, MCP, workflow command nodes and JSON arrays in Studio Workflows.

```json
[
  {"op":"set_generation_profile","scope":"project","quality":"standard"},
  {"op":"set_generation_profile","scope":"scene","quality":"high"},
  {"op":"generate","intent":"electronics workshop","style":"low_poly","purpose":"game","optimization":"balanced","detail_allocation":"auto","region_profiles":{"equipment":"studio","storage":"lightweight"},"max_parts":650}
]
```

`generate` aliases `generate_asset`. Project and scene defaults are stored in the native scene. Region names or full generated paths select overrides. Explicit requests set the base level, with named regions overriding automatic allocation. To adjust an existing selection, send `{"op":"set_generation_profile","object_id":"<id>","quality":"lightweight"}`. This rebuilds supported primitives in place, keeps original meshes in the project and leaves sibling objects alone. It cannot recreate omitted decorations or rebake every material. Manual mesh edits can be superseded by primitive reconstruction. Use undo to restore them.

The optional ceilings `max_parts`, `max_triangles`, `max_time_ms` and `max_memory_bytes` can tighten profile limits. Memory means added render mesh and texture storage. Time checks occur between parts and at commit. Neither is an operating-system quota. Failed commands leave the previous scene intact. Reference files have size limits, and optional neural workers retain their own limits.

Only connect trusted clients. Use a dedicated working directory. Remote providers and research workflows are optional. Keep provider credentials outside projects.

## Architecture and limits

- **Studio** uses eframe, egui and wgpu. Background workers produce editable revisions. CLI and MCP operate independently of the window.
- **Commands** resolve supported words into construction modules. Scene nodes carry local transforms. Repeated parts can share mesh data. Generated environments use a few layout families, with limited seed and density variation.
- **Geometry and materials** provide mesh operations, parameterized primitives, procedural textures and PBR presets. The render crate supports CPU rasterization and wgpu. Native scene files retain more editing information than GLB.
- **Experimental** features include reference fitting, neural packs, character generation and semantic scene edits. The editor has no general natural-language solver. Compound nouns can resolve incorrectly. A successful export does not certify collision-free placement, production topology or compatibility with every viewer.
- **Roadmap** priorities are object-specific functional detail, more varied spatial layouts, efficient rendering of repeated geometry and exchange fidelity. Advanced character realism and animation are deferred.

[Contribution guide](CONTRIBUTING.md) Â· [Security reporting](SECURITY.md) Â· [License](LICENSE) Â· [Optional inference experiments](docs/milestone6/README.md)
