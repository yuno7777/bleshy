# Bleshy CLI Reference

`bleshy` is a pure-Rust, headless-first CLI designed for both human engineers and AI agents. All commands emit structured JSON to `stdout` and diagnostic logs to `stderr`.

## Subcommands

### `bleshy info [--probe-gpu]`
Prints engine version, Apache-2.0 license metadata, supported asset formats (`.glb`, `.gltf`, `.obj`, `.stl`, `.bscene`, `.bscene.json`), and all 22 starter material preset slugs without waking GPU drivers. Pass `--probe-gpu` to enumerate hardware GPU adapters/backends (`Vulkan`, `Dx12`, `Metal`).

### `bleshy exec <command.json | '{...}'>`
Executes one typed JSON `Command` (either a file path or inline JSON) through `CommandEngine` and prints a `CommandResponse` JSON envelope with `operation_id`, `revision`, `summary`, `data`, `warnings`, `error`, and `metrics`.

### `bleshy batch <script.json> [--stop-on-error=true]`
Executes a JSON array of `Command` objects inside a single process invocation and returns `responses` plus `AgentTelemetry` (`total_commands`, `failed_commands`, `total_command_bytes`, `total_response_bytes`, `total_duration_ms`).

### `bleshy inspect <asset>`
Loads `.glb`, `.gltf`, `.obj`, `.stl`, or `.bscene.json` (respecting `ResourceBudgets`) and reports object counts, vertex/triangle counts, unique/boundary/non-manifold edges, surface area, closed volume, AABB, normal consistency, aspect ratio stats, and CPU memory bytes.

### `bleshy validate <asset> [--self-intersections] [--multiview] [--out <dir>] [--resolution 256] [--backend cpu|gpu|auto]`
Runs the 14-category geometry validator (`validate_mesh`), optionally enabling BVH triangle-triangle self-intersection checks. Pass `--multiview` to run the standardized 6-view visual + geometric generation validation pipeline (`three_quarter`, `front`, `back`, `left`, `right`, `bottom`) with detached-component, intersection, surface-contact, and hidden-defect diagnostics, optionally saving per-view PNGs, a labeled visual contact sheet, and a JSON report to `--out`.

### `bleshy convert <input> <output>`
Converts validated geometry/scenes across `.glb`, `.gltf`, `.obj`, `.stl`, and `.bscene.json`.

### `bleshy render <input> --out <png> [--width 768] [--height 768] [--pass final_color] [--view three_quarter] [--transparent]`
Headlessly renders any supported scene or mesh to PNG. Supported `--pass` values: `final_color`, `unlit_base_color`, `depth`, `world_normals`, `object_id`, `material_id`, `silhouette_mask`, `wireframe`, `ambient_occlusion`. Supported `--view` values: `front`, `back`, `left`, `right`, `top`, `bottom`, `three_quarter`.

### `bleshy demo <phase2 | phase3 | phase4 | milestone1> --out <dir>`
Runs the reproducible Phase 2 (7 procedural assets), Phase 3 (GPU PBR/toon/shadow/instancing/diagnostic gallery), Phase 4 (22-preset library, fabric/wood/archway/SDF/high-to-low normal baking gallery), or Milestone I (full 19-step end-to-end command pipeline) demonstrations and writes assets, PNG renders, contact sheets, and JSON reports into `--out`.
