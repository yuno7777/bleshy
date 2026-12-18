# Base-mesh portrait

Run from the repository root with the SHA-256 verified MakeHuman file at the path in references.json. Verify the hash before direct example use. The example checks length and group presence. characters.ps1 checks the full digest.

```powershell
$dir="out/milestone5/artistic_quality/realism"
cargo build --release -p bleshy-cli --example portrait --example studio
target/release/examples/portrait.exe --out $dir --stylize 0 --build=-0.22 --straight --length 1.9 --hair '#3C241B'
target/release/examples/studio.exe $dir --size 640 --samples 72 --clay --yaw 0
target/release/examples/studio.exe $dir --size 640 --samples 128 --yaw 0.09
```

The head comes from body-group faces above the neck cut. The eye opening, sclera, lashes, brow and optional frames share a deformation field. Mouth relaxation acts near the lip seam. Straight hair uses a continuous shell and 960 tapered ribbon strips. The alternative swept bob uses 26 modeled locks. Full figures share dressed_body with the native command. The separate studio example expects this bust's local coordinate system, material assignments and object labels. It does not process arbitrary scenes or the scaled full-body mode correctly.

## Hair variants

Use the same release examples with these arguments for the layered cuts. The four overlapping tiers use convex tapered sheets around the temples and nape. Their tips are free to overlap. Inspect the rear view for abrupt junctions.

```powershell
$root="out/milestone5/artistic_quality"
target/release/examples/portrait.exe --out "$root/layered" --stylize 0 --build=-0.22 --layered --length 1.05 --hair '#3C241B'
target/release/examples/portrait.exe --out "$root/stylized" --stylize 1 --build=-0.78 --layered --length 1.45 --hair '#433163' --coat '#24484B'
foreach ($variant in 'layered','stylized') {
    target/release/examples/studio.exe "$root/$variant" --size 560 --samples 64 --yaw 0.20
}
```
