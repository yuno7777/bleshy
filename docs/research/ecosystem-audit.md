# Bleshy Ecosystem & Competitor Architecture Audit

> **Status:** Completed — Phase 1 Research  
> **Scope:** Independent engineering assessment of existing 3D creation platforms, CAD kernels, game engines, Rust geometry libraries, and agent-native modeling systems.  
> **Methodology:** Every project was verified against public documentation and repository metadata available as of 2026. Documented marketing claims are distinguished from verified architectural and source-code characteristics. No proprietary code is copied; all licensing assessments reflect Apache-2.0 compatibility requirements for Bleshy's core.

---

## 1. Executive Summary

The 3D creation landscape is currently split across four poorly unified islands:

1. **Monolithic GUI DCC suites** (Blender, FreeCAD): Deep geometric capability, but slow cold starts (1+ seconds), fragile GUI-coupled scripting APIs, stateful global context (`bpy.context`), and heavy runtime footprints (~1 GB).
2. **Closed neural 3D SaaS platforms** (Meshy, Tripo): Fast text/image-to-3D generation with impressive textures, but opaque pipelines, cloud lock-in, poor incremental semantic editability, and monolithic meshes that resist structured engineering revisions.
3. **Code-first parametric CAD & agent engines** (OpenSCAD, CadQuery, Sculta, GeoMeshy): Deterministic, headless, and agent-friendly, but either weak on artistic PBR/stylised shading, organic sculpting, and UV/baking workflows, or coupled to C++/Python native kernels (OpenCASCADE, CGAL).
4. **Real-time game engines** (Bevy, Godot): Strong GPU rendering (`wgpu` / Vulkan) and scene graphs, but lacking comprehensive mesh modeling, B-Rep/half-edge editing, CSG, texture baking, and token-efficient agent command protocols.

**Bleshy's architectural niche:** Combine a **pure-Rust, headless-first, deterministic geometry and shading kernel** (sub-50 ms cold start, transactional edit history, strict validation, compact JSON command layer) with a **native `wgpu` PBR + stylised + diagnostic-pass renderer** and **procedural material/baking pipeline**—building clean boundaries for optional future neural 3D workers without sacrificing local-first open-source autonomy.

---

## 2. Project-by-Project Audit

### 2.1 Blender
- **Verification:** Active flagship open-source DCC (`blender/blender`, GPL-3.0-or-later).
- **Languages:** C, C++, Python (`bpy`).
- **Geometry Representation:** BMesh (radial-edge / half-edge-inspired non-manifold polygon mesh), NURBS, Metaballs, Geometry Nodes field/mesh evaluator, OpenVDB volumes.
- **Rendering:** Cycles (CPU/GPU path tracer), EEVEE Next (Vulkan/OpenGL/Metal rasterizer), Workbench.
- **Materials:** Principled BSDF (OpenPBR-aligned) node graph compiled to SVM/OSL/GLSL.
- **Agent Accessibility:** Indirect via `bpy` Python scripts or community MCP wrappers (`blender-mcp`). Requires launching a heavy runtime, managing implicit context overrides, and dealing with fragile index-based edits.
- **Strengths:** Unmatched feature breadth, battle-tested BMesh topology, Geometry Nodes, mature glTF/USD I/O.
- **Weaknesses:** GPL-3.0 copyleft prevents embedding as an Apache-2.0 library; ~1 GB install footprint; slow headless startup; global mutable context complicates concurrent/sandboxed agent execution.
- **Reuse Decision:** **Do not embed or copy code (GPL incompatibility).** Study BMesh topology invariants, non-destructive modifier stack patterns, and glTF Principled BSDF parameter conventions.

### 2.2 Meshy
- **Verification:** Commercial cloud AI 3D platform (`meshy.ai`), closed-source SaaS with REST API and DCC plugins.
- **Architecture:** Proprietary cloud GPU inference microservices (multi-stage geometry generation, directed remeshing with tri/quad toggle, multi-pass PBR texture synthesis up to 4K/8K, and a "3D Agent" orchestration layer).
- **Documented vs Verified:** Only public API specs and user benchmarks are inspectable; source code is closed. Typical generation latency is documented at ~20–30 s per stage.
- **Strengths:** Production-ready PBR texture sets (albedo, metallic, roughness, normal), strong artistic visual coherence, user-controlled polygon budget remeshing.
- **Weaknesses:** Closed source, mandatory cloud & credit billing, no local execution, limited fine-grained parametric/semantic post-editability.
- **Reuse Decision:** **Benchmark target only** for long-term artistic fidelity; zero code reuse.

