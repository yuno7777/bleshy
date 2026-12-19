"""Assemble the private Windows pilot in out/public after trial.py."""

import hashlib
import json
import subprocess
import sys
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

sys.path.insert(0, "docs/milestone6")
from reference_trial import session
from portable import check_paths, portable_copy

out = Path("out/public")
docs = Path("docs/release")
report = json.loads((out / "results.json").read_bytes())
assert (
    hashlib.sha256((out / "candidate.exe").read_bytes()).hexdigest()
    == report["sha256"]["candidate"]
)
dist = Path("out/distribution/release")
cli = dist / "bleshy.exe"
desktop = dist / "bleshy-desktop.exe"


desktop = portable_copy(desktop, out)
for exe in [cli, desktop]:
    check_paths(exe.read_bytes())
for i, row in enumerate(report["candidate"]):
    if not row["export"]:
        continue
    folder = out / "reexport" / str(i)
    folder.mkdir(exist_ok=True, parents=True)
    with session(cli) as call:
        call("load_scene", path=str(out / "candidate" / str(i) / "source.bscene.json"))
        call("export_asset", path=str(folder / "model.glb"))
subprocess.run(["node", docs / "validate.cjs"], check=True)
subprocess.run(
    [sys.executable, docs / "notices.py", out / "THIRD-PARTY.txt"], check=True
)
dest = out / "preview.zip.tmp"
with ZipFile(dest, "w", ZIP_DEFLATED, compresslevel=7) as z:
    z.write(desktop, "Bleshy.exe")
    z.write(cli, "bleshy-cli.exe")
    z.write(out / "validation.json", "docs/release/validation.json")
    z.write(out / "THIRD-PARTY.txt", "THIRD-PARTY.txt")
    for name in ["LICENSE", "README.md", "CONTRIBUTING.md", "SECURITY.md"]:
        z.write(name)
    for name in [
        "README.md",
        "studio.png",
        "results.json",
        "briefs.json",
        "notices.py",
        "trial.py",
        "package.py",
        "verify.py",
        "windows.ps1",
        "validate.cjs",
        "profiles.py",
        "profiles.json",
        "profiles.jpg",
        "light.png",
    ]:
        z.write(docs / name)
    for version in ["baseline", "candidate"]:
        for start in [0, 15, 30]:
            z.write(docs / f"{version}-{start}.jpg")
    profile_data = json.loads((docs / "profiles.json").read_bytes())
    assert profile_data["sha256"] == hashlib.sha256(cli.read_bytes()).hexdigest()
    for index, row in enumerate(profile_data["rows"]):
        if row.get("reopened") and row["quality"] in ("standard", "studio"):
            folder = (
                out
                / "profiles"
                / profile_data["sha256"][:12]
                / f"{index // 5}-{row['quality']}"
            )
            z.write(
                folder / "scene.bscene.json",
                f"Profile studies/{row['intent']} - {row['quality']}.bscene.json",
            )
    for i in [1, 9, 22, 30, 32, 33, 35]:
        row = report["candidate"][i]
        if not row["export"]:
            raise ValueError(row["intent"])
        for file in ["source.bscene.json", "model.glb", "beauty.png"]:
            z.write(
                out
                / ("reexport" if file == "model.glb" else "candidate")
                / str(i)
                / file,
                "Examples/" + row["intent"] + "/" + file,
            )
with ZipFile(dest) as z:
    assert z.testzip() is None
    for member in z.namelist():
        check_paths(z.read(member))
dest = dest.replace(out / "Bleshy-Windows-x64-preview.zip")
print(dest, dest.stat().st_size, hashlib.sha256(dest.read_bytes()).hexdigest())
