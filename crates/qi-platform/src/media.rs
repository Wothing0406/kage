use crate::lyrics::fetch_synced_lyrics;
use crate::MediaAction;
use crossbeam_channel::{Receiver, Sender};
use qi_core::{IslandCommand, MediaInfo, MediaKind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Cleans YouTube & YouTube Music noisy suffixes and splits "Artist - Title" when needed.
pub fn clean_youtube_metadata(raw_title: &str, raw_artist: &str) -> (String, String) {
    let mut t = raw_title.trim().to_string();
    for suffix in [
        " - YouTube Music",
        " - YouTube",
        " | Official Music Video",
        " (Official Music Video)",
        " (Official Video)",
        " (Official Audio)",
        " [Official Music Video]",
        " [Official Video]",
        " [Official MV]",
        " (Official MV)",
        " (Lyrics Video)",
        " (Lyric Video)",
        " [Lyrics]",
        " (Lyrics)",
        " | Official MV",
    ] {
        if let Some(pos) = t.to_ascii_lowercase().find(&suffix.to_ascii_lowercase()) {
            t.truncate(pos);
            t = t.trim().to_string();
        }
    }

    let mut a = raw_artist
        .trim()
        .trim_end_matches(" - Topic")
        .trim()
        .to_string();

    if (a.is_empty() || a.eq_ignore_ascii_case("YouTube")) && t.contains(" - ") {
        if let Some((left, right)) = t.split_once(" - ") {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                a = l.to_string();
                t = r.to_string();
            }
        }
    }

    (t, a)
}

fn classify_media_kind(app_id: &str, title: &str) -> MediaKind {
    let app = app_id.to_ascii_lowercase();
    let t = title.to_ascii_lowercase();
    if app.contains("music") || app.contains("spotify") {
        return MediaKind::Music;
    }
    if app.contains("vlc")
        || app.contains("mpv")
        || app.contains("netflix")
        || app.contains("potplayer")
        || t.contains("tập ")
        || t.contains("phim ")
        || t.contains("episode")
        || t.contains("trailer")
        || t.contains("review phim")
        || t.contains("podcast")
    {
        MediaKind::Movie
    } else {
        MediaKind::Music
    }
}

fn friendly_app_name(app_id: &str, raw_title: &str) -> String {
    let lower = app_id.to_ascii_lowercase();
    let tlow = raw_title.to_ascii_lowercase();
    if lower.contains("ytmusic") || tlow.contains("youtube music") {
        "YouTube Music".into()
    } else if tlow.contains("youtube") {
        "YouTube".into()
    } else if lower.contains("spotify") {
        "Spotify".into()
    } else if lower.contains("chrome") {
        "Chrome · YT".into()
    } else if lower.contains("msedge") || lower.contains("edge") {
        "Edge · YT".into()
    } else if lower.contains("brave") {
        "Brave · YT".into()
    } else if lower.contains("firefox") {
        "Firefox".into()
    } else if lower.contains("vlc") {
        "VLC".into()
    } else {
        "Media".into()
    }
}