### 2.3 Tripo (Tripo3D / VAST AI)
- **Verification:** Commercial cloud AI 3D platform (`tripo3d.ai`) alongside open-weight research releases (`VAST-AI-Research/TripoSR`, `TripoSG`, MIT license).
- **Architecture:** Cloud API-first microservices emphasizing ~10 s generation speed, "Smart Mesh" quad-dominant topology output, and built-in auto-rigging. Open-weight research repos are Python/PyTorch rectified-flow + SDF/VAE models.
- **Strengths:** Fast geometry turnaround, cleaner quad topology than raw marching-cubes neural outputs, permissive MIT licenses on open research models (`TripoSR`, `TripoSG`).
- **Weaknesses:** Commercial platform is proprietary; open models require Python + PyTorch + CUDA/MPS and produce untextured or basic meshes requiring downstream UV/baking/shading infrastructure.
- **Reuse Decision:** Zero code in core engine. Design Bleshy's optional external neural worker interface (Section 4.4) to consume future `TripoSG` / `TRELLIS` mesh outputs cleanly.

### 2.4 Sculta (formerly Forma)
- **Verification:** Verified public repository (`wrong-nebula/sculta`, Rust).
- **Architecture:** Pure-Rust headless 3D polyhedral modeling engine designed specifically for AI coding agents.
- **Geometry Representation:** Manifold polyhedral solid modeling with declarative pipe DSL (`box | bevel | shell | cut`) and **semantic selectors** (`top_rim`, `vertical`, `outer_rim`) rather than fragile integer indices.
- **Rendering:** Built-in zero-GPU CPU renderer (SSAO-lite + depth silhouettes) and dimensioned SVG blueprint generator.
- **Agent Accessibility:** Native MCP server (`eval`, `inspect`, `tx`, `export`) with strict watertight/manifold lint feedback and transactional edits; ~1.7 MB binary, millisecond startup.
- **Strengths:** Proves the massive UX and token-efficiency advantage of pure-Rust headless binaries, semantic selection, and deterministic validation feedback for LLMs.
- **Weaknesses:** Focused primarily on hard-surface CAD/polyhedral modeling without a full GPU PBR/stylised rendering engine, procedural material graphs, normal baking, or artistic organic texturing.
- **Reuse Decision:** **Architectural inspiration** for Bleshy's token-efficient command design, transactional validation, and semantic selectors; implement independently in Apache-2.0 Rust.

### 2.5 GeoMeshy
- **Verification:** Verified public repository (`LucasLuchetta/GeoMeshy`).
- **Architecture:** Rust geometry core exposed via `.geo` declarative files and Rhai procedural scripts with an iterative agent verification loop (fixed-view PNG render sheets + JSON constraint checks).
- **Strengths:** Validates iterative visual + structural feedback loops for coding agents without requiring diffusion models.
- **Weaknesses:** Script-centric workflow rather than a unified scene/material/GPU-render/baking engine.
- **Reuse Decision:** **Architectural inspiration** for multi-angle contact sheets and deterministic JSON inspection reports.

### 2.6 Create3D
- **Verification (Engineering Honesty Note):** Searches across GitHub and public package registries in 2026 did **not** identify a single canonical open-source 3D engine named "Create3D" with an inspectable public source codebase (the phrase appears generically across various commercial/educational tools and small demos, while notable verified agentic 3D projects include `Yuan-ManX/Trigen` and `unixpickle/model3d-agent`).
- **Assessment:** Per Section 3.9, we record no fabricated architecture details for an unverified project and instead incorporate verified findings from `Trigen` (conversational geometry/material/lighting loop) and `model3d-agent` (code-based iterative procedural 3D).

### 2.7 Bevy
- **Verification:** Active open-source Rust game engine (`bevyengine/bevy`, MIT OR Apache-2.0).
- **Languages:** Pure Rust + WGSL (`wgpu` / `naga`).
- **Geometry & Rendering:** ECS scene graph, `wgpu`-based clustered forward/deferred PBR renderer (`StandardMaterial` supporting clearcoat, anisotropy, transmission, shadow maps, SSAO, AgX/ACES tonemapping), `glam` math.
- **Strengths:** Gold-standard reference for idiomatic Rust + `wgpu` + WGSL PBR shaders, color management, and permissive MIT/Apache-2.0 licensing.
- **Weaknesses:** Heavy ECS app lifecycle and large transitive dependency tree (~400+ crates) built for interactive games rather than a lean headless modeling kernel; lacks half-edge modeling, CSG, SDF extraction, UV unwrapping, and baking.
- **Reuse Decision:** Do not depend on the full `bevy` monolith. Adopt the same proven lower-level Rust graphics foundation (`wgpu`, `naga`, `glam`) while keeping Bleshy's engine core lean and synchronous/headless-friendly.

