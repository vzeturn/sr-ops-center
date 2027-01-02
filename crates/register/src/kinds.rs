//! The one description of what the register keeps. Forms, lists, CSV, the search and the importer are all made from it.
//! Sheet and column names are those of the sample workbook; the importer finds a column by its Vietnamese head.

use crate::choices::*;

pub enum Type {
    Text,
    /// Text of more than one line.
    Long,
    Number {
        least: f64,
        most: f64,
        whole: bool,
    },
    /// "2027-01-31".
    Date,
    YesNo,
    /// Vietnamese (what is stored) and English.
    Choice(&'static [(&'static str, &'static str)]),
    /// The code of a row of the kind with this id.
    Ref(&'static str),
    /// A device of the product.
    Device,
}

pub struct Field {
    pub key: &'static str,
    pub vi: &'static str,
    pub en: &'static str,
    pub kind: Type,
    pub need: bool,
}

pub struct Kind {
    pub id: &'static str,
    /// The name of the sheet.
    pub vi: &'static str,
    pub en: &'static str,
    /// The Vietnamese head of the code column.
    pub code: &'static str,
    /// The key of the field that names a row; empty if the code has to do.
    pub title: &'static str,
    pub fields: &'static [Field],
}

impl Kind {
    /// A row of this kind is about one device, which its code names: one row for a device.
    pub fn of_device(&self) -> bool {
        self.code != "Mã"
    }

    pub fn field(&self, key: &str) -> Option<&'static Field> {
        self.fields.iter().find(|f| f.key == key)
    }
}

/// By its id or by the name of its sheet.
pub fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == name || k.vi == name)
}

const fn f(key: &'static str, vi: &'static str, en: &'static str, kind: Type) -> Field {
    Field { key, vi, en, kind, need: false }
}

const fn need(key: &'static str, vi: &'static str, en: &'static str, kind: Type) -> Field {
    Field { key, vi, en, kind, need: true }
}

const fn whole(least: f64, most: f64) -> Type {
    Type::Number { least, most, whole: true }
}

const fn number(least: f64, most: f64) -> Type {
    Type::Number { least, most, whole: false }
}

const fn k(id: &'static str, vi: &'static str, en: &'static str, title: &'static str, fields: &'static [Field]) -> Kind {
    Kind { id, vi, en, code: "Mã", title, fields }
}

const fn dk(id: &'static str, vi: &'static str, en: &'static str, fields: &'static [Field]) -> Kind {
    Kind { id, vi, en, code: "Mã thiết bị", title: "device", fields }
}

const NOTE: Field = f("note", "Ghi chú", "Note", Type::Long);
const NAME: Field = need("name", "Tên", "Name", Type::Text);
const BUILDING: Field = f("building", "Mã tòa nhà", "Building code", Type::Ref("building"));
const VLAN: Field = f("vlan", "Mã VLAN", "VLAN code", Type::Ref("vlan"));
const SUPPLIER: Field = f("supplier", "Mã nhà cung cấp", "Supplier code", Type::Ref("supplier"));
const CONTRACT: Field = f("contract", "Mã hợp đồng", "Contract code", Type::Ref("contract"));
const BACKUP: Field = f("backup", "Mã sao lưu", "Backup code", Type::Ref("backup"));
const OWNER: Field = f("owner", "Người phụ trách", "Person responsible", Type::Ref("person"));
const REMIND: Field = f("remind", "Nhắc trước (ngày)", "Remind days before", whole(0.0, 730.0));
const DEVICE: Field = need("device", "Mã thiết bị", "Device code", Type::Device);

