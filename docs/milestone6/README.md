# Milestone VI pilot

The headless engine works offline without model packs. Run the CLI with `mcp` and send a command through `bleshy_exec`, or enter `generate Studio teal radio` in [Studio](../desktop.md) Workflows.

```json
{"op":"generate_asset","intent":"teal radio","name":"Studio","max_triangles":100000}
```

The command chooses one of eight construction families using whole words. It recognizes a limited vocabulary for dimensions, style, palette and components. Unsupported subjects return an error. Mixed prompts can select the first matching family and unrecognized details can be omitted. Each builder creates a root, named child meshes and material assignments. Inspect the native scene before export. The command is undoable as one transaction.

## Character foundations

Use [fit_example.py](fit_example.py) with the locally generated Aster scene to reproduce the 71-part outfit transfer. Provide a native editable scene in `portrait_path`. Supply a `head_fit` with world-space `neck` and `crown` points, a `forward` direction and a `roles` map from exact source names to skin, hair or preserve. Preserve expects a slot-zero material. Only selected meshes are imported. Mirrored or singular transforms are rejected. Without explicit landmarks the legacy bust adapter remains available.

[measure_humans.py](measure_humans.py) reads local humanoid joint transforms without extracting meshes. Upper arm span divided by ankle midpoint to head joint distance was 0.24197 and 0.28321 for the two Business VRMs and 0.16569 for Sendagaya. The `shoulder_ratio` parameter maps this measurement onto a bounded garment build. Default and anime presets use the first and third measurements respectively. This is a proportion cue with clamping, not identity reconstruction. The downloads and model weights remain local.

## Isolated model experiments

- [DINOv2 Small](dino.json) matched 6 of 6 front renders against three-quarter views. The subjects were from distinct categories. A separate [reference trial](reference_trial.py) compares a reference with renders of alternative briefs, regenerates the winner, changes one part and checks that all other material assignments remain identical. CPU is the default. The optional CUDA path requires a compatible PyTorch build and remains untested.
- [Depth Anything V2 Small](depth.json) gave 0.9906 to 0.9991 correlation after unflipping mirrored predictions. This measures repeatability. Relative depth has no calibrated distance here.
- [TripoSR](tripo.json) produced one watertight component with 14,548 triangles at grid resolution 96. The initial unmasked attempt had inverted normals and an incompatible up axis. The second used a transparent render composited over gray, corrected orientation and outward winding. The chair still lost two legs and showed surface ripples. Keep it experimental. The native `import_neural_draft` command takes an empty scene, local GLB path, source_model and target_triangles_per_mesh. It repairs, unwraps and creates editable geometry. The resulting mesh has no automatic semantic part separation.

![Reference, depth, raw attempt, corrected draft and native edit](perception.png)

### Reproduction

Use Python 3.11 on Windows. The measurement scripts use Windows peak working set. The [lab dependencies](lab.txt) are separate from Cargo. Install the CPU Torch wheels from the PyTorch CPU index. Prefetch only on explicit setup. Use the revisions in dino.json and depth.json for facebook/dinov2-small and depth-anything/Depth-Anything-V2-Small-hf. Place config.json, preprocessor_config.json and model.safetensors with HF download metadata in out/m6/dino and out/m6/depth respectively. Run perception.py once per directory name. Studio checks the pinned weight hashes.

For the reconstruction experiment, use VAST-AI-Research/TripoSR at 107cefdc244c39106fa830359024f6a2f1c78871 in out/m6/TripoSR, stabilityai/TripoSR at 5b521936b01fbe1890f6f9baed0254ab6351c04a in out/m6/tripo-weights and cache facebook/dino-vitb16 config.json. Use only a trusted checkout. The probe makes a local adapter copy, loads tensors with weights_only, skips optional rembg and uses scikit-image CPU marching cubes. Timings exclude initial dependency imports, hashing and downloads. The trained models are separate from the Apache-2.0 core.

```powershell
out/m6/baseline.exe render out/m6/baseline/11/scene.bscene.json --out out/m6/masked.png --transparent --backend cpu --width 512 --height 512
out/m6/lab/Scripts/python.exe docs/milestone6/tripo_probe.py
out/m6/lab/Scripts/python.exe docs/milestone6/reference_trial.py --draft out/m6/neural.glb
out/m6/lab/Scripts/python.exe docs/milestone6/reference_trial.py
```

## Frozen native trial

The control uses the nearest direct legacy recipe with explicit mappings, including two configured outfits. Missing direct recipes are recorded as gaps. The candidate receives the unchanged text. Both run through fresh local stdio sessions, the same studio light, CPU renderer, three views, native save and GLB export. The driver hashes the read-only executable, briefs, itself and Rust sources. Build the binaries outside the trials and place them as read-only baseline.exe and candidate.exe under out/m6. Run pilot.py with baseline then candidate. Run the independent milestone5/check_glb.py on each output tree.

This is a scripted coverage pilot with known briefs. It does not establish generalization to held-out prompts, a human quality score, freeform agent success or equivalence to commercial generators. Process timings include machine load. Request bytes are serialized JSON sizes, not token counts.


### Observed results on Windows

| Population | Completed | Build ms | Save, export and three renders including build, ms | Peak working set MiB | Triangles |
|---|---:|---:|---:|---:|---:|
| Legacy recipes | 12/16 | 0.82 | 34.94 | 14.94 | 1,070 |
| Candidate on the same twelve | 12/12 | 17.46 | 234.05 | 22.02 | 8,624 |
| Candidate overall | 16/16 | 22.71 | 224.94 | 28.20 | 12,462 |

Values are medians. The largest candidate process peak was 87.62 MiB. The candidate ran while a desktop build was active. Treat differences in timing as indicative only. The independent reader matched every GLB triangle count. Each candidate scene had 21 to 149 uniquely named editable mesh objects. The first pair of columns on each sheet compares the control on the left with the candidate on the right.

![People, birds, vehicles and architecture](comparison1.png)

![Environments, furniture, mechanical and audio models](comparison2.png)

The two people share a face and haircut. The longer coat obscures pocket detail. The birds and vehicles have legible but simplified shapes. The pavilion and gateway reuse similar roofs. In the orchard the gold-colored canopy reads like metal. Seat cushions, slats, linkages and radio controls improve recognition. The baseline tree render only shows a canopy, so that comparison also reflects camera framing. No Rust changes were made to target individual outputs during either run.

[Raw control](baseline.json) · [Raw candidate](candidate.json) · [Independent checks](verify.py)

