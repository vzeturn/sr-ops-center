<#
.SYNOPSIS
Installs or updates SR Ops Center behind IIS. Works without internet.
.DESCRIPTION
First everything is looked at, and all that is missing is named together. Until then nothing on this server is changed.
An update keeps the data, makes a copy of it first, and goes back to the old version if the new one does not answer.
.PARAMETER Check
Only looks and says what would be done.
.EXAMPLE
.\install.ps1 -Check
.EXAMPLE
.\install.ps1
.EXAMPLE
.\install.ps1 -HostName dashboard.example.com -Thumbprint 0123456789ABCDEF0123456789ABCDEF01234567
#>
[CmdletBinding()]
param(
    [ValidateRange(1, 65535)][int]$Port = 3274,
    # With a name and the certificate for it, the site also answers on 443.
    [string]$HostName = '',
    [string]$Thumbprint = '',
    [string]$Folder = "$env:ProgramFiles\SR Ops Center",
    [string]$Data = "$env:ProgramData\SR Ops Center",
    # Switches on the parts of Windows that are missing (IIS and its Windows sign-in).
    [switch]$AddWindowsFeatures,
    # Leaves the Windows firewall as it is.
    [switch]$NoFirewall,
    [switch]$Check
)
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Site = 'SR Ops Center'
$Service = 'SROpsCenter'
$Here = $PSScriptRoot
$Features = 'Web-Server', 'Web-Windows-Auth', 'Web-Scripting-Tools'
$appcmd = "$env:windir\System32\inetsrv\appcmd.exe"

function Say($text) { Write-Host $text }
function Fail($text) { Write-Host $text -ForegroundColor Red; exit 1 }
function Run($file) {
    $out = & $file @args 2>&1
    if ($LASTEXITCODE -ne 0) { throw "$([IO.Path]::GetFileName($file)) $($args -join ' '): $($out -join ' ')" }
    $out
}

# ---------------------------------------------------------------- look
$missing = New-Object Collections.Generic.List[string]
$todo = New-Object Collections.Generic.List[string]

$me = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { Fail 'Open PowerShell with "Run as administrator" and start this script again. Nothing was changed.' }
if (-not [Environment]::Is64BitOperatingSystem -or [Environment]::OSVersion.Version.Build -lt 14393) { $missing.Add('Windows Server 2016 or newer, 64 bit.') }
foreach ($f in 'bin\sr-ops-web.exe', 'bin\sr-ops-service.exe', 'site\web.config', 'version.txt') {
    if (-not (Test-Path (Join-Path $Here $f))) { $missing.Add("The file $f of this package. Unpack the whole zip file into one folder.") }
}

$server = $null -ne (Get-Command Get-WindowsFeature -ErrorAction SilentlyContinue)
if ($server) {
    $off = @(Get-WindowsFeature $Features | Where-Object { -not $_.Installed } | ForEach-Object Name)
    if ($off.Count -and $AddWindowsFeatures) { $todo.Add("Switch on in Windows: $($off -join ', ')") }
    elseif ($off.Count) { $missing.Add("Parts of Windows: $($off -join ', '). Start this script with -AddWindowsFeatures, or run: Install-WindowsFeature $($off -join ',')") }
} elseif (-not (Get-Service W3SVC -ErrorAction SilentlyContinue)) { $missing.Add('IIS with "Windows Authentication" (Turn Windows features on or off).') }

