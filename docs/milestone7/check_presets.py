"""Compare the native CPU worker with MCP and retain the scenes for visual review."""

import argparse
import json
import struct
import subprocess
import tempfile
from pathlib import Path


def run(exe, args, messages):
    return subprocess.run(
        [exe, *args],
        input="".join(json.dumps(m) + "\n" for m in messages).encode(),
        stdout=subprocess.PIPE,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        timeout=60,
        check=True,
    ).stdout


def mcp(exe, command):
    # Start with an empty scene for each comparison.
    request = {
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "bleshy_exec", "arguments": {"command": command}},
    }
    response = json.loads(run(exe, ["--mcp"], [request]))
    result = json.loads(response["result"]["content"][0]["text"])
    if not result["ok"]:
        raise ValueError(result["summary"])
    return result["data"]


def glb_triangles(path):
    payload = path.read_bytes()
    if payload[:12] != struct.pack("<4sII", b"glTF", 2, len(payload)):
        raise ValueError("Check the GLB header and payload size")
    size, kind = struct.unpack_from("<I4s", payload, 12)
    if kind != b"JSON":
        raise ValueError("Missing GLB JSON chunk")
    doc = json.loads(payload[20:20 + size])
    return sum(
        doc["accessors"][p["indices"]]["count"] // 3
        for node in doc["nodes"] if "mesh" in node
        for p in doc["meshes"][node["mesh"]]["primitives"]
    )


def check(exe, folder, preset):
    intent = ("Forest campsite beside a river" if preset["purpose"] == "world"
              else "Teal tabletop radio with brass trim")
    command = dict(op="generate", intent=intent, preset=preset["preset"], seed=42)
    data = mcp(exe, command)
    for key in ("style", "purpose", "optimization"):
        if data[key] != preset[key]:
            raise ValueError(f"Check {key} resolution against generation_profiles")

    wide = preset["purpose"] == "cinema"
    job = {
        "action": {"Workflow": json.dumps([command])},
        "source": None, "cpu": True, "view": "three_quarter",
        "size": 512, "widescreen": wide, "pass": "final_color",
    }
    folder.mkdir()
    run(exe, ["--worker", folder], [job])
    reply = json.loads((folder / "reply.json").read_bytes())
    if "Scene" not in reply:
        raise ValueError(reply.get("Failed", "Worker returned no scene"))
    scene = json.loads((folder / "scene.bscene.json").read_bytes())
    parts = {k for k, obj in scene["objects"].items() if obj.get("mesh")}
    if (not parts or len(parts) != data["part_count"]
            or parts != {p["id"] for p in reply["Scene"]["parts"]}):
        raise ValueError("Compare editable mesh IDs with the saved scene and MCP count")
    triangles = reply["Scene"]["triangles"]
    if (triangles <= 0 or triangles != data["total_triangles"]
            or triangles != glb_triangles(folder / "model.glb")):
        raise ValueError("Compare MCP, worker and exported triangle counts")
    png = (folder / "render.png").read_bytes()
    if (png[:8] != b"\x89PNG\r\n\x1a\n"
            or struct.unpack_from(">II", png, 16) != (512, 288 if wide else 512)):
        raise ValueError("Check PNG framing and aspect ratio")
    return {"triangles": triangles, "parts": len(parts)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    exe = parser.parse_args().studio.resolve(strict=True)
    presets = mcp(exe, dict(op="generation_profiles", detailed=True))["presets"]
    names = [p["preset"] for p in presets]
    if set(names) != {"indie_game", "retro_game", "low_poly_game", "product",
                      "cinematic", "world_kit"} or len(names) != len(set(names)):
        raise ValueError("Review the creative preset catalogue")
    Path("out").mkdir(exist_ok=True)
    root = Path(tempfile.mkdtemp(dir="out", prefix="preset-check-")).resolve()
    print(f"Review outputs in {root}", flush=True)
    results = {}
    for preset in presets:
        name = preset["preset"]
        try:
            results[name] = check(exe, root / name, preset)
        except (LookupError, OSError, ValueError, struct.error, subprocess.SubprocessError) as exc:
            results[name] = {"error": str(exc)}
        print(name, results[name], flush=True)
    (root / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    if any("error" in row for row in results.values()):
        raise SystemExit("Reproduce failed presets with seed 42, fix the discrepancy and rerun.")


if __name__ == "__main__":
    main()
