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
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use windows::core::GUID;
use windows::Devices::Bluetooth::BluetoothLEDevice;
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

static ANCS_CONNECTED: AtomicBool = AtomicBool::new(false);
static ACTIVE_CALL_UID: AtomicU32 = AtomicU32::new(0);
static ANCS_ACTION_TX: OnceLock<Sender<(u32, bool)>> = OnceLock::new();

/// Answers the active iPhone incoming call via native BLE ANCS Control Point.
pub fn answer_active_call() -> bool {
    let uid = ACTIVE_CALL_UID.swap(0, Ordering::Relaxed);
    if uid == 0 {
        return false;
    }
    ANCS_ACTION_TX
        .get()
        .map(|tx| tx.try_send((uid, true)).is_ok())
        .unwrap_or(false)
}

/// Declines the active iPhone incoming call via native BLE ANCS Control Point.
pub fn decline_active_call() -> bool {
    let uid = ACTIVE_CALL_UID.swap(0, Ordering::Relaxed);
    if uid == 0 {
        return false;
    }
    ANCS_ACTION_TX
        .get()
        .map(|tx| tx.try_send((uid, false)).is_ok())
        .unwrap_or(false)
}

/// Returns true while a live BLE ANCS subscription to an iPhone is active.
pub fn is_ancs_connected() -> bool {
    ANCS_CONNECTED.load(Ordering::Relaxed)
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

fn open_ancs_service(id: &windows::core::HSTRING, id_str: &str) -> Option<GattDeviceService> {
    match GattDeviceService::FromIdAsync(id).and_then(|op| op.get()) {
        Ok(s) => return Some(s),
        Err(e) => {
            log_ancs(&format!("FromId err ({e:?}): {id_str}"));
        }
    }
    // Fallback: open via BluetoothLEDevice::FromBluetoothAddressAsync -> GetGattServicesForUuidAsync
    let addr = extract_bt_addr_from_id(id_str)?;
    let dev = match BluetoothLEDevice::FromBluetoothAddressAsync(addr).and_then(|op| op.get()) {
        Ok(d) => d,
        Err(e) => {
            log_ancs(&format!("FromBluetoothAddress(0x{addr:012x}) err: {e:?}"));
            return None;
        }
    };
    let svcs = match dev.GetGattServicesForUuidAsync(ANCS_SERVICE_UUID).and_then(|op| op.get()) {
        Ok(r) => r,
        Err(e) => {
            log_ancs(&format!("GetGattServicesForUuid err: {e:?}"));
            return None;
        }
    };
    let list = svcs.Services().ok()?;
    if list.Size().ok()? > 0 {
        log_ancs(&format!("Opened ANCS via FromBluetoothAddress(0x{addr:012x})!"));
        list.GetAt(0).ok()
    } else {
        log_ancs(&format!("FromBluetoothAddress(0x{addr:012x}) returned 0 ANCS services"));
        None
    }
}

fn try_run_ancs_session(cmd_tx: &Sender<IslandCommand>, stop: &Arc<AtomicBool>) -> bool {
    let Ok(selector) = GattDeviceService::GetDeviceSelectorFromUuid(ANCS_SERVICE_UUID) else {
        log_ancs("selector err");
        return false;
    };
    let Ok(devs) = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .and_then(|op| op.get())
    else {
        log_ancs("find_all err");
        return false;
    };
    let count = devs.Size().unwrap_or(0);
    if count == 0 {
        log_ancs("found=0 ANCS services");
        return false;
    }

    log_ancs(&format!("found={count} ANCS services"));
    for i in 0..count {
        let Ok(info) = devs.GetAt(i) else { continue };
        let Ok(id) = info.Id() else { continue };
        let id_str = id.to_string_lossy();
        let Some(service) = open_ancs_service(&id, &id_str) else {
            continue;
        };
        let access = service.RequestAccessAsync().and_then(|op| op.get());
        let open_st = service
            .OpenAsync(GattSharingMode::SharedReadAndWrite)
            .and_then(|op| op.get());
        log_ancs(&format!("ANCS access={access:?} open={open_st:?}"));
        let (Some(notif_src), Some(ctrl_pt), Some(data_src)) = (
            find_char(&service, ANCS_NOTIF_SOURCE_UUID),
            find_char(&service, ANCS_CONTROL_POINT_UUID),
            find_char(&service, ANCS_DATA_SOURCE_UUID),
        ) else {
            log_ancs(&format!("skip missing chars: {id_str}"));
            continue;
        };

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
                    log_ancs(&format!("DATA uid={} cat={cat_id} app={app_name} title={title}", attr.uid));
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
            log_ancs(&format!("data_src CCCD err ({e:?}): {id_str}"));
            continue;
        }

        // Subscribe Notification Source (Notify) -> ask Control Point for full title/message.
        let ns_tx = cmd_tx.clone();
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
                    "EVENT id={:?} flags=0x{:02x} cat={} uid={}",
                    ev.event_id, ev.event_flags, ev.category_id, ev.uid
                ));
                // Skip initial burst of old notifications iOS replays right after subscribe (keep incoming calls!).
                if ev.category_id != 1 && subscribed_at.elapsed() < Duration::from_secs(3) {
                    return Ok(());
                }
                if is_new_incoming_event(&ev) {
                    ns_cats.lock().unwrap().insert(ev.uid, ev.category_id);
                    if ev.category_id == 1 {
                        ACTIVE_CALL_UID.store(ev.uid, Ordering::Relaxed);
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
            log_ancs(&format!("notif_src CCCD err ({e:?}): {id_str}"));
            continue;
        }

        // Successfully subscribed! Hold session handlers alive and dispatch Answer / Decline actions.
        log_ancs(&format!("SUBSCRIBED OK: {id_str}"));
        let (act_tx, act_rx) = crossbeam_channel::bounded::<(u32, bool)>(8);
        let _ = ANCS_ACTION_TX.set(act_tx);
        ANCS_CONNECTED.store(true, Ordering::Relaxed);
        while !stop.load(Ordering::Relaxed) {
            if let Ok((uid, positive)) = act_rx.recv_timeout(Duration::from_secs(1)) {
                let cmd = build_perform_action(uid, positive);
                let ok = write_gatt(&ns_ctrl_loop, &cmd);
                log_ancs(&format!("ACTION uid={uid} positive={positive} ok={ok}"));
            }
        }
        ANCS_CONNECTED.store(false, Ordering::Relaxed);
        return true;
    }

    false
}

pub fn spawn_ble_ancs_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-ble-ancs".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            while !stop.load(Ordering::Relaxed) {
                let connected = try_run_ancs_session(&cmd_tx, &stop);
                let wait_secs = if connected { 5 } else { 15 };
                for _ in 0..wait_secs {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    thread::sleep(Duration::from_secs(1));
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
