# ADR-005: Copy-on-Write Transactions & MCP-Ready Command Layer

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
AI agents iteratively explore geometry and material edits, inspect renders, and roll back regressions. Deep-cloning entire scenes on every command wastes memory, whereas unmanaged mutation makes recovery impossible.

## Decision
1. Wrap immutable bulk data (`RenderMesh`, `EditableMesh`, `Texture`) in `Arc<T>` inside scene asset registries.
2. Implement `SceneHistory` capturing lightweight structural snapshots of scene metadata and `Arc` references for O(1)-bulk-data undo, redo, explicit transactions (`begin`/`commit`/`rollback`), and named checkpoints.
3. Route all agent/CLI mutations through `bleshy-commands::CommandEngine`, returning compact JSON responses with stable IDs, execution timing, and actionable error codes ready for future MCP tool exposure.

## Consequences
- Instant rollback and best-candidate retention during multi-step agent refinement without duplicating megabytes of vertex/texture buffers.
- Single command contract shared across Rust API, CLI (`bleshy exec`/`batch`), and future MCP server.
