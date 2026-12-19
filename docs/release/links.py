"""Verify relative Markdown links and embedded HTML images from the project root."""

import re
import subprocess
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit


def srcset_urls(value):
    # Commas inside a URL (e.g. a data URL) are part of the URL. A separator
    # follows either the URL itself or its optional width/density descriptor.
    while value := value.lstrip(" \t\r\n\f,"):
        url, *rest = value.split(maxsplit=1)
        yield url.rstrip(",")
        if not rest:
            break
        value = rest[0] if url.endswith(",") else rest[0].partition(",")[2]


class ImageLinks(HTMLParser):
    def __init__(self):
        super().__init__()
        self.refs = []

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if not value:
                continue
            if tag == "img" and name == "src":
                self.refs.append(value)
            elif tag in ("img", "source") and name == "srcset":
                self.refs.extend(srcset_urls(value))


root = Path.cwd()
tracked = set(subprocess.check_output(["git", "ls-files", "-z"], text=True).split("\0"))
bad = []
for file in sorted(tracked):
    if not file.endswith(".md"):
        continue
    text = re.sub(
        r"(`{3,}|~{3,}).*?\1", "", Path(file).read_text(encoding="utf-8-sig"), flags=re.S
    )
    images = ImageLinks()
    images.feed(text)
    images.close()
    for ref in re.findall(r"\]\(([^)\s]+)", text) + images.refs:
        link = urlsplit(ref)
        if link.scheme or link.netloc or not link.path:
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
