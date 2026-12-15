# Bleshy Benchmarking & Verification Methodology

> **Status:** Active Specification — Milestone I  
> **Honesty Rule (Section 3.9):** All published numbers in `RESULTS.md` MUST originate from actual, reproducible runs on recorded hardware—never estimated, extrapolated, or cherry-picked.

---

## 1. Benchmark Hardware & Environment Recording

Every benchmark run automatically records:
- CPU model, physical/logical core count
- GPU adapter name, vendor, driver, `wgpu` backend (`Dx12` / `Vulkan` / `Metal`)
- OS version & architecture
- Rust compiler version (`rustc --version`), build profile (`--release`), and Git commit hash
- Render resolution, MSAA/SSAO/shadow quality preset, deterministic RNG seed

### Reference Development Environment (Verified Local Hardware)
- **OS:** Microsoft Windows 11 Home (`10.0.26300`, x86_64)
- **CPU:** 13th Gen Intel Core i7-13620H (10 cores / 16 logical threads)
- **RAM:** 15.8 GB usable (16 GB installed)
- **GPU:** NVIDIA GeForce RTX 4060 Laptop GPU (8,188 MiB VRAM, Driver `617.42`)
- **Toolchain:** `rustc 1.98.1` (`stable-x86_64-pc-windows-msvc`)

---

## 2. Benchmark Asset Suite

1. **Basic Geometry:** Cube, UV Sphere, Icosphere, Cylinder, Cone, Torus, Extruded Polygon (with hole), Bevelled Solid, CSG Boolean Composite.
2. **Hard-Surface Assets:** Rounded Mechanical Enclosure, Sci-Fi Helmet / Robot Component, Detailed Furniture (Armchair/Table), Architectural Archway, Decorative Geometric Lattice Structure.
3. **Organic & Stylised Assets:** Curved Organic SDF Vessel, Multi-Component Stylised Character Bust (exploratory geometry demo).
4. **Material Benchmarks:** All 22 starter presets across standardized shader-ball / sphere + cloth/wood/metal test geometry.
5. **Scene Benchmarks:** Studio Product Scene, Multi-Object Material Showcase, Instanced Geometry Stress Scene (100+ shared-mesh instances).

---

## 3. Measured Metric Families

### 3.1 Geometry Metrics (`bleshy-mesh::MeshStats`)
Vertex count, triangle count, unique edges, boundary edges, non-manifold edges, degenerate triangles, duplicate vertices, self-intersections (BVH), surface area, signed volume (closed meshes), AABB dimensions, normal consistency %, triangle aspect ratio (mean/p95/max), CPU memory bytes.

### 3.2 Rendering Metrics (`bleshy-render::RenderMetadata`)
Cold-start GPU init latency, first-frame latency, steady-state frame time (ms & FPS), draw call count, triangle count, texture memory bytes, shader compilation time, headless batch turnaround throughput.

### 3.3 Visual Quality Metrics (`bleshy-evaluation`)
- **Implemented Deterministic Metrics:** Silhouette mask IoU, bounding-box alignment delta, Chamfer contour error, per-pixel RMSE, PSNR (dB), SSIM, perceptual difference heatmap, CIE Lab K-Means++ palette extraction, CIE Delta-E 2000 regional color difference.
- **Explicitly Deferred Model-Based Evaluators:** CLIP/DINOv2 embeddings and multimodal LLM critics are **not** implemented in Milestone I; only trait boundaries (`VisualCriticProvider`) are defined.

### 3.4 Agent Efficiency Metrics (`bleshy-evaluation::AgentTelemetry`)
Command count, serialized JSON command bytes, estimated token count (`bytes / 4` conservative heuristic), failed command rate, corrective command count, total execution time, geometry modified per correction.

---

## 4. Regression Testing Policy

- **Criterion Benchmarks:** Stored in `benchmarks/` with machine-readable JSON summaries written to `docs/benchmarks/RESULTS.md`.
- **Golden Geometry Tests:** Exact topological invariants (Euler characteristic, watertightness, volume within tolerance) and deterministic vertex/triangle counts for seeded operations.
- **Golden Image Regression:** Configurable tolerance (`max_rmse <= 0.02` / `ssim >= 0.98`) to account for legitimate GPU vendor/driver rounding differences across DX12/Vulkan/Metal.
- **CI Separation:** Fast CPU tests (`cargo test --workspace`) run on every PR across Windows/Linux/macOS; GPU headless rendering tests run cleanly when a hardware adapter is present and explicitly report `SKIPPED (no GPU adapter)` rather than silently claiming GPU pass on driverless CI runners.
