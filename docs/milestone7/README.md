# Bleshy Studio · Milestone VII preview

Open **bleshy-desktop.exe**. The graphical application owns its hidden workers. No browser, local server or manually started service is involved. Core generation works offline. The project remains Apache-2.0. Model weights and downloaded human assets are excluded from the portable build.

## Getting started

1. Select Create and describe one subject. Try “mint camera”, “copper desk lamp”, “oak bookshelf”, “fox” or “silver anime explorer with twin buns and glasses”. The triangle cap is a hard ceiling. Style words are character cues. Unsupported details may be ignored.
2. Add PNG or JPEG references under References. Select a filename to make it active and enable the reference palette to sample a color. Drop a scene or model to open it. Saving a copy uses Ctrl+S. Opening uses Ctrl+O.
3. Drag to orbit, middle-drag, Shift-drag or right-drag to pan and scroll to zoom. Click a part or choose it in the object list. The interactive viewport renders natively at full display DPI through `bleshy-render` (`wgpu` GPU PBR with 4x MSAA, 2048px PCF directional shadows, studio floor shadow catcher, analytic 3D floor grid, resolution-scaled SSAO, subtle HDR bloom, ACES/AgX tone mapping, and smooth GPU silhouette selection outlines), falling back cleanly to pure-Rust multithreaded CPU PBR when no GPU adapter is available. Adaptive resolution scales down during active orbit/pan/zoom drags and restores full native quality as soon as movement settles. Configure presets and toggles from the **Quality** menu in the viewport bar or **Settings > Viewport rendering** (saved to `viewport.json`). Native window presentation uses eframe, winit and wgpu. The Render workspace invokes the same engine for standalone PNG exports and diagnostic passes.
4. Drag a colored handle after selecting Move, Rotate or Scale. Snapping uses 0.05 translation or scale increments and 15-degree rotation. The scale operates on local scale components. Translation and rotation use parent axes or object axes. Nonidentity ancestors are not compensated for world-space manipulation.
5. Choose Model, choose a component mode, then click the component. Move the selection along an axis, inset or extrude one face, or merge one edge. Apply the modifier stack before component editing. Edit operations are committed on worker completion. Ctrl+Z and Ctrl+Shift+Z travel through saved revisions.
6. Choose Materials to apply a finish to the selected mesh. The live viewport shows full PBR finishes, maps, lighting, and shadows immediately. Inspect standalone passes or export PNGs in Render. Export GLB saves a copy of the latest completed revision.
7. For a local proposal, select one mesh, type “brushed brass”, “thicker”, “bevel” or “rebuild supports”, then use Review change and Preview. Accept publishes the rendered revision. Reject keeps the source. Bevel applies to the complete selected object. Use support repair only on an upright single mesh that should stand on four corner supports.

## Creative presets

Open **Create → Creative presets** and choose **Indie game**, **Retro game**, **Low poly game**, **Realistic product**, **Cinematic** or **World kit**. A preset fills in style, purpose, optimization, workspace and PNG framing. Keep your quality, seed and triangle limit. You can change any setting before generating.

Try **Teal tabletop radio with brass trim** with the same quality and seed. Indie uses warmer toon shading and rounder edges. Retro simplifies curved parts and limits each color channel to eight levels. Realistic product uses tighter bevels and fine surface textures where the material and quality allow them.

| Default | Indie game | Retro game | Realistic product |
| --- | --- | --- | --- |
| ![Radio without a preset](preset-default.png) | ![Radio in warm toon colors](preset-indie.png) | ![Radio with a reduced palette](preset-retro.png) | ![Radio in product lighting](preset-product.png) |

Switching workspace tabs changes the controls and sample briefs. It leaves your scene and generation settings alone.

