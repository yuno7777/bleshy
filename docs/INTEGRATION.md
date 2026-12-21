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

### Recovering from a failed tool call

Check `result.isError` before continuing. For tool failures, parse `result.content[0].text` as JSON. Engine errors include a code and message, and may include a field and remediation. Invalid tool arguments can return a plain string in `error`. A JSON-RPC protocol error appears outside `result`.

For `bleshy_exec` batches, Bleshy decodes the entire array before execution. A malformed item such as `commands[1]` prevents every command from running. Correct the input and resubmit the batch.

If execution starts and a command fails, `failed_index` is zero-based. For example, `failed_index: 1` and `skipped: 1` mean the first command succeeded, the second failed and the third never ran. Read `results` for each attempted command and `error` for the failure. Check the current scene before retrying. Earlier edits can remain, so replaying the whole batch can duplicate work. If you opened a transaction, decide whether to roll it back first.

### Restoring a checkpoint inside a transaction

Call `bleshy_transaction` with `{"action":"begin","label":"try recovery"}`, then `{"action":"restore","checkpoint_id":"CHECKPOINT_ID"}`. Inspect the scene and make any follow-up edits. Choose `commit` to keep the entire recovery as one undo step or `rollback` to recover the starting scene and preserve the prior undo and redo stacks.

During a transaction, `undo`, `redo` and `switch` return `TRANSACTION_ERROR` without changing the scene or ending the transaction. Commit or roll back before retrying. Outside a transaction, a successful restore is an undoable edit and clears stale redo entries. Transactions cover scene edits only. Creating or deleting a named checkpoint is independent of scene rollback.

### GLB export and checkpoint ordering

The stdio MCP server processes one request at a time per session. If you send `export_asset` and then `restore_checkpoint` before reading either reply, the export finishes first. A later restore cannot change that GLB. Separate processes have independent scenes. Studio workers write into separate revision directories.

Rust callers can use `bleshy_io::GlbSnapshot::capture(&mut scene)` to resolve transforms and encode the current scene once. Release the scene lock after capture and move the snapshot to a worker. Call `snapshot.write(&path, &cancel)` there while the editor restores or edits the live scene. The immutable JSON and binary buffers own roughly one encoded file plus spare capacity. Share a snapshot via `Arc` for multiple destinations. Limit concurrent captures to your memory budget.

GLB exports and Studio GLB copies stage a unique file beside the destination. On local filesystems with atomic replacement, the last successful rename wins. Use separate paths to keep both revisions. Windows may deny replacement while a viewer holds the file open. Close it and retry. Cancellation is cooperative during the Rust write, not during capture or after publication. A failed write or cancellation before publication preserves the destination. A killed process can leave a temporary file. This does not guarantee power-loss durability or change other export formats.

### Checking what changed

Call `bleshy_inspect` with `{"mode":"scene"}` before an edit, then with `{"mode":"changes"}` after it. For example, moving one object returns a summary like this (ID abbreviated).

```json
{"ok":true,"mode":"changes","from_revision":4,"to_revision":5,"total":1,"counts":{"added":0,"removed":0,"modified":1},"added":[],"removed":[],"modified":[{"id":"obj_…","fields":["transform"]}],"truncated":false}
```

The baseline is the last successful `scene`, `delta` or `changes` inspection in this MCP session. The first comparison starts from an empty scene. Each comparison advances the baseline, even when truncated. Counts cover all directly changed objects. Each list includes at most 16 entries in object ID order. Use `inspect_regions` to look up a current ID or browse a larger result. The existing `delta` mode returns names and resource counts instead.

This compares current object state, including pending edits. Inspect after commit or rollback to see the net result. A lock can change without advancing the revision number. The comparison covers names, local transforms, mesh references, material assignments, visibility, parenting, instances, modifiers, local locks and metadata. It excludes inherited effects, changes inside resources with unchanged IDs, and scene-wide settings such as lighting.

### Keeping a reference to a part

`inspect_regions` returns an editable `id` and a `semantic_id`. Keep the latter as an opaque lookup key. Call `{"op":"inspect_regions","query":"SEMANTIC_ID"}` and pass the returned `id` as `object_id` when editing. Require exactly one match. Full IDs use exact lookup even if another object's name contains the ID.

