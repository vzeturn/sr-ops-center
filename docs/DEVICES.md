# Adding your devices, one of each kind

[Tiếng Việt](DEVICES.vi.md)

Two steps, and the second one is free to leave out:

1. **The device itself: name and address.** From then on it is asked every minute: up or down, lost answers, answer time against its usual one, how often it went away, and which devices go down together with it. This is all a device needs that only answers a ping.
2. **An account that may only read.** Then the program also reads what is inside: toner, battery, disks, ports. Type it only in the page **Device connections**. It is stored encrypted and never shown again. Nothing is changed on the device.

With an account the program also does two things by itself. A switch that speaks LLDP or CDP tells which device hangs on which port, and the map can draw these cables. And a device that says it needs somebody (paper jam, UPS on battery, disk failed) opens an incident like one that does not answer.

## Step 1, the same for all kinds
| Way | Where |
|---|---|
| A list of addresses | **Find devices**: one address on each line, then its ports, then its name. The page shows first what is sent where; only these addresses and ports are asked, one after the other. Tick what you want to take in |
| A whole list | **Edit the map** > **Device list** > **Take in a list (CSV)**. First line: `name,type,address,maker,model` |
| One by one | **Edit the map** > **Device list** > **Register a device** |

Then pull it from **Not on the map** to its place on the floor, or into a rack, and press **Publish**.

## Step 2, by kind
| Kind | In the device or its controller | In **Device connections** choose | You then see |
|---|---|---|---|
| Switch, router, firewall | SNMP 3 user that only reads, level authPriv. Without version 3: a community that only reads, not "public", open only for this server | **SNMP 3** or **SNMP 2c / 1**. MikroTik with RouterOS 7: **MikroTik** | Each port and its speed, processor, memory, model, firmware |
| Wi-Fi with a controller | A viewer on the controller and its API key. One account covers all access points | **UniFi Network**, **TP-Link Omada**, **Cisco Meraki**. Aruba Instant and Ruckus: **SNMP** | State of each access point, clients, model, firmware |
| Network printer | SNMP that only reads, in the web page of the printer | **SNMP 3** or **SNMP 2c / 1**; one connection takes many addresses, such as `192.0.2.40, 192.0.2.41` | Toner, drum, paper, pages, errors |
| UPS | SNMP that only reads, in the network card of the UPS | **SNMP 3** or **SNMP 2c / 1** | Battery, load, minutes left, running on battery |
| NAS | SNMP that only reads, in the control panel of the NAS | **SNMP 3** or **SNMP 2c / 1** | Space of each volume, processor, memory |
| Server | SNMP service that only reads | **SNMP 3** or **SNMP 2c / 1** | Processor, memory, space of each disk |
| Hardware of HPE servers with iLO 5, 6, Dell with iDRAC 8, 9 | A user with the role **Read Only** in iLO or iDRAC | **HPE iLO, Dell iDRAC (Redfish)** | Temperatures, fans, power supplies, each disk, serial number; of iLO 7 and iDRAC 10 temperatures and power are not read yet |
| VMware ESXi, vCenter from 6.5 | A user with the role **Read-only** at the top | **VMware ESXi, vCenter** | Each host and virtual machine, processor, memory, datastores, sensors |

Each kind shows on its page what to click in the device. After saving press **Test connection**: it says whether the account is accepted and what it found.

## What was tried on what
All of these were tried against stand-ins and recorded answers. **None has been tried on a real device or a real account yet.** The page of each kind says the same. If one of yours is read wrongly, the map still shows whether it answers.

## Messages of the devices (syslog)
1. The device must be in the device list with the address it sends from. Messages of others are only counted.
2. In **Settings** switch **Receive syslog** to `on` (port 514, UDP and TCP). On Windows allow that port for the service in Windows Firewall.
3. In the device, send the log to the address of this server (here `192.0.2.10`):

| Device | What to type |
|---|---|
| Cisco IOS | `logging host 192.0.2.10` and `logging trap informational` |
| MikroTik | `/system logging action add name=ops target=remote remote=192.0.2.10` then `/system logging add topics=info action=ops` |
| Fortinet | `config log syslogd setting`, `set status enable`, `set server "192.0.2.10"`, `end` |
| UniFi | In the controller, the system log settings for a SIEM or syslog server |
| Linux | In rsyslog: `*.* @192.0.2.10:514` |

These lines have not been tried on a real device. What arrives is under **Device messages**.
