<#
.SYNOPSIS
Removes SR Ops Center: its site, application pool, service, firewall rule and programs. Other sites are not touched.
.DESCRIPTION
The data stays unless -RemoveData is given. The ASP.NET Core Module of Microsoft stays, because other sites may use it.
#>
[CmdletBinding()]
param([switch]$RemoveData)
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$Site = 'SR Ops Center'
$Service = 'SROpsCenter'
$appcmd = "$env:windir\System32\inetsrv\appcmd.exe"

$me = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { Write-Host 'Open PowerShell with "Run as administrator". Nothing was changed.'; exit 1 }
$known = Get-CimInstance Win32_Service -Filter "Name='$Service'"
if (-not $known) { Write-Host 'SR Ops Center is not installed here. Nothing was changed.'; exit 1 }
$folder = Split-Path (Split-Path ($known.PathName -replace '^"([^"]+)".*$', '$1'))
$kept = "$folder\bin\data-folder.txt", "$folder\before\program\bin\data-folder.txt" | Where-Object { Test-Path $_ } | Select-Object -First 1
$mark = "$folder\before\not-finished.txt"
$half = if (Test-Path $mark) { "$(Get-Content $mark -Encoding UTF8 | Select-Object -First 1)".Trim() } else { '' }
$data = if ($kept) { (Get-Content $kept -Encoding UTF8 | Select-Object -First 1).Trim() } else { '' }
if ($RemoveData) {
    if (-not $data) { Write-Host "The file $folder\bin\data-folder.txt is gone, so it is not known where the data is. Start this script without -RemoveData."; exit 1 }
    Write-Host "All data in $data will be deleted: devices, incidents, risks and the audit log. This cannot be undone."
    if ((Read-Host 'Type DELETE to go on') -cne 'DELETE') { Write-Host 'Nothing was changed.'; exit 1 }
}

# The service goes last: as long as it is there, this script can be started again after an interruption.
sc.exe config $Service start= disabled | Out-Null
Stop-Service $Service
(Get-Service $Service).WaitForStatus('Stopped', '00:01:00')
foreach ($what in 'site', 'apppool') {
    if (& $appcmd list $what "/name:$Site") { & $appcmd delete $what $Site | Out-Null }
}
Get-NetFirewallRule -Name $Service -ErrorAction SilentlyContinue | Remove-NetFirewallRule
foreach ($i in 1..40) { if (-not (Get-Process sr-ops-web, sr-ops-service -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$folder\*" })) { break }; Start-Sleep -Milliseconds 500 }
foreach ($d in 'site', 'before', 'bin', 'version.txt', 'uninstall.ps1') { if (Test-Path "$folder\$d") { Remove-Item "$folder\$d" -Recurse -Force } }
sc.exe delete $Service | Out-Null
if (-not (Get-ChildItem $folder -Force)) { Remove-Item $folder }
if ($RemoveData) { Remove-Item $data -Recurse -Force; Write-Host 'Removed, with all data.' }
else {
    Write-Host "Removed. The data is still there$(if ($data) { ": $data" })"
    if ($half) { Write-Host "The last update was not finished. If the data is not right, the copy from before that update is in $half" }
}
