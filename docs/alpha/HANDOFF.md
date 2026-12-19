# Bleshy 0.1 Alpha engineering handoff

Historical benchmark at engine revision 1d08846, Windows x64. The verified scope is local procedural modelling, cutaway environments and editable exports. The shipping build adds a vertex-cache safeguard. See the [release notes](../RELEASE.md) for current scope.

## Reproduction

From the workspace root on Windows, use the locked toolchain and `docs/release/windows.ps1`. Run `python docs/alpha/evaluate.py` once per new build. It copies both programs, checks SHA-256 before every case and refuses to overwrite a run directory. The directory is `out/alpha/<first-12-CLI-hash>`. Run these with the same binaries in place, substituting the actual directory for RUN.

```powershell
python docs/alpha/workflows.py RUN
node docs/alpha/validate.cjs RUN
python docs/release/profiles.py
python docs/alpha/windows_qa.py out/distribution/release/bleshy-desktop.exe RUN
```

The harness uses Python, Pillow, psutil and the Khronos glTF validator installed under out/public. These are evaluation dependencies. The executable does not require them for native generation. Paths for the generated projects, views, and exports use the zero-based row index. The five-level comparison lives in `out/public/profiles/<hash>`. The earlier run under `out/alpha/a30de72726dd` predates the radio correction and pose matching. It did not archive executables.

## Measurements

Run 5e54fdd53f0f on the RTX 4060 laptop. Of 26 briefs, 23 generated editable scenes and 3 returned unsupported subject errors. All 23 model GLBs and seven additional workflow exports had zero errors and warnings in Khronos glTF Validator 2.0.0-dev.3.10. Validation does not test semantics. The remaining results include rejected prompts.

- Median generation took 18.77 ms over successful prompts. The median 448 px CPU render took 29.13 ms. Cold GPU render calls had a 520.99 ms median.
- The maximum observed working set was 24.23 MiB before GPU rendering and 169.84 MiB overall. Dedicated GPU samples reached 156.35 MiB. One of 23 GPU trials had no sample. Short-lived allocations can be missed. No hard VRAM ceiling is inferred.
- Median geometry used 4,992 triangles. Mesh nodes and unique meshes had medians of 61 and 30. Each unique mesh retained editable data. The highest triangle count was 14,268 and the highest texture storage was 40,960 bytes in Standard.
- All 20 profile projects reopened. The workshop increased from 294 parts in Draft to 534 in Studio. Median generation time rose from 16.36 to 60.48 ms. Lower profiles saved geometry but did not always improve latency. The uniform scope upgrade went from 54 to 84 nodes before regional refinement and checkpoint restoration.
- Workspace tests passed 123 with two opt-in skips. The optional neural worker test passed separately before the final handle and pose correction. The portrait review stayed deferred. Workspace formatting and Clippy with warnings denied passed.

## Scope and visual review

See [command guide](LEDGER.md), [technical results](results.json) and [profile measurements](profiles.json). Geometry validation, intent and visual review are separate. Successful export does not establish functional or manufacturing accuracy.

| Cases | Visual findings |
| --- | --- |
| 0-3 | The radio has a legible tuning scale, speaker and contrasting trim. The padded chair has visible braces. The compressor lacks working hoses. The patient monitor has a readable trace and controls but a bare rear. |
| 4-7 | The gate reads as a freestanding portal. The truck has a simplified cargo body. The reactor is a generic glowing cylinder. The scope has a distinct control bank and waveform but limited rear detail. |
| 8-10 | The wood speaker resolves the compound noun. The cardiac analyzer reuses the patient monitor. The irrigation controller was rejected. |
| 11-13 | Furnished bedroom and work surfaces have coherent scale. The workshop and warehouse share a small room footprint. Racking and cartons improve the warehouse, which still lacks industrial scale. |
| 14-17 | The street and market are frontal facades. The low-poly camp reads clearly. The station shares the workroom layout. Flat backs and repetitive shapes limit free-camera use. |
| 18-20 | The office resembles a home study. The apartment has a real passage between rooms. Interior framing shows the first room. Insulation and frost provide limited polar context. |
| 21-25 | Three plausible object classes on the old five-case set versus one previously. These prompts have since been seen. The speaker and amplifier miss the ivory finish. Backpack and typewriter remain unsupported. |

The High and Studio radio close-ups show more vents and surface details. Studio is often difficult to distinguish at room scale. The wood pattern can be oversized. Generated scenes use shared source meshes, not explicit instance transforms in this trial. Opaque GLB compatibility does not imply parity for every material or renderer.

## Acceptance evidence and limits

- A, B, E, F and I exercise stdio MCP calls, scene saves, regional edits, checkpoint or undo behavior and GLB output. The warehouse case is hundreds of nodes. Camera commands do not measure interactive frame rates. The harness does not use a remote LLM. Zero model tokens means no model was invoked.
- C samples a reference swatch and applies it to a known object category. No claim of general shape reconstruction. The optional offline worker integration test separately exercised depth inference, image similarity and cancellation. TripoSR remains experimental.
- D upgrades a uniform Draft instrument, changes a component and restores a checkpoint. No continuous streaming, automatic resumable generation or general preservation of manually sculpted vertices is promised.
- G produces coordinated chair variants, saves a versioned recipe, and checks radio hardware counts. Arbitrary community plugins, mixed-category collection planning and broad seed variation remain future work.
- H uses isolated Windows app profiles, a real worker edit and a deliberately incomplete later revision. The screenshots show recovery, empty and failure states, model selection, materials, packs, MCP, compact and light layouts. This is scripted startup and recovery, not manual testing of every drag, shortcut, dialog or long editing session.
- The CLI samples process high-water working set and Windows GPU dedicated allocation counters. CPU peaks include export and image generation. GPU timing includes cold initialization and PNG output. The profile study records median generation calls over three fresh processes. All figures are local measurements, not requirements or cross-machine predictions.

## Cleanup boundaries and open checks

- Apache-2.0 core. Windows normal dependency scan covered 236 package versions with no missing root notices. Inspect `out/alpha/notices.txt`, font terms OFL-1.1 and Ubuntu-font-1.0, Unicode and bundled data obligations before distribution. Other target inventories are pending.
- RustSec database revision 5b2b7853b76ff541d8c5af72de0f8b919abed179 reported zero known vulnerabilities and unmaintained zbus_names, zvariant and zvariant_derive. Review the dependency chain before shipping. Advisory results are in `out/public/audit_alpha.log`.
- A local history signature scan flagged a URL test fixture in worker code and multiple author identities. Review author privacy and private material before publication. A pattern scan cannot establish absence of secrets.
- Keep out/, target/, generated QA profiles, benchmark binaries, temporary scripts, private reference images and local credentials outside Git. Optional lab and weights live in out/m6/lab, dino, depth, tripo-weights and TripoSR. Local settings and recoverable revisions live under %LOCALAPPDATA%/Bleshy/Studio. Do not remove unsaved user revisions. Check native debug paths again before packaging.
- Windows builds and execution only. Clean-host installation, Linux and macOS runs, external DCC round-trips, long interactive performance testing, signing, hosted CI and provider-specific agent costs remain unverified. No history edits, release packaging, publication, external push or visibility changes in this phase.
