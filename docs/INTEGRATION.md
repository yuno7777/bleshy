# Automation and generation

[Install Studio and configure a stdio client](START_HERE.md). A separate MCP process has its own project. Always save before disconnecting. For a headless build use `bleshy mcp` or `bleshy-cli.exe mcp` from the ZIP. Use absolute executable paths and keep logs off stdout.

## A complete MCP session

Initialize the client, list tools and call `bleshy_discover` with `{"query":"generation"}`. Pass each line below as the arguments of a separate `bleshy_exec` call in the same session. Substitute the returned root_id and checkpoint_id. Check ok, data and error after each operation.

```json
{"command":{"op":"generation_profiles"}}
{"command":{"op":"generate","intent":"modern bedroom","quality":"standard"}}
{"command":{"op":"inspect_regions","parent":"ROOT_ID","limit":8}}
{"command":{"op":"create_checkpoint","label":"before placement"}}
{"command":{"op":"refine_scene","root_id":"ROOT_ID","intent":"add television opposite the bed"}}
{"command":{"op":"refine_scene","root_id":"ROOT_ID","intent":"night"}}
{"command":{"op":"save_scene","path":"bedroom.bscene.json"}}
{"command":{"op":"export_asset","path":"bedroom.glb"}}
{"command":{"op":"restore_checkpoint","checkpoint_id":"CHECKPOINT_ID"}}
```

Inspect by query or page through a parent's children using next as offset. If placement fails, inspect nearby objects. A failed change leaves the prior revision intact. Use native saves for editable projects. GLB exports can lose application-specific metadata.

## Quality and editing

| Profile | Triangle ceiling | Parts | Texture side cap | Generation time budget |
| --- | ---: | ---: | ---: | ---: |
| Draft | 12,000 | 320 | 0 | 2 s |
| Lightweight | 30,000 | 512 | 32 | 4 s |
| Standard | 100,000 | 768 | 64 | 8 s |
| High | 180,000 | 896 | 128 | 15 s |
| Studio | 300,000 | 1,024 | 256 | 30 s |

These are native generation limits, not forecasts. Lower engine or request ceilings win. Select style, purpose, optimization and route independently. Auto detail can reduce background complexity. Uniform applies the base profile throughout, subject to region overrides.

```json
{"op":"generate","intent":"industrial workshop","quality":"high","style":"low_poly","purpose":"game","optimization":"balanced","detail_allocation":"auto","region_profiles":{"storage":"lightweight"},"max_triangles":60000}
```

Commands in a [CLI batch](../examples/alpha.json) omit the outer command wrapper. Use `set_generation_profile` with an object_id and quality to refine a selection. Set scope to project or scene without an ID to change defaults. Use generation_profiles with detailed=true for limits. [Recipe replay, variants and preservation limits](alpha/LEDGER.md).

## Rust and architecture

Use the workspace path dependencies bleshy-commands and serde_json. The [native command tests](../crates/bleshy-commands/tests/alpha.rs) demonstrate the Rust interface and rollback. Run `cargo test --locked -p bleshy-commands --test alpha`. The desktop delegates commands to isolated workers. The CLI and MCP use the same dispatcher without requiring a GUI. Scene objects refer to mesh and material IDs and carry local transforms.

## Optional models

Ordinary generation works offline. The Models panel checks local pack files. The separate [lab guide](milestone6/README.md) describes DINOv2 similarity and Depth Anything depth estimates. These workers require a compatible Python environment and separately licensed weights. TripoSR reconstruction remains experimental. No automatic download or remote inference is required. Check weight licenses before commercial use. Never commit chat credentials, user references or model caches.
