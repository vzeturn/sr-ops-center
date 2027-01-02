# SR Ops Center beside leading network and security operations products

Where we stand: a small self-hosted tool that covers reachability, fault grouping, incidents, a risk register and wall screens; of 56 functions compared, 35 are there (8 tried only against simulators or demo data), 2 better, 19 missing.
Gap 1: security operations - no Windows events or CVE match; syslog and its rules are tried only with a simulator.
Gap 2: network depth - no copies of device configurations, no SNMP traps.
Better: a whole area that goes silent is one fault before any dependency is entered, and a TV address shows the state without addresses, and without device names where you choose so.

Notes: "Leaders" lists only what a maker's page, opened for this comparison, says; no entry means no claim. Order letters are steps of the plan: a editor and device list; b discovery, LLDP/CDP; c one cause, maintenance, on call, acknowledge; d do-now card; e history, forecasts; f configuration copies; g syslog, Windows events, unknown devices, CVE, cases, ATT&CK; h SSO, MFA, roles, action log, reports; "-" outside the plan or nothing to do. LogicMonitor documentation and the Auvik help centre could not be opened, so LogicMonitor is not compared and Auvik rests on one public product page.

## Map and places

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Buildings, areas, what stands behind what, shown as a tree | PRTG [dep] | have | crates/monitor/src/map.rs, crates/base/src/asset.rs | high | a | S |
| Drawn map edited by hand (shapes, links, background) | SolarWinds [swmap]; PRTG [pmap]; Zabbix [zmap] | have | crates/plan: buildings, floors, rooms, racks with their devices, drafts, versions, undo; USE-TEST.md is the list of what was tried. Links that switches tell by LLDP or CDP are drawn by themselves, others are typed | middle | a | - |
| Wall display for TVs with own read-only address, never an address of a device, names only on the map and only if wanted | PRTG can publish live overviews publicly [pmap] | better | crates/base/src/screen.rs, wall.rs; TEST-CASES 12-14: names and addresses never leave on a TV address | high | a | - |

## Device list

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Add, change, remove by hand; import from Excel/CSV | Zabbix templates/hosts [ztpl]; NetBox [nbdev] | have | crates/base/src/park.rs, asset.rs; whole installation from one workbook: crates/setup; preview first, all or nothing | high | a | S |
| Hardware inventory: types, components, cables, racks | NetBox [nbdev] | have | crates/plan/src/devices.rs, types.rs: type, maker, model, serial, rack and unit, port of the switch, virtual machines of a host; cables between ports are written by hand in crates/register; no parts inside a device | middle | a | M |
| IP address management | NetBox [ipam] | have | crates/register: VLANs and IP ranges written by hand; no record per address, no next free address | low | - | L |

## Discovery

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Ask a list of addresses (or a range, off as installed) and add ticked devices | SolarWinds [swdisc]; PRTG [pdisc]; Zabbix [zdisc] | have (simulator) | crates/monitor/src/ask.rs, find.rs; up to 1024 addresses; tried in tests and on single addresses | high | b | S |
| Scheduled rediscovery | SolarWinds [swdisc]; Zabbix [zdisc] | missing | looking through whole ranges by itself sets off security systems; only addresses that a person lists are asked | middle | b | S |
| Links from LLDP/CDP, topology drawn by itself | Datadog [ddtopo] | have (simulator) | crates/connect/src/make/snmp/near.rs, cable.rs; crates/plan/src/cables.rs draws the links; not yet on a real switch | high | b | - |

## Protocols and templates

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Ping, TCP port, web page, DNS name, days left of a certificate | PRTG [psens]; Zabbix [zdisc] | have | crates/monitor/src/ping.rs, check.rs; crates/probe | high | - | - |
| SNMP v1/v2c/v3 readings, printers, UPS, storage, switches | PRTG [psens]; Datadog [ddndm] | have (simulator) | crates/connect/src/make/snmp.rs, snmp/maker.rs; no real device yet | high | b | M |
| Maker controller APIs (UniFi, Omada, Meraki, MikroTik, Home Assistant, Redfish, VMware) | PRTG has a Cisco Meraki sensor [psens]; others not seen | have (simulator) | crates/connect/src/make/; firmware-newer flag shown | high | b | M |
| User-made templates and discovery rules for any device | Zabbix [ztpl] [zlld] | missing | kinds are compiled in (make.rs KINDS) | middle | b | L |
| WMI, SSH, flow and other sensor types | PRTG [psens]; SolarWinds [swdisc] | missing | none in crates/connect or crates/monitor | middle | g | L |

