import json
import os
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

o = Path("out/public").resolve()

sys.path.insert(0, "docs/milestone6")
from reference_trial import session

run = Path(tempfile.mkdtemp(dir=o))
f = run / "unpacked"
with zipfile.ZipFile(o / "Bleshy-Windows-x64-preview.zip") as z:
    z.extractall(f)
exe = f / "Bleshy.exe"
data = exe.read_bytes()
assert (
    struct.unpack_from("<H", data, struct.unpack_from("<I", data, 60)[0] + 24 + 68)[0]
    == 2
)
with session(f / "bleshy-cli.exe") as call:
    for study in (f / "Profile studies").glob("*.json"):
        call("load_scene", path=str(study))
        d = json.loads(study.read_bytes())
        root = next(o["id"] for o in d["objects"].values() if o["parent"] is None)
        assert call("generation_profiles", object_id=root)["quality"] in [
            "studio",
            "standard",
        ]
        assert (
            call("set_generation_profile", object_id=root, quality="lightweight")[
                "changed"
            ]
            > 0
        )
        call("undo")
        print(study.stem, "edited")
    for path in (f / "Examples").glob("*/*.json"):
        call("load_scene", path=str(path))
        print(path.parent.name, "loaded")
    call("load_scene", path=str(f / "Examples/modern bedroom/source.bscene.json"))
    d = json.loads((f / "Examples/modern bedroom/source.bscene.json").read_bytes())
    root = next(x["id"] for x in d["objects"].values() if x["parent"] is None)
    for intent in ["move desk closer to window", "add clutter", "change to night"]:
        assert call("refine_scene", root_id=root, intent=intent)["changed"] > 0
    call("frame_camera", view="three_quarter", margin=1.08)
    call(
        "render_view",
        backend="cpu_only",
        width=448,
        height=448,
        output_path=str(run / "edit.png"),
    )
env = dict(
    os.environ,
    LOCALAPPDATA=str(run / "profile"),
    BLESHY_BRIEF="workshop",
    BLESHY_PAGE="1",
    BLESHY_STUDIO_SCREENSHOT=str(run / "extracted.png"),
)
subprocess.run(
    [exe],
    env=env,
    timeout=35,
    check=True,
    cwd=f,
    creationflags=subprocess.CREATE_NO_WINDOW,
)
assert (run / "extracted.png").exists()

print(run)
