# Computational Geometry Algorithms Research & Selection

> **Status:** Completed — Phase 1 Research  
> **Scope:** Mathematical foundations, complexity, numerical limits, degenerate handling, and implementation/test strategies for all 24 computational geometry subsystems in Bleshy Milestone I.

---

## 1. Mesh & Topology Representations

### 1.1 Half-Edge / Polygon Editable Representation (`EditableMesh`)
- **Mathematical Foundation:** Orientable 2-manifold surface embedded in $\mathbb{R}^3$ represented by vertices $V$, polygon faces $F$ (triangles, quads, n-gons), and directed half-edges $H$ storing `(origin, twin, next, prev, face)` plus explicit edge creases and face region/material IDs. Supports non-manifold transient states during import/repair via indexed polygon storage (`PolyMesh`) with on-demand half-edge adjacency indexing (`HalfEdgeMap`).
- **Complexity:** $O(|V| + |F|)$ memory; $O(1)$ face-edge-vertex traversal; $O(d(v))$ 1-ring neighborhood queries.
- **Numerical Limitations & Degenerates:** Zero-length edges, collinear polygon vertices, bow-tie vertices, >2 faces per edge (non-manifold). Handled by storing canonical polygon face lists with explicit `HalfEdgeTopology` builder that classifies every undirected edge into `Boundary` (1), `Manifold` (2, opposite orientation), `FlippedManifold` (2, same orientation), or `NonManifold` ($\ge 3$).
- **Agent Suitability:** Essential for high-level operations (bevel, inset, extrude, Catmull-Clark, loop selection) without agents manipulating raw triangles.
- **Testing:** Property tests verifying Euler characteristic $\chi = V - E + F = 2 - 2g$ on closed orientable primitives, round-trip `EditableMesh -> RenderMesh`, and non-manifold detection tests.

### 1.2 Indexed Triangle Render Mesh (`RenderMesh`)
- **Mathematical Foundation:** Contiguous Structure-of-Arrays (SoA) / interleaved vertex buffer (`position: [f32; 3]`, `normal: [f32; 3]`, `tangent: [f32; 4]`, `uv: [f32; 2]`, `color: [f32; 4]`) indexed by `u32` triangle triplets and submesh ranges `[index_offset..index_offset + index_count]`.
- **Complexity:** $O(V)$ vertex memory (~64 bytes/vertex interleaved on GPU), $O(3T)$ index memory (12 bytes/triangle).
- **Degenerates:** Out-of-bounds indices, NaN/Inf attributes, degenerate triangles ($i_0 = i_1$ or area $< \epsilon$). Strictly rejected or flagged by `MeshValidator`.
- **Implementation:** Immutable `Arc<RenderMesh>` sharing for zero-copy instancing and transactional snapshots.

### 1.3 Boundary Representation (B-Rep) Assessment
- **Foundation:** Exact analytical curves/surfaces trimmed by topological edges/loops (e.g., NURBS, STEP).
- **Milestone I Decision:** Full NURBS B-Rep is deferred beyond Milestone I; instead, Bleshy preserves **parametric generator + modifier recipes** alongside `EditableMesh` polygon topology so exact re-tessellation at any polygon budget remains possible without the complexity of NURBS intersection solvers.

---

## 2. Predicates & Triangulation

### 2.1 Robust Geometric Predicates
- **Foundation:** Jonathan Shewchuk's adaptive-precision floating-point arithmetic (`orient2d`, `orient3d`, `incircle`, `insphere`) implemented via the `robust` crate (MIT/Apache-2.0, pure Rust).
- **Complexity:** $O(1)$ fast-path (~5 ns) using IEEE-754 error bounds; exact expansion fallback only on near-degenerate configurations.
- **Numerical Limitations:** Operates in `f64`; inputs must be finite (non-NaN/non-Inf checked at API boundary).
- **Testing:** Perturbed collinear/coplanar point sets verifying exact sign antisymmetry under vertex swaps.

### 2.2 Polygon Triangulation & Constrained Triangulation
- **Foundation:** Ear-clipping triangulation via `earcutr` (ISC, pure Rust) projected onto the Newell best-fit polygon plane for arbitrary simple and holed 3D faces, with convex fan fast-path for convex quads/n-gons. Constrained 2D triangulation (CDT) is approximated for Milestone I by hole-aware ear-clipping + Steiner point edge splitting when needed in boolean face splitting.
- **Complexity:** $O(n^2)$ worst-case for $n$-vertex concave faces, $O(n)$ for convex faces (typically $n \in \{3, 4\}$).
- **Degenerates:** Zero-area polygons, duplicate consecutive vertices, self-intersecting loops; filtered and deduplicated before triangulation.

---

