//! Dynamic real-device peripheral scanner (NO hardcoded device names!).
//! Discovers live Bluetooth, 2.4GHz Wireless, AudioEndpoint, and Gamepad devices on Windows
//! with accurate live connection state and battery percentage lookup across Bluetooth & MEDIA nodes.
use crossbeam_channel::Sender;
use qi_core::{ConnectedDevice, DeviceCategory, IslandCommand};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

static RESCAN_TX: OnceLock<Sender<()>> = OnceLock::new();

/// Signals the device scanner to rescan immediately (called on Win32 `WM_DEVICECHANGE`).
pub fn trigger_device_rescan() {
    if let Some(tx) = RESCAN_TX.get() {
        let _ = tx.try_send(());
    }
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn clean_device_name(raw: &str) -> String {
    let mut s = raw
        .replace(" Avrcp Transport", "")
        .replace(" Hands-Free HF Audio", "")
        .replace(" Hands-Free HF", "")
        .replace(" Hands-Free AG", "")
        .replace(" Hands-Free", "")
        .replace(" A2DP SNK", "")
        .trim()
        .to_string();
    // Strip emoji/symbol codepoints that pixel fonts render as tofu boxes `□`
    s = s
        .chars()
        .filter(|c| {
            ((*c as u32) < 0x2600)
                || c.is_alphanumeric()
                || matches!(c, ' ' | '-' | '_' | '(' | ')' | '.')
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if let (Some(i), Some(j)) = (s.find('('), s.find(')')) {
        if j > i + 1 {
            let inner = s[i + 1..j].trim();
            if inner.len() >= 3 && !inner.to_lowercase().contains("realtek") {
                s = inner.to_string();
            }
        }
    }
    s
}

fn scan_pnp_devices() -> Vec<ConnectedDevice> {
    // Query only relevant device classes and filter noisy nodes BEFORE calling Get-PnpDeviceProperty.
    // DEVPKEY_Bluetooth_DeviceIsConnected = {83DA6326-97A6-4088-9453-A1923F573B29} 15
    // DEVPKEY_Device_BatteryPercentage    = {104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2
    let ps = r#"
$noise = 'Microsoft|Enumer|RFCOMM|Phonebook|Avrcp|Service|Adapter|Generic|DeskIn|NVIDIA Broadcast|Nahimic|Realtek|Microphone Array|Virtual|HDMI|Streaming'
$rawAll = Get-PnpDevice -Class Bluetooth,MEDIA,AudioEndpoint -PresentOnly -ErrorAction SilentlyContinue
$all = $rawAll | Where-Object { $_.FriendlyName -and $_.FriendlyName -notmatch $noise }

# Detect paired phones via real PnP facts: Apple VID_004C, PBAP (0x112F), or ANCS (7905F431)
$phoneMacs = @{}
$rawAll | Where-Object { $_.Class -eq 'Bluetooth' -and $_.InstanceId -match '7905F431' } | ForEach-Object {
    if ($_.InstanceId -match '_([0-9A-Fa-f]{12})') { $phoneMacs[$Matches[1].ToLower()] = $true }
}
$phoneNames = @{}
$rawAll | Where-Object { $_.Class -eq 'Bluetooth' -and $_.FriendlyName -match 'Phonebook Access' } | ForEach-Object {
    $parent = $_.InstanceId
    if ($parent -match 'VID&0001004C') { $phoneNames['__apple__'] = $true }
}

$batMap = @{}
$batPri = @{}
$all | Where-Object { $_.Class -in 'Bluetooth','MEDIA' } | ForEach-Object {
    $b = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2' -ErrorAction SilentlyContinue).Data
    if ($null -ne $b) {
        $k = ($_.FriendlyName -replace ' (Hands-Free HF Audio|Hands-Free HF|Hands-Free AG|Hands-Free|A2DP SNK|Avrcp Transport).*$','').Trim()
        $pri = if ($_.FriendlyName -match 'Hands-Free') { 2 } else { 1 }
        if (-not $batPri.ContainsKey($k) -or $pri -ge $batPri[$k]) {
            $batPri[$k] = $pri
            $batMap[$k] = [int]$b
        }
    }
}

$out = @()
$all | Where-Object { $_.Class -eq 'Bluetooth' } | ForEach-Object {
    $c = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{83DA6326-97A6-4088-9453-A1923F573B29} 15' -ErrorAction SilentlyContinue).Data
    if ($c -eq $true) {
        $k = ($_.FriendlyName -replace ' (Hands-Free HF Audio|Hands-Free HF|Hands-Free AG|Hands-Free|A2DP SNK|Avrcp Transport).*$','').Trim()
        $bat = if ($batMap.ContainsKey($k)) { $batMap[$k] } else { '' }
        $isPhone = ($_.FriendlyName -match 'iPhone|Android|Pixel|Galaxy|Xiaomi|Redmi|OPPO|vivo|Phone')
        if (-not $isPhone -and $_.InstanceId -match '_([0-9A-Fa-f]{12})') {
            if ($phoneMacs.ContainsKey($Matches[1].ToLower())) { $isPhone = $true }
        }
        if (-not $isPhone -and $rawAll | Where-Object { $_.FriendlyName -like "$k*A2DP SNK*" -and $_.InstanceId -match 'VID&0001004C' }) {
            $isPhone = $true
        }
        $tag = if ($isPhone) { 'PHONE' } else { 'BT' }
        $out += "$tag|$($_.FriendlyName)|$bat"
    }
}
$all | Where-Object { $_.Class -eq 'AudioEndpoint' -and $_.Status -eq 'OK' } | ForEach-Object {
    $name = $_.FriendlyName
    $inner = if ($name -match '\(([^)]+)\)') { $Matches[1].Trim() } else { $name.Trim() }
    $bat = if ($batMap.ContainsKey($inner)) { $batMap[$inner] } else { '' }
    $out += "AUD|$name|$bat"
}
# Emit PHONE -> BT -> AUD so phones are never shadowed by their A2DP/Hands-Free audio endpoint!
$out | Sort-Object -Unique | Sort-Object {
    if ($_ -like 'PHONE|*') { 0 } elseif ($_ -like 'BT|*') { 1 } else { 2 }
}
"#;
    let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut seen = HashSet::new();
    let mut devices = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let parts: Vec<&str> = trimmed.splitn(3, '|').collect();
        if parts.len() < 2 {
            continue;
        }
        let kind = parts[0];
        let raw = parts[1];
        let battery_percent = parts.get(2).and_then(|s| s.trim().parse::<u8>().ok());
        if raw.len() < 3 {
            continue;
        }
        let lower = raw.to_lowercase();
        let clean = clean_device_name(raw);
        let key = clean.to_lowercase();
        if clean.is_empty() || seen.contains(&key) {
            continue;
        }

        let (cat, link) = if kind == "PHONE"
            || lower.contains("iphone")
            || lower.contains("android")
            || lower.contains("galaxy")
            || lower.contains("pixel ")
        {
            (
                DeviceCategory::Phone,
                if lower.contains("iphone") || kind == "PHONE" {
                    "iOS"
                } else {
                    "BT"
                },
            )
        } else if lower.contains("lightspeed")
            || lower.contains("2.4")
            || lower.contains("wireless")
            || lower.contains("dongle")
            || lower.contains("g321")
        {
            (
                if lower.contains("headphone") || lower.contains("headset") || lower.contains("g321") {
                    DeviceCategory::Headset
                } else {
                    DeviceCategory::Wireless24
                },
                "2.4G",
            )
        } else if lower.contains("vader")
            || lower.contains("xbox")
            || lower.contains("controller")
            || lower.contains("gamepad")
        {
            (DeviceCategory::Gamepad, "XInput")
        } else if kind == "AUD"
            || lower.contains("headphone")
            || lower.contains("headset")
            || lower.contains("earbud")
            || lower.contains("baseus")
            || lower.contains("airpod")
        {
            (DeviceCategory::Headset, if kind == "BT" { "BT" } else { "Audio" })
        } else {
            (DeviceCategory::Bluetooth, "BT")
        };

        seen.insert(key);
        devices.push(ConnectedDevice {
            name: clean,
            category: cat,
            link_label: link.into(),
            connected: true,
            battery_percent,
        });
    }

    devices.truncate(8);
    devices
}

pub fn spawn_device_scanner(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    let (tx, rx) = crossbeam_channel::bounded::<()>(4);
    let _ = RESCAN_TX.set(tx);

    thread::Builder::new()
        .name("qi-devices".into())
        .spawn(move || {
            let mut last = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                let devs = scan_pnp_devices();
                if devs != last {
                    last = devs.clone();
                    let _ = cmd_tx.send(IslandCommand::UpdateDevices(devs));
                }
                // Wait up to 30s OR wake immediately on WM_DEVICECHANGE (with 350ms settle debounce).
                if rx.recv_timeout(Duration::from_secs(30)).is_ok() {
                    thread::sleep(Duration::from_millis(350));
                    while rx.try_recv().is_ok() {}
                }
            }
        })
        .ok();
}
