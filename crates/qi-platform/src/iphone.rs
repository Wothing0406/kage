//! iPhone file-transfer companion via LocalSend (LAN AirDrop alternative).
//! Note: Windows desktop ANCS over BLE requires a real iPhone BLE pairing prototype
//! and cannot replace Phone Link's HFP microphone/speaker call audio path.
use std::path::PathBuf;
use std::process::Command;

pub fn open_localsend() -> bool {
    let candidates = [
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|l| PathBuf::from(l).join("Programs").join("LocalSend").join("localsend_app.exe")),
        Some(PathBuf::from(r"C:\Program Files\LocalSend\localsend_app.exe")),
    ];
    for c in candidates.into_iter().flatten() {
        if c.exists() {
            return Command::new(c).spawn().is_ok();
        }
    }
    // Not installed yet -> open official download page cleanly.
    Command::new("explorer.exe")
        .arg("https://localsend.org/download")
        .spawn()
        .is_ok()
}
