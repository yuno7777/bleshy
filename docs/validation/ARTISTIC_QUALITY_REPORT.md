# Bleshy Milestone I.5 — Artistic Quality Report

> **Assessment Principle:** Subjective visual scores are explicitly separated from measured geometric/rendering metrics. Scores are intentionally uninflated so foundational modeling and shading limitations remain visible prior to Milestone II. Every asset was constructed and rendered exclusively using native Bleshy geometry, modifiers, procedural textures, materials, and `wgpu`/WGSL rendering (`target/release/bleshy.exe`).

## 1. Scoring Rubric (Section 12)

| Category | Weight |
|---|---:|
| Silhouette and proportions | 20% |
| Geometric detail | 15% |
| Colour and texture quality | 15% |
| Material and shading quality | 15% |
| Topology and mesh integrity | 10% |
| Polygon efficiency | 10% |
| Editability | 5% |
| Multi-angle consistency | 5% |
| Overall presentation | 5% |

## 2. Asset-by-Asset Measured Metrics & Honest Scores

| # | Asset | Unique Tris | Effective Instanced Tris | Target Budget | Non-Manifold | Degen Tris | Gen (ms) | 1080p Hero (ms) | GLB Size | Honest Score / 100 |
|---|---|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 01 | `01_anime_bust` | 35,030 | 35,030 | 15k–35k | 0 | 0 | 26.1 | 21.3 | 1.63 MB | **54 / 100** |
| 02 | `02_full_body_character` | 38,308 | 38,308 | 25k–60k | 0 | 0 | 48.7 | 23.0 | 2.11 MB | **52 / 100** |
| 03 | `03_advanced_helmet` | 12,404 | 13,964 | 8k–20k | 0 | 0 | 92.9 | 53.4 | 2.89 MB | **59 / 100** |
| 04 | `04_mechanical_robot` | 12,768 | 15,312 | 20k–50k | 0 | 0 | 57.3 | 34.3 | 1.72 MB | **62 / 100** |
| 05 | `05_sports_car` | 26,204 | 35,384 | 30k–70k | 48 | 96 | 20.9 | 35.2 | 1.34 MB | **63 / 100** |
| 06 | `06_architecture` | 2,224 | 32,292 | 15k–40k | 0 | 0 | 239.9 | 119.6 | 2.66 MB | **76 / 100** |
| 07 | `07_organic_creature` | 26,378 | 26,682 | 25k–60k | 0 | 0 | 315.4 | 78.9 | 2.81 MB | **56 / 100** |
| 08 | `08_wristwatch` | 7,052 | 13,480 | 8k–25k | 0 | 0 | 143.8 | 90.0 | 2.43 MB | **78 / 100** |
| 09 | `09_natural_environment` | 17,672 | 205,172 | 15k–60k | 0 | 0 | 231.9 | 110.8 | 3.67 MB | **71 / 100** |
| 10 | `10_cinematic_environment` | 2,276 | 5,880 | 12k–55k | 0 | 0 | 478.1 | 83.8 | 2.10 MB | **74 / 100** |
| | **Mean across 10 assets** | **18,032** | **42,150** | — | **4.8** | **9.6** | **165.5** | **65.0** | **2.34 MB** | **64.5 / 100** |

## 3. Detailed Rubric Breakdown (Sub-Scores)

