# Cài SR Ops Center trên Windows Server

Khoảng 10 phút. Máy chủ không cần internet. Cần Windows Server 2022 hoặc 2025 có IIS, và một tài khoản quản trị của máy đó.

> **Nên cài ngoài giờ làm việc.** Nếu máy chưa có mô-đun ASP.NET Core của Microsoft, IIS sẽ thay tiến trình của mọi site một lần khi mô-đun được cài. Không yêu cầu nào bị mất, nhưng phần mềm chỉ giữ đăng nhập trong bộ nhớ sẽ bắt người dùng đăng nhập lại. Các lần cập nhật sau không gây ra việc này.

**1. Tải hai tệp và chép vào máy chủ**
- `sr-ops-center-<phiên bản>-amd64.zip` ở [trang phát hành](https://github.com/vzeturn/sr-ops-center/releases). Bấm chuột phải vào tệp, chọn **Properties**, đánh dấu **Unblock**, rồi giải nén.
- [Hosting Bundle của Microsoft](https://dotnet.microsoft.com/download/dotnet/10.0) (`dotnet-hosting-…-win.exe`). Đặt tệp này cạnh `install.ps1`, không cần tự chạy.

**2. Xem trước rồi cài.** Mở PowerShell bằng **Run as administrator**, vào thư mục vừa giải nén:

    powershell -ExecutionPolicy Bypass -File .\install.ps1 -Check
    powershell -ExecutionPolicy Bypass -File .\install.ps1

Lệnh đầu chỉ nêu những gì còn thiếu và những gì sẽ làm, chưa thay đổi gì. Thiếu IIS thì thêm `-AddWindowsFeatures`; cổng 3274 đã có phần mềm khác dùng thì thêm `-Port 3275`. Khi xong, màn hình hiện **địa chỉ** và **mã cài đặt**.

**3. Mở địa chỉ đó, bấm "Tôi có mã cài đặt" và gõ mã.** Làm lần lượt từng bước: ai được vào (nhóm Windows có sẵn là đủ), khóa khẩn cấp ghi ra giấy, thiết bị đầu tiên.

![Trang cài đặt lần đầu](pictures/desk-setup.png)

**4. Đưa lên TV.** Vào **Màn hình TV**, tạo một màn hình và mở địa chỉ của nó trên TV. TV không cần đăng nhập và chỉ xem được.

![Sáu trang TV với dữ liệu mẫu](pictures/wall.png)

**Lấy dữ liệu cũ của kuma-dash hoặc grc-dashboard.** Lệnh đầu chỉ xem và đếm, lệnh sau mới nhập; tệp cũ không bị sửa:

    & "C:\Program Files\SR Ops Center\bin\sr-ops-service.exe" old D:\kuma-dash.db
    & "C:\Program Files\SR Ops Center\bin\sr-ops-service.exe" old D:\kuma-dash.db go

**Quay về một bản sao:** dữ liệu được sao mỗi đêm vào `C:\ProgramData\SR Ops Center\copies`. Lệnh dưới đây giữ lại dữ liệu đang có (3 bản mới nhất) rồi mới thay. Những gì ghi sau bản sao đó sẽ mất; quyền của người dùng, khóa, màn hình và các kết nối đã tắt giữ nguyên như hiện tại, mọi người đăng nhập lại. Nếu dữ liệu đang có bị hỏng thì các phần này cũng lấy theo bản sao:

    & "C:\Program Files\SR Ops Center\bin\sr-ops-service.exe" back "C:\ProgramData\SR Ops Center\copies\<tệp>.db"
    Restart-Service SROpsCenter

**Cập nhật:** giải nén bản mới và chạy lại `install.ps1`. Dữ liệu được sao ra trước; bản mới không chạy được thì máy tự quay về bản cũ. **Gỡ:** chạy `uninstall.ps1`; dữ liệu vẫn được giữ lại.
