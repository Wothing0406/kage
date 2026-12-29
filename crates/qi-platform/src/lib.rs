pub mod antigravity;
pub mod audio_device;
pub mod autostart;
pub mod ble_ancs;
pub mod bridge;
pub mod camera;
pub mod devices;
pub mod gamepad;
pub mod iphone;
pub mod kagedrop;
pub mod lyrics;
pub mod media;
pub mod notifications;
pub mod server;
pub mod shelf;
pub mod sound;
pub mod system;
pub mod taskbar;
pub mod video;
pub mod weather;

use crossbeam_channel::{unbounded, Sender};
use qi_core::IslandCommand;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    TogglePlayPause,
    Next,
    Previous,
}

pub struct PlatformMonitors {
    stop: Arc<AtomicBool>,
    media_tx: Sender<MediaAction>,
}

impl PlatformMonitors {
    pub fn start(cmd_tx: Sender<IslandCommand>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (media_tx, media_rx) = unbounded::<MediaAction>();

        media::spawn_media_monitor(cmd_tx.clone(), media_rx, stop.clone());
        gamepad::spawn_gamepad_monitor(cmd_tx.clone(), stop.clone());
        audio_device::spawn_audio_monitor(cmd_tx.clone(), stop.clone());
        system::spawn_system_monitor(cmd_tx.clone(), stop.clone());
        antigravity::spawn_antigravity_monitor(cmd_tx.clone(), stop.clone());
        shelf::spawn_clipboard_monitor(cmd_tx.clone(), stop.clone());
        weather::spawn_weather_monitor(cmd_tx.clone(), stop.clone());
        bridge::spawn_bridge_server(cmd_tx.clone(), stop.clone());
        devices::spawn_device_scanner(cmd_tx.clone(), stop.clone());
        kagedrop::spawn_kagedrop_server(cmd_tx.clone(), stop.clone());
        server::spawn_server_monitor(cmd_tx.clone(), stop.clone());
        ble_ancs::spawn_ble_ancs_monitor(cmd_tx.clone(), stop.clone());
        notifications::spawn_notification_monitor(cmd_tx, stop.clone());

        Self { stop, media_tx }
    }

    pub fn send_media_action(&self, action: MediaAction) {
        let _ = self.media_tx.send(action);
    }
}

impl Drop for PlatformMonitors {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