$haveModule = (Test-Path $appcmd) -and [bool](& $appcmd list module AspNetCoreModuleV2)
$bundle = Get-ChildItem $Here -Filter 'dotnet-hosting-*-win.exe' -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
if (-not $haveModule) {
    if (-not $bundle) {
        $missing.Add('The ASP.NET Core Module of Microsoft. Download the "Hosting Bundle" from https://dotnet.microsoft.com/download/dotnet/10.0 (dotnet-hosting-...-win.exe), put it beside this script and start again. Only its IIS module is installed, not .NET itself.')
    } else {
        $sign = Get-AuthenticodeSignature $bundle.FullName
        if ($sign.Status -ne 'Valid' -or $sign.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { $missing.Add("$($bundle.Name) with a valid signature of Microsoft (it is: $($sign.Status)). Download it again.") }
        else { $todo.Add("Install the IIS module from $($bundle.Name), without .NET itself") }
    }
}

$known = Get-CimInstance Win32_Service -Filter "Name='$Service'"
$update = $null -ne $known
if ($update) {
    # An update stays where the product is, whatever was typed.
    $Folder = Split-Path (Split-Path ($known.PathName -replace '^"([^"]+)".*$', '$1'))
    $kept = Join-Path $Folder 'bin\data-folder.txt'
    if (Test-Path $kept) { $Data = (Get-Content $kept -Encoding UTF8 | Select-Object -First 1).Trim() }
}
$new = if (Test-Path (Join-Path $Here 'version.txt')) { (Get-Content (Join-Path $Here 'version.txt') | Select-Object -First 1).Trim() } else { '?' }
$old = if ($update -and (Test-Path "$Folder\version.txt")) { (Get-Content "$Folder\version.txt" | Select-Object -First 1).Trim() } else { '' }

if (-not $update) {
    $used = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($used) {
        $by = if ($used.OwningProcess -eq 4) { 'a site of IIS or another program of Windows (System)' } else { (Get-Process -Id $used.OwningProcess -ErrorAction SilentlyContinue).ProcessName }
        $free = 3275..3299 | Where-Object { -not (Get-NetTCPConnection -LocalPort $_ -State Listen -ErrorAction SilentlyContinue) } | Select-Object -First 1
        $missing.Add("A free port: $Port is used by $by. For example: .\install.ps1 -Port $free")
    }
    if ((Test-Path $appcmd) -and (& $appcmd list site "/name:$Site")) { $missing.Add("A free name: IIS has a site ""$Site"" already, but the service is not there. Remove that site first.") }
    if ([bool]$HostName -ne [bool]$Thumbprint) { $missing.Add('Both -HostName and -Thumbprint, or none of them.') }
    elseif ($HostName) {
        $Thumbprint = $Thumbprint -replace '[^0-9a-fA-F]'
        $cert = Get-Item "Cert:\LocalMachine\My\$Thumbprint" -ErrorAction SilentlyContinue
        if (-not $cert -or -not $cert.HasPrivateKey) { $missing.Add("The certificate $Thumbprint with its private key in the store ""Personal"" of this computer.") }
        elseif ($cert.NotAfter -lt (Get-Date)) { $missing.Add("A certificate that is still valid: this one ended on $($cert.NotAfter.ToString('yyyy-MM-dd')).") }
        if ($HostName -notmatch '^[A-Za-z0-9.-]+$') { $missing.Add('A host name with letters, digits, dots and dashes only.') }
    }
}
$drive = Split-Path $Data -Qualifier -ErrorAction SilentlyContinue
$disk = if ($drive) { Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$drive'" }
if (-not $disk -or $disk.DriveType -ne 3) { $missing.Add("A folder on a disk of this server for the data (now: $Data).") }
else {
    $has = if (Test-Path $Data) { (Get-ChildItem $Data -Filter 'sr-ops-center.db*' -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum } else { 0 }
    $need = 2GB + 2 * [long]$has
    if ($disk.FreeSpace -lt $need) { $missing.Add("Space on $drive for the data and a copy of it: $([math]::Round($need / 1GB, 1)) GB, free are $([math]::Round($disk.FreeSpace / 1GB, 1)) GB.") }
}

if ($missing.Count) {
    Say 'These are missing:'
    $missing | ForEach-Object { Say "  - $_" }
    Fail 'Nothing was changed.'
}
if ($update) { $todo.Add("Update $old to $new in $Folder; the data in $Data is copied first") }
else {
    $todo.Add("Program $new to $Folder")
    $todo.Add("Data to $Data (only administrators and the two accounts of this product may open it)")
    $todo.Add("Site ""$Site"" in IIS on port $Port$(if ($HostName) { " and on https://$HostName" }), with an application pool of its own")
    $todo.Add("Windows service ""$Site"", account NT SERVICE\$Service (no password, no administrator)")
    if (-not $NoFirewall) { $todo.Add("Firewall: let port $Port$(if ($HostName) { ' and 443' }) in on domain and private networks") }
}
Say 'This will be done. No other site is changed and IIS is not restarted:'
$todo | ForEach-Object { Say "  - $_" }
if (-not $haveModule) { Say 'The module is new here. When it goes in, IIS starts a fresh worker process for every site: no request is lost, but programs that keep sign-ins only in memory ask their users to sign in again. Best done outside working hours.' }
if ($Check) { Say 'Only looked. Nothing was changed.'; exit 0 }

# ---------------------------------------------------------------- change
function Wait-Answer {
    # Without a sign-in the program itself answers 401: IIS, the module and the program all work.
    $code = 0
    foreach ($i in 1..30) {
        try { $code = [int](Invoke-WebRequest -UseBasicParsing "http://localhost:$Port/" -TimeoutSec 10).StatusCode }
        catch { $code = if ($_.Exception.PSObject.Properties['Response'] -and $_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 0 } }
        if ($code -in 200, 401, 403) { break }
        Start-Sleep 1
    }
    if ($code -notin 200, 401, 403) { throw "The site does not answer on port $Port (last answer: $code). Look into $Data\log and the Windows event log." }
    Start-Sleep 3
    if ((Get-Service $Service).Status -ne 'Running') { throw "The service does not keep running. Look into $Data\log\service.log." }
}
function Wait-Pool($want) {
    foreach ($i in 1..40) { if ((& $appcmd list apppool $Site /text:state) -eq $want) { return }; Start-Sleep -Milliseconds 500 }
    throw "The application pool did not reach the state $want."
}
function Stop-Product {
    if ((Get-Service $Service).Status -ne 'Stopped') { Stop-Service $Service; (Get-Service $Service).WaitForStatus('Stopped', '00:01:00') }
    if ((& $appcmd list apppool $Site /text:state) -ne 'Stopped') { Run $appcmd stop apppool $Site | Out-Null }
    Wait-Pool 'Stopped'
    # The programs end by themselves; only then can their files be replaced.
    foreach ($i in 1..40) { if (-not (Get-Process sr-ops-web, sr-ops-service -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Folder\*" })) { return }; Start-Sleep -Milliseconds 500 }
    throw 'A program of the product does not end.'
}
function Start-Product { Run $appcmd start apppool $Site | Out-Null; Start-Service $Service }
function Copy-Program($from) {
    foreach ($d in 'bin', 'site') {
        New-Item -ItemType Directory -Force "$Folder\$d" | Out-Null
        Copy-Item "$from\$d\*" "$Folder\$d" -Recurse -Force
    }
    foreach ($f in 'version.txt', 'uninstall.ps1') { if (Test-Path "$from\$f") { Copy-Item "$from\$f" $Folder -Force } }
}

if ($AddWindowsFeatures -and $server -and $off.Count) {
    $r = Install-WindowsFeature $off
    if (-not $r.Success) { Fail 'Windows could not switch on its parts.' }
    if ($r.RestartNeeded -eq 'Yes') { Fail 'Windows wants a restart first. Restart when it suits you and start this script again.' }
}
if (-not $haveModule) {
    $log = Join-Path $env:TEMP 'sr-ops-hosting.log'
    $p = Start-Process $bundle.FullName -ArgumentList "/install /quiet /norestart OPT_NO_RUNTIME=1 OPT_NO_SHAREDFX=1 OPT_NO_X86=1 OPT_NO_SHARED_CONFIG_CHECK=1 /log ""$log""" -Wait -PassThru
    if ($p.ExitCode -notin 0, 3010 -or -not (& $appcmd list module AspNetCoreModuleV2)) { Fail "The IIS module could not be installed (code $($p.ExitCode)). See $log" }
}

if ($update) {
    # The site knows its port; the script needs it to look whether the new version answers.
    $bind = (Run $appcmd list site $Site /text:bindings) -split ',' | Where-Object { $_ -like 'http/*' } | Select-Object -First 1
    if ($bind) { $Port = [int]($bind -split ':')[1] }
    $copy = Join-Path $Data ("before-$new-" + (Get-Date -Format 'yyyyMMdd-HHmmss'))
    $back = Join-Path $copy 'program'
    try {
        Stop-Product
        New-Item -ItemType Directory -Force $back | Out-Null
        Copy-Item "$Data\sr-ops-center.db*" $copy
        foreach ($d in 'bin', 'site', 'version.txt', 'uninstall.ps1') { if (Test-Path "$Folder\$d") { Copy-Item "$Folder\$d" $back -Recurse } }
    } catch { $why = $_; try { Start-Product } catch { Say $_ }; Fail "Not updated, the old version runs on: $why" }
    try { Copy-Program $Here; Start-Product; Wait-Answer }
    catch {
        $why = $_
        Say "The new version does not work: $why"
        Say 'Going back to the old one...'
        Stop-Product
        Remove-Item "$Data\sr-ops-center.db*"
        Copy-Item "$copy\sr-ops-center.db*" $Data
        Copy-Program $back
        Start-Product
        Wait-Answer
        Fail "Not updated. Version $old runs again with its data of before. The copy stays in $copy"
    }
    # Three copies are kept.
    Get-ChildItem $Data -Directory -Filter 'before-*' | Sort-Object CreationTime -Descending | Select-Object -Skip 3 | Remove-Item -Recurse -Force
    Say "Updated to $new. The data of before is in $copy"
    exit 0
}

$undo = New-Object Collections.Stack
try {
    $freshData = -not (Test-Path $Data)
    if (-not (Test-Path $Folder)) { $undo.Push({ Remove-Item $Folder -Recurse -Force }) }
    Copy-Program $Here
    [IO.File]::WriteAllText("$Folder\bin\data-folder.txt", $Data, (New-Object Text.UTF8Encoding $false))
    New-Item -ItemType Directory -Force $Data, "$Data\log" | Out-Null
    if ($freshData) { $undo.Push({ Remove-Item $Data -Recurse -Force }) }

    # The service has an account that exists only for it.
    New-Service -Name $Service -DisplayName $Site -StartupType Automatic -BinaryPathName ('"{0}\bin\sr-ops-service.exe" service' -f $Folder) -Description 'Watches devices, opens incidents and runs the timed work of SR Ops Center.' | Out-Null
    $undo.Push({ Stop-Service $Service -ErrorAction SilentlyContinue; Run sc.exe delete $Service | Out-Null })
    Run sc.exe config $Service start= delayed-auto obj= "NT SERVICE\$Service" | Out-Null
    Run sc.exe failure $Service reset= 86400 actions= restart/5000/restart/30000/restart/60000 | Out-Null
    Run sc.exe failureflag $Service 1 | Out-Null

    Run $appcmd add apppool "/name:$Site" /managedRuntimeVersion: /processModel.identityType:ApplicationPoolIdentity | Out-Null
    $undo.Push({ Run $appcmd delete apppool $Site | Out-Null })

    # Nobody else on this server reads the data. S-1-5-18 is Windows itself, S-1-5-32-544 the administrators.
    Run icacls.exe $Data /inheritance:r /grant '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' "NT SERVICE\${Service}:(OI)(CI)M" "IIS AppPool\${Site}:(OI)(CI)M" | Out-Null
    Run icacls.exe $Folder /grant "NT SERVICE\${Service}:(OI)(CI)RX" "IIS AppPool\${Site}:(OI)(CI)RX" | Out-Null

    $bindings = "http/*:${Port}:"
    Run $appcmd add site "/name:$Site" "/bindings:$bindings" "/physicalPath:$Folder\site" | Out-Null
    $undo.Push({ Run $appcmd delete site $Site | Out-Null })
    Run $appcmd set app "$Site/" "/applicationPool:$Site" | Out-Null
    # The program says itself who may come in: a TV has no account, everybody else is asked by Windows.
    foreach ($a in 'anonymousAuthentication', 'windowsAuthentication') { Run $appcmd set config $Site "/section:system.webServer/security/authentication/$a" /enabled:true /commit:apphost | Out-Null }
    if ($HostName) {
        Import-Module WebAdministration
        New-WebBinding -Name $Site -Protocol https -Port 443 -HostHeader $HostName -SslFlags 1
        (Get-WebBinding -Name $Site -Protocol https -Port 443 -HostHeader $HostName).AddSslCertificate($Thumbprint, 'My')
    }
    if (-not $NoFirewall) {
        $ports = @($Port) + $(if ($HostName) { 443 })
        New-NetFirewallRule -Name $Service -DisplayName $Site -Direction Inbound -Protocol TCP -LocalPort $ports -Action Allow -Profile Domain, Private | Out-Null
        $undo.Push({ Remove-NetFirewallRule -Name $Service })
    }
    Start-Service $Service
    Wait-Answer
} catch {
    $why = $_
    Say "This did not work: $why"
    Say 'Taking everything away again...'
    if (Test-Path "$Data\log") { Copy-Item "$Data\log" (Join-Path $env:TEMP 'sr-ops-log') -Recurse -Force -ErrorAction SilentlyContinue }
    while ($undo.Count) { try { & $undo.Pop() } catch { Say "  left over: $_" } }
    Fail "Not installed. What the programs wrote is in $env:TEMP\sr-ops-log"
}
Say ''
Say "SR Ops Center $new is installed."
Say "  Address:     http://$($env:COMPUTERNAME.ToLower()):$Port$(if ($HostName) { "  and  https://$HostName" })"
if ($freshData) {
    Say '  Setup code:  (shown once, valid for 7 days)'
    Say "               $(Run "$Folder\bin\sr-ops-service.exe" setup-code)"
    Say 'Open the address, choose "I have the setup code or the emergency key" and type the code.'
} else { Say "The data in $Data was there already and is used again." }
