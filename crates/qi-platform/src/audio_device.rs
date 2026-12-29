use crossbeam_channel::Sender;
use qi_core::{IslandCommand, PeripheralEvent, PeripheralKind, VolumeHudState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};

fn read_default_audio_state(enumerator: &IMMDeviceEnumerator) -> Option<(String, String, u8, bool)> {
    unsafe {
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;

        let id_pwstr = device.GetId().ok()?;
        let id = id_pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id_pwstr.0 as *const _));

        let name = device
            .OpenPropertyStore(STGM_READ)
            .ok()
            .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName).ok())
            .map(|prop| prop.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Audio Output".into());

        let endpoint_vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let scalar = endpoint_vol.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        let muted = endpoint_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        let pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;

        Some((id, name, pct, muted))
    }
}

pub fn spawn_audio_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-audio-hud".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

            let enumerator: IMMDeviceEnumerator =
                match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                    Ok(e) => e,
                    Err(_) => {
                        CoUninitialize();
                        return;
                    }
                };

            let mut last_id = String::new();
            let mut last_vol: Option<(u8, bool)> = None;

            if let Some((id, _name, pct, muted)) = read_default_audio_state(&enumerator) {
                last_id = id;
                last_vol = Some((pct, muted));
            }

            while !stop.load(Ordering::Relaxed) {
                if let Some((id, name, pct, muted)) = read_default_audio_state(&enumerator) {
                    if !last_id.is_empty() && id != last_id {
                        last_id = id;
                        last_vol = Some((pct, muted));
                        let _ = cmd_tx.send(IslandCommand::PushPeripheral(PeripheralEvent {
                            kind: PeripheralKind::Headphones,
                            device_name: name,
                            connected: true,
                            battery_percent: None,
                        }));
                    } else if let Some((prev_pct, prev_muted)) = last_vol {
                        if pct != prev_pct || muted != prev_muted {
                            last_vol = Some((pct, muted));
                            let _ = cmd_tx.send(IslandCommand::PushVolume(VolumeHudState {
                                volume_percent: pct,
                                muted,
                                device_name: name,
                            }));
                        }
                    } else {
                        last_id = id;
                        last_vol = Some((pct, muted));
                    }
                }
                thread::sleep(Duration::from_millis(600));
            }

            CoUninitialize();
        })
        .ok();
}

/// Reads current default output master volume (`0..=100`, `muted`).
pub fn get_master_volume() -> (u8, bool) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let res = (|| -> Option<(u8, bool)> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let (_, _, pct, muted) = read_default_audio_state(&enumerator)?;
            Some((pct, muted))
        })();
        res.unwrap_or((50, false))
    }
}

/// Sets Windows default output master volume (`0.0..=1.0`) directly via CoreAudio.
pub fn set_master_volume(scalar: f32) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let res = (|| -> Option<()> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            let endpoint_vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let clamped = scalar.clamp(0.0, 1.0);
            endpoint_vol
                .SetMasterVolumeLevelScalar(clamped, std::ptr::null())
                .ok()?;
            if clamped > 0.01 {
                let _ = endpoint_vol.SetMute(false, std::ptr::null());
            }
            Some(())
        })();
        res.is_some()
    }
}

/// Toggles mute on Windows default output audio device.
pub fn toggle_master_mute() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let res = (|| -> Option<bool> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            let endpoint_vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let muted = endpoint_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let next = !muted;
            endpoint_vol.SetMute(next, std::ptr::null()).ok()?;
            Some(next)
        })();
        res.unwrap_or(false)
    }
}