pub fn spawn_media_monitor(
    cmd_tx: Sender<IslandCommand>,
    action_rx: Receiver<MediaAction>,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("qi-smtc".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

            let manager = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.get())
            {
                Ok(m) => m,
                Err(_) => {
                    CoUninitialize();
                    return;
                }
            };

            let mut last_key = String::new();
            let mut last_lyric_track = String::new();
            let mut last_playing = false;
            let mut poll_n: u32 = 0;
            let mut cached_props: Option<(String, String, String)> = None;

            while !stop.load(Ordering::Relaxed) {
                while let Ok(action) = action_rx.try_recv() {
                    if let Ok(session) = manager.GetCurrentSession() {
                        match action {
                            MediaAction::TogglePlayPause => {
                                let _ = session.TryTogglePlayPauseAsync();
                            }
                            MediaAction::Next => {
                                let _ = session.TrySkipNextAsync();
                            }
                            MediaAction::Previous => {
                                let _ = session.TrySkipPreviousAsync();
                            }
                        }
                    }
                }

                // Prefer any actively PLAYING session across all apps/tabs (fixes YouTube/YT Music
                // getting masked when another paused tab grabs GetCurrentSession()!).
                let chosen_session = manager
                    .GetSessions()
                    .ok()
                    .and_then(|list| {
                        let count = list.Size().unwrap_or(0);
                        for i in 0..count {
                            if let Ok(s) = list.GetAt(i) {
                                let st = s
                                    .GetPlaybackInfo()
                                    .and_then(|p| p.PlaybackStatus())
                                    .unwrap_or(
                                        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed,
                                    );
                                if st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                                    return Some(s);
                                }
                            }
                        }
                        None
                    })
                    .or_else(|| manager.GetCurrentSession().ok());

                match chosen_session.ok_or(()) {
                    Ok(session) => {
                        let source_raw = session
                            .SourceAppUserModelId()
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_default();
                        let playback = session
                            .GetPlaybackInfo()
                            .and_then(|p| p.PlaybackStatus())
                            .unwrap_or(
                                GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed,
                            );

                        let is_playing = playback
                            == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                        let is_active = is_playing
                            || playback
                                == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused;

                        if !is_active {
                            if !last_key.is_empty() {
                                last_key.clear();
                                last_playing = false;
                                let _ = cmd_tx.send(IslandCommand::UpdateMedia(None));
                            }
                        } else if let Some((raw_title, raw_artist)) = {
                            // Media properties are a cross-process RPC: refresh ~1/s, not every tick.
                            poll_n = poll_n.wrapping_add(1);
                            if poll_n % 3 == 1 || cached_props.as_ref().map_or(true, |c| c.2 != source_raw) {
                                cached_props = session
                                    .TryGetMediaPropertiesAsync()
                                    .and_then(|op| op.get())
                                    .ok()
                                    .map(|props| {
                                        (
                                            props.Title().map(|s| s.to_string_lossy()).unwrap_or_default(),
                                            props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default(),
                                            source_raw.clone(),
                                        )
                                    });
                            }
                            cached_props.as_ref().map(|c| (c.0.clone(), c.1.clone()))
                        } {
                            let (title, artist) = clean_youtube_metadata(&raw_title, &raw_artist);

                            let (position_secs, duration_secs, progress) = session
                                .GetTimelineProperties()
                                .ok()
                                .and_then(|tl| {
                                    // 100-nanosecond ticks -> seconds
                                    let end = tl.EndTime().ok()?.Duration as f32 / 10_000_000.0;
                                    let mut pos = tl.Position().ok()?.Duration as f32 / 10_000_000.0;
                                    // CRITICAL FIX FOR YOUTUBE/CHROME SMTC LAG:
                                    // Chrome only updates Position() periodically and stamps LastUpdatedTime().
                                    // Extrapolate live elapsed time since LastUpdatedTime() while playing!
                                    if is_playing {
                                        if let Ok(last_upd) = tl.LastUpdatedTime() {
                                            if last_upd.UniversalTime > 0 {
                                                if let Ok(unix_dur) = SystemTime::now().duration_since(UNIX_EPOCH) {
                                                    const EPOCH_DIFF_SECS: u64 = 11_644_473_600;
                                                    let now_100ns = (unix_dur.as_secs() + EPOCH_DIFF_SECS) * 10_000_000
                                                        + (unix_dur.subsec_nanos() as u64 / 100);
                                                    let diff_100ns = (now_100ns as i64).saturating_sub(last_upd.UniversalTime);
                                                    let extra_secs = (diff_100ns as f32 / 10_000_000.0).clamp(0.0, 600.0);
                                                    pos += extra_secs;
                                                }
                                            }
                                        }
                                    }
                                    if end > 0.5 {
                                        let clamped = pos.clamp(0.0, end);
                                        Some((clamped, end, (clamped / end).clamp(0.0, 1.0)))
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or((0.0, 0.0, 0.0));

                            // Fetch synced lyrics once per song (and re-fetch when real duration arrives!).
                            let track_key = format!("{}|{}", title, artist);
                            let lyric_key = if duration_secs > 5.0 {
                                format!("{}|d", track_key)
                            } else {
                                track_key.clone()
                            };
                            if !title.is_empty() && lyric_key != last_lyric_track {
                                last_lyric_track = lyric_key;
                                let tx = cmd_tx.clone();
                                let t_clone = title.clone();
                                let a_clone = artist.clone();
                                let tk = track_key;
                                thread::Builder::new()
                                    .name("qi-lyrics".into())
                                    .spawn(move || {
                                        let lines = fetch_synced_lyrics(&t_clone, &a_clone, duration_secs);
                                        if !lines.is_empty() {
                                            let _ = tx.send(IslandCommand::UpdateLyrics {
                                                title_key: tk,
                                                lines,
                                            });
                                        }
                                    })
                                    .ok();
                            }

                            // Island extrapolates position itself; resync once per second is enough.
                            let key = format!(
                                "{}|{}|{}|{:.0}",
                                title, artist, source_raw, position_secs
                            );
                            if key != last_key || is_playing != last_playing {
                                last_key = key;
                                last_playing = is_playing;

                                let kind = classify_media_kind(&source_raw, &raw_title);
                                let info = MediaInfo {
                                    title,
                                    artist,
                                    source_app: friendly_app_name(&source_raw, &raw_title),
                                    is_playing,
                                    kind,
                                    position_secs,
                                    duration_secs,
                                    progress,
                                    thumbnail_rgba: None,
                                    eq_bars: [0.25; 8],
                                    lyrics: Vec::new(),
                                };
                                let _ = cmd_tx.send(IslandCommand::UpdateMedia(Some(info)));
                            }
                        }
                    }
                    Err(_) => {
                        if !last_key.is_empty() {
                            last_key.clear();
                            last_playing = false;
                            let _ = cmd_tx.send(IslandCommand::UpdateMedia(None));
                        }
                    }
                }

                thread::sleep(Duration::from_millis(800));
            }

            CoUninitialize();
        })
        .ok();
}

