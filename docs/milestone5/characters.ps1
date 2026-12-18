param([string]$Destination="out/milestone5/artistic_quality/studies")
$ErrorActionPreference="Stop"
$hash="8e761e6624b8f54536409135d1636da63b32486a90d4897f84e121d144f6fb4c"
if ((Get-FileHash "out/m5-references/$hash.obj").Hash -ne $hash) {throw "Unexpected source"}
cargo build -p bleshy-cli --release --example portrait
if ($LASTEXITCODE) {exit 1}
$rows = foreach ($study in (Get-Content "$PSScriptRoot/characters.json" -Raw | ConvertFrom-Json)) {
    $name=$study[0]
    $arguments=$study[1].Split(" ")
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $process=Start-Process target/release/examples/portrait.exe -ArgumentList (@("--out","$Destination/$name")+$arguments) -PassThru -WindowStyle Hidden
    $peak=0
    while (!$process.HasExited) {
        $process.Refresh()
        $peak=[Math]::Max($peak,$process.PeakWorkingSet64)
        Start-Sleep -Milliseconds 20
    }
    if ($process.ExitCode) {throw "$name failed"}
    [pscustomobject]@{study=$name;elapsed_ms=$timer.ElapsedMilliseconds;sampled_peak_bytes=$peak;triangles=(Get-Content "$Destination/$name/input.json" -Raw | ConvertFrom-Json).triangles}
}
$rows | ConvertTo-Json | Set-Content "$Destination/stats.json" -Encoding ascii
