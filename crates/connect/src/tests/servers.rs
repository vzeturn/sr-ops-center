//! A server's own small computer by Redfish, and an ESXi host, as the public descriptions of both say.

use super::{Device, act, add, one, page, round, trust};
use crate::MODULE;
use base::{MINUTE, Value, db::for_test, json, rusqlite::Connection};
use tokio::runtime::Runtime;

const NOW: i64 = 1_800_000_000_000;
const WORD: &str = "sample <word> & more";
const ACCOUNT: [(&str, &str); 2] = [("user", "watch"), ("password", WORD)];

fn to(path: &str) -> Value {
    json!({"@odata.id": path})
}

fn well() -> Value {
    json!({"Health": "OK", "State": "Enabled"})
}

/// `disk` is the health of the second disk. `older`: the disks stand where HPE had them before the standard.
fn server(disk: &'static str, power: &'static str, older: bool) -> impl Fn(&str) -> (u16, Value) + Send + 'static {
    move |path| {
        let drive = |n: i64, health: &str| json!({"@odata.id": format!("/redfish/v1/d/{n}"), "Name": format!("Disk bay {n}"), "Model": "EXAMPLE-SSD", "CapacityBytes": 960_000_000_000i64, "Status": {"Health": health}});
        let answer = match path {
            "/redfish/v1/" => json!({"RedfishVersion": "1.6.0", "Systems": to("/redfish/v1/Systems")}),
            "/redfish/v1/Systems" => json!({"Members": [to("/redfish/v1/Systems/1")]}),
            "/redfish/v1/Systems/1" => json!({
                "HostName": "srv-sample-1", "Manufacturer": "HPE", "Model": "ProLiant DL380 Gen10", "SerialNumber": "SAMPLE1", "BiosVersion": "U30", "PowerState": power,
                "Status": {"Health": "OK", "HealthRollup": "Warning"}, "MemorySummary": {"TotalSystemMemoryGiB": 128, "Status": {"HealthRollup": "OK"}},
                "ProcessorSummary": {"Count": 2, "Model": "Example CPU", "Status": {"HealthRollup": "OK"}},
                "Links": {"Chassis": [to("/redfish/v1/Chassis/1")]},
                "Storage": to("/redfish/v1/Systems/1/Storage"),
                "Oem": {"Hpe": {"Links": {"SmartStorage": to("/redfish/v1/Systems/1/SmartStorage")}}}}),
            "/redfish/v1/Chassis/1" => json!({"Thermal": to("/redfish/v1/Chassis/1/Thermal"), "Power": to("/redfish/v1/Chassis/1/Power")}),
            "/redfish/v1/Chassis/1/Thermal" => json!({
                "Fans": [{"Name": "Fan 1", "Reading": 21, "ReadingUnits": "Percent", "Status": well()}, {"Name": "Fan 2", "Status": {"State": "Absent"}}],
                "Temperatures": [{"Name": "01-Inlet Ambient", "PhysicalContext": "Intake", "ReadingCelsius": 23, "Status": well()},
                    {"Name": "40-Battery", "PhysicalContext": "SystemBoard", "ReadingCelsius": 31, "Status": well()}]}),
            "/redfish/v1/Chassis/1/Power" => json!({"PowerSupplies": [{"Name": "HpeServerPowerSupply", "LastPowerOutputWatts": 145, "Status": well()}]}),
            "/redfish/v1/Systems/1/Storage" if !older => json!({"Members": [to("/redfish/v1/Systems/1/Storage/A")]}),
            "/redfish/v1/Systems/1/Storage/A" => json!({"Drives": [to("/redfish/v1/d/1"), to("/redfish/v1/d/2")], "Volumes": to("/redfish/v1/v")}),
            "/redfish/v1/d/1" => drive(1, "OK"),
            "/redfish/v1/d/2" => drive(2, disk),
            "/redfish/v1/v" => json!({"Members": [to("/redfish/v1/v/1")]}),
            "/redfish/v1/v/1" => json!({"@odata.id": "/redfish/v1/v/1", "Name": "Data", "RAIDType": "RAID5", "Status": well()}),
            "/redfish/v1/Systems/1/SmartStorage" if older => json!({"Links": {"ArrayControllers": to("/redfish/v1/c")}}),
            "/redfish/v1/c" => json!({"Members": [to("/redfish/v1/c/0")]}),
            "/redfish/v1/c/0" => json!({"Links": {"PhysicalDrives": to("/redfish/v1/p"), "LogicalDrives": to("/redfish/v1/l")}}),
            "/redfish/v1/p" => json!({"Members": [to("/redfish/v1/p/0")]}),
            "/redfish/v1/p/0" => {
                json!({"@odata.id": "/redfish/v1/p/0", "Location": "1I:1:1", "Model": "OLD-DISK", "CapacityMiB": 572_325, "Status": {"Health": disk}})
            }
            "/redfish/v1/l" => json!({"Members": []}),
            _ => return (404, json!({})),
        };
        (200, answer)
    }
}

