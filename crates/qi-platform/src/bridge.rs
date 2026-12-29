//! Lightweight localhost HTTP bridge (`127.0.0.1:47821`) for:
//! - `POST /notify`: Web notifications from Chrome/Edge extension (with exact clickable URL!)
//! - `POST /video`: Active YouTube tab URL + timestamp for Video mini
//! - `POST /hook`: Real Antigravity lifecycle hooks (`~/.gemini/config/hooks.json`)
use crossbeam_channel::Sender;
use qi_core::{IslandCommand, NotificationToast, VideoSession};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const BRIDGE_ADDR: &str = "127.0.0.1:47821";

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk.len() > 2 && chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk.len() > 3 && chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

fn parse_query_u32(path_and_query: &str, key: &str) -> Option<u32> {
    let q = path_and_query.split_once('?')?.1;
    for pair in q.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return v.parse::<u32>().ok();
        }
    }
    None
}

fn handle_client(mut stream: TcpStream, cmd_tx: &Sender<IslandCommand>) {
    // CRITICAL FIX (Windows): Accepted TcpStream inherits non-blocking mode from TcpListener!
    // Force blocking mode so multi-packet `/video_frame*` payloads never truncate at WouldBlock.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let mut buf = Vec::with_capacity(96 * 1024);
    let mut tmp = [0u8; 16_384];
    let mut header_end = None;
    let mut content_len = 0usize;

    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.lines() {
                            if line.to_ascii_lowercase().starts_with("content-length:") {
                                if let Some(v) = line.split(':').nth(1) {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        header_end = Some(pos + 4);
                    }
                }
                if let Some(he) = header_end {
                    if buf.len() >= he + content_len || buf.len() > 524_288 {
                        break;
                    }
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }

    let Some(he) = header_end else {
        return;
    };
    let head = String::from_utf8_lossy(&buf[..he]);
    let first_line = head.lines().next().unwrap_or("");
    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
    let body = &buf[he..];

    // CORS preflight for browser extension requests
    if first_line.starts_with("OPTIONS") {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, GET, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    // Fast binary RGBA path (zero JSON/base64/PNG overhead -> smooth 60 FPS!)
    if path.starts_with("/video_frame_raw") {
        let w = parse_query_u32(path, "w").unwrap_or(0);
        let h = parse_query_u32(path, "h").unwrap_or(0);
        let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        if w > 0 && w <= 320 && h > 0 && h <= 240 && body.len() == expected {
            let _ = cmd_tx.send(IslandCommand::UpdateVideoFrameRaw {
                width: w,
                height: h,
                rgba: body.to_vec(),
            });
        }
        let ok_resp = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
        let _ = stream.write_all(ok_resp.as_bytes());
        return;
    }

    if let Ok(json) = serde_json::from_slice::<Value>(body) {
        match path {
            "/notify" => {
                let app_name = json.get("app").and_then(|v| v.as_str()).unwrap_or("Web").to_string();
                let title = json.get("title").and_then(|v| v.as_str()).unwrap_or("Thông báo").to_string();
                let msg = json.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let url = json.get("url").and_then(|v| v.as_str()).map(|s| s.to_string());
                let _ = cmd_tx.send(IslandCommand::PushNotification(NotificationToast {
                    badge_tag: app_name.chars().take(6).collect(),
                    app_name,
                    title,
                    body: msg,
                    url,
                }));
            }
            "/video" => {
                if let Some(url) = json.get("url").and_then(|v| v.as_str()) {
                    let title = json.get("title").and_then(|v| v.as_str()).unwrap_or("Video").to_string();
                    let ts = json.get("timestamp").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0) as f32;
                    let _ = cmd_tx.send(IslandCommand::UpdateVideoSession(Some(VideoSession {
                        url: url.to_string(),
                        title,
                        timestamp_secs: ts,
                    })));
                }
            }
            "/video_frame" => {
                if let Some(b64) = json.get("png_b64").and_then(|v| v.as_str()) {
                    let clean = b64.split(',').next_back().unwrap_or(b64);
                    if let Some(bytes) = decode_base64(clean) {
                        if bytes.len() <= 256 * 1024 {
                            let _ = cmd_tx.send(IslandCommand::UpdateVideoFrame(bytes));
                        }
                    }
                }
            }
            "/hook" => {
                // Antigravity lifecycle hook payload (conversationId, workspacePaths, transcriptPath, fullyIdle)
                let idle = json.get("fullyIdle").and_then(|v| v.as_bool()).unwrap_or(false);
                if idle {
                    let title = json
                        .get("workspacePaths")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|v| v.as_str())
                        .and_then(|p| std::path::Path::new(p).file_name())
                        .map(|n| format!("Xong việc tại {}", n.to_string_lossy()))
                        .unwrap_or_else(|| "Antigravity đã xong!".into());
                    let _ = cmd_tx.send(IslandCommand::PushNotification(NotificationToast {
                        app_name: "Antigravity".into(),
                        title,
                        body: "Bấm Xem ngay để mở đúng cửa sổ.".into(),
                        badge_tag: "AI".into(),
                        url: None,
                    }));
                }
            }
            _ => {}
        }
    }

    let ok_resp = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
    let _ = stream.write_all(ok_resp.as_bytes());
}

pub fn spawn_bridge_server(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-bridge".into())
        .spawn(move || {
            let Ok(listener) = TcpListener::bind(BRIDGE_ADDR) else {
                return;
            };
            // Blocking accept: 0 idle CPU wakeups and 0 ms latency when Chrome extension connects.
            for incoming in listener.incoming() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match incoming {
                    Ok(stream) => handle_client(stream, &cmd_tx),
                    Err(_) => thread::sleep(Duration::from_millis(250)),
                }
            }
        })
        .ok();
}
