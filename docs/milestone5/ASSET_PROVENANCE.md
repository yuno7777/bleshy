# Imported study references

See ASSET_INVENTORY.md for the later local archive review. The optional portrait example adapts the MakeHuman head from the separate reference collection. [references.json](references.json) records the six unchanged assets, source revisions, byte sizes, hashes, rights and ignored cache paths. All six passed native import and scene inspection through release stdio MCP. This establishes readability only. Two represent whole humanoids, one is an isolated skull and three are objects. A third independent full human remains outstanding.

The [MakeHuman licence, section C](https://github.com/makehumancommunity/makehuman/blob/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/LICENSE.md) and the OBJ header specify CC0 for the base mesh. No application code was acquired. The [Khronos per-model declarations](https://github.com/KhronosGroup/glTF-Sample-Assets/blob/6927e3f720516e33929f0361d564a2c075f4b3d2/REUSE.toml) mark ScatteringSkull, Lantern, WaterBottle and Avocado CC0. [RiggedFigure](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/6927e3f720516e33929f0361d564a2c075f4b3d2/Models/RiggedFigure) is copyright 2017 Cesium, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), unchanged. Preserve credit, source, licence and change notices on reuse. Excluded BrainStem, CesiumMan and DamagedHelmet for additional licence conditions. Asset terms remain separate from Apache code.

Acquisition was a local one-off study. Only pinned raw.githubusercontent.com HTTPS paths were fetched with a public DNS address pinned, redirects disabled, timeout and byte caps (250 MiB per file, 1 GiB budget). Checked response MIME, OBJ directive subset or GLB v2 lengths and JSON/BIN structure, rejected external image/buffer URIs and accepted no archives. No automatic downloads in the product. Verify each local file with Get-FileHash before reusing it.

## Landmark evidence

[Measurements](makehuman_landmarks.json) use original OBJ coordinates. Collect unique one-based position indices referenced by faces per group. Take the body bounds from the body group alone, excluding clothing proxies and joint helpers. Average each joint group's positions to estimate its marker. The entire imported OBJ includes helper geometry, so its bounds overestimate stature.

Crown to jaw marker spans 2.30055 units. Eye separation divided by this span is 0.2675 and crown to eye level is 0.5247 of that span. Shoulder joint separation is 0.2014 of body height. These are proportions of one posed reference, suitable as adjustable starting values only.
