# Skill: Procedural Modelling & Modifiers

## Purpose
Compose complex hard-surface and organic shapes non-destructively using modifiers, CSG booleans, subdivision, and smoothing without touching raw vertices.

## Relevant Commands
- `add_modifier`: attach ordered non-destructive modifiers (`transform`, `mirror`, `array`, `radial_array`, `bevel`, `subdivision`, `smooth`, `solidify`, `displace`, `twist`, `bend`, `taper`, `lattice`) with stage-level caching.
- `apply_modifiers`: bake an object's modifier stack permanently into its mesh.
- `boolean_op`: `union`, `intersection`, or `difference` between `lhs_object` and `rhs_object` (with optional `allow_sdf_fallback: true` for open/non-manifold inputs).
- `subdivide`: Catmull-Clark (`catmull_clark: true`) or Loop (`catmull_clark: false`) subdivision.
- `smooth`: volume-preserving Taubin smoothing (`iterations`, `lambda`).

## Tested Example
```json
{
  "op": "add_modifier",
  "object_id": "obj_...",
  "name": "bevel_edges",
  "modifier": { "kind": "bevel", "width": 0.04, "segments": 2 }
}
```

## Common Failure Cases & Corrective Actions
- **`NON_MANIFOLD_TOPOLOGY` during `boolean_op`**: Run `validate_mesh` + `repair_mesh` on operands first, or pass `"allow_sdf_fallback": true`.
- **`BUDGET_EXCEEDED` on `subdivide`**: Each level multiplies faces by `4x`; keep `levels <= 2` on dense inputs.

## Known Limitations
- BSP booleans can degrade on heavily coplanar multi-thousand-triangle meshes; inspect `report.used_fallback` and `report.warnings` in the response.
