# Future Neural 3D Generation Research & Worker Integration Specification

> **Status:** Completed — Phase 1 Research  
> **Milestone I Constraint (Section 3.5 & 4.4):** No neural foundation model training, fine-tuning, or mandatory neural inference dependencies are included in Milestone I. This document evaluates candidate pretrained models (as of 2026) and specifies Bleshy's isolated external-worker contract for Milestone II+.

---

## 1. Pretrained Model Evaluation Matrix

| Model | Maintainer | Architecture & Modality | Output Format | VRAM Requirement (Inference) | License & Commercial Terms | Component Separation | Local Feasibility on Reference GPU (RTX 4060 8 GB) |
|---|---|---|---|---|---|---|---|
| **TRELLIS (v1)** | Microsoft Research | Structured 3D Latents (SLAT), Image/Text-to-3D | GLB / Mesh + PBR + 3DGS | ~16 GB VRAM (offload possible ~12 GB) | **MIT** (permissive commercial) | Monolithic mesh | Tight / requires heavy CPU offload |
| **TRELLIS.2 (4B)** | Microsoft Research | 4B Flow-Matching Transformer + sparse O-Voxel field-free representation | High-res Mesh + full PBR (albedo, metallic, roughness, opacity) up to 1536³ | **24 GB+ VRAM** (A100/H100 class) | **MIT** (permissive commercial) | Monolithic mesh | Not locally feasible on 8 GB; cloud/workstation worker only |
| **TripoSG (1.5B)** | VAST AI Research | Rectified Flow Transformer + hybrid SDF/VAE supervision (Image-to-3D) | Clean sharp geometry mesh (OBJ/GLB) | **8 GB+ VRAM** (FP16 / consumer GPU & MPS) | **MIT** (permissive commercial) | Monolithic geometry (untextured) | **Feasible locally on RTX 4060 8 GB** |
| **TripoSR** | VAST AI / Stability AI | Feed-forward LRM transformer (single Image-to-3D) | Fast draft triangle mesh | **~6 GB VRAM** | **MIT** (permissive commercial) | Monolithic low-detail mesh | **Feasible locally on RTX 4060 8 GB** (<2 s) |
| **Hunyuan3D 2.0 / 2.1** | Tencent | Decoupled DiT Shape + Paint multi-view PBR pipeline | Watertight mesh + PBR maps | 6–10 GB (shape), 21–29 GB (full paint) | **Tencent Hunyuan Community License** — **geographic restrictions (excludes EU/UK/South Korea)** and redistribution clauses | Monolithic mesh (shape + texture decoupled) | Shape-only feasible; **license incompatible with unrestricted global default bundling** |
| **PartCrafter** | PKU / CMU / ByteDance (NeurIPS 2025) | Compositional structured part-level 3D diffusion from single RGB image | Multi-part segmented meshes | ~12–16 GB VRAM | **MIT** (verify third-party weight notices) | **Native multi-part separation** | Requires quantization/offload on 8 GB |
| **PartPacker** | NVIDIA Research (2025) | Dual Volume Packing end-to-end part-level 3D generation | Multi-part editable volumes/meshes | ~16–24 GB VRAM | Check NVIDIA research weight license before commercial use | **Native multi-part separation** | Workstation / cloud worker |
| **HoloPart** | Open research | 3D part completion & amodal part generation | Completed sub-part meshes | ~8–16 GB VRAM | Research/MIT (verify per release) | **Part-level completion** | Borderline local / cloud |
| **MV-Adapter** | ICCV 2025 | Plug-and-play multi-view adapter for T2I diffusion (SDXL) for texture baking | Multi-view consistent RGB/albedo maps | ~10–16 GB VRAM | **Apache-2.0** (base model license also applies) | Texture-only (operates on existing UV mesh) | Quantized local or workstation worker |

---

## 2. Key Architectural Findings

1. **License Hygiene Is Critical:** Only MIT / Apache-2.0 open-weight models (`TripoSG`, `TripoSR`, `TRELLIS`, `PartCrafter`, `MV-Adapter`) can be recommended for unrestricted global commercial workflows. Models with territorial restrictions (`Hunyuan3D` Community License) must never be bundled or required by Bleshy core; users may opt in via external worker plugins at their own compliance discretion.
2. **8 GB Consumer Hardware Reality:** On Bleshy's reference RTX 4060 Laptop (8 GB VRAM), `TripoSR` and `TripoSG` (shape-only) can run locally, while 4B PBR generators (`TRELLIS.2`) require 24 GB+ VRAM. Therefore, Bleshy's architecture must support **both local and remote isolated workers** through a single transport-agnostic protocol.
3. **Why Bleshy's Rust Core Remains Essential Even With Neural Models:** Raw neural 3D outputs suffer from dense triangle soup, messy UVs, baked-in lighting, fused parts, and non-manifold artifacts. Bleshy's Milestone I geometry repair, QEM decimation, UV unwrapping/packing, high-to-low normal baking, layered procedural materials, and deterministic multi-angle evaluation directly solve those gaps—turning raw neural meshes into editable, game/cinematic-ready assets.

---

## 3. Future Isolated External Worker Specification (Milestone II+)

### 3.1 Isolation Principles
- **Zero Python/PyTorch in Core:** Core Rust crates (`bleshy-*`) never link against Python, libtorch, ONNX Runtime, or CUDA SDKs.
- **Process / RPC Boundary:** Neural workers run in an isolated out-of-process worker communicating over **stdin/stdout JSON-RPC 2.0** or **local Unix socket / HTTP** with file-backed binary artifact transfer (`.glb` / `.png`) inside a sandboxed scratch directory.
- **Replaceable Trait Boundary (`bleshy-core::boundaries::NeuralGeneratorProvider`):** Already defined as a lean, zero-dependency Rust trait in Milestone I.

### 3.2 Worker Contract (Draft v1)

```json
{
  "protocol_version": "1.0",
  "request_id": "op_01J...",
  "task": "image_to_mesh",
  "provider": "triposg-local",
  "inputs": {
    "reference_image_path": "/sandbox/ref_01.png",
    "target_poly_budget": 15000,
    "seed": 42,
    "part_decomposition": false
  },
  "limits": {
    "timeout_seconds": 120,
    "max_output_bytes": 134217728
  }
}
```

**Response Contract:**

```json
{
  "protocol_version": "1.0",
  "request_id": "op_01J...",
  "status": "ok",
  "artifacts": [
    {
      "role": "mesh",
      "format": "glb",
      "path": "/sandbox/out_01.glb",
      "sha256": "..."
    }
  ],
  "metadata": {
    "model_id": "VAST-AI/TripoSG-1.5B",
    "license": "MIT",
    "duration_ms": 6420,
    "peak_vram_mb": 6810
  }
}
```

### 3.3 Ingestion & Security Pipeline
Every mesh returned by an external neural worker MUST pass through Bleshy's untrusted-input gate before entering the scene graph:
1. File size & path-traversal check (`bleshy-io`).
2. `MeshValidator` topology/non-finite/degenerate check (`bleshy-geometry`).
3. Optional auto-repair + QEM decimation to respect `ResourceBudgets`.
4. Atomic insertion via `SceneHistory` transaction so failed or low-quality neural candidates can be cleanly rolled back.
