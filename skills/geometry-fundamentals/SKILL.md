# Skill: Geometry Fundamentals

## Purpose
Construct clean base geometry using Bleshy's 21 parametric primitives, affine transforms, and SDF shapes with minimal token overhead.

## Relevant Commands
- `create_primitive`: `name`, `spec` (`plane`, `grid`, `cube`, `box`, `rounded_cube`, `sphere`, `uv_sphere`, `icosphere`, `cylinder`, `cone`, `truncated_cone`, `capsule`, `torus`, `tube`, `ring`, `disk`, `pyramid`, `prism`, `ellipsoid`, `lathe`, `superellipsoid`), `transform`, `smooth`, `region`.
- `create_sdf_mesh`: `name`, `sdf` (`sphere`, `box`, `rounded_box`, `capsule`, `cylinder`, `torus`, `plane`, `transform`, `union`, `intersection`, `difference`, `smooth_union`, `smooth_subtraction`, `repeat`, `twist`, `bend`), `options` (`bounds`, `resolution`, `method`: `dual_contouring` | `marching_tetrahedra`).
- `transform_object`: update `translation`, `rotation`, `scale` on an existing `object_id`.

## Tested Example
```json
{
  "op": "create_primitive",
  "name": "vase_lathe",
  "spec": {
    "kind": "lathe",
    "profile": [[0.0, -0.5], [0.35, -0.45], [0.42, 0.0], [0.22, 0.35], [0.28, 0.5], [0.0, 0.5]],
    "segments": 28,
    "closed": false
  }
}
```

## Common Failure Cases & Corrective Actions
- **`INVALID_PARAMETER` (zero/negative radius or NaN)**: Ensure all dimensions are finite and strictly `> 0`.
- **Excessive default segments**: Start at `16–32` radial segments; use Catmull-Clark or smooth shading rather than 128-segment brute force.

## Resource Considerations & Limitations
- SDF extraction defaults to Lipschitz-pruned Dual Contouring (sharp feature preserving); keep `resolution <= [64,64,64]` for interactive iteration (hard default cap `160` per axis).
