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
    # Goes on with an interrupted update although the product was switched on since. What was written meanwhile is set aside.
    [switch]$Continue,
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
function Sid($first, $name) {
    # The number that Windows itself makes out of the name of such an account, so rights can be given before the account is there.
    $h = [Security.Cryptography.SHA1]::Create().ComputeHash([Text.Encoding]::Unicode.GetBytes($name))
    "S-1-5-$first-" + ((0..4 | ForEach-Object { [BitConverter]::ToUInt32($h, 4 * $_) }) -join '-')
}
$ServiceSid = Sid 80 $Service.ToUpperInvariant()
$PoolSid = Sid 82 $Site.ToLowerInvariant()
$Windows = 'S-1-5-18', 'S-1-5-32-544' # Windows itself and the administrators
$Installer = Sid 80 'TRUSTEDINSTALLER' # owns the folders of Windows
$Change = 0x500D0156 # write, append, attributes, delete what is in it, delete, change rights, take over, everything
$Replace = 0x100C0040 # delete what is in it, change rights, take over, everything

# Who, beside the ones named, owns this folder or has one of these rights on it.
function Strangers($path, $may, $rights) {
    $kind = [Security.Principal.SecurityIdentifier]
    $acl = Get-Acl -LiteralPath $path
    $who = @($acl.GetOwner($kind).Value)
    foreach ($r in $acl.GetAccessRules($true, $true, $kind)) {
        # A rule that is only for what will be created in it says nothing about the folder.
        if ("$($r.AccessControlType)" -eq 'Allow' -and -not ([int]$r.PropagationFlags -band 2) -and ([int]$r.FileSystemRights -band $rights)) { $who += $r.IdentityReference.Value }
    }
    @($who | Where-Object { $_ -notin $may } | Select-Object -Unique | ForEach-Object {
        try { (New-Object Security.Principal.SecurityIdentifier $_).Translate([Security.Principal.NTAccount]).Value } catch { $_ }
    })
}
function Is-Link($path) { [bool]([int](Get-Item -LiteralPath $path -Force).Attributes -band [int][IO.FileAttributes]::ReparsePoint) }
function Is-Empty($path) { $null -eq (Get-ChildItem -LiteralPath $path -Force | Select-Object -First 1) }
# Who may do something in a folder of the product, and which rights are too much for anybody else.
function Own($what) { if ($what -eq 'data') { @{ May = $Windows + $ServiceSid + $PoolSid; Not = -1 } } else { @{ May = $Windows; Not = $Change } } }

