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
