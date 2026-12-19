"""Fixed prompts across five profiles. Sample peak process memory before rendering."""

import hashlib
import json
import subprocess
import time
from pathlib import Path
from statistics import median

import psutil
from PIL import Image, ImageDraw

exe = Path("out/distribution/release/bleshy.exe")
digest = hashlib.sha256(exe.read_bytes()).hexdigest()
out = Path("out/public/profiles") / digest[:12]
out.mkdir(parents=True, exist_ok=True)
levels = ["draft", "lightweight", "standard", "high", "studio"]
subjects = [
    "Walnut tabletop radio",
    "Research console",
    "Industrial workshop",
    "Modern bedroom",
]
sheet = Image.new("RGB", (1500, 4 * 332), "#181d23")
draw = ImageDraw.Draw(sheet)
rows = []


def run(folder, intent, quality):
    with subprocess.Popen(
        [exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as p:

        def call(op, **kw):
            msg = {
                "jsonrpc": "2.0",
                "method": "tools/call",
                "id": 1,
                "params": {
                    "name": "bleshy_exec",
                    "arguments": {"command": {"op": op, **kw}},
                },
            }
            p.stdin.write(json.dumps(msg) + "\n")
            p.stdin.flush()
            result = json.loads(
                json.loads(p.stdout.readline())["result"]["content"][0]["text"]
            )
            if not result["ok"]:
                raise ValueError(result["error"])
            return result["data"]

        try:
            t = time.perf_counter()
            info = call(
                "generate",
                intent=intent,
                quality=quality,
                seed=81,
                detail_allocation="auto",
            )
            ms = (time.perf_counter() - t) * 1000
            peak = psutil.Process(p.pid).memory_info().peak_wset
            if folder is None:
                return ms, peak
            assert info["quality"] == quality
            call("frame_camera", view="three_quarter", margin=1.06)
            path = folder / "scene.bscene.json"
            call("save_scene", path=str(path))
            d = json.loads(path.read_bytes())
            call(
                "render_view",
                backend="cpu_only",
                width=512,
                height=512,
                output_path=str(folder / "preview.png"),
            )
            call("load_scene", path=str(path))
            assert (
                call("generation_profiles", object_id=info["root_id"])["quality"]
                == quality
            )
            return {
                "intent": intent,
                "quality": quality,
                "parts": info["part_count"],
                "triangles": info["total_triangles"],
                "unique_meshes": len(d["meshes"]),
                "texture_bytes": sum(
                    t["width"] * t["height"] * 4 for t in d["textures"].values()
                ),
                "agent_tokens": 0,
                "reopened": True,
                "profiles": sorted(
                    {
                        o["metadata"]["quality"]
                        for o in d["objects"].values()
                        if "quality" in o.get("metadata", {})
                    }
                ),
            }
        finally:
            p.stdin.close()
            p.wait(timeout=10)


for i, intent in enumerate(subjects):
    for j, quality in enumerate(levels):
        folder = out / f"{i}-{quality}"
        folder.mkdir(exist_ok=True)
        pos = (300 * j, 332 * i)
        draw.text(
            (pos[0] + 6, pos[1] + 8), f"{intent}   /   {quality.title()}", fill="white"
        )
        try:
            timings = [run(None, intent, quality) for _ in range(3)]
            row = run(folder, intent, quality)
            row.update(
                median_ms=round(median(m[0] for m in timings), 2),
                peak_bytes=max(m[1] for m in timings),
            )
            sheet.paste(
                Image.open(folder / "preview.png")
                .convert("RGB")
                .resize((300, 300), Image.Resampling.LANCZOS),
                (pos[0], pos[1] + 32),
            )
        except (ValueError, KeyError, AssertionError) as e:
            row = {"intent": intent, "quality": quality, "failure": str(e)}
        print(row, flush=True)
        rows.append(row)
assert digest == hashlib.sha256(exe.read_bytes()).hexdigest()
(out / "profiles.json").write_text(
    json.dumps({"sha256": digest, "rows": rows}, indent=2)
)
sheet.save(out / "profiles.jpg", quality=94)
print(out)