fn read(kind: &str, it: &Device) -> Connection {
    let mut db = for_test(&[MODULE]);
    add(&db, NOW, kind, it.port, &ACCOUNT).unwrap();
    round(&mut db, NOW, true).unwrap();
    assert_eq!(it.count(), 0, "nothing is sent before a person confirmed the certificate");
    trust(&db, NOW);
    round(&mut db, NOW, true).unwrap();
    db
}

fn why(db: &Connection) -> Option<String> {
    one(db, "SELECT why FROM connect_link")
}

#[test]
fn a_server_tells_by_redfish_how_its_parts_are() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, server("OK", "On", false));
    let mut db = read("redfish", &it);
    assert_eq!(why(&db), None);
    assert!(it.asked.lock().unwrap().iter().all(|a| a.starts_with("GET /redfish/v1/")), "it only reads");
    let id = one(&db, "SELECT id FROM connect_thing");
    let seen = page(&db, NOW, "thing", Some(id));
    for part in [
        "srv-sample-1",
        "ProLiant DL380 Gen10",
        "SAMPLE1",
        "Server",
        "Fan 1",
        "21 %",
        "01-Inlet Ambient",
        "23 °C",
        "PSU 1",
        "145 W",
        "Disk bay 2",
        "960 GB",
        "RAID5",
        "128 GB",
    ] {
        assert!(seen.contains(part), "{part}: {seen}");
    }
    for no in ["Fan 2", "40-Battery", WORD] {
        assert!(!seen.contains(no), "{no}");
    }
    assert!(seen.contains("Hardware needs a look"), "what the server says of the whole is told if no part is it: {seen}");
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_worry"), 0);

    // A disk fails: a fault, after the second reading like everywhere. And it is no fault any more when it was replaced.
    it.now_says(server("Critical", "On", false));
    for n in 1..=2 {
        round(&mut db, NOW + n * 5 * MINUTE, true).unwrap();
    }
    assert!(page(&db, NOW + 10 * MINUTE, "thing", Some(id)).contains("Disk bay 2 has a fault"));
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_worry WHERE fault IS NOT NULL"), 1);
    it.now_says(server("OK", "On", false));
    for n in 3..=4 {
        round(&mut db, NOW + n * 5 * MINUTE, true).unwrap();
    }
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_worry WHERE fault IS NOT NULL"), 0);
}

