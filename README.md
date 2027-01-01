# SR Ops Center

One dashboard for an IT department: monitoring, incidents and risks on one base, with pages made for a TV on the wall.
It takes the place of two separate dashboards, [kuma-dash](https://github.com/vzeturn/kuma-dash) and
[grc-dashboard](https://github.com/vzeturn/grc-dashboard). Rust, SQLite, no internet needed.

**There is a release to try.** A run of 24 hours with 500 devices and a real ServiceNow are still to come. [Download](https://github.com/vzeturn/sr-ops-center/releases) · [Cài đặt](docs/INSTALL.vi.md) · [Installation](docs/INSTALL.md)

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
| Devices read with an account that only reads: UniFi, MikroTik, TP-Link Omada, Cisco Meraki, Home Assistant; by SNMP 1, 2c and 3 printers, UPS, storage, switches and the own tables of Cisco, HP, FortiGate, Aruba Instant, Ruckus, Synology, QNAP and APC | works; proven against simulators, not yet on a real device of any maker |
| Maintenance planned ahead for many devices, a pause for one, an own pace of asking for the few that need it | works |
| A map of the network that shows where a loss begins and what it takes with it | works |
| Plan of buildings, floors, rooms and racks with the place of each device, published as versions, with the live state for it | server side works; the drawing and the editor are still to come |
| Devices by hand, from Excel or CSV, from Uptime Kuma | works |
| Find devices in a range of the own network and take in the ticked ones | new, tried in tests only |
| Incidents from faults and by hand, four levels with limits, handed to a person, with steps and solutions; a list for Excel by month | works |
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
[Cài đặt](docs/INSTALL.vi.md) · [Installation](docs/INSTALL.md) · [Architecture](docs/ARCHITECTURE.md) · [How a module is made](docs/MODULES.md) · [Test cases](docs/TEST-CASES.md) · [Beside the leading products](docs/LEADERS.md) ·
[Decisions](docs/adr)

## Licence
None has been chosen yet: the source can be read, all rights are reserved.
