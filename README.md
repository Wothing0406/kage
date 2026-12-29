<div align="center">

# Kage

**An ultra-lightweight Dynamic Island for Windows 10/11 — written in pure Rust.**

**~2.1 MB** standalone binary · **~13.4 MB** Private RAM · **Zero Electron · Zero WebView2**

![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?style=flat-square&logo=windows)
![Rust](https://img.shields.io/badge/Rust-stable-000000?style=flat-square&logo=rust)
![License](https://img.shields.io/badge/License-MIT-34A853?style=flat-square)
![RAM](https://img.shields.io/badge/Idle%20RAM-~13.4%20MB-4285F4?style=flat-square)
![Binary](https://img.shields.io/badge/Release%20Binary-2.11%20MB-FBBC04?style=flat-square)

</div>

<p align="center">
  <img src="docs/screenshots/dojo.png" width="32%" alt="Dojo & Pet" />
  <img src="docs/screenshots/media.png" width="32%" alt="Media & Synced Lyrics" />
  <img src="docs/screenshots/devices.png" width="32%" alt="Devices & KageDrop QR" />
</p>

---

## What Kage Replaces

Instead of running 4–5 separate background tray apps, Kage bundles the daily desktop utilities into a single **~13.4 MB** pill that hides as a `160 × 3 px` rail flush at the top edge of your screen:

| Typical Windows setup | Replaced by in Kage |
| --- | --- |
| Heavy Dynamic Island / Electron widgets | Native Rust pill (`160 × 3 px` hidden rail, spring physics, game-mode auto-hide) |
| Separate clipboard history / drop shelf apps | **Kệ File** shelf (`FILE` / `TXT` / `IMG` history + real outgoing OLE drag-and-drop) |
| LocalSend / Phone Link just to send a photo over LAN | Built-in **KageDrop** LAN HTTP receiver with scannable QR code (`:47822`) |
| Windows toast banners that miss links or hijack focus | **Thông báo** toast interceptor + 7-day history + 1-click disable Win toast banners |
| Opening a browser/app just to check lyrics or Bluetooth battery | **Nhạc** (SMTC + LRCLIB synced lyrics) & **Thiết bị** (real PnP/Bluetooth battery) |
| Separate SSH terminal glance for a home Linux/Docker box | **Server** tab (single-shot `ssh.exe` Ubuntu + Docker container status & restart) |

---

## Why Rust?

Measured directly on the current release build (`Windows 11 x64`, `target/release/kage.exe`):

| Metric | Kage (Release) |
| --- | --- |
| Standalone binary | **2.11 MB** (`opt-level=3`, `lto="fat"`, `strip=true`) |
| Private RAM (running) | **~13.4 MB** |
| Runtime dependencies | **None** (no Electron, no Chromium, no .NET, no WebView2, no OpenCV) |
| Rendering | Pure CPU-backed `tiny-skia` + Win32 layered window |
| Idle behavior | Sleeps when hidden (`Dormant`); skips animation ticks & repaints until hovered |

---

## Features

- **Strict 4-state Hide & Peek:** stays tucked as a `160 × 3 px` rail at `y = 0`, peeks after a `250 ms` hover, expands on click / 2-finger scroll / `Ctrl+Shift+K` (or `Ctrl+Alt+K`), and hides completely during fullscreen or borderless games (`SHQueryUserNotificationState`).
- **8-tab Deck:**
  1. **Mèo** — Animated pixel avatar & walking tabby cat, hydration/code/mood bars, daily chips (`H2O`, `XP`, `Phiên`), `Uống nước` & `Vuốt mèo` actions.
  2. **Nhạc** — Windows SMTC (`Spotify`, `Chrome`, `YouTube`, `YouTube Music`, `Edge`), prefers the actively playing session, duration-scored **LRCLIB** synced lyrics (2-line wrap), live 8-bar EQ, and **`Song | Video`** toggle for in-pill video frame preview via the optional Chrome extension.
  3. **Kệ File** — Captures copied `FILE`, `TXT`, and `IMG` (`CF_DIB` → BMP thumbnail), skips password managers, and supports real outgoing drag-and-drop (`DoDragDrop`) directly into other apps.
  4. **AI** — Reads local Antigravity usage & session state cleanly with weekly / 5-hour quota seals.
  5. **Thông báo** — 7-day notification history (`%AppData%\KageIsland\notifications.json`), OTP masking, direct click-to-open for URLs in toast text and **latest screenshot file** on Snipping Tool toasts, plus 1-click toggle to suppress native Windows banners.
  6. **Thiết bị** — Realtime Windows PnP & Bluetooth device hub (`WM_DEVICECHANGE` instant rescan, no hardcoded names), checks live `DEVPKEY_Bluetooth_DeviceIsConnected` so disconnected devices don't ghost, reads `DEVPKEY_Device_BatteryPercentage` across Bluetooth & `MEDIA` (`Hands-Free`) nodes, and includes a scannable **KageDrop** QR code (`:47822`) for LAN file transfer + `/notify` & `/call` phone webhooks.
  7. **Server** — Optional Ubuntu + Docker monitor over your existing `ssh.exe` key (`docker ps` summary, unhealthy containers sorted first, Disk/crash alerts, 1-click `SSH` / `Logs` / `Restart`).
  8. **Giờ & TT** — Pixel clock, free Open-Meteo weather, Pomodoro timer, live `CPU · RAM · Pin` strip, and an **inline Pixel Widget Cam** (`128 × 68 px` live mirrored WinRT `MediaCapture` webcam — shows animated chibi & walking cat when OFF, shuts camera LED off immediately when closed).
- **Phone Link alternative status (honest):**
  - **Works today:** **KageDrop** (`:47822`) handles LAN file/photo/text drops and **`POST /notify` + `POST /call`** webhooks (iOS Shortcuts / Android MacroDroid), popping iPhone-style inline **`Từ chối` / `Nghe`** buttons on incoming call toasts.
  - **BLE ANCS setup required (keep Phone Link if you need 2-way voice audio):** Direct BLE ANCS (`7905F431-B5CE-4E99-A40F-4B1E122D00D0`) client is implemented (with `EventFlagPreExisting` filtering, `FromBluetoothAddressAsync` fallback, and `Answer`/`Decline` Control Point commands). Register the included **Windows Sparse Package** below so Windows grants `<DeviceCapability Name="bluetooth" />` instead of returning `AccessDenied`. Two-way PC mic/speaker voice audio (Bluetooth HFP) remains restricted by Windows.
- **Settings window (`680 × 680`, 4 tabs):** `Chung` (autostart, fullscreen hide, position/scale, hydration interval & **daily cup goal**, Pomodoro, toast duration, background opacity, spring preset), `Mô-đun` (toggles, native Win toast suppression, `config.json`), `Thiết bị` (live BLE ANCS status, KageDrop URL, Windows Bluetooth shortcut, instant rescan), and `Giao diện` (scene, 24h clock, crisp pixel toggle, 5 themes, custom GIF folder, test triggers).
- **Custom embedded sound effects** (`PlaySoundW`, zero external audio dependencies) & custom Vietnamese-safe pixel fonts.

---

## Install & Setup

### Option 1: Download prebuilt binary
1. Go to **[Releases](../../releases)** and download `kage.exe` (Windows 10/11 x64).
   *(Or grab the latest CI artifact from the **Actions** tab.)*
2. Place it anywhere (e.g. `%LocalAppData%\Kage\kage.exe`) and run it.
3. Hover the thin 4-color rail at the top center of your screen to peek, or press `Ctrl+Shift+K` to open.

### Option 2: Build from source
Requirements: **Windows 10/11** and **Rust stable** (`rustup`).

```powershell
git clone https://github.com/Wothing0406/kage.git
cd kage

# Run tests
cargo test --workspace

# Build optimized release binary (~2.2 MB)
cargo build --release

# Run
.\target\release\kage.exe
```

---

## Configuration

On first launch, Kage creates `%AppData%\KageIsland\config.json`. You can also copy [config.example.json](config.example.json) as a starting point.

Key options:

| Key | Default | Description |
| --- | --- | --- |
| `start_with_windows` | `false` | Auto-start on Windows login |
| `hide_in_fullscreen` | `true` | Auto-hide during fullscreen / borderless games |
| `offset_x` / `offset_y` | `0` / `0` | Pill position offset in pixels |
| `ui_scale` | `1.0` | UI scale factor |
| `background_opacity` | `0.94` | Background panel opacity |
| `spring_preset` | `"ios_bouncy"` | Animation feel: `ios_bouncy`, `snappy_neo`, `silky_smooth` |
| `accent_theme` | `"neo_google"` | `neo_google`, `emerald`, `cyan`, `amber`, `monochrome` |
| `hydration_interval_mins` | `45` | Water reminder interval |
| `hydration_daily_goal` | `8` | Daily water goal (cups) |
| `pomodoro_focus_mins` | `25` | Pomodoro focus duration |
| `pomodoro_break_mins` | `5` | Pomodoro break duration |
| `server_ssh_target` | `""` | Optional SSH target for **Server** tab (e.g. `user@100.x.y.z`). Uses your existing SSH keys — **never store passwords in config**. |

> **Custom sprites:** Drop your own GIF frames into `%AppData%\KageIsland\chibi\`.

### Optional: Native iPhone BLE ANCS (Windows Sparse Package)
Kage includes a native Rust Bluetooth LE ANCS client (`crates/qi-platform/src/ble_ancs.rs`) and a Sparse Package manifest (`packaging/sparse/AppxManifest.xml`) with `<DeviceCapability Name="bluetooth" />`. Windows 10/11 blocks unpackaged `.exe` apps from reading ANCS characteristics (`GattCommunicationStatus::AccessDenied`) until the Sparse Package identity is registered.

**Requirements:** Windows 10/11 SDK (`makeappx.exe`, `signtool.exe`), **Developer Mode** enabled (*Settings → System → For developers*), and `Kage.exe` placed in `%LocalAppData%\Kage\`.

Run once in **PowerShell (Run as Administrator)**:

```powershell
# 1. Build & sign Kage.msix with a local dev cert (first run creates CN=Wothing0406.Kage)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\register_sparse_package.ps1

# 2. Trust the local dev cert in LocalMachine\TrustedPeople (required for Add-AppxPackage)
$cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq 'CN=Wothing0406.Kage' | Select-Object -First 1
$store = New-Object System.Security.Cryptography.X509Certificates.X509Store('TrustedPeople','LocalMachine')
$store.Open('ReadWrite'); $store.Add($cert); $store.Close()

# 3. Register the Sparse Package pointing at %LocalAppData%\Kage
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\register_sparse_package.ps1

# 4. Restart Kage and verify SUBSCRIBED OK
Get-Process Kage -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Process explorer.exe -ArgumentList "$env:LOCALAPPDATA\Kage\Kage.exe"
Start-Sleep -Seconds 5
Get-Content "$env:APPDATA\KageIsland\ancs.log"
```

On your iPhone: **Settings → Bluetooth → `(i)` next to your PC → enable `Share System Notifications`**.

*(Tip: Without the Sparse Package, you can still receive phone notifications & incoming call alerts over Wi-Fi via `POST http://<PC-LAN-IP>:47822/notify` or `/call` from iOS Shortcuts / Android MacroDroid.)*

### Optional: Chrome / Edge Extension (`kage-web-bridge`)
Needed only if you want **in-pill YouTube / YouTube Music video frames** (`Song | Video` toggle) and **exact URLs from Web Push notifications**:
1. Open `chrome://extensions` and enable **Developer mode**.
2. Click **Load unpacked** and select `extensions/kage-web-bridge`.
3. Refresh YouTube / YouTube Music tabs.

*(Note: After editing/updating the extension, click **Reload** in `chrome://extensions`.)*

---

## Known Limitations

- **Windows only** (uses Win32, SMTC, PnP/Bluetooth Device Properties, `UserNotificationListener`).
- **Web Push URLs without extension:** Windows does not expose the origin URL of a browser toast to external apps unless the URL is in the toast text or sent by `kage-web-bridge`.
- **2.4 GHz proprietary headsets/mice battery:** Devices that only report battery over vendor protocols (e.g., Logitech HID++) may show connected status without a percentage.
- **KageDrop:** Designed for trusted local LAN (Wi-Fi) quick transfers.

---

## Contributing & License

PRs welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).
Licensed under the [MIT License](LICENSE).
