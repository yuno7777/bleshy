# Skill: Procedural Textures

## Purpose
Synthesize deterministic, seamless-tileable colour, height, and Sobel normal textures directly on CPU (parallelized via `rayon`) without external texture packs.

## Relevant Commands
- `apply_procedural_texture`: `material_id`, `kind` (`white_noise`, `value_noise`, `gradient_noise`, `fractal_noise`, `voronoi`, `turbulence`, `checker`, `stripes`, `brick`, `tile`, `gradient`, `marble`, `wood_grain`, `fabric_weave`, `surface_scratches`, `speckled`), `resolution` (`64..=4096`), `scale`, `seed`, `generate_normal_map`.

## Tested Example
```json
{
  "op": "apply_procedural_texture",
  "material_id": "mat_...",
  "kind": "wood_grain",
  "resolution": 512,
  "scale": 6.0,
  "seed": 42,
  "generate_normal_map": true
}
```

## Resource Considerations & Limitations
- Use `resolution = 256` or `512` during iterative exploration; reserve `1024–2048` for final showcase renders.
- `scale` is rounded to integer periods internally so noise/voronoi/wood/weave textures tile seamlessly across UV boundaries.