#[test]
fn a_page_of_parts_that_cannot_be_read_hides_neither_the_server_nor_an_open_fault() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, server("Critical", "On", false));
    let mut db = read("redfish", &it);
    round(&mut db, NOW + 5 * MINUTE, true).unwrap();
    let faults = "SELECT count(*) FROM connect_worry WHERE fault IS NOT NULL";
    assert_eq!(one::<i64>(&db, faults), 1);

    // The account may not read the disks, and the page of the power supplies fails.
    let whole = server("OK", "On", false);
    it.now_says(move |path| match path {
        p if p.contains("/Storage") => (403, json!({})),
        p if p.ends_with("/Power") => (500, json!({})),
        p => whole(p),
    });
    for n in 2..=4 {
        round(&mut db, NOW + n * 5 * MINUTE, true).unwrap();
    }
    assert_eq!((why(&db), one::<i64>(&db, faults)), (None, 1), "it is still read, and the disk is still broken");
    let seen = page(&db, NOW + 20 * MINUTE, "thing", Some(one(&db, "SELECT id FROM connect_thing")));
    for part in ["Disk bay 2 has a fault", "PSU 1", "RAID5", "Fan 1", "did not get all of: Disk, Power supply, Volume"] {
        assert!(seen.contains(part), "{part}: {seen}");
    }
    assert_eq!(seen.matches("Fan 1").count(), 1, "no part twice");

    it.now_says(server("OK", "On", false));
    for n in 5..=6 {
        round(&mut db, NOW + n * 5 * MINUTE, true).unwrap();
    }
    assert_eq!(one::<i64>(&db, faults), 0);
    assert!(!page(&db, NOW + 30 * MINUTE, "thing", Some(one(&db, "SELECT id FROM connect_thing"))).contains("did not get all"));
}

#[test]
fn the_disks_of_an_older_ilo_are_found_and_a_server_that_is_off_is_told() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, server("Warning", "Off", true));
    let mut db = read("redfish", &it);
    assert_eq!(why(&db), None);
    let seen = page(&db, NOW, "thing", Some(one(&db, "SELECT id FROM connect_thing")));
    assert!(seen.contains("1I:1:1") && seen.contains("OLD-DISK, 600 GB"), "{seen}");
    round(&mut db, NOW + 5 * MINUTE, true).unwrap();
    assert_eq!(one::<String>(&db, "SELECT state FROM connect_thing"), "off");
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_worry WHERE key='gone:' AND fault IS NOT NULL"), 1);
}

#[test]
fn a_page_elsewhere_is_not_asked_and_one_refusal_stops() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, |_| (200, json!({"RedfishVersion": "1.6.0", "Systems": to("https://else.example/redfish/v1/Systems")})));
    let db = read("redfish", &it);
    assert!(why(&db).unwrap().contains("not the one of this kind"));
    assert_eq!(it.count(), 1);
    for (kind, status, body) in [("redfish", 401, json!({})), ("redfish", 403, json!({})), ("vsphere", 500, fault("InvalidLoginFault"))] {
        let what = about();
        let (it, _) = Device::start(&work, 0, move |p| if p.contains("RetrieveServiceContent") { (200, what.clone()) } else { (status, body.clone()) });
        let mut db = read(kind, &it);
        let first = it.count();
        for n in 1..5 {
            round(&mut db, NOW + n * 60 * MINUTE, true).unwrap();
        }
        assert_eq!(it.count(), first, "{kind} {status}");
        assert!(one::<Option<i64>>(&db, "SELECT stopped FROM connect_link").is_some());
        assert!(!it.asked.lock().unwrap().iter().any(|a| a.contains("<Logout")), "no sign-in, no sign-out");
    }
}

fn letter(body: &str) -> Value {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/"><soapenv:Body>{body}</soapenv:Body></soapenv:Envelope>"#).into()
}

fn fault(name: &str) -> Value {
    letter(&format!("<soapenv:Fault><faultcode>ServerFaultCode</faultcode><faultstring>no</faultstring><detail><{name}/></detail></soapenv:Fault>"))
}

fn about() -> Value {
    letter(
        r#"<RetrieveServiceContentResponse xmlns="urn:vim25"><returnval><rootFolder type="Folder">ha-folder-root</rootFolder><propertyCollector type="PropertyCollector">ha-property-collector</propertyCollector><about><fullName>VMware ESXi 8.0.2 build-1</fullName><apiType>HostAgent</apiType></about><sessionManager type="SessionManager">ha-sessionmgr</sessionManager></returnval></RetrieveServiceContentResponse>"#,
    )
}

