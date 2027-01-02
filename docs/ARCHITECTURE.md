# Architecture note

This is the design; [README](../README.md) says what of it exists today. "Measured" was measured, everything marked "estimate" is one. Contract of a module: [MODULES.md](MODULES.md).

## In one picture

```
Browser --443 or 3274--> IIS (certificate, Windows sign-in)
                           |  ASP.NET Core Module, 127.0.0.1 only
                           v
                         sr-ops-web.exe  ----+
                                             +--> data folder (SQLite, encrypted connector secrets)
                         sr-ops-service.exe -+
                           |  Windows service: checks, schedules, alerts
                           v
                         watched devices, mail, connectors
```

Two programs from one Rust workspace. The web program may stop at any moment, because IIS recycles and idles its pools; nothing that must run at night lives in it.

## Which way behind IIS

| | ASP.NET Core Module v2 | HttpPlatformHandler 1.2 | Windows service behind ARR |
|---|---|---|---|
| Package | Microsoft, kept up to date with .NET (tested: 10.0.16) | Microsoft, last version of 2015 | Microsoft, ARR 3.0 with URL Rewrite 2.1 |
| Change for the whole server | One module is registered | One module is registered | The proxy must be switched on for the whole server; Microsoft's staff blog stops IIS for the installation |
| Windows user | Real token, so groups arrive | Real token | Only the name, as text |
| Live updates in the page | Work (proof) | Reported broken by an 8 KB buffer | Not found in the documentation |
| Start and stop | IIS starts it, asks it to stop, starts it again | IIS starts it | Independent of IIS |

**Chosen: the ASP.NET Core Module.** The module needs no .NET runtime when it starts a program of another language; the installer is called with the runtime switched off.

**What speaks against it:** Microsoft documents the module for ASP.NET Core programs. That it starts any program which listens on the given port is seen in its source and in our proof, not promised. **Way back:** the web program is an ordinary HTTP server. It can run as a Windows service with ARR in front, at the price of the groups: roles would then be given to single accounts.

### Proof on a real IIS
Windows Server 2022, workgroup, December 2026, program in `proof/iis`. No check failed.

| Question | Result |
|---|---|
| Installing the module while another site is used | 0 of 830 requests failed, IIS not restarted, no restart of Windows wanted |
| Removing the module while another site is used | 0 of 414 requests failed; one rollback file of the Windows installer waits for the next restart to be deleted |
| Windows sign-in | User and 9 groups arrive; without sign-in 401 |
| Forged user header, call around IIS | No effect; refused with 400 |
| Recycling under load | 0 of 2128 requests failed, a running request was finished, the old program stopped cleanly |
| Web program killed | Nothing left behind, the next request starts it again |
| 2000 requests with sign-in | 4.6 ms each, 6.2 MB memory, handles 128 to 134 |
| Large upload | 20 MB passes, 31 MB is refused by the default limit of IIS |

**Not tested:** Windows Server 2016, 2019 and 2025; a domain with Kerberos and nested groups; a gMSA; the installer itself. The first three belong to the acceptance of release 1. The licence for shipping the module inside our installer must be read before it is packed.

## Monitoring: own checks, Uptime Kuma as a connector
The product must be complete with ping alone. Everything else is optional and added per device, always with an account that can only read.

| Level | Devices | How it is read | Never |
|---|---|---|---|
| 1 | All | Ping; TCP, HTTP, DNS and certificate where a device answers | |
| 2 | Printers | Status page or SNMP, read only | Settings, address books, stored jobs |
| 3 | Server hardware | Management interface with a read-only account | Power, console, updates |
| 4 | Virtual hosts | API with a read-only role | Start, stop, snapshots |

The address says how a device is asked: `10.0.0.1` or a name by ping, `tcp://host:port` by a connection, `http(s)://host/page` by the first line of the answer. A page is there when it answers with 200 to 399, 401 or 403; a redirect is not followed. No account is sent, and an address with one or with a part behind a question mark is refused, because everybody who may read sees it. Nothing of the page is kept, so a certificate that Windows does not trust is no reason to call a page silent. HTTPS needs TLS 1.2 or newer with a key exchange and a cipher of today (ECDHE with GCM or ChaCha20); an older device or server is watched by its port. All addresses of a name are tried. Whoever may edit devices can thus see from the server which ports answer inside the network, also on the server itself; link-local addresses, where a cloud gives its machines their keys, are never asked.

Rules for a device sign-in: it is typed once, stored encrypted, and never shown, logged or exported. The product never tries standard passwords. After one refused sign-in it stops and asks a person, so no account is locked by repeated tries. A self-signed certificate is confirmed once per device and compared afterwards. The cloud of a maker is only asked at the addresses that the maker names, and only with a certificate that the server trusts anyway. Few connections, long intervals. The readers are tested with recorded answers and simulators.

