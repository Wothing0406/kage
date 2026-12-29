//! Built-in KageDrop LAN receiver (`0.0.0.0:47822`) — zero third-party apps required!
//! Supports multi-file photo/video uploads (60s timeout for large iPhone photos) + direct text/link push to Kệ File.
use crossbeam_channel::Sender;
use qi_core::{IslandCommand, NotificationToast};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const KAGEDROP_PORT: u16 = 47822;

const UPLOAD_HTML: &str = r#"<!doctype html><html lang="vi"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>KageDrop</title><style>*{box-sizing:border-box}body{background:#0b0d11;color:#e8eaed;font-family:-apple-system,system-ui,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;padding:16px}.card{background:#121622;border:1px solid #2b3550;padding:20px;border-radius:16px;width:100%;max-width:380px}.hdr{display:flex;align-items:center;justify-content:space-between;margin-bottom:12px}h2{margin:0;color:#8ab4f8;font-size:20px}.dot{color:#34a853;font-size:12px;font-weight:600}.drop{border:2px dashed #2b3550;border-radius:12px;padding:18px;text-align:center;margin:10px 0;background:#0e121c}input[type=file]{width:100%;color:#9aa0a6;margin-top:8px}textarea{width:100%;background:#0e121c;color:#e8eaed;border:1px solid #2b3550;border-radius:10px;padding:10px;margin-top:10px;min-height:64px;font:inherit}button{background:#4285f4;color:#fff;border:0;padding:12px;border-radius:10px;font-weight:700;width:100%;font-size:14px;margin-top:10px;cursor:pointer}button.sec{background:#1e2638;color:#8ab4f8}#st{margin-top:10px;color:#34a853;font-size:13px;text-align:center;min-height:18px}</style></head><body><div class="card"><div class="hdr"><h2>KageDrop</h2><span class="dot">● LAN Direct</span></div><div class="drop"><div>Chọn ảnh, video hoặc nhiều file</div><input id="f" type="file" multiple></div><button onclick="sendFiles()">Gửi file / ảnh về PC</button><textarea id="t" placeholder="Hoặc dán text / link để gửi nhanh sang Clipboard PC..."></textarea><button class="sec" onclick="sendText()">Gửi text / link</button><button class="sec" onclick="testPhone()">Thử thông báo điện thoại</button><div id="st"></div></div><script>const st=document.getElementById('st');async function sendFiles(){const fs=document.getElementById('f').files;if(!fs.length){st.textContent='Chưa chọn file nào';return;}for(let i=0;i<fs.length;i++){const f=fs[i];st.textContent=`Đang gửi (${i+1}/${fs.length}) ${f.name}...`;const r=await fetch('/drop?name='+encodeURIComponent(f.name||'photo.jpg'),{method:'POST',body:f});if(!r.ok){st.textContent='Lỗi gửi '+f.name;return;}}st.textContent=`Đã gửi ${fs.length} mục vào Kệ File!`;}async function sendText(){const v=document.getElementById('t').value.trim();if(!v)return;const r=await fetch('/text',{method:'POST',body:v});st.textContent=r.ok?'Đã lưu vào Kệ File / Clipboard!':'Lỗi gửi text';if(r.ok)document.getElementById('t').value='';}async function testPhone(){const r=await fetch('/notify',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({app:'iPhone',title:'Kết nối thành công!',body:'Tin nhắn & cuộc gọi sẽ đẩy qua KageDrop.'})});st.textContent=r.ok?'Đã bắn thông báo lên PC!':'Lỗi kết nối';}</script></body></html>"#;

pub fn local_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".into()
}

fn sanitize_filename(raw: &str) -> String {
    let mut out = String::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v as char);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    let clean: String = out
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    if clean.trim().is_empty() {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("kagedrop_{ts}.jpg")
    } else {
        clean.trim().to_string()
    }
}

