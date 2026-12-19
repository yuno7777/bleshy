# Pre-registered evaluation design for agent generation

Proposed protocol. No trial results are claimed. The primary question is whether the same low-cost agent produces better assets with Bleshy's planning and correction under an identical cap. A separate question is whether that reduces the gap to stronger agents.

## Freeze before running

- Build a control from 1f0591f and a candidate from an explicitly recorded revision. Also provide an ablation of the candidate with high-level assistance disabled. Give every agent the same versioned task interface through a fixed harness. The ablation controls for unrelated renderer and importer changes.
- Hash binaries, system prompts, recipes, MCP schemas, templates, inference packs, evaluators, references, camera sets, hardware profile and task manifest. Log actual model snapshot IDs and decoding settings. Refuse a run on mismatch.
- Serve read-only binaries and assets in separate sessions. Agents receive only MCP, a per-run artifact directory and bounded local references. No source tree, write access to engine files, shell, network research, package installs, cross-run memory, evaluator feedback or human edits. Broker approved provider calls outside the agent. Verify hashes again afterward.
- Separate development briefs from sealed evaluation briefs. Exclude Aster, prior tuned scenes and their near duplicates. Hold out entire object families, layouts and reference identities. Keep evaluation cameras, hidden geometry and judge labels inaccessible. Freeze before opening the holdout. Changes trigger a new run on fresh tasks.

## Trial matrix

Use at least three independent agent tiers identified by exact model and measured baseline ability, plus a deterministic scripted control. Run the same paired task, prompt, attachments, seed list, starting scene, budgets, allowed tools, timeout and retry policy for each tier within each comparison. Provide pre-extracted visual observations equally for text-only agents in one stratum. Evaluate raw multimodal input separately.

1. Pilot on 16 development briefs, two per domain, to estimate variance, repeat-render noise and achievable budgets. Include one-word prompts and highly constrained edits. Do not use pilot outcomes in the final score.
2. Proposed holdout starts with 48 briefs, six per domain. Include text only, detailed descriptions, single image, consistent multiple views, contradictory references and a locked edit. Use three paired seeds. Confirm sample size with pilot variance before freezing. Avoid claiming unseen generalization from random seeds alone.
3. First compare identical low-level tools versus planner only versus planner plus refinement on CPU. Then compare forced native, parametric, neural and hybrid construction on the common eligible subset. Run automatic selection separately. Keep concept off versus on and deterministic versus learned judging as separate ablations. Do not multiply every axis by default.
4. For missing hardware, incompatible licenses, absent templates or ineligible input, publish coverage and reason. Keep unavailable routes out of paired quality estimates. Count attempted failures, invalid artifacts and budget overruns in end-to-end success. Give all arms the same total cost caps, including internal concept generation, evaluation and repair. Report raw and cost-matched frontiers.
5. Randomize run order by task and device. Isolate cold caches and use identically primed warm caches. Clear cross-agent state. Capture raw outputs before any mandatory format translation and score final exports under a common neutral renderer as well as their intended materials.

## Development fixtures and model-specific probes

These public examples are for development only. A separate custodian should withhold the actual test briefs and camera angles. Derive reference images and region labels from independently authored, rights-cleared geometry. Keep source geometry away from the agent unless an edit is the task.

| Domain | Minimal intent | Controlled reference or edit |
|---|---|---|
| Characters | Traveling botanist | Change the hat brim without moving facial landmarks or clipping the hair |
| Creatures | Marsh bird | Match a bent beak and preserve leg contact in profile |
| Vehicles | Cargo tricycle | Match axle spacing and leave steering clearance below a front basket |
| Architecture | Courtyard library | Preserve a repeating window rhythm while widening an entrance |
| Environments | Riverside campsite | Reposition rocks without obstructing the path or moving the waterline |
| Furniture | Reading chair | Match curved arms while preserving seat dimensions |
| Mechanical | Articulated desk lamp | Move the shade while retaining pivot alignment |
| Products | Insulated flask | Change the handle while preserving cap clearance and finish |

Before full generative trials, use paired model probes on these fixtures. For each stage keep upstream inputs fixed, swap only that provider and save both its raw output and the downstream result.

- Concepts and multiview generation use the same subject and matched cameras. Measure user-constraint coverage, correspondence cycles, occluded detail errors and downstream reconstruction gain per extra inference.
- Reconstruction and texturing use the same cutout or mesh. Test shape in clay and appearance under two unseen light rigs. Compare seam discontinuities, missing components and topology before and after repair.
- Segmentation, landmark and depth probes use hidden labels, visibility flags and calibrated depth. Report per-class IoU, boundary accuracy, normalized landmark error, depth ranking and unsupported cases. Evaluate prompted mask coverage separately from semantic classification.
- Perceptual scoring uses deliberately corrupted pairs and anonymized human rankings. Measure pairwise agreement, false acceptance of structural defects and sensitivity to harmless camera changes. Never use the optimizer's own judge as the sole evaluator.

## Measurements per attempt

| Outcome | Measurement |
|---|---|
| Artistic quality | Randomized anonymous A/B renders, at least three independent raters, allow ties, record agreement. Score silhouette, structure, craft, material and coherence across views separately |
| Intent and reference fidelity | Explicit requirement pass rate, aligned foreground IoU, landmark error divided by subject extent, region palette difference, visible-only reprojection error and unseen-view consistency. Mark missing references N/A |
| Geometry and editability | Invalid coordinates, degenerate and non-manifold faces, unexpected boundaries, collisions, structural rule violations, locked-region drift, export and reload, required local edit success |
| Efficiency | Unique and effective instanced triangles, texture bytes, quality at fixed triangle budget, draw calls and retained editable regions |
| Agent burden | Exact tokenizer counts for input, output, schema, tool results, image billing units and cached tokens, tool calls, model cost and escalation count |
| Runtime | End-to-end wall time and each stage, cold and warm distributions, timeouts and cancellation. Report median and p95 with sample count |
| Memory | Peak process-tree resident memory and GPU allocation, baseline idle use, sampling interval, backend and device. Report unavailable counters as unknown. Separate integrated shared RAM and discrete VRAM |
| Correction | Proposed, accepted and rejected edits, iterations, rollback causes, protected-view regressions, time to first valid asset and best retained revision |
| Generalization | Break down results by unseen family, domain, complexity, input type and route. Publish worst-domain examples and failures |

Keep one JSONL record per attempt with manifest ID, task and seed, agent and engine IDs, arm, route requested and used, all budgets and observations above, hashes of output files, review IDs and failure labels. Preserve original artifacts privately. Never put credentials, full private prompts or absolute user paths in public logs.

## Decision rule

Predeclare the cheapest agent as the primary comparison. Report paired win rate with ties worth half, successful delivery rate, per-task changes and 95% intervals clustered by brief. Weight each domain equally. For the gap report the strong-minus-weak score before and after assistance, and report both absolute scores. A narrower gap caused by degrading the strong agent is a failure.

Provisional gate to lock after the pilot and before holdout access: lower confidence bound on weak-agent preference above 50%, no critical lock or privacy violation, valid delivery within a predeclared two-percentage-point noninferiority margin, and no budget overrun counted as success. Require adequate precision or report inconclusive. Publish compute and tokens alongside quality. Achieving fewer tokens alone does not establish better geometry.

Only open the next optional model stage when its isolated contribution beats the lower-cost alternative for a specified task. If no qualifying neural worker or live model access exists, publish the completed native strata and explicitly leave other cells untested.
