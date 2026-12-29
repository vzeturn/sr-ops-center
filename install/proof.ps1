<#
Walks the installer on a throw-away Windows Server with IIS, beside another site that must not notice anything.
  .\proof.ps1 -Package FOLDER -Module FOLDER     the unpacked zip, and a folder with dotnet-hosting-...-win.exe
Not for a server that is in use: it installs and removes the product several times.
#>
param([Parameter(Mandatory)][string]$Package, [Parameter(Mandatory)][string]$Module)
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Import-Module WebAdministration
$script:bad = 0
$u = 'http://localhost:3274'
$data = "$env:ProgramData\SR Ops Center"
$bin = "$env:ProgramFiles\SR Ops Center\bin"

function Check($name, $ok, $seen) { if ($ok) { "ok    $name  [$seen]" } else { $script:bad++; "FAIL  $name  [$seen]" } }
function Install {
    $script:out = (& powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$Package\install.ps1" @args 2>&1 | Out-String)
    $script:code = $LASTEXITCODE
    Write-Host ($script:out -replace '(?m)^\s+[A-Z0-9]{4}(-[A-Z0-9]{4})+\s*$', '               (code)')
}
function Ask($path, $more = @{}) {
    try { $r = Invoke-WebRequest -UseBasicParsing "$u$path" -TimeoutSec 20 @more; [pscustomobject]@{ Code = [int]$r.StatusCode; Body = [string]$r.Content; Head = $r.Headers } }
    catch {
        $a = $_.Exception.Response
        if (-not $a) { return [pscustomobject]@{ Code = 0; Body = $_.Exception.Message; Head = @{} } }
        $h = @{}; foreach ($k in $a.Headers.AllKeys) { $h[$k] = $a.Headers[$k] }
        $body = (New-Object IO.StreamReader $a.GetResponseStream()).ReadToEnd()
        [pscustomobject]@{ Code = [int]$a.StatusCode; Body = $body; Head = $h }
    }
}
$signed = @{ UseDefaultCredentials = $true }
function Send($path, $body) { Ask $path ($signed + @{ Method = 'Post'; Body = $body; ContentType = 'application/x-www-form-urlencoded'; Headers = @{ Origin = $u; 'x-desk' = '1' } }) }
function Other { (Get-CimInstance Win32_Process -Filter "Name='w3wp.exe'" | Where-Object CommandLine -like '*"other"*').ProcessId -join ',' }
function Rights($path) { (Get-Acl $path).Access | ForEach-Object { "$($_.IdentityReference)=$($_.FileSystemRights -replace ', Synchronize')" } }
# As if an ordinary user of this server had made the folder: it belongs to them and they may do everything in it.
function Give($path) {
    New-Item -ItemType Directory -Force $path | Out-Null
    icacls.exe $path /grant 'stranger:(OI)(CI)F' | Out-Null
    icacls.exe $path /setowner stranger | Out-Null
    if ((Get-Acl $path).Owner -notlike '*\stranger') { throw "$path does not belong to the other user" }
}
function Listening($port) { [bool](Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue) }

# The site that must not notice anything
New-Item -ItemType Directory -Force C:\other | Out-Null
Set-Content C:\other\index.html 'other site'
New-WebAppPool other | Out-Null
New-Website -Name other -Port 8081 -PhysicalPath C:\other -ApplicationPool other | Out-Null
Invoke-WebRequest -UseBasicParsing http://localhost:8081/ | Out-Null
$other = Other
$iis = (Get-CimInstance Win32_Service -Filter "Name='W3SVC'").ProcessId
Set-Content C:\other\stop.txt 'no'
$watch = Start-Job {
    $bad = 0; $all = 0; $why = @{}
    while ((Get-Content C:\other\stop.txt) -ne 'yes') {
        $all++
        try { Invoke-WebRequest -UseBasicParsing -TimeoutSec 10 http://localhost:8081/ | Out-Null } catch { $bad++; $why["$($_.Exception.Message)"] = 1 }
        Start-Sleep -Milliseconds 100
    }
    "$bad of $all failed $($why.Keys -join '; ')"
}

'== What is missing is named, nothing is changed'
$had = [bool](Get-WebGlobalModule | Where-Object Name -eq AspNetCoreModuleV2)
if (-not $had) {
    Install
    Check 'without the module: refused and named' ($code -eq 1 -and $out -like '*ASP.NET Core Module*' -and $out -like '*Nothing was changed*') $code
}
Copy-Item "$Module\dotnet-hosting-*-win.exe" $Package
Install -Port 8081
Check 'a port in use: refused, another one is offered' ($code -eq 1 -and $out -like '*8081 is used by*' -and $out -like '*-Port 3275*') $code
Install -HostName ops.example -Thumbprint 00
Check 'a certificate that is not there: refused' ($code -eq 1 -and $out -like '*certificate*') $code
Install -Check
Check 'only looking: names the steps' ($code -eq 0 -and $out -like '*Only looked*') $code
net.exe user stranger "Aa1!$([guid]::NewGuid().ToString('N').Substring(0, 10))" /add | Out-Null # longer than 14 and it asks back
Give $data
Set-Content "$data\sr-ops-center.db" 'planted'
Install
Check 'a data folder that a user filled before: refused, the user is named' ($code -eq 1 -and $out -like '*not of this product*' -and $out -like '*stranger*' -and $out -like '*Nothing was changed*') $code
Remove-Item $data -Recurse -Force
Give C:\planted
Install -Folder 'C:\planted\SR Ops'
Check 'programs in a folder that a user can exchange: refused' ($code -eq 1 -and $out -like '*can replace what is in C:\planted*') $code
New-Item -ItemType Junction -Path $data -Target C:\planted | Out-Null
Install
Check 'a link in the place of the data: refused' ($code -eq 1 -and $out -like '*is a link*') $code
[IO.Directory]::Delete($data)
New-Item -ItemType Directory C:\shared | Out-Null
Set-Content C:\shared\letter.txt 'of somebody'
$rights = Rights C:\shared
Install -Data C:\shared
Check 'a folder in use for something else: refused, its rights stay' ($code -eq 1 -and ((Rights C:\shared) -join '; ') -eq ($rights -join '; ')) $code
Install -Data 'C:\'
Check 'a whole drive: refused' ($code -eq 1 -and $out -like '*not a whole drive*') $code
Check 'nothing was changed so far' (-not (Test-Path $data) -and -not (Test-Path $bin) -and -not (Get-Website 'SR Ops Center') -and -not (Get-Service SROpsCenter -ErrorAction SilentlyContinue)) ''

'== Install'
# An empty folder that a user made before is taken away and made anew.
Give $data
$clock = [Diagnostics.Stopwatch]::StartNew()
Install
Check 'installed, the setup code is shown' ($code -eq 0 -and $out -match '(?m)^\s+([A-Z0-9]{4}(-[A-Z0-9]{4})+)\s*$') "$code, $([int]$clock.Elapsed.TotalSeconds) s"
# The module of Microsoft goes into the list all sites share, and IIS then gives every site a new process. Everything after that may not.
$after = Other
if (-not $had) { "      the module of Microsoft was new: process of the other site $other -> $after" }
else { Check 'the process of the other site is the same' ($after -eq $other) "$other -> $after" }
if ($code -ne 0) { Get-ChildItem "$env:TEMP\sr-ops-log" -ErrorAction SilentlyContinue | ForEach-Object { "-- $($_.Name)"; Get-Content $_.FullName -Tail 40 }; exit 1 }
$setup = if ($out -match '(?m)^\s+([A-Z0-9]{4}(-[A-Z0-9]{4})+)\s*$') { $Matches[1] } else { '' }
$s = Get-CimInstance Win32_Service -Filter "Name='SROpsCenter'"
Check 'the service runs with its own account' ($s.State -eq 'Running' -and $s.StartName -eq 'NT SERVICE\SROpsCenter') "$($s.State) $($s.StartName)"
$acl = Rights $data
Check 'four accounts may open the data, nobody else' ($acl.Count -eq 4 -and -not ($acl -match 'Users|Everyone|Authenticated|stranger') -and (Get-Acl $data).Owner -like '*Administrators') "$((Get-Acl $data).Owner): $($acl -join '; ')"
$acl = Rights (Split-Path $bin)
Check 'only administrators change the programs' (@($acl -match 'FullControl|Modify|Write').Count -eq 2) ($acl -join '; ')

'== Sign-in'
$a = Ask '/'
Check 'without sign-in: Windows is asked' ($a.Code -eq 401 -and "$($a.Head['WWW-Authenticate'])" -match 'Negotiate|NTLM') "$($a.Code) $($a.Head['WWW-Authenticate'])"
$a = Ask '/' ($signed)
Check 'an administrator of the server comes in for the setup' ($a.Code -eq 200) $a.Code
$a = Ask '/' @{ Headers = @{ 'MS-ASPNETCORE-WINAUTHTOKEN' = '1234'; 'X-Forwarded-For' = '10.0.0.1' } }
Check 'a made-up user header gives nothing' ($a.Code -eq 401) $a.Code
$app = Get-NetTCPConnection -State Listen | Where-Object { $_.OwningProcess -in (Get-Process sr-ops-web).Id }
Check 'the program itself listens on this computer only' ($app -and -not ($app | Where-Object LocalAddress -ne '127.0.0.1')) "$($app.LocalAddress -join ','):$($app.LocalPort -join ',')"
$a = try { [int](Invoke-WebRequest -UseBasicParsing "http://127.0.0.1:$($app[0].LocalPort)/").StatusCode } catch { [int]$_.Exception.Response.StatusCode }
Check 'going round IIS is refused' ($a -eq 400) $a
$a = Ask '/enter' @{ Method = 'Post'; Body = "key=$setup"; SessionVariable = 'global:s'; Headers = @{ Origin = $u; 'x-desk' = '1' } }
Check 'the setup code opens the door without Windows' ($a.Code -eq 200) $a.Code
$a = Ask '/base/setup' @{ WebSession = $global:s }
Check 'and shows the setup' ($a.Code -eq 200) $a.Code
$me = "$env:COMPUTERNAME\$env:USERNAME"
$a = Send '/base/role-give' "name=$([uri]::EscapeDataString('no-such-account-here'))&role=3"
Check 'an account Windows does not know is refused' ($a.Code -eq 422) "$($a.Code) $($a.Body)"
$a = Send '/base/role-give' "name=$([uri]::EscapeDataString($me))&role=3"
Check 'a role is given to an account of Windows' ($a.Code -eq 200) "$($a.Code) $($a.Body)"
$a = Ask '/base/access' ($signed)
Check 'its name stands on the page' ($a.Body -like "*$env:USERNAME*") $a.Code
$group = (New-Object Security.Principal.SecurityIdentifier 'S-1-5-32-545').Translate([Security.Principal.NTAccount]).Value
$a = Send '/base/role-give' "name=$([uri]::EscapeDataString($group))&role=1"
Check 'a role is given to a group of Windows' ($a.Code -eq 200) "$group $($a.Code)"

'== Watching'
foreach ($d in 'name=here&address=127.0.0.1&site=A&zone=Rack', 'name=gone&address=192.0.2.1&site=A&zone=Rack') { $a = Send '/base/device-save' $d; Check 'a device is added' ($a.Code -eq 200) "$($a.Code) $($a.Body)" }
$tv = ((& "$bin\sr-ops-service.exe" screen add TV en | Out-String) -replace '(?s).*(/tv/\S+).*', '$1').Trim()
$a = Ask $tv
Check 'the page of a TV opens without sign-in' ($a.Code -eq 200) $a.Code
Check 'a wrong TV address does not ask for a sign-in' ((Ask '/tv/aaaa-aaaa-aaaa').Code -in 200, 404 -and (Ask '/tv/aaaa-aaaa-aaaa/data').Code -eq 410) (Ask '/tv/aaaa-aaaa-aaaa/data').Code
$seen = ''
foreach ($i in 1..60) { $seen = (Ask "$tv/data").Body; if ($seen -match '"all":2\b' -and $seen -match '"up":1\b') { break }; Start-Sleep 3 }
Check 'the service pings: one device answers, one does not' ($seen -match '"all":2\b' -and $seen -match '"up":1\b') ([regex]::Match($seen, '"up":\d+').Value + " after $($i * 3) s")
$a = Ask '/' ($signed)
Set-Content first-page.html $a.Body

'== Falling over'
Stop-Process -Name sr-ops-service -Force
Start-Sleep 9
Check 'a killed service is started again by Windows' ((Get-Service SROpsCenter).Status -eq 'Running') (Get-Service SROpsCenter).Status
Stop-Process -Name sr-ops-web -Force
Start-Sleep 1
$a = Ask '/' ($signed)
Check 'a killed web program is started again by IIS' ($a.Code -eq 200) $a.Code

'== Update'
$next = "$Package-next"
Copy-Item $Package $next -Recurse
Copy-Item $Package "$Package-kept" -Recurse
Set-Content "$next\version.txt" '99.1.0'
$keep = $Package
$Package = $next
Install
Check 'updated' ($code -eq 0 -and $out -like '*Updated to 99.1.0*') $code
$a = Ask '/base/devices' ($signed)
Check 'roles and devices are still there' ($a.Code -eq 200 -and $a.Body -like '*192.0.2.1*') $a.Code
Set-Content "$next\version.txt" '99.2.0'
Set-Content "$next\bin\sr-ops-web.exe" 'not a program'
Install
Check 'a version that does not start: back to the one before' ($code -eq 1 -and $out -like '*Version 99.1.0 runs again*') $code
$a = Ask '/base/devices' ($signed)
Check 'and it works with its data' ($a.Code -eq 200 -and $a.Body -like '*192.0.2.1*' -and (Get-Content "$env:ProgramFiles\SR Ops Center\version.txt") -eq '99.1.0') $a.Code

# A service that spoils the data and then crashes again and again, with a file that only this version has.
Copy-Item "$keep-kept\*" $next -Recurse -Force
Set-Content "$next\version.txt" '99.3.0'
Set-Content "$next\bin\only-new.txt" 'x'
Remove-Item "$next\bin\sr-ops-service.exe"
Add-Type -OutputType ConsoleApplication -OutputAssembly "$next\bin\sr-ops-service.exe" -ReferencedAssemblies System.ServiceProcess -TypeDefinition @'
using System; using System.Diagnostics; using System.IO; using System.ServiceProcess; using System.Threading;
class Crash : ServiceBase {
    protected override void OnStart(string[] args) { new Thread(Spoil).Start(); }
    static void Spoil() {
        string data = File.ReadAllLines(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "data-folder.txt"))[0].Trim();
        File.AppendAllText(Path.Combine(data, "log\\crash.txt"), "x");
        using (var f = new FileStream(Path.Combine(data, "sr-ops-center.db"), FileMode.Open, FileAccess.Write, FileShare.ReadWrite)) { f.Write(new byte[8192], 0, 8192); }
        Thread.Sleep(1500);
        Process.GetCurrentProcess().Kill();
    }
    static void Main() { ServiceBase.Run(new Crash()); }
}
'@
Install
$crashed = if (Test-Path "$data\log\crash.txt") { (Get-Item "$data\log\crash.txt").Length } else { 0 }
Check 'a version whose service crashes after changing the data: back to the one before' ($code -eq 1 -and $crashed -gt 0 -and $out -like '*Version 99.1.0 runs again*') "$code, crashed $crashed times"
$a = Ask '/base/devices' ($signed)
Check 'with the data of before' ($a.Code -eq 200 -and $a.Body -like '*192.0.2.1*') $a.Code
Check 'and without the files of the other version' (-not (Test-Path "$bin\only-new.txt")) ''
$mode = Get-CimInstance Win32_Service -Filter "Name='SROpsCenter'"
Check 'the service starts by itself again' ($mode.StartMode -eq 'Auto' -and $mode.State -eq 'Running') "$($mode.StartMode) $($mode.State)"

# As if the server had gone down in the middle of the last step.
Stop-Service SROpsCenter
Stop-WebAppPool 'SR Ops Center'
Start-Sleep 5
$mark = "$(Split-Path $bin)\before\not-finished.txt"
$good = (Get-ChildItem $data -Directory -Filter 'before-99.3.0-*' | Select-Object -Last 1).FullName
sc.exe config SROpsCenter start= disabled | Out-Null
Remove-Item $bin -Recurse -Force
Remove-Item "$data\sr-ops-center.db*"
Set-Content $mark $good -Encoding UTF8
$Package = "$keep-kept"
Set-Content "$Package\version.txt" '99.4.0'
Install
Check 'an interrupted update goes on' ($code -eq 0 -and $out -like '*Update 99.1.0 to 99.4.0*' -and $out -like '*Updated to 99.4.0*') $code
$a = Ask '/base/devices' ($signed)
Check 'and has the data' ($a.Code -eq 200 -and $a.Body -like '*192.0.2.1*') $a.Code
Check 'and nothing says that it is unfinished' (-not (Test-Path $mark)) ''

# As if a person had repaired it and people had worked on, while the mark was left behind.
Set-Content $mark $good -Encoding UTF8
$a = Send '/base/device-save' 'name=later&address=192.0.2.77&site=A&zone=Rack'
Install
$a = Ask '/base/devices' ($signed)
Check 'work since an interrupted update: the script asks and changes nothing' ($code -eq 1 -and $out -like '*Your decision*' -and $out -like '*Nothing was changed*' -and $a.Body -like '*192.0.2.77*') "$code $($a.Code)"
# The same with everything switched off again: the data is newer than the mark.
Stop-Service SROpsCenter
Stop-WebAppPool 'SR Ops Center'
sc.exe config SROpsCenter start= disabled | Out-Null
Start-Sleep 5
(Get-Item $mark).LastWriteTimeUtc = (Get-Item "$data\sr-ops-center.db").LastWriteTimeUtc.AddMinutes(-1)
Install
Check 'and also when it is switched off' ($code -eq 1 -and $out -like '*Your decision*') $code
Install -Continue
$a = Ask '/base/devices' ($signed)
Check 'going on because the person says so: the data of before the update' ($code -eq 0 -and $a.Body -like '*192.0.2.1*' -and $a.Body -notlike '*192.0.2.77*') "$code $($a.Code)"
$aside = @(Get-ChildItem $data -Directory -Filter 'set-aside-*' | Where-Object { (Get-Content "$($_.FullName)\sr-ops-center.db*" -Raw) -match '192\.0\.2\.77' })
Check 'and the newer data is set aside' ($aside.Count -eq 1) "$($aside.Name)"
$a = Send '/base/device-save' 'name=later&address=192.0.2.77&site=A&zone=Rack'
Install
$a = Ask '/base/devices' ($signed)
Check 'without the mark: an ordinary update that keeps the work' ($code -eq 0 -and $a.Body -like '*192.0.2.77*') "$code $($a.Code)"
$Package = $keep

'== Copies and alerts'
$service = "$bin\sr-ops-service.exe"
foreach ($i in 1..20) { $nightly = @(Get-ChildItem "$data\copies" -Filter '*.db' -ErrorAction SilentlyContinue); if ($nightly) { break }; Start-Sleep 3 }
Check 'the service makes the first copy of the data by itself' ($nightly.Count -ge 1) "$($nightly.Name)"
$said = '(answers|l\u1eddi) 40\d'
# The site keeps the address for its own account, the service has to read it with another one. The other site answers 404 or 405.
$a = Send '/alert/save' 'id=0&kind=webhook&lang=en&name=Duty&url=http%3A%2F%2Flocalhost%3A8081%2Fhook-secret&token='
Check 'a way to alert is added' ($a.Code -eq 200) $a.Code
foreach ($i in 1..15) { $a = Ask '/alert/ways' ($signed); if ($a.Body -match $said) { break }; Start-Sleep 2 }
Check 'the service reads what the site has sealed and sends' ($a.Body -match $said) "after $($i * 2) s"
$copy = (& $service copy | Select-Object -Last 1)
$plain = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($copy))
Check 'a copy by hand; the address of the webhook does not stand in it' ($plain.Contains('Duty') -and -not $plain.Contains('hook-secret')) $copy
$a = Send '/base/device-save' 'name=tomorrow&address=192.0.2.88&site=A&zone=Rack'
$text = & $service back $copy | Out-String
$done = $LASTEXITCODE
Restart-Service SROpsCenter
$a = Ask '/base/devices' ($signed)
Check 'back to that copy while the site is open' ($done -eq 0 -and $a.Code -eq 200 -and $a.Body -like '*192.0.2.77*' -and $a.Body -notlike '*192.0.2.88*') "$done $($a.Code)"
$was = [regex]::Match($text, '(?m)^What was there before: (.+?)\s*$').Groups[1].Value
Check 'and what was there is kept' ($was -and (Test-Path $was) -and [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($was)).Contains('192.0.2.88')) $was
Set-Content "$env:TEMP\strange.db" 'no database'
# Through cmd: PowerShell 5.1 would take the words of the program on the error output for a fault of this script.
cmd /c "`"$service`" back `"$env:TEMP\strange.db`" 2>nul" | Out-Null
$done = $LASTEXITCODE
$a = Ask '/base/devices' ($signed)
Check 'a strange file changes nothing' ($done -ne 0 -and $a.Body -like '*192.0.2.77*') "$done $($a.Code)"
Stop-Service SROpsCenter
Stop-WebAppPool 'SR Ops Center'
Start-Sleep 10
$db = "$data\sr-ops-center.db"
Remove-Item "$db-wal", "$db-shm" -ErrorAction SilentlyContinue
$bytes = [IO.File]::ReadAllBytes($db)
for ($i = [int]($bytes.Length * 0.4); $i -lt $bytes.Length; $i++) { $bytes[$i] = 255 }
[IO.File]::WriteAllBytes($db, $bytes)
$text = cmd /c "`"$service`" back `"$copy`" 2>&1" | Out-String
$done = $LASTEXITCODE
Start-WebAppPool 'SR Ops Center'
Start-Service SROpsCenter
$a = Ask '/base/devices' ($signed)
Check 'back to a copy when the data is damaged, and the damaged file is kept' ($done -eq 0 -and $a.Code -eq 200 -and $a.Body -like '*192.0.2.77*' -and $text -like '*damaged.db*') "$done $($a.Code) $text"

