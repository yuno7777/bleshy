"""Run from the workspace root on a frozen Windows build."""

import hashlib
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw

sys.path[:0] = ["docs/release", "docs/milestone6"]
from reference_trial import session
from trial import trial

exe = Path("out/distribution/release/bleshy.exe")
desktop = exe.with_name("bleshy-desktop.exe")


def hashes():
    return {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in (exe, desktop)}


frozen = hashes()
out = Path("out/alpha") / frozen[exe.name][:12]
out.mkdir(parents=True, exist_ok=False)
for binary in [exe, desktop]:
    copy = out / binary.name
    copy.write_bytes(binary.read_bytes())
    assert hashlib.sha256(copy.read_bytes()).hexdigest() == frozen[binary.name]
exe, desktop = out / exe.name, out / desktop.name
prompts = [
    "Walnut tabletop radio",
    "Padded reading chair",
    "Industrial compressor",
    "Medical monitor",
    "Timber gate",
    "Utility truck",
    "Orbital reactor",
    "Portable oscilloscope",
    "Studio bookshelf speaker with a wood cabinet",
    "Portable cardiac analyzer with travel grip",
    "Garden irrigation controller",
    "Modern bedroom",
    "Electronics workshop",
    "Industrial warehouse",
    "Cyberpunk street",
    "Forest campsite",
    "Science fiction research station",
    "Medieval marketplace",
    "Modern office",
    "Connected multi-room apartment",
    "Arctic weather observation laboratory",
]
prompts += json.loads(Path("docs/release/results.json").read_bytes())["briefs"][
    "holdout"
]
rows = []
for i, prompt in enumerate(prompts):
    assert hashes() == frozen
    row = trial(exe, out / str(i), prompt, True, extended=True)
    rows.append(row)
    print(i, prompt, row.get("failure", row.get("triangles")), flush=True)
    (out / "results.json").write_text(
        json.dumps({"hashes": frozen, "rows": rows}, indent=2)
    )

for start, end in [(0, 11), (11, 21), (21, len(prompts))]:
    sheet = Image.new("RGB", (1040, 226 * (end - start)), "#15151b")
    draw = ImageDraw.Draw(sheet)
    for i in range(start, end):
        y = (i - start) * 226
        draw.text((5, y + 2), prompts[i], fill="white")
        for j, name in enumerate(["beauty", "front", "right", "back", "clay"]):
            path = out / str(i) / (name + ".png")
            if path.exists():
                sheet.paste(
                    Image.open(path).resize((208, 208), Image.Resampling.LANCZOS),
                    (j * 208, y + 18),
                )
    sheet.save(out / f"review{start}.jpg", quality=94)

for i, brief in enumerate(
    [
        "Enclosed bedroom",
        "Interior electronics workshop",
        "Connected interior apartment",
    ]
):
    with session(str(exe)) as call:
        call("generate", intent=brief)
        call(
            "render_view",
            backend="cpu_only",
            width=640,
            height=448,
            output_path=str(out / f"interior{i}.png"),
        )
for quality in ["high", "studio"]:
    with session(str(exe)) as call:
        call("generate", intent="Walnut tabletop radio", quality=quality, seed=81)
        call("frame_camera", view="three_quarter", margin=1.05)
        call(
            "render_view",
            backend="cpu_only",
            width=1280,
            height=1280,
            output_path=str(out / f"{quality}.png"),
        )
assert hashes() == frozen
