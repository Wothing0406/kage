use crossbeam_channel::Sender;
use qi_core::{IslandCommand, NotificationToast};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Extracts the first `http://` or `https://` URL from notification text.
pub fn extract_first_url(text: &str) -> Option<String> {
    let start = text.find("https://").or_else(|| text.find("http://"))?;
    let tail = &text[start..];
    let raw = tail
        .split_whitespace()
        .next()
        .unwrap_or(tail)
        .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ')' | ']' | '>' | '"' | '\''));
    if raw.len() > 10 {
        Some(raw.to_string())
    } else {
        None
    }
}

fn tag_for_app(app_name: &str) -> String {
    let lower = app_name.to_ascii_lowercase();
    if lower.contains("zalo") {
        "ZALO".into()
    } else if lower.contains("discord") {
        "DISC".into()
    } else if lower.contains("messenger") {
        "MSG".into()
    } else if lower.contains("mail") || lower.contains("outlook") {
        "MAIL".into()
    } else if lower.contains("telegram") {
        "TG".into()
    } else if lower.contains("slack") {
        "SLACK".into()
    } else {
        "NOTIFY".into()
    }
}

/// Polls Windows UserNotificationListener when permission/package identity is available.
/// Fails gracefully on unpackaged dev runs without impacting the rest of QuangIsland.
pub fn spawn_notification_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-notifications".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

            let listener = match UserNotificationListener::Current() {
                Ok(l) => l,
                Err(_) => {
                    CoUninitialize();
                    return;
                }
            };

            let access = match listener.RequestAccessAsync().and_then(|op| op.get()) {
                Ok(s) => s,
                Err(_) => {
                    CoUninitialize();
                    return;
                }
            };

            if access != UserNotificationListenerAccessStatus::Allowed {
                CoUninitialize();
                return;
            }

            let mut seen_ids: HashSet<u32> = HashSet::new();
            let mut initialized = false;

            while !stop.load(Ordering::Relaxed) {
                if let Ok(list) = listener
                    .GetNotificationsAsync(NotificationKinds::Toast)
                    .and_then(|op| op.get())
                {
                    let count = list.Size().unwrap_or(0);
                    for i in 0..count {
                        if let Ok(notif) = list.GetAt(i) {
                            let id = notif.Id().unwrap_or(0);
                            if seen_ids.insert(id) && initialized {
                                let app_name = notif
                                    .AppInfo()
                                    .and_then(|a| a.DisplayInfo())
                                    .and_then(|d| d.DisplayName())
                                    .map(|s| s.to_string_lossy())
                                    .unwrap_or_else(|_| "Windows".into());

                                let (mut title, mut body) = (String::new(), String::new());
                                if let Ok(visual) = notif
                                    .Notification()
                                    .and_then(|n| n.Visual())
                                {
                                    if let Ok(template) = KnownNotificationBindings::ToastGeneric() {
                                        if let Ok(binding) = visual.GetBinding(&template) {
                                            if let Ok(texts) = binding.GetTextElements() {
                                                let tcount = texts.Size().unwrap_or(0);
                                                if tcount > 0 {
                                                    title = texts
                                                        .GetAt(0)
                                                        .and_then(|e| e.Text())
                                                        .map(|s| s.to_string_lossy())
                                                        .unwrap_or_default();
                                                }
                                                if tcount > 1 {
                                                    body = texts
                                                        .GetAt(1)
                                                        .and_then(|e| e.Text())
                                                        .map(|s| s.to_string_lossy())
                                                        .unwrap_or_default();
                                                }
                                            }
                                        }
                                    }
                                }

                                if !title.is_empty() || !body.is_empty() {
                                    let url = extract_first_url(&body)
                                        .or_else(|| extract_first_url(&title));
                                    let _ = cmd_tx.send(IslandCommand::PushNotification(
                                        NotificationToast {
                                            badge_tag: tag_for_app(&app_name),
                                            app_name,
                                            title,
                                            body,
                                            url,
                                        },
                                    ));
                                }
                            }
                        }
                    }
                    initialized = true;
                }
                thread::sleep(Duration::from_millis(900));
            }

            CoUninitialize();
        })
        .ok();
}

/// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\PushNotifications\ToastEnabled`.
pub fn is_win_toasts_disabled() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val: u32 = 1;
        let mut sz: u32 = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            w!("ToastEnabled"),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && val == 0
    }
}

/// Toggles Windows native toast banners (`ToastEnabled = 0` to silence, `1` to restore).
pub fn set_win_toasts_disabled(disabled: bool) -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_DWORD,
    };
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let val: u32 = if disabled { 0 } else { 1 };
        let ok = RegSetValueExW(hkey, w!("ToastEnabled"), 0, REG_DWORD, Some(&val.to_le_bytes()))
            .is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::extract_first_url;

    #[test]
    fn extracts_url_and_trims_trailing_punctuation() {
        assert_eq!(
            extract_first_url("Xem chi tiết tại https://github.com/org/repo/issues/12)."),
            Some("https://github.com/org/repo/issues/12".into())
        );
        assert_eq!(
            extract_first_url("Link: http://127.0.0.1:8080/dashboard, cảm ơn!"),
            Some("http://127.0.0.1:8080/dashboard".into())
        );
        assert_eq!(extract_first_url("Đã lưu ảnh chụp màn hình"), None);
    }
}
