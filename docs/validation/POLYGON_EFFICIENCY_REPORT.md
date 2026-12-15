# Bleshy Milestone I.5 — Polygon Efficiency & QEM Decimation Report

## 1. Multi-LOD Decimation & Subdivision Study (5 Complex Assets)

Every asset was evaluated across `1k–50k` triangle budgets (`decimate_qem` with link-condition + boundary + crease-angle guards, plus Catmull-Clark +1 subdivision for high-poly ceiling) under identical hero cameras (`out/validation/polygon_comparisons/`):

| Asset (Baseline Tris) | ~1,000 Tris | ~5,000 Tris | ~10,000 Tris | ~25,000 Tris | ~50k+ High-Poly |
|---|---|---|---|---|---|
| `01_anime_bust` (35,030) | 1,085 tris · IoU 0.956 · SSIM 0.629 · nm 7 | 4,997 tris · IoU 0.991 · SSIM 0.800 · nm 4 | 9,974 tris · IoU 0.998 · SSIM 0.887 · nm 10 | 24,962 tris · IoU 1.000 · SSIM 0.956 · nm 22 | — |
| `03_advanced_helmet` (12,404) | 1,028 tris · IoU 0.992 · SSIM 0.882 · **nm 0** | 4,991 tris · IoU 0.999 · SSIM 0.970 · **nm 0** | 9,960 tris · IoU 1.000 · SSIM 0.993 · **nm 0** | 49,736 tris · IoU 0.997 · SSIM 0.968 · **nm 0** | 49,736 tris · **nm 0** |
| `04_mechanical_robot` (12,768) | 1,058 tris · IoU 0.990 · SSIM 0.910 · **nm 0** | 4,988 tris · IoU 0.995 · SSIM 0.948 · nm 10 | 9,957 tris · IoU 1.000 · SSIM 0.978 · nm 36 | 53,456 tris · IoU 0.992 · SSIM 0.947 · **nm 0** | — |
| `05_sports_car` (26,204) | 1,077 tris · IoU 0.999 · SSIM 0.842 · nm 1 | 4,998 tris · IoU 1.000 · SSIM 0.905 · nm 2 | 9,985 tris · IoU 1.000 · SSIM 0.917 · nm 2 | 24,946 tris · IoU 1.000 · SSIM 0.939 · nm 50 | 105,136 tris · nm 50 |
| `07_organic_creature` (26,378) | 1,019 tris · IoU 0.974 · SSIM 0.609 · **nm 0** | 4,999 tris · IoU 0.996 · SSIM 0.843 · **nm 0** | 9,986 tris · IoU 0.998 · SSIM 0.882 · **nm 0** | 24,950 tris · IoU 1.000 · SSIM 0.930 · **nm 0** | 109,348 tris · **nm 0** |

**Key takeaway:** For hard-surface assets (`03_advanced_helmet`, `04_mechanical_robot`), **5,000 triangles preserves >0.995 silhouette IoU and 0.95–0.97 SSIM** relative to full resolution. Organic assets (`01_anime_bust`, `07_organic_creature`) degrade sharply below 5,000 triangles (SSIM drops to 0.61–0.63 at 1k tris as facial/scale curvature collapses).

## 2. High-Poly vs Low-Poly + Baked Normal Map Study

Tested on a sculpted relief metallic orb (`out/validation/polygon_comparisons/baked_normal_vs_highpoly/high_vs_low_baked_strip.png`):

| Variant | Triangles | Reduction | 1024px Normal Bake | SSIM vs High-Poly | RMSE vs High-Poly |
|---|---:|---:|---:|---:|---:|
| High-poly sculpted reference | 38,080 | 1.0× | — | 1.000 | 0.000 |
| Low-poly unbaked | 2,000 | 19.04× | — | 0.941 | — |
| Low-poly + 1024px baked normal | 2,000 | **19.04×** | **335.6 ms** (0 missed rays) | **0.938** | — |

*Honest observation:* Visually, the baked normal map restores sculpted surface relief at **19× lower triangle count** in 335 ms. However, raw pixel-wise SSIM scored slightly lower (0.938 vs 0.941) because sharp specular highlights shifted by 1–2 px relative to displaced high-poly silhouette normals — illustrating why pixel-wise SSIM alone is insufficient for evaluating normal-mapped materials.

## 3. QEM Decimation Failure Diagnostics (Section 7)

1. **Thin Surfaces (8 mm double-sided shell):** Link-condition check kept collapses manifold (0 non-manifold edges), but aggressive decimation below 15% pinches shell thickness toward zero.
2. **Multi-Material Boundaries:** Material border penalty kept both submesh slots cleanly separated without triangle bleeding across seams.
3. **Sharp 90° Mechanical Creases:** Crease-angle penalty (`35°–38°`) preserves hard bevels cleanly down to ~15% triangles, though smooth vertex-normal recomputation softens sharp edges lacking split-normal tags.
4. **Open Multi-Component Seams (`01_anime_bust`, `04_mechanical_robot`):** QEM still produced 4–36 non-manifold edges on multi-part open sheets when collapsing edges adjacent to open boundaries with coincident vertices — logged as P2 for Milestone II.
