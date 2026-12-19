# Bleshy generation architecture and implementation sequence

Planning only · baseline 1f0591f · Apache-2.0 Rust core · local by default

**First prove that a modest agent can request an unfamiliar asset, inspect it, and correct one part without writing geometry code.** Use the existing scene, compiler and render passes. Make the first experiment work with no network, GPU, downloads or model runtime. Add learned components only where an ablation shows a quality gain.

[Source audit and model shortlist](../research/generation-audit.md) · [Frozen benchmark protocol](../benchmarks/generation-evaluation.md) · [Prior evidence](../archive/milestone5/TASK_LEDGER.md)

## Product contract

Accept text, a reference, an editable asset or a combination. Ask for clarification only when conflicting constraints materially change the result. A single word identifies a subject but often leaves the design open. Return a short editable interpretation with assumptions, such as “indoor reading chair, bentwood frame, upholstered seat, adult scale.” Treat inferred details as low-confidence defaults. State which sides were inferred. Never promise exact fidelity to an unseen surface.

Keep the common controls to subject, optional references with roles, intended use, style, quality and fidelity. Advanced settings expose route, region locks, provider, time, memory, cost and triangle limits. Autopilot works within prior permissions. Art director mode can pause after a draft, shape or material pass. Concept policy is independently off, auto or requested. A valid local result should remain available when optional services fail.

## Shared data and ownership

Keep these contracts small and versioned inside current crates first. Names below describe proposals.

| Value | Owner | Contents and invariants |
|---|---|---|
| GenerationIntent | commands | Subject, explicit requirements, style, target, seed, role-scoped reference handles, allowed routes, concept policy, resource and privacy ceilings. Distinguish supplied, measured and inferred values |
| ReferenceSet | evaluation + IO | Content digest, source, rights, view and intrinsics if known, masks, keypoints, relative depth, palette, confidence and conflicts. Every observation carries region and coordinate frame |
| ConstructionPlan | geometry | Stable semantic part IDs, parent and attachment frames, scale, symmetry, support, clearance, articulation, material purpose, visible-detail budget, alternative constructors and checks |
| Candidate | scene | Immutable parent revision, editable scene delta, generators, source lineage and mapping to parts. Mark dense unsupported regions as mesh-only |
| Evaluation | evaluation | Per-view and per-region residuals, confidence, failed invariants, uncertainty, measured cost and proposed local action |
| Job | commands | Input snapshot, chosen route and reason, checkpoints, seed, deadlines, artifacts, cancellation and actual resource use. One commit gate owns scene writes |

The agent supplies intent. A local phrase and unit parser, aliases, tagged recipe lookup, style defaults and relationship rules compile a draft even without an LLM. Defer unknown semantics explicitly. Avoid substituting a generic box for a finished model. Ask for a discriminator, offer a labeled blockout or select another allowed route. Add category data through composable rules. Keep dispatch, cache, evaluation and repair identical across domains.

| Domain | Structure and proportion rules | Detail and failure checks |
|---|---|---|
| Characters | Skeleton ratios, eye and garment anchors | Lid clearance, scalp penetration, hair part, profile and expression |
| Creatures | Axial curve, limbs, bilateral pairs | Foot contacts, joint bend, wing and tail clearance |
| Vehicles | Chassis, axle spacing and wheel radius | Wheel arch clearance, steering envelope and grounded wheels |
| Architecture | Storeys, spans, openings and modules | Wall thickness, door clearance, stairs and repeated bays |
| Environments | Paths, terrain, nested assemblies, density fields | Traversal, sight lines, distribution, instancing and LOD |
| Furniture | Load path, seat and work heights | Leg contact, joinery and usable space |
| Mechanical | Shafts, mating axes, tolerances | Travel limits, fastener access and interference |
| Products | Functional envelope, wall and grip | Seams, bevel scale, handle clearance and material transitions |

A chair leg, robot foot and building column all use support and contact constraints. Detail is allocated by projected size, purpose and residual error. A screw below the target pixel footprint becomes baked detail when allowed. Preserve structural parts and editable interfaces. Apply material defaults by physical role, then style and explicit overrides. Plan UV density, texture size, instancing, decimation and export against the delivery target. Validate the exported result with an independent reader and a matching preview.

## Four routes with one selection policy