## Alarm quality

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| No alarm from one lost answer; slow state after usual value | Zabbix: limit held over a time window [ztrig] | have | crates/monitor/src/fault.rs, engine.rs; TEST-CASES 1, 8 | high | c | - |
| Parent/child suppression | PRTG dependencies [pdep] | have | fault.rs: device and those behind it are one fault | high | c | - |
| One fault for a whole area even when no dependency was entered | PRTG documents dependencies on a parent sensor [pdep] | better | fault.rs; TEST-CASES 4: area without entered order is one fault, so it works before anyone models it | high | c | - |
| Maintenance windows, pause | Zabbix [zmaint] | have | crates/base/src/work.rs: planned ahead for many devices; calendar, and with "base.work-second" a second person approves | high | c | - |
| Repeating maintenance (daily, weekly, monthly) | Zabbix [zmaint] | have | crates/base/src/work.rs: daily, weekly, monthly | middle | c | - |
| Alarms from what is read on a device (toner, CPU, supply) | PRTG [pnot] | have (simulator) | crates/connect/src/worry.rs: one fault for each device that needs somebody; no limits set by the user yet | high | c | - |
| SNMP traps received | Zabbix [ztrap] | missing | talk.rs only reads | middle | g | M |

## On call

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Notify by mail, Teams, Telegram, webhook, per level and building | PRTG [pnot] | have | crates/alert/src/send.rs, lib.rs | high | c | - |
| Acknowledge an incident with who and when; pass on, notes | SolarWinds [swack]; PRTG [palarm] | have | crates/incidents/src/lib.rs take(), desk.rs | high | c | - |
| Timed escalation and repeat until acknowledged | SolarWinds [swesc]; Zabbix [zesc]; Datadog [ddon] | have | crates/alert/src/lib.rs decide(): a way that waits and tells only what nobody has taken, and tells again until then | high | c | - |
| On-call schedules and rotations | Datadog [ddon] | have | crates/alert/src/duty.rs: rotations, exceptions, nobody reachable tells all; iCalendar file | high | c | - |
| Tickets in ServiceNow | - | have (simulator) | crates/alert/src/snow.rs; stand-in only | middle | c | S |

## Do-now help

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Steps and solutions on the incident, kept for next time | Sentinel: incident record with chronology of evidence [sinc] | have | crates/incidents/src/pages.rs, desk.rs | high | d | - |
| One card with cause, effect and next action | Sentinel [sinc] | have | crates/plan/src/live.rs, static/tv.js, view.js: what, where, since, effect, likely cause, steps, who has it; past solutions are not on it yet | high | d | S |
| Automated response actions | Sentinel playbooks [splay]; Wazuh [war] | missing | product only reads devices (connect/src/reach.rs) | low | - | L |

## History and forecast

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Availability by month, trends against the time before | PRTG reports [prep] | have | crates/monitor/src/trend.rs, figures.rs | high | e | - |
| Forecast of CPU, memory, disk, link use | SolarWinds [swfc]; Datadog [ddfc] | have | crates/history: date for toner, disk, memory, UPS minutes on a page with CSV; CPU and link use are not foretold (no traffic is read), nor UPS battery age; demo data only | middle | e | - |
| History graphs of device readings (traffic, toner, load) | Datadog [ddndm] | have | crates/history: graphs of toner, disk, memory, CPU, UPS, port speed, answer time over a day to a year; traffic is not read; demo data only | middle | e | - |

## Configuration copies

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Scheduled backup of device configurations | SolarWinds [swcfg]; Datadog [ddncm] | missing | no config reading in crates/connect | high | f | L |
| Compare versions, alert on change | SolarWinds [swncm]; Datadog [ddncm]; Auvik product page [auv] | missing | missing | high | f | M |
| Restore or roll back a configuration | Datadog [ddncm] | missing | none; would end the read-only rule | low | f | L |

