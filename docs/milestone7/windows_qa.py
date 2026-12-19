import json
import os
import pathlib
import subprocess
import sys
import time

import psutil

root = pathlib.Path("out/m7").resolve()
run = root / str(time.time_ns())
run.mkdir(exist_ok=True)
rows = []
for case, page, prompt in [
    ("create", 0, "Mint camera"),
    ("model", 1, "Fox"),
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
    ("character", 0, "Silver anime explorer with twin buns and glasses"),
]:
    env = dict(
        os.environ,
        LOCALAPPDATA=str(run / case),
        BLESHY_BRIEF=prompt,
        BLESHY_PAGE=str(page),
        BLESHY_STUDIO_SCREENSHOT=str(root / (case + ".png")),
    )
    if case == "reference":
        env["BLESHY_REFERENCE"] = str(root / "2-1/front.png")
    if case == "import":
        env["BLESHY_IMPORT"] = str(root / "6-1/model.glb")
    if case == "active":
        env["BLESHY_CAPTURE_BUSY"] = "1"
    if case == "preview":
        env["BLESHY_EDIT_PREVIEW"] = "1"
    if case in ["create", "character", "model"]:
        env["BLESHY_PROFILE"] = str(root / (case + "-times.json"))
    if case == "empty":
        env["BLESHY_EMPTY"] = "1"
    if case in ["material", "model"]:
        env["BLESHY_SELECT"] = "1"
    if case in ["material", "settings"]:
        env["BLESHY_LIGHT"] = "1"
    if case in ["failure", "settings"]:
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
print(rows)
(root / "latest.txt").write_text(str(run))
(root / "qa.json").write_text(json.dumps(rows, indent=2))