fn drop_dir() -> PathBuf {
    let base = dirs::download_dir().unwrap_or_else(std::env::temp_dir);
    let d = base.join("KageDrop");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn handle_client(mut stream: TcpStream, cmd_tx: &Sender<IslandCommand>) {
    // CRITICAL FIX (Windows): Accepted TcpStream inherits non-blocking mode from TcpListener!
    // Force blocking mode so stream.read() waits cleanly for all Wi-Fi packets instead of truncating at WouldBlock!
    let _ = stream.set_nonblocking(false);
    // Generous 60s timeout so large high-res iPhone photos never cut off mid-upload!
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut header_buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 8192];
    let mut header_end = None;
    let mut content_len = 0usize;

    while header_end.is_none() {
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => {
                header_buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = header_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let hdr = String::from_utf8_lossy(&header_buf[..pos]);
                    for line in hdr.lines() {
                        if line.to_ascii_lowercase().starts_with("content-length:") {
                            if let Some(v) = line.split(':').nth(1) {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    header_end = Some(pos + 4);
                }
                if header_buf.len() > 32_768 {
                    return;
                }
            }
            Err(_) => return,
        }
    }

    let he = header_end.unwrap();
    let head = String::from_utf8_lossy(&header_buf[..he]);
    let first_line = head.lines().next().unwrap_or("");
    let target = first_line.split_whitespace().nth(1).unwrap_or("/");

    if first_line.starts_with("GET") {
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
            UPLOAD_HTML.len(),
            UPLOAD_HTML
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if first_line.starts_with("POST")
        && (target.starts_with("/notify") || target.starts_with("/call"))
        && content_len <= 64 * 1024
    {
        let mut payload = header_buf[he..].to_vec();
        while payload.len() < content_len {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => payload.extend_from_slice(&tmp[..n]),
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        payload.truncate(content_len);
        if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&payload) {
            let is_call = target.starts_with("/call");
            let app_name = json
                .get("app")
                .and_then(|v| v.as_str())
                .unwrap_or(if is_call { "Điện thoại" } else { "Phone" })
                .to_string();
            let raw_title = json
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(if is_call { "Cuộc gọi đến" } else { "Thông báo mới" });
            let title = if is_call && !raw_title.to_lowercase().contains("gọi") {
                format!("Cuộc gọi đến: {raw_title}")
            } else {
                raw_title.to_string()
            };
            let body = json
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let url = json
                .get("url")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty());
            let badge_tag = if is_call {
                "CALL".into()
            } else if app_name.to_lowercase().contains("iphone") {
                "IOS".into()
            } else if app_name.to_lowercase().contains("android") {
                "ADR".into()
            } else {
                app_name.chars().take(6).collect()
            };
            let _ = cmd_tx.send(IslandCommand::PushNotification(NotificationToast {
                badge_tag,
                app_name,
                title,
                body,
                url,
            }));
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\n\r\nOK");
            return;
        }
    }

    if first_line.starts_with("POST") && target.starts_with("/text") && content_len <= 256 * 1024 {
        let mut payload = header_buf[he..].to_vec();
        while payload.len() < content_len {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => payload.extend_from_slice(&tmp[..n]),
                Err(_) => break,
            }
        }
        payload.truncate(content_len);
        if let Ok(text) = String::from_utf8(payload) {
            let _ = cmd_tx.send(IslandCommand::PushClipboardText(text));
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK");
            return;
        }
    }

    if first_line.starts_with("POST") && target.starts_with("/drop") && content_len <= 100 * 1024 * 1024 {
        let raw_name = target
            .split("name=")
            .nth(1)
            .and_then(|s| s.split('&').next())
            .unwrap_or("photo.jpg");
        let filename = sanitize_filename(raw_name);
        let out_path = drop_dir().join(filename);

        let mut payload = header_buf[he..].to_vec();
        while payload.len() < content_len {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => payload.extend_from_slice(&tmp[..n]),
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if payload.len() == content_len && content_len > 0 {
            if std::fs::write(&out_path, &payload).is_ok() {
                let _ = cmd_tx.send(IslandCommand::DropFiles(vec![out_path]));
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK");
                return;
            }
        }
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 10\r\n\r\nINCOMPLETE");
        return;
    }

    let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 3\r\n\r\nERR");
}

pub fn spawn_kagedrop_server(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    let ip = local_lan_ip();
    let addr = format!("{ip}:{KAGEDROP_PORT}");
    let _ = cmd_tx.send(IslandCommand::SetKageDropAddr(addr));

    thread::Builder::new()
        .name("qi-kagedrop".into())
        .spawn(move || {
            let Ok(listener) = TcpListener::bind(("0.0.0.0", KAGEDROP_PORT)) else {
                return;
            };
            let _ = listener.set_nonblocking(true);
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => handle_client(stream, &cmd_tx),
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(120));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(250)),
                }
            }
        })
        .ok();
}
