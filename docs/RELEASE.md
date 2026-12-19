**v0.1.0-alpha** · First public preview · Windows x64

[**Download Bleshy Studio**](https://github.com/yuno7777/bleshy/releases/download/v0.1.0-alpha/Bleshy-v0.1.0-alpha-windows-x64.zip) · [SHA-256](https://github.com/yuno7777/bleshy/releases/download/v0.1.0-alpha/SHA256SUMS.txt) · [Setup and MCP](https://github.com/yuno7777/bleshy/blob/v0.1.0-alpha/docs/START_HERE.md)

Bleshy is a Rust-native 3D editor and generation engine for people and AI agents. Try **electronics workshop** in Create, then ask for **move desk closer to the window**.

- **Build editable objects.** Generate a radio, oscilloscope or chair and select individual parts, from the housing to a single knob.
- **Compose a scene.** Start with a furnished room, workshop or outdoor scene. Move whole assemblies and make local changes without replacing the project.
- **Choose your detail.** Start in Draft and upgrade a selection through Lightweight, Standard, High or Studio.
- **Work with an agent.** Connect over MCP, inspect a scene, replay a recipe or generate a coordinated set of variants.
- **Keep the files local.** Save editable projects or export GLB. Native generation needs no cloud account or model download.

![Bleshy objects and environments](https://raw.githubusercontent.com/yuno7777/bleshy/v0.1.0-alpha/docs/showcase/gallery.jpg)

### Install on Windows

Extract the ZIP and open **Bleshy.exe**. The Alpha is unsigned. To verify the download, compare the output of `Get-FileHash .\Bleshy-v0.1.0-alpha-windows-x64.zip` with SHA256SUMS.txt.

<details>
<summary>Performance, limitations and changelog</summary>

The frozen pre-release benchmark produced 23 editable exports from 26 briefs on one RTX 4060 laptop. Median generation took 18.77 ms across successes. All 23 passed independent GLB validation. This measures structure, not artistic accuracy.

Unsupported categories can fail. Some rooms reuse layouts, and Studio improvements can be subtle at room scale. Reconstruction and optional neural workers are experimental. Linux and macOS desktop behavior and long editing sessions remain unverified.

[Benchmark details](https://github.com/yuno7777/bleshy/blob/v0.1.0-alpha/docs/alpha/HANDOFF.md) · [Full changelog](https://github.com/yuno7777/bleshy/blob/v0.1.0-alpha/CHANGELOG.md)

</details>

[Contributions](https://github.com/yuno7777/bleshy/blob/v0.1.0-alpha/CONTRIBUTING.md) and [reproducible bug reports](https://github.com/yuno7777/bleshy/issues/new/choose) are welcome.
