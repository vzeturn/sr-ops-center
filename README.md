# SR Ops Center

One dashboard for an IT department: monitoring, incidents and risks on one base, with pages made for a TV on the wall.
It takes the place of two separate dashboards, [kuma-dash](https://github.com/vzeturn/kuma-dash) and
[grc-dashboard](https://github.com/vzeturn/grc-dashboard). Rust, SQLite, no internet needed.

**There is no release yet.** Until there is one, use the two dashboards above.

![The six wall pages with example data](docs/pictures/wall.png)

*Photographed from the running program. All names and figures are invented.*

## What works on this branch
| Part | State |
|---|---|
| Wall pages for a TV: infrastructure, connections, stability, incidents, risks, today; Vietnamese and English | works |
| Address of its own for every TV: reads only, internal network only, can be withdrawn at once | works |
| Monitoring by ping, faults grouped by the device in front | works |
| An incident for every fault | works, shown on the TV |
| Risk register | tables and TV page; no way to enter risks yet |

## Not there yet
- Sign-in with Windows, roles, and the working pages for devices, incidents, reports and risks
- Alerts by mail and chat, tickets in ServiceNow, Excel import and export
- Import of the data of kuma-dash and grc-dashboard
- Installer for Windows Server with IIS

## Try it
Built and tested with Rust 1.100. This makes example data, without network, and shows it on port 3274:

    cargo run --release -p sr-ops-web --example demo -- demo-data warn     # leave it running
    SR_OPS_DATA=demo-data cargo run --release -p sr-ops-service -- screen add TV en
    SR_OPS_DATA=demo-data cargo run --release -p sr-ops-web

Open `http://127.0.0.1:3274` with the `/tv/...` address that the second command showed.

Tests: `cargo test --workspace`

## Documents
[Architecture](docs/ARCHITECTURE.md) · [How a module is made](docs/MODULES.md) · [Test cases](docs/TEST-CASES.md) ·
[Decisions](docs/adr)

## Licence
None has been chosen yet: the source can be read, all rights are reserved.
