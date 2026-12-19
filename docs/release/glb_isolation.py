"""Windows working-set comparison and queued MCP restore test. Requires psutil.

Run with two distinct CLI binaries built using the same Cargo profile:
python docs/release/glb_isolation.py path/to/baseline.exe path/to/candidate.exe
"""

import hashlib
import json
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import psutil


def trial(exe, folder, fixture):
    output = folder / "output.glb"
    with subprocess.Popen(
        [exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as child:
        process = psutil.Process(child.pid)

        def send(i, op, **args):
            params = {
                "name": "bleshy_exec",
                "arguments": {"command": dict(op=op, **args)},
            }
            request = {
                "jsonrpc": "2.0",
                "id": i,
                "method": "tools/call",
                "params": params,
            }
            child.stdin.write(json.dumps(request) + "\n")
            child.stdin.flush()

        def receive(i):
            response = json.loads(child.stdout.readline())
            assert response["id"] == i
            result = json.loads(response["result"]["content"][0]["text"])
            assert result["ok"], result
            return result["data"]

        try:
            if not fixture.exists():
                send(
                    1,
                    "create_primitive",
                    name="sphere",
                    spec={"kind": "sphere", "radius": 1, "segments": 96, "rings": 48},
                )
                receive(1)
                send(2, "inspect_regions")
                obj = receive(2)["items"][0]["id"]
                for i in range(1, 96):
                    send(
                        i,
                        "edit_region",
                        object_id=obj,
                        action="duplicate",
                        amount=i * 3,
                    )
                    receive(i)
                send(3, "save_scene", path=str(fixture))
                receive(3)
                return

            send(1, "load_scene", path=str(fixture))
            receive(1)
            send(2, "create_checkpoint", label="before")
            checkpoint = receive(2)["checkpoint_id"]
            send(3, "inspect_regions", query="sphere")
            obj = next(o["id"] for o in receive(3)["items"] if o["name"] == "sphere")
            send(
                7,
                "transform_object",
                object_id=obj,
                transform={
                    "translation": [0, 123, 0],
                    "rotation": [0, 0, 0, 1],
                    "scale": [1] * 3,
                },
            )
            receive(7)
            before = process.memory_info()
            # Queue both before consuming either reply. Each trial uses a fresh process.
            start = time.perf_counter()
            send(4, "export_asset", path=str(output))
            send(5, "restore_checkpoint", checkpoint_id=checkpoint)
            receive(4)
            receive(5)
            elapsed = time.perf_counter() - start
            peak = process.memory_info().peak_wset
            assert peak > before.peak_wset, "startup peak masks export peak"
            data = output.read_bytes()

            def sphere_y(glb):
                assert glb[:4] == b"glTF" and int.from_bytes(
                    glb[8:12], "little"
                ) == len(glb)
                header = json.loads(glb[20 : 20 + int.from_bytes(glb[12:16], "little")])
                return next(
                    n["matrix"][13] for n in header["nodes"] if n["name"] == "sphere"
                )

            assert sphere_y(data) == 123
            send(6, "export_asset", path=str(output))
            receive(6)
            assert sphere_y(output.read_bytes()) == 0
            return (
                hashlib.sha256(data).hexdigest(),
                len(data),
                before.rss / 2**20,
                peak / 2**20,
                (peak - before.rss) / 2**20,
                elapsed * 1000,
            )
        finally:
            child.stdin.close()
            child.wait(timeout=30)


if __name__ == "__main__":
    baseline, candidate = sys.argv[1:]
    if Path(baseline).samefile(candidate):
        raise SystemExit("Choose distinct baseline and candidate binaries")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        fixture = folder / "shared.bscene.json"
        trial(baseline, folder, fixture)
        runs = {baseline: [], candidate: []}
        for _ in range(5):
            for binary, rows in runs.items():
                rows.append(trial(binary, folder, fixture))
        assert len({r[0] for rows in runs.values() for r in rows}) == 1
        print("bytes, pre-export MiB, peak MiB, extra MiB, export+restore ms")
        for binary, rows in runs.items():
            print(
                binary, [round(statistics.median(c), 2) for c in list(zip(*rows))[1:]]
            )