Generated regions and parts use their original parent UUID and construction role (including the occurrence number for repeated parts). Renaming or moving a part within its parent preserves the key. Native quality upgrades reuse matching parts. New asset instances have separate IDs. These keys do not identify geometry across independent generations, hierarchy changes or GLB round trips.

Roots, independent copies and older objects without a key return their existing object UUID. Older generated assets gain keys on a matching detail upgrade. Their original UUIDs still work. A legacy part renamed before it had a key may no longer match its recipe.

### Editing a locked region

`inspect_regions` reports `locked: true` for a locked object and its descendants. Unlock the owning group first with `edit_region` and `action: "unlock"`. A child with its own lock stays locked after its parent is unlocked. Direct object edits cannot move a part into or out of a locked group, or detach a group containing a locked part.

A rejected lock check leaves the scene and undo history unchanged. In an explicit transaction, earlier successful edits remain pending. Send `rollback_transaction` to discard them or `commit_transaction` to keep them as one undo step.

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

## Creative presets

Use `{"op":"generation_profiles"}` to list preset IDs. Add `"detailed":true` to retrieve the defaults below. Pass a command directly in a CLI batch or Studio JSON workflow. For MCP, wrap it in `{"command":...}` when calling `bleshy_exec`.

| Preset | Style | Purpose | Optimization |
| --- | --- | --- | --- |
| `indie_game` | `indie` | `game` | `balanced` |
| `retro_game` | `retro` | `game` | `speed` |
| `low_poly_game` | `low_poly` | `game` | `memory` |
| `product` | `realistic` | `product` | `fidelity` |
| `cinematic` | `realistic` | `cinema` | `fidelity` |
| `world_kit` | `natural` | `world` | `memory` |

For a stylized outdoor scene with a repeatable layout, try this command.

```json
{"op":"generate","intent":"forest campsite beside a river","preset":"world_kit","style":"indie","seed":42,"density":2,"quality":"high","max_triangles":60000}
```

Explicit fields override the preset. Quality inheritance, generation route and resource ceilings stay independent. The result reports the resolved style, purpose and optimization. A version 1 `generate_variants` request accepts the same fields inside `request`. Presets affect native construction. They do not change a headless client's UI or set its output dimensions. For a wide still, set `width` and `height` on `render_view`.

## PNG turntables

Generate or load an asset, then pass this command to `bleshy_exec` as `command`. For a full CLI batch, run `bleshy batch examples/turntable.json` from the checkout. The [radio example](../examples/turntable.json) uses the CPU.

```json
{"op":"render_turntable","output_dir":"camera-loop","frames":48,"width":768,"height":432,"view":"three_quarter","backend":"auto","transparent_bg":true}
```

Choose a **new folder** inside an existing directory. The camera orbits the visible geometry around the vertical axis at a fixed distance. The first and last frames are one step apart across the loop. Scene lights, the active camera and undo history remain unchanged.

- Set `frames` to 4–120. Width defaults to 768 and height defaults to width. Each side supports 64–2048 pixels, with at most 180 million pixels across the sequence. Scene texture limits, per-frame geometry limits including instances, and render texture limits also apply.
- Choose `three_quarter` (default), `front`, `back`, `left` or `right` as the starting view. The default pass is `final_color`. Transparent backgrounds are optional and off by default in headless requests.
- Choose `auto`, `gpu` or `cpu_only`. Auto chooses one backend for the entire sequence. Each frame is encoded before the next one starts.

Read `sequence.json` after success for the frame count, angular step, resolution, starting pose and actual backend. Import `frame_0001.png` onward as an image sequence in a video editor. At 24 fps the example lasts two seconds. An interrupted export may leave partial files. Treat a missing or invalid manifest as incomplete and retry in a new folder.

## Static props for Godot

Use `bleshy_export` with a GLB destination and `godot_collision`. For a single group, pass the `root_id` returned by generation as `object_id`. An individual mesh ID works too. Omitting the ID exports the visible scene.

```json
{"path":"chair.glb","object_id":"ROOT_ID","godot_collision":"part_boxes"}
```

