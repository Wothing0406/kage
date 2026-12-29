use crossbeam_channel::Sender;
use qi_core::{IslandCommand, TelemetrySnapshot};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> Option<(u64, u64, u64)> {
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            Some((ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user)))
        } else {
            None
        }
    }
}

fn is_fullscreen_occluded() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) => {
                // Hide completely in fullscreen D3D, presentation, AND borderless games (QUNS_BUSY)!
                state == QUNS_RUNNING_D3D_FULL_SCREEN
                    || state == QUNS_PRESENTATION_MODE
                    || state == QUNS_BUSY
            }
            Err(_) => false,
        }
    }
}

pub fn spawn_system_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-telemetry".into())
        .spawn(move || {
            let mut prev_cpu = read_cpu_times();
            let mut last_fullscreen = false;

            while !stop.load(Ordering::Relaxed) {
                // Fullscreen guard
                let fs = is_fullscreen_occluded();
                if fs != last_fullscreen {
                    last_fullscreen = fs;
                    let _ = cmd_tx.send(IslandCommand::SetFullscreenOccluded(fs));
                }

                // CPU usage
                let cur_cpu = read_cpu_times();
                let cpu_percent = match (prev_cpu, cur_cpu) {
                    (Some((pi, pk, pu)), Some((ci, ck, cu))) => {
                        let di = ci.saturating_sub(pi);
                        let dk = ck.saturating_sub(pk);
                        let du = cu.saturating_sub(pu);
                        let total = dk + du;
                        if total > 0 {
                            ((total.saturating_sub(di)) as f32 / total as f32 * 100.0)
                                .clamp(0.0, 100.0)
                        } else {
                            0.0
                        }
                    }
                    _ => 0.0,
                };
                prev_cpu = cur_cpu;

                // RAM usage
                let mut mem = MEMORYSTATUSEX {
                    dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                    ..Default::default()
                };
                let (ram_percent, ram_used_gb, ram_total_gb) = unsafe {
                    if GlobalMemoryStatusEx(&mut mem).is_ok() {
                        let total = mem.ullTotalPhys as f32 / (1024.0 * 1024.0 * 1024.0);
                        let avail = mem.ullAvailPhys as f32 / (1024.0 * 1024.0 * 1024.0);
                        let used = (total - avail).max(0.0);
                        (mem.dwMemoryLoad as f32, used, total)
                    } else {
                        (0.0, 0.0, 0.0)
                    }
                };

                // Battery / Power status
                let mut pwr = SYSTEM_POWER_STATUS::default();
                let (battery_percent, is_charging) = unsafe {
                    if GetSystemPowerStatus(&mut pwr).is_ok() {
                        let pct = if pwr.BatteryLifePercent <= 100 {
                            Some(pwr.BatteryLifePercent)
                        } else {
                            None
                        };
                        let charging = pwr.ACLineStatus == 1 && (pwr.BatteryFlag & 8 != 0 || pct.is_some());
                        (pct, charging)
                    } else {
                        (None, false)
                    }
                };

                let _ = cmd_tx.send(IslandCommand::UpdateTelemetry(TelemetrySnapshot {
                    cpu_percent,
                    ram_percent,
                    ram_used_gb,
                    ram_total_gb,
                    battery_percent,
                    is_charging,
                }));

                thread::sleep(Duration::from_millis(1500));
            }
        })
        .ok();
}
