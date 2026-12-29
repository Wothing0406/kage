//! Native Windows Bluetooth LE **Apple Notification Center Service (ANCS)** client.
//! Connects directly to a paired iPhone over BLE (zero LAN, zero Phone Link, zero shortcuts!)
//! to receive incoming calls, SMS/social messages, and app notifications in real time.
//!
//! Service UUID (verified on Windows PnP): `7905F431-B5CE-4E99-A40F-4B1E122D00D0`
//! - Notification Source (Notify): `9FBF120D-6301-42D9-8C58-25E699A21DBD`
//! - Control Point (Write):        `69D1D8F3-45E1-49A8-9821-9BBDFDAAD9D9`
//! - Data Source (Notify):         `22EAC6E9-24D6-4BB5-BE44-B36ACE7C7BFB`
//!
//! Note: Windows blocks raw HFP SCO call-audio hijacking for unpackaged third-party apps;
//! this module handles **notifications, caller ID/text alerts, and ANCS actions (Answer/Decline)** natively over BLE.

use crossbeam_channel::Sender;
use qi_core::{IslandCommand, NotificationToast};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use windows::core::GUID;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue, GattDeviceService,
    GattSharingMode, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

pub const ANCS_SERVICE_UUID: GUID = GUID::from_u128(0x7905f431_b5ce_4e99_a40f_4b1e122d00d0);
pub const ANCS_NOTIF_SOURCE_UUID: GUID = GUID::from_u128(0x9fbf120d_6301_42d9_8c58_25e699a21dbd);
pub const ANCS_CONTROL_POINT_UUID: GUID = GUID::from_u128(0x69d1d8f3_45e1_49a8_9821_9bbdfdaad9d9);
pub const ANCS_DATA_SOURCE_UUID: GUID = GUID::from_u128(0x22eac6e9_24d6_4bb5_be44_b36ace7c7bfb);
/// ANCS EventFlagPreExisting: notification already existed before we subscribed (ignore it!).
pub const ANCS_FLAG_PRE_EXISTING: u8 = 0x04;

type ActionTxMap = HashMap<u64, Sender<(u32, bool)>>;

static ANCS_CONNECTED_COUNT: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_CALL_OWNER: OnceLock<Mutex<Option<(u64, u32)>>> = OnceLock::new();
static ANCS_ACTION_TXS: OnceLock<Mutex<ActionTxMap>> = OnceLock::new();
static RESCAN_TX: OnceLock<Sender<()>> = OnceLock::new();

fn active_call_slot() -> &'static Mutex<Option<(u64, u32)>> {
    ACTIVE_CALL_OWNER.get_or_init(|| Mutex::new(None))
}

fn action_tx_map() -> &'static Mutex<ActionTxMap> {
    ANCS_ACTION_TXS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Signals the BLE ANCS supervisor to rescan immediately (called on Win32 `WM_DEVICECHANGE`).
pub fn trigger_ancs_rescan() {
    if let Some(tx) = RESCAN_TX.get() {
        let _ = tx.try_send(());
    }
}

fn dispatch_call_action(positive: bool) -> bool {
    let target = active_call_slot().lock().ok().and_then(|mut g| g.take());
    let Some((mac, uid)) = target else {
        return false;
    };
    action_tx_map()
        .lock()
        .ok()
        .and_then(|m| m.get(&mac).cloned())
        .map(|tx| tx.try_send((uid, positive)).is_ok())
        .unwrap_or(false)
}

/// Answers the active iPhone incoming call via native BLE ANCS Control Point.
pub fn answer_active_call() -> bool {
    dispatch_call_action(true)
}

/// Declines the active iPhone incoming call via native BLE ANCS Control Point.
pub fn decline_active_call() -> bool {
    dispatch_call_action(false)
}

/// Returns true while at least one live BLE ANCS subscription to a paired iPhone is active.
pub fn is_ancs_connected() -> bool {
    ANCS_CONNECTED_COUNT.load(Ordering::Relaxed) > 0
}

