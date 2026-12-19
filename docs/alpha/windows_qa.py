import json
import os
import pathlib
import subprocess
import sys
import time

import psutil

root = pathlib.Path(sys.argv[2]).resolve() / "ui"
root.mkdir(exist_ok=True)
run = root / str(time.time_ns())
run.mkdir(exist_ok=True)
rows = []
for case, page, prompt in [
    ("create", 0, "Mint camera"),
    ("model", 1, "Medical monitor"),
    ("bedroom", 0, "Connected multi-room apartment"),
    ("library", 9, "Desk lamp"),
    ("mcp", 6, "Industrial warehouse"),
    ("recovery", 1, "should never generate"),
    ("compact", 0, "Oscilloscope"),
    ("chat", 4, "Chair"),
    ("material", 8, "Teal tabletop radio"),
    ("empty", 0, ""),
    ("failure", 0, "flibbertigibbet"),
    ("settings", 10, "Blue lamp"),
    ("render", 2, "Oak bookshelf"),
    ("reference", 0, "Desk lamp"),
    ("import", 1, ""),
    ("active", 0, "Pine grove"),
    ("preview", 0, "Mint camera"),
    ("packs", 5, "Radio"),
]:
    env = dict(
        os.environ,
        LOCALAPPDATA=str(run / case),
        BLESHY_BRIEF=prompt,
        BLESHY_PAGE=str(page),
        BLESHY_STUDIO_SCREENSHOT=str(root / (case + ".png")),
    )
    if case == "recovery":
        env["LOCALAPPDATA"] = str(run / "create")
        ready = next((run / "create").rglob("ready"))
        src = ready.parent
        edited = src.parent / "zy-edited"
        edited.mkdir()
        part = json.loads((src / "info.json").read_bytes())["parts"][0]
        part["transform"]["translation"][0] = 0.25
        job = dict(
            action={"Edit": {"part": part, "hex": "#EEAA99"}},
            source=str(src),
            cpu=True,
            view="front",
            size=384,
            **{"pass": "final_color"},
        )
        subprocess.run(
            [sys.argv[1], "--worker", str(edited)],
            input=json.dumps(job).encode(),
            env=env,
            check=True,
            timeout=35,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        saved = json.loads((edited / "scene.bscene.json").read_bytes())
        assert saved["objects"][part["id"]]["local_transform"]["translation"][0] == 0.25
        (edited / "ready").touch()
        broken = ready.parent.parent / "zz-interrupted"
        broken.mkdir()
        (broken / "ready").touch()
        (broken / "scene.bscene.json").write_text("{")
    if case == "reference":
        env["BLESHY_REFERENCE"] = str(root.parent / "0/front.png")
    if case == "import":
        env["BLESHY_IMPORT"] = str(root.parent / "0/model.glb")
    if case == "active":
        env["BLESHY_CAPTURE_BUSY"] = "1"
    if case == "preview":
        env["BLESHY_EDIT_PREVIEW"] = "1"
    if case in ["create", "character", "model"]:
        env["BLESHY_PROFILE"] = str(root / (case + "-times.json"))
    if case == "active":
        env["BLESHY_BRIEF"] = "connected interior apartment"
    if case == "empty":
        env["BLESHY_EMPTY"] = "1"
    if case in ["material", "model"]:
        env["BLESHY_SELECT"] = "1"
    if case in ["material", "settings"]:
        env["BLESHY_LIGHT"] = "1"
    if case in ["failure", "settings", "compact"]:
        env["BLESHY_COMPACT"] = "1"
    start = time.perf_counter()
    with subprocess.Popen(
        [sys.argv[1]],
        env=env,
        creationflags=subprocess.CREATE_NO_WINDOW,
        stderr=subprocess.PIPE,
    ) as p:
        proc = psutil.Process(p.pid)
        peak = 0
        cpu = 0
        while p.poll() is None:
            try:
                peak = max(peak, proc.memory_info().peak_wset)
                cpu = sum(proc.cpu_times()[:2])
            except psutil.Error:
                pass
            if time.perf_counter() - start > 35:
                p.kill()
                break
            time.sleep(0.04)
        print(case, p.wait(), p.stderr.read()[:400], flush=True)
        rows.append(
            [
                case,
                round(time.perf_counter() - start, 2),
                round(peak / 2**20, 2),
                round(cpu, 3),
                p.returncode,
            ]
        )
assert all(row[-1] == 0 and (root / (row[0] + ".png")).exists() for row in rows)
print(rows)
(root / "latest.txt").write_text(str(run))
(root / "qa.json").write_text(json.dumps(rows, indent=2))
