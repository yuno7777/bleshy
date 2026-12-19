# Bleshy v0.1.0 Alpha | First Public Release

Bleshy is a local Rust engine and native Windows editor for building editable 3D assets and environments with short descriptions or MCP commands.

- Generate physical objects, workshops, furnished rooms and outdoor scenes.
- Choose from five quality profiles, adjust regional detail, transform assemblies and reuse versioned construction recipes.
- Save native projects or export GLB. Use the CLI or MCP over stdio without a cloud account.

Download the Windows x64 ZIP and SHA256SUMS.txt. Verify the file with Get-FileHash, extract the ZIP and open Bleshy.exe. The Alpha is unsigned. Start with **walnut radio** in Create. See the [quick start](https://github.com/yuno7777/bleshy/blob/v0.1.0-alpha/docs/START_HERE.md).

The pre-release Windows benchmark generated 23 editable exports from 26 briefs, with 18.77 ms median generation across successes on one RTX 4060 laptop. All 23 passed independent GLB validation. Structural validity does not guarantee artistic quality.

The vocabulary is limited. Some environments reuse layouts and Studio differences can be subtle at room scale. Reconstruction and optional neural workers are experimental. Linux and macOS desktop sessions and long interactive editing runs remain unverified.

[Contributions](https://github.com/yuno7777/bleshy/blob/v0.1.0-alpha/CONTRIBUTING.md) and small reproducible bug reports are welcome.