/// Returns true only when an ANCS event is a brand-new incoming notification (not pre-existing history).
pub fn is_new_incoming_event(ev: &AncsEvent) -> bool {
    matches!(ev.event_id, AncsEventId::Added) && (ev.event_flags & ANCS_FLAG_PRE_EXISTING) == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AncsEventId {
    Added,
    Modified,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AncsEvent {
    pub event_id: AncsEventId,
    pub event_flags: u8,
    pub category_id: u8,
    pub category_count: u8,
    pub uid: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AncsAttributes {
    pub uid: u32,
    pub app_id: String,
    pub title: String,
    pub message: String,
}

pub fn category_label(cat_id: u8) -> (&'static str, &'static str) {
    match cat_id {
        1 => ("Cuộc gọi đến", "CALL"),
        2 => ("Cuộc gọi nhỡ", "CALL"),
        3 => ("Thư thoại", "CALL"),
        4 => ("Tin nhắn / MXH", "IOS"),
        5 => ("Lịch", "IOS"),
        6 => ("Email", "MAIL"),
        7 => ("Tin tức", "IOS"),
        8 => ("Sức khỏe", "IOS"),
        _ => ("iPhone", "IOS"),
    }
}

/// Parses an 8-byte ANCS Notification Source event.
pub fn parse_notification_source(bytes: &[u8]) -> Option<AncsEvent> {
    if bytes.len() < 8 {
        return None;
    }
    let event_id = match bytes[0] {
        0 => AncsEventId::Added,
        1 => AncsEventId::Modified,
        2 => AncsEventId::Removed,
        _ => return None,
    };
    let uid = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    Some(AncsEvent {
        event_id,
        event_flags: bytes[1],
        category_id: bytes[2],
        category_count: bytes[3],
        uid,
    })
}

/// Builds ANCS Control Point `GetNotificationAttributes` command (CommandID = 0).
/// Requests: AppIdentifier (0), Title (1, max 64 bytes), Message (3, max 160 bytes).
pub fn build_get_notification_attributes(uid: u32) -> Vec<u8> {
    let mut buf = Vec::with_capacity(14);
    buf.push(0x00); // CommandID: GetNotificationAttributes
    buf.extend_from_slice(&uid.to_le_bytes());
    buf.push(0x00); // Attr 0: AppIdentifier (no length bytes)
    buf.push(0x01); // Attr 1: Title
    buf.extend_from_slice(&64u16.to_le_bytes());
    buf.push(0x03); // Attr 3: Message
    buf.extend_from_slice(&160u16.to_le_bytes());
    buf
}

/// Builds ANCS Control Point `PerformNotificationAction` command (CommandID = 2).
/// `positive = true` answers an incoming call / confirms; `false` declines / dismisses.
pub fn build_perform_action(uid: u32, positive: bool) -> Vec<u8> {
    let mut buf = Vec::with_capacity(6);
    buf.push(0x02); // CommandID: PerformNotificationAction
    buf.extend_from_slice(&uid.to_le_bytes());
    buf.push(if positive { 0x00 } else { 0x01 });
    buf
}

/// Parses an ANCS Data Source TLV response (CommandID = 0).
pub fn parse_data_source_response(bytes: &[u8]) -> Option<AncsAttributes> {
    if bytes.len() < 5 || bytes[0] != 0x00 {
        return None;
    }
    let uid = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    let mut idx = 5;
    let mut app_id = String::new();
    let mut title = String::new();
    let mut message = String::new();

    while idx + 3 <= bytes.len() {
        let attr_id = bytes[idx];
        let len = u16::from_le_bytes([bytes[idx + 1], bytes[idx + 2]]) as usize;
        idx += 3;
        if idx + len > bytes.len() {
            // Fragmented response — caller can keep buffering or accept what arrived.
            return None;
        }
        let val = String::from_utf8_lossy(&bytes[idx..idx + len]).to_string();
        idx += len;
        match attr_id {
            0 => app_id = val,
            1 => title = val,
            3 => message = val,
            _ => {}
        }
    }

    Some(AncsAttributes {
        uid,
        app_id,
        title,
        message,
    })
}

fn friendly_ios_app(app_id: &str, fallback_cat: &str) -> String {
    let lower = app_id.to_ascii_lowercase();
    if lower.contains("zalo") {
        "Zalo (iPhone)".into()
    } else if lower.contains("facebook.messenger") || lower.contains("messenger") {
        "Messenger (iPhone)".into()
    } else if lower.contains("mobilephone") || lower.contains("facetime") {
        "Cuộc gọi iPhone".into()
    } else if lower.contains("mobilesms") {
        "Tin nhắn iPhone".into()
    } else if lower.contains("mobilemail") || lower.contains("gmail") {
        "Mail (iPhone)".into()
    } else if lower.contains("telegram") {
        "Telegram (iPhone)".into()
    } else if lower.contains("discord") {
        "Discord (iPhone)".into()
    } else if !fallback_cat.is_empty() {
        fallback_cat.into()
    } else {
        "iPhone".into()
    }
}

fn read_ibuffer(args: &GattValueChangedEventArgs) -> Option<Vec<u8>> {
    let buf = args.CharacteristicValue().ok()?;
    let len = buf.Length().ok()?;
    if len == 0 {
        return None;
    }
    let reader = DataReader::FromBuffer(&buf).ok()?;
    let mut out = vec![0u8; len as usize];
    reader.ReadBytes(&mut out).ok()?;
    Some(out)
}

fn write_gatt(ch: &GattCharacteristic, bytes: &[u8]) -> bool {
    let Ok(writer) = DataWriter::new() else {
        return false;
    };
    if writer.WriteBytes(bytes).is_err() {
        return false;
    }
    let Ok(buf) = writer.DetachBuffer() else {
        return false;
    };
    ch.WriteValueWithOptionAsync(&buf, GattWriteOption::WriteWithResponse)
        .and_then(|op| op.get())
        .is_ok()
}

fn find_char(service: &GattDeviceService, target: GUID) -> Option<GattCharacteristic> {
    let res = match service.GetCharacteristicsForUuidAsync(target).and_then(|op| op.get()) {
        Ok(r) => r,
        Err(e) => {
            log_ancs(&format!("GetCharacteristicsForUuid({target:?}) err: {e:?}"));
            return None;
        }
    };
    let status = res.Status().ok();
    let chars = res.Characteristics().ok()?;
    let n = chars.Size().ok()?;
    if n > 0 {
        chars.GetAt(0).ok()
    } else {
        log_ancs(&format!("char {target:?} empty (status={status:?})"));
        None
    }
}

const ANCS_LOG_MAX_BYTES: u64 = 64 * 1024;

fn log_ancs(msg: &str) {
    let path = qi_core::AppConfig::config_dir().join("ancs.log");
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let truncate = std::fs::metadata(&path)
        .map(|m| m.len() >= ANCS_LOG_MAX_BYTES)
        .unwrap_or(false);
    let ts = chrono::Local::now().format("%H:%M:%S");
    let line = if truncate {
        format!("[{ts}] --- log rotated (64KB cap) ---\n[{ts}] {msg}\n")
    } else {
        format!("[{ts}] {msg}\n")
    };
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!truncate)
        .truncate(truncate)
        .open(path)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(line.as_bytes())
        });
}

