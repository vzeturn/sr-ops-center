//! The kinds of things that can stand on a plan.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Type {
    pub key: &'static str,
    pub name: &'static str,
    /// Rack units when the device has none of its own.
    pub height: i64,
    pub rackable: bool,
    pub floor: bool,
}

const fn t(key: &'static str, name: &'static str, height: i64, rackable: bool, floor: bool) -> Type {
    Type { key, name, height, rackable, floor }
}

pub const TYPES: [Type; 25] = [
    t("rack", "Rack", 0, false, true),
    t("ups", "UPS", 3, true, true),
    t("pdu", "Power strip", 0, true, false),
    t("server", "Server", 2, true, true),
    t("blade", "Blade chassis", 6, true, false),
    t("storage", "Storage, NAS", 2, true, true),
    t("vm", "Virtual machine", 0, false, false),
    t("switch", "Switch", 1, true, true),
    t("router", "Router", 1, true, true),
    t("firewall", "Firewall", 1, true, true),
    t("patch", "Patch panel", 1, true, false),
    t("kvm", "Console", 1, true, false),
    t("ap", "Wi-Fi access point", 0, false, true),
    t("printer", "Printer", 0, false, true),
    t("label", "Label printer", 0, false, true),
    t("camera", "Camera", 0, false, true),
    t("nvr", "Camera recorder", 2, true, true),
    t("door", "Door controller", 0, false, true),
    t("sensor", "Sensor", 0, false, true),
    t("plc", "PLC gateway", 0, false, true),
    t("phone", "Desk phone", 0, false, true),
    t("pbx", "Phone system", 1, true, true),
    t("pc", "Computer", 0, false, true),
    t("tv", "Screen", 0, false, true),
    t("other", "Other", 0, true, true),
];

/// What a read-only account shows beyond "it answers"; nothing for what has no account.
pub fn more(key: &str) -> Option<&'static str> {
    Some(match key {
        "ups" => "battery charge, load, minutes left, running on battery (SNMP)",
        "server" | "blade" => "processor, memory, the space of each disk (SNMP or VMware); temperatures, fans, power supplies and disks (iLO, iDRAC)",
        "pc" | "vm" => "processor, memory and the space of each disk (SNMP, or VMware)",
        "storage" => "space of each volume, processor, memory; on Synology and QNAP also the disks (SNMP)",
        "switch" => "each port with its speed, model, firmware (SNMP, or UniFi, Omada, Meraki, MikroTik)",
        "router" | "firewall" => "each port, processor, memory, model, firmware (SNMP, or UniFi, Omada, Meraki, MikroTik)",
        "ap" => "clients, model, firmware, state, read from its controller (UniFi, Omada, Meraki, Aruba Instant, Ruckus)",
        "printer" | "label" => "toner, drum, paper, pages printed, errors, serial number (SNMP)",
        "sensor" => "temperature, humidity, doors (Home Assistant or Meraki)",
        _ => return None,
    })
}

pub fn of(key: &str) -> Option<&'static Type> {
    TYPES.iter().find(|t| t.key == key)
}
