//! The PowerShell lines a person copies. They only read, and write a CSV file.

/// Members of the groups with high rights, found by SID, as "Well-known security identifiers" of Microsoft names them.
/// Put own group names into `$own`. A group without members gets a line of its own, so that "empty" is not taken for
/// "not asked"; an error stops the script before a file is written.
pub const MEMBERS: &str = r#"$ErrorActionPreference = 'Stop'
$own = @()   # own groups with high rights, for example 'IT-Admins'
$d = (Get-ADDomain).DomainSID.Value
$f = (Get-ADForest).RootDomain
$r = (Get-ADDomain -Server $f).DomainSID.Value
$here = (Get-ADDomain).DNSRoot
$ask = @("$d-512", 'S-1-5-32-544', 'S-1-5-32-548', 'S-1-5-32-549', 'S-1-5-32-550', 'S-1-5-32-551' | ForEach-Object { ,@($_, $here) })
$ask += ,@("$r-519", $f); $ask += ,@("$r-518", $f)
$ask += @($own | ForEach-Object { ,@($_, $here) })
$rows = foreach ($a in $ask) {
  $g = Get-ADGroup -Identity $a[0] -Server $a[1]
  $m = @(Get-ADGroupMember -Identity $g -Server $a[1] -Recursive)
  if (-not $m) { [pscustomobject]@{ group = $g.Name; account = ''; name = ''; enabled = ''; 'last sign-in' = '' } }
  foreach ($x in $m) {
    $u = Get-ADObject -Identity $x.distinguishedName -Server $x.distinguishedName.Substring($x.distinguishedName.IndexOf(',DC=') + 4).Replace(',DC=', '.') -Properties sAMAccountName, displayName, userAccountControl, lastLogonTimestamp
    [pscustomobject]@{
      group = $g.Name; account = if ($u.sAMAccountName) { $u.sAMAccountName } else { "$($x.SID)" }; name = $u.displayName
      enabled = if ($null -eq $u.userAccountControl) { '' } else { -not ($u.userAccountControl -band 2) }
      'last sign-in' = if ($u.lastLogonTimestamp) { [DateTime]::FromFileTime($u.lastLogonTimestamp).ToString('yyyy-MM-dd') } else { '' }
    }
  }
}
$rows | Export-Csv -NoTypeInformation -Encoding UTF8 .\high-rights.csv"#;

/// What Windows Update says is missing ("IsInstalled=0"), for this machine or the names in `$names`. A machine that does
/// not answer gets a line with nothing in it: "not known".
pub const PATCHES: &str = r#"$names = @($env:COMPUTERNAME)   # or: Get-Content .\machines.txt
$rows = foreach ($c in $names) {
  $row = [ordered]@{ machine = $c; patched = ''; missing = ''; cves = ''; looked = (Get-Date -Format 'yyyy-MM-dd') }
  try {
    $here = $c -eq $env:COMPUTERNAME
    $type = if ($here) { [type]::GetTypeFromProgID('Microsoft.Update.Session') } else { [type]::GetTypeFromProgID('Microsoft.Update.Session', $c, $true) }
    $found = [activator]::CreateInstance($type).CreateUpdateSearcher().Search('IsInstalled=0 and IsHidden=0')
    $important = @($found.Updates | Where-Object { $_.MsrcSeverity -in 'Critical', 'Important' })
    $row.missing = $important.Count
    $row.cves = @($important | ForEach-Object { $_.CveIDs } | Sort-Object -Unique) -join ' '
    $last = if ($here) { Get-HotFix } else { Get-HotFix -ComputerName $c }
    $last = $last | Where-Object InstalledOn | Sort-Object InstalledOn -Descending | Select-Object -First 1
    if ($last) { $row.patched = $last.InstalledOn.ToString('yyyy-MM-dd') }
  } catch { Write-Warning "${c}: $_" }
  [pscustomobject]$row
}
$rows | Export-Csv -NoTypeInformation -Encoding UTF8 .\patches.csv"#;
