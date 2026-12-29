//! Renders real PNG frames of Kage so they can be inspected by eye.
//! Run: cargo test -p qi-render --test visual_snapshots -- --nocapture
use qi_core::{
    AntigravityStatus, AppConfig, DeckPage, IslandCommand, IslandCoordinator, LyricLine, MediaInfo,
    MediaKind, ModelQuotaGroup, PeripheralEvent, PeripheralKind,
};
use qi_render::IslandRenderer;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;

fn out_dir() -> PathBuf {
    let d = std::env::var("KAGE_SNAP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("kage_snaps"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn settle(c: &mut IslandCoordinator, r: &mut IslandRenderer, secs: f32) {
    let mut t = 0.0;
    while t < secs {
        c.tick(1.0 / 60.0);
        let s = c.snapshot();
        r.advance_sprite(&s, 1.0 / 60.0);
        t += 1.0 / 60.0;
    }
}

fn shot(c: &mut IslandCoordinator, r: &mut IslandRenderer, cfg: &AppConfig, name: &str) {
    let snap = c.snapshot();
    r.render_internal(&snap, cfg);
    let p = out_dir().join(format!("ui_verify_{name}.png"));
    r.save_png(&p).unwrap();
    println!("SNAP {} mode={:?}", p.display(), snap.mode);
}

#[test]
fn render_all_key_states() {
    let cfg = AppConfig::default();
    let mut r = IslandRenderer::new(HWND::default(), 592, 260, 1.5).unwrap();

    // a) Default Núp hairline (160x3 flush at top edge)
    let mut c = IslandCoordinator::new(cfg.clone());
    settle(&mut c, &mut r, 0.5);
    shot(&mut c, &mut r, &cfg, "a_dormant");

    // b) Hover 250ms -> Ló (Peek) pill (never auto-expands!)
    c.handle(IslandCommand::SetHovered(true));
    settle(&mut c, &mut r, 0.9);
    shot(&mut c, &mut r, &cfg, "b_peek");

    // c) Charging toast (Vietnamese diacritics)
    let mut c = IslandCoordinator::new(cfg.clone());
    c.handle(IslandCommand::PushPeripheral(PeripheralEvent {
        kind: PeripheralKind::BatteryCharging,
        device_name: "Đang cắm sạc".into(),
        connected: true,
        battery_percent: Some(76),
    }));
    settle(&mut c, &mut r, 0.9);
    shot(&mut c, &mut r, &cfg, "c_toast_charging");

    // d) Click -> Expanded Dojo page with Sakura background
    let mut c = IslandCoordinator::new(cfg.clone());
    c.handle(IslandCommand::SetHovered(true));
    c.handle(IslandCommand::ToggleExpand);
    settle(&mut c, &mut r, 1.0);
    shot(&mut c, &mut r, &cfg, "d_dojo");

    // e) Media + synced lyrics
    let mut c = IslandCoordinator::new(cfg.clone());
    c.handle(IslandCommand::SetHovered(true));
    c.handle(IslandCommand::UpdateMedia(Some(MediaInfo {
        title: "giá như".into(),
        artist: "SOOBIN".into(),
        source_app: "Chrome · YouTube".into(),
        is_playing: true,
        kind: MediaKind::Music,
        position_secs: 12.0,
        duration_secs: 223.0,
        progress: 0.05,
        lyrics: vec![
            LyricLine {
                time_secs: 10.0,
                text: "Khi nắng nhẹ nhàng buông".into(),
            },
            LyricLine {
                time_secs: 15.0,
                text: "Giá như anh được ở bên em lâu hơn".into(),
            },
        ],
        ..Default::default()
    })));
    c.handle(IslandCommand::ToggleExpand);
    settle(&mut c, &mut r, 1.0);
    shot(&mut c, &mut r, &cfg, "e_media");

    // f) Antigravity AI page with live model quota ninja bars
    c.handle(IslandCommand::UpdateAntigravity(AntigravityStatus {
        is_running: true,
        active_task: "KageNeko — Build hoàn tất".into(),
        last_message: "Tài liệu mới: walkthrough.md".into(),
        active_sessions_today: 4,
        session_elapsed_mins: 18,
        quotas: vec![
            ModelQuotaGroup {
                name: "Gemini".into(),
                weekly_pct: 99,
                weekly_reset: "2n 6g".into(),
                five_hour_pct: Some(99),
                five_hour_reset: "4g 59p".into(),
            },
            ModelQuotaGroup {
                name: "Claude / GPT".into(),
                weekly_pct: 0,
                weekly_reset: "6n 15g".into(),
                five_hour_pct: None,
                five_hour_reset: String::new(),
            },
        ],
        quota_note: "Quota trực tiếp từ agy".into(),
    }));
    c.handle(IslandCommand::SelectPage(DeckPage::Ai));
    settle(&mut c, &mut r, 1.0);
    shot(&mut c, &mut r, &cfg, "f_ai_quota");

    // g) Kệ File with clipboard text, file, AND image items
    c.handle(IslandCommand::PushClipboardText("cargo build --release --workspace".into()));
    c.handle(IslandCommand::PushClipboardFiles(vec![PathBuf::from("C:\\Projects\\KageNeko.zip")]));
    c.handle(IslandCommand::PushClipboardImage {
        path: PathBuf::from("C:\\Temp\\screenshot.bmp"),
        dims_label: "1920×1080".into(),
    });
    c.handle(IslandCommand::SelectPage(DeckPage::Shelf));
    settle(&mut c, &mut r, 0.8);
    shot(&mut c, &mut r, &cfg, "g_shelf");

    // h) Dynamic real Devices tab (animated pixel icons + built-in KageDrop LAN)
    let mut c2 = IslandCoordinator::new(cfg.clone());
    c2.handle(IslandCommand::SetHovered(true));
    c2.handle(IslandCommand::ToggleExpand);
    c2.handle(IslandCommand::UpdateDevices(vec![
        qi_core::ConnectedDevice {
            name: "G321 LIGHTSPEED".into(),
            category: qi_core::DeviceCategory::Headset,
            link_label: "2.4G".into(),
            connected: true,
            battery_percent: None,
        },
        qi_core::ConnectedDevice {
            name: "Baseus Bowie WM02".into(),
            category: qi_core::DeviceCategory::Headset,
            link_label: "BT".into(),
            connected: true,
            battery_percent: None,
        },
        qi_core::ConnectedDevice {
            name: "iPhone".into(),
            category: qi_core::DeviceCategory::Bluetooth,
            link_label: "BT".into(),
            connected: true,
            battery_percent: None,
        },
    ]));
    c2.handle(IslandCommand::SetKageDropAddr("192.168.1.15:47822".into()));
    c2.handle(IslandCommand::SelectPage(DeckPage::Devices));
    settle(&mut c2, &mut r, 0.8);
    shot(&mut c2, &mut r, &cfg, "h_devices");

    // i) Tasks + Live Open-Meteo Weather
    c2.handle(IslandCommand::UpdateWeather(qi_core::WeatherInfo {
        temp_c: 29.0,
        condition_vi: "Ít mây".into(),
        location_name: "TP.HCM".into(),
    }));
    // j) Notification History tab (clickable rows + Windows banner toggle)
    c2.handle(IslandCommand::PushNotification(qi_core::NotificationToast {
        app_name: "GitHub".into(),
        title: "PR #42 merged".into(),
        body: "KageNeko build passed".into(),
        badge_tag: "GH".into(),
        url: Some("https://github.com".into()),
    }));
    c2.handle(IslandCommand::PushNotification(qi_core::NotificationToast {
        app_name: "Antigravity".into(),
        title: "Xong tác vụ code".into(),
        body: "Bấm để mở đúng cửa sổ".into(),
        badge_tag: "AI".into(),
        url: None,
    }));
    c2.handle(IslandCommand::HideToDormant);
    c2.handle(IslandCommand::SetHovered(false));
    c2.handle(IslandCommand::SetHovered(true));
    c2.handle(IslandCommand::ToggleExpand);
    c2.handle(IslandCommand::SelectPage(DeckPage::Notifications));
    settle(&mut c2, &mut r, 0.8);
    shot(&mut c2, &mut r, &cfg, "j_notifications");

    // k) Ubuntu + Docker Server tab (Tailscale / SSH)
    c2.handle(IslandCommand::UpdateServer(qi_core::ServerStatus {
        target: "ubuntu-ts".into(),
        online: true,
        load_1m: "0.42".into(),
        ram_pct: 58,
        disk_pct: 61,
        uptime: "12 days".into(),
        containers: vec![
            qi_core::DockerContainerInfo {
                name: "api-backend".into(),
                state: "exited".into(),
                status: "Exited (1) 2 mins ago".into(),
                healthy: false,
            },
            qi_core::DockerContainerInfo {
                name: "nginx-proxy".into(),
                state: "running".into(),
                status: "Up 12 days (healthy)".into(),
                healthy: true,
            },
            qi_core::DockerContainerInfo {
                name: "postgres-db".into(),
                state: "running".into(),
                status: "Up 12 days".into(),
                healthy: true,
            },
        ],
        last_error: None,
    }));
    c2.handle(IslandCommand::SelectPage(DeckPage::Server));
    settle(&mut c2, &mut r, 0.8);
    shot(&mut c2, &mut r, &cfg, "k_server");
}
