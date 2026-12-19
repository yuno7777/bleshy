"""Smoke-test a trusted extracted Windows package outside its install directory."""

import argparse
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "milestone6"))
from reference_trial import session


def clean_env(home):
    windows = Path(os.environ["SystemRoot"])
    env = {
        "SystemRoot": str(windows),
        "WINDIR": str(windows),
        "PATH": os.pathsep.join(map(str, [windows / "System32", windows])),
        "USERPROFILE": str(home),
        "APPDATA": str(home / "AppData/Roaming"),
        "LOCALAPPDATA": str(home / "AppData/Local"),
        "TEMP": str(home / "Temp"),
        "TMP": str(home / "Temp"),
    }
    for key in ("APPDATA", "LOCALAPPDATA", "TEMP"):
        Path(env[key]).mkdir(parents=True)
    return env


def check_glb(path):
    with path.open("rb") as f:
        if (
            f.read(12) != struct.pack("<4sII", b"glTF", 2, path.stat().st_size)
            or path.stat().st_size <= 12
        ):
            raise ValueError(f"Missing or invalid GLB payload in {path.name}")


def verify(folder, screenshot=None):
    folder = folder.resolve(strict=True)
    studio = folder / "Bleshy.exe"
    cli = folder / "bleshy-cli.exe"
    with tempfile.TemporaryDirectory(prefix="Bleshy first run ") as tmp:
        work = Path(tmp)
        opts = {
            "cwd": work,
            "env": clean_env(work / "CLI profile"),
            "creationflags": subprocess.CREATE_NO_WINDOW,
        }
        shutil.copyfile(folder / "example.json", work / "example.json")
        subprocess.run(
            [cli, "batch", "example.json"],
            **opts,
            check=True,
            stdout=subprocess.DEVNULL,
            timeout=30,
        )
        check_glb(work / "radio.glb")
        if not json.loads((work / "radio.bscene.json").read_bytes()):
            raise ValueError("Empty example scene")
        with session(str(cli), **opts) as call:
            obj = call("generate", intent="radio", quality="draft")
            call("set_generation_profile", object_id=obj["root_id"], quality="high")
            call("export_asset", path="smoke.glb")
        check_glb(work / "smoke.glb")
        req = {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}
        reply = subprocess.check_output(
            [studio, "--mcp"],
            **opts,
            input=json.dumps(req) + "\n",
            text=True,
            timeout=30,
        )
        if not any(
            t["name"] == "bleshy_exec" for t in json.loads(reply)["result"]["tools"]
        ):
            raise ValueError("Studio MCP missing bleshy_exec")
        if screenshot:
            home = work / "Studio profile"
            capture = work / "launch.png"
            env = clean_env(home)
            env["BLESHY_STUDIO_SCREENSHOT"] = str(capture)
            subprocess.run(
                [studio],
                env=env,
                cwd=home,
                timeout=90,
                check=True,
                creationflags=subprocess.CREATE_NO_WINDOW,
            )
            ready = list(home.rglob("ready"))
            if not ready or not capture.is_file():
                raise ValueError("Studio did not finish default generation and capture")
            check_glb(ready[0].parent / "model.glb")
            shutil.copyfile(capture, screenshot)
    print(
        "Passed isolated Windows package checks",
        "including Studio startup" if screenshot else "(headless)",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument(
        "--screenshot", type=Path, help="Also launch Studio and save a PNG"
    )
    args = parser.parse_args()
    verify(args.folder, args.screenshot)