The service does all of this itself. Otherwise every customer would need a second machine only for Uptime Kuma, which is what the move to IIS is meant to avoid. Whoever has a Kuma keeps it: the existing client of kuma-dash becomes a connector.

## Find devices
An administrator writes a list: one private address on each line, with the ports to ask and a name, at most 1024 lines. A first page shows what would be sent where. Then `monitor_find` holds the wish and the job `monitor.find` of the service does it, in a task of its own: one address after the other with a second between, an echo and a connection to just the written ports, nothing sent to a port, no sign-in (`ask.rs`). Ticked new devices go into the list through the same code as a list from a file (`park::add`); one that is there gets only what was empty. Every start is in the log, and demo data never reaches out.

Whole ranges (`find.rs`: 64 addresses side by side and the usual ports; SNMP connections with a range) are refused until an administrator sets `net.ranges`, because security systems take them for an attack. **For the security team** (`/base/traffic`) collects the `talks` of every module: each connection with its protocol, port and pace, also as a file, so that it can be allowed.

## Demo data
An administrator switches it on in the settings. The service then makes a file `demo-….db` beside the real data, with the same tables, and plays a story in it: random devices fail, get slow or run out of toner and come back. The rules for faults and incidents are the real ones, only the answers of the devices are made up. Nothing is asked over the network, and the jobs that send alerts or read makers never run for this file.

While it is on, the web program opens that file for pages and TV screens. Sign-in, roles, TV addresses, the log, the settings and the ways to alert always come from the real data. The real monitoring goes on and sends its alerts. A form that was opened on demo data is refused on real data and the other way round, because the numbers of devices are the same in both. Switched off, the file is deleted; after a day it is made anew.

## Database: SQLite, one file on the server

| | SQLite (chosen) | Existing SQL Server |
|---|---|---|
| Installation | Nothing to install or to ask for | Database, login and firewall from the administrator first |
| If SQL Server is down | The dashboard still runs and reports it | The dashboard is down together with what it should report |
| Import of both old products | Both are SQLite today | Conversion needed |
| Backup | The service writes a consistent copy each night, normal Windows backup takes it | Backup of the company |
| Several web servers | Not possible | Possible |
| Audit | Rights on a folder, our audit log | Tools known to auditors |

The second line decides. One storage layer in the code, no second database "for later". **Limit:** one server per installation; the need for two web servers at once would reopen this decision.

## Running cost for 500 devices
Assumption: 500 devices with 3 checks each, every minute, so 1500 results a minute.

| | Value | Basis |
|---|---|---|
| Raw results | 36 MB a day, about 500 MB for 14 days | Measured, SQLite 3.51 on a desktop computer |
| Hourly figures for 13 months | 364 MB | Measured |
| Disk in all, with a week of nightly copies | about 7 GB | Estimate: under 1 GB times 8 |
| Overview from the state table | under 1 ms | Measured, query only |
| Availability of one month, all 1500 checks | 0.8 s | Measured; the report will need a daily table or a cache |
| Processor for storing | 4 s for a whole day in one piece | Measured; written minute by minute it is more |
| Memory of both programs | service 26 MB (at most 32), web 15 MB (at most 17) | Measured: 29 h 45 min, 500 made-up devices, an earlier build of release 1 |
| Processor | service 1.1 %, web 0.4 % of one core | The same run |
| Growth of the database | 1.1 MB an hour | The same run |
| Licences and cloud | 0 | Runs on the present Windows Server |

## Modules
Every module is a crate that hands the base one description: name, menu entry, pages, rights, tables with migrations, jobs, overview tiles, search, report parts and links to assets. The base has a list of these descriptions and knows no module by name. All are compiled in; no foreign code is loaded at run time.

- **Switched off:** no menu entry, no pages, no jobs. The data stays.
- **Fault in a module:** a page answers with an error in its own frame, a job is stopped and tried again later with growing pauses, and the overview says which module is not well. A crash of a whole program is caught by IIS or by the service control manager.
- **Tables:** a module writes only its own tables, whose names start with its own name, and points to assets by their id.
- **Plan (`crates/plan`):** the map as one JSON document with numbered versions and a draft per person; the extra settings of devices stand in its own tables, what is in front of a device stays with the base.
- **Proof:** the tests contain a third, tiny module. If adding it needs a change in the base, the test fails.

