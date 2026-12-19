"""Verify relative Markdown file links from the project root."""

import re
import subprocess
from pathlib import Path
from urllib.parse import unquote, urlsplit

root = Path.cwd()
tracked = set(subprocess.check_output(["git", "ls-files", "-z"], text=True).split("\0"))
bad = []
for file in sorted(tracked):
    if not file.endswith(".md"):
        continue
    text = re.sub(
        r"```.*?```", "", Path(file).read_text(encoding="utf-8-sig"), flags=re.S
    )
    for ref in re.findall(r"\]\(([^)\s]+)", text):
        link = urlsplit(ref)
        if link.scheme or not link.path:
            continue
        target = (Path(file).parent / unquote(link.path)).resolve()
        if (
            not target.is_relative_to(root)
            or not target.exists()
            or (target.is_file() and target.relative_to(root).as_posix() not in tracked)
        ):
            bad.append(f"{file} -> {ref}")
if bad:
    raise SystemExit("\n".join(bad))
