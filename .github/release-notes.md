**A release to try, not the complete release 1.** Install it on a server on which nothing depends on it yet.

## What it does
One dashboard for an IT department behind IIS, with one sign-in (the Windows account): monitoring by ping, incidents, risk register with Excel, pages for a TV on the wall, Vietnamese and English. The data of kuma-dash and grc-dashboard can be taken over.

## What is not in it yet
- **Alerts** by mail, Teams, Telegram or webhook: a fault is seen on the screen only
- Checks of **ports and web pages**; only ping
- Tickets in **ServiceNow**
- **Nightly copies** of the data. An update makes a copy by itself; for one by hand, stop everything first, because a copy of a file in use can be broken. In PowerShell as administrator:

      Stop-Service SROpsCenter; Stop-WebAppPool 'SR Ops Center'; Start-Sleep 30
      Copy-Item "$env:ProgramData\SR Ops Center" D:\copy-of-sr-ops -Recurse
      Start-WebAppPool 'SR Ops Center'; Start-Service SROpsCenter

Known in this version: after a large fault the TV stays red as long as one of its devices has not come back. The next version ends the large fault and shows that device on its own.

## Before you install
- Windows Server 2022 or 2025, 64 bit, with IIS. No internet needed on the server.
- **Install outside working hours when the server has no ASP.NET Core Module yet.** The module of Microsoft goes into the list all sites share, and IIS then gives every site a fresh worker process once. No request is lost, but programs that keep sign-ins only in memory ask their users to sign in again. Later updates do not do this.

Steps with pictures: [Tiếng Việt](https://github.com/vzeturn/sr-ops-center/blob/v@VERSION@/docs/INSTALL.vi.md) · [English](https://github.com/vzeturn/sr-ops-center/blob/v@VERSION@/docs/INSTALL.md)

## Files
| File | What it is |
|---|---|
| `sr-ops-center-@VERSION@-amd64.zip` | The programs, `install.ps1`, `uninstall.ps1` and the licences of the libraries inside |
| `sr-ops-center-@VERSION@-amd64.cdx.json` | Every library inside, with version and licence (CycloneDX) |
| `SHA256SUMS` | Checksums |

Check a file: `Get-FileHash <file>` must show the value in `SHA256SUMS`. Where it was built: `gh attestation verify <file> -R vzeturn/sr-ops-center`. The programs carry no certificate of a publisher yet, so Windows may warn.
