# Skill: Bleshy Engine Overview

## Purpose
Orient AI agents on Bleshy's coordinate conventions, typed ID system, transactional command loop, and CLI entrypoints.

## Core Conventions
- **Coordinates:** Right-handed Y-up (`+X` right, `+Y` up, `+Z` forward), `1.0 unit = 1.0 meter`, CCW front-face winding, top-left `(0,0)` UV origin.
- **Typed Identifiers:** Prefixed UUIDs (`obj_...`, `msh_...`, `mat_...`, `tex_...`, `chk_...`) prevent cross-resource mistakes.
- **Colour Spaces:** Material `base_color` hex inputs are sRGB converted to linear; PBR lighting runs in linear HDR; normal/roughness/metallic/AO textures are strictly linear data.

## Relevant Commands & CLI
- `bleshy info` — inspect GPU adapters, backends, and all 22 starter material presets.
- `bleshy exec <command.json>` — run one typed JSON command.
- `bleshy batch <script.json>` — run a multi-step JSON command array and return compact summaries + token telemetry.
- Core lifecycle ops: `create_scene`, `inspect_scene`, `save_scene`, `load_scene`, `begin_transaction`, `commit_transaction`, `rollback_transaction`, `create_checkpoint`, `restore_checkpoint`, `undo`, `redo`.

## Tested Example
```json
[
  { "op": "create_scene", "name": "studio_demo" },
  { "op": "create_primitive", "name": "body", "spec": { "kind": "rounded_cube", "width": 1.0, "height": 0.6, "depth": 0.8, "radius": 0.08, "segments": 2 } },
  { "op": "inspect_scene" }
]
```

## Common Failure Cases & Corrective Actions
- **`BUDGET_EXCEEDED`**: Reduce tessellation segments, subdivision level, SDF grid resolution, or texture resolution.
- **`SECURITY_VIOLATION`**: Remove `..` parent traversal from file paths; stay within workspace output directories.
- **`HIERARCHY_CYCLE`**: Never parent an ancestor under one of its descendants.

## Resource Considerations & Known Limitations
- All bulk meshes and textures use copy-on-write `Arc` sharing; checkpoints and undo steps are cheap.
- Milestone I excludes MCP server daemon hosting (commands are executed via CLI/Rust API; MCP schema maps 1:1 in Milestone II).
