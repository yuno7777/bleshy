"""Collect local Cargo notices for the current target's normal dependencies."""

import os
import subprocess
import sys
from collections import Counter
from pathlib import Path

cargo = Path(os.getenv("CARGO_HOME", Path.home() / ".cargo"))
packages = subprocess.check_output(
    [
        "cargo",
        "tree",
        "--locked",
        "--offline",
        "-p",
        "bleshy-cli",
        "-p",
        "bleshy-desktop",
        "--prefix",
        "none",
        "-e",
        "normal",
        "--format",
        "{p} {l}",
    ],
    text=True,
)
notices = []
missing = []
licenses = Counter()
for line in sorted(
    {x.removesuffix(" (*)") for x in packages.splitlines() if x.strip()}
):
    name, version, license = line.replace(" (proc-macro)", "").split(" ", 2)
    if name.startswith("bleshy-"):
        continue
    licenses[license] += 1
    notices.append(f"\n\n{name} {version}   {license}\n")
    roots = list((cargo / "registry/src").glob(f"*/{name}-{version[1:]}"))
    if not roots:
        raise ValueError(name)
    files = sorted(
        p
        for p in roots[0].iterdir()
        if p.is_file()
        and p.name.upper().startswith(
            ("LICENSE", "COPYING", "NOTICE", "UNLICENSE", "LICENCE")
        )
    )
    if name == "epaint_default_fonts":
        fonts = sorted((roots[0] / "fonts").glob("*.txt"))
        required = {
            "OFL.txt",
            "UFL.txt",
            "Hack-Regular.txt",
            "egui-icons.txt",
            "emoji-icon-font-mit-license.txt",
        }
        if version != "v0.38.1" or not required.issubset({f.name for f in fonts}):
            raise ValueError("Review the new embedded font version and notices")
        notices.extend(
            [
                "NotoEmoji-Regular.ttf - Copyright 2013 Google Inc. All Rights Reserved. SIL OFL 1.1.",
                "Ubuntu-Light.ttf - Copyright 2011 Canonical Ltd. Licensed under the Ubuntu Font Licence 1.0.",
            ]
        )
        files.extend(fonts)
    if not files and "Apache-2.0" in license:
        notices.append("Apache-2.0 terms are included in LICENSE.")
        continue
    if not files and license == "BSL-1.0":
        # Other crates ship the standard Boost license text.
        for candidate in (cargo / "registry/src").glob("*/*/LICENSE*"):
            if (
                candidate.is_file()
                and 1250 <= candidate.stat().st_size <= 1500
                and candidate.read_bytes().startswith(b"Boost Software License")
            ):
                files = [candidate]
                break
    if not files:
        missing.append(name)
    for file in files:
        notices.append(
            file.name + "\n" + file.read_text(encoding="utf-8", errors="replace")
        )
print(sum(licenses.values()), licenses, "Missing root notices", missing)
if missing:
    raise ValueError(missing)
Path(sys.argv[1]).write_text("\n".join(notices), encoding="utf-8")
