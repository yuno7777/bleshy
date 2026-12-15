# Skill: Polygon Efficiency & Texture Baking

## Purpose
Deliver high perceived detail at low triangle counts by combining adaptive tessellation, QEM decimation, UV atlas packing, instancing, and high-to-low normal/AO baking.

## Relevant Commands
- `decimate`: Garland-Heckbert QEM simplification (`target_triangles`, `preserve_boundaries: true`) preserving silhouettes, open borders, and UVs.
- `generate_uvs`: automatic dihedral-angle chart unwrap + MaxRects atlas packing (`angle_threshold_deg`, `atlas_resolution`, `padding_px`) or analytical projection (`planar`, `cylindrical`, `spherical`, `box`).
- `pack_uvs`: repack existing UV islands with pixel padding (`padding_px >= 4` prevents mipmap bleeding).
- `bake_material`: bake layered/graph procedural materials into cached `base_color`, `metallic_roughness`, and `normal` maps.

## Tested Example
```json
{ "op": "decimate", "object_id": "obj_...", "target_triangles": 1200, "preserve_boundaries": true }
```

## Common Failure Cases & Corrective Actions
- **UV seam bleeding in mipmaps**: Increase `padding_px` to `4` or `8` during `generate_uvs` / `pack_uvs`.
- **High missed ray count in normal baking** (Rust API `bake_high_to_low_normal`): Increase `cage_offset` and `max_ray_distance` in `BakeOptions`.

## Known Limitations
- Automatic chart unwrapping uses dihedral-angle clustering + planar projection (clean for hard-surface/stylised parts); conformal LSCM organic unwrapping and automatic quad retopology are planned for Milestone II.