/// Extracts a 48-bit Bluetooth MAC address from a Windows `BTHLEDevice` instance ID,
/// e.g. `\\?\BTHLEDevice#{7905f431-...}_65b16600ad04#...` -> `Some(0x65b16600ad04)`.
pub fn extract_bt_addr_from_id(id: &str) -> Option<u64> {
    let after_underscore = id.split('_').nth(1)?;
    let hex12 = after_underscore.split('#').next()?;
    if hex12.len() == 12 && hex12.chars().all(|c| c.is_ascii_hexdigit()) {
        u64::from_str_radix(hex12, 16).ok()
    } else {
        None
    }
}

fn open_ancs_session_handles(
    id: &windows::core::HSTRING,
    mac: u64,
) -> Option<(Option<BluetoothLEDevice>, GattDeviceService)> {
    let ble_dev = BluetoothLEDevice::FromBluetoothAddressAsync(mac)
        .and_then(|op| op.get())
        .ok();
    if let Ok(s) = GattDeviceService::FromIdAsync(id).and_then(|op| op.get()) {
        return Some((ble_dev, s));
    }
    let dev = ble_dev?;
    let svcs = match dev.GetGattServicesForUuidAsync(ANCS_SERVICE_UUID).and_then(|op| op.get()) {
        Ok(r) => r,
        Err(e) => {
            log_ancs(&format!("GetGattServicesForUuid(0x{mac:012x}) err: {e:?}"));
            return None;
        }
    };
    let list = svcs.Services().ok()?;
    if list.Size().ok()? > 0 {
        let svc = list.GetAt(0).ok()?;
        log_ancs(&format!("Opened ANCS via FromBluetoothAddress(0x{mac:012x})!"));
        Some((Some(dev), svc))
    } else {
        log_ancs(&format!("0 ANCS services on 0x{mac:012x}"));
        None
    }
}

