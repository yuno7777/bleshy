"""Build the Alpha ZIP from the remapped Windows binaries, then test extraction."""

import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from portable import check_paths, portable_copy

sys.path.insert(0, "docs/milestone6")
from reference_trial import session

out = Path("out/release")
out.mkdir(parents=True, exist_ok=True)
dist = Path("out/distribution/release")
zip_path = out / "Bleshy-v0.1.0-alpha-windows-x64.zip"
with tempfile.TemporaryDirectory(prefix="Bleshy Alpha ") as tmp:
    root = Path(tmp)
    desktop = portable_copy(dist / "bleshy-desktop.exe", root)
    cli = dist / "bleshy.exe"
    notices = root / "THIRD-PARTY.txt"
    subprocess.run([sys.executable, "docs/release/notices.py", notices], check=True)
    files = {
        "Bleshy.exe": desktop,
        "bleshy-cli.exe": cli,
        "THIRD-PARTY.txt": notices,
        "LICENSE": Path("LICENSE"),
        "NOTICE": Path("NOTICE"),
        "THIRD_PARTY_NOTICES.md": Path("THIRD_PARTY_NOTICES.md"),
        "START_HERE.md": Path("docs/START_HERE.md"),
        "example.json": Path("examples/alpha.json"),
    }
    with ZipFile(zip_path, "w", ZIP_DEFLATED, compresslevel=9) as archive:
        for name, path in files.items():
            raw = path.read_bytes()
            check_paths(raw)
            if name == "Bleshy.exe":
                pe = struct.unpack_from("<I", raw, 60)[0]
                assert struct.unpack_from("<H", raw, pe + 4)[0] == 0x8664
                assert struct.unpack_from("<H", raw, pe + 92)[0] == 2
            archive.writestr(name, raw)
    folder = root / "Fresh installation"
    with ZipFile(zip_path) as archive:
        assert set(archive.namelist()) == set(files) and archive.testzip() is None
        archive.extractall(folder)
    subprocess.run(
        [folder / "bleshy-cli.exe", "batch", "example.json"],
        cwd=folder,
        check=True,
        stdout=subprocess.DEVNULL,
        timeout=30,
    )
    assert (folder / "radio.glb").is_file() and (folder / "radio.bscene.json").is_file()
    with session(str(folder / "bleshy-cli.exe")) as call:
        obj = call("generate", intent="radio", quality="draft")
        call("set_generation_profile", object_id=obj["root_id"], quality="high")
        call("export_asset", path=str(out / "smoke.glb"))
    studio = folder / "Bleshy.exe"
    req = {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}
    reply = subprocess.check_output(
        [studio, "--mcp"], input=json.dumps(req) + "\n", text=True, timeout=30
    )
    assert any(t["name"] == "bleshy_exec" for t in json.loads(reply)["result"]["tools"])
    if "--desktop" in sys.argv:
        env = dict(
            os.environ,
            LOCALAPPDATA=str(root / "Profile"),
            BLESHY_BRIEF="electronics workshop",
            BLESHY_STUDIO_SCREENSHOT=str((out / "launch.png").resolve()),
        )
        subprocess.run(
            [studio],
            env=env,
            cwd=folder,
            timeout=60,
            check=True,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        assert (out / "launch.png").is_file() and list(
            (root / "Profile").rglob("ready")
        )
digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
(out / "SHA256SUMS.txt").write_bytes(f"{digest}  {zip_path.name}\n".encode())
print(digest, zip_path.stat().st_size)
