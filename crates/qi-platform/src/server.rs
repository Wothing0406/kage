//! Ultra-lightweight Ubuntu + Docker monitor over existing Tailscale / SSH Key (`ssh.exe`).
//! Zero extra Rust SSH deps, zero agent to install on Ubuntu, zero exposed Docker TCP ports!
use crossbeam_channel::Sender;
use qi_core::{AppConfig, DockerContainerInfo, IslandCommand, ServerStatus};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn is_safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ':'))
}

/// Fetches CPU load, RAM %, Disk /, Uptime, and Docker container states in one single SSH call.
fn poll_ubuntu_docker(target: &str) -> ServerStatus {
    let remote = r#"echo "LOAD=$(cut -d' ' -f1 /proc/loadavg)"; echo "RAM=$(free | awk '/Mem:/ {printf "%.0f", $3*100/$2}')"; echo "DISK=$(df -P / | awk 'NR==2 {gsub("%","",$5); print $5}')"; echo "UP=$(uptime -p 2>/dev/null | sed 's/up //')"; docker ps -a --format 'C|{{.Names}}|{{.State}}|{{.Status}}' 2>/dev/null"#;

    let out = Command::new("ssh")
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=4",
            "-o",
            "StrictHostKeyChecking=accept-new",
            target,
            remote,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let Ok(output) = out else {
        return ServerStatus {
            target: target.into(),
            last_error: Some("Không gọi được ssh.exe".into()),
            ..Default::default()
        };
    };
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr)
            .lines()
            .next()
            .unwrap_or("SSH kết nối thất bại")
            .trim()
            .chars()
            .take(48)
            .collect();
        return ServerStatus {
            target: target.into(),
            last_error: Some(err),
            ..Default::default()
        };
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let mut status = ServerStatus {
        target: target.into(),
        online: true,
        ..Default::default()
    };

    for line in text.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("LOAD=") {
            status.load_1m = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("RAM=") {
            status.ram_pct = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("DISK=") {
            status.disk_pct = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("UP=") {
            status.uptime = v.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("C|") {
            let parts: Vec<&str> = rest.splitn(3, '|').collect();
            if parts.len() == 3 {
                let state = parts[1].to_lowercase();
                let st_text = parts[2].to_string();
                let healthy =
                    state == "running" && !st_text.to_lowercase().contains("unhealthy");
                status.containers.push(DockerContainerInfo {
                    name: parts[0].to_string(),
                    state,
                    status: st_text,
                    healthy,
                });
            }
        }
    }

    // Put unhealthy / stopped containers FIRST so bugs jump out immediately!
    status
        .containers
        .sort_by_key(|c| if c.healthy { 1 } else { 0 });
    status.containers.truncate(8);
    status
}

pub fn spawn_server_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-server".into())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let target = AppConfig::load().server_ssh_target.trim().to_string();
                if target.is_empty() || !is_safe_name(&target) {
                    for _ in 0..10 {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                    continue;
                }

                let st = poll_ubuntu_docker(&target);
                let _ = cmd_tx.send(IslandCommand::UpdateServer(st));

                for _ in 0..30 {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            }
        })
        .ok();
}

/// Opens an interactive SSH terminal window into the Ubuntu server.
pub fn open_ssh_terminal(target: &str) {
    if !is_safe_name(target) {
        return;
    }
    let _ = Command::new("cmd")
        .args(["/c", "start", "", "ssh", target])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Opens a live tailing `docker logs -f --tail 100` terminal for inspecting container bugs.
pub fn open_container_logs(target: &str, container: &str) {
    if !is_safe_name(target) || !is_safe_name(container) {
        return;
    }
    let remote = format!("docker logs -f --tail 100 {container}");
    let _ = Command::new("cmd")
        .args(["/c", "start", "", "ssh", "-t", target, &remote])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Safely restarts a single whitelisted container (name validated strictly).
pub fn restart_container(target: &str, container: &str) {
    if !is_safe_name(target) || !is_safe_name(container) {
        return;
    }
    let remote = format!("docker restart {container}");
    let t = target.to_string();
    thread::spawn(move || {
        let _ = Command::new("ssh")
            .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", &t, &remote])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    });
}