In CLI batches and `bleshy_exec`, use `export_godot_prop` with `collision` instead. Try the [chair example](../examples/godot-chair.json) to produce both variants. The response includes the source pivot, size, visual node count and collision triangle count. Rust callers can use [export_godot_prop](../crates/bleshy-io/src/godot.rs).

| Mode | Collision geometry | Limit including instances |
| --- | --- | --- |
| `box` (default) | One convex box around the selection | 1,024 visible mesh nodes |
| `part_boxes` | One static triangle mesh combining the boxes around individual parts | 256 visible mesh nodes |

Bounds are world-axis aligned. Each box adds 12 triangles. The engine counts expanded instances and collision geometry against the geometry limits. Flat boxes and skinned selections are rejected. Export preserves world orientation, shifts the bottom center of the visible bounds to the origin and leaves the source scene intact. Only materials and textures referenced by the selection are included.

The file uses [Godot's collision import hints](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/importing_3d_scenes/node_type_customization.html). Other viewers can display the collision mesh as solid geometry. Use ordinary `export_asset` for a visual-only GLB. See the [Studio guide](milestone7/README.md#export-a-static-prop-for-godot) for a physics check.

### Distance-based detail in Godot 4

For a prop that appears at different distances, give `bleshy_export` a **new directory**. Add `object_id` to restrict the export to one part or group.

```json
{"path":"props/chair","godot_lods":true,"godot_collision":"part_boxes","distances":[5,15]}
```

In CLI batches, workflows and `bleshy_exec`, use the [example command](../examples/godot-lods.json). Rust callers can use [export_godot_lods](../crates/bleshy-io/src/godot/lod.rs).

```json
{"op":"export_godot_lods","output_dir":"props/chair","collision":"part_boxes","distances":[5,15]}
```

Keep the folder together and instance **prop.tscn** in Godot. The scene switches all parts together based on camera distance from the prop center. It uses one persistent static body with one box shape or a box per part. The GLBs contain only the visuals. Keep the default GLB node names and hierarchy when importing so the scene can apply the visibility ranges.

- Supply two positive, increasing switch distances in world units or omit them for 6 and 16 times the longest prop dimension. Revisit these values if you rescale the scene in Godot.
- `manifest.json` records the pivot, size, collision mode and each file's visual triangles including instances, with `begin` and `end` distances. An end of zero means unlimited range. `collision_triangles` counts the equivalent 12 triangles per box for budget checks.
- Each reduced level targets half or a quarter of the original triangle count per mesh. Simple parts and reductions that lose a material region or move a bound by more than 8% of its axis span retain the original mesh. Levels with no overall reduction are omitted.
- This trades more export time, disk space and resident meshes for fewer visible triangles at distance. Textures can repeat across files. The switch is abrupt. Check fine edges and joins in your game. The [single-GLB limits](#static-props-for-godot) also apply here.

## Surface-contact constraints

New seating and table assemblies attach each leg to the underside of its support and each foot to its leg. On oscilloscopes and patient monitors, the interface moves as a unit with the faceplate. Portable instruments also attach the handle posts to the housing and the grip to a post. These contacts use the target's local axes. They preserve alignment along the contact normal and allow sideways movement.

Run `list_contact_constraints` after generation. To detach a joint, pass its ID to `remove_contact_constraint` before moving the part. Opening an older project leaves its existing joints unchanged. GLB exports contain the fitted geometry. Save a Bleshy scene to retain the editable constraints.

Attach lightweight deterministic contacts to scene objects so resizing, transforming, or replacing a component preserves physical alignment without leaving parts floating or clipping. Try the [surface-contacts batch example](../examples/surface-contacts.json) with `bleshy batch examples/surface-contacts.json`.

```json
{"op":"add_contact_constraint","subject":"LAMP_ID","target":"DESK_ID","relation":"rests_on"}
{"op":"add_contact_constraint","subject":"SHELF_ID","target":"WALL_ID","relation":"flush_to","side":"front","alignment":"against"}
{"op":"replace_component","object_id":"DESK_ID","spec":{"kind":"rounded_cube","width":1.6,"height":0.1,"depth":0.8,"radius":0.015,"segments":2}}
{"op":"list_contact_constraints"}
```

- `rests_on` seats `subject`'s bottom surface onto a target object's supporting surface (preferring overlapping horizontal footprints inside multi-part assemblies) or onto a world `ground_y` plane.
- `flush_to` aligns `subject` against (`alignment: "against"`, default) or coplanar with (`alignment: "coplanar"`) a target's `pos_x`/`neg_x`/`pos_y`/`neg_y`/`pos_z`/`neg_z` (`right`/`left`/`top`/`bottom`/`front`/`back`) face. The default `target_local` frame follows rotated parent assemblies.
- Constraints are persisted in `.bscene.json`, included in undo/redo and transactions, and automatically re-solved on transforms, parent changes, mesh edits, quality updates and `replace_component`. Unaffected objects and constraints already within tolerance are not moved.
- Tune tolerances, iteration caps, `auto_resolve` and `conflict_policy` (`preserve_conflicting` or `reject`) via `configure_contact_solver`, or run `solve_contact_constraints` explicitly. Inspect live residuals and conflicts in MCP with `bleshy_inspect` using `{"mode":"contacts"}`, or declare contacts in pipe DSL using `| rests_on <target|ground>` and `| flush_to <target> <side> [against|coplanar] [offset]`.

## Multi-view generation validation

Evaluate generated or edited assemblies from six standardized viewpoints (`three_quarter`, `front`, `back`, `left`, `right`, and `bottom`) under consistent framing and lighting, combining per-view visual analysis with 3D geometric, connectivity, intersection, and surface-contact validation. Try the [multi-view validation example](../examples/multiview-validation.json) with `bleshy batch examples/multiview-validation.json`.

```json
{"op":"validate_multi_view","resolution":256,"backend":"cpu_only","output_dir":"out/check","contact_sheet":true}
```

For example, the same `wooden chair` at Standard quality and seed 42 has 1,800 triangles in both runs. The old legs extended into the gold feet. The fitted legs end on the same plane where the feet begin. Compare the side views and the underside in these CPU renders.

| Before · four intersections | Fitted · zero flagged intersections |
| --- | --- |
| ![Six views of the original chair with overlapping legs and feet](milestone7/chair-before.png) | ![Six views of the chair with fitted legs and feet](milestone7/chair-fitted.png) |

- Runs efficiently on CPU-only systems by default (`"backend": "cpu_only"`) with optional GPU acceleration (`"auto"` or `"gpu"`). Evaluation operates on a read-only clone and leaves the live scene, lighting, cameras and undo history untouched.
- Combines image-space silhouette cohesion, framing, exposure, contrast and edge-density metrics with 3D manifold/boundary-hole clustering, assembly connectivity BFS (detached/floating parts), AABB+BVH narrow-phase intersection detection, surface-contact constraint validation and primary-camera occlusion raycasting to flag defects hidden from the primary view (such as incomplete backs or unsealed undersides).
- Returns an aggregate `0..=100` score broken down across `visual_score`, `geometry_score`, `assembly_score`, `intersection_score` and `contact_score`, along with structured per-defect diagnostics and optional per-view PNGs, status-annotated contact sheets and JSON reports.
- Invoke via CLI (`bleshy validate asset.bscene.json --multiview --out out/check --resolution 256 --backend cpu`), MCP (`bleshy_inspect` with `{"mode":"multiview","resolution":192,"backend":"cpu"}`), or pipe DSL (`validate_multiview 192 cpu`).

## Rust and architecture

Use the workspace path dependencies bleshy-commands and serde_json. The [native command tests](../crates/bleshy-commands/tests/alpha.rs) demonstrate the Rust interface and rollback. Run `cargo test --locked -p bleshy-commands --test alpha`. The desktop delegates commands to isolated workers. The CLI and MCP use the same dispatcher without requiring a GUI. Scene objects refer to mesh and material IDs and carry local transforms.

## Optional models

Ordinary generation works offline. The Models panel checks local pack files. The separate [lab guide](milestone6/README.md) describes DINOv2 similarity and Depth Anything depth estimates. These workers require a compatible Python environment and separately licensed weights. TripoSR reconstruction remains experimental. No automatic download or remote inference is required. Check weight licenses before commercial use. Never commit chat credentials, user references or model caches.
