"""Exercise the release worker and profile the parent without attaching a console."""

import json
import os
import subprocess
import sys
import time
from pathlib import Path
from statistics import median

import psutil

exe = Path(sys.argv[1]).resolve()
root = Path("out/m7").resolve()
case = root / ("profile-" + str(time.time_ns()))
case.mkdir()
env = dict(os.environ, LOCALAPPDATA=str(case), BLESHY_BRIEF="Mint camera")
out = {}


def run(folder, action, source=None):
    work = case / folder
    work.mkdir()
    req = dict(
        action=action,
        source=source,
        cpu=True,
        view="three_quarter",
        size=384,
        **{"pass": "final_color"},
    )
    start = time.perf_counter()
    subprocess.run(
        [exe, "--worker", work],
        input=json.dumps(req).encode(),
        env=env,
        creationflags=subprocess.CREATE_NO_WINDOW,
        check=True,
        timeout=120,
    )
    out[folder + "_ms"] = round(1000 * (time.perf_counter() - start), 2)
    reply = json.loads((work / "reply.json").read_text())
    if "Scene" not in reply:
        raise RuntimeError(reply)
    return reply["Scene"]


src = run("generate", {"Generate": "Silver anime explorer with twin buns and glasses"})
assert any("eyewire" in p["name"] for p in src["parts"])
run("import", {"Import": str(case / "generate/model.glb")})
part = next(p for p in src["parts"] if "coiled_bun" in p["name"])
cmd = {
    "op": "finish_part",
    "object_id": part["id"],
    "color": "#613646",
    "metallic": 0.25,
    "roughness": 0.42,
    "opacity": 1.0,
    "emission": 0.2,
    "albedo": str(root / "2-1/front.png"),
}
run("finish", {"Command": cmd}, str(case / "generate"))
assert (case / "finish/model.glb").is_file()
start = time.perf_counter()
with subprocess.Popen(
    [exe],
    env=dict(env, BLESHY_STUDIO_SCREENSHOT=str(case / "capture.png")),
    creationflags=subprocess.CREATE_NO_WINDOW,
) as p:
    process = psutil.Process(p.pid)
    while p.poll() is None and time.perf_counter() - start < 45:
        if (case / "capture.png").exists():
            break
        time.sleep(0.01)
    first = time.perf_counter()
    p.wait(timeout=15)
    assert p.returncode == 0 and (case / "capture.png").is_file()
    out["launch_through_first_capture_ms"] = round((first - start) * 1000, 2)
    out["capture_write_and_exit_ms"] = round((time.perf_counter() - first) * 1000, 2)
for name in ["create", "model", "character"]:
    data = json.loads((root / (name + "-times.json")).read_text())
    out[name] = {
        "triangles": data["triangles"],
        "median_redraw_ms": round(median(data["cpu_redraw_ms"]), 2),
        "samples": data["cpu_redraw_ms"],
    }
out["qa_parent_process"] = json.loads((root / "qa.json").read_text())
out["qa_columns"] = [
    "case",
    "elapsed_s",
    "sampled_peak_working_set_mib",
    "sampled_cpu_s",
    "exit_code",
]
Path(__file__).with_name("measurements.json").write_text(
    json.dumps(out, indent=2) + "\n"
)
print(out)
