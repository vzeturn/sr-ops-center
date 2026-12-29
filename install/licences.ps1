# Writes the licences of all libraries that are built into the programs into one file.
param([Parameter(Mandatory)][string]$To, [string]$Target = 'x86_64-pc-windows-msvc')
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$used = cargo tree --locked -p sr-ops-web -p sr-ops-service -e normal --target $Target --prefix none -f '{p}' | Where-Object { $_ -match '^(\S+) v(\S+)' } | ForEach-Object { "$($Matches[1]) $($Matches[2])" } | Sort-Object -Unique
if ($LASTEXITCODE) { throw 'cargo tree' }
$all = (cargo metadata --locked --format-version 1 --filter-platform $Target | ConvertFrom-Json).packages | Where-Object { $_.source -and "$($_.name) $($_.version)" -in $used } | Sort-Object name, version
if (@($all).Count -lt 20) { throw 'The list of libraries is too short' }
$text = foreach ($p in $all) {
    "$('=' * 100)`n$($p.name) $($p.version), licence: $($p.license)`n$($p.repository)`n"
    $files = Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)'
    if ($files) { $files | ForEach-Object { "--- $($_.Name)`n$(Get-Content $_.FullName -Raw -Encoding UTF8)" } } else { "The package brings no text of its licence.`n" }
}
[IO.File]::WriteAllText($To, ($text -join "`n"))
"$(@($all).Count) libraries"
