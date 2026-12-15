# ADR-002: Layered Geometry Representation

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
Forcing every modeling, subdivision, boolean, SDF, raycasting, and GPU rendering operation through a single monolithic triangle buffer destroys editability (quads collapse to triangles, modifiers become destructive) or degrades rendering throughput.

## Decision
Adopt a 5-layer geometry architecture:
1. **Parametric & Modifier Recipe (`PrimitiveSpec` + `ModifierStack`):** Non-destructive source of truth retaining editable parameters and cached intermediate outputs.
2. **Editable Polygon/Half-Edge Mesh (`EditableMesh` + `HalfEdgeTopology`):** Preserves n-gon/quad faces, crease weights, region tags, per-face materials, and $O(1)$ adjacency queries for bevel, inset, extrude, and Catmull-Clark subdivision.
3. **Implicit Signed Distance Field (`SdfNode`):** Exact analytical SDF tree with Lipschitz-pruned Dual Contouring / Marching Cubes extraction.
4. **Indexed GPU-Ready Triangle Mesh (`RenderMesh`):** Contiguous `f32` vertex attributes (pos, normal, tangent, uv, color), `u32` indices, submesh ranges, revision IDs, shared via `Arc`.
5. **Spatial Acceleration (`MeshBvh`):** Binned SAH BVH constructed lazily over `RenderMesh` for raycasting, closest-point queries, self-intersection analysis, and texture baking.

## Consequences
- Agents can modify parametric/modifier parameters or materials without losing source structure.
- Explicit conversion paths (`EditableMesh -> RenderMesh`, `SdfNode -> EditableMesh`) must preserve attributes, normals, UVs, and material/region tags cleanly.