## Logs and security events

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Syslog from network devices | Wazuh [wsys]; Sentinel [ssys] | have (simulator) | crates/watch: UDP and TCP, RFC 5424 and 3164, listed devices only, 30 days; tried with a simulator on one machine, not with a real device | high | g | M |
| Windows event logs | Wazuh [wlog] | missing | missing | high | g | L |
| Detection rules mapped to MITRE ATT&CK | Sentinel [smit]; Wazuh [wmit] | have (simulator) | crates/watch/src/rules.rs: 9 rules, 6 with an ATT&CK id; patterns from public pages and a simulator, not from a real device | middle | g | L |
| Risk score per user and system from findings | Splunk ES [rba] | missing | crates/risk is a hand-kept register, not event scoring | low | g | L |
| Unknown device on the network raises an alarm | Zabbix discovery events [zdisc] | missing | needs the client lists of controllers, no look through ranges | high | g | M |

## Weak versions

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Known vulnerabilities (CVE) of systems and firmware | Wazuh [wvul]; SolarWinds NCM [swncm] | missing | connect reads model and version and a newer-firmware flag (make.rs); no CVE match | high | g | M |

## Cases

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Incidents with levels, time limits, hand-over, monthly list | Datadog [ddcase]; Sentinel [sinc] | have | crates/incidents/src/lib.rs, desk.rs (CSV) | high | g | - |
| Case from security findings with evidence | Splunk ES [rbai]; Sentinel [sinc] | missing | incidents come from faults or by hand | middle | g | M |
| Risk register with actions, controls, evidence in the same product | - | have | crates/risk/src/book.rs, register.rs | middle | - | - |

## Sign-in and rights

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Windows sign-in, roles by AD group or account | PRTG [psso]; Wazuh [wsso] | have | crates/base/src/user.rs, door.rs; domain with Kerberos not tested | high | h | - |
| SAML / OpenID single sign-on | PRTG [psso]; Wazuh [wsso]; Zabbix [zauth] | missing | Windows sign-in only | middle | h | M |
| MFA inside the product (TOTP, Duo) | Zabbix [zmfa] | missing | missing | middle | h | M |
| Fine-grained roles (per action, per resource) | Wazuh [wrbac]; Sentinel [srole] | missing | three fixed roles (user.rs) | low | h | M |
| Action log of every change | Zabbix [zaud] | have | crates/base/src/db.rs audit; TEST-CASES 56 | high | h | - |

## Reports

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| Excel/CSV of incidents and risks, page for auditors | PRTG [prep] | have | incidents/src/desk.rs export, risk/src/book.rs workbook, base/src/auditor.rs | middle | h | - |
| Scheduled PDF/HTML reports by mail | PRTG [prep]; Zabbix [zrep] | missing | no job that makes a report | middle | h | M |

## Running it (size, install, backup, HA)

| Function | Leaders (who, link) | We: have / missing / better | Proof or gap | Value | Order | Size |
|---|---|---|---|---|---|---|
| One-server install with update and way back | PRTG requirements [preq] | have | install/install.ps1, uninstall.ps1, proof.ps1; Windows Server with IIS; no signed package | high | - | - |
| Nightly checked copy, second copy elsewhere, restore | - | have | crates/base/src/copy.rs | high | - | - |
| High availability / failover cluster | Zabbix [zha]; PRTG [pcl] | missing | one server per installation (docs/ARCHITECTURE.md) | low | - | L |
| Proven size | PRTG sizing by sensor count [preq] | missing | 500 devices designed; 24-hour run still to come (README) | high | - | S |
| Runs without internet, data in one SQLite file | - | have | crates/base/src/db.rs, README | middle | - | - |