## 3. Solid Modeling, Booleans & Implicit Surfaces

### 3.1 Constructive Solid Geometry (CSG) & Mesh Boolean Operations
- **Foundation:** Binary Space Partitioning (BSP) plane-splitting CSG over closed solid triangle meshes (`Union`, `Intersection`, `Difference`), classifying polygons against splitting planes with `f64` plane equations and adaptive tolerance $\epsilon = 10^{-6}$, followed by weld + coplanar deduplication + winding validation.
- **Complexity:** $O(T \log T)$ average, $O(T^2)$ worst-case on adversarial overlapping meshes.
- **Degenerates:** Coplanar faces, touching vertices/edges, thin slivers, open/non-manifold inputs.
- **Strategy:** Validate input watertightness upfront; run exact-double BSP boolean with coplanar classification; if input meshes are open/non-manifold or BSP hits numerical degeneracy and `allow_sdf_fallback` is enabled, fall back transparently to bounded SDF evaluation + Surface Nets extraction and record `fallback_used: true` in the structured report. Never silently emit garbage geometry.

### 3.2 Signed Distance Fields (SDF)
- **Foundation:** Implicit scalar field $f: \mathbb{R}^3 \to \mathbb{R}$ where $f(p) < 0$ inside, $f(p) = 0$ on surface, $f(p) > 0$ outside. Exact analytical primitives (Inigo Quilez formulations: sphere, box, rounded box, capsule, cylinder, torus, plane), rigid/uniform-scale transforms, sharp CSG ($\min, \max$), and polynomial smooth blending ($smin(a,b,k)$). Gradients via 6-tap central differences or tetrahedron finite differences.
- **Complexity:** $O(1)$ per field query; bounded grid/octree evaluation capped strictly by `ResourceBudgets::max_sdf_resolution` (default max 128³ = 2.09M voxels, hard security ceiling 256³).

### 3.3 Surface Extraction: Marching Cubes vs Dual Contouring & Adaptive Octrees
- **Marching Cubes (Lorensen & Cline):** Evaluates 8 corner signs per voxel; interpolates zero-crossings along 12 edges; emits 0–5 triangles via 256-entry lookup table. Smooth organic output, simple and guaranteed watertight on closed domains, but rounds sharp 90° edges.
- **Surface Nets / Dual Contouring (Ju et al.):** Places one vertex per sign-changing cell by minimizing the Quadratic Error Function (QEF) $\sum_i (n_i \cdot (x - p_i))^2$ (with SVD/regularized solver clamped inside cell bounds) using hermite intersection points and SDF gradients, then connects quads across sign-changing edges. **Preserves sharp creases and corners** while emitting clean quad-dominant meshes!
- **Adaptive Octree Pruning:** Recursively subdivides octree nodes using interval/Lipschitz bound $|f(c)| \le r \sqrt{3}$ (since $|\nabla f| \le 1$ for true SDFs), skipping empty space in $O(N^2)$ surface cells instead of $O(N^3)$ dense cells!
- **Selection for Bleshy:** Implement **both** Lipschitz-pruned **Dual Contouring / QEF Surface Nets** (default for sharp-feature + quad-friendly extraction) and **Marching Cubes** (selectable mode for organic smoothness), strictly memory-budgeted.

---

## 4. Subdivision & Smoothing

### 4.1 Catmull-Clark Subdivision
- **Foundation:** Generalized bicubic B-spline subdivision for arbitrary polygon meshes: face points (face centroids), edge points (average of endpoints + adjacent face points; midpoint for boundary/sharp creases), vertex points using valence-weighted mask $\frac{F + 2R + (n - 3)P}{n}$ with crease/boundary rules (DeRose et al.).
- **Complexity:** $O(4^k F)$ faces after $k$ levels. Protected by explicit pre-flight triangle budget estimation before allocating!
- **Suitability:** Ideal for turning coarse agent-authored cages into smooth, curvature-continuous organic and hard-surface forms.

### 4.2 Loop Subdivision
- **Foundation:** $C^2$-continuous (except extraordinary vertices, $C^1$) quartic box-spline subdivision for triangle meshes using Warren's weights $\beta = \frac{3}{8n}$ ($n > 3$), $\beta = \frac{3}{16}$ ($n = 3$).
- **Complexity:** $O(4^k T)$ triangles; budget-checked prior to allocation.

