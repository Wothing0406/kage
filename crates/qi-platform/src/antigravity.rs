use chrono::{DateTime, Utc};
use crossbeam_channel::Sender;
use qi_core::{AntigravityStatus, IslandCommand, ModelQuotaGroup};
use serde_json::Value;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn brain_dir() -> Option<PathBuf> {
    let profile = std::env::var("USERPROFILE").ok()?;
    let p = PathBuf::from(profile)
        .join(".gemini")
        .join("antigravity")
        .join("brain");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

fn clean_ai_title(raw: &str) -> String {
    let stripped: String = raw
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '#' | '_'))
        .collect();
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.len() > 42 {
        let mut s: String = chars[..41].iter().collect();
        s.push('…');
        s
    } else {
        collapsed
    }
}

fn format_reset_vi(reset_iso: &str) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(reset_iso) else {
        return String::new();
    };
    let now = Utc::now();
    let secs = (dt.with_timezone(&Utc) - now).num_seconds();
    if secs <= 0 {
        return "sắp hồi".into();
    }
    let mins = secs / 60;
    let hours = mins / 60;
    let days = hours / 24;
    if days > 0 {
        format!("{}n {}g", days, hours % 24)
    } else if hours > 0 {
        format!("{}g {}p", hours, mins % 60)
    } else {
        format!("{}p", mins.max(1))
    }
}