# Why a folder cannot become the folder of the product, or nothing. What an ordinary user of this server made or can replace is never used.
function Refuse($what, $path) {
    if ($path -notmatch '^[A-Za-z]:\\[^\\]') { return "A folder of its own for the $what, not a whole drive or a share (now: $path)." }
    $disk = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$($path.Substring(0, 2))'"
    if (-not $disk -or $disk.DriveType -ne 3 -or $disk.FileSystem -notin 'NTFS', 'ReFS') { return "A folder on an NTFS disk of this server for the $what (now: $path)." }
    $up = Split-Path $path
    if (-not (Test-Path -LiteralPath $up -PathType Container)) { return "The folder $up, in which $path is to be made." }
    while ($up) {
        if (Is-Link $up) { return "Another place for the ${what}: $up is a link to somewhere else." }
        $not = if ($up.Length -gt 3) { $Replace -bor 0x10000 } else { $Replace }
        $who = Strangers $up ($Windows + $Installer) $not
        if ($who) { return "Another place for the ${what}: $($who -join ', ') can replace what is in $up." }
        $up = Split-Path $up
    }
    if (-not (Test-Path -LiteralPath $path)) { return }
    if (-not (Test-Path -LiteralPath $path -PathType Container)) { return "Another place for the ${what}: $path is a file." }
    if (Is-Link $path) { return "Another place for the ${what}: $path is a link to somewhere else." }
    if (Is-Empty $path) { return }
    $own = Own $what
    $who = Strangers $path $own.May $own.Not
    if ($who) { return "Another place for the ${what}: $path is there already and is not of this product, $($who -join ', ') may use it. Look what is in it, then rename or delete it, or choose another folder." }
}
# Makes the folder together with its rights, in one step. True if it was not there.
function New-Folder($what, $path) {
    if ((Test-Path -LiteralPath $path) -and (Is-Empty $path)) { [IO.Directory]::Delete($path) }
    $made = -not (Test-Path -LiteralPath $path)
    if ($made) {
        $acl = New-Object Security.AccessControl.DirectorySecurity
        $acl.SetAccessRuleProtection($true, $false)
        $acl.SetOwner((New-Object Security.Principal.SecurityIdentifier 'S-1-5-32-544'))
        $two = if ($what -eq 'data') { 'Modify' } else { 'ReadAndExecute' }
        $rights = @{ $ServiceSid = $two; $PoolSid = $two }
        foreach ($sid in $Windows) { $rights[$sid] = 'FullControl' }
        if ($what -ne 'data') { $rights['S-1-5-32-545'] = 'ReadAndExecute' }
        foreach ($sid in $rights.Keys) {
            $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule((New-Object Security.Principal.SecurityIdentifier $sid), $rights[$sid], 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
        }
        [IO.Directory]::CreateDirectory($path, $acl) | Out-Null
        if (-not (Is-Empty $path)) { throw "Somebody else wrote into $path while it was made." }
    }
    # Looked at once more: somebody may have been faster than this script.
    $why = Refuse $what $path
    $own = Own $what
    $who = Strangers $path $own.May $own.Not
    if ($why -or $who) { throw "$path cannot be used. $why $($who -join ', ')" }
    $made
}

# ---------------------------------------------------------------- look
$missing = New-Object Collections.Generic.List[string]
$todo = New-Object Collections.Generic.List[string]

$me = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { Fail 'Open PowerShell with "Run as administrator" and start this script again. Nothing was changed.' }
if ($PSVersionTable.PSVersion.Major -ne 5) { Fail 'Start this script in Windows PowerShell 5.1 (powershell.exe). Nothing was changed.' }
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
    $kept = "$Folder\bin\data-folder.txt", "$Folder\before\program\bin\data-folder.txt" | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($kept) { $Data = (Get-Content $kept -Encoding UTF8 | Select-Object -First 1).Trim() }
    else { $missing.Add("The file $Folder\bin\data-folder.txt, which says where the data is. Write the folder of the data into it and start this script again.") }
    if (-not (Test-Path $appcmd) -or -not (& $appcmd list site "/name:$Site") -or -not (& $appcmd list apppool "/name:$Site")) {
        $missing.Add('The site of SR Ops Center: its service is here, but the site is not. An installation was interrupted. Run .\uninstall.ps1 first (the data stays), then start this script again.')
    }
} else {
    $Folder = [IO.Path]::GetFullPath($Folder).TrimEnd('\')
    $Data = [IO.Path]::GetFullPath($Data).TrimEnd('\')
}
# Of the version that runs. The mark is there from the first replaced program until the new version answers, and names the
# copy of the data that belongs to the programs in $back. It stays if the update is interrupted.
$before = "$Folder\before"
$back = "$before\program"
$mark = "$before\not-finished.txt"
$new = if (Test-Path (Join-Path $Here 'version.txt')) { (Get-Content (Join-Path $Here 'version.txt') | Select-Object -First 1).Trim() } else { '?' }
$is = if (Test-Path $mark) { "$back\version.txt" } else { "$Folder\version.txt" }
$old = if ($update -and (Test-Path $is)) { (Get-Content $is | Select-Object -First 1).Trim() } else { '' }

if ($update -and (Test-Path $mark) -and -not $Continue) {
    # Somebody may have repaired it by hand and worked with it. Then the copy is old, and only a person can say what counts.
    $written = (Get-Item $mark).LastWriteTimeUtc
    $newer = Get-ChildItem $Data -Filter 'sr-ops-center.db*' -File -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTimeUtc -gt $written }
    if ($newer -or $known.StartMode -ne 'Disabled' -or $known.State -ne 'Stopped' -or ((Test-Path $appcmd) -and (& $appcmd list apppool $Site /text:state) -eq 'Started')) {
        $missing.Add("Your decision: an update was interrupted, and SR Ops Center was switched on since then. If it works and its data is right, delete the file $mark and start this script again. If not, start it with -Continue: it goes back to the data in ""$(Get-Content $mark -Encoding UTF8 | Select-Object -First 1)"", sets aside what is there now, and installs this version.")
    }
}
if (-not $update) {
    $used = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($used) {
        $by = if ($used.OwningProcess -eq 4) { 'a site of IIS or another program of Windows (System)' } else { (Get-Process -Id $used.OwningProcess -ErrorAction SilentlyContinue).ProcessName }
        $free = 3275..3299 | Where-Object { -not (Get-NetTCPConnection -LocalPort $_ -State Listen -ErrorAction SilentlyContinue) } | Select-Object -First 1
        $missing.Add("A free port: $Port is used by $by. For example: .\install.ps1 -Port $free")
    }
    if ((Test-Path $appcmd) -and (& $appcmd list site "/name:$Site")) { $missing.Add("A free name: IIS has a site ""$Site"" already, but the service is not there. Remove that site first.") }
    elseif ((Test-Path $appcmd) -and (& $appcmd list apppool "/name:$Site")) { $missing.Add("A free name: IIS has an application pool ""$Site"" already. Remove it first.") }
    foreach ($f in @('programs', $Folder), @('data', $Data)) {
        $why = Refuse $f[0] $f[1]
        if ($why) { $missing.Add($why) }
    }
    if ("$Folder\".StartsWith("$Data\", 'OrdinalIgnoreCase') -or "$Data\".StartsWith("$Folder\", 'OrdinalIgnoreCase')) { $missing.Add('Two folders, one for the programs and one for the data, and none inside the other.') }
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
$disk = if ($drive -match '^[A-Za-z]:$') { Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$drive'" }
if ($disk) {
    $has = [long]0
    if (Test-Path $Data) { Get-ChildItem $Data -Filter 'sr-ops-center.db*' -File | ForEach-Object { $has += $_.Length } }
    $need = 2GB + 2 * $has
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
    # A service that ends is started again by Windows after some seconds, so its number tells whether it keeps running.
    $first = (Get-CimInstance Win32_Service -Filter "Name='$Service'").ProcessId
    Start-Sleep 10
    $now = Get-CimInstance Win32_Service -Filter "Name='$Service'"
    if ($now.State -ne 'Running' -or $now.ProcessId -ne $first) { throw "The service does not keep running. Look into $Data\log\service.log." }
}
function Left { @(Get-Process sr-ops-web, sr-ops-service -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Folder\*" }) }
function Stop-Product {
    # Switched off first: Windows starts a service that crashed again, and that must not happen while files are replaced.
    if (Get-Service $Service -ErrorAction SilentlyContinue) { Run sc.exe config $Service start= disabled | Out-Null }
    if (& $appcmd list apppool "/name:$Site") { Run $appcmd set apppool $Site /autoStart:false | Out-Null }
    $quiet = 0
    foreach ($i in 1..180) {
        $s = Get-Service $Service -ErrorAction SilentlyContinue
        $pool = if (& $appcmd list apppool "/name:$Site") { & $appcmd list apppool $Site /text:state }
        if ($s -and "$($s.Status)" -ne 'Stopped') { Stop-Service $Service -NoWait -ErrorAction SilentlyContinue; $quiet = 0 }
        elseif ($pool -and $pool -ne 'Stopped') { & $appcmd stop apppool $Site | Out-Null; $quiet = 0 }
        elseif (Left) {
            # They end by themselves. One that hangs is ended.
            if ($i -gt 60) { Left | Stop-Process -Force -ErrorAction SilentlyContinue }
            $quiet = 0
        } else { $quiet++ }
        if ($quiet -ge 3) { return }
        Start-Sleep -Milliseconds 500
    }
    throw 'A program of the product does not end.'
}
function Start-Product {
    Run sc.exe config $Service start= delayed-auto | Out-Null
    Run $appcmd set apppool $Site /autoStart:true | Out-Null
    if ((& $appcmd list apppool $Site /text:state) -ne 'Started') { Run $appcmd start apppool $Site | Out-Null }
    Start-Service $Service
}
function Remove-All($path) {
    # A scanner may hold a file for a moment.
    foreach ($i in 1..10) {
        if (-not (Test-Path -LiteralPath $path)) { return }
        try { Remove-Item -LiteralPath $path -Recurse -Force; return } catch { if ($i -eq 10) { throw }; Start-Sleep 1 }
    }
}
function Copy-Program($from) {
    # Emptied first, so nothing of another version stays.
    foreach ($d in 'bin', 'site') {
        Remove-All "$Folder\$d"
        New-Item -ItemType Directory "$Folder\$d" | Out-Null
        Copy-Item "$from\$d\*" "$Folder\$d" -Recurse -Force
    }
    foreach ($f in 'version.txt', 'uninstall.ps1') { if (Test-Path "$from\$f") { Copy-Item "$from\$f" $Folder -Force } }
    [IO.File]::WriteAllText("$Folder\bin\data-folder.txt", $Data, (New-Object Text.UTF8Encoding $false))
}
function Prints($path) { (Get-ChildItem $path -Filter 'sr-ops-center.db*' -File | Sort-Object Name | ForEach-Object { "$($_.Name) $((Get-FileHash -LiteralPath $_.FullName).Hash)" }) -join ' ' }
function Restore-Data($from) {
    if (-not (Test-Path "$from\sr-ops-center.db")) { throw "There is no copy of the data in $from." }
    if ((Prints $from) -eq (Prints $Data)) { return }
    # Nothing is deleted: what is there now moves aside. The copy comes in whole or not at all.
    $coming = "$Data\coming"
    Remove-All $coming
    New-Item -ItemType Directory $coming | Out-Null
    Copy-Item "$from\sr-ops-center.db*" $coming
    $is = @(Get-ChildItem $Data -Filter 'sr-ops-center.db*' -File)
    if ($is.Count) {
        $aside = Join-Path $Data ('set-aside-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
        New-Item -ItemType Directory $aside | Out-Null
        $is | Move-Item -Destination $aside
        Say "The data that was there until now is in $aside"
    }
    Get-ChildItem $coming -File | Move-Item -Destination $Data
    Remove-All $coming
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
    try {
        if (-not (Test-Path "$Data\sr-ops-center.db") -and -not (Test-Path $mark)) { throw "There is no data in $Data." }
        Stop-Product
        if (Test-Path $mark) {
            Say 'The last update was interrupted. This one goes on from there.'
            $way = "$(Get-Content $mark -Encoding UTF8 | Select-Object -First 1)".Trim()
            if ($way) { Restore-Data $way }
        }
        New-Item -ItemType Directory $copy | Out-Null
        Copy-Item "$Data\sr-ops-center.db*" $copy
        if (-not (Test-Path $mark)) {
            # Beside the programs, where only administrators can write: it may have to run again.
            Remove-All $before
            New-Item -ItemType Directory $back | Out-Null
            foreach ($d in 'bin', 'site', 'version.txt', 'uninstall.ps1') { if (Test-Path "$Folder\$d") { Copy-Item "$Folder\$d" $back -Recurse } }
        }
        Set-Content $mark $copy -Encoding UTF8
    } catch {
        $why = $_
        if (Test-Path $mark) { Fail "Not updated, and SR Ops Center does not run: $why`r`nThe programs of before are in $back. Remove the cause and start this script again." }
        try { Start-Product } catch { Fail "Not updated: $why`r`nThe old version is unchanged, but it does not start: $_" }
        Fail "Not updated, the old version runs on: $why"
    }
    try { Copy-Program $Here; Start-Product; Wait-Answer }
    catch {
        Say "The new version does not work: $_"
        Say 'Going back to the old one...'
        try {
            Stop-Product
            # It names the copy already. Only its time is new, so that a power cut cannot leave it empty.
            (Get-Item $mark).LastWriteTimeUtc = [DateTime]::UtcNow
            Restore-Data $copy
            Copy-Program $back
            # Programs and data belong together again, whether they answer or not.
            Remove-Item $mark
            Start-Product
            Wait-Answer
        } catch {
            Say "Going back did not work either: $_"
            Say "Nothing is lost. The data of before is in $copy, the programs of before are in $back."
            Fail 'Not updated, and SR Ops Center does not run. Remove the cause and start this script again, with this package or the one before.'
        }
        Fail "Not updated. Version $old runs again with its data of before. The copy stays in $copy"
    }
    Remove-Item $mark
    # Three copies are kept.
    Get-ChildItem $Data -Directory -Filter 'before-*' | Sort-Object CreationTime -Descending | Select-Object -Skip 3 | Remove-Item -Recurse -Force
    Say "Updated to $new. The data of before is in $copy"
    exit 0
}

$undo = New-Object Collections.Stack
try {
    # The folders come first, each made together with its rights. Nobody else on this server reads the data or changes a program.
    if (New-Folder 'programs' $Folder) { $undo.Push({ Remove-All $Folder }) }
    if (New-Folder 'data' $Data) { $undo.Push({ Remove-All $Data }) }
    Copy-Program $Here
    New-Item -ItemType Directory -Force "$Data\log" | Out-Null
    if (Test-Path "$Data\sr-ops-center.db") {
        $copy = Join-Path $Data ("before-$new-" + (Get-Date -Format 'yyyyMMdd-HHmmss'))
        New-Item -ItemType Directory $copy | Out-Null
        Copy-Item "$Data\sr-ops-center.db*" $copy
        Say "The data of an earlier installation is used. A copy of it is in $copy"
    }

    # The service has an account that exists only for it.
    New-Service -Name $Service -DisplayName $Site -StartupType Automatic -BinaryPathName ('"{0}\bin\sr-ops-service.exe" service' -f $Folder) -Description 'Watches devices, opens incidents and runs the timed work of SR Ops Center.' | Out-Null
    $undo.Push({ Stop-Service $Service -ErrorAction SilentlyContinue; Run sc.exe delete $Service | Out-Null })
    Run sc.exe config $Service start= delayed-auto obj= "NT SERVICE\$Service" | Out-Null
    Run sc.exe failure $Service reset= 86400 actions= restart/5000/restart/30000/restart/60000 | Out-Null
    Run sc.exe failureflag $Service 1 | Out-Null

    Run $appcmd add apppool "/name:$Site" /managedRuntimeVersion: /processModel.identityType:ApplicationPoolIdentity | Out-Null
    $undo.Push({ Run $appcmd delete apppool $Site | Out-Null })

    # The rights were given by number. Now that the accounts are there, Windows says the same numbers itself.
    foreach ($a in @("NT SERVICE\$Service", $ServiceSid), @("IIS AppPool\$Site", $PoolSid)) {
        # IIS takes some seconds until Windows knows the account of a new pool.
        $until = (Get-Date).AddSeconds(60)
        while ($true) {
            try { $sid = (New-Object Security.Principal.NTAccount $a[0]).Translate([Security.Principal.SecurityIdentifier]).Value; break }
            catch { if ((Get-Date) -gt $until) { throw "Windows does not know the account $($a[0]): $($_.Exception.Message)" }; Start-Sleep 1 }
        }
        if ($sid -ne $a[1]) { throw "The account $($a[0]) has the number $sid, expected was $($a[1])." }
    }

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
    try { Stop-Product } catch { Say "  $_" }
    while ($undo.Count) { try { & $undo.Pop() } catch { Say "  left over: $_" } }
    Fail "Not installed. What the programs wrote is in $env:TEMP\sr-ops-log"
}
Say ''
Say "SR Ops Center $new is installed."
Say "  Address:     http://$($env:COMPUTERNAME.ToLower()):$Port$(if ($HostName) { "  and  https://$HostName" })"
# There is one as long as nobody has finished the setup, also after an installation that was interrupted.
$ErrorActionPreference = 'Continue' # its words on the error output are an answer here
$key = & "$Folder\bin\sr-ops-service.exe" setup-code 2>$null
if ($LASTEXITCODE -eq 0) {
    Say '  Setup code:  (shown once, valid for 7 days)'
    Say "               $key"
    Say 'Open the address, choose "I have the setup code or the emergency key" and type the code.'
} else { Say "The data in $Data was there already and is used again." }
