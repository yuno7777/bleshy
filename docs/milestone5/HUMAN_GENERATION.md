# Procedural humans

Start `target/release/bleshy.exe mcp` and submit either line to an empty scene.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"bleshy_exec","arguments":{"dsl":"character Guide hoodie"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"bleshy_exec","arguments":{"command":{"op":"create_character","name":"Scout","hair":"#432922","coat":"#26454F","stylization":0.48,"hair_length":0.2,"outfit":{"build":-0.2,"stride":0.25,"hem":0.12,"belt":true,"cargo":true}}}}}
```

The DSL also accepts jacket, adventurer and cyber. Outfit build ranges from -1 to 1, stride and stylization from 0 to 1, hem from 0 to 0.48 and hair length from 0.08 to 0.44. Hood, belt, cargo and cyber are switches. The engine constructs a candidate scene with a named parent and individually editable children. Invalid colors, invalid parameters and insufficient budgets leave the original untouched. One undo removes the outfit and head together. The command has no base-mesh dependency. Its eyes and face remain stylized.

## Optional derived head

After following CHARACTER_GENERATION.md, run `character Guide jacket portrait`. The last word selects the local straight-fringe bust. In JSON, set `portrait_path` to the generated bust's relative portrait.bscene.json path. This also supports the layered bust. The command selects the editable head, eyes, brows, hair and mouth meshes, fits them to the dressed body and returns mode base_mesh_derived. Hair length 0.23 preserves the generated cut. Stylization sets the uniform head scale in this mode. Build the bust again to change its facial geometry. A missing file fails instead of substituting a procedural head. The real-time renderer does not use the studio shader.
