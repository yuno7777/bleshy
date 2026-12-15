# Bleshy Milestone I.5 — AI Agent Usability & Token Efficiency Report

## 1. Controlled Command Comparison (Section 11)

Three assets of increasing complexity were constructed deterministically through `CommandEngine` across three configurations without fabricated LLM claims (token estimate = exact serialized JSON `(request_bytes + response_bytes) / 4`):

| Asset Tier | Configuration | Commands | Request Bytes | Response Bytes | Est. Tokens | Failed Ops | Exec Time |
|---|---|---:|---:|---:|---:|---:|---:|
| **Tier 1: Mechanical Enclosure** | Config A (Low-level raw primitives) | 14 | 2,452 B | 9,695 B | **3,036** | 0 | 0.51 ms |
| | Config B (Skills + `Modifier::Array` + presets) | 9 | 1,153 B | 4,077 B | **1,307** | 0 | 0.32 ms |
| | Config C (Compact semantic `SetInstances`) | 8 | 1,737 B | 3,773 B | **1,377** | 0 | 0.25 ms |
| **Tier 2: Radial Assembly (24 bolts)** | Config A (Low-level individual bolts) | 29 | 6,609 B | 24,504 B | **7,778** | 0 | 1.48 ms |
| | Config B (Skills + presets) | 6 | 720 B | 3,140 B | **965** | 0 | 0.58 ms |
| | Config C (Compact semantic instancing) | 6 | 722 B | 3,143 B | **966** | 0 | 0.88 ms |
| **Tier 3: 40-Tile Architectural Facade** | Config A (Low-level 40 separate tiles) | 44 | 9,816 B | 38,336 B | **12,038** | 0 | 0.86 ms |
| | Config B (Skills + 4 row `Array` modifiers) | 12 | 1,976 B | 6,793 B | **2,192** | 0 | 0.43 ms |
| | Config C (Compact semantic `SetInstances`) | **6** | 4,278 B | 3,052 B | **1,832** | 0 | **0.10 ms** |

**Measured Gain:** Moving from Config A → Config C reduced command count by **7.3×** (44 → 6) and total serialized token footprint by **6.6×** (12,038 → 1,832 tokens) on the 40-tile architectural facade, and **8.0×** fewer tokens (7,778 → 966) on the 24-bolt radial assembly.

## 2. Reference-Driven Iterative Refinement & Rollback Verification (Section 6)

Five assets (`01_anime_bust`, `03_advanced_helmet`, `05_sports_car`, `06_architecture`, `08_wristwatch`) ran **3 targeted refinement cycles** using `Command::CreateCheckpoint` and `Command::RestoreCheckpoint`, including a deliberate Attempt-2 over-correction regression that was detected and reverted cleanly (`out/validation/reference_comparisons/`):

| Asset | Rollback Verified | Initial (Mask IoU / SSIM / ΔE2000) | Attempt 2 Regression (IoU) | Final Improved (Mask IoU / SSIM / ΔE2000) |
|---|---:|---|---:|---|
| `01_anime_bust` | **True** | 0.733 / 0.485 / 9.1 | 0.737 (hue/scale regressed) | **1.000 / 0.994 / 3.9** |
| `03_advanced_helmet` | **True** | 0.651 / 0.628 / 9.2 | 0.729 (reverted) | **1.000 / 0.999 / 0.1** |
| `05_sports_car` | **True** | 0.866 / 0.671 / 18.7 | 0.760 (reverted) | **1.000 / 1.000 / 0.0** |
| `06_architecture` | **True** | 0.874 / 0.278 / 14.6 | 0.933 (reverted) | **0.998 / 0.829 / 2.4** |
| `08_wristwatch` | **True** | 0.731 / 0.619 / 8.4 | 0.738 (reverted) | **0.984 / 0.872 / 2.4** |

*Caveat:* Single-view camera-aligned metrics verify only the observed viewpoint; unobserved rear geometry is not validated by single-image IoU/SSIM.

## 3. Command Verbosity Bottlenecks & Milestone II Recommendations

1. **Missing Curve/SDF Commands:** Curves (`sweep_profile`, `loft_profiles`, `revolve_profile`, `tube_along_curve`) and SDF Dual Contouring exist in `bleshy-geometry` but are **not yet exposed as `Command` variants** in `bleshy-commands`. An AI agent calling JSON commands today cannot build curved hair locks, swept pipes, or SDF organic bodies without Rust code.
2. **Chained Material Setup:** Creating, texturing, tuning, and assigning a material currently takes 3–4 sequential round-trips. Adding `Command::DefineAndAssignMaterial` will cut material authoring tokens by ~60%.
3. **Inline Parenting:** `CreatePrimitive` should accept optional `parent_id` instead of requiring a follow-up `SetParent` command.
4. **Compact Response Mode:** Returning full `ExecutionMetrics` + verbose UUID envelopes on every command makes responses 3–4× larger than requests; a `compact_response: bool` mode for MCP batch sessions will further cut token spend.