[dep]: https://www.paessler.com/manuals/prtg/dependencies
[swmap]: https://documentation.solarwinds.com/en/success_center/orionplatform/content/core-orion-maps-create-maps.htm
[pmap]: https://www.paessler.com/manuals/prtg/maps
[zmap]: https://www.zabbix.com/documentation/current/en/manual/config/visualization/maps
[ztpl]: https://www.zabbix.com/documentation/current/en/manual/config/templates
[nbdev]: https://netboxlabs.com/docs/netbox/features/devices-cabling/
[ipam]: https://netboxlabs.com/docs/netbox/features/ipam/
[swdisc]: https://documentation.solarwinds.com/en/success_center/npm/content/core-network-discovery-using-the-network-sonar-wizard-sw1574.htm
[pdisc]: https://www.paessler.com/manuals/prtg/auto_discovery
[zdisc]: https://www.zabbix.com/documentation/current/en/manual/discovery/network_discovery
[ddtopo]: https://docs.datadoghq.com/network_monitoring/devices/topology/
[psens]: https://www.paessler.com/manuals/prtg/available_sensor_types
[ddndm]: https://docs.datadoghq.com/network_monitoring/devices/
[zlld]: https://www.zabbix.com/documentation/current/en/manual/discovery/low_level_discovery
[ztrig]: https://www.zabbix.com/documentation/current/en/manual/config/triggers
[pdep]: https://www.paessler.com/manuals/prtg/dependencies
[zmaint]: https://www.zabbix.com/documentation/current/en/manual/maintenance
[pnot]: https://www.paessler.com/manuals/prtg/notifying
[ztrap]: https://www.zabbix.com/documentation/current/en/manual/config/items/itemtypes/snmptrap
[swack]: https://documentation.solarwinds.com/en/success_center/orionplatform/content/core-acknowledging-alerts-sw965.htm
[palarm]: https://www.paessler.com/manuals/prtg/alarms
[swesc]: https://documentation.solarwinds.com/en/success_center/orionplatform/content/core-setting-trigger-actions-and-escalation-levels-sw1031.htm
[zesc]: https://www.zabbix.com/documentation/current/en/manual/config/notifications/action/escalations
[ddon]: https://docs.datadoghq.com/incident_response/on-call/
[sinc]: https://learn.microsoft.com/en-us/azure/sentinel/incident-investigation
[splay]: https://learn.microsoft.com/en-us/azure/sentinel/automation/tutorial-respond-threats-playbook
[war]: https://documentation.wazuh.com/current/user-manual/capabilities/active-response/index.html
[prep]: https://www.paessler.com/manuals/prtg/reports
[swfc]: https://documentation.solarwinds.com/en/success_center/npm/content/npm-capacity-forecasting-sw1526.htm
[ddfc]: https://docs.datadoghq.com/monitors/types/forecasts/
[swcfg]: https://documentation.solarwinds.com/en/success_center/ncm/content/ncm-configuring-automated-nightly-backups.htm
[ddncm]: https://docs.datadoghq.com/network_monitoring/devices/config_management/
[swncm]: https://documentation.solarwinds.com/en/success_center/ncm/content/ncm_administrator_guide.htm
[auv]: https://www.auvik.com/network-management-software/use-case/network-configuration-management/
[wsys]: https://documentation.wazuh.com/current/user-manual/capabilities/log-data-collection/syslog.html
[ssys]: https://learn.microsoft.com/en-us/azure/sentinel/connect-cef-syslog-ama
[wlog]: https://documentation.wazuh.com/current/user-manual/capabilities/log-data-collection/index.html
[smit]: https://learn.microsoft.com/en-us/azure/sentinel/mitre-coverage
[wmit]: https://documentation.wazuh.com/current/user-manual/ruleset/mitre.html
[rba]: https://help.splunk.com/en/splunk-enterprise-security-8/administer/8.5/risk-based-alerting
[wvul]: https://documentation.wazuh.com/current/user-manual/capabilities/vulnerability-detection/index.html
[ddcase]: https://docs.datadoghq.com/incident_response/case_management/
[rbai]: https://help.splunk.com/en/splunk-enterprise-security-8/user-guide/8.2/mission-control/analyze-risk-with-risk-based-alerting-in-splunk-enterprise-security
[psso]: https://www.paessler.com/manuals/prtg/single_sign-on
[wsso]: https://documentation.wazuh.com/current/user-manual/user-administration/single-sign-on/index.html
[zauth]: https://www.zabbix.com/documentation/current/en/manual/web_interface/frontend_sections/users/authentication
[zmfa]: https://www.zabbix.com/documentation/current/en/manual/web_interface/frontend_sections/users/authentication/mfa
[wrbac]: https://documentation.wazuh.com/current/user-manual/api/rbac/how-it-works.html
[srole]: https://learn.microsoft.com/en-us/azure/sentinel/roles
[zaud]: https://www.zabbix.com/documentation/current/en/manual/web_interface/frontend_sections/reports/audit_log
[zrep]: https://www.zabbix.com/documentation/current/en/manual/config/reports
[preq]: https://www.paessler.com/manuals/prtg/system_requirements
[zha]: https://www.zabbix.com/documentation/current/en/manual/concepts/server/ha
[pcl]: https://www.paessler.com/manuals/prtg/failover_cluster_configuration
