# Skill: Visual Inspection & Reference Colour Analysis

## Purpose
Generate uncontaminated diagnostic render passes, compare renders quantitatively against references, diagnose regional colour shifts in CIE Lab / Delta-E 2000, and roll back regressions safely.

## Relevant Commands
- `render_view` with diagnostic `pass`: `unlit_base_color`, `depth` (`0=near, 1=far`), `world_normals` (`0.5*n + 0.5`), `object_id`, `material_id`, `silhouette_mask`, `wireframe`, `ambient_occlusion`.
- `compare_reference`: computes `rmse`, `psnr_db`, `ssim`, `silhouette_iou`, bounding-box center/scale deltas, and optional `heatmap_path` error visualization PNG.
- `analyze_reference_color`: seeded K-Means++ CIE Lab palette extraction + CIE Delta-E 2000 comparison returning structured `observations` and `suggested_operations` (`adjust_base_color`, `apply_gradient`, etc.).
- `create_checkpoint` / `restore_checkpoint` / `rollback_transaction`: instant recovery if an edit degrades metrics.

## Tested Example
```json
{
  "op": "analyze_reference_color",
  "region": "jacket",
  "rendered_path": "out/render.png",
  "reference_path": "fixtures/ref.png",
  "palette_k": 3
}
```

## Important Caveats
- Deterministic image comparisons require aligned camera poses and consistent inspection lighting (`neutral_inspection`).
- Image-space colour analysis reflects active lighting and exposure; it is **not** single-image intrinsic albedo recovery.
