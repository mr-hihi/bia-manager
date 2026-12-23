# Bia Manager

Management app for a billiard club. One Rust program runs on the counter PC (Windows or macOS), keeps the data and serves a web UI to that PC and to the staff phones on the club's Wi-Fi. A phone opens the app by scanning a QR code shown on the PC — there is no phone app to install. When the PC is off, phones keep opening tables, adding items and taking payment on their own, store the work locally and sync it back once the PC is up again.

## Download

The Windows executable is [`release/windows/bia-manager.exe`](release/windows/bia-manager.exe); [`release/windows/version.txt`](release/windows/version.txt) holds its version.

## Layout

| Crate | Path | Role |
|---|---|---|
| `bia-core` | `crates/core` | Domain library: ids, money, the club clock and business day, report periods, catalog types, permission codes, per-minute play pricing and bill computation. No I/O; builds for the host and for `wasm32-unknown-unknown`, so the PC and an offline phone apply the same rules. |
| `bia-server` (binary `bia-manager`) | `crates/server` | HTTP and HTTPS server, SQLite storage, sync endpoints, embedded web assets. |
| `bia-web` | `crates/web` | Browser UI (Leptos, client-side rendering) built with trunk and served by the server. |

## Toolchain

- Rust stable, 1.89 or newer (edition 2024).
- The WebAssembly target and trunk, once per machine:

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.22.2 --locked
```

## Scripts

Every script changes to the repository root first, so it runs from any directory.

| Script | What it does |
|---|---|
| `scripts/check.sh` | The gate: `cargo fmt --check`, clippy with warnings denied for the host and for `wasm32-unknown-unknown`, the unit tests, and the web build. The server steps run after the web build, because the server embeds `crates/web/dist/`. |
| `scripts/build-web.sh` | Builds the browser UI with `trunk build --release` into `crates/web/dist/`. The first run downloads the matching `wasm-bindgen` and `wasm-opt` into trunk's cache. |
| `scripts/build-windows.sh` | Builds and checks `dist/windows/bia-manager.exe` and writes its version to `dist/windows/version.txt`; runs on Windows only, see **Build for Windows**. |
| `scripts/dev.sh` | Builds the browser UI, then runs the server without opening a browser. Arguments pass through to `bia-manager`; give `--data-dir` as an absolute path, since the script runs from the repository root. The data folder holds the database `bia.db`, the daily logs `logs/bia-manager.<date>.log` and, in the default `--lan-mode https`, the club's local certificate authority and server certificate under `tls/`. |

## Build for Windows

`scripts/build-windows.sh` builds the Windows executable `dist/windows/bia-manager.exe` for the `x86_64-pc-windows-gnullvm` target. Run it in Git Bash on Windows with rustup and an llvm-mingw toolchain (its `bin` folder holds `x86_64-w64-mingw32-clang`, `llvm-windres`, `llvm-ar` and `llvm-objdump`) on the `PATH`. The browser UI cannot be built there, so run `scripts/build-web.sh` on macOS first and copy `crates/web/dist/` next to the sources; the script stops with a message when it is missing.

After the build the script prints the file format (it must be `coff-x86-64`) and the DLLs the executable imports, and fails when it needs a runtime DLL that Windows does not ship (`libunwind`, `libc++`, `libwinpthread`, `libgcc`). The executable runs on Windows 10 and 11 x64, and on Windows 11 ARM64 through its x64 emulation. The icon and the version information are embedded by `crates/server/build.rs` from `crates/server/assets/icon.ico`.

## Running on the counter PC

Starting `bia-manager` opens the app in an Edge app window (the default browser on macOS) at `http://localhost:8686/`; `--no-browser` skips that. A second start finds the running program through `/api/health`, opens the window again and exits. The page **Hệ thống** shows the version, the data folder and the backups, and switches **Tự chạy khi bật máy**, which starts the program at login (the `Run` registry key on Windows, a LaunchAgent on macOS). Once a day the program copies the database to `backups/bia-<date>.db` in the data folder, keeping the 14 newest copies, and deletes logs older than 14 days.

On its first start Windows Firewall asks whether `bia-manager` may accept connections: choose **Allow**, or the phones cannot reach the PC. Dismissing the prompt makes Windows create blocking rules for the program, which then have to be removed in Windows Defender Firewall. Starting the program from autostart or a scheduled task shows no prompt at all and creates the blocking rules the same way.

