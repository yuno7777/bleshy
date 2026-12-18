# Local asset analysis

Run `cargo run -p bleshy-cli -- mcp`. Send these JSON-RPC lines over stdin. For an imported scene, replace the first DSL request with a `bleshy_exec` command such as `{"op":"import_asset","path":"out/reference.glb"}` and use `{"op":"inspect_scene"}` to find a mesh object's name or ID. OBJ and STL import directly return an object ID.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"bleshy_exec","arguments":{"dsl":"box 1.6 0.5 0.8 as base"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"bleshy_exec","arguments":{"command":{"op":"analyze_asset","name":"base","landmarks":[{"name":"top","position":[0,0.25,0],"confidence":1.0}]}}}}
```

Read `result.content[0].text` as JSON. Check `ok` first. Use either a unique object name or `object_id`. For a volumetric bounding box, pass `data.blockout` back as a command to generate a separate editable box from measured dimensions. This copies only local extents and center. It cannot reproduce the subject, material, pose or placement in a hierarchy.

## What the measurements mean

- The command examines one evaluated mesh in local coordinates and uses the existing geometry budgets. CPU memory scales with vertices and edges. The response contains no vertex arrays. Parent ID, first eight resolved material slots and a histogram of positive skin weights per vertex (zero through four) describe available scene data. Missing skin means unknown.
- Exact coincident positions are welded for connected components, edge incidence and maximum valence. This joins split normals but may merge touching parts. Components include isolated vertices. Boundaries may be intentional. Mean unsigned dihedral uses the first two nondegenerate incident faces when both are valid. It approximates bending on manifold surfaces.
- UV connectivity uses position and UV pairs. Point contact can join charts. Density is the square root of summed absolute UV triangle area divided by local surface area. Multiply by square texture resolution for approximate texels per unit. Missing or zero-area UVs yield null.
- Mirror match is the fraction of occupied vertex cells having an X-reflection across the bounds center at a grid spacing of 0.0001 times the longest dimension. This measures sampling symmetry only.
- Landmarks are supplied observations with caller confidence in [0,1], up to 32 labels of 64 bytes each. They are returned with the analysis for external storage. No anatomical inference is implied.
- The importer rejects declared Draco, meshopt and BasisU compression before loading buffers. Convert compressed files offline to uncompressed GLB with ordinary PNG/JPEG textures. FBX and BLEND require optional external conversion.

The existing `bleshy_discover` knowledge catalog remains a keyword lookup. Automated edge-loop identification, skeletal landmark recovery, BVH attachment analysis, persistent annotated recipe indexing, confidence-based retrieval and cross-asset deformation transfer remain open. Import fidelity remains limited to the existing importer.