- **General** keeps purpose and optimization in reach. In other workspaces, find them under **Advanced**.
- **Game** shows the current triangle count, a limit for the next generation and a shortcut to edit parts. Set the limit to Auto to use the profile ceiling.
- **Cinema** offers camera angles, 16:9 PNG framing and [360° turntables](#export-a-turntable). Choose **Render settings** for stills. Interior views retain their authored camera.
- **World** exposes placement seed and density. Try **Forest campsite beside a river**, then choose **Next seed** and generate again. Auto density follows quality. [See a generated campsite](preset-world.png).

World kit builds a single editable scene. Studio limits a scene to 300,000 triangles and 1,024 mesh parts. Streaming terrain and video encoding are outside this preview. Save the native scene to preserve lights, cameras and toon settings. Standard GLB viewers can show a different finish.

### Export a turntable

1. Open or generate a standalone asset. In **Create → Cinema**, choose **Studio**, **Front** or **Side**. Hide any parts you want to leave out. The orbit fits the visible model independently of viewport zoom.
2. Choose square or **16:9** framing. **Render settings** controls the size, pass and CPU option. Return to **Create** to choose 24, 48 or 72 frames.
3. Choose **Export 48 PNG frames** (the count follows your selection) and pick a parent folder. Studio creates a new numbered folder such as `Turntable 01`. Import the frames into a video editor at 24 fps for a loop lasting one, two or three seconds.

![Cinema workspace with the turntable controls](preset-cinema.png)

Exporting leaves the current revision untouched. **Cancel** stops the worker. A cancelled job may leave partial frames. Only use a sequence with a complete `sequence.json`. See [command options and resource limits](../INTEGRATION.md#png-turntables).

### Reproduce the preset checks

From the repository root, build Studio and run the [CPU comparison](check_presets.py) with Python 3.

```powershell
cargo build --locked -p bleshy-desktop
python docs/milestone7/check_presets.py target/debug/bleshy-desktop.exe
```

The check uses a fresh MCP process and a Studio workflow for each preset. It compares resolved settings, editable parts, triangle counts, exported GLB geometry and PNG dimensions. Each run writes local evidence under `out/preset-check-*`. Windows CI runs the same check. For a discrepancy, use the failing preset and seed 42, inspect the saved scene and render, add a regression test, then rerun all six cases. Inspect the images separately for framing, surface quality and silhouette changes.

## Export a static prop for Godot

In **Create → Game**, generate an **oak chair**. Open **Export for Godot** and choose a collision mode. Export the visible scene, the selected mesh or its immediate parent group. Hidden parts stay out of the file. The exported prop sits on the ground at the origin. Studio keeps your scene and undo history intact.

![Studio Game workspace with a generated chair and the Export for Godot control](godot-chair.png)

- **One box** is useful for solid props such as crates. It fills in the space between chair legs.
- **Box per part** preserves gaps between separate parts. The boxes follow world axes, so rotated pieces and curved surfaces can have extra collision area. The single-GLB export combines them into one static triangle mesh.

Import the GLB with Godot's default scene import settings. For general viewers, use the regular **Export GLB** button. [See limits and agent commands](../INTEGRATION.md#static-props-for-godot).

### Distance-based detail

Enable **Distance-based detail** in **Export for Godot** and choose what to export. Pick a parent folder. Studio creates a new numbered folder such as `Godot prop 01` and reports how many detail levels it saved. Turn the option off to return to a single GLB.

![Studio's Game export menu with Box per part and Distance-based detail selected](godot-lods.png)

Copy the entire folder into a Godot 4 project, wait for import and drag **prop.tscn** into your scene. Move the camera away to switch to simpler geometry. One static body keeps the same collision shapes at every distance. A simple prop may have just one level. See [switch distances and limits](../INTEGRATION.md#distance-based-detail-in-godot-4).

### Optional Godot smoke test

Create an empty Godot 4 project and copy [godot-chair.json](../../examples/godot-chair.json) and [check_godot.gd](check_godot.gd) to its root. With the Bleshy CLI and Godot on PATH, run these commands in the project directory. Use `bleshy-cli.exe` for the packaged Windows CLI.

```sh
bleshy batch godot-chair.json
godot --headless --import
godot --headless --script check_godot.gd
```

Both files should import with a static body and a seat that stops a downward ray. A horizontal ray below the seat should pass only in the per-part version. Tested with Godot 4.7.2 on Windows x64. Running Studio or exporting a prop does not require Godot.

To check the distance-based version, copy [godot-lods.json](../../examples/godot-lods.json) and [check_godot_lods.gd](check_godot_lods.gd) to the project root. Use a project without an existing `chair` folder.

```sh
bleshy batch godot-lods.json
godot --headless --import
godot --headless --script check_godot_lods.gd
```

The check moves and rotates the chair, tests the seat and leg gap, then verifies three decreasing triangle counts and matching switch points for every part.

## GPU PBR viewport

Studio's interactive 3D viewport renders through the shared `bleshy-render` GPU pipeline with cached mesh/texture uploads, DPI-aware physical pixel resolution, 4x MSAA, PCF shadows, studio cyclorama backdrops, analytic 3D ground grid, SSAO, and smooth silhouette selection outlines. See the [dark studio viewport](viewport-gpu-dark.png) and [light studio viewport](viewport-gpu-light.png).

### If the model looks soft

- **While orbiting, panning or zooming**, Balanced starts at the resting pixel dimensions with 4x MSAA and post-tonemap edge antialiasing on a GPU. It keeps motion effects lightweight and can step down to 70% resolution and 1x MSAA with FXAA 3.11 when rendering slows. For full effects throughout the move, open **Quality** and disable **Adaptive resolution while moving**, or choose **Ultra**. This can cost more GPU time.
- **While stationary**, compare **Solid** and **Material**. If only the material looks soft, use a higher generation quality for a new asset. Standard, High and Studio can generate 128, 256 and 512 pixel square textures respectively. Memory optimization caps them at 64 pixels. Draft skips textures, Lightweight uses 32 pixels, and the Indie and Retro styles keep flat finishes.
- Opening a saved project preserves its existing maps. Changing viewport quality affects the preview only. Save a separate copy before regenerating a surface.

The [previous view](surface-before.png) and [updated view](surface-after.png) show the same 1,800-triangle oak chair at 125% display scaling. Both use Standard generation and the Balanced viewport. Open at full size to compare the slats and seat. Higher resolution maps also increase memory and export size. A 128 by 128 RGBA texture uses 64 KiB before mipmaps, compared with 16 KiB at 64 by 64.

#### How Balanced responds to motion and edge quality

Studio resolves 4x MSAA subsamples individually after tone-mapping and linear-to-sRGB encoding, preventing bright light-theme backdrops, white walls, and specular rims from collapsing anti-aliased edge steps into staircases. A dedicated display-sRGB FXAA 3.11 edge-span pass smooths shallow-angle slopes without sub-pixel texture blur when 4x MSAA is active, while geometric normal-variance specular AA, foreground-masked bloom, silhouette-safe SSAO, 16x anisotropic filtering, and 1:1 nearest presentation preserve crisp interior detail.

Studio measures each interactive GPU render, including readback. If two consecutive renders take more than 16.7 ms each, or one takes more than 33.3 ms, Studio drops the next interactive frame to 70% of the resting width and height with 1x MSAA and sRGB FXAA 3.11. Four consecutive renders under 6 ms restore full dimensions and 4x MSAA. The gap between thresholds helps avoid switching back and forth. After 85 ms without a camera move, Studio requests a settled redraw with the enabled effects.

Compare the [previous orbit](motion-before.png) and [updated orbit](motion-after.png) at full size. These native Studio captures show the same chair at the same point in a scripted orbit. The earlier frame rendered at 353 by 314 pixels (1x MSAA) and the updated frame at 504 by 449 (perceptual 4x MSAA + sRGB edge-span FXAA 3.11). Drawing more pixels and samples can increase redraw time.

Performance mode and CPU fallback keep their existing reduced scales. The optional `BLESHY_PROFILE` report records each motion frame's width and height in `viewport.interactive_sizes`, in the same order as `interactive_ms`. Automated `BLESHY_STUDIO_SCREENSHOT` captures spawn off-screen without taking focus or showing a taskbar button.

## Scene chat (experimental)

Choose **Settings > AI provider**. Native generation remains offline. See the [provider settings](ai-provider.png) and [chat panel with sample messages](scene-chat.png). Press Enter or use the arrow to send. The stop button cancels a pending response.

- **Codex** uses the installed Codex CLI and its ChatGPT sign-in. Run `codex login` separately, then choose **Check sign-in**. Leave Model blank for the CLI default. Tested with CLI 0.179.0 on Windows x64. Studio uses the Codex app-server over child stdio and checks for a ChatGPT account before sending messages. Each turn is temporary and read-only, with configured MCP servers, shell tools, plugins, web search, hooks and subagents disabled for the turn. Codex still reads local configuration, so use a trusted installation. Usage counts against your account.
- **OpenAI API** uses a separately billed API key and a Chat Completions model ID. The masked key is session-only. Forget it in Settings or switch providers. Studio saves the provider choice and model ID. There is no automatic billing fallback.
- **Configured endpoint** retains the existing environment option. Set `BLESHY_CHAT_URL`, `BLESHY_CHAT_MODEL` and optionally `BLESHY_CHAT_KEY` before launching. HTTPS is required outside loopback. This mode sends conversation text only and keeps temporary history.

Codex text appears as it arrives. [See the in-progress view with sample text](codex-stream.png). Stop discards the partial reply and leaves your draft available for retry. Edit proposals stay hidden until the turn succeeds and Studio validates the response. OpenAI API and custom endpoints still return complete replies.

Select a part, open **Chat** and try **Give this dial a brushed brass finish**. Choose **Preview finish** for a valid proposal, then accept or reject the rendered revision. The original part must still be selected. Accepting replaces textures with an opaque, non-emissive finish. Ctrl+Z restores the prior revision. Copy a plain reply into Create with **Use as brief**.

Codex and OpenAI API can propose one edit per turn. Preview it, check the target and the rendered result, then choose **Accept** or **Reject**. Only Studio supplies the target ID. A new revision clears the proposal. [See a bedroom preview with a sample chat reply](scene-edit.png).

| Try asking | Scope |
| --- | --- |
| Make the dial 25% wider along X | Selected part only. Relative scale factors range from 0.5 to 2 per local axis. |
| Move this part up 0.1 units | Offset along parent axes, up to one unit per axis. |
| Bevel the selected part | Adds a two-segment edge modifier with width 0.01. |
| Switch this bedroom to night lighting | Generated environments support day and night lighting presets. Check the rendered result in Render. |
| Move the desk closer to the window | Layout presets also include a larger desk, worktop clutter and more spacious architecture. These require compatible regions. |

Check for overlaps before accepting. Layout changes use preset transforms, and the model cannot inspect clearance or see the viewport. A night preset changes lights without changing the sky or exterior. Configured custom endpoints remain text-only.

Codex and OpenAI API receive recent conversation pairs (about 48 KB maximum), the question, scene title, selected part name, part count and whether the scene is a generated environment. Studio saves completed turns in separate plain-text transcripts under the local Studio profile's `chats` folder once a scene exists. Keep secrets out of messages. Start a new project before changing accounts on a shared device. Startup and undo/redo restore history. Exporting a scene does not transfer chat files. The model does not see the full transcript on long threads, images, mesh data or the results of manual edits.

## Capability matrix

| Area | Available | Limits |
|---|---|---|
| Scene | Open, drag and drop, new, autosaved revisions, recent thumbnails, save a copy, export, undo and redo | History spans local sessions. Ready markers exclude incomplete jobs. No project database or revision pruning |
| Viewport | DPI-aware GPU (`wgpu`) PBR viewport with cached GPU meshes/textures, 4x MSAA, 2048px PCF shadows, studio floor shadow catcher, analytic 3D floor grid, SSAO, bloom, ACES/AgX tone mapping, Material/Solid/Wireframe + Normals/Depth/AO/Unlit inspection passes, adaptive drag resolution, smooth GPU selection outlines, sub-pixel raycast picking, 3D gizmos, persistent quality presets (`viewport.json`), and automatic CPU PBR fallback | Frame transfer uses a readback copy into egui texture rather than zero-copy shared wgpu device (pending upstream egui-wgpu alignment to wgpu 31). No custom HDRI loader UI in the viewport popover yet |
| Outliner | Search, visibility, isolate, reveal, selection, context menu, duplicate, lock, parent and detach | Flat mesh list. Visibility is viewport-only. Duplication shares geometry until mesh changes. No nested collections or drag reparenting |
| Mesh | Single vertex, edge, face and object selection, positive component offsets, face extrusion and inset, edge merge, normals, subdivision, mirror, array, bevel stack and pairwise booleans | No box or multi-selection, vertex snap, dissolve, loop cuts, per-edge bevel, modifier reordering, constraint or rig inspector |
| Materials | Base, metal, roughness, emission, opacity, albedo and normal image slots, presets, rendered preview | Slot zero replacement. UVs required. No shader graph |
| AI | Local parsing and scoped edits with approval, optional provider chat, image palette and optional local similarity or depth | No URL ingestion, API streaming, general agent tool loop or automatic anatomy repair. Locks protect direct mesh and object commands, not every indirect change through parents, materials, scene replacements or scripts |
| Models | Scan, select trusted interpreter, run pinned DINOv2 or Depth Anything on CPU, import existing TripoSR GLB | No bundled packs, unrestricted model loading, automatic remote requests, GPU qualification or in-app TripoSR inference |
| Library | Recent saved revisions, search, thumbnail cache and import | No licensing database, category management or automatic clearance |
| Distribution | Windows desktop, CLI and stdio MCP | Unsigned preview. Linux and macOS unverified. Window presentation requires a compatible hardware or software adapter |

## Generative intelligence

The native builder adds optics, lighting, casework and quadruped families. Parts are editable. Structural details are assembled explicitly, including a nested lens barrel, articulated lamp arms, shelving and fittings. Character prompts now control hair length and color, twin buns, and spectacle rims, temples and bridge. The bounded joint-ratio presets remain based on the [local human survey](../milestone6/README.md). Existing facial topology remains a limitation. These are procedural designs with constrained vocabulary.

| Route | How to use |
|---|---|
| Native | Create or send generate_asset through bleshy_exec |
| Asset-informed | Choose Character with bust for the compatible portrait adapter. For arbitrary named parts use portrait_path and head_fit through MCP |
| Pretrained | Run the [offline probe](../milestone6/tripo_probe.py) separately and select Import TripoSR draft for the GLB |
| Hybrid | Run [reference_trial.py](../milestone6/reference_trial.py) with --engine pointing to bleshy.exe for DINOv2 candidate ranking and localized material replacement |

### Structural qualification

The retained TripoSR reconstruction is a single watertight component. Watertightness did not ensure complete supports. The lower surface is uneven, so the tool bins local Y coordinates, identifies a dense elevated section and probes four inset footprint zones. A missing low contact with nearby upper geometry produces an independently editable support. The method never checks a particular filename, object name or prompt ID. It assumes a Y-up local frame and a rectangular support layout. It cannot infer correct design intent from a silhouette alone. Added posts are plain and may overlap or miss uneven surfaces. Do not apply repeatedly to the same source mesh. This is a structural hypothesis, not recovered hidden detail.

![Native samples and support comparison](gallery.png)

The [trial](trial.py) uses frozen engine copies, neutral studio lighting, three views and a common 100,000-triangle ceiling. The before comparison uses the Milestone VI candidate. A common ceiling does not equalize exact triangle counts. The gallery is a developer smoke test with known prompts. The chair example uses the earlier real inference output. No new TripoSR inference or model quality score is implied. The separate [Milestone VI lab report](../milestone6/README.md) describes pinned models and measured resource use.

## Interface system

The 52-point rail uses 36-point vector targets with text tooltips. The workspace pairs a flexible center with a resizable inspector and an object list that yields space on smaller windows. Colors use graphite #17191C, inspector #222428, rail #12151B and mint #84D3B9. The light palette uses a cool white inspector, light gray canvas and dark type. The common button spacing is 7 by 4 points and the form rhythm is 6 to 7 points. Panel headings use 16-point emphasis. Error feedback appears on submission. Theme choice persists. High DPI follows egui logical units.

## Commands and verification

Run bleshy.exe mcp or bleshy-desktop.exe --mcp. Send these examples individually through bleshy_exec with an ID from the active scene.

```json
{"op":"generate_asset","intent":"mint camera","max_triangles":100000}
{"op":"edit_region","object_id":"<id>","action":"extrude","face":0,"amount":0.02}
{"op":"edit_region","object_id":"<id>","action":"supports"}
{"op":"finish_part","object_id":"<id>","color":"#CD994E","metallic":0.9,"roughness":0.35,"opacity":1,"emission":0}
```

Other edit_region actions include move_x, move_y, move_z, merge, inset, duplicate, normals, lock and unlock. Supply vertices as an array of editable vertex indices. The finish command accepts optional albedo and normal paths. Use the same engine commands for booleans, modifiers and transforms. The desktop publishes successful worker results using revision directories. MCP clients own independent in-memory sessions.

Build with Cargo and Rust 1.95 or newer. Run cargo test -p bleshy-commands -p bleshy-desktop. For optional inference setup see the [worker guide](../desktop.md). For UI verification use windows_qa.py with an executable path after trial.py has produced fixtures. Test data and model weights stay outside Git.

