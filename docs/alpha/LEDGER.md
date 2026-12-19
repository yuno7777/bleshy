# Alpha execution ledger

Baseline 7b9d857. The earlier 38-prompt pilot produced 36 structurally valid exports but only one plausible held-out object. Studio and High often look alike at room scale.

| Track | Audit and decision |
| --- | --- |
| Generation | Replace category precedence for compound subjects. Separate instrument functions and reuse construction modules. |
| Environments | Add connected shells and usable interior cameras to existing groups. Avoid resetting the camera or rejecting unrelated locked regions during edits. |
| Editing | Preserve primitive sources. Test upgrade of missing detail, material changes, grouping, checkpoints and rollback. |
| Interfaces | Keep one command dispatcher. Studio workers already isolate jobs. Check viewport transforms, persistence, variants and MCP discovery. |
| Costs | CPU viewport expands shared geometry. Measure GPU draw instancing independently. Two wgpu versions support separate engine and eframe paths. Avoid dependency churn before freeze. |
| Verification | Freeze Windows builds, score intent separately, retain weak and failed cases. Verify workflows A-I, QA, licensing and security before cleanup. |

Character generation remains unchanged. No publication, history changes, packaging or cleanup in this milestone.

## Local command guide

Use the existing JSON command dispatcher through the CLI, Studio custom workflow arrays or the MCP tool `bleshy_exec`. Replace example IDs with returned IDs. All commands in a sequence share one scene.

```json
{"op":"generate","intent":"Connected interior bedroom","quality":"standard"}
{"op":"inspect_regions","parent":"ROOT_ID","limit":8}
{"op":"inspect_regions","query":"mattress","offset":0}
{"op":"refine_scene","root_id":"ROOT_ID","intent":"add television opposite the bed"}
```

The parent filter covers immediate children. Search without a parent covers all named objects. Follow the returned next offset. Room additions test a bounded set of positions against visible mesh bounds in the main room. Use `opposite the bed` or `opposite bed` only in a room with one recognized bed. Missing, unsupported or ambiguous targets return an error without changing the scene or undo history. Omit the placement for automatic positioning. Review the result after moving walls or resizing a room.

```json
{"op":"generate_variants","version":1,"source":"local","count":5,"request":{"intent":"industrial chair","name":"Seat","color":"#48636A","seed":10,"quality":"standard"}}
{"op":"export_recipe","object_id":"VARIANT_ROOT_ID"}
```

The version 1 request accepts the same native parameters as generate, disallows portraits and head fits, and accepts one to eight sequential seeds. The entire collection shares the request limits. Dry-run with `validate_only:true` to construct in isolation without committing. Save the returned recipe JSON and pass it back as a command. Set a fresh name when appending to the same project. Provenance is user-supplied. It grants no license rights. Seeds affect chair slats, radio handles, foliage and surface patterns. Other families can repeat. Recipe export captures original construction parameters only. Use native projects to preserve later edits.

```json
{"op":"generate","intent":"oak oscilloscope","quality":"draft","detail_allocation":"uniform"}
{"op":"create_checkpoint","label":"blockout"}
{"op":"set_generation_profile","object_id":"ROOT_ID","quality":"studio"}
{"op":"restore_checkpoint","checkpoint_id":"CHECKPOINT_ID"}
```

For new native asset roots, raising the highest previously built level replays construction in an isolated scene and matches child names under each parent. It keeps IDs, assigned replacement materials and manually moved parts. Renaming or deleting generated parts may cause equivalent components to be added back. Simplification retains construction data and can keep secondary parts. Groups, legacy scenes and whole environments use scoped primitive regeneration. Lock-protected selections reject the operation atomically. Take a checkpoint before changing quality on a mesh with hand-edited vertices.

In Studio, select a mesh in Object mode. Choose Part or an ancestor beside Move, Rotate and Scale. Drag the axis handle and release to commit. The on-screen handle is anchored at the picked part. Rotation and scale use the target origin. Deeply nested rotated groups need additional axis testing.
