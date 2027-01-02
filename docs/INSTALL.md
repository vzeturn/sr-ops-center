# Installing SR Ops Center on Windows Server

About 10 minutes. The server needs no internet. You need Windows Server 2022 or 2025 with IIS, and an administrator account of that server.

> **Best done outside working hours.** If the server has no ASP.NET Core Module of Microsoft yet, IIS gives every site a fresh worker process once when the module goes in. No request is lost, but programs that keep sign-ins only in memory ask their users to sign in again. Later updates do not do this.

**1. Download two files and copy them to the server**
- `sr-ops-center-<version>-amd64.zip` from [the releases](https://github.com/vzeturn/sr-ops-center/releases). Right-click it, **Properties**, tick **Unblock**, then unpack it.
- [The Hosting Bundle of Microsoft](https://dotnet.microsoft.com/download/dotnet/10.0) (`dotnet-hosting-…-win.exe`). Put it beside `install.ps1`; do not start it yourself.

**2. Look first, then install.** Open PowerShell with **Run as administrator** in the unpacked folder:

    powershell -ExecutionPolicy Bypass -File .\install.ps1 -Check
    powershell -ExecutionPolicy Bypass -File .\install.ps1

The first command only names what is missing and what will be done. Without IIS add `-AddWindowsFeatures`; if port 3274 is in use add `-Port 3275`. At the end it shows the **address** and the **setup code**.

**3. Open that address, choose "I have the setup code" and type the code.** Go through the steps: who may come in (a Windows group you already have is enough), the emergency key on paper, the first device.

![The setup](pictures/desk-setup.png)

**4. Onto the TV.** Under **TV screens** make a screen and open its address on the TV. It needs no sign-in and can only show.

![The six wall pages with example data](pictures/wall.png)

**Data of kuma-dash or grc-dashboard.** The first command only looks and counts, the second takes it in; the old file is not changed:

    & "C:\Program Files\SR Ops Center\bin\sr-ops-service.exe" old D:\kuma-dash.db
    & "C:\Program Files\SR Ops Center\bin\sr-ops-service.exe" old D:\kuma-dash.db go

**Back to a copy:** the data is copied every night to `C:\ProgramData\SR Ops Center\copies`. This keeps the data of now (the newest 3 are kept) and then replaces it. What was written after that copy is gone; people's rights, keys, screens and switched-off links stay as they are now, and everybody signs in again. If the data of now is damaged, these too are those of the copy:

    & "C:\Program Files\SR Ops Center\bin\sr-ops-service.exe" back "C:\ProgramData\SR Ops Center\copies\<file>.db"
    Restart-Service SROpsCenter

**Update:** unpack the new version and start `install.ps1` again. The data is copied first; if the new version does not work, the old one comes back. **Remove:** `uninstall.ps1`; the data stays.
