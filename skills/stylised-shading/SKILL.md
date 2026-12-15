# Skill: Stylised & Anime Shading

## Purpose
Produce crisp cel/toon shaded assets with quantised diffuse ramps, artist-controlled shadow hue shifts, rim lighting, stylised specular highlights, and inverted-hull outlines.

## Relevant Commands & Presets
- `create_material_from_preset` with `anime_skin`, `anime_hair`, or `stylised_clothing` (automatically enables `shading_model = toon`, calibrated `toon_params`, and outlines).
- `set_lighting_preset` with `stylised_character` for clean key/rim cel illumination.
- `apply_gradient` to add root-to-tip tonal transitions on hair or garments.

## Tested Example
```json
[
  { "op": "set_lighting_preset", "preset": "stylised_character" },
  { "op": "create_material_from_preset", "name": "hero_hair", "preset": "anime_hair" }
]
```

## Common Failure Cases & Corrective Actions
- **Outlines look too thick on small objects**: Outlines extrude in world meters (`outline_width`, default `0.008–0.012 m`); ensure assets follow `1 unit = 1 meter` scale.
- **Outlines appear in diagnostic passes**: Diagnostic passes automatically disable outlines and post-processing so masks/IDs stay exact.
