"""Windows paired pilot. Run from the repository root with two frozen CLI builds."""

import ctypes as C
import hashlib
import json
import random
import subprocess
import sys
import threading
import time
from pathlib import Path

import psutil
from PIL import Image, ImageDraw

sys.path.insert(0, "docs/milestone5")
from check_glb import check

out = Path("out/public")


class Counter(C.Structure):
    _fields_ = [("status", C.c_uint32), ("value", C.c_int64)]


class Item(C.Structure):
    _fields_ = [("name", C.c_wchar_p), ("counter", Counter)]


def gpu_sample(pid, stop, row):
    pdh = C.windll.pdh
    q = C.c_void_p()
    c = C.c_void_p()
    if pdh.PdhOpenQueryW(None, 0, C.byref(q)):
        return
    try:
        if pdh.PdhAddEnglishCounterW(
            q, r"\GPU Process Memory(*)\Dedicated Usage", 0, C.byref(c)
        ):
            return
        while not stop.wait(0.065):
            if pdh.PdhCollectQueryData(q):
                continue
            size = C.c_uint32()
            count = C.c_uint32()
            pdh.PdhGetFormattedCounterArrayW(
                c, 0x400, C.byref(size), C.byref(count), None
            )
            if not size.value:
                continue
            buf = C.create_string_buffer(size.value)
            if pdh.PdhGetFormattedCounterArrayW(
                c, 0x400, C.byref(size), C.byref(count), buf
            ):
                continue
            items = C.cast(buf, C.POINTER(Item))
            readings = [
                x.counter.value
                for x in items[: count.value]
                if x.name.startswith(f"pid_{pid}_") and x.counter.status <= 1
            ]
            if readings:
                row["gpu_sample_peak_bytes"] = max(
                    row["gpu_sample_peak_bytes"] or 0, sum(readings)
                )
    finally:
        pdh.PdhCloseQuery(q)


