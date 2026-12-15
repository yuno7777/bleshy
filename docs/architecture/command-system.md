# Agent-First Command & Transaction Architecture

> **Status:** Normative Specification — Milestone I (MCP-Ready Design)

## 1. Design Goals

An AI agent operating Bleshy should be able to build, shade, inspect, critique, and refine a multi-part 3D asset in **tens of compact JSON commands** rather than writing brittle scripts or emitting thousands of raw vertex coordinates.

### Core Properties
1. **Typed Discriminated Union:** Every operation is a strongly typed Rust enum variant (`Command`) serialized with `#[serde(tag = "op", rename_all = "snake_case")]`.
2. **Compact Machine-Readable Output:** `CommandResponse` returns stable IDs, human- and agent-scannable summary stats (triangle count, AABB, material summary, file paths), warnings, and execution timing—never dumping raw vertex arrays unless explicitly queried.
3. **Actionable Errors:** Failures carry a stable `ErrorCode`, field path, diagnostic message, and concrete `remediation` hint so even smaller LLMs can self-correct on the next turn.
4. **Transactional Atomicity:** Every state-mutating command executes against a snapshot/transaction boundary. Failed commands leave scene state untouched; multi-step edits can be grouped into explicit transactions (`begin_transaction` / `commit_transaction` / `rollback_transaction`) or named checkpoints (`create_checkpoint` / `restore_checkpoint`).
5. **Untrusted-Input Security:** Every parameter (segment counts, resolutions, subdivision levels, file paths, graph node counts) is validated against `ResourceBudgets` and path-sandbox rules before execution.

---

## 2. Response Envelope

```json
{
  "ok": true,
  "operation_id": "op_0193...",
  "op": "create_primitive",
  "revision": 4,
  "summary": "Created rounded_cube 'enclosure_body' (384 verts, 764 tris)",
  "data": {
    "object_id": "obj_...",
    "mesh_id": "msh_...",
    "stats": {
      "vertices": 384,
      "triangles": 764,
      "bounds_min": [-0.5, -0.3, -0.4],
      "bounds_max": [0.5, 0.3, 0.4],
      "manifold": true
    }
  },
  "warnings": [],
  "metrics": {
    "duration_ms": 1.42,
    "memory_delta_bytes": 49152
  }
}
```

### Error Envelope

```json
{
  "ok": false,
  "operation_id": "op_0193...",
  "op": "subdivide",
  "revision": 4,
  "error": {
    "code": "BUDGET_EXCEEDED",
    "message": "Subdivision level 6 would produce ~3,129,344 triangles, exceeding configured max_triangles (500,000)",
    "remediation": "Lower subdivision level to <= 4 or increase ResourceBudgets::max_triangles explicitly"
  },
  "metrics": {
    "duration_ms": 0.08,
    "memory_delta_bytes": 0
  }
}
```

---

## 3. MCP Compatibility Strategy (Milestone II Mapping)

Because `Command` and `CommandResponse` already use JSON-Schema-friendly tagged enums, flat typed structs, stable resource IDs, and deterministic error envelopes:
- Each command category maps 1:1 to a future MCP tool (`bleshy_geometry`, `bleshy_material`, `bleshy_render`, `bleshy_scene`, `bleshy_tx`) with zero core engine rewrites.
- Batch execution (`bleshy batch commands.json`) executes multi-step pipelines in a single process invocation to minimize cold-start overhead and token chatter.
