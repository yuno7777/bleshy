# Bleshy Known Limitations & Unverified Configurations

> **Engineering Honesty Policy (Section 3.9):** This file tracks real limitations, intentional Milestone I scope exclusions, and platform configurations not yet hardware-tested.

## 1. Platform Verification Status
- **Verified locally:** Windows 11 (`x86_64`, `rustc 1.98.1`, NVIDIA RTX 4060 Laptop GPU, `wgpu` DX12 / Vulkan backends).
- **Configured in CI, NOT locally hardware-verified:** Linux (`x86_64` / `ARM64`, Vulkan) and macOS (`ARM64` / `x86_64`, Metal). Do not claim hardware-verified GPU rendering on Linux or macOS until run on physical/CI GPU runners for those targets.

## 2. Geometry & Modeling Limitations (Milestone I)
- **CSG Booleans:** Pure-Rust BSP plane-splitting handles clean closed meshes reliably, with a bounded SDF/Surface-Nets fallback for messy/open inputs. Arbitrary non-manifold self-intersecting inputs with thousands of coplanar triangles may invoke fallback or return explicit topology errors rather than silently emitting broken geometry.
- **UV Unwrapping:** Automatic unwrapping uses dihedral-angle chart clustering + planar PCA projection + MaxRects atlas packing (clean, overlap-free for hard-surface & moderately curved assets). Conformal LSCM/ABF++ organic seam unwrapping is deferred to Milestone II.
- **Retopology:** QEM decimation preserves silhouettes and boundaries well, but full quad-dominant automatic retopology is explicitly excluded from Milestone I (Section 74).

## 3. Rendering & Material Limitations (Milestone I)
- **Transparency:** Alpha-blended transparent objects use back-to-front per-object sorting (not order-independent transparency / OIT); intersecting concave transparent meshes may exhibit sort artifacts. Glass transmission is an artistic Fresnel/refraction approximation, not path-traced caustics.
- **Global Illumination:** Uses analytical/HDR IBL + SSAO rather than real-time path tracing or voxel GI.
- **Skin & Hair:** Subsurface scattering uses a wrap-diffuse + view-dependent back-scattering approximation; hair uses anisotropic specular highlights + procedural strand variation rather than Marschner physical hair fibers.
- **Reference Color Analysis (`bleshy-evaluation`):** Deterministic K-Means++ clustering and Delta-E 2000 comparisons operate in image space and are explicitly lighting-dependent; single-image intrinsic albedo/roughness recovery and semantic segmentation are **not** implemented in Milestone I.

## 4. Explicitly Excluded From Milestone I (Per Section 74)
Neural model training/fine-tuning, full autonomous LLM loops, complete MCP server, character rigging/animation/physics solvers, video editor, ComfyUI/Remotion integrations, desktop GUI studio, cloud hosting, and FBX/USD I/O.
