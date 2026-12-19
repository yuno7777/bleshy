"""Exercise the frozen CLI through its stdio MCP interface."""

import json
import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, "docs/milestone6")
from reference_trial import session

exe = "out/distribution/release/bleshy.exe"
out = Path(sys.argv[1])
results = {}


def edit(c, obj, color="#BC6453"):
    c("define_and_assign_material", object_id=obj, name="Enamel", base_color_hex=color)


def workflow(case, c):
    path = out / (case + ".bscene.json")

    def save():
        c("save_scene", path=str(path))
        return json.loads(path.read_bytes())["objects"].values()

    def export():
        c("export_asset", path=str(out / (case + ".glb")))

    def first(query):
        return c("inspect_regions", query=query, limit=1)["items"][0]["id"]

    if case == "A":
        radio = c("generate", intent="Walnut radio")["root_id"]
        c("set_generation_profile", object_id=radio, quality="high")
        c("frame_camera", view="front", margin=1.08)
        obj = first("shell_")
        edit(c, obj)
        c("set_generation_profile", object_id=obj, quality="lightweight")
        export()
    elif case in "BFI":
        assert len(c("generation_profiles")["profiles"]) == 5
        brief = "Industrial warehouse" if case == "I" else "Modern bedroom"
        root = c("generate", intent=brief)["root_id"]
        if case == "B":
            c("refine_scene", root_id=root, intent="add television opposite the bed")
        elif case == "I":
            assert len(save()) >= 200
            c("frame_camera", view="right", margin=1.1)
            c(
                "set_generation_profile",
                object_id=first("/storage"),
                quality="lightweight",
            )
        c("inspect_regions", parent=root, limit=5)
        c("refine_scene", root_id=root, intent="move desk closer to the window")
        c("refine_scene", root_id=root, intent="night")
        n = len(save())
        c("load_scene", path=str(path))
        assert n == len(save())
        export()
        return n
    elif case == "C":
        ref = out / "0/front.png"
        with Image.open(ref) as im:
            crop = im.convert("RGB").crop((100, 110, 345, 330))
            color = "#{:02x}{:02x}{:02x}".format(*crop.resize((1, 1)).getpixel((0, 0)))
        c("generate", intent="tabletop radio", color=color)
        edit(c, first("shell_"), color)
        export()
        return color
    elif case == "D":
        root = c(
            "generate",
            intent="oak oscilloscope",
            quality="draft",
            detail_allocation="uniform",
        )["root_id"]
        n = len(save())
        c("set_generation_profile", object_id=root, quality="standard")
        m = len(save())
        assert m > n
        ck = c("create_checkpoint", label="standard")["checkpoint_id"]
        part = first("housing_")
        c("set_generation_profile", object_id=part, quality="high")
        assert c("generation_profiles", object_id=part)["quality"] == "high"
        c("restore_checkpoint", checkpoint_id=ck)
        assert c("generation_profiles", object_id=part)["quality"] == "standard"
        return [n, m]
    elif case == "E":
        c("import_asset", path=str(out / "0/model.glb"))
        c("inspect_regions")
        edit(c, next(o["id"] for o in save() if o.get("mesh")))
        c("undo")
        export()
    elif case == "G":
        rows = c(
            "generate_variants",
            version=1,
            source="local",
            count=5,
            request={"intent": "industrial chair", "color": "#48636A", "seed": 10},
        )["variants"]
        assert len({r["parts"] for r in rows}) == 5
        recipe = c("export_recipe", object_id=rows[0]["root_id"])
        (out / "recipe.json").write_text(json.dumps(recipe, indent=2))
        c("frame_camera", view="three_quarter", margin=1.08)
        c(
            "render_view",
            width=720,
            height=360,
            backend="cpu_only",
            output_path=str(out / "chairs.png"),
        )
        save()
        export()
        with session(exe) as radio:
            radio(
                "generate_variants",
                version=1,
                source="local",
                count=3,
                request={"intent": "radio", "seed": 42},
            )
            assert radio("inspect_regions", query="/bracket_")["total"] == 6
            assert radio("inspect_regions", query="/handle_")["total"] == 3
            radio("frame_camera", view="three_quarter", margin=1.05)
            radio(
                "render_view",
                width=800,
                height=400,
                backend="cpu_only",
                output_path=str(out / "radios.png"),
            )
    return True


for case in "ABCDEFGI":
    try:
        with session(exe) as call:
            results[case] = workflow(case, call)
    except (ValueError, OSError, KeyError, IndexError, AssertionError, StopIteration) as exc:
        results[case] = {"error": repr(exc)}
    print(case, results[case], flush=True)
(out / "workflows.json").write_text(json.dumps(results, indent=2))
if any(isinstance(value, dict) and "error" in value for value in results.values()):
    raise SystemExit(1)