The page **Hệ thống** (Windows only) lists the firewall rules of the running `bia-manager.exe` and, when an inbound rule blocks it or none allows it, shows a warning with the button **Cho điện thoại kết nối**. The button asks Windows for administrator rights (the UAC dialog appears on the PC's screen), deletes the program's inbound rules and adds an inbound Allow rule for its HTTP and HTTPS ports. The same by hand, in a PowerShell window opened as administrator (replace the path and the ports):

```powershell
Get-NetFirewallApplicationFilter -Program "C:\BiaManager\bia-manager.exe" | Get-NetFirewallRule | Format-Table DisplayName, Enabled, Direction, Action, Profile
netsh advfirewall firewall delete rule name=all dir=in "program=C:\BiaManager\bia-manager.exe"
netsh advfirewall firewall add rule name=BiaManager dir=in action=allow "program=C:\BiaManager\bia-manager.exe" enable=yes profile=any protocol=TCP "localport=8686,8687"
```

The first command lists the rules of the executable; look for an enabled inbound rule whose `Action` is `Block`. The page reads the same listing through PowerShell as numbers (`Enabled`, `Direction`, `Action`, `Profile`), so it works in any Windows display language. It counts only rules that cover TCP and a network profile the PC is connected to now, so an Allow rule for private networks does not help while the Wi-Fi is classed as public.

## The club's own details

The program ships with a made-up sample club. A real club's name, phone, address, tables, prices and menu are never part of the source or the executable; there are two ways to set them:

- On the settings pages (**Thông tin quán**, **Bàn**, **Khung giá giờ**, **Thực đơn**…), at any time.
- All at once before the first start: copy `crates/server/seed/shop-config.json`, edit it and save it as `shop-config.json` in the data folder. It is read only while the database is still empty; a file that cannot be read stops the start instead of loading the sample.

## Moving the data folder

The data lives in `%LOCALAPPDATA%\BiaManager` on Windows (`~/Library/Application Support/BiaManager` on macOS) until the director types another folder under **Nơi lưu dữ liệu** on the page **Hệ thống**. The server copies the database, the backups, the certificates under `tls/` and `shop-config.json` to the new folder and goes on there at once, without a restart or a new sign-in; phones keep their certificate. If anything fails, the program stays on the old folder and removes what it had copied.

- The old folder keeps its data: the database becomes `backups/truoc-khi-chuyen-<time>.db`, which **Nhập dữ liệu từ file** accepts. The program never deletes it. The log of the current run also stays in the old folder until the next start.
- The new folder must be a full path on a disk of this PC. A network path or a drive letter of a network share, a whole disk, a folder inside the current one and any folder that is not empty are refused, except the default folder, to which the data can always move back. Folders synced by Google Drive or OneDrive are not detected; do not use them, because they can damage a live SQLite database.
- The new folder is created anew and restricted to the account that runs the program, because the data holds salaries, password hashes and the key of the certificate authority. A disk without access control, such as exFAT, cannot be restricted: every account of the PC can read the data there, and the log records a warning.
- The choice is kept in `BiaManager-data-dir.txt` beside the default folder. When the chosen folder has no database at the start, for example because its disk is unplugged, the program shows a message and stops instead of opening an empty club. If that disk is lost, delete the file, start again and import a backup.
- `--data-dir` wins over the choice and hides the form, so a program started by `scripts/dev.sh --data-dir` never touches the real one.

## Exporting and importing all the data

The page **Hệ thống** has **Xuất dữ liệu** and **Nhập dữ liệu từ file**, for the director only. The export is one `.db` file with everything in the database: bills, menu and photos, stock, customers, staff accounts (passwords hashed), payroll and settings. It does not hold the certificates under `tls/`, so phones install the certificate again when the club moves to another PC.

An import replaces the whole database; it does not merge. The server first checks that the file is an export of this program and not of a newer version, keeps the current data as `backups/truoc-khi-nhap-<time>.db`, then loads the file and signs everyone out. When the file has no active director, the one who imports it keeps their account. Keep export files private and never commit them.

## Updating the program

On Windows, the page **Hệ thống** tells the director whether a newer version exists. When the page opens, or on **Kiểm tra bản mới**, the server reads `version.txt` from this repository and compares it with its own version:

- `https://raw.githubusercontent.com/mr-hihi/bia-manager/main/release/windows/version.txt`
- `https://raw.githubusercontent.com/mr-hihi/bia-manager/main/release/windows/bia-manager.exe`

**Cập nhật phần mềm** is enabled only when that version is higher. Nothing updates on its own: after a confirmation the server downloads `bia-manager.exe`, checks that the file is the x64 Windows program of this app, puts it in place of the running one and starts it again with the same arguments. The data folder is not touched, and phones keep working during the restart.

The previous program stays beside the new one as `bia-manager.exe.old`. If the new version exits before it answers, the server puts the previous one back and starts it, and the page shows a warning; the version that failed stays as `bia-manager.exe.failed` until the next update and the log records why. To go back by hand, close the program, delete `bia-manager.exe` and rename `bia-manager.exe.old` to `bia-manager.exe`.

Both links are fixed in the program, so no setting can point the counter PC at another file. The download is not signed: whoever can push to `main` decides what the counter PC runs.

To publish a version:

1. Raise `version` under `[workspace.package]` in `Cargo.toml`. A build that keeps the old number is never offered.
2. Build with `scripts/build-windows.sh`.
3. Copy `bia-manager.exe` and `version.txt` from `dist/windows/` to `release/windows/`, and push both to `main` in one commit. GitHub caches the raw files for about five minutes.

A program older than 0.2.0 has no version check. On such a PC, paste the `bia-manager.exe` link above into **Link tải bản mới** on the page **Hệ thống**, save it and press **Cập nhật phần mềm** once.

## Phones on the LAN

With the default `--lan-mode https`, the PC serves the app over HTTPS on port 8687 (`--https-port`) with a certificate signed by a certificate authority the server creates in its data folder. Each phone installs that authority once: it opens `http://<PC IP>:8686/setup`, downloads the certificate and follows the iPhone or Android steps on that page. After that the phone opens `https://<PC IP>:8687/`, where the browser caches the app so it still opens when the PC is off. The page **Kết nối điện thoại** on the PC shows both addresses as QR codes. `--lan-mode http` skips the certificate and serves phones over plain HTTP, but then a phone cannot open the app while the PC is off.