### 2.8 Godot
- **Verification:** Active open-source game engine (`godotengine/godot`, MIT).
- **Languages:** C++ core, GDScript/C# scripting, GLSL/SPIR-V shaders (Vulkan/D3D12/Metal).
- **Geometry & Rendering:** SceneTree hierarchy, Forward+/Mobile/Compatibility renderers, SDFGI, CSG nodes (basic), VisualShader graph.
- **Strengths:** Clean node hierarchy, intuitive PBR + shader material ergonomics, permissive MIT license.
- **Weaknesses:** C++ codebase (violates Rust-native core requirement), limited mesh editing/topology repair/baking tools.
- **Reuse Decision:** Reference for scene ergonomics and lighting preset design only.

### 2.9 OpenSCAD, CadQuery, and FreeCAD
- **OpenSCAD** (C++, GPL-2.0, CGAL/Manifold backend): Proves the power of compact CSG trees for deterministic solid modeling; limited to untextured CAD solids and GPL-licensed.
- **CadQuery** (Python + OpenCASCADE Technology [OCCT], Apache-2.0 wrapper over LGPL-2.1 OCCT): Excellent fluent selector-based B-Rep modeling; heavy C++/Python runtime dependency unsuitable for Bleshy's pure-Rust core.
- **FreeCAD** (C++/Python + OCCT, LGPL-2.0): Comprehensive parametric CAD + Sketcher; heavy GUI-centric architecture and C++ kernel coupling.
- **Takeaway:** Bleshy adopts deterministic CSG trees, parametric history/modifiers, and semantic face/edge selection—all natively in Rust without Python or OCCT.

### 2.10 Rust Geometry Ecosystem Libraries
- **`truck` (`ricosjp/truck`, Apache-2.0):** Modular pure-Rust NURBS B-Rep CAD kernel (`truck-topology`, `truck-geometry`, `truck-modeling`). Strong for exact CAD, heavier than needed for Milestone I polygonal/SDF workflows; future optional bridge for STEP/NURBS import.
- **`parry3d` (`dimforge/parry`, Apache-2.0):** Battle-tested collision detection, BVH, raycast, and distance queries. Uses `nalgebra` internally; building a lean `glam`-native SAH BVH in `bleshy-spatial` avoids dual math-type conversions while giving direct control over barycentric UVs, cage projection, and self-intersection diagnostics.
- **`manifold3d` / `manifold-csg` (Apache-2.0 C++ bindings) & `csgrs` (MIT):** `manifold3d` offers top-tier C++ boolean robustness via FFI; `csgrs` provides pure-Rust CSG. For Milestone I pure-Rust portability (zero C++ compiler requirement on Windows/Linux/macOS), Bleshy implements a pure-Rust BSP/plane-splitting CSG engine with robust predicates (`robust`) plus a documented SDF/Surface-Nets fallback for messy/open meshes, with an explicit extension seam for optional exact-arithmetic or Manifold kernels in later milestones.
- **`tri-mesh` (MIT):** Pure-Rust triangle half-edge library. Good reference, but restricted to triangles; Bleshy needs n-gon/quad-capable editable meshes for Catmull-Clark subdivision, bevels, insets, and clean hard-surface topology.

---

## 3. Summary Comparison Matrix

| Project | Core Lang | License | Editable Topology | GPU PBR + Stylised | Headless Agent API | Local Pure-Rust |
|---|---|---|---|---|---|---|
| **Blender** | C/C++/Py | GPL-3.0 | BMesh (n-gon) | Cycles / EEVEE | `bpy` (heavy) | No |
| **Meshy** | Proprietary | Commercial | Remesh only | Cloud PBR | REST API | No (Cloud) |
| **Tripo** | Proprietary | Commercial | Smart Mesh | Cloud basic | REST API | No (Cloud) |
| **Sculta** | Rust | OSS | Polyhedral | CPU preview only | Native MCP + DSL | Yes |
| **GeoMeshy** | Rust + Rhai | OSS | Procedural | Preview sheets | CLI + Scripts | Partial |
| **Bevy** | Rust | MIT/Apache-2.0 | Render mesh only | `wgpu` PBR | None (ECS app) | Yes |
| **Godot** | C++ | MIT | Basic CSG | Vulkan Forward+ | None (SceneTree) | No |
| **OpenSCAD** | C++ | GPL-2.0 | CSG (Manifold) | OpenGL preview | CLI | No |
| **CadQuery** | Python/C++ | Apache/LGPL | OCCT B-Rep | External | Python API | No |
| **Bleshy (Target)** | **Rust + WGSL** | **Apache-2.0** | **Layered (Parametric + Half-Edge + SDF + Render)** | **`wgpu` PBR + Toon + Diagnostic Passes** | **Typed JSON Commands + Transactions (MCP-ready)** | **Yes (100% pure Rust)** |