/// Restores & brings the currently playing media application (e.g. Chrome, Edge, Spotify) to front.
pub fn focus_media_app(source_app: &str) {
    focus_app_by_name(source_app);
}

/// Finds the most recently modified screenshot image in standard Windows Screenshots folders.
pub fn latest_screenshot_path() -> Option<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = std::path::PathBuf::from(profile);
        dirs.push(p.join("Pictures").join("Screenshots"));
        dirs.push(p.join("OneDrive").join("Pictures").join("Screenshots"));
    }
    if let Ok(od) = std::env::var("OneDrive") {
        dirs.push(std::path::PathBuf::from(od).join("Pictures").join("Screenshots"));
    }

    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp") {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if best.as_ref().map_or(true, |(t, _)| modified > *t) {
                best = Some((modified, path));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn is_screenshot_notification(app_name: &str, title: &str, body: &str) -> bool {
    let hay = format!("{} {} {}", app_name, title, body).to_lowercase();
    hay.contains("snipping")
        || hay.contains("screen snip")
        || hay.contains("screenshot")
        || hay.contains("chụp màn hình")
        || hay.contains("ảnh chụp")
        || hay.contains("captured")
}

/// Opens the exact notification target:
/// 1) Explicit URL (`http(s)://`) or existing local file path -> open directly.
/// 2) URL embedded inside `body` / `title` -> open directly.
/// 3) Screenshot notification -> open the **actual latest screenshot image** in the default viewer.
/// 4) Otherwise -> focus the originating app (never blindly falls back to Chrome).
pub fn open_notification_target(
    app_name: &str,
    title: &str,
    body: &str,
    url: Option<&str>,
) -> bool {
    if let Some(u) = url.map(str::trim).filter(|u| !u.is_empty()) {
        if u.starts_with("http://") || u.starts_with("https://") {
            return std::process::Command::new("explorer.exe").arg(u).spawn().is_ok();
        }
        let p = std::path::Path::new(u);
        if p.exists() {
            return std::process::Command::new("explorer.exe").arg(p).spawn().is_ok();
        }
    }

    if let Some(found_url) = crate::notifications::extract_first_url(body)
        .or_else(|| crate::notifications::extract_first_url(title))
    {
        return std::process::Command::new("explorer.exe")
            .arg(found_url)
            .spawn()
            .is_ok();
    }

    if is_screenshot_notification(app_name, title, body) {
        if let Some(img) = latest_screenshot_path() {
            return std::process::Command::new("explorer.exe")
                .arg(img)
                .spawn()
                .is_ok();
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let shots = std::path::PathBuf::from(profile)
                .join("Pictures")
                .join("Screenshots");
            if shots.exists() {
                return std::process::Command::new("explorer.exe")
                    .arg(shots)
                    .spawn()
                    .is_ok();
            }
        }
        return std::process::Command::new("explorer.exe")
            .arg("ms-screenclip:")
            .spawn()
            .is_ok();
    }

    focus_app_by_name(app_name)
}