pub const KINDS: &[Kind] = &[
    k(
        "person",
        "Người phụ trách",
        "People",
        "name",
        &[
            need("name", "Họ tên", "Full name", Type::Text),
            f("department", "Bộ phận", "Department", Type::Text),
            f("role", "Vai trò", "Role", Type::Text),
            f("email", "Email", "E-mail", Type::Text),
            f("phone", "Điện thoại", "Phone", Type::Text),
            f("deputy", "Người thay", "Deputy", Type::Ref("person")),
            NOTE,
        ],
    ),
    k(
        "building",
        "Tòa nhà",
        "Buildings",
        "address",
        &[f("address", "Địa chỉ", "Address", Type::Text), OWNER, f("hours", "Giờ làm việc", "Working hours", Type::Text), NOTE],
    ),
    k("floor", "Tầng", "Floors", "", &[NOTE]),
    k("room", "Phòng", "Rooms", "", &[f("keys", "Người giữ chìa khóa", "Keeps the key", Type::Ref("person")), NOTE]),
    k("rack", "Tủ rack", "Racks", "", &[NOTE]),
    k(
        "device",
        "Thiết bị",
        "Devices",
        "name",
        &[
            need("name", "Tên", "Name", Type::Device),
            f("mac", "MAC", "MAC", Type::Text),
            VLAN,
            SUPPLIER,
            f("bought", "Ngày mua", "Bought on", Type::Date),
            f("warranty", "Hết bảo hành", "Warranty until", Type::Date),
        ],
    ),
    k(
        "vlan",
        "VLAN",
        "VLANs",
        "name",
        &[
            need("number", "Số VLAN", "VLAN number", whole(1.0, 4094.0)),
            NAME,
            BUILDING,
            f("purpose", "Mục đích", "Purpose", Type::Text),
            f("reach", "Được đi tới đâu", "May reach", Type::Text),
            NOTE,
        ],
    ),
    k(
        "range",
        "Dải IP",
        "IP ranges",
        "range",
        &[
            need("range", "Dải", "Range", Type::Text),
            VLAN,
            BUILDING,
            f("gateway", "Cổng ra", "Gateway", Type::Text),
            f("dhcp_from", "DHCP từ", "DHCP from", Type::Text),
            f("dhcp_to", "DHCP đến", "DHCP to", Type::Text),
            f("dns", "Máy chủ DNS", "DNS server", Type::Text),
            NOTE,
        ],
    ),
    k(
        "line",
        "Đường internet",
        "Internet lines",
        "name",
        &[
            NAME,
            need("building", "Mã tòa nhà", "Building code", Type::Ref("building")),
            SUPPLIER,
            f("type", "Loại đường", "Type of line", Type::Choice(LINES)),
            f("role", "Vai trò", "Role", Type::Choice(ROLES)),
            f("down", "Xuống (Mbps)", "Down (Mbps)", number(0.0, 1e6)),
            f("up", "Lên (Mbps)", "Up (Mbps)", number(0.0, 1e6)),
            f("public_ip", "IP công cộng", "Public IP", Type::Text),
            f("device", "Mã thiết bị đấu vào", "Connected to device", Type::Device),
            f("port", "Cổng", "Port", Type::Text),
            CONTRACT,
            NOTE,
        ],
    ),
    k(
        "cable",
        "Nối cổng",
        "Cables between ports",
        "label",
        &[
            need("a", "Mã thiết bị A", "Device A", Type::Device),
            need("port_a", "Cổng A", "Port A", Type::Text),
            need("b", "Mã thiết bị B", "Device B", Type::Device),
            f("port_b", "Cổng B", "Port B", Type::Text),
            f("cable", "Loại cáp", "Cable type", Type::Choice(CABLES)),
            f("speed", "Tốc độ", "Speed", Type::Choice(SPEEDS)),
            f("label", "Nhãn dây", "Cable label", Type::Text),
            f("vlans", "VLAN đi qua", "VLANs carried", Type::Text),
            NOTE,
        ],
    ),
    dk(
        "server",
        "Máy chủ và máy ảo",
        "Servers and virtual machines",
        &[
            DEVICE,
            f("role", "Vai trò", "Role", Type::Text),
            f("os", "Hệ điều hành", "Operating system", Type::Text),
            f("cpu", "CPU (nhân)", "CPU (cores)", whole(1.0, 1024.0)),
            f("ram", "RAM (GB)", "RAM (GB)", number(0.5, 16384.0)),
            f("disk", "Ổ đĩa (GB)", "Disk (GB)", number(1.0, 1e7)),
            f("patched", "Ngày vá gần nhất", "Last patched", Type::Date),
            f("managed", "Cách quản trị", "How it is managed", Type::Text),
            f("hardware", "Địa chỉ quản lý phần cứng", "Hardware management address", Type::Text),
            BACKUP,
            NOTE,
        ],
    ),
    k(
        "storage",
        "Lưu trữ",
        "Storage",
        "name",
        &[
            DEVICE,
            need("name", "Tên ổ", "Volume name", Type::Text),
            f("raid", "RAID", "RAID", Type::Choice(RAID)),
            f("size", "Dung lượng (GB)", "Size (GB)", number(1.0, 1e8)),
            f("used", "Đã dùng (%)", "Used (%)", number(0.0, 100.0)),
            f("use", "Dùng cho", "Used for", Type::Text),
            NOTE,
        ],
    ),
    k(
        "backup",
        "Sao lưu",
        "Backups",
        "name",
        &[
            NAME,
            f("source", "Mã thiết bị nguồn", "Source device", Type::Device),
            f("software", "Phần mềm", "Software", Type::Text),
            f("target", "Mã thiết bị đích", "Target device", Type::Device),
            f("second", "Bản thứ hai ở đâu", "Where the second copy is", Type::Text),
            f("schedule", "Lịch", "Schedule", Type::Text),
            f("keep", "Giữ (ngày)", "Kept (days)", whole(1.0, 36500.0)),
            f("tried", "Lần thử khôi phục", "Restore tried on", Type::Date),
            OWNER,
            NOTE,
        ],
    ),
    dk(
        "ups",
        "UPS",
        "UPS",
        &[
            DEVICE,
            f("va", "Công suất (VA)", "Capacity (VA)", whole(100.0, 1e6)),
            f("runtime", "Phút chạy khi đầy tải", "Minutes at full load", number(0.0, 1e4)),
            f("battery", "Ngày thay pin", "Battery changed on", Type::Date),
            f("life", "Tuổi pin tối đa (năm)", "Largest battery age (years)", whole(1.0, 20.0)),
            f("input", "Nguồn vào", "Power input", Type::Text),
            NOTE,
        ],
    ),
    k(
        "power",
        "Cấp điện",
        "Power feeds",
        "",
        &[
            need("from", "Mã nguồn điện", "Power source", Type::Device),
            need("to", "Mã thiết bị nhận điện", "Device fed", Type::Device),
            f("outlet", "Ngõ ra", "Outlet", Type::Text),
            NOTE,
        ],
    ),
    k(
        "sensor",
        "Cảm biến và IoT",
        "Sensors and IoT",
        "name",
        &[
            DEVICE,
            need("measure", "Đại lượng", "Quantity", Type::Choice(MEASURES)),
            f("low", "Mức thấp", "Lower level", number(-1000.0, 1e5)),
            f("high", "Mức cao", "Upper level", number(-1000.0, 1e5)),
            f("protocol", "Giao thức", "Protocol", Type::Text),
            f("name", "Tên trong hệ thống gốc", "Name in its own system", Type::Text),
            NOTE,
        ],
    ),
    dk(
        "printer",
        "Máy in",
        "Printers",
        &[
            DEVICE,
            f("colour", "In màu", "Colour", Type::YesNo),
            f("toner", "Mã mực", "Ink code", Type::Text),
            f("spare", "Số hộp dự trữ", "Spare cartridges", whole(0.0, 1000.0)),
            f("used_by", "Bộ phận dùng", "Used by department", Type::Text),
            CONTRACT,
            NOTE,
        ],
    ),
    dk(
        "camera",
        "Camera",
        "Cameras",
        &[
            DEVICE,
            f("recorder", "Mã đầu ghi", "Recorder", Type::Device),
            f("channel", "Kênh", "Channel", whole(1.0, 1024.0)),
            f("resolution", "Độ phân giải", "Resolution", Type::Text),
            f("keep", "Giữ hình (ngày)", "Pictures kept (days)", whole(1.0, 3650.0)),
            f("view", "Nhìn vào đâu", "Looks at", Type::Text),
            NOTE,
        ],
    ),
    k(
        "wifi",
        "Wi-Fi",
        "Wi-Fi networks",
        "ssid",
        &[
            need("ssid", "Tên mạng (SSID)", "Network name (SSID)", Type::Text),
            BUILDING,
            VLAN,
            f("security", "Bảo mật", "Security", Type::Choice(WIFI)),
            f("band", "Băng tần", "Band", Type::Text),
            f("for", "Dành cho", "For whom", Type::Text),
            f("readlink", "Mã kết nối đọc", "Read connection code", Type::Ref("readlink")),
            NOTE,
        ],
    ),
    k("check", "Kiểm dịch vụ", "Service checks", "", &[f("application", "Mã ứng dụng", "Application code", Type::Ref("application")), NOTE]),
    k(
        "application",
        "Ứng dụng",
        "Applications",
        "name",
        &[
            NAME,
            f("weight", "Mức quan trọng", "Importance", Type::Choice(WEIGHTS)),
            f("users", "Người dùng", "Users", Type::Text),
            f("url", "Địa chỉ mở", "Address to open", Type::Text),
            OWNER,
            SUPPLIER,
            f("down", "Dừng tối đa (giờ)", "Longest stop (hours)", number(0.0, 1e4)),
            f("loss", "Mất dữ liệu tối đa (giờ)", "Most data lost (hours)", number(0.0, 1e4)),
            NOTE,
        ],
    ),
    k(
        "depends",
        "Phụ thuộc",
        "What applications depend on",
        "",
        &[
            need("application", "Mã ứng dụng", "Application code", Type::Ref("application")),
            f("device", "Cần thiết bị", "Needs device", Type::Device),
            f("database", "Cần cơ sở dữ liệu", "Needs database", Type::Ref("database")),
            f("needs", "Cần ứng dụng", "Needs application", Type::Ref("application")),
            f("cloud", "Cần đám mây", "Needs cloud", Type::Ref("cloud")),
            need("lost", "Khi bị mất", "When it is gone", Type::Choice(LOSSES)),
            NOTE,
        ],
    ),
    k(
        "database",
        "Cơ sở dữ liệu",
        "Databases",
        "name",
        &[
            NAME,
            need("system", "Hệ", "System", Type::Choice(DATABASES)),
            f("version", "Phiên bản", "Version", Type::Text),
            f("device", "Mã thiết bị", "Device code", Type::Device),
            f("instance", "Tên phiên chạy", "Instance name", Type::Text),
            f("port", "Cổng", "Port", whole(1.0, 65535.0)),
            f("size", "Dung lượng (GB)", "Size (GB)", number(0.0, 1e7)),
            BACKUP,
            OWNER,
            NOTE,
        ],
    ),
    k(
        "core",
        "AD DNS DHCP",
        "Directory, DNS, DHCP",
        "scope",
        &[
            need("service", "Dịch vụ", "Service", Type::Choice(CORE)),
            f("device", "Mã thiết bị", "Device code", Type::Device),
            f("role", "Vai trò", "Role", Type::Choice(ROLES)),
            f("scope", "Tên miền hoặc phạm vi", "Domain or scope", Type::Text),
            f("detail", "Chi tiết", "Detail", Type::Text),
            NOTE,
        ],
    ),
    k(
        "domain",
        "Tên miền",
        "Domain names",
        "name",
        &[
            need("name", "Tên miền", "Domain name", Type::Text),
            f("supplier", "Mã nhà cung cấp", "Registrar (supplier code)", Type::Ref("supplier")),
            f("expiry", "Ngày hết hạn", "Expires on", Type::Date),
            f("auto", "Tự gia hạn", "Renews by itself", Type::YesNo),
            f("dns", "DNS quản lý ở đâu", "Where DNS is managed", Type::Text),
            OWNER,
            REMIND,
            NOTE,
        ],
    ),
    k(
        "certificate",
        "Chứng chỉ",
        "Certificates that no check reads",
        "name",
        &[
            NAME,
            f("where", "Dùng ở đâu", "Where used", Type::Text),
            f("issuer", "Nơi cấp", "Issuer", Type::Text),
            f("expiry", "Ngày hết hạn", "Expires on", Type::Date),
            REMIND,
            OWNER,
            NOTE,
        ],
    ),
    k(
        "cloud",
        "Đám mây",
        "Cloud",
        "name",
        &[
            need("provider", "Nhà cung cấp", "Provider", Type::Text),
            need("type", "Loại", "Type", Type::Choice(CLOUDS)),
            f("name", "Tên tài nguyên", "Resource name", Type::Text),
            f("region", "Vùng", "Region", Type::Text),
            f("use", "Dùng cho", "Used for", Type::Text),
            f("account", "Tên gọi tài khoản", "Account name", Type::Text),
            f("cost", "Chi phí mỗi tháng", "Cost a month", number(0.0, 1e12)),
            f("currency", "Tiền tệ", "Currency", Type::Choice(CURRENCIES)),
            OWNER,
            NOTE,
        ],
    ),
    k(
        "threshold",
        "Ngưỡng mong muốn",
        "Wanted levels",
        "",
        &[
            f("type", "Cho loại", "For kind of device", Type::Choice(DEVICE_KINDS)),
            f("device", "Cho thiết bị", "For device", Type::Device),
            need("measure", "Đại lượng", "Quantity", Type::Choice(MEASURES)),
            need("side", "Chiều", "Direction", Type::Choice(SIDES)),
            f("warn", "Mức nhắc", "Warning level", number(-1000.0, 1e6)),
            f("urgent", "Mức khẩn", "Urgent level", number(-1000.0, 1e6)),
            f("minutes", "Kéo dài (phút)", "Lasting (minutes)", whole(0.0, 1440.0)),
            NOTE,
        ],
    ),
    k(
        "supplier",
        "Nhà cung cấp",
        "Suppliers",
        "name",
        &[
            NAME,
            f("type", "Loại", "Type", Type::Choice(SUPPLIERS)),
            f("contact", "Người liên hệ", "Contact person", Type::Text),
            f("phone", "Điện thoại hỗ trợ", "Support phone", Type::Text),
            f("email", "Email", "E-mail", Type::Text),
            f("hours", "Giờ hỗ trợ", "Support hours", Type::Text),
            f("customer", "Mã khách hàng", "Customer number", Type::Text),
            NOTE,
        ],
    ),
    k(
        "contract",
        "Hợp đồng",
        "Contracts",
        "subject",
        &[
            need("supplier", "Mã nhà cung cấp", "Supplier code", Type::Ref("supplier")),
            need("subject", "Nội dung", "Subject", Type::Text),
            f("number", "Số hợp đồng", "Contract number", Type::Text),
            f("from", "Từ ngày", "From", Type::Date),
            f("to", "Đến ngày", "Until", Type::Date),
            f("value", "Giá trị mỗi năm", "Value a year", number(0.0, 1e13)),
            f("currency", "Tiền tệ", "Currency", Type::Choice(CURRENCIES)),
            REMIND,
            f("promise", "Cam kết xử lý", "Promised handling", Type::Text),
            OWNER,
            NOTE,
        ],
    ),
    k(
        "licence",
        "Bản quyền",
        "Licences",
        "name",
        &[
            need("name", "Tên phần mềm", "Software", Type::Text),
            SUPPLIER,
            f("bought", "Số lượng mua", "Number bought", whole(0.0, 1e6)),
            f("in_use", "Đang dùng", "In use", whole(0.0, 1e6)),
            f("counted", "Cách tính", "How counted", Type::Text),
            f("until", "Hết hạn", "Expires on", Type::Date),
            f("stored", "Mã kích hoạt cất ở đâu", "Where the activation code is kept", Type::Text),
            NOTE,
        ],
    ),
    k(
        "readlink",
        "Kết nối đọc",
        "Read connections",
        "",
        &[f("made", "Đã tạo tài khoản", "Account made", Type::YesNo), f("keeper", "Người giữ mật khẩu", "Who keeps the password", Type::Ref("person")), NOTE],
    ),
];
