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

## GPU shadow reuse

Studio's `BLESHY_PROFILE` harness rotates the camera through twelve angles after one settled warm-up. Each angle produces a drag frame and a settled frame. With the Balanced preset on a GPU, the first drag builds a 1024² depth map. Subsequent drag frames reuse that map, and settled frames reuse the 2048² map built during warm-up. The expected `viewport.shadow_cache_hits` count is 23 out of 24 with unchanged casters and a shadow-casting directional light. CPU and diagnostic passes report zero hits.

Run from the repository root on Windows. The script uses a temporary Studio profile.

```powershell
cargo build --release --locked -p bleshy-desktop
@'
import os, subprocess, tempfile
from pathlib import Path

with tempfile.TemporaryDirectory() as profile:
    root = Path(profile)
    env = dict(os.environ, LOCALAPPDATA=profile, BLESHY_BRIEF="Mint camera",
               BLESHY_PAGE="0", BLESHY_STUDIO_SCREENSHOT=str(root / "preview.png"),
               BLESHY_PROFILE=str(root / "profile.json"))
    subprocess.run(["target/release/bleshy-desktop.exe"], check=True, env=env)
    print((root / "profile.json").read_text())
'@ | python -
```

The renderer keeps one depth texture up to 1024² and one up to 4096². At four bytes per texel the Balanced pair occupies 20 MiB before driver overhead. Each cached map also retains the input matrices and draw ranges on the CPU. Matrix storage costs 64 bytes per opaque instance per map, excluding allocation slack. A changed light projection, mesh upload, caster transform or set of opaque draws requires a rebuild. `RenderMetadata.shadow_map_cached` reports reuse for an individual render. `draw_calls` counts only submitted draws.

### Windows comparison

On one RTX 4060 Laptop GPU using Vulkan, the installed `63d0821` release build and the cache build ran each brief four times in fresh profiles, alternating which build ran first. Each column shows the median across 48 samples per brief and mode. Drag frames used 896 × 672 and settled frames used 1280 × 960 with 4× MSAA. Timings include readback and texture staging and exclude presentation.

| Brief | Drag before (ms) | Drag cached (ms) | Settled before (ms) | Settled cached (ms) |
|---|---:|---:|---:|---:|
| Mint camera | 3.78 | 3.34 | 5.19 | 4.70 |
| Teal tabletop radio with brass trim | 3.88 | 3.50 | 5.32 | 4.99 |
| Modern bedroom | 5.75 | 5.07 | 7.38 | 6.51 |

Each cache run reported 23 hits. Some individual runs were slower, particularly on the radio. Scenes with many offscreen casters may take longer to build the initial map. These measurements cover camera movement on one machine.

## Legacy CPU viewport

| Scene | Triangles | Median CPU redraw |
|---|---:|---:|
| create | 7,640 | 9.55 ms |
| model | 10,112 | 7.23 ms |
| character | 28,084 | 10.88 ms |

Each sample set rotates the loaded model through twelve angles at 800 × 600. The timer covers CPU projection, rasterization, picking-buffer updates and texture staging. It excludes GPU presentation, so these are not frame rates. A stress run near the 300k triangle limit and process-specific GPU attribution remain outstanding.

[Raw timings](measurements.json) · [Idle samples](idle.json) · [Launch harness](windows_qa.py) · [Worker harness](profile.py)
