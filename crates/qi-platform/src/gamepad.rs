use crossbeam_channel::Sender;
use qi_core::{IslandCommand, PeripheralEvent, PeripheralKind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, XInputGetState, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY,
    BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_DISCONNECTED,
    BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION, XINPUT_STATE,
};

fn read_battery_percent(slot: u32) -> Option<u8> {
    unsafe {
        let mut info = XINPUT_BATTERY_INFORMATION::default();
        if XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut info) == ERROR_SUCCESS.0
        {
            if info.BatteryType == BATTERY_TYPE_WIRED {
                return Some(100);
            }
            if info.BatteryType == BATTERY_TYPE_DISCONNECTED {
                return None;
            }
            return match info.BatteryLevel {
                x if x == BATTERY_LEVEL_EMPTY => Some(10),
                x if x == BATTERY_LEVEL_LOW => Some(30),
                x if x == BATTERY_LEVEL_MEDIUM => Some(65),
                x if x == BATTERY_LEVEL_FULL => Some(100),
                _ => None,
            };
        }
        None
    }
}

pub fn spawn_gamepad_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-gamepad".into())
        .spawn(move || {
            let mut connected = [false; 4];

            // Capture initial state silently so startup doesn't spam toasts
            for i in 0..4u32 {
                let mut state = XINPUT_STATE::default();
                let is_conn = unsafe { XInputGetState(i, &mut state) == ERROR_SUCCESS.0 };
                connected[i as usize] = is_conn;
            }

            while !stop.load(Ordering::Relaxed) {
                for i in 0..4u32 {
                    let mut state = XINPUT_STATE::default();
                    let is_conn = unsafe { XInputGetState(i, &mut state) == ERROR_SUCCESS.0 };
                    if is_conn != connected[i as usize] {
                        connected[i as usize] = is_conn;
                        let battery = if is_conn {
                            read_battery_percent(i)
                        } else {
                            None
                        };
                        let _ = cmd_tx.send(IslandCommand::PushPeripheral(PeripheralEvent {
                            kind: PeripheralKind::Gamepad,
                            device_name: format!("Gamepad #{}", i + 1),
                            connected: is_conn,
                            battery_percent: battery,
                        }));
                    }
                }
                thread::sleep(Duration::from_millis(1000));
            }
        })
        .ok();
}
