$ErrorActionPreference = "Stop"
$flags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $roots = @($PWD.Path, $env:CARGO_HOME, $env:USERPROFILE) | Where-Object { $_ } | Select-Object -Unique
    $maps = foreach ($path in $roots) {
        "--remap-path-prefix=$path=/build"
        "--remap-path-prefix=$($path.Replace('\','/'))=/build"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $maps -join [char]31
    cargo build --locked --release --target-dir out/distribution -p bleshy-cli -p bleshy-desktop -j 6
    if ($LASTEXITCODE) { throw "Windows build failed" }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags
}