fn run_device_ancs_session(
    id_str: String,
    mac: u64,
    cmd_tx: Sender<IslandCommand>,
    stop: Arc<AtomicBool>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let id = windows::core::HSTRING::from(id_str.as_str());
    let Some((ble_dev, service)) = open_ancs_session_handles(&id, mac) else {
        unsafe { CoUninitialize() };
        return;
    };

    // Only subscribe when the paired iPhone is actually reachable right now.
    if let Some(ref dev) = ble_dev {
        if let Ok(BluetoothConnectionStatus::Disconnected) = dev.ConnectionStatus() {
            unsafe { CoUninitialize() };
            return;
        }
    }

    let access = service.RequestAccessAsync().and_then(|op| op.get());
    let open_st = service
        .OpenAsync(GattSharingMode::SharedReadAndWrite)
        .and_then(|op| op.get());
    log_ancs(&format!("ANCS 0x{mac:012x} access={access:?} open={open_st:?}"));

    let (Some(notif_src), Some(ctrl_pt), Some(data_src)) = (
        find_char(&service, ANCS_NOTIF_SOURCE_UUID),
        find_char(&service, ANCS_CONTROL_POINT_UUID),
        find_char(&service, ANCS_DATA_SOURCE_UUID),
    ) else {
        log_ancs(&format!("skip missing chars: 0x{mac:012x}"));
        unsafe { CoUninitialize() };
        return;
    };

    let disconnected = Arc::new(AtomicBool::new(false));
    let conn_token = ble_dev.as_ref().and_then(|dev| {
        let flag = disconnected.clone();
        let handler = TypedEventHandler::<BluetoothLEDevice, windows::core::IInspectable>::new(
            move |sender_opt, _| {
                if let Some(d) = sender_opt.as_ref() {
                    if let Ok(BluetoothConnectionStatus::Disconnected) = d.ConnectionStatus() {
                        flag.store(true, Ordering::Relaxed);
                    }
                }
                Ok(())
            },
        );
        dev.ConnectionStatusChanged(&handler).ok()
    });

    let pending_cats: Arc<Mutex<HashMap<u32, u8>>> = Arc::new(Mutex::new(HashMap::new()));
    let data_buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));

    // Subscribe Data Source (Notify) -> decode Title / Message / AppId and push to Kage!
    let ds_tx = cmd_tx.clone();
    let ds_cats = pending_cats.clone();
    let ds_buf = data_buf.clone();
    let ds_handler = TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
        move |_, args_opt| {
            let Some(args) = args_opt.as_ref() else {
                return Ok(());
            };
            let Some(chunk) = read_ibuffer(args) else {
                return Ok(());
            };
            let parsed = {
                let mut buf = ds_buf.lock().unwrap();
                if buf.len() > 2048 {
                    buf.clear();
                }
                buf.extend_from_slice(&chunk);
                if let Some(attr) = parse_data_source_response(&buf) {
                    buf.clear();
                    Some(attr)
                } else {
                    None
                }
            };
            if let Some(attr) = parsed {
                let cat_id = ds_cats.lock().unwrap().remove(&attr.uid).unwrap_or(0);
                let (cat_name, badge) = category_label(cat_id);
                let app_name = friendly_ios_app(&attr.app_id, cat_name);
                let title = if attr.title.is_empty() {
                    cat_name.to_string()
                } else {
                    attr.title
                };
                log_ancs(&format!(
                    "DATA 0x{mac:012x} uid={} cat={cat_id} app={app_name} title={title}",
                    attr.uid
                ));
                let _ = ds_tx.send(IslandCommand::PushNotification(NotificationToast {
                    badge_tag: badge.into(),
                    app_name,
                    title,
                    body: attr.message,
                    url: None,
                }));
            }
            Ok(())
        },
    );
    let _ = data_src.ValueChanged(&ds_handler);
    if let Err(e) = data_src
        .WriteClientCharacteristicConfigurationDescriptorAsync(
            GattClientCharacteristicConfigurationDescriptorValue::Notify,
        )
        .and_then(|op| op.get())
    {
        log_ancs(&format!("data_src CCCD err (0x{mac:012x}): {e:?}"));
        if let (Some(ref dev), Some(tok)) = (&ble_dev, conn_token) {
            let _ = dev.RemoveConnectionStatusChanged(tok);
        }
        unsafe { CoUninitialize() };
        return;
    }

    // Subscribe Notification Source (Notify) -> ask Control Point for full title/message.
    let ns_tx = cmd_tx;
    let ns_cats = pending_cats;
    let ns_ctrl = ctrl_pt;
    let ns_ctrl_loop = ns_ctrl.clone();
    let subscribed_at = std::time::Instant::now();
    let ns_handler = TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
        move |_, args_opt| {
            let Some(args) = args_opt.as_ref() else {
                return Ok(());
            };
            let Some(bytes) = read_ibuffer(args) else {
                return Ok(());
            };
            let Some(ev) = parse_notification_source(&bytes) else {
                return Ok(());
            };
            log_ancs(&format!(
                "EVENT 0x{mac:012x} id={:?} flags=0x{:02x} cat={} uid={}",
                ev.event_id, ev.event_flags, ev.category_id, ev.uid
            ));
            // Skip initial burst of old notifications iOS replays right after subscribe (keep incoming calls!).
            if ev.category_id != 1 && subscribed_at.elapsed() < Duration::from_secs(3) {
                return Ok(());
            }
            if is_new_incoming_event(&ev) {
                ns_cats.lock().unwrap().insert(ev.uid, ev.category_id);
                if ev.category_id == 1 {
                    if let Ok(mut g) = active_call_slot().lock() {
                        *g = Some((mac, ev.uid));
                    }
                    let _ = ns_tx.send(IslandCommand::PushNotification(NotificationToast {
                        badge_tag: "CALL".into(),
                        app_name: "Cuộc gọi iPhone".into(),
                        title: "Cuộc gọi đến trên iPhone".into(),
                        body: "Đang lấy tên người gọi...".into(),
                        url: None,
                    }));
                }
                let cmd = build_get_notification_attributes(ev.uid);
                let _ = write_gatt(&ns_ctrl, &cmd);
            }
            Ok(())
        },
    );
    let _ = notif_src.ValueChanged(&ns_handler);
    if let Err(e) = notif_src
        .WriteClientCharacteristicConfigurationDescriptorAsync(
            GattClientCharacteristicConfigurationDescriptorValue::Notify,
        )
        .and_then(|op| op.get())
    {
        log_ancs(&format!("notif_src CCCD err (0x{mac:012x}): {e:?}"));
        if let (Some(ref dev), Some(tok)) = (&ble_dev, conn_token) {
            let _ = dev.RemoveConnectionStatusChanged(tok);
        }
        unsafe { CoUninitialize() };
        return;
    }

    // Successfully subscribed! Hold session until app exits OR iPhone disconnects.
    log_ancs(&format!("SUBSCRIBED OK: 0x{mac:012x}"));
    let (act_tx, act_rx) = crossbeam_channel::bounded::<(u32, bool)>(8);
    if let Ok(mut map) = action_tx_map().lock() {
        map.insert(mac, act_tx);
    }
    ANCS_CONNECTED_COUNT.fetch_add(1, Ordering::Relaxed);

    while !stop.load(Ordering::Relaxed) && !disconnected.load(Ordering::Relaxed) {
        if let Ok((uid, positive)) = act_rx.recv_timeout(Duration::from_secs(1)) {
            let cmd = build_perform_action(uid, positive);
            let ok = write_gatt(&ns_ctrl_loop, &cmd);
            log_ancs(&format!("ACTION 0x{mac:012x} uid={uid} positive={positive} ok={ok}"));
        }
        if let Some(ref dev) = ble_dev {
            if let Ok(BluetoothConnectionStatus::Disconnected) = dev.ConnectionStatus() {
                disconnected.store(true, Ordering::Relaxed);
                break;
            }
        }
    }

    ANCS_CONNECTED_COUNT.fetch_sub(1, Ordering::Relaxed);
    if let Ok(mut map) = action_tx_map().lock() {
        map.remove(&mac);
    }
    if let Ok(mut g) = active_call_slot().lock() {
        if g.is_some_and(|(owner, _)| owner == mac) {
            *g = None;
        }
    }
    if let (Some(ref dev), Some(tok)) = (&ble_dev, conn_token) {
        let _ = dev.RemoveConnectionStatusChanged(tok);
    }
    log_ancs(&format!("DISCONNECTED: 0x{mac:012x} (will auto-reconnect)"));
    unsafe { CoUninitialize() };
}

