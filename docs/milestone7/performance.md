# Windows release measurements

One local release run, with a new project directory and OS disk caches left intact. No performance comparison to prior builds is inferred.

| Measurement | Observed |
|---|---:|
| Launch to visible window | 0.63 s |
| Launch to first radio revision | 1.41 s |
| Idle working set, median of five samples | 162.6 MiB |
| Idle CPU, one logical core basis | 0.0% |
| Window close to process exit | 177.1 ms |
| Generate character, render, save and export | 213.01 ms |
| Import GLB, render, save and export | 168.99 ms |
| Textured finish, render, save and export | 229.06 ms |

Worker measurements include child startup, one 384-pixel CPU render, scene save and GLB output. They do not isolate export. Idle memory measures the app process. Optional inference runs in a separate child. Device-wide GPU samples include other apps and are recorded in idle.json when available.

## Interactive viewport

| Scene | Triangles | Median CPU redraw |
|---|---:|---:|
| create | 7,640 | 9.55 ms |
| model | 10,112 | 7.23 ms |
| character | 28,084 | 10.88 ms |

Each sample set rotates the loaded model through twelve angles at 800 × 600. The timer covers CPU projection, rasterization, picking-buffer updates and texture staging. It excludes GPU presentation, so these are not frame rates. A stress run near the 300k triangle limit and process-specific GPU attribution remain outstanding.

[Raw timings](measurements.json) · [Idle samples](idle.json) · [Launch harness](windows_qa.py) · [Worker harness](profile.py)
