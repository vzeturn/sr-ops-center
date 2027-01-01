use super::*;

#[test]
fn home_assistant_shows_the_sensors_of_all_makers() {
    let work = Runtime::new().unwrap();
    let states = json!([
        {"entity_id": "sensor.cold_room_temperature", "state": "4.5", "attributes": {"device_class": "temperature", "unit_of_measurement": "°C", "friendly_name": "Cold room Temperature"}},
        {"entity_id": "sensor.cold_room_battery", "state": "9", "attributes": {"device_class": "battery", "friendly_name": "Cold room Battery"}},
        {"entity_id": "binary_sensor.pump_moisture", "state": "on", "attributes": {"device_class": "moisture", "friendly_name": "Pump"}},
        {"entity_id": "lock.store", "state": "unlocked", "attributes": {"friendly_name": "Store"}},
        {"entity_id": "person.sample", "state": "home", "attributes": {"friendly_name": "Somebody"}},
    ]);
    let (it, _) = Device::start(&work, 0, move |path| match path {
        "/api/config" => (200, json!({"version": "2026.12.1", "state": "RUNNING"})),
        "/api/states" => (200, states.clone()),
        _ => (404, json!({})),
    });
    let (mut db, now) = (for_test(&[MODULE]), 1_000 * MINUTE);
    let to = format!("https://127.0.0.1:{}", it.port);
    act(&db, now, "save", &[("id", "0"), ("kind", "hass"), ("name", "House"), ("address", &to), ("token", KEY)]).unwrap();
    round(&mut db, now, true).unwrap();
    assert_eq!(it.count(), 0, "nothing is said before a person confirmed the certificate");
    trust(&db, now);
    round(&mut db, now + MINUTE, true).unwrap();
    assert!(it.asked.lock().unwrap().iter().all(|a| a.starts_with("GET ") && a.contains(&format!("authorization: Bearer {KEY}"))));
    let text = page(&db, now + MINUTE, "gear", None);
    for part in ["Cold room", "4.5 °C", "Battery low", "Pump", "Water found", "not locked", "Door lock"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("Somebody"));

    // A start is no fault of the devices; a refused token is asked once.
    it.now_says(|_| (200, json!({"version": "2026.12.1", "state": "STARTING"})));
    round(&mut db, now + 7 * MINUTE, true).unwrap();
    assert!(page(&db, now + 7 * MINUTE, "link", Some(1)).contains("it is starting"));
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM connect_thing WHERE state='on'"), 3);
    it.now_says(|_| (401, json!({"message": "Unauthorized"})));
    round(&mut db, now + 60 * MINUTE, true).unwrap();
    let count = it.count();
    round(&mut db, now + 200 * MINUTE, true).unwrap();
    assert_eq!(it.count(), count);
    assert!(page(&db, now + 200 * MINUTE, "link", Some(1)).contains("the access token is refused"));
}

/// One reading of a Home Assistant that has these states.
fn house(states: Value) -> (Runtime, Connection, i64) {
    let work = Runtime::new().unwrap();
    let (it, _) = Device::start(&work, 0, move |path| match path {
        "/api/config" => (200, json!({"version": "2026.12.1", "state": "RUNNING"})),
        _ => (200, states.clone()),
    });
    let (mut db, now) = (for_test(&[MODULE]), 1_000 * MINUTE);
    add(&db, now, "hass", it.port, &[("token", KEY)]).unwrap();
    round(&mut db, now, true).unwrap();
    trust(&db, now);
    round(&mut db, now + MINUTE, true).unwrap();
    (work, db, now + MINUTE)
}

fn e(id: &str, class: &str, state: &str) -> Value {
    json!({"entity_id": id, "state": state, "attributes": {"device_class": class}})
}

const ROWS: &str = "SELECT coalesce(group_concat(key||' '||state, ', ' ORDER BY key), '') FROM connect_thing";

#[test]
fn no_person_phone_or_movement_is_stored() {
    let (_work, db, _) = house(json!([
        e("person.sample", "", "home"),
        e("device_tracker.sample_phone", "", "home"),
        e("binary_sensor.other_phone", "connectivity", "on"),
        e("sensor.sample_phone_battery_level", "battery", "63"),
        e("sensor.sample_phone_battery_temperature", "temperature", "30"),
        e("sensor.sample_steps_temperature", "temperature", "30"),
        // A phone that nobody follows.
        e("sensor.other_phone_battery_temperature", "temperature", "30"),
        e("binary_sensor.hall_motion", "motion", "on"),
        e("sensor.hall_motion_battery", "battery", "80"),
        e("binary_sensor.bed_occupancy", "occupancy", "on"),
        e("sensor.store_temperature", "temperature", "4"),
        e("sensor.store_battery", "battery", "90"),
    ]));
    assert_eq!(one::<String>(&db, ROWS), "store on");
}

#[test]
fn an_alarm_named_like_a_person_or_phone_is_kept() {
    let (_work, db, _) = house(json!([
        e("device_tracker.kitchen", "", "home"),
        e("sensor.kitchen_temperature", "temperature", "21"),
        e("binary_sensor.kitchen_smoke", "smoke", "on"),
    ]));
    assert_eq!(one::<String>(&db, ROWS), "kitchen_smoke on");
}

#[test]
fn alarms_are_kept_first_and_a_cut_is_said() {
    let mut states: Vec<Value> = (0..1000).map(|n| e(&format!("sensor.a{n:04}_temperature"), "temperature", "4")).collect();
    states.push(e("binary_sensor.store_smoke", "smoke", "on"));
    let (_work, db, now) = house(states.into());
    let kept = "SELECT count(*)||' '||sum(key='store_smoke')||' '||sum(key='a0999_temperature') FROM connect_thing";
    assert_eq!(one::<String>(&db, kept), "1000 1 0");
    for path in ["links", "link"] {
        assert!(page(&db, now, path, Some(1)).contains("more devices than can be read"), "{path}");
    }
}

#[test]
fn an_alarm_is_named_and_a_silent_detector_is_not_on() {
    let (_work, db, now) = house(json!([
        e("binary_sensor.store_smoke", "smoke", "on"),
        e("binary_sensor.store_status", "connectivity", "off"),
        e("binary_sensor.hall_smoke", "smoke", "unavailable"),
        e("sensor.hall_battery", "battery", "90"),
        e("binary_sensor.pit_gas", "gas", "unknown"),
        e("sensor.pit_temperature", "temperature", "20"),
    ]));
    assert_eq!(one::<String>(&db, ROWS), "hall off, pit unknown, store on");
    let todo = visit(&db, now, None, &[], |v| (MODULE.desk.as_ref().unwrap().todo.unwrap())(v)).unwrap();
    assert!(todo.iter().any(|t| t.sub == "Smoke"));
}

#[test]
fn a_note_stands_once_on_a_device() {
    let (_work, db, _) = house(
        (0..40).map(|n| e(if n % 2 == 0 { "binary_sensor.a_smoke" } else { "binary_sensor.a_gas" }, if n % 2 == 0 { "smoke" } else { "gas" }, "on")).collect(),
    );
    assert_eq!(one::<i64>(&db, "SELECT json_array_length(detail,'$.notes') FROM connect_thing"), 2);
}

#[test]
fn an_answer_over_the_limit_is_called_too_large() {
    let (_work, db, now) = house(json!(["x".repeat(4 * 1024 * 1024)]));
    assert!(page(&db, now, "link", Some(1)).contains("the answer is too large or did not come whole"));
}
