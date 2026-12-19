# Bleshy Studio ? Milestone VI archive

For the current interface and controls see the [Milestone VII guide](milestone7/README.md).

Build the desktop app with Rust 1.95 or newer. Run these commands from the workspace root.

```powershell
cargo test -p bleshy-desktop
cargo build --release -p bleshy-desktop
```

On Windows, double-click `target/release/bleshy-desktop.exe`. It can live next to the optional `bleshy.exe` CLI. The executable contains its engine, hidden worker and stdio MCP server. No browser, web server or terminal is required. The desktop build uses eframe 0.38, winit and wgpu 30 for window presentation. Bleshy's engine renders through its existing wgpu 31 or CPU path. The preview crosses this version boundary as a PNG. Window presentation still requires a working graphics adapter or software adapter. Linux and macOS builds have not been tested.

## Local workflow

- **Create** opens the most recent completed revision or generates a sample radio on first use. Enter a supported subject, try a suggested brief, or drop a GLB, OBJ or Bleshy scene on the canvas.
- **Edit** selects a named mesh, applies relative translation and scale, and optionally replaces its finish. Each change saves a new scene, GLB and render. Use Previous to revisit earlier revisions.
- **Render** offers five passes at 384, 768 and 1536 pixels. Select CPU rendering to bypass GPU scene rendering. Use the view buttons for new renders and the wheel to zoom the image. This is a rendered preview with preset camera positions.
- **References** keeps up to eight PNG or JPEG thumbnails in memory. Use a sampled color to prefill the Edit finish. This does not fit geometry to images.
- **Models** lists the research catalog and discovers up to 64 weight files in one local directory. Discovery does not validate, install or run a model. Neural qualification is separate.
- **Chat** is disabled by default. To opt in, set `BLESHY_CHAT_URL` to a trusted OpenAI-compatible chat completions endpoint, `BLESHY_CHAT_MODEL` to a model identifier and optionally `BLESHY_CHAT_KEY` in the launching environment. HTTPS is required outside loopback. Only the conversation and a fixed instruction are sent when you submit. Review a reply before choosing Use as brief. No live provider was configured in the Windows test.
- **MCP** copies the configuration for a client to launch this executable with `--mcp`. Sessions are independent. Exchange scenes through saved files. The UI does not edit a client's configuration.
- **Workflows** runs Bleshy DSL in a fresh scene. Only run trusted scripts. The worker has the user's file permissions and cannot undo external files written by a script.

## Recovery and limits

One child process runs at a time, with four Rayon threads, a 120-second deadline and a 60-second chat timeout. Cancel or normal app shutdown terminates and reaps the running child. The engine budgets include 300,000 triangles and vertices, 128 MiB imports and 256 MiB of scene textures. These are application limits, not an operating system memory sandbox.

Revisions live under `%LOCALAPPDATA%\Bleshy\Studio` on Windows or `$HOME/Bleshy/Studio` elsewhere. The app only reopens completed revisions with a ready marker. Interruptions can leave incomplete directories. Revisions remain on disk until manually removed. Copy paths from the header or Render panel to keep project files elsewhere.

## Verification

The native integration tests use redirected stdio and a hidden Windows child. They check MCP discovery, CPU generation, saved files, a part edit and isolation of a rejected workflow. A unit test checks chat URL restrictions. For Windows visual checks, debug builds accept `BLESHY_STUDIO_SCREENSHOT` as an output PNG path and exit after capture. Set `BLESHY_LIGHT=1` or `BLESHY_COMPACT=1` to test the other theme or the minimum desktop window size.

## Optional local perception

In Models, enter the absolute path to a trusted Python 3.11 interpreter with the [offline lab dependencies](milestone6/README.md) and the directory containing the model, config and preprocessor. The interpreter is executable code. Use your own environment. You can also supply its path through BLESHY_PYTHON.

In References, add a PNG or JPEG of up to 16 megapixels. Expand Local analysis. Use the DINOv2 Small directory for Compare with current render or the Depth Anything V2 Small directory for Estimate relative depth. Each explicit request starts one isolated Python child, checks the expected checkpoint digest and runs offline on four CPU threads. Depth appears as another reference. The cosine score estimates visual similarity. Neither action changes geometry. The app has no automatic model download or GPU inference switch yet.

## Editing roadmap

1. **Viewport and selection.** Share camera state across the preview and final renderer. Add orbit, pan, dolly, frame selection, mesh picking and a synchronized outliner with lock and visibility controls.
2. **Object editing.** Add move, rotate and scale gizmos with local and world axes, snapping, numeric values, undo and redo. Keep object IDs stable across edits and show whether a material is shared.
3. **Mesh and material editing.** Add vertex, edge and face selection, extrusion, bevels, mirror and subdivision previews, linked material editing, UV inspection and texture slots. Verify each operation through headless commands and round-trip export.
4. **Character tools.** Add brush sculpting, curve-based hair guides, rig fitting, skin weights and pose controls. Gate animation and keyframes on reliable rig export.
