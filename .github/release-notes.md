**Everything that release 1 is meant to do is in it. It stays a release to try until what stands under "not tried yet" is done.**

## What it does
One dashboard for an IT department behind IIS, with one sign-in (the Windows account): monitoring by ping, port and web page, planned maintenance, a map of the network, trends, incidents with four levels, risk register with Excel, device connections with accounts that only read, alerts by mail, Teams, Telegram and webhook, tickets in ServiceNow (proven against a stand-in, not yet against a real one), a copy of the data every night, pages for a TV on the wall, a page for auditors, Vietnamese and English. The data of kuma-dash and grc-dashboard can be taken over.

## New in this version
- **Device connections**: an account that only reads, typed once in the page and stored encrypted, shows more than whether a device answers. After one refused sign-in the connection stops and asks a person.
- UniFi, MikroTik, TP-Link Omada, Cisco Meraki: access points, switches, gateways, Wi-Fi clients, ports, internet lines
- SNMP 1, 2c and 3: printers (toner, paper, faults, page counts), UPS (battery, load, minutes left), storage and servers (volumes, processor, memory), switch ports
- What makers say in their own SNMP tables: Cisco, HP, FortiGate, Aruba Instant, Ruckus, Synology, QNAP, APC
- Pages for network and Wi-Fi, and for printers, UPS and other devices; what needs a person stands on the overview

## What was not tried yet
- Device connections on real devices: every maker was tried against a simulator only
- A run of 24 hours with 500 devices
- A real ServiceNow, and Windows Server 2016 and 2019

## Before you install
- Windows Server 2022 or 2025, 64 bit, with IIS. No internet needed on the server.
- **Install outside working hours when the server has no ASP.NET Core Module yet.** The module of Microsoft goes into the list all sites share, and IIS then gives every site a fresh worker process once. No request is lost, but programs that keep sign-ins only in memory ask their users to sign in again. Later updates do not do this.

Steps with pictures: [Tiếng Việt](https://github.com/vzeturn/sr-ops-center/blob/v@VERSION@/docs/INSTALL.vi.md) · [English](https://github.com/vzeturn/sr-ops-center/blob/v@VERSION@/docs/INSTALL.md)

## Back to the version before
If the new version does not start, `install.ps1` brings back the old one with its data. Later, programs of an older version do not open the data of a newer one. Then: run `uninstall.ps1`; in `C:\ProgramData\SR Ops Center` move the files `sr-ops-center.db*` away and copy those from the folder `before-@VERSION@-...` there; install the old version. What was written since the update is not in it.

## Files
| File | What it is |
|---|---|
| `sr-ops-center-@VERSION@-amd64.zip` | The programs, `install.ps1`, `uninstall.ps1` and the licences of the libraries inside |
| `sr-ops-center-@VERSION@-amd64.cdx.json` | Every library inside, with version and licence (CycloneDX) |
| `SHA256SUMS` | Checksums |

Check a file: `Get-FileHash <file>` must show the value in `SHA256SUMS`. Where it was built: `gh attestation verify <file> -R vzeturn/sr-ops-center`. The programs carry no certificate of a publisher yet, so Windows may warn.