| Route | Construction boundary | Typical choice |
|---|---|---|
| Native procedural | Analytic construction, curves, sweeps, SDF, constraints and procedural materials. No external foundation or inference | Dimensioned shelf, lamp or mechanical bracket |
| Asset-informed parametric | Retrieve an approved local foundation, fit anchors and deform editable components. No inference required | Character bust, articulated template or modular facade |
| Pretrained neural | Provider generates shape or appearance. Import, validate and serialize without aesthetic repair. Keep raw output and count all conditioning stages | Unusual organic shape with a strong image and a qualified worker |
| Hybrid | Explicitly combine learned output with deterministic fitting, part replacement, repair, UV or material synthesis. Preserve source-to-edit correspondence | Neural creature torso with procedural jointed legs or a reconstructed chair with fitted supports |

Track inference used in planning, construction and judging separately. A neural concept used to construct a native mesh is hybrid for the controlled comparison. Evaluation-only inference cannot change an independent route's construction. Allow forcing each route. Return unavailable with exact reasons when forced, without silently changing route.

1. Eliminate routes that violate user choice, privacy, source permissions, available inputs, provider compatibility, required editability or physical resource ceilings. Unknown peak working sets cannot be auto-selected. Reserve headroom for OS, renderer, staging, concurrent jobs and integrated graphics shared RAM.
2. Prefer direct recipes for simple constrained work. Prefer reliable template fits for identity and topology. Consider learned shape for uncovered forms only with a tested model profile. Use hybrid when local edits are required and feasible.
3. Rank survivors by measured success on similar held-out tasks, reference coverage, expected editability and cost. Until enough measurements exist use the ordered rules above. Show the reason and rejected alternatives on demand. Never downgrade required fidelity silently.
4. For an unavailable optional stage, resume at the last valid checkpoint with an allowed cheaper route or return a partial result. No automatic remote escalation. Enforce cumulative cost across retries.

CPU-only uses Rust geometry, local editable foundations, raster previews and deterministic metrics. Probe integrated adapters with a small render and compare with CPU output before enabling. GPU inference and rendering run sequentially when memory is tight. Remote inference requires a user-configured provider, data scope and cost limit. No implicit uploads, external fetches or requirement for Python, CUDA or weights.

## Reference and concept pipeline

1. Decode bounded files locally. Treat URLs and embedded text as untrusted data. Require network opt-in and permitted origins. Resolve reference roles such as silhouette, material, pose, construction, lighting or regional identity. A color swatch cannot determine proportions.
2. Normalize units, orientation, subject crop and camera hypotheses. Start with silhouettes, contours, symmetry axes, dominant colors, local cross sections and known mesh bounds. Optional perception adds masks, landmarks, descriptors and relative depth. Score confidence per observation. Relative depth does not supply absolute scale.
3. Resolve conflicts by explicit locks, user priorities, compatible measured evidence and finally priors. Do not average incompatible poses. Preserve alternatives and show unresolved regions.
4. Skip concepts when a direct construction plan or sufficient references exist. For ambiguous expensive requests, render inexpensive native silhouettes first. In auto mode request one learned concept only if permitted and likely to resolve an important uncertainty. Generate alternatives on request or when ambiguity persists within budget.
5. Prefer true views of one provisional mesh. For learned proposals use joint camera-conditioned synthesis or geometry-conditioned views of that mesh. Estimate camera alignment, project correspondences through depth with visibility tests, reject occluded samples and measure bidirectional reprojection, silhouette overlap and landmark cycles. Use separate validation views. Quarantine contradictory images and label hidden surfaces as hypotheses. A shared seed alone gives no geometric guarantee.
6. Cache raw observations, embeddings, concepts and turnarounds independently. Key by content digest, mask, role, pose, camera, preprocessing, provider and weight digest, seed, settings and schema version as applicable. Separate private projects and permission scopes. Reuse exact hits, invalidate dependent entries, cap bytes by LRU and support deletion. Never reuse a failed or unlicensed result as evidence.

## Repair decisions

Use matched cameras, neutral clay, object IDs, depth, normals, unlit color and final shaded views. Select front, side, rear and three-quarter views plus a task-specific close-up. Reserve at least one angle outside the optimizer. Diagnose the first failing layer before editing.

| Residual | Discriminator | Permitted local response |
|---|---|---|
| Topology | Nonfinite, degenerate, inverted, invalid seam or unexpected open boundary | Repair affected patch and check neighboring seams |
| Proportions | Multiple landmarks drift together across aligned views | Fit parent frame or solve bounded ratios |
| Geometry | Stable localized depth or silhouette mismatch with valid topology | Adjust profile, guide or local mesh within anchors |
| Material | Shape passes, neutral unlit colors differ | Adjust region albedo or UV placement |
| Lighting | Unlit passes and residual follows the light | Change light or exposure in a diagnostic copy, preserve material |
| Ambiguity | Incompatible camera, pose or observation conflicts | Lower confidence, request another view or retain alternatives |

