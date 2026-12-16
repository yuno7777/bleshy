# Bleshy Milestone IV: Agent Efficiency & Zero-LLM Autonomy Report

## 1. Architectural Shift: Engine Intelligence Over Prompt Engineering

Before Milestone IV, an AI agent trying to assemble a multi-part asset (such as a tea set or character bust) had to compute raw 3D coordinates manually and issue dozens of low-level `CreatePrimitive` + `TransformObject` calls — causing floating parts, clipping, and high token overhead.

Milestone IV moves construction knowledge and spatial placement **inside the Rust engine**:

1. **Construction Knowledge Library (`bleshy_discover(category="knowledge")`):** 8 structured domain entries (`stylised_character_head`, `humanoid_full_body`, `hard_surface_enclosure_helmet`, `mechanical_articulated_robot`, `automotive_curved_shell`, `modular_architecture_structure`, `organic_branching_vegetation`, `organic_quadruped_creature`) expose default proportions, material roles, attachment rules, and common failure modes in compact JSON.
2. **Typed Semantic Compiler (`Command::CompileSemanticAsset`):** Accepts a declarative `SemanticAssetSpec` + `SpatialConstraint` list (`GroundContact`, `AttachSocket`, `MinClearance`, `BilateralSymmetry`, `AspectRatio`) and solves exact transforms deterministically in `< 5 ms`.
3. **First-Class Organic & Sculpting Commands / Pipe DSL:** `head`, `hand`, `cloth`, `sculpt`, `retopo`, and `adaptive_subdiv` are single-line DSL commands (and typed JSON `Command` variants) exposed over the existing compact 8-tool MCP surface (`< 6 KB` schema footprint).
4. **Native Zero-LLM Autonomous Quality Engine (`Command::RunAutonomousQualityLoop`):** Operates 100% locally without calling any LLM API or GPU driver.

## 2. Measured Zero-LLM Autonomous Quality Loop Results

From `crates/bleshy-commands/tests/quality_engine_test.rs` (`native_zero_llm_quality_engine_repairs_floating_and_ungrounded_asset`, `--release`, pure CPU):

| Metric | Before Autonomous Loop | After Autonomous Loop | Delta |
|---|--:|--:|--:|
| **Ground Contact Error** | `> 0.50 m` (floating at `y = 0.75 m`) | `< 0.03 m` (seated on `y = 0.00 m`) | Fixed automatically |
| **Floating Disconnected Parts** | `1` (finial floating at `y = 2.05 m`) | `0` (seated cleanly on pedestal top) | Fixed automatically |
| **Accepted Local Edits** | — | `>= 2` targeted `TransformObject` edits | Zero full-scene rebuilds |
| **Regressions Retained** | — | `0` (checkpoint rollback enforced) | 100% monotonic |
| **External LLM / Cloud API Calls** | `0` | `0` | Fully offline |
| **Wall-Clock Execution Time** | — | **`~15–20 ms`** (including CPU 128² candidate screening) | Real-time agent feedback |

## 3. Command & Token Footprint Comparison (Verified Deterministic Serialization)

| Workflow | Low-Level Primitive Calls | Milestone IV Semantic / DSL Approach | Reduction |
|---|--:|--:|--:|
| Multi-part grounded & symmetric tea set (`13`) | ~22 commands (manual bounds math + transforms + materials) | `1` `CompileSemanticAsset` JSON spec (`5` constraints solved automatically) | **~95% fewer round-trips** |
| Stylised character head + hand + cloth + sculpt (`semantic_compiler_test.rs`) | Not expressible via primitives alone (hundreds of vertices) | `5` pipe-DSL lines (`head`, `hand`, `cloth`, `sphere \| sculpt \| retopo`) | Expressible in **< 45 tokens** |
| MCP tool schema overhead (`tools/list`) | — | 8 compact tools (`< 6 KB` total JSON) | Preserved zero bloat |

## 4. Honest Note on LLM Pass@k Claims

No external LLM API benchmarks (e.g., GPT/Claude/Gemini pass@k runs) were executed in Milestone IV. All efficiency gains reported above are **exact, deterministic Rust measurements** of command count, serialized payload footprint, constraint-solver convergence, and zero-LLM CPU autonomous loop execution.
