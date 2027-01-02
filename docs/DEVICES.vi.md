# Thêm thiết bị của bạn, mỗi loại một cái

[English](DEVICES.md)

Có hai bước, bước thứ hai có thể bỏ qua:

1. **Khai thiết bị: tên và địa chỉ.** Từ lúc đó thiết bị được hỏi mỗi phút: còn hay mất, tỷ lệ mất gói, thời gian trả lời so với bình thường, số lần rớt, và thiết bị nào hay rớt cùng lúc. Thiết bị chỉ ping được thì chỉ cần bước này.
2. **Tài khoản chỉ đọc.** Khi có, phần mềm đọc thêm bên trong: mực, pin, ổ đĩa, cổng mạng. Chỉ gõ tài khoản trong trang **Device connections**. Tài khoản được lưu mã hóa và không bao giờ hiện lại. Phần mềm không thay đổi gì trên thiết bị.

Khi có tài khoản, phần mềm tự làm thêm hai việc. Switch có LLDP hoặc CDP cho biết thiết bị nào cắm vào cổng nào, và bản đồ vẽ được các dây đó. Thiết bị tự báo cần người xử lý (kẹt giấy, UPS đang chạy pin, hỏng ổ đĩa) thì mở một sự cố, giống như thiết bị không trả lời.

## Bước 1, giống nhau cho mọi loại
| Cách | Ở đâu |
|---|---|
| Danh sách địa chỉ | **Tìm thiết bị**: mỗi dòng một địa chỉ, rồi cổng, rồi tên. Trang cho xem trước sẽ gửi gì tới đâu; chỉ hỏi đúng các địa chỉ và cổng đó, lần lượt từng cái. Đánh dấu thiết bị muốn nhận |
| Cả danh sách | **Edit the map** > **Device list** > **Take in a list (CSV)**. Dòng đầu: `name,type,address,maker,model` |
| Từng cái | **Edit the map** > **Device list** > **Register a device** |

Sau đó kéo thiết bị từ **Not on the map** vào đúng chỗ trên tầng hoặc vào tủ rack, rồi bấm **Publish**.

## Bước 2, theo từng loại
| Loại | Làm trên thiết bị hoặc bộ điều khiển | Chọn trong **Device connections** | Sẽ thấy thêm |
|---|---|---|---|
| Switch, router, tường lửa | Người dùng SNMP 3 chỉ đọc, mức authPriv. Không có bản 3: community chỉ đọc, không dùng "public", chỉ cho máy chủ này hỏi | **SNMP 3** hoặc **SNMP 2c / 1**. MikroTik dùng RouterOS 7: **MikroTik** | Từng cổng và tốc độ, CPU, bộ nhớ, model, firmware |
| Wi-Fi có bộ điều khiển | Tài khoản chỉ xem trên bộ điều khiển và API key của nó. Một tài khoản cho tất cả AP | **UniFi Network**, **TP-Link Omada**, **Cisco Meraki**. Aruba Instant và Ruckus: **SNMP** | Trạng thái từng AP, số máy đang dùng, model, firmware |
| Máy in mạng | SNMP chỉ đọc, bật trong trang web của máy in | **SNMP 3** hoặc **SNMP 2c / 1**; một kết nối nhận nhiều địa chỉ, ví dụ `192.0.2.40, 192.0.2.41` | Mực, trống, giấy, số trang, lỗi |
| UPS | SNMP chỉ đọc, bật trong card mạng của UPS | **SNMP 3** hoặc **SNMP 2c / 1** | Pin, tải, số phút còn lại, đang chạy bằng pin |
| NAS | SNMP chỉ đọc, bật trong bảng điều khiển của NAS | **SNMP 3** hoặc **SNMP 2c / 1** | Dung lượng từng ổ, CPU, bộ nhớ |
| Máy chủ | Dịch vụ SNMP chỉ đọc | **SNMP 3** hoặc **SNMP 2c / 1** | CPU, bộ nhớ, dung lượng từng ổ |
| Phần cứng máy chủ HPE iLO 5, 6, Dell iDRAC 8, 9 | Người dùng quyền **Read Only** trên iLO hoặc iDRAC | **HPE iLO, Dell iDRAC (Redfish)** | Nhiệt độ, quạt, nguồn, từng ổ đĩa, số máy; iLO 7 và iDRAC 10 chưa đọc phần nhiệt độ và nguồn |
| VMware ESXi, vCenter từ 6.5 | Người dùng có vai trò **Read-only** ở gốc | **VMware ESXi, vCenter** | Từng máy chủ và máy ảo, CPU, bộ nhớ, datastore, cảm biến |

Trang của mỗi loại chỉ rõ phải bấm gì trên thiết bị. Lưu xong thì bấm **Test connection**: trang báo tài khoản có được nhận không và đọc được gì.

## Đã thử trên cái gì
Tất cả đã thử với thiết bị giả lập và câu trả lời ghi sẵn. **Chưa loại nào được thử trên thiết bị thật hoặc tài khoản thật.** Trang của từng loại cũng ghi như vậy. Nếu thiết bị nào đọc sai, bản đồ vẫn cho biết nó còn trả lời hay không.

## Tin nhắn của thiết bị (syslog)
1. Thiết bị phải có trong danh sách, đúng địa chỉ nó gửi đi. Tin của máy khác chỉ được đếm.
2. Trong **Settings** đặt **Receive syslog** thành `on` (cổng 514, UDP và TCP). Trên Windows phải cho phép cổng này của dịch vụ trong Windows Firewall.
3. Trên thiết bị, gửi nhật ký đến địa chỉ của máy chủ này (ví dụ `192.0.2.10`):

| Thiết bị | Gõ gì |
|---|---|
| Cisco IOS | `logging host 192.0.2.10` và `logging trap informational` |
| MikroTik | `/system logging action add name=ops target=remote remote=192.0.2.10` rồi `/system logging add topics=info action=ops` |
| Fortinet | `config log syslogd setting`, `set status enable`, `set server "192.0.2.10"`, `end` |
| UniFi | Trong bộ điều khiển, phần thiết lập nhật ký hệ thống cho máy chủ SIEM hoặc syslog |
| Linux | Trong rsyslog: `*.* @192.0.2.10:514` |

Các dòng lệnh này chưa được thử trên thiết bị thật. Tin nhận được nằm ở **Device messages**.