fn object(kind: &str, id: &str, has: &[(&str, &str)]) -> String {
    let props: String = has.iter().map(|(n, v)| format!("<propSet><name>{n}</name><val>{v}</val></propSet>")).collect();
    format!(r#"<objects><obj type="{kind}">{id}</obj>{props}</objects>"#)
}

fn sensor(name: &str, key: &str, now: i64, unit: &str, sort: &str) -> String {
    format!(
        "<HostNumericSensorInfo><name>{name} --- Normal</name><healthState><label>x</label><summary>x</summary><key>{key}</key></healthState><currentReading>{now}</currentReading><unitModifier>-2</unitModifier><baseUnits>{unit}</baseUnits><sensorType>{sort}</sensorType></HostNumericSensorInfo>"
    )
}

/// One host with two machines; the second page brings the machines. `free` of 1000 GB, `psu` is how its power supply is.
fn esxi(free: i64, psu: &'static str) -> impl Fn(&str) -> (u16, Value) + Send + 'static {
    move |ask| {
        let body = if ask.contains("<RetrieveServiceContent") {
            return (200, about());
        } else if ask.contains("<Login") {
            "<LoginResponse xmlns=\"urn:vim25\"><returnval><key>k</key></returnval></LoginResponse>".to_string()
        } else if ask.contains("<RetrievePropertiesEx") {
            let sensors = [
                sensor("Inlet Temp", "green", 2300, "degrees C", "temperature"),
                sensor("Power Supply 1", psu, 0, "", "power"),
                sensor("CPU voltage", "green", 1, "Volts", "voltage"),
            ]
            .concat();
            let host = object(
                "HostSystem",
                "ha-host",
                &[
                    ("name", "esx-sample.example"),
                    ("overallStatus", "green"),
                    (
                        "vm",
                        r#"<ManagedObjectReference type="VirtualMachine">1</ManagedObjectReference><ManagedObjectReference type="VirtualMachine">2</ManagedObjectReference>"#,
                    ),
                    ("datastore", r#"<ManagedObjectReference type="Datastore">ds1</ManagedObjectReference>"#),
                    (
                        "summary.hardware",
                        "<vendor>Example</vendor><model>Example &amp;amp; Sons 1</model><memorySize>137438953472</memorySize><cpuMhz>2000</cpuMhz><numCpuCores>10</numCpuCores>",
                    ),
                    ("summary.quickStats", "<overallCpuUsage>5000</overallCpuUsage><overallMemoryUsage>65536</overallMemoryUsage><uptime>90000</uptime>"),
                    ("summary.config.product.version", "8.0.2"),
                    ("summary.config.product.build", "1"),
                    ("runtime.connectionState", "connected"),
                    ("runtime.powerState", "poweredOn"),
                    ("runtime.inMaintenanceMode", "false"),
                    ("runtime.healthSystemRuntime.systemHealthInfo.numericSensorInfo", &sensors),
                ],
            );
            let store = object(
                "Datastore",
                "ds1",
                &[
                    ("name", "store-1"),
                    ("summary.accessible", "true"),
                    ("summary.capacity", "1000000000000"),
                    ("summary.freeSpace", &(free * 1_000_000_000).to_string()),
                ],
            );
            format!("<RetrievePropertiesExResponse xmlns=\"urn:vim25\"><returnval><token>1</token>{host}{store}</returnval></RetrievePropertiesExResponse>")
        } else if ask.contains("<ContinueRetrievePropertiesEx") && ask.contains("<token>1</token>") {
            let machine = |id, name, power, more: &[(&str, &str)]| {
                object("VirtualMachine", id, &[&[("name", name), ("runtime.connectionState", "connected"), ("runtime.powerState", power)], more].concat())
            };
            let on = machine(
                "1",
                "vm-mail",
                "poweredOn",
                &[
                    ("guest.ipAddress", "192.0.2.50"),
                    ("summary.config.memorySizeMB", "8192"),
                    ("summary.quickStats.guestMemoryUsage", "2048"),
                    ("runtime.maxCpuUsage", "4000"),
                    ("summary.quickStats.overallCpuUsage", "1000"),
                ],
            );
            let off = machine("2", "vm-old", "poweredOff", &[]);
            format!("<ContinueRetrievePropertiesExResponse xmlns=\"urn:vim25\"><returnval>{on}{off}</returnval></ContinueRetrievePropertiesExResponse>")
        } else if ask.contains("<Logout") {
            "<LogoutResponse xmlns=\"urn:vim25\"></LogoutResponse>".to_string()
        } else {
            return (500, fault("RuntimeFaultFault"));
        };
        (200, letter(&body))
    }
}

#[test]
fn an_esxi_host_is_read_with_its_machines_and_stores() {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, esxi(50, "green"));
    let mut db = read("vsphere", &it);
    assert_eq!(why(&db), None);
    let asked = it.asked.lock().unwrap().clone();
    let names = ["<RetrieveServiceContent ", "<Login ", "<RetrievePropertiesEx ", "<ContinueRetrievePropertiesEx ", "<Logout "];
    assert_eq!(asked.len(), names.len());
    for (ask, name) in asked.iter().zip(names) {
        assert!(ask.contains(name), "{name}: {ask}");
    }
    assert!(asked[1].contains("<password>sample &lt;word&gt; &amp; more</password>"));
    assert!(
        asked.iter().enumerate().all(|(i, a)| (i == 1) == a.contains("<password>") && (i > 1) == a.contains("cookie: vmware_soap_session=")),
        "the password goes out once"
    );
    let id = one(&db, "SELECT id FROM connect_thing WHERE kind='server'");
    let host = page(&db, NOW, "thing", Some(id));
    for part in ["esx-sample.example", "CPU 25 %", "1 d 1 h", "store-1", "95 %", "Inlet Temp", "23 °C", "Power Supply 1", "127.0.0.1"] {
        assert!(host.contains(part), "{part}: {host}");
    }
    assert!(!host.contains("CPU voltage"), "what is well and says nothing is left out");
    let all = page(&db, NOW, "gear", None);
    for part in ["vm-mail", "vm-old", "Virtual machine"] {
        assert!(all.contains(part), "{part}: {all}");
    }
    let machine = page(&db, NOW, "thing", Some(one(&db, "SELECT id FROM connect_thing WHERE name='vm-mail'")));
    assert!(machine.contains("192.0.2.50") && machine.contains("esx-sample.example"), "{machine}");
    assert_eq!(one::<String>(&db, "SELECT place FROM connect_thing WHERE name='vm-mail'"), "esx-sample.example");
    assert_eq!(
        (one::<f64>(&db, "SELECT cpu FROM connect_thing WHERE name='vm-mail'"), one::<f64>(&db, "SELECT memory FROM connect_thing WHERE name='vm-mail'")),
        (25.0, 25.0)
    );
    round(&mut db, NOW + 5 * MINUTE, true).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_worry"), 0, "a machine that somebody switched off is no fault, 95 % needs a look");

    // The store fills up and a supply fails: one fault of the host.
    it.now_says(esxi(20, "red"));
    for n in 2..=3 {
        round(&mut db, NOW + n * 5 * MINUTE, true).unwrap();
    }
    let host = page(&db, NOW + 15 * MINUTE, "thing", Some(id));
    assert!(host.contains("store-1 98 % used") && host.contains("Power Supply 1 has a fault"), "{host}");
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_worry WHERE fault IS NOT NULL"), 1);
}

#[test]
fn an_account_that_sees_no_host_is_told_so_and_signs_out() {
    let work = Runtime::new().unwrap();
    let (it, _) =
        Device::start(
            &work,
            0,
            |ask| {
                if ask.contains("<RetrievePropertiesEx") { (200, letter("<RetrievePropertiesExResponse/>")) } else { esxi(50, "green")(ask) }
            },
        );
    let db = read("vsphere", &it);
    assert!(why(&db).unwrap().contains("may not read"));
    assert!(it.asked.lock().unwrap().last().unwrap().contains("<Logout"));
    act(&db, NOW, "test", &[("id", "1")]).unwrap();
}