/// Focuses an app window by friendly name (Antigravity, Zalo, Discord, Chrome, Spotify, ...).
/// If minimized -> `SW_RESTORE`. If Antigravity is closed -> launches it.
pub fn focus_app_by_name(app_name: &str) -> bool {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let lower = app_name.to_lowercase();
    // Screenshot notifications ("Snipping Tool", "Screen Snip", "Chụp màn hình", "Photos")
    // -> open the actual latest screenshot image directly instead of hijacking Chrome!
    if lower.contains("snip") || lower.contains("screen") || lower.contains("chụp") || lower.contains("ảnh chụp") {
        if let Some(img) = latest_screenshot_path() {
            return std::process::Command::new("explorer.exe").arg(img).spawn().is_ok();
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let shots = std::path::PathBuf::from(profile).join("Pictures").join("Screenshots");
            if shots.exists() {
                return std::process::Command::new("explorer.exe").arg(shots).spawn().is_ok();
            }
        }
        return std::process::Command::new("explorer.exe").arg("ms-screenclip:").spawn().is_ok();
    }

    let needle = if lower.contains("antigravity") || lower == "ai" {
        "antigravity.exe"
    } else if lower.contains("zalo") {
        "zalo.exe"
    } else if lower.contains("discord") {
        "discord.exe"
    } else if lower.contains("telegram") {
        "telegram.exe"
    } else if lower.contains("messenger") {
        "messenger.exe"
    } else if lower.contains("slack") {
        "slack.exe"
    } else if lower.contains("teams") {
        "ms-teams.exe"
    } else if lower.contains("outlook") {
        "olk.exe"
    } else if lower.contains("photo") || lower.contains("ảnh") {
        "photos.exe"
    } else if lower.contains("code") || lower.contains("vscode") {
        "code.exe"
    } else if lower.contains("ubuntu") || lower.contains("server") || lower.contains("terminal") || lower.contains("ssh") {
        "windowsterminal.exe"
    } else if lower.contains("chrome") || lower.contains("youtube") {
        "chrome.exe"
    } else if lower.contains("edge") || lower.contains("msedge") {
        "msedge.exe"
    } else if lower.contains("spotify") {
        "spotify.exe"
    } else if lower.contains("brave") {
        "brave.exe"
    } else if lower.contains("firefox") {
        "firefox.exe"
    } else if lower.contains("explorer") || lower.contains("file") || lower.contains("kệ") {
        "explorer.exe"
    } else {
        // NEVER blindly fall back to Chrome for unknown Windows notifications!
        return false;
    };

    struct SearchCtx<'a> {
        needle: &'a str,
        found: Option<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx<'_>);
        if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        if let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut buf = [0u16; 260];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                proc_h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(proc_h);
            if ok {
                let exe = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                if exe.ends_with(ctx.needle) {
                    ctx.found = Some(hwnd);
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        needle,
        found: None,
    };
    let mut restored = false;
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        if let Some(hwnd) = ctx.found {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            restored = SetForegroundWindow(hwnd).as_bool();
            return restored;
        }
    }

    // If Antigravity isn't open at all, launch it!
    if needle == "antigravity.exe" {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let exe = std::path::PathBuf::from(local)
                .join("Programs")
                .join("antigravity")
                .join("Antigravity.exe");
            if exe.exists() {
                let _ = std::process::Command::new(exe).spawn();
                return true;
            }
        }
    }
    restored
}
