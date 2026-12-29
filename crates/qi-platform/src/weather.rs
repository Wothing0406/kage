//! Free Open-Meteo weather fetcher via native WinHTTP (zero API key, refreshes every 30 min).
use crossbeam_channel::Sender;
use qi_core::{IslandCommand, WeatherInfo};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE,
};

fn wmo_code_vi(code: i64) -> &'static str {
    match code {
        0 => "Trời quang",
        1..=3 => "Ít mây",
        45 | 48 => "Sương mù",
        51..=57 => "Mưa phùn",
        61..=65 => "Mưa rào",
        66 | 67 => "Mưa lạnh",
        80..=82 => "Mưa rào nhẹ",
        95..=99 => "Giông sét",
        _ => "Nhiều mây",
    }
}

fn fetch_open_meteo(lat: f64, lon: f64, city: &str) -> Option<WeatherInfo> {
    let path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code&timezone=auto"
    );
    let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let session = WinHttpOpen(
            w!("KageNeko/1.0"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            None,
            None,
            0,
        );
        if session.is_null() {
            return None;
        }
        let connect = WinHttpConnect(session, w!("api.open-meteo.com"), 443, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let req = WinHttpOpenRequest(
            connect,
            w!("GET"),
            windows::core::PCWSTR(path_w.as_ptr()),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return None;
        }

        let mut body = Vec::new();
        let sent = WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok();
        if sent {
            loop {
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read = 0u32;
                if WinHttpReadData(req, chunk.as_mut_ptr() as *mut _, avail, &mut read).is_ok()
                    && read > 0
                {
                    body.extend_from_slice(&chunk[..read as usize]);
                } else {
                    break;
                }
                if body.len() > 16_384 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);

        let json: Value = serde_json::from_slice(&body).ok()?;
        let temp = json.pointer("/current/temperature_2m")?.as_f64()? as f32;
        let code = json.pointer("/current/weather_code")?.as_i64().unwrap_or(1);
        Some(WeatherInfo {
            temp_c: temp,
            condition_vi: wmo_code_vi(code).into(),
            location_name: city.into(),
        })
    }
}

pub fn spawn_weather_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-weather".into())
        .spawn(move || {
            // Default: TP. Hồ Chí Minh (free Open-Meteo, no API key needed).
            while !stop.load(Ordering::Relaxed) {
                if let Some(info) = fetch_open_meteo(10.8231, 106.6297, "TP.HCM") {
                    let _ = cmd_tx.send(IslandCommand::UpdateWeather(info));
                }
                for _ in 0..360 {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    thread::sleep(Duration::from_secs(5));
                }
            }
        })
        .ok();
}
