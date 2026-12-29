//! Lazy, ultra-compact 16:9 (320x180) Mini Video player.
//! Zero RAM overhead when in `Song` mode: process is only spawned on demand when user clicks `Video`,
//! uses a dedicated extension-free temp profile, and is cleanly terminated when switching back to `Song`!
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{Mutex, OnceLock};

static VIDEO_PROC: OnceLock<Mutex<Option<Child>>> = OnceLock::new();

fn proc_slot() -> &'static Mutex<Option<Child>> {
    VIDEO_PROC.get_or_init(|| Mutex::new(None))
}

/// Extracts YouTube video ID from standard watch, youtu.be, or shorts URLs.
pub fn extract_youtube_id(url: &str) -> Option<String> {
    if let Some(idx) = url.find("v=") {
        let id: String = url[idx + 2..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if id.len() >= 8 {
            return Some(id);
        }
    }
    for prefix in ["youtu.be/", "/shorts/", "/embed/"] {
        if let Some(idx) = url.find(prefix) {
            let id: String = url[idx + prefix.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if id.len() >= 8 {
                return Some(id);
            }
        }
    }
    None
}

fn find_browser_exe() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Closes any currently open mini video window and releases its memory immediately.
pub fn close_mini_video() {
    if let Ok(mut guard) = proc_slot().lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Opens a single compact 16:9 (320x180) frameless mini player window on demand.
pub fn open_mini_video(url: &str, start_secs: u32) -> bool {
    close_mini_video();

    let target_url = if let Some(vid) = extract_youtube_id(url) {
        format!("https://www.youtube.com/embed/{vid}?start={start_secs}&autoplay=1")
    } else if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        return Command::new("explorer.exe").arg(url).spawn().is_ok();
    };

    if let Some(browser) = find_browser_exe() {
        let profile = std::env::temp_dir().join("KageVideoProfile");
        let _ = std::fs::create_dir_all(&profile);
        let child = Command::new(browser)
            .args([
                &format!("--app={target_url}"),
                &format!("--user-data-dir={}", profile.to_string_lossy()),
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-sync",
                "--disable-background-networking",
                "--window-size=320,180",
                "--window-position=24,24",
            ])
            .spawn();
        if let Ok(c) = child {
            if let Ok(mut guard) = proc_slot().lock() {
                *guard = Some(c);
            }
            return true;
        }
    }
    Command::new("explorer.exe").arg(target_url).spawn().is_ok()
}
