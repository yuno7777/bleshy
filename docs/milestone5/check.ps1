param([Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
$rows = (Get-Content -Raw "$Root/reports/assets_summary.json" | ConvertFrom-Json).assets
if ($rows.Count -ne 40) { throw "Expected 40 assets" }
$i=0
foreach ($row in $rows) {
    $i++
    if (!$row.id.StartsWith(("{0:D2}_" -f $i))) { throw "Unexpected id at $i" }
    foreach ($name in 'asset.glb','asset.bscene.json','commands.json','hero.png','front.png','side.png','rear.png','three_quarter.png','closeup.png','clay.png','wireframe.png','normals.png','depth.png','performance.json','validation_report.json') {
        if ((Get-Item "$Root/assets/$($row.id)/$name").Length -eq 0) { throw "Empty $name" }
    }
    if (!$row.validation.all_valid -or !$row.validation.object_count) { throw "Invalid geometry in $($row.id)" }
}