fn scan_and_spawn_ancs(
    cmd_tx: &Sender<IslandCommand>,
    stop: &Arc<AtomicBool>,
    active_macs: &Arc<Mutex<HashSet<u64>>>,
) {
    let Ok(selector) = GattDeviceService::GetDeviceSelectorFromUuid(ANCS_SERVICE_UUID) else {
        log_ancs("selector err");
        return;
    };
    let Ok(devs) = DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|op| op.get()) else {
        return;
    };
    let count = devs.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(info) = devs.GetAt(i) else { continue };
        let Ok(id) = info.Id() else { continue };
        let id_str = id.to_string_lossy();
        let Some(mac) = extract_bt_addr_from_id(&id_str) else {
            continue;
        };
        let inserted = active_macs
            .lock()
            .map(|mut s| s.insert(mac))
            .unwrap_or(false);
        if !inserted {
            continue;
        }

        let tx = cmd_tx.clone();
        let stop_c = stop.clone();
        let active_c = active_macs.clone();
        thread::Builder::new()
            .name(format!("qi-ancs-{:04x}", mac & 0xffff))
            .spawn(move || {
                run_device_ancs_session(id_str, mac, tx, stop_c);
                if let Ok(mut s) = active_c.lock() {
                    s.remove(&mac);
                }
            })
            .ok();
    }
}