def trial(exe, folder, prompt, gpu, *, extended=False):
    folder.mkdir(parents=True, exist_ok=False)
    row = {
        "intent": prompt,
        "agent_tokens": 0,
        "gpu_sample_peak_bytes": None,
        "valid": False,
        "export": False,
    }
    with subprocess.Popen(
        [exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as p:
        proc = psutil.Process(p.pid)

        def call(op, **kwargs):
            msg = {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "bleshy_exec",
                    "arguments": {"command": dict(op=op, **kwargs)},
                },
            }
            p.stdin.write(json.dumps(msg) + "\n")
            p.stdin.flush()
            reply = json.loads(p.stdout.readline())
            data = json.loads(reply["result"]["content"][0]["text"])
            if not data["ok"]:
                raise ValueError(data.get("error"))
            return data.get("data")

        def render(name, backend="cpu_only"):
            call(
                "render_view",
                backend=backend,
                width=448,
                height=448,
                output_path=str(folder / (name + ".png")),
            )

        try:
            start = time.perf_counter()
            data = call("generate_asset", intent=prompt, max_triangles=100000)
            row.update(
                ms=round(1000 * (time.perf_counter() - start), 2),
                valid=True,
                family=data["family"],
                parts=data["part_count"],
                triangles=data["total_triangles"],
            )
            call("frame_camera", view="three_quarter", margin=1.08)
            scene = folder / "source.bscene.json"
            call("save_scene", path=str(scene))
            d = json.loads(scene.read_bytes())
            row.update(
                unique_meshes=len(d["meshes"]),
                instance_transforms=sum(
                    len(o.get("instances", [])) for o in d["objects"].values()
                ),
                texture_bytes=sum(
                    t["width"] * t["height"] * 4 for t in d["textures"].values()
                ),
            )
            t = time.perf_counter()
            render("beauty")
            if extended:
                row["cpu_render_ms"] = round(1000 * (time.perf_counter() - t), 2)
                row["editable"] = sum(m.get("editable") is not None for m in d["meshes"].values())
                row["mesh_nodes"] = sum(bool(v.get("mesh")) for v in d["objects"].values())
                for view in ("right", "back"):
                    call("frame_camera", view=view, margin=1.08)
                    render(view)
                call("frame_camera", view="three_quarter", margin=1.08)
            try:
                glb = folder / "model.glb"
                call("export_asset", path=str(glb))
                tris = check(glb)
                buf = glb.read_bytes()
                doc = json.loads(buf[20 : 20 + int.from_bytes(buf[12:16], "little")])
                row.update(
                    export=True,
                    glb_mesh_triangles=tris,
                    embedded_images=len(doc.get("images", [])),
                )
            except (
                ValueError,
                OSError,
                KeyError,
                AssertionError,
                IndexError,
                TypeError,
            ) as e:
                row["export_error"] = str(e)[:180]
            call("frame_camera", view="front", margin=1.08)
            render("front")
            row["cpu_peak_bytes"] = proc.memory_info().peak_wset
            if gpu:
                stop = threading.Event()
                thread = threading.Thread(target=gpu_sample, args=(p.pid, stop, row))
                thread.start()
                try:
                    t = time.perf_counter()
                    render("gpu", "gpu")
                    row["gpu_ms"] = round(1000 * (time.perf_counter() - t), 2)
                except (
                    ValueError,
                    OSError,
                    KeyError,
                    AssertionError,
                    IndexError,
                    TypeError,
                ) as e:
                    row["gpu_failure"] = str(e)[:180]
                finally:
                    stop.set()
                    thread.join()
            for m in d["materials"]["definitions"].values():
                m.update(
                    base_color={"r": 0.54, "g": 0.54, "b": 0.54, "a": 1.0},
                    metallic=0.0,
                    roughness=0.78,
                    emissive_strength=0.0,
                    opacity=1.0,
                    alpha_mode="opaque",
                )
                m["textures"] = {k: None for k in m["textures"]}
            clay = folder / "clay.bscene.json"
            clay.write_text(json.dumps(d))
            call("load_scene", path=str(clay))
            call("set_lighting_preset", preset="neutral_inspection")
            render("clay")
            clay.unlink()
        except (
            ValueError,
            OSError,
            KeyError,
            AssertionError,
            IndexError,
            TypeError,
        ) as e:
            row["failure"] = str(e)[:190]
            row.setdefault("ms", round(1000 * (time.perf_counter() - start), 2))
        finally:
            row["peak_bytes"] = proc.memory_info().peak_wset
            p.stdin.close()
            try:
                p.wait(timeout=5)
            except subprocess.TimeoutExpired:
                p.kill()
    return row


def sheet(rows, name):
    for a, b in [(0, 15), (15, 30), (30, 38)]:
        width = 220 if a == 30 else 160
        cols = 2 if a == 30 else 3
        image = Image.new(
            "RGB",
            (cols * 3 * width, ((b - a + cols - 1) // cols) * (width + 26)),
            "#171c23",
        )
        draw = ImageDraw.Draw(image)
        for i in range(a, b):
            x = (i - a) % cols * 3 * width
            y = (i - a) // cols * (width + 26)
            draw.text((x + 6, y + 5), f"{i + 1}   {rows[i]['intent']}", fill="white")
            for k, file in enumerate(["beauty", "front", "clay"]):
                path = out / name / str(i) / (file + ".png")
                if path.exists():
                    image.paste(
                        Image.open(path)
                        .convert("RGB")
                        .resize((width, width), Image.Resampling.LANCZOS),
                        (x + k * width, y + 26),
                    )
                else:
                    draw.text(
                        (x + k * width + 6, y + 55), "Unavailable", fill="#efb481"
                    )
        image.save(out / f"{name}-{a}.jpg", quality=91)


if __name__ == "__main__":
    hashes = {
        n: hashlib.sha256((out / (n + ".exe")).read_bytes()).hexdigest()
        for n in ["baseline", "candidate"]
    }
    rng = random.Random(hashes["candidate"])
    briefs = json.loads(
        Path("docs/release/briefs.json").read_text(encoding="utf-8-sig")
    )
    rooms = briefs.pop("environment")
    briefs["holdout"] = [
        rng.choice(["copper", "sage", "midnight blue", "ivory", "red"]) + " " + noun
        for noun in rng.sample(
            [
                "desk fan",
                "milling machine",
                "suitcase",
                "medical monitor",
                "survey tripod",
                "bedside cabinet",
                "field amplifier",
                "battery charger",
                "floor lamp",
                "typewriter",
                "hiking backpack",
                "bookshelf speaker",
            ],
            5,
        )
    ]
    briefs["environment"] = rooms + [
        rng.choice(
            [
                "arctic field laboratory",
                "garden tea room",
                "mountain lodge",
                "railway waiting room",
                "harbor fish market",
                "bakery interior",
            ]
        )
    ]
    report = {"sha256": hashes, "briefs": briefs}
    for name in hashes:
        rows = report[name] = []
        for items in briefs.values():
            for prompt in items:
                print(name, len(rows), prompt, flush=True)
                row = trial(
                    out / (name + ".exe"),
                    out / name / str(len(rows)),
                    prompt,
                    name == "candidate",
                )
                rows.append(row)
                (out / "results.json").write_text(json.dumps(report, indent=2))
        sheet(rows, name)
