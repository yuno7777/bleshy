# Skill: Topology Validation & Repair

## Purpose
Detect and fix broken winding, degenerate triangles, duplicate vertices, small boundary holes, and self-intersections before UV unwrapping, baking, or export.

## Relevant Commands
- `inspect_mesh`: compact geometry stats (verts, tris, unique/boundary/non-manifold edges, area, volume, AABB, aspect ratios, memory bytes).
- `validate_mesh`: full 14-check report (`check_self_intersections: true` enables BVH triangle-crossing detection).
- `repair_mesh`: position-welds duplicates, removes zero-area/duplicate faces, runs BFS consistent-winding repair, fills small holes (<= 12 edges), compacts unreferenced vertices, recalculates normals.
- CLI standalone: `bleshy validate asset.glb --self-intersections`.

## Tested Example
```json
{ "op": "validate_mesh", "object_id": "obj_...", "check_self_intersections": true }
```

## Common Failure Cases & Corrective Actions
- **`INVALID_GEOMETRY` ("repair refused: would remove > 50% faces")**: Guardrail prevents silently destroying broken input; inspect source generator or lower defect count before repairing.
- **`boundary_edges > 0` on solid intended for CSG**: Run `repair_mesh` to seal small holes, or use `solidify` modifier for thin open shells.

## Known Limitations
- Small-hole filler uses centroid fan triangulation suited for planar/small loops (<= 12 edges), not complex curved missing regions.
