"""Build the Alpha ZIP from the remapped Windows binaries, then test extraction."""

import argparse
import hashlib
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from first_run import verify
from portable import check_paths, portable_copy

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--desktop", action="store_true")
parser.add_argument("--out-dir", type=Path, default=Path("out/release"))
args = parser.parse_args()
out = args.out_dir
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
    verify(folder, out / "launch.png" if args.desktop else None)
digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
(out / "SHA256SUMS.txt").write_bytes(f"{digest}  {zip_path.name}\n".encode())
print(digest, zip_path.stat().st_size)