## Checks of services
The module `probe` asks whether a service answers, not only whether a machine is on: a web page (status, and a text in the first 256 KB), the port of a program, a DNS name (A, AAAA, MX, TXT, at the system's name server or a given one) and a certificate. An https page and a certificate check note the day the certificate ends: a warning 30 days before; 7 days before, after it or for another name it counts as failed. A certificate of an own authority passes only where that is ticked; date and name still count.

- One job of the service asks each check on its own time (30 seconds to a day), at most 32 side by side, with 10 seconds of patience and no lock on the database while it waits. The web program never asks anything; "Test now" only leaves a wish.
- Down only after two failures, the second 10 seconds after the first. Then it writes `fault.began` with its own words (`what`, `first`), so incidents and alerts work as for devices; `fault.ended` when it answers again, or when the check is changed, switched off or removed.
- No body or header of a page is kept. At most 5 redirects, none from https to http. Link-local addresses (the keys of a cloud machine) and loopback are refused after the name was resolved. Only an administrator says what is asked.

## Tickets in ServiceNow
- One way to alert is ServiceNow, by its Table API (`incident`), with an account or OAuth client credentials. Its messages wait in the same list as the others and go out by a job of their own, so a ticket waits while ServiceNow is away and no mail waits for ServiceNow. Each ticket waits on its own; only a server that does not answer or a refused sign-in stops them all.
- One incident is one ticket. It is made with a mark in `correlation_id` and looked for by that mark before anything is made, so a lost answer makes no second one. After an answer that did not come it is only looked for during three minutes, because ServiceNow may still be making it; after that it is made again only if the ticket before it came back with its mark, otherwise a person has to look and press the button. Once its id is known, the ticket is found by that. The mark never changes, also when faults are joined. A note may stand twice in a ticket when the answer to it was lost.
- The module of incidents and this one know each other only by events: `incident.ticket`, `incident.note`, `incident.resolve` go there, `ticket.seen` with number, state and assignee comes back.
- The account needs to read, create and change `incident`, with `correlation_id` writable and readable; if ServiceNow drops it, the page Alerts says so. A test only reads, so it cannot see that. After a refused sign-in the pauses grow to 15 minutes.

## Sign-in and rights
- Windows sign-in through IIS. A role (administrator, operator, reader) is given to existing Windows groups, local groups of the server or single accounts, so no new group is needed; every page and call is checked at the server.
- One local emergency administrator for the day the domain is down. The last administrator cannot be removed.
- During setup nothing is locked. The strict rules begin with "Finish the setup".

## For the security team

| Subject | Planned |
|---|---|
| Accounts | One service account for both programs, gMSA possible, not an administrator |
| Folders | Program folder: read only. Data folder: only this account and administrators |
| Incoming | 443 with the host name, or 3274. If the port is taken, the installer names the program and offers another |
| Between IIS and the program | 127.0.0.1 only, with a pairing secret that is new at every start |
| Outgoing | Only the watched devices, the cloud of a maker whose key an administrator entered, the services that an administrator entered as checks with the name servers they are asked at, and the mail server, Teams, Telegram, webhook or ServiceNow that an administrator entered. Nothing else calls the internet. A message names the area, the number of devices and the time; names of devices only if that was chosen |
| Passwords and tokens for alerts | Sealed by Windows for this server (DPAPI, key of the machine) in the data folder, which only the accounts of the product and administrators open. Never shown again, not in the log and not in an error. A copy of the data on another server cannot read them |
| Watched systems | Read only in the first releases |
| Logs | Files in the data folder for operation (`log`), what the service manager and IIS report in the Windows Event Log; the audit log in the product for who did what |

The page "for auditors" in the product is written from this table and from the real installation, not by hand.

## Wall pages
The address of a TV belongs to one screen, reads only, works only from the internal network and can be withdrawn; an open page then closes at once. It carries counts and the names of buildings, never addresses or accounts. Only the page "Map" shows the names of devices, so that people see which one to go to; "Map without the names of devices" can be chosen instead. The page for auditors counts the screens that show names.

## Installer
`sr-ops-center-<version>-amd64.zip` with `install.ps1` and `uninstall.ps1`; works without internet. A script instead of an MSI, because an administrator can read every step before it runs and IIS is set up by its own tool either way. It first checks Windows, IIS and its Windows sign-in, the module, the port, the certificate and free disk space, names what is missing, and lists what it will do; `-Check` stops there. The folders for the programs and the data are made together with their rights, in one step: ordinary users can create folders in the usual places of Windows, so a folder that one of them made, filled or can replace is refused. An update switches the service and the site off, copies the data and the programs, and goes back to both if the new version does not answer or its service does not keep running; if it is cut off in between, the next start of the script goes on from there. Removing takes away the site, the pool, the service, the firewall rule and the programs; the data and the module of Microsoft stay.

Other sites: none is changed and IIS is not restarted. When the module of Microsoft is not there yet, IIS gives every site a fresh worker process once; no request is lost, but sign-ins kept only in the memory of a program are. Everything after that, updates included, leaves the processes of other sites alone. `install/proof.ps1` walks all of this on Windows Server 2022 and 2025 for every change, beside another site that is asked ten times a second.