pub fn spawn_ble_ancs_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    let (rx_tx, rx) = crossbeam_channel::bounded::<()>(4);
    let _ = RESCAN_TX.set(rx_tx);
    let active_macs: Arc<Mutex<HashSet<u64>>> = Arc::new(Mutex::new(HashSet::new()));

    thread::Builder::new()
        .name("qi-ble-ancs".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            while !stop.load(Ordering::Relaxed) {
                scan_and_spawn_ancs(&cmd_tx, &stop, &active_macs);
                // Re-check every 10s OR immediately on WM_DEVICECHANGE so returning phones reconnect fast!
                if rx.recv_timeout(Duration::from_secs(10)).is_ok() {
                    thread::sleep(Duration::from_millis(800));
                    while rx.try_recv().is_ok() {}
                }
            }
            CoUninitialize();
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ancs_notification_source_event() {
        let raw = [0x00, 0x01, 0x01, 0x02, 0x34, 0x12, 0x00, 0x00];
        let ev = parse_notification_source(&raw).expect("valid 8-byte event");
        assert_eq!(ev.event_id, AncsEventId::Added);
        assert_eq!(ev.category_id, 1);
        assert_eq!(ev.uid, 0x1234);
    }

    #[test]
    fn builds_and_parses_ancs_attributes_tlv() {
        let req = build_get_notification_attributes(42);
        assert_eq!(req[0], 0x00);
        assert_eq!(u32::from_le_bytes([req[1], req[2], req[3], req[4]]), 42);

        let mut resp = vec![0x00];
        resp.extend_from_slice(&42u32.to_le_bytes());
        let app = b"vn.com.vng.zalo";
        resp.push(0x00);
        resp.extend_from_slice(&(app.len() as u16).to_le_bytes());
        resp.extend_from_slice(app);
        let title = "Minh".as_bytes();
        resp.push(0x01);
        resp.extend_from_slice(&(title.len() as u16).to_le_bytes());
        resp.extend_from_slice(title);
        let msg = "Alo bro".as_bytes();
        resp.push(0x03);
        resp.extend_from_slice(&(msg.len() as u16).to_le_bytes());
        resp.extend_from_slice(msg);

        let parsed = parse_data_source_response(&resp).expect("valid TLV");
        assert_eq!(parsed.uid, 42);
        assert_eq!(parsed.app_id, "vn.com.vng.zalo");
        assert_eq!(parsed.title, "Minh");
        assert_eq!(parsed.message, "Alo bro");
    }

    #[test]
    fn builds_perform_action_bytes() {
        assert_eq!(build_perform_action(7, true), vec![0x02, 7, 0, 0, 0, 0x00]);
        assert_eq!(build_perform_action(7, false), vec![0x02, 7, 0, 0, 0, 0x01]);
    }

    #[test]
    fn skips_pre_existing_and_modified_ancs_events() {
        let old_ev = AncsEvent {
            event_id: AncsEventId::Added,
            event_flags: ANCS_FLAG_PRE_EXISTING,
            category_id: 4,
            category_count: 1,
            uid: 10,
        };
        assert!(!is_new_incoming_event(&old_ev));

        let mod_ev = AncsEvent {
            event_id: AncsEventId::Modified,
            event_flags: 0,
            category_id: 4,
            category_count: 1,
            uid: 11,
        };
        assert!(!is_new_incoming_event(&mod_ev));

        let fresh_ev = AncsEvent {
            event_id: AncsEventId::Added,
            event_flags: 0,
            category_id: 4,
            category_count: 1,
            uid: 12,
        };
        assert!(is_new_incoming_event(&fresh_ev));
    }

    #[test]
    fn extracts_bt_mac_from_pnp_instance_id() {
        let id = r"\\?\BTHLEDevice#{7905f431-b5ce-4e99-a40f-4b1e122d00d0}_65b16600ad04#a&abd370d&0&0023#{6e3bb679-4372-40c8-9eaa-4509df260cd8}";
        assert_eq!(extract_bt_addr_from_id(id), Some(0x65b16600ad04));
        assert_eq!(extract_bt_addr_from_id("no-mac-here"), None);
    }
}
