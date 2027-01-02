//! The words of the sample workbook that a choice may hold, each with its English.

pub(crate) type Choices = &'static [(&'static str, &'static str)];

pub(crate) const CABLES: Choices = &[
    ("Cat5e", "Cat5e"),
    ("Cat6", "Cat6"),
    ("Cat6A", "Cat6A"),
    ("Quang SM", "Fibre SM"),
    ("Quang MM", "Fibre MM"),
    ("DAC", "DAC"),
    ("Không dây", "Wireless"),
    ("Ảo", "Virtual"),
];
pub(crate) const SPEEDS: Choices = &[("100M", "100M"), ("1G", "1G"), ("2.5G", "2.5G"), ("10G", "10G"), ("25G", "25G"), ("40G", "40G"), ("100G", "100G")];
pub(crate) const LINES: Choices = &[("FTTH", "FTTH"), ("Kênh thuê riêng", "Leased line"), ("MPLS", "MPLS"), ("4G/5G", "4G/5G"), ("Vệ tinh", "Satellite")];
pub(crate) const ROLES: Choices = &[("chính", "main"), ("dự phòng", "standby"), ("chia tải", "load sharing")];
pub(crate) const WEIGHTS: Choices = &[("rất cao", "very high"), ("cao", "high"), ("vừa", "medium"), ("thấp", "low")];
pub(crate) const LOSSES: Choices = &[("dừng hẳn", "stops"), ("chậm hoặc thiếu", "slow or partly"), ("vẫn chạy", "keeps running")];
pub(crate) const DATABASES: Choices = &[
    ("SQL Server", "SQL Server"),
    ("Oracle", "Oracle"),
    ("PostgreSQL", "PostgreSQL"),
    ("MySQL", "MySQL"),
    ("MariaDB", "MariaDB"),
    ("MongoDB", "MongoDB"),
    ("SQLite", "SQLite"),
    ("Khác", "Other"),
];
pub(crate) const CORE: Choices = &[("AD DC", "AD DC"), ("DNS", "DNS"), ("DHCP", "DHCP"), ("NTP", "NTP"), ("RADIUS", "RADIUS"), ("CA", "CA"), ("VPN", "VPN")];
pub(crate) const WIFI: Choices = &[
    ("WPA3-Enterprise", "WPA3-Enterprise"),
    ("WPA2-Enterprise", "WPA2-Enterprise"),
    ("WPA3-Personal", "WPA3-Personal"),
    ("WPA2-Personal", "WPA2-Personal"),
    ("Mở có trang chào", "Open with a welcome page"),
    ("Mở", "Open"),
];
pub(crate) const RAID: Choices =
    &[("RAID 1", "RAID 1"), ("RAID 5", "RAID 5"), ("RAID 6", "RAID 6"), ("RAID 10", "RAID 10"), ("RAID-Z2", "RAID-Z2"), ("SHR", "SHR"), ("Không", "None")];
pub(crate) const MEASURES: Choices = &[
    ("CPU %", "CPU %"),
    ("Bộ nhớ %", "Memory %"),
    ("Ổ đĩa đã dùng %", "Disk used %"),
    ("Mực còn %", "Ink left %"),
    ("Pin UPS %", "UPS battery %"),
    ("Tải UPS %", "UPS load %"),
    ("Phút pin còn lại", "Battery minutes left"),
    ("Nhiệt độ °C", "Temperature °C"),
    ("Độ ẩm %", "Humidity %"),
    ("Thời gian trả lời ms", "Answer time ms"),
    ("Mất gói %", "Packet loss %"),
    ("Băng thông %", "Bandwidth %"),
    ("Cửa mở phút", "Door open minutes"),
    ("Rò nước", "Water leak"),
];
pub(crate) const SIDES: Choices = &[("cao hơn", "above"), ("thấp hơn", "below")];
pub(crate) const SUPPLIERS: Choices = &[
    ("Internet", "Internet"),
    ("Phần cứng", "Hardware"),
    ("Phần mềm", "Software"),
    ("Đám mây", "Cloud"),
    ("Bảo trì", "Maintenance"),
    ("Tên miền", "Domain names"),
    ("In ấn", "Printing"),
    ("Điện, điều hòa", "Power, cooling"),
    ("Khác", "Other"),
];
pub(crate) const CLOUDS: Choices = &[
    ("Máy ảo", "Virtual machine"),
    ("Cơ sở dữ liệu", "Database"),
    ("Lưu trữ", "Storage"),
    ("Thư và văn phòng", "Mail and office"),
    ("Website, CDN", "Website, CDN"),
    ("Sao lưu", "Backup"),
    ("Nhận dạng", "Identity"),
    ("Khác", "Other"),
];
pub(crate) const CURRENCIES: Choices = &[("VND", "VND"), ("USD", "USD"), ("EUR", "EUR"), ("SGD", "SGD")];
pub(crate) const DEVICE_KINDS: Choices = &[
    ("router", "router"),
    ("firewall", "firewall"),
    ("switch", "switch"),
    ("ap", "Wi-Fi access point"),
    ("server", "server"),
    ("blade", "blade chassis"),
    ("vm", "virtual machine"),
    ("storage", "NAS, SAN, disk shelf"),
    ("ups", "UPS"),
    ("pdu", "rack power strip"),
    ("patch", "patch panel"),
    ("kvm", "KVM console"),
    ("printer", "printer, copier"),
    ("label", "label printer"),
    ("camera", "camera"),
    ("nvr", "camera recorder"),
    ("door", "door controller"),
    ("sensor", "sensor"),
    ("plc", "PLC, production machine"),
    ("phone", "desk phone"),
    ("pbx", "phone system"),
    ("pc", "computer"),
    ("tv", "screen, TV"),
    ("other", "other"),
];