'== Ports and web pages'
$cert = New-SelfSignedCertificate -DnsName 'proof.example' -CertStoreLocation Cert:\LocalMachine\My
New-WebBinding -Name other -Protocol https -Port 8444
(Get-WebBinding -Name other -Protocol https).AddSslCertificate($cert.Thumbprint, 'My')
$looks = [ordered]@{ 'page' = 'http://localhost:8081/'; 'page-tls' = 'https://localhost:8444/'; 'page-none' = 'http://localhost:8081/not-there'; 'port' = 'tcp://localhost:8081'; 'port-none' = 'tcp://localhost:8099' }
foreach ($n in $looks.Keys) { $a = Send '/base/device-save' "name=look-$n&address=$([uri]::EscapeDataString($looks[$n]))&site=A&zone=Rack" }
Start-Sleep 25
$list = (Ask '/base/devices' ($signed)).Body
$answers = '(Responds in|Ph\u1ea3n h\u1ed3i trong) \d'
foreach ($n in $looks.Keys) {
    $id = [regex]::Match($list, "/base/device/(\d+)`"[^>]*>look-$n<").Groups[1].Value
    $body = [Net.WebUtility]::HtmlDecode((Ask "/base/device/$id" ($signed)).Body)
    $want = @{ 'page-none' = '(error|l\u1ed7i) 404'; 'port-none' = '(takes no connection|kh\u00f4ng nh\u1eadn k\u1ebft n\u1ed1i)' }[$n]
    if (-not $want) { $want = $answers }
    Check "$($looks[$n])" ($id -and $body -match $want) "device $id"
}

'== Remove'
$text = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$env:ProgramFiles\SR Ops Center\uninstall.ps1" 2>&1 | Out-String
Write-Host $text
Check 'removed, the data stays' ($LASTEXITCODE -eq 0 -and -not (Test-Path $bin) -and (Test-Path "$data\sr-ops-center.db") -and -not (Test-Path 'IIS:\Sites\SR Ops Center') -and -not (Test-Path 'IIS:\AppPools\SR Ops Center') -and -not (Get-Service SROpsCenter -ErrorAction SilentlyContinue) -and -not (Listening 3274)) $LASTEXITCODE
Check 'no firewall rule is left' (-not (Get-NetFirewallRule -Name SROpsCenter -ErrorAction SilentlyContinue)) ''
Install
$a = Ask '/base/devices' ($signed)
Check 'installed again: the data of before is used' ($code -eq 0 -and $a.Body -like '*192.0.2.1*') "$code $($a.Code)"
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$env:ProgramFiles\SR Ops Center\uninstall.ps1" | Out-Null
Install -Folder 'C:\SR Ops' -Data 'C:\SR Ops data'
$acl = Rights 'C:\SR Ops'
Check 'another place: only administrators change the programs' ($code -eq 0 -and @($acl -match 'FullControl|Modify|Write').Count -eq 2 -and -not ($acl -match 'Authenticated')) "$code $($acl -join '; ')"
Check 'and it answers' ((Ask '/').Code -eq 401) ''

'== The other site'
Set-Content C:\other\stop.txt 'yes'
$w = Receive-Job $watch -Wait
Check 'no request to the other site failed' ($w -like '0 of *') $w
Check 'IIS was never restarted' ((Get-CimInstance Win32_Service -Filter "Name='W3SVC'").ProcessId -eq $iis) $iis
Check 'update, removal and a second installation leave the process of the other site alone' ((Other) -eq $after) "$after -> $(Other)"
'== Logs of the programs'
Get-ChildItem "$data\log" | ForEach-Object { "-- $($_.Name)"; Get-Content $_.FullName -Tail 30 }
"$($script:bad) checks failed"
exit $script:bad
