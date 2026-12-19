# Windows first-run checks

From a Windows checkout with Python 3, point the verifier at a **trusted**, extracted
package. It executes both binaries. Omit `--screenshot launch.png` on headless hosts.

```powershell
python docs/release/first_run.py "C:\Bleshy portable" --screenshot launch.png
```

The check copies the example into temporary storage, validates the saved JSON and
GLB header, upgrades a draft radio over CLI MCP and checks Studio MCP discovery.
The optional desktop check launches the default scene with a separate empty profile,
requires a completed GLB and saves a fresh screenshot. Review the PNG manually.
Child processes get only Windows system paths and temporary profile variables.
This catches dependencies on shell settings and working directories. It does
not isolate system DLLs, registry settings or hardware like a fresh Windows VM.

Windows PR checks stage debug binaries for the headless test. The distribution
workflow runs it on the extracted release ZIP. To test a new candidate locally
without replacing earlier packages, run `./docs/release/windows.ps1` followed by
`python docs/release/alpha.py --desktop --out-dir out/first-run-candidate`.

# Frozen Windows pilot

The baseline is the previous local Studio CLI from d875a02. Both binaries were copied to read-only files before testing. [Results](results.json) records their SHA-256 hashes, each prompt, technical outcomes and visual review. The same 100,000-triangle ceiling applied to every request. Actual triangle counts differ.

| Measure | Previous | Candidate |
| --- | ---: | ---: |
| Generated and passed structural GLB check | 16/38 | 36/38 |
| Median generation call on the same 16 returning prompts | 24.27 ms | 19.50 ms |
| Editable mesh objects across those 16 | 541 | 667 |
| Distinct scene meshes across those 16 | 541 | 271 |
| Total triangles across those 16 | 105,188 | 99,864 |

A structural pass only means the generator returned geometry and the exported file passed the local checker. Two candidate prompts were rejected, two produced the wrong subject, and several reused effectively identical construction. The five unseen object combinations yielded only one plausible match. The arctic laboratory reused the station without a visible arctic setting. The generator needs better noun resolution, equipment differentiation and regional context before broad release.

## Visual review

Each group shows the shaded three-quarter view, front view and neutral clay view. Missing results stay in place. The review is subjective and unblinded.

| Set | Previous | Candidate |
| --- | --- | --- |
| Electronics, furniture, machinery | [Gallery](baseline-0.jpg) | [Gallery](candidate-0.jpg) |
| Architecture, props, unseen combinations | [Gallery](baseline-15.jpg) | [Gallery](candidate-15.jpg) |
| Environments | [Gallery](baseline-30.jpg) | [Gallery](candidate-30.jpg) |

## Measurements and reproduction

Windows 11, 16 GB installed RAM, RTX 4060 Laptop GPU with 8,188 MiB reported VRAM. Each request ran in its own local stdio MCP process. Zero LLM tokens were used during the harness. Generation time covers one call including JSON transport and possible process startup. Some tests overlapped the run. Single observations are unsuitable for precise speedup claims.

- CPU rendering used 448-pixel square images. The largest candidate working set before GPU rendering was 21.90 MiB. The CPU metric includes export. Texture bytes count RGBA8 source images. Repeated references share scene meshes. Explicit instance transform lists were empty.
- A separate GPU-required front render succeeded for all 36 returned candidates. Median cold GPU call was 597.7 ms. Maximum observed per-process dedicated GPU memory was 156.35 MiB via Windows PDH at roughly 65 ms intervals. This sampling can miss peaks. CPU and GPU measurements are separate. Baseline GPU usage was not sampled.
- The embedded image count checks GLB packaging. The independent checker reads positions and triangle indices. It does not validate the full glTF specification, compare appearances in third-party tools, or detect intersections. The native viewport redraw samples cover 12 angles each at desktop and compact sizes. They exclude worker time.
- For a fresh run, install Python, Pillow and psutil. Put both frozen executables under a fresh `out/public` as `baseline.exe` and `candidate.exe`. From the project root run `python docs/release/trial.py`. The script refuses to overwrite trial folders. The 32 declared briefs are in [briefs.json](briefs.json). The candidate hash seeds five more object combinations and one environment drawn from an internal list. This is an internal holdout, without independent external curation. Human ratings and native profiles were appended separately.

## Profile comparison

[Contact sheet](profiles.jpg) ? [Per-run measurements](profiles.json)

Four prompts were held constant across five levels using the same CLI hash and seed. Every scene reopened with its level intact. Each cell used three fresh MCP processes for timing and a separate CPU render and reload. Median times include startup and transport. Peak working set was sampled before rendering. Each row below summarizes the four subjects by median. The harness used zero model tokens.

| Level | Generation ms | Triangles | Peak MiB | Texture KiB |
| --- | ---: | ---: | ---: | ---: |
| Draft | 19.19 | 2,228 | 9.99 | 0 |
| Lightweight | 14.67 | 2,648 | 10.37 | 2 |
| Standard | 17.97 | 5,560 | 11.25 | 12 |
| High | 27.29 | 14,642 | 12.76 | 48 |
| Studio | 41.99 | 27,298 | 14.28 | 192 |

Draft used less memory but startup variation obscured any speed advantage over Lightweight. The radio gained fittings, polished edges and casing vents. Console readouts and grille slats appeared at Standard and dial marks at High. The workshop and bedroom retained their main layout. At full-room framing the difference between High and Studio was small. Use Standard for composition and higher detail for close views.

## Windows package verification

The pilot and the distributable use separate builds. The initial Khronos glTF Validator run identified one out-of-range red channel in the street sign. The exporter now separates emission strength from color via KHR_materials_emissive_strength. Re-exporting saved scenes leaves the frozen trial and its scores untouched. The package includes the validation report for both export passes.

From the repository root after the pilot, use PowerShell with Node.js and Python installed.

```powershell
.\docs\release\windows.ps1
npm.cmd install --prefix out/public --ignore-scripts --no-audit --no-fund gltf-validator@2.0.0-dev.3.10
python docs/release/profiles.py
python docs/release/package.py
python docs/release/verify.py
```

The Windows build remaps Rust source paths. Packaging also masks the local user directory in native AWS-LC diagnostic source-file strings on an unsigned copy. It preserves byte offsets and rejects unexpected remaining paths. Sign only after this step. The package script checks for the current profile path, runs the external validator locally, gathers license files and verifies archive integrity. The smoke test extracts to a fresh folder, checks the GUI subsystem, reloads the editable projects, edits a room through MCP and launches Studio with temporary settings.

## Publication checklist

- The pre-candidate scan covered 491 historical blobs reachable from local refs. Largest blob was 801,980 bytes. No matching key signatures, absolute home paths or known weight suffixes were detected. One email-like match was a URL parser test. Commit metadata includes one non-noreply address. Review that identity and historical imagery before publishing. No history was rewritten.
- Windows normal dependency inventory covered 236 third-party package versions. [notices.py](notices.py) gathers local license files and bundled font terms and references Apache or Boost terms where packages omit root license files. Verify copyright notices, font obligations and the other targets separately. The current license allowlist needs review for the bundled fonts. The package contains no neural weights, private reference files or external asset collections.
- Validate clean-host installation, external GLB viewers, Linux and macOS builds, advisories, CI and signing before distribution. No public release or visibility change is authorized.
