# Command path

The real stdio integration test submits a JSON character command, a DSL hoodie and an analysis request on a child. Scripts in this folder use the same JSON-RPC transport. Eight procedural builds in telemetry.json took 28.05–43.49 ms each over stdio on this run. Startup, subsequent rendering and file export are excluded. The clocks on the twelve object builds include per-part validation. Do not pool them with single-command timings.

These are scripted clients. No live model comparison, token accounting, completion-rate improvement or routing savings were measured.