Locks cover shape, transform, material, topology, identity and descendants separately. Resolve modifier dependencies, shared geometry, parent transforms, UV and texture aliases before edits. Copy shared data on write. Store region fingerprints and world-space anchors. Reject changes to protected channels even through indirect edits. If remeshing loses correspondence stop and require explicit unlock. A hair repair may adjust guide curves outside the face while preserving the forehead contact boundary.

Checkpoint the candidate, propose the smallest bounded change, re-render affected views and neighbors, and compare on unchanged cameras. Reject any invalid export, severe new intersection, lock violation or regression above tolerance on protected views. Accept only if the target residual improves beyond repeat-render noise and the global result remains acceptable. Restore the best valid revision on cancellation, plateau, exhausted time, cost or iteration budget. Start with two stale attempts and three total edits for previews, calibrate per task. Report unresolved defects. Escalate from deterministic tests to available lightweight vision and then to optional paid review only if uncertainty justifies the cost.

## MCP and agent behavior

Keep the existing discovery, execution and inspection surface. Add compact operations behind it. Keep large inputs, previews and diagnostics in local artifacts. Example proposed messages inside the existing wrappers follow.

```json
{"op":"generate","intent":"folding walnut chair","refs":["ref_7"],"target":"game","quality":"high","concepts":"auto","async":true}
{"job":"j9","state":"running","stage":"fit","route":"parametric","revision":3,"preview":"img_4"}
{"op":"refine","job":"j9","region":"seat","goal":"match depth","lock":["frame","hinges"],"base_revision":3}
```

Expose only related commands, example and cost through discovery. Inspect by job, region or artifact with cursor and byte cap. Keep responses free of binary blobs and full scene dumps. Target a twofold decrease in median tool-context tokens relative to the current full discovery transcript, measured with each agent's tokenizer.

Queue long work outside the stdio reader. Persist stage changes and checkpoints locally. States are queued, running, waiting for approval, succeeded, partial, failed and cancelled. Poll with a cursor, support idempotent requests, cancel and resume from verified revisions. Propagate one token and deadline into all child operations. Bound worker output and wait time, terminate stalled workers, release leases and discard partial writes. Commit by compare-and-swap on scene revision. Report conflicts instead of overwriting user edits.

Extend the current workflow graph with typed artifact inputs, optional providers, evaluation branches and bounded retry nodes. Validate cycles, capabilities, permissions and worst-case cost at submission. A custom agent can replace a single stage with an approved tool or its own supplied artifact. No arbitrary shell execution from model arguments.

**Proposed system instruction for connected agents**

> Send the subject, constraints, intended use and reference roles in one request. Let Bleshy plan construction and choose an allowed route. Preserve approved regions. Inspect the smallest relevant preview and diagnostic before requesting a local edit. Ask only about consequential unresolved choices. Do not invent hidden detail as fact, disclose private material, install models or authorize charges. State the actual route, artifacts, verified checks and remaining defects.

## Implementation sequence and exit gates

| Order | Deliverable and dependency | Exit evidence |
|---|---|---|
| 0 | Freeze baseline, register training-free evaluation and separate development from holdouts | Signed run manifests, replay and failure accounting under the protocol |
| 1 | Native intent-to-plan and reference fitting on a chair, creature and vehicle using existing scene and solver | CPU-only text and reference runs. Correct a seeded defect locally with the rest locked. Compare against baseline before expanding |
| 2 | Shared part rules for all eight domains, template fitting, multiview checks, rollback and export | Unseen combinations, camera mismatch and collision tests. No silent primitive substitutes or false success |
| 3 | Add small optional perception packs after qualification. Cache only measured expensive work | Compared with deterministic baseline, lower target error on held-out references under budget, clean uninstall and offline replay |
| 4 | Qualify one reconstruction worker, then one optional concept or multiview provider and a texture pass | Raw neural and hybrid outputs separable, measured incremental benefit, licenses recorded. Skip unsupported devices |
| 5 | Expose proven operations via compact MCP, cancellable jobs, custom workflows and optional remote adapters | Disconnect, cancellation, stale revision and budget tests. Small-agent benchmark passes or remains explicitly inconclusive |
| 6 | Extend persistent parts and constraints to rigs, animation, environments, shot cameras, timelines and optional video adapters | Preserve region identity across poses and shots. No dependency on video generation for modeling |

Do not add a distributed scheduler, provider marketplace, new mandatory runtime or custom training pipeline. Revisit infrastructure only after profiling. The first implementation decision is whether the CPU-only vertical slice improves results with a frozen weak agent.