### 4.3 Laplacian, Taubin, and Feature-Aware Smoothing
- **Laplacian:** $p_i' = p_i + \lambda \sum_{j \in N(i)} w_{ij}(p_j - p_i)$ (uniform or cotangent weights). Simple, fast ($O(|V| + |E|)$ per iteration), but causes volume shrinkage.
- **Taubin ($\lambda / \mu$):** Alternates positive shrink pass ($\lambda > 0$) and negative inflate pass ($\mu < -\lambda < 0$) acting as a low-pass signal filter without volume shrinkage.
- **Feature-Aware / Crease-Preserving:** Locks boundary vertices (optional) and attenuates smoothing weight across sharp dihedral edges ($\arccos(n_a \cdot n_b) > \theta_{\text{crease}}$).

---

## 5. Simplification, Remeshing & Cache Optimization

### 5.1 Quadric Error Metrics (QEM) Simplification
- **Foundation:** Garland & Heckbert (1997) edge-collapse decimation assigning each vertex a symmetric $4 \times 4$ fundamental error quadric $Q_v = \sum_{p \in \text{planes}(v)} K_p$ plus boundary penalty planes (weight $100\times$) to preserve open seams and UV/material boundaries. Priority queue pops lowest-cost edge collapse, checks for normal flips (rejecting inversions), and stops at target triangle budget or max error threshold.
- **Complexity:** $O(E \log E)$ construction and collapse loop; $O(V + E)$ memory.
- **Agent Suitability:** Crucial for Milestone I polygon efficiency—converts high-density SDF/subdivision outputs into lean render meshes while preserving silhouette and boundaries.

### 5.2 Surface Remeshing & Vertex Cache Optimization
- **Isotropic Edge Split/Collapse Prep:** Supported via core edge-split, edge-collapse, and Taubin tangential relaxation primitives; full automatic quad retopology is explicitly deferred to Milestone II per Section 20 & 74.
- **Vertex Cache Optimization:** Pure-Rust Tipsify/Forsyth-inspired linear-speed triangle reordering maximizing post-transform FIFO vertex cache reuse (ACMR reduction), followed by vertex-fetch locality reordering.

---

## 6. Spatial Acceleration & Queries

### 6.1 Bounding Volume Hierarchy (SAH BVH)
- **Foundation:** Binary tree of `Aabb` nodes constructed top-down via binned Surface Area Heuristic (SAH, 12 bins across longest/all axes), minimizing expected traversal cost $C = C_{\text{trav}} + \frac{S_L}{S_P} N_L + \frac{S_R}{S_P} N_R$. Stored in cache-friendly flat `Vec<BvhNode>` (32 bytes/node).
- **Complexity:** $O(T \log T)$ build; $O(\log T)$ average ray-mesh and closest-point queries.
- **Queries Supported:**
  - **Ray-Triangle Intersection:** Möller–Trumbore in `f32`/`f64` with slab AABB pruning and near-child-first ordering.
  - **Closest-Point Query:** Best-first priority traversal using point-to-AABB squared distance lower bounds + exact point-to-triangle Voronoi region projection (Ericson, *Real-Time Collision Detection*).
  - **Broad-Phase / Self-Intersection:** Dual-tree BVH overlap traversal + Möller triangle-triangle intersection test excluding shared-vertex adjacent pairs.

---

## 7. UV Parameterisation, Packing & Tangent Space

### 7.1 UV Parameterisation & Chart Generation
- **Projections:** Analytical primitive UVs (sphere, cylinder, torus, box, lathe), planar, cylindrical, spherical, and 6-axis box/triplanar projection.
- **Automatic Chart Unwrapping:** Normal-cluster / dihedral-angle segmentation partitioning faces into developable charts (angle threshold configurable, default 45°), projecting each chart onto its area-weighted average normal frame (PCA/orthogonal basis), normalizing distortion, and passing charts to the atlas packer.
- **Documented Limitation:** Angle-based chart projection handles hard-surface and moderately curved organic assets cleanly with zero overlaps, while conformal LSCM/ABF++ seamless unwrapping for complex high-genus organic characters is documented for Milestone II.

### 7.2 Texture Atlas Packing
- **Foundation:** Deterministic MaxRects / Skyline Bottom-Left-Fill packing with optional 90° island rotation, configurable gutter padding (default 4 px at target resolution to prevent mipmap bleed), sorted by descending max-dimension/area. Outputs atlas utilization percentage, texel density, and overlap verification.

### 7.3 Tangent-Space Generation
- **Foundation:** MikkTSpace-compatible per-triangle derivative computation ($\partial P / \partial u$, $\partial P / \partial v$), area/angle-weighted accumulation across shared vertices with identical smoothing/UV islands, Gram-Schmidt orthogonalization $T' = \text{normalize}(T - (N \cdot T)N)$, and explicit handedness sign $w = \text{sign}((N \times T) \cdot B) \in \{-1, +1\}$ stored in `tangent.w`. Handles mirrored UVs and degenerate zero-UV triangles gracefully by synthesizing an arbitrary orthonormal basis perpendicular to $N$.
