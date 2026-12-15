# Skill: Headless Rendering & Lighting

## Purpose
Configure deterministic studio cameras, lighting presets, quality tiers, multi-angle contact sheets, and headless PNG output on Vulkan/DX12/Metal GPUs.

## Relevant Commands
- `set_lighting_preset`: `neutral_inspection`, `studio_product`, `soft_portrait`, `outdoor_daylight`, `dramatic_cinematic`, `stylised_character`.
- `frame_camera`: automatically centers and distances active camera on scene bounds from `front`, `back`, `left`, `right`, `top`, `bottom`, or `three_quarter`.
- `set_camera`: explicit `position`, `target`, `fov_y_deg`.
- `render_view`: `output_path`, `width`, `height`, `pass`, `quality` (`preview`, `standard`, `high`, `diagnostic`), `transparent_bg`.
- `render_multi_angle`: renders all 6 standard angles and optionally composes a contact sheet PNG.

## Tested Example
```json
[
  { "op": "set_lighting_preset", "preset": "studio_product" },
  { "op": "frame_camera", "view": "three_quarter", "margin": 1.25 },
  { "op": "render_view", "output_path": "out/preview.png", "width": 512, "height": 512, "quality": "preview" }
]
```

## Resource Considerations & Limitations
- Use `quality: "preview"` (`512x512`, 1x MSAA + FXAA) during iterative agent loops, then `standard` or `high` (4x MSAA + SSAO + bloom) for final delivery.
- Transparent objects are sorted back-to-front per object (not order-independent transparency).
