# SR Ops Center

One dashboard for an IT department: monitoring, incidents and risks on one base, with pages made for a TV on the wall.
It takes the place of two separate dashboards, [kuma-dash](https://github.com/vzeturn/kuma-dash) and
[grc-dashboard](https://github.com/vzeturn/grc-dashboard). Rust, SQLite, no internet needed.

**There is a release to try.** It ran for 29 hours with 500 made-up devices (an earlier build). Real devices of each maker and a real ServiceNow are still to come. [Download](https://github.com/vzeturn/sr-ops-center/releases) · [Cài đặt](docs/INSTALL.vi.md) · [Installation](docs/INSTALL.md)

![The six wall pages with example data](docs/pictures/wall.png)

*Photographed from the running program. All names and figures are invented.*

![The first working page with example data](docs/pictures/desk-overview.png)

## What works
| Part | State |
|---|---|
| Sign-in with the Windows account; roles for reading, working and administering; an emergency key | works |
| Wall pages for a TV: infrastructure, connections, stability, incidents, risks, today. Every TV has an address of its own that only reads | works |
| Monitoring by ping, by port and by web page, faults grouped by the device in front, availability by month | works |
| Checks of services: web page with expected status and text, port, DNS name, certificate with the days left; a failed one opens an incident and is alerted | works; proven against stand-ins on this computer |
| Trends of an hour, a day, a week or a month against the time before, by building, area and device; incidents and risks month by month | works |
| Devices read with an account that only reads: UniFi, MikroTik, TP-Link Omada, Cisco Meraki, Home Assistant, servers by iLO and iDRAC (Redfish), VMware hosts with their machines; by SNMP 1, 2c and 3 printers, UPS, storage, switches and the own tables of Cisco, HP, FortiGate, Aruba Instant, Ruckus, Synology, QNAP and APC | works; proven against simulators, not yet on a real device of any maker |
| Maintenance planned ahead for many devices, a pause for one, an own pace of asking for the few that need it | works |
| A map of the network that shows where a loss begins and what it takes with it | works |
| Map of buildings, floors, rooms and racks with the live state of every device in its place, virtual machines in their server, and the way from the whole site to the fault; the same map on a TV, which goes to the place of an alarm by itself and says what to do | works |
| Plan editor: buildings, floors, rooms and their layout, racks with the units of each device, a list of all devices (also by CSV) to put on the map or take off it; draft, undo, versions | works; see [the use test](docs/USE-TEST.md) |
| What plain answers tell of a device that gives nothing else: lost packets, delay, drops in a day and a week, what goes down together with it | works |
| Devices by hand, from Excel or CSV, from Uptime Kuma | works |
| The whole infrastructure from one Excel workbook (page "Nhập hạ tầng"): a trial names every error by sheet, row and column; then it is written in one go, with a copy before and a way back; a second import makes no doubles | works |
| Ask exactly the addresses of a pasted list and take in the ticked devices; looks through whole ranges are off as installed | new, tried in tests only |
| Incidents from faults and by hand, four levels with limits, handed to a person, with steps and solutions; a list for Excel by month | works |
| History of every device: day, week, month and year, with a forecast of when a volume is full or a battery worn | works |
| Messages that devices send by themselves (syslog), with rules for what becomes an incident | works; proven against simulators |
| Register of suppliers, contracts, licences and software; tests of restoring with person, day and result; what runs out is told ahead | works |
| Events of Windows Event Log and of SR Vigil under the same rules: failed and locked sign-ins, new accounts, new members of groups with high rights, cleared log, new service; off as installed | new, tried with sample events only |
| Who holds high rights, from a list of Active Directory, reviewed every quarter; a closed review is proof for a risk control | new, tried with made-up lists only |
| Which devices lack important updates, critical ones first, from a list taken in | new, tried with made-up lists only |
| Calendar of changes with approval, rotation of people on duty, and alerts that go to the one on duty | works |
| Risk register with actions, controls, evidence and proposals; Excel in and out | works |
| Data of kuma-dash and grc-dashboard taken over, looked at first | works, from the command line |
| Alerts by e-mail, Microsoft Teams, Telegram and webhook, told once and after a wait; each way for its levels and buildings | works |
| Tickets in ServiceNow: one for each incident, made by itself or by a button, with state and assignee shown here | works; proven against a stand-in, not yet against a real ServiceNow |
| Demo data, switched on in the settings: two buildings whose devices fail and come back all the time, in a file of their own; marked DEMO on every page and TV | works |
| A page for auditors: who may do what, what leaves the server, what is kept | works |
| Name and logo of the organisation on every page | works |
| A copy of the data every night, a second one on another machine, and the way back | works |
| Installer for Windows Server 2022 and 2025 with IIS: install, update with a way back, remove | works, no signed package yet |

Every page starts in English. Vietnamese can be chosen for each person, TV screen and alert.

## Try it
Built and tested with Rust 1.100. This makes example data, without network, and shows it on port 3274:

    DEMO_NAMES=1 cargo run --release -p sr-ops-web --example demo -- demo-data fault     # leave it running
    SR_OPS_DATA=demo-data cargo run --release -p sr-ops-service -- screen add TV en
    SR_OPS_DATA=demo-data cargo run --release -p sr-ops-web

Open `http://127.0.0.1:3274` with the `/tv/...` address that the second command showed.

Tests: `cargo test --workspace`

## Documents
[Cài đặt](docs/INSTALL.vi.md) · [Installation](docs/INSTALL.md) · [Architecture](docs/ARCHITECTURE.md) · [How a module is made](docs/MODULES.md) · [Your devices](docs/DEVICES.md) · [Thiết bị](docs/DEVICES.vi.md) · [Test cases](docs/TEST-CASES.md) · [Use test](docs/USE-TEST.md) · [Beside the leading products](docs/LEADERS.md) ·
[Decisions](docs/adr)

## Licence
None has been chosen yet: the source can be read, all rights are reserved.
