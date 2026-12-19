# Milestone V is partial

Local Windows verification includes workspace release tests, release binaries, the separately invoked portrait review, the example test, formatting, Clippy with warnings denied, real stdio requests and exported file checks. The dependency audit reported no known vulnerabilities in its snapshot. cargo-deny was unavailable. License review covered the identified references. No independent audit, bounded fuzz campaign, cross-platform build matrix or external DCC round trip was completed.

## Replay from the repository root

Use the pinned 7f540e8 release binary for the first line. Supply the checked local files described in ASSET_PROVENANCE.md. No tool here needs a cloud account.

```powershell
out/m5/baseline.exe validate-suite m4_20 --out out/m5/base
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
cargo test --release -p bleshy-cli --example portrait
cargo test --release -p bleshy-cli --bin bleshy portrait_review -- --ignored
cargo build --workspace --release
$exe="target/release/bleshy.exe"
$root="out/milestone5/artistic_quality"
& $exe validate-suite m5_40 --out $root
& ./docs/milestone5/check.ps1 $root
python docs/milestone5/measure.py $exe
pwsh -File docs/milestone5/characters.ps1
python docs/milestone5/native.py $exe
python docs/milestone5/objects.py $exe
```

Run the three bust recipes in CHARACTER_GENERATION.md before the final commands.

```powershell
python docs/milestone5/native.py $exe --portrait
python docs/milestone5/benchmark.py $exe
python docs/milestone5/check_glb.py $root
python docs/milestone5/gallery.py out/m5/base $root
```

The Python and PowerShell drivers are optional benchmark tooling. The runtime is Rust. Raw records are in telemetry.json, measurements.json and glb_validation.json. The GLB checker reads binary positions and indices and verifies selected bounds and finiteness. It is not a full Khronos validator. Local renders and scene exports are ignored by Git.
