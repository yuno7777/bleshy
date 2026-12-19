"""Check Windows release paths and sanitize native diagnostic filenames in staged copies."""

import os
from pathlib import Path


def check_paths(data):
    for root in (str(Path.home()), str(Path.cwd()), os.getenv("CARGO_HOME", "")):
        if not root:
            continue
        for prefix in [root, root.replace(chr(92), "/")]:
            for enc in ["utf-8", "utf-16-le"]:
                if prefix.encode(enc).lower() in data.lower():
                    raise ValueError("local build path found")


# MSVC embeds __FILE__ in native AWS-LC diagnostics even when rustc remaps paths.
# Only replace the user prefix of verified NUL-terminated .c and .h source
# locations. Keep all PE offsets unchanged and never modify the build outputs.
def portable_copy(exe, out):
    raw = bytearray(exe.read_bytes())
    for enc in ("utf-8", "utf-16-le"):
        home = str(Path.home()).encode(enc)
        cursor = 0
        while (pos := raw.find(home, cursor)) >= 0:
            literal = (
                raw[pos : pos + 1024]
                .decode(enc, errors="replace")
                .partition(chr(0))[0]
                .lower()
                .replace(chr(92), "/")
            )
            if "/aws-lc/crypto/" not in literal or not literal.endswith((".c", ".h")):
                raise ValueError("unexpected absolute path in native executable")
            replacement = "/build".ljust(len(str(Path.home())), "_").encode(enc)
            assert len(replacement) == len(home)
            raw[pos : pos + len(home)] = replacement
            cursor = pos + len(home)
    check_paths(raw)
    path = out / ("portable-" + exe.name)
    path.write_bytes(raw)
    return path
