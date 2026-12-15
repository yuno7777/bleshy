# Bleshy Milestone I.5 — Geometry & Numerical Torture Stress Test

## 1. Automated Torture Suite Coverage (Section 9)

All 19 adversarial geometry categories were implemented in [`crates/bleshy-geometry/tests/torture_tests.rs`](../../crates/bleshy-geometry/tests/torture_tests.rs) (11 deterministic torture tests + 3 `proptest` suites) and verified under `cargo test --workspace`:

| Torture Category | Observed Engine Behavior | Status |
|---|---|---|
| Nearly coplanar & exactly coplanar CSG faces | Handled via plane epsilon classification or controlled `BooleanOp` SDF fallback; no crash or NaN output | Pass (with BSP limitations noted) |
| Coincident vertices & zero-area triangles | `validate_mesh` flags exact counts; `repair_mesh` welds & strips degenerates while preserving multi-material submeshes | Pass |
| Extremely thin surfaces (`1e-4` thickness) | QEM link-condition guard prevents non-manifold collapse; aggressive decimation (<15%) can pinch thickness | Functional with limitation |
| Tiny triangles & very small (`1e-5`) / large (`1e5`) coordinates | Finite AABB, safe normalization (`normalize_safe`), zero NaN normals or crashes | Pass |
| Non-finite (`NaN`/`Inf`) vertex coordinates | Rejected explicitly by `validate_mesh` (`NonFiniteCoordinate`) and `RenderMesh::validate_basic` | Pass |
| Degenerate polygons & self-intersecting meshes | Detected by BVH `detect_self_intersections` and `validate_mesh` | Pass |
| Non-manifold edges (3+ faces sharing an edge) | Flagged explicitly by half-edge classification and `validate_mesh` | Pass |
| Open meshes & disconnected components | Fixed `count_connected_components` position-welding bug (2 flat-shaded cubes now report 2 components, not 12); fixed `fill_small_boundary_holes` so 1-tri sheets are not doubled | Pass (fixed in I.5) |
| Reversed winding & mirrored transforms (`det < 0`) | `mirror_mesh` flips winding automatically; `Transform::validate()` rejects singular zero-scale transforms | Pass (fixed in I.5) |
| Nested boolean trees & BSP polygon blowup | Mid-BSP polygon budget guard enforces `ResourceBudgets::max_triangles` and fails cleanly with `BudgetExceeded` | Pass (fixed in I.5) |
| Complex 6-stage modifier stacks | Deterministic dirty-keyed caching (`(MeshId, rev, stack.version)`) prevents redundant recomputation | Pass |
| Invalid UVs & overlapping UV islands | Detected by O(T) 64×64 spatial-grid `detect_uv_overlaps`; shelf packer handles up to 48 packing retries | Pass (fixed in I.5) |
| `join_meshes` multi-part material slots | Fixed slot-deduplication bug where unassigned `None` parts incremented to orphaned slots `1..N` | Pass (fixed in I.5) |

## 2. Geometry Scalability Results (Section 8.1, Release Build)

Measured on **13th Gen Intel Core i7-13620H, 16 GB RAM, Windows 11, release build** (warm median timings):

| Target Tris | Actual Tris | RenderMesh RAM | Primitive Gen | Validate Mesh | BVH Build | 10,000 Ray Queries | QEM 50% Decimate | GLB Export |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 960 | 0.04 MiB | 0.06 ms | 0.29 ms | 0.36 ms | 4.05 ms | 0.8 ms | 10.8 ms |
| 10,000 | 9,800 | 0.41 MiB | 1.13 ms | 6.66 ms | 4.03 ms | 5.12 ms | 8.7 ms | 11.3 ms |
| 100,000 | 99,224 | 4.16 MiB | 10.66 ms | 74.99 ms | 47.41 ms | 5.71 ms | 107.5 ms | 14.1 ms |
| 500,000 | 499,848 | 20.97 MiB | 39.68 ms | 406.88 ms | 240.21 ms | 7.03 ms | 809.3 ms | 25.8 ms |
| 1,000,000 | 998,000 | 41.88 MiB | 92.27 ms | 951.94 ms | 498.52 ms | 7.74 ms | — | — |
| 5,000,000 | 4,995,224 | 209.61 MiB | 457.52 ms | 6,408.09 ms | 2,848.71 ms | 10.91 ms | — | — |

## 3. Documented Algorithmic Weaknesses

1. **Exact BSP CSG (`crates/bleshy-geometry/src/boolean.rs`):** Superlinear splitting above ~10k faces; coplanar nearly-touching inputs still depend on SDF voxel fallback (`allow_sdf_fallback: true`) which loses razor-sharp CAD creases. Replacing BSP with exact rational/predicated mesh arrangement (e.g., Manifold-style exact predicates) is a P1 Milestone II item.
2. **Organic UV Parametrization (`crates/bleshy-mesh/src/uv.rs`):** Angle-chart planar projection + shelf packing works well for hard-surface/architectural assets, but produces fragmented charts and seam stretching on organic SDF meshes (`07_organic_creature`). Conformal LSCM/ABF++ unwrapping and MaxRects/skyline packing are needed for Milestone II.
3. **SDF Dual Contouring Resolution Ceiling:** Dense voxel evaluation (`68×60×88`) scales cubically (`O(N³)`). Sparse octree / narrow-band adaptive Dual Contouring is required to capture fine organic detail (wrinkles, lips, scales) without memory spikes.
4. **QEM Open-Seam Topology:** While watertight meshes (`03_advanced_helmet`, `07_organic_creature`) decimate cleanly with 0 non-manifold edges, multi-component open sheets (`01_anime_bust`, `04_mechanical_robot`) still showed 4–36 non-manifold edges under aggressive decimation.
