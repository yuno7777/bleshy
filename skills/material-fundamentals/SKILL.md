# Skill: Material Fundamentals & Colouring

## Purpose
Create, reuse, and incrementally edit decoupled materials, material layers, and colour gradients without regenerating mesh geometry.

## Relevant Commands
- `create_material`: create a custom PBR material (`name`, `base_color_hex`, `metallic`, `roughness`).
- `create_material_from_preset`: instantiate any of the 22 built-in presets (`brushed_steel`, `polished_steel`, `aluminium`, `gold`, `copper`, `painted_metal`, `plastic`, `rubber`, `glass`, `ceramic`, `wood`, `stone`, `concrete`, `leather`, `cotton`, `denim`, `silk`, `skin`, `hair`, `anime_skin`, `anime_hair`, `stylised_clothing`).
- `assign_material`: bind `material_id` to `(object_id, slot)`.
- `set_base_color`: update `#RRGGBB` sRGB color directly.
- `adjust_pbr`: tune `metallic`, `roughness`, `opacity`.
- `add_material_layer` / `apply_gradient`: layer curvature edge wear, crevice dirt, noise mottling, stripes, or linear gradients (`from_hex`, `to_hex`, `angle_deg`).
- `inspect_material` / `export_material`.

## Tested Example
```json
{ "op": "create_material_from_preset", "name": "trim_gold", "preset": "gold" }
```

## Common Failure Cases & Corrective Actions
- **Material edit didn't change appearance**: If a baked `base_color` texture is attached, re-run `bake_material` or clear the texture slot after editing layers/base color.
- **Invalid hex string**: Provide `#RRGGBB` or `#RRGGBBAA` (e.g., `"#24262B"`).
