# Future Neural 3D Generation Research & Worker Integration Specification

> Historical survey with Milestone VI corrections. [Measured CPU probes](../milestone6/README.md) cover three models. Treat other figures as planning estimates until verified on the intended hardware.
> **Milestone I Constraint (Section 3.5 & 4.4):** No neural foundation model training, fine-tuning, or mandatory neural inference dependencies are included in Milestone I. This document evaluates candidate pretrained models (as of 2026) and specifies Bleshy's isolated external-worker contract for Milestone II+.

---

## 1. Pretrained Model Evaluation Matrix

| Model | Maintainer | Architecture & Modality | Output Format | VRAM Requirement (Inference) | License & Commercial Terms | Component Separation | Local Feasibility on Reference GPU (RTX 4060 8 GB) |
|---|---|---|---|---|---|---|---|
| [TRELLIS v1](https://github.com/microsoft/TRELLIS) | Microsoft | Structured latents | Mesh, splats | At least 16 GB | MIT, separate submodule terms | Monolithic | Exceeds 8 GB |
| **TRELLIS.2 (4B)** | Microsoft Research | 4B Flow-Matching Transformer + sparse O-Voxel field-free representation | High-res Mesh + full PBR (albedo, metallic, roughness, opacity) up to 1536³ | **24 GB+ VRAM** (A100/H100 class) | **MIT** (permissive commercial) | Monolithic mesh | Not locally feasible on 8 GB; cloud/workstation worker only |
| [TripoSG](https://huggingface.co/VAST-AI/TripoSG) | VAST | Image to shape | Geometry | More than 8 GB | MIT model. Default RMBG-1.4 has separate noncommercial terms | Monolithic | Exceeds 8 GB |
| [TripoSR](https://github.com/VAST-AI-Research/TripoSR) | VAST and Stability AI | Image to shape | Vertex colors | About 6 GB at default settings | MIT code and weights, check optional masking dependencies | Monolithic | GPU untested here |
| [Hunyuan3D 2.0](https://github.com/Tencent-Hunyuan/Hunyuan3D-2) | Tencent | Shape and paint | Mesh and textures | 6 GB shape, 16 GB combined | Custom Tencent community license with geographic and commercial conditions | Monolithic | Shape only within nominal budget, untested |
| **PartCrafter** | PKU / CMU / ByteDance (NeurIPS 2025) | Compositional structured part-level 3D diffusion from single RGB image | Multi-part segmented meshes | ~12–16 GB VRAM | **MIT** (verify third-party weight notices) | **Native multi-part separation** | Requires quantization/offload on 8 GB |
| **PartPacker** | NVIDIA Research (2025) | Dual Volume Packing end-to-end part-level 3D generation | Multi-part editable volumes/meshes | ~16–24 GB VRAM | Check NVIDIA research weight license before commercial use | **Native multi-part separation** | Workstation / cloud worker |
| **HoloPart** | Open research | 3D part completion & amodal part generation | Completed sub-part meshes | ~8–16 GB VRAM | Research/MIT (verify per release) | **Part-level completion** | Borderline local / cloud |
| **MV-Adapter** | ICCV 2025 | Plug-and-play multi-view adapter for T2I diffusion (SDXL) for texture baking | Multi-view consistent RGB/albedo maps | ~10–16 GB VRAM | **Apache-2.0** (base model license also applies) | Texture-only (operates on existing UV mesh) | Quantized local or workstation worker |

---

## 2. Key Architectural Findings

1. Check the exact release, base weights, dependencies and optional segmentation tools before redistribution. No model weights ship with the Apache-2.0 engine.
2. The 8 GB reference GPU has no measured qualification in this pilot. Keep workers isolated and opt-in.
3. Mesh repair and UV unwrapping cannot recover missing structures or guarantee editable semantic parts. Inspect each output.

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