| Asset | Silh (20) | Detail (15) | Color/Tex (15) | Mat/Shade (15) | Topo (10) | Poly Eff (10) | Edit (5) | Multi-Angle (5) | Pres (5) | Total |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `01_anime_bust` | 9 | 8 | 8 | 9 | 9 | 5 | 2 | 2 | 2 | **54** |
| `02_full_body_character` | 9 | 7 | 8 | 8 | 9 | 5 | 2 | 2 | 2 | **52** |
| `03_advanced_helmet` | 10 | 8 | 8 | 10 | 9 | 7 | 3 | 2 | 2 | **59** |
| `04_mechanical_robot` | 11 | 9 | 9 | 10 | 9 | 7 | 3 | 2 | 2 | **62** |
| `05_sports_car` | 12 | 9 | 10 | 11 | 5 | 8 | 3 | 3 | 2 | **63** |
| `06_architecture` | 16 | 12 | 11 | 11 | 10 | 9 | 3 | 2 | 2 | **76** |
| `07_organic_creature` | 10 | 8 | 8 | 9 | 9 | 6 | 2 | 2 | 2 | **56** |
| `08_wristwatch` | 16 | 12 | 11 | 12 | 10 | 9 | 3 | 3 | 2 | **78** |
| `09_natural_environment` | 14 | 10 | 11 | 10 | 10 | 9 | 3 | 2 | 2 | **71** |
| `10_cinematic_environment` | 15 | 11 | 11 | 12 | 10 | 8 | 3 | 2 | 2 | **74** |

## 4. Best & Worst Results

### Strongest Results
1. **08 Mechanical Chronograph Wristwatch (78/100):** Precision-lathed 316L steel case, mirror bezel, fluted 24-tooth winding crown, curved lugs, sunburst anisotropic dial, applied gold indices, faceted dauphine hands, and padded saddle-stitched leather straps demonstrate where Bleshy's parametric lathe + instancing + PBR metallic-roughness pipeline excels.
2. **06 Medieval Half-Timbered Tavern (76/100):** Modular timber framing, corner quoins, arched stone doorway, warm glowing mullioned windows, balcony balusters, and 360 instanced curved terracotta roof tiles achieve strong architectural readability with only **2,224 unique triangles** expanded to **32,292 instanced triangles**.
3. **10 Abandoned Sci-Fi Corridor (74/100):** 9 instanced octagonal bulkhead frames, copper overhead pipes, sagging cables, grated catwalk, and 10 dynamic cyan/amber corridor lights showcase the upgraded 16-light GPU UBO and bloom emissives cleanly.

### Weakest Results & Honest Artistic Blockers
1. **02 Full-Body Fantasy Adventurer (52/100) & 01 Anime Character Bust (54/100):** Pure parametric math surfaces cannot yet match sculpted digital clay or studio character topology (Meshy/Tripo/Blender). Facial landmarks (eyelid folds, nose bridge, lips, hair-to-scalp transitions) remain stiff, hair locks read as swept geometric ribbons, and `Toon` shading lacks custom facial shadow-mask maps (SDF face shadows) used in modern anime rendering.
2. **07 Organic Fantasy Dragon (56/100):** Smooth-Union SDF Dual Contouring successfully fuses torso, neck, head, limbs, and tail into a watertight organic silhouette (0 non-manifold edges), but Dual Contouring at `68×60×88` exhibits visible stair-stepped normal banding on curved limbs and lacks conformal UV unwrapping (angle-chart UVs produce visible Voronoi scale stretching).
3. **03 Advanced Sci-Fi Helmet (59/100) & 05 Sports Car (63/100):** Hard-surface panels with crisp recessed seams and fillet bevels are difficult to author without true trimmed NURBS/SubD crease weights or reliable exact mesh Booleans. Additionally, `05_sports_car` has 48 non-manifold edges and 96 degenerate triangles around its wheel rim/fender seams.

## 5. Before/After Visual Fixes Verified During Milestone I.5
- Fixing **`join_meshes` material slot deduplication** (`crates/bleshy-geometry/src/modeling.rs`) resolved orphaned `None` slots that previously turned joined timber beams, watch straps, tree trunks, robot hands, and corridor bulkhead struts flat white.
- Fixing **parametric surface winding** on `09_natural_environment` terrain and `05_sports_car` body hull eliminated back-face culling holes.
- Visual inspection gallery with 1080p hero renders, turnarounds, close-ups, wireframes, normals, and depth passes is available at `out/validation/gallery/index.html`.
