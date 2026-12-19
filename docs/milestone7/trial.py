import hashlib
import json
import sys
import time
from pathlib import Path

from PIL import Image, ImageDraw

sys.path.insert(0, "docs/milestone6")
from reference_trial import session

here = Path(__file__).parent
root = Path("out/m7")
engines = [Path("out/m6/candidate.exe"), root / "frozen.exe"]


def hashes():
    return [hashlib.sha256(e.read_bytes()).hexdigest() for e in engines]


before = hashes()
rows = []
for i, text in enumerate(
    [
        "silver long hair winter explorer",
        "autumn orchard",
        "mint camera",
        "fox",
        "copper desk lamp",
        "oak bookshelf",
        "red lighthouse",
        "supports",
    ]
):
    for j, exe in enumerate(engines):
        folder = root / f"{i}-{j}"
        folder.mkdir(exist_ok=True)
        with session(exe) as call:
            start = time.perf_counter()
            try:
                if text == "supports":
                    call("load_scene", path="out/m6/refined/scene.bscene.json")
                    obj = next(
                        iter(
                            json.loads(
                                Path("out/m6/refined/scene.bscene.json").read_text()
                            )["objects"]
                        )
                    )
                    data = (
                        call("edit_region", object_id=obj, action="supports")
                        if j
                        else {}
                    )
                else:
                    data = call("generate_asset", intent=text, max_triangles=100000)
                elapsed = round(1000 * (time.perf_counter() - start), 2)
                call("set_lighting_preset", preset="studio_product")
                call("save_scene", path=str(folder / "scene.bscene.json"))
                call("export_asset", path=str(folder / "model.glb"))
                for view in ["front", "three_quarter", "back"]:
                    call("frame_camera", view=view, margin=1.15)
                    call(
                        "render_view",
                        backend="cpu_only",
                        width=320,
                        height=320,
                        output_path=str(folder / (view + ".png")),
                    )
                rows.append([text, j, elapsed, data])
            except ValueError as e:
                rows.append([text, j, str(e)[:150]])
            print(rows[-1], flush=True)
assert hashes() == before
(here / "results.json").write_text(
    json.dumps({"hashes": before, "rows": rows}, indent=2)
)
out = Image.new("RGB", (900, 900), "#191c20")
draw = ImageDraw.Draw(out)
for k, (i, j, label) in enumerate(
    [
        (0, 0, "VI / Explorer"),
        (0, 1, "VII / Explorer"),
        (2, 1, "VII / Camera"),
        (3, 1, "VII / Fox"),
        (4, 1, "VII / Lamp"),
        (5, 1, "VII / Shelving"),
        (7, 0, "TripoSR"),
        (7, 1, "Inferred contacts"),
        (6, 1, "VII / Lighthouse"),
    ]
):
    x, y = k % 3 * 300, k // 3 * 300
    f = root / f"{i}-{j}" / "three_quarter.png"
    if f.exists():
        out.paste(Image.open(f).resize((270, 270)), (x + 15, y + 4))
    draw.text((x + 15, y + 278), label, fill="white")
out.save(here / "gallery.png")