fn find_agy_exe() -> Option<PathBuf> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("agy").join("bin").join("agy.exe");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn fetch_agy_quota() -> (Vec<ModelQuotaGroup>, String) {
    let Some(agy) = find_agy_exe() else {
        return (Vec::new(), "Chưa cài CLI agy".into());
    };
    let output = Command::new(agy)
        .args(["-p", "/usage", "--output-format", "json"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let Ok(out) = output else {
        return (Vec::new(), "Không gọi được agy".into());
    };
    if !out.status.success() {
        return (Vec::new(), "agy /usage lỗi".into());
    }
    let Ok(json): Result<Value, _> = serde_json::from_slice(&out.stdout) else {
        return (Vec::new(), "JSON quota không hợp lệ".into());
    };
    let Some(groups) = json
        .pointer("/command/data/groups")
        .and_then(|v| v.as_array())
    else {
        return (Vec::new(), "Không có dữ liệu quota".into());
    };

    let mut parsed = Vec::new();
    for g in groups {
        let raw_name = g.get("name").and_then(|v| v.as_str()).unwrap_or("Model");
        let name = if raw_name.contains("Gemini") {
            "Gemini"
        } else if raw_name.contains("Claude") {
            "Claude / GPT"
        } else {
            raw_name
        }
        .to_string();

        let mut weekly_pct = 0u8;
        let mut weekly_reset = String::new();
        let mut five_hour_pct = None;
        let mut five_hour_reset = String::new();

        if let Some(buckets) = g.get("buckets").and_then(|v| v.as_array()) {
            for b in buckets {
                let window = b.get("window").and_then(|v| v.as_str()).unwrap_or("");
                let disabled = b.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
                let frac = b
                    .get("remaining_fraction")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0);
                let pct = (frac * 100.0).round() as u8;
                let reset = b
                    .get("reset_time")
                    .and_then(|v| v.as_str())
                    .map(format_reset_vi)
                    .unwrap_or_default();

                if window == "weekly" {
                    weekly_pct = pct;
                    weekly_reset = reset;
                } else if window == "5h" && !disabled {
                    five_hour_pct = Some(pct);
                    five_hour_reset = reset;
                }
            }
        }

        parsed.push(ModelQuotaGroup {
            name,
            weekly_pct,
            weekly_reset,
            five_hour_pct,
            five_hour_reset,
        });
    }

    let note = if parsed.is_empty() {
        "Không có nhóm model".into()
    } else {
        "Quota trực tiếp từ agy".into()
    };
    (parsed, note)
}

/// Read-only local monitor for Antigravity workspace activity + sparse `agy /usage` quota poller.
pub fn spawn_antigravity_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    let shared_quota: Arc<Mutex<(Vec<ModelQuotaGroup>, String)>> =
        Arc::new(Mutex::new((Vec::new(), "Đang tải quota từ agy...".into())));

    // Sparse background quota fetcher (startup + every 10 minutes; never blocks main/activity loop).
    {
        let q_ref = shared_quota.clone();
        let stop_q = stop.clone();
        thread::Builder::new()
            .name("qi-agy-quota".into())
            .spawn(move || {
                while !stop_q.load(Ordering::Relaxed) {
                    let res = fetch_agy_quota();
                    if let Ok(mut guard) = q_ref.lock() {
                        *guard = res;
                    }
                    // Sleep 10 minutes in 5s chunks so stop flag exits promptly.
                    for _ in 0..120 {
                        if stop_q.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_secs(5));
                    }
                }
            })
            .ok();
    }

    thread::Builder::new()
        .name("qi-antigravity".into())
        .spawn(move || {
            let started = Instant::now();
            let mut last_sent = AntigravityStatus::default();
            let mut cached_md: Option<(PathBuf, SystemTime, String, String)> = None;

            while !stop.load(Ordering::Relaxed) {
                let (quotas, quota_note) = shared_quota
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| (Vec::new(), String::new()));

                let mut is_running = false;
                let mut active_task = "Antigravity AI sẵn sàng".to_string();
                let mut last_message = "Chưa có tác vụ AI nào đang chạy".to_string();
                let mut today_count = 0u32;

                if let Some(root) = brain_dir() {
                    let now = SystemTime::now();
                    let mut newest_mtime = SystemTime::UNIX_EPOCH;
                    let mut newest_conv: Option<PathBuf> = None;

                    if let Ok(entries) = fs::read_dir(&root) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if !path.is_dir() {
                                continue;
                            }
                            let transcript = path
                                .join(".system_generated")
                                .join("logs")
                                .join("transcript.jsonl");
                            let mtime = fs::metadata(&transcript)
                                .or_else(|_| fs::metadata(&path))
                                .and_then(|m| m.modified())
                                .unwrap_or(SystemTime::UNIX_EPOCH);

                            if let Ok(age) = now.duration_since(mtime) {
                                if age.as_secs() < 86_400 {
                                    today_count += 1;
                                }
                            }
                            if mtime > newest_mtime {
                                newest_mtime = mtime;
                                newest_conv = Some(path);
                            }
                        }
                    }

                    is_running = now
                        .duration_since(newest_mtime)
                        .map(|d| d.as_secs() < 15)
                        .unwrap_or(false);

                    active_task = if is_running {
                        "Antigravity AI đang làm việc...".into()
                    } else {
                        "Antigravity AI sẵn sàng".into()
                    };
                    last_message = format!("Hôm nay: {} phiên hoạt động", today_count);

                    if let Some(conv) = newest_conv {
                        if let Ok(files) = fs::read_dir(&conv) {
                            let mut latest_md: Option<(SystemTime, PathBuf)> = None;
                            for f in files.flatten() {
                                let p = f.path();
                                if p.extension().and_then(|e| e.to_str()) == Some("md") {
                                    if let Ok(mt) = f.metadata().and_then(|m| m.modified()) {
                                        if latest_md.as_ref().is_none_or(|(t, _)| mt > *t) {
                                            latest_md = Some((mt, p));
                                        }
                                    }
                                }
                            }
                            if let Some((md_mt, md_path)) = latest_md {
                                // Only re-read the .md file when its path or mtime actually changes.
                                let cache_hit = cached_md
                                    .as_ref()
                                    .is_some_and(|(cp, cmt, _, _)| cp == &md_path && *cmt == md_mt);
                                if cache_hit {
                                    if let Some((_, _, ref t, ref m)) = cached_md {
                                        active_task = t.clone();
                                        last_message = m.clone();
                                    }
                                } else if let Ok(txt) = fs::read_to_string(&md_path) {
                                    if let Some(h1) =
                                        txt.lines().find(|l| l.trim_start().starts_with("# "))
                                    {
                                        active_task = clean_ai_title(h1);
                                    }
                                    if let Some(fname) = md_path.file_name() {
                                        last_message =
                                            format!("Tài liệu mới: {}", fname.to_string_lossy());
                                    }
                                    cached_md = Some((
                                        md_path,
                                        md_mt,
                                        active_task.clone(),
                                        last_message.clone(),
                                    ));
                                }
                            }
                        }
                    }
                }

                let status = AntigravityStatus {
                    is_running,
                    active_task,
                    last_message,
                    active_sessions_today: today_count,
                    session_elapsed_mins: (started.elapsed().as_secs() / 60) as u32,
                    quotas,
                    quota_note,
                };

                if status != last_sent {
                    last_sent = status.clone();
                    let _ = cmd_tx.send(IslandCommand::UpdateAntigravity(status));
                }

                thread::sleep(Duration::from_secs(6));
            }
        })
        .ok();
}
