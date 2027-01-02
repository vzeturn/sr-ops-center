//! Made-up rows for showing the pages. Nothing here is a real address, name or company.

use crate::{
    restore::{self, Proof},
    store::put,
};
use base::{DAY, Result, rusqlite::Connection, text};

/// Does nothing if the register has a row already.
pub fn pretend(db: &mut Connection, now: i64) -> Result<()> {
    if db.query_row("SELECT count(*) FROM register_row", [], |r| r.get::<_, i64>(0))? > 0 {
        return Ok(());
    }
    let tx = db.transaction()?;
    let devices: Vec<String> = tx
        .prepare("SELECT '#' || id FROM base_asset WHERE removed IS NULL ORDER BY id LIMIT 4")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let day = |from_today: i64| text::day(now + from_today * DAY);
    let add = |kind: &str, code: &str, values: &[(&str, &str)]| put(&tx, now - 400 * DAY, "demo", kind, code, values);
    add("person", "NV-01", &[("Họ tên", "Nguyễn Văn An"), ("Bộ phận", "Công nghệ thông tin")])?;
    add("person", "NV-02", &[("Họ tên", "Trần Thị Bình"), ("Bộ phận", "Kế toán"), ("Người thay", "NV-01")])?;
    add("supplier", "NCC-01", &[("Tên", "Công ty Mẫu Một"), ("Email", "ho-tro@example.com")])?;
    add("vlan", "VLAN-10", &[("Số VLAN", "10"), ("Tên", "SERVER")])?;
    add("range", "DAI-10", &[("Mã VLAN", "VLAN-10"), ("Dải", "192.0.2.0/24"), ("Cổng ra", "192.0.2.1")])?;
    add("contract", "HD-01", &[("Mã nhà cung cấp", "NCC-01"), ("Nội dung", "Bảo trì mạng"), ("Đến ngày", &day(12)), ("Người phụ trách", "NV-01")])?;
    add("licence", "BQ-01", &[("Tên phần mềm", "Phần mềm kế toán (mẫu)"), ("Mã nhà cung cấp", "NCC-01"), ("Hết hạn", &day(-3))])?;
    add("domain", "TM-01", &[("Tên miền", "vi-du.example"), ("Ngày hết hạn", &day(25)), ("Người phụ trách", "NV-02")])?;
    add("certificate", "CT-01", &[("Tên", "Chữ ký số (mẫu)"), ("Ngày hết hạn", &day(90)), ("Người phụ trách", "NV-02")])?;
    add("backup", "SL-01", &[("Tên", "Sao lưu máy kế toán"), ("Người phụ trách", "NV-01")])?;
    add("backup", "SL-02", &[("Tên", "Sao lưu thư mục chung"), ("Người phụ trách", "NV-01")])?;
    if let [first, second, third, ..] = devices.as_slice() {
        add("device", "TB-01", &[("Tên", first), ("Mã VLAN", "VLAN-10"), ("Mã nhà cung cấp", "NCC-01"), ("Hết bảo hành", &day(20))])?;
        add("server", "TB-02", &[("Mã thiết bị", second), ("Vai trò", "Máy chủ vật lý"), ("Mã sao lưu", "SL-01")])?;
        add("ups", "TB-03", &[("Mã thiết bị", third), ("Ngày thay pin", &day(-1200)), ("Tuổi pin tối đa (năm)", "3")])?;
    }
    let backup: i64 = tx.query_row("SELECT id FROM register_row WHERE kind='backup' AND key='sl-01'", [], |r| r.get(0))?;
    let test = Proof {
        day: day(-40),
        tester: "Nguyễn Văn An".into(),
        result: "worked".into(),
        restored: "Một thư mục và một tệp dữ liệu mẫu".into(),
        ..Default::default()
    };
    restore::prove(&tx, now - 40 * DAY, "demo", backup, &test)?;
    tx.commit()?;
    Ok(())
}
