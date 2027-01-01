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
        "ups" => "battery charge and age, minutes left, load, mains power",
        "pdu" => "load of each outlet, switched outlets",
        "server" | "blade" | "pc" => "processor, memory, disks, services, sign-ins",
        "storage" => "broken disks, state of the volumes, free space, temperature",
        "switch" => "ports up or down, traffic, errors, PoE, what is plugged in where",
        "router" | "firewall" => "internet lines, traffic, processor, memory, VPN tunnels",
        "ap" => "number of clients, channels, signal, which controller leads it",
        "printer" | "label" => "toner or ribbon, paper, trays, pages printed, the text on its display",
        "camera" | "nvr" => "which cameras record, disks, days kept",
        "sensor" => "temperature, humidity, battery",
        "door" | "plc" => "state of inputs and outputs, battery",
        "phone" | "pbx" => "registered phones, lines, calls that fail",
        "vm" => "processor, memory, disks, services",
        _ => return None,
    })
}

pub fn of(key: &str) -> Option<&'static Type> {
    TYPES.iter().find(|t| t.key == key)
}
