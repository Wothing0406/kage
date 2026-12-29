use crate::config::AppConfig;
use crate::spring::SpringValue;
use crate::state::*;
use chrono::{Local, Timelike};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum IslandCommand {
    SetHovered(bool),
    ToggleExpand,
    ToggleHide,
    Collapse,
    /// Hide back to the 160x3 dormant hairline; pointer must leave before peeking again.
    HideToDormant,
    SelectPage(DeckPage),
    NextPage,
    PrevPage,
    PokeCat,
    PetCat,
    CycleDojoScene,
    DropFiles(Vec<PathBuf>),
    PushClipboardText(String),
    PushClipboardFiles(Vec<PathBuf>),
    PushClipboardImage { path: PathBuf, dims_label: String },
    ShelfRemove(usize),
    ShelfClear,
    ClearNotificationHistory,
    SetWinToastsSuppressed(bool),
    UpdateAntigravity(AntigravityStatus),
    UpdateDevices(Vec<ConnectedDevice>),
    UpdateServer(ServerStatus),
    SetKageDropAddr(String),
    UpdateWeather(WeatherInfo),
    UpdateVideoSession(Option<VideoSession>),
    UpdateVideoFrame(Vec<u8>),
    UpdateVideoFrameRaw { width: u32, height: u32, rgba: Vec<u8> },
    SetCamOn(bool),
    UpdateCamFrame(Option<(u32, u32, Vec<u8>)>),
    SetVideoMode(bool),
    SetFullscreenOccluded(bool),
    UpdateMedia(Option<MediaInfo>),
    UpdateLyrics { title_key: String, lines: Vec<LyricLine> },
    UpdateTelemetry(TelemetrySnapshot),
    PushNotification(NotificationToast),
    PushPeripheral(PeripheralEvent),
    PushVolume(VolumeHudState),
    TriggerHydrationAlert,
    DrinkWaterDone,
    SnoozeHydration(u32),
    PomodoroStartOrToggle,
    PomodoroReset,
    PreviewBounce,
    UpdateConfig(AppConfig),
}

fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{} B", bytes)
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn mask_otp(text: &str) -> String {
    // Simple privacy mask for 4-8 digit numeric OTP codes in saved history
    text.split_whitespace()
        .map(|w| {
            let digits = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if (4..=8).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit()) {
                "••••••"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn history_path() -> PathBuf {
    AppConfig::config_dir().join("notifications.json")
}

fn load_notification_history() -> Vec<NotificationHistoryEntry> {
    let p = history_path();
    let Ok(raw) = std::fs::read_to_string(p) else {
        return Vec::new();
    };
    let cutoff = unix_now().saturating_sub(7 * 86_400);
    serde_json::from_str::<Vec<NotificationHistoryEntry>>(&raw)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.timestamp_unix >= cutoff)
        .take(50)
        .collect()
}

fn save_notification_history(entries: &[NotificationHistoryEntry]) {
    let p = history_path();
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(entries) {
        let _ = std::fs::write(p, json);
    }
}

pub struct IslandCoordinator {
    pub config: AppConfig,
    width: SpringValue,
    height: SpringValue,
    radius: SpringValue,
    opacity: SpringValue,
    content_opacity: SpringValue,
    pull_y: SpringValue,
    page_slide_x: SpringValue,

    pointer_inside: bool,
    hover_intent_secs: f32,
    leave_grace_secs: f32,
    peek_active: bool,
    require_leave_before_peek: bool,
    pinned_expanded: bool,
    user_hidden: bool,
    active_page: DeckPage,
    fullscreen_occluded: bool,

    // Autonomous Pixel Tabby Cat state machine
    cat_x: f32,
    cat_facing_right: bool,
    cat_roam_walking: bool,
    cat_roam_timer: f32,
    cat_reaction: Option<CatAction>,
    cat_reaction_secs: f32,
    cat_speech: Option<String>,
    poke_burst_count: u8,
    poke_window_secs: f32,

    pet: PetState,
    shelf: Vec<ShelfItem>,
    antigravity: AntigravityStatus,
    media: Option<MediaInfo>,
    cached_lyrics_key: String,
    cached_lyrics: Vec<LyricLine>,
    last_video_sync_age: f32,
    last_smtc_key: String,
    last_smtc_pos: f32,
    telemetry: TelemetrySnapshot,
    weather: Option<WeatherInfo>,
    video_session: Option<VideoSession>,
    video_frame_png: Option<Vec<u8>>,
    video_frame_rgba: Option<(u32, u32, Vec<u8>)>,
    video_frame_seq: u64,
    cam_on: bool,
    cam_frame_rgba: Option<(u32, u32, Vec<u8>)>,
    video_mode: bool,
    notification_history: Vec<NotificationHistoryEntry>,
    win_toasts_suppressed: bool,
    gamepad_connected: bool,
    gamepad_name: String,
    gamepad_battery: Option<u8>,
    headset_connected: bool,
    headset_name: String,
    headset_battery: Option<u8>,
    connected_devices: Vec<ConnectedDevice>,
    server: ServerStatus,
    kagedrop_addr: String,
    pomodoro: PomodoroState,
    hydration: HydrationState,

    active_toast: Option<ToastPayload>,
    toast_remaining_secs: f32,
    toast_total_secs: f32,

    /// Seconds spent in plain CompactIdle with no pointer/activity -> Dormant after DORMANT_AFTER_SECS.
    idle_secs: f32,
    springs_animating: bool,
    second_accum: f32,
    glow_phase: f32,
    eq_phase: f32,
    cached_time: String,
    cached_date: String,
    is_late_night: bool,
}

// Exact timings from "KageNeko: Logic ẩn và núp"
const PEEK_HOVER_DELAY_SECS: f32 = 0.25;
const PEEK_LEAVE_GRACE_SECS: f32 = 0.40;
const EXPANDED_LEAVE_GRACE_SECS: f32 = 0.60;

impl IslandCoordinator {
    pub fn new(config: AppConfig) -> Self {
        let now = Local::now();
        let time_fmt = if config.show_24h_clock { "%H:%M" } else { "%I:%M %p" };
        let pomodoro = PomodoroState {
            phase: PomodoroPhase::Idle,
            running: false,
            remaining_secs: config.pomodoro_focus_mins * 60,
            total_secs: config.pomodoro_focus_mins * 60,
            completed_sessions: 0,
        };
        let hydration = HydrationState {
            cups_today: 0,
            daily_goal: config.hydration_daily_goal,
            secs_until_next: config.hydration_interval_mins * 60,
            alert_active: false,
        };
        let pet = PetState {
            scene: config.dojo_scene,
            ..PetState::default()
        };

        let mut this = Self {
            config,
            width: SpringValue::new(230.0),
            height: SpringValue::new(40.0),
            radius: SpringValue::new(20.0),
            opacity: SpringValue::with_epsilon(1.0, 0.005),
            content_opacity: SpringValue::with_epsilon(1.0, 0.005),
            pull_y: SpringValue::new(0.0),
            page_slide_x: SpringValue::new(0.0),
            pointer_inside: false,
            hover_intent_secs: 0.0,
            leave_grace_secs: 0.0,
            peek_active: false,
            require_leave_before_peek: false,
            pinned_expanded: false,
            user_hidden: false,
            active_page: DeckPage::Dojo,
            fullscreen_occluded: false,
            cat_x: 0.22,
            cat_facing_right: true,
            cat_roam_walking: true,
            cat_roam_timer: 3.2,
            cat_reaction: None,
            cat_reaction_secs: 0.0,
            cat_speech: None,
            poke_burst_count: 0,
            poke_window_secs: 0.0,
            pet,
            shelf: Vec::new(),
            antigravity: AntigravityStatus::default(),
            media: None,
            cached_lyrics_key: String::new(),
            cached_lyrics: Vec::new(),
            last_video_sync_age: 999.0,
            last_smtc_key: String::new(),
            last_smtc_pos: 0.0,
            telemetry: TelemetrySnapshot::default(),
            weather: None,
            video_session: None,
            video_frame_png: None,
            video_frame_rgba: None,
            video_frame_seq: 0,
            cam_on: false,
            cam_frame_rgba: None,
            video_mode: false,
            notification_history: load_notification_history(),
            win_toasts_suppressed: false,
            gamepad_connected: false,
            gamepad_name: "Flydigi Vader 5 Pro".into(),
            gamepad_battery: None,
            headset_connected: false,
            headset_name: "Tai nghe / Audio".into(),
            headset_battery: None,
            connected_devices: Vec::new(),
            server: ServerStatus::default(),
            kagedrop_addr: String::new(),
            pomodoro,
            hydration,
            active_toast: None,
            toast_remaining_secs: 0.0,
            toast_total_secs: 4.5,
            idle_secs: 0.0,
            springs_animating: false,
            second_accum: 0.0,
            glow_phase: 0.0,
            eq_phase: 0.0,
            cached_time: now.format(time_fmt).to_string(),
            cached_date: now.format("%d/%m").to_string(),
            is_late_night: now.hour() >= 23 || now.hour() < 6,
        };
        this.apply_target_layout();
        this.width.snap(this.width.target);
        this.height.snap(this.height.target);
        this.radius.snap(this.radius.target);
        this
    }

    pub fn handle(&mut self, cmd: IslandCommand) {
        match cmd {
            IslandCommand::SetHovered(h) => {
                self.pointer_inside = h;
                if h {
                    self.idle_secs = 0.0;
                    self.leave_grace_secs = 0.0;
                    if self.peek_active && !self.pinned_expanded {
                        self.pull_y.set_target(4.0);
                        self.pull_y.impulse(70.0);
                    }
                } else {
                    self.hover_intent_secs = 0.0;
                    self.require_leave_before_peek = false;
                    if !self.is_expanded() {
                        self.pull_y.set_target(0.0);
                    }
                }
            }
            IslandCommand::ToggleHide => {
                self.user_hidden = !self.user_hidden;
                if self.user_hidden {
                    self.pinned_expanded = false;
                    self.peek_active = false;
                    self.pointer_inside = false;
                    self.require_leave_before_peek = false;
                    self.active_toast = None;
                    self.toast_remaining_secs = 0.0;
                    self.hydration.alert_active = false;
                    self.pull_y.set_target(0.0);
                } else {
                    self.peek_active = true;
                    self.width.impulse(320.0);
                    self.pull_y.impulse(120.0);
                }
            }
            IslandCommand::HideToDormant => {
                self.pinned_expanded = false;
                self.peek_active = false;
                self.active_toast = None;
                self.toast_remaining_secs = 0.0;
                self.hydration.alert_active = false;
                self.hover_intent_secs = 0.0;
                self.leave_grace_secs = 0.0;
                self.require_leave_before_peek = self.pointer_inside;
                self.pull_y.set_target(0.0);
            }
            IslandCommand::ToggleExpand => {
                self.user_hidden = false;
                self.require_leave_before_peek = false;
                if self.active_toast.is_some() {
                    self.active_toast = None;
                    self.toast_remaining_secs = 0.0;
                    self.pinned_expanded = true;
                    self.peek_active = true;
                    self.pull_y.set_target(4.0);
                    self.width.impulse(240.0);
                    self.height.impulse(170.0);
                } else {
                    self.pinned_expanded = !self.pinned_expanded;
                    self.peek_active = self.pinned_expanded;
                    if self.pinned_expanded {
                        if self.media.as_ref().is_some_and(|m| m.is_playing) {
                            self.active_page = DeckPage::Media;
                        }
                        self.pull_y.set_target(4.0);
                        self.pull_y.impulse(130.0);
                        self.width.impulse(240.0);
                        self.height.impulse(170.0);
                    } else {
                        self.pull_y.set_target(0.0);
                    }
                }
            }
            IslandCommand::Collapse => {
                self.pinned_expanded = false;
                self.peek_active = false;
                self.pointer_inside = false;
                self.require_leave_before_peek = false;
                self.active_toast = None;
                self.hydration.alert_active = false;
                self.pull_y.set_target(0.0);
            }
            IslandCommand::SelectPage(p) => {
                if p != self.active_page {
                    let dir = if (p as usize) > (self.active_page as usize) {
                        48.0
                    } else {
                        -48.0
                    };
                    self.page_slide_x.snap(dir);
                    self.page_slide_x.set_target(0.0);
                    self.active_page = p;
                }
                self.pinned_expanded = true;
                self.user_hidden = false;
            }
            IslandCommand::NextPage => {
                self.active_page = self.active_page.next();
                self.page_slide_x.snap(64.0);
                self.page_slide_x.set_target(0.0);
                self.pinned_expanded = true;
                self.user_hidden = false;
            }
            IslandCommand::PrevPage => {
                self.active_page = self.active_page.prev();
                self.page_slide_x.snap(-64.0);
                self.page_slide_x.set_target(0.0);
                self.pinned_expanded = true;
                self.user_hidden = false;
            }
            IslandCommand::DropFiles(paths) => {
                for path in paths {
                    if self.shelf.iter().any(|it| it.text_content.is_none() && it.path == path) {
                        continue;
                    }
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Tệp tin".into());
                    let size_label = std::fs::metadata(&path)
                        .map(|m| {
                            if m.is_dir() {
                                "Thư mục".into()
                            } else {
                                format_file_size(m.len())
                            }
                        })
                        .unwrap_or_else(|_| "File".into());
                    let is_image = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|ext| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "png" | "jpg" | "jpeg" | "webp" | "heic" | "bmp" | "gif"
                            )
                        })
                        .unwrap_or(false);
                    self.shelf.insert(
                        0,
                        ShelfItem {
                            path,
                            name,
                            size_label,
                            text_content: None,
                            is_image,
                        },
                    );
                }
                self.shelf.truncate(12);
                self.user_hidden = false;
                self.active_page = DeckPage::Shelf;
                self.pinned_expanded = true;
                self.peek_active = true;
                self.cat_reaction = Some(CatAction::Happy);
                self.cat_reaction_secs = 2.2;
                self.cat_speech = Some("Đã giữ file trên kệ!".into());
                self.width.impulse(260.0);
                self.height.impulse(180.0);
            }
            IslandCommand::PushClipboardText(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return;
                }
                // Deduplicate: move existing identical snippet to top.
                self.shelf
                    .retain(|it| it.text_content.as_deref() != Some(trimmed));
                let single_line = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
                let chars: Vec<char> = single_line.chars().collect();
                let preview = if chars.len() > 42 {
                    let mut s: String = chars[..41].iter().collect();
                    s.push('…');
                    s
                } else {
                    single_line
                };
                let size_label = format!("{} ký tự", trimmed.chars().count());
                self.shelf.insert(
                    0,
                    ShelfItem {
                        path: PathBuf::new(),
                        name: preview,
                        size_label,
                        text_content: Some(trimmed.to_string()),
                        is_image: false,
                    },
                );
                self.shelf.truncate(12);
                // NEVER wake Dormant or auto-open on background copy!
            }
            IslandCommand::PushClipboardFiles(paths) => {
                for path in paths.into_iter().rev() {
                    self.shelf
                        .retain(|it| it.text_content.is_some() || it.path != path);
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Tệp tin".into());
                    let size_label = std::fs::metadata(&path)
                        .map(|m| {
                            if m.is_dir() {
                                "Thư mục".into()
                            } else {
                                format_file_size(m.len())
                            }
                        })
                        .unwrap_or_else(|_| "File".into());
                    let is_image = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|ext| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "png" | "jpg" | "jpeg" | "webp" | "heic" | "bmp" | "gif"
                            )
                        })
                        .unwrap_or(false);
                    self.shelf.insert(
                        0,
                        ShelfItem {
                            path,
                            name,
                            size_label,
                            text_content: None,
                            is_image,
                        },
                    );
                }
                self.shelf.truncate(12);
                // NEVER wake Dormant or auto-open on background copy!
            }
            IslandCommand::PushClipboardImage { path, dims_label } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Ảnh chụp".into());
                let size_label = std::fs::metadata(&path)
                    .map(|m| format!("{} · {}", dims_label, format_file_size(m.len())))
                    .unwrap_or(dims_label);
                self.shelf.insert(
                    0,
                    ShelfItem {
                        path,
                        name,
                        size_label,
                        text_content: None,
                        is_image: true,
                    },
                );
                self.shelf.truncate(12);
            }
            IslandCommand::UpdateDevices(devs) => {
                self.connected_devices = devs;
            }
            IslandCommand::UpdateServer(st) => {
                // Alert immediately if a previously healthy container crashes or disk > 85%!
                if st.online && self.config.modules.notifications {
                    let newly_failed = st.containers.iter().find(|c| {
                        !c.healthy
                            && self
                                .server
                                .containers
                                .iter()
                                .any(|prev| prev.name == c.name && prev.healthy)
                    });
                    if let Some(c) = newly_failed {
                        self.push_toast(
                            ToastPayload::Notification(NotificationToast {
                                app_name: "Ubuntu Server".into(),
                                title: format!("Container lỗi: {}", c.name),
                                body: c.status.clone(),
                                badge_tag: "BUG".into(),
                                url: None,
                            }),
                            5.5,
                        );
                    } else if st.disk_pct >= 85 && self.server.disk_pct < 85 {
                        self.push_toast(
                            ToastPayload::Notification(NotificationToast {
                                app_name: "Ubuntu Server".into(),
                                title: format!("Ổ đĩa đầy {}%!", st.disk_pct),
                                body: "Nên chạy docker system prune để dọn bớt.".into(),
                                badge_tag: "DISK".into(),
                                url: None,
                            }),
                            5.5,
                        );
                    }
                }
                self.server = st;
            }
            IslandCommand::SetKageDropAddr(addr) => {
                self.kagedrop_addr = addr;
            }
            IslandCommand::UpdateWeather(w) => {
                self.weather = Some(w);
            }
            IslandCommand::UpdateVideoSession(v) => {
                // Lock lyric playback position directly to Chrome's exact <video>.currentTime (sub-second!).
                if let (Some(vs), Some(m)) = (&v, &mut self.media) {
                    if m.is_playing && vs.timestamp_secs > 0.0 {
                        let exact = vs.timestamp_secs;
                        self.last_video_sync_age = 0.0;
                        if (m.position_secs - exact).abs() >= 0.15 {
                            m.position_secs = exact;
                            if m.duration_secs > 1.0 {
                                m.progress = (exact / m.duration_secs).clamp(0.0, 1.0);
                            }
                        }
                    }
                }
                self.video_session = v;
            }
            IslandCommand::UpdateVideoFrame(png_bytes) => {
                self.video_frame_png = Some(png_bytes);
                self.video_frame_rgba = None;
                self.video_frame_seq = self.video_frame_seq.wrapping_add(1);
            }
            IslandCommand::UpdateVideoFrameRaw { width, height, rgba } => {
                self.video_frame_rgba = Some((width, height, rgba));
                self.video_frame_png = None;
                self.video_frame_seq = self.video_frame_seq.wrapping_add(1);
            }
            IslandCommand::SetCamOn(on) => {
                self.cam_on = on;
                if !on {
                    self.cam_frame_rgba = None;
                }
            }
            IslandCommand::UpdateCamFrame(frame) => {
                if self.cam_on {
                    self.cam_frame_rgba = frame;
                }
            }
            IslandCommand::SetVideoMode(on) => {
                self.video_mode = on;
            }
            IslandCommand::ShelfRemove(idx) => {
                if idx < self.shelf.len() {
                    self.shelf.remove(idx);
                }
            }
            IslandCommand::ShelfClear => {
                self.shelf.clear();
            }
            IslandCommand::ClearNotificationHistory => {
                self.notification_history.clear();
                save_notification_history(&self.notification_history);
            }
            IslandCommand::SetWinToastsSuppressed(v) => {
                self.win_toasts_suppressed = v;
            }
            IslandCommand::UpdateAntigravity(status) => {
                let was_running = self.antigravity.is_running;
                let changed_msg = status.last_message != self.antigravity.last_message;
                self.antigravity = status.clone();
                if was_running && !status.is_running && changed_msg && self.config.modules.notifications {
                    self.push_toast(
                        ToastPayload::Notification(NotificationToast {
                            app_name: "Antigravity AI".into(),
                            title: status.active_task,
                            body: status.last_message,
                            badge_tag: "AI".into(),
                            url: None,
                        }),
                        5.5,
                    );
                }
            }
            IslandCommand::PokeCat => {
                self.pet.pokes_given += 1;
                if self.poke_window_secs <= 0.0 {
                    self.poke_burst_count = 1;
                } else {
                    self.poke_burst_count = self.poke_burst_count.saturating_add(1);
                }
                self.poke_window_secs = 3.0;

                if self.poke_burst_count >= 3 {
                    self.cat_reaction = Some(CatAction::Angry);
                    self.cat_reaction_secs = 2.8;
                    self.pet.mood = self.pet.mood.saturating_sub(5);
                    self.cat_facing_right = !self.cat_facing_right;
                    self.cat_x = (self.cat_x + if self.cat_facing_right { 0.16 } else { -0.16 })
                        .clamp(0.10, 0.90);
                    let lines = [
                        "Này! Đừng chọc mướp nữa!",
                        "Xù lông cào bây giờ đó!",
                        "Grừ~ để mướp đi dạo nào!",
                    ];
                    self.cat_speech =
                        Some(lines[(self.pet.pokes_given as usize) % lines.len()].into());
                    self.width.impulse(240.0);
                    self.pull_y.impulse(90.0);
                } else {
                    self.trigger_happy_cat();
                }
            }
            IslandCommand::PetCat => {
                self.poke_burst_count = 0;
                self.trigger_happy_cat();
            }
            IslandCommand::CycleDojoScene => {
                self.pet.scene = self.pet.scene.next();
                self.config.dojo_scene = self.pet.scene;
                let _ = self.config.save();
                self.width.impulse(90.0);
            }
            IslandCommand::SetFullscreenOccluded(occluded) => {
                self.fullscreen_occluded = occluded;
            }
            IslandCommand::UpdateMedia(mut media) => {
                if let Some(m) = &mut media {
                    let key = format!("{}|{}", m.title, m.artist);
                    let raw_smtc_pos = m.position_secs;
                    if key == self.cached_lyrics_key && !self.cached_lyrics.is_empty() {
                        m.lyrics = self.cached_lyrics.clone();
                    }
                    if let Some(prev) = &self.media {
                        m.eq_bars = prev.eq_bars;
                        if key == self.last_smtc_key {
                            // Never let Chrome's stale SMTC Position() drag lyrics backwards!
                            // 1) If Chrome extension /video is syncing <video>.currentTime, keep it.
                            // 2) Otherwise only adopt SMTC position when SMTC itself actually moved >1.5s.
                            let smtc_moved = (raw_smtc_pos - self.last_smtc_pos).abs() > 1.5;
                            if self.last_video_sync_age < 2.0 || !smtc_moved {
                                m.position_secs = prev.position_secs;
                                if m.duration_secs > 1.0 {
                                    m.progress = (m.position_secs / m.duration_secs).clamp(0.0, 1.0);
                                }
                            }
                        } else {
                            self.last_video_sync_age = 999.0;
                        }
                    }
                    self.last_smtc_key = key;
                    self.last_smtc_pos = raw_smtc_pos;
                } else {
                    self.last_smtc_key.clear();
                    self.last_smtc_pos = 0.0;
                    self.last_video_sync_age = 999.0;
                }
                self.media = media;
            }
            IslandCommand::UpdateLyrics { title_key, lines } => {
                self.cached_lyrics_key = title_key.clone();
                self.cached_lyrics = lines.clone();
                if let Some(m) = &mut self.media {
                    if format!("{}|{}", m.title, m.artist) == title_key {
                        m.lyrics = lines;
                    }
                }
            }
            IslandCommand::UpdateTelemetry(t) => {
                let was_charging = self.telemetry.is_charging;
                self.telemetry = t;
                if !was_charging && t.is_charging && self.config.modules.volume_battery_hud {
                    self.push_toast(
                        ToastPayload::Peripheral(PeripheralEvent {
                            kind: PeripheralKind::BatteryCharging,
                            device_name: "Đang cắm sạc".into(),
                            connected: true,
                            battery_percent: t.battery_percent,
                        }),
                        3.5,
                    );
                }
            }
            IslandCommand::PushNotification(toast) => {
                let entry = NotificationHistoryEntry {
                    app_name: toast.app_name.clone(),
                    title: mask_otp(&toast.title),
                    body: mask_otp(&toast.body),
                    url: toast.url.clone(),
                    timestamp_unix: unix_now(),
                };
                self.notification_history.insert(0, entry);
                self.notification_history.truncate(50);
                save_notification_history(&self.notification_history);

                if self.config.modules.notifications {
                    let dur = self.config.toast_duration_secs;
                    self.push_toast(ToastPayload::Notification(toast), dur);
                }
            }
            IslandCommand::PushPeripheral(ev) => {
                match ev.kind {
                    PeripheralKind::Gamepad => {
                        self.gamepad_connected = ev.connected;
                        self.gamepad_name = ev.device_name.clone();
                        self.gamepad_battery = ev.battery_percent;
                    }
                    PeripheralKind::Headphones => {
                        self.headset_connected = ev.connected;
                        self.headset_name = ev.device_name.clone();
                        self.headset_battery = ev.battery_percent;
                    }
                    PeripheralKind::BatteryCharging => {}
                }
                if self.config.modules.peripheral_hud {
                    let dur = self.config.toast_duration_secs.max(3.5);
                    self.push_toast(ToastPayload::Peripheral(ev), dur);
                }
            }
            IslandCommand::PushVolume(vol) => {
                if self.config.modules.volume_battery_hud {
                    self.push_toast(ToastPayload::Volume(vol), 2.0);
                }
            }
            IslandCommand::TriggerHydrationAlert => {
                if self.config.modules.hydration_reminder && !self.user_hidden {
                    self.hydration.alert_active = true;
                    self.cat_reaction = Some(CatAction::Drink);
                    self.cat_reaction_secs = 4.0;
                    self.width.impulse(280.0);
                    self.height.impulse(180.0);
                }
            }
            IslandCommand::DrinkWaterDone => {
                self.hydration.cups_today += 1;
                self.hydration.alert_active = false;
                self.hydration.secs_until_next = self.config.hydration_interval_mins * 60;
                self.pet.hydration = (self.pet.hydration.saturating_add(20)).min(100);
                self.pet.mood = (self.pet.mood.saturating_add(8)).min(100);
                self.pet.add_xp(20);
                self.cat_reaction = Some(CatAction::Drink);
                self.cat_reaction_secs = 2.6;
                self.cat_speech = Some("Mát quá~ +20 XP!".into());
                self.width.impulse(140.0);
            }
            IslandCommand::SnoozeHydration(mins) => {
                self.hydration.alert_active = false;
                self.hydration.secs_until_next = mins.max(1) * 60;
            }
            IslandCommand::PomodoroStartOrToggle => {
                if !self.config.modules.pomodoro_timer {
                    return;
                }
                if self.pomodoro.phase == PomodoroPhase::Idle {
                    self.pomodoro.phase = PomodoroPhase::Focus;
                    self.pomodoro.total_secs = self.config.pomodoro_focus_mins * 60;
                    self.pomodoro.remaining_secs = self.pomodoro.total_secs;
                    self.pomodoro.running = true;
                    self.cat_speech = Some("Tập trung code thôi!".into());
                    self.cat_reaction = Some(CatAction::Sit);
                    self.cat_reaction_secs = 2.2;
                    self.width.impulse(200.0);
                } else {
                    self.pomodoro.running = !self.pomodoro.running;
                    self.width.impulse(100.0);
                }
            }
            IslandCommand::PomodoroReset => {
                self.pomodoro.phase = PomodoroPhase::Idle;
                self.pomodoro.running = false;
                self.pomodoro.total_secs = self.config.pomodoro_focus_mins * 60;
                self.pomodoro.remaining_secs = self.pomodoro.total_secs;
            }
            IslandCommand::PreviewBounce => {
                self.user_hidden = false;
                self.width.impulse(480.0);
                self.height.impulse(220.0);
                self.pull_y.impulse(140.0);
            }
            IslandCommand::UpdateConfig(cfg) => {
                let interval_changed =
                    cfg.hydration_interval_mins != self.config.hydration_interval_mins;
                self.hydration.daily_goal = cfg.hydration_daily_goal;
                self.pet.scene = cfg.dojo_scene;
                if interval_changed {
                    self.hydration.secs_until_next = cfg.hydration_interval_mins * 60;
                }
                if self.pomodoro.phase == PomodoroPhase::Idle {
                    self.pomodoro.total_secs = cfg.pomodoro_focus_mins * 60;
                    self.pomodoro.remaining_secs = self.pomodoro.total_secs;
                }
                self.config = cfg;
                self.refresh_clock();
            }
        }
        self.apply_target_layout();
    }

    pub fn is_springing(&self) -> bool {
        self.springs_animating || self.pointer_inside
    }

    fn trigger_happy_cat(&mut self) {
        self.pet.pets_given += 1;
        self.pet.mood = (self.pet.mood.saturating_add(12)).min(100);
        self.pet.add_xp(15);
        self.cat_reaction = Some(CatAction::Happy);
        self.cat_reaction_secs = 2.4;
        let lines = [
            "Meo~ thích quá đi!",
            "Rừ rừ~ +15 XP!",
            "Mướp thương bạn nhất!",
        ];
        self.cat_speech = Some(lines[(self.pet.pets_given as usize) % lines.len()].into());
        self.width.impulse(160.0);
        self.height.impulse(90.0);
    }

    fn is_expanded(&self) -> bool {
        self.pinned_expanded
    }

    fn push_toast(&mut self, payload: ToastPayload, duration_secs: f32) {
        // Respect user's explicit Hide state! Never pop back up uninvited when hidden.
        if self.user_hidden {
            return;
        }
        self.active_toast = Some(payload);
        self.toast_total_secs = duration_secs.max(1.5);
        self.toast_remaining_secs = self.toast_total_secs;
        self.width.impulse(300.0);
        self.height.impulse(160.0);
        self.pull_y.impulse(110.0);
    }

    fn refresh_clock(&mut self) {
        let now = Local::now();
        let time_fmt = if self.config.show_24h_clock {
            "%H:%M"
        } else {
            "%I:%M %p"
        };
        self.cached_time = now.format(time_fmt).to_string();
        self.cached_date = now.format("%d/%m").to_string();
        self.is_late_night = now.hour() >= 23 || now.hour() < 6;
    }

    pub fn current_mode(&self) -> IslandMode {
        if self.user_hidden || (self.config.hide_in_fullscreen && self.fullscreen_occluded) {
            return IslandMode::Hidden;
        }

        if let Some(toast) = &self.active_toast {
            return match toast {
                ToastPayload::Notification(_) => IslandMode::ToastNotification,
                ToastPayload::Peripheral(_) => IslandMode::ToastPeripheral,
                ToastPayload::Volume(_) => IslandMode::ToastVolume,
                ToastPayload::HydrationAlert { .. } => IslandMode::HydrationPrompt,
            };
        }

        if self.hydration.alert_active && self.config.modules.hydration_reminder {
            return IslandMode::HydrationPrompt;
        }

        if self.pinned_expanded {
            return IslandMode::ExpandedDeck;
        }

        // Strict Núp / Ló rule: stay in Dormant hairline unless user hovers 250ms to Peek!
        // Media/Pomodoro updates NEVER force-open or wake from Dormant.
        if !self.peek_active {
            return IslandMode::Dormant;
        }

        if self.config.modules.pomodoro_timer && self.pomodoro.running {
            return IslandMode::CompactPomodoro;
        }

        let playing_media = self.config.modules.media_player
            && self
                .media
                .as_ref()
                .is_some_and(|m| !m.title.is_empty() && m.is_playing);
        if playing_media {
            return IslandMode::CompactMedia;
        }

        IslandMode::CompactIdle
    }

    pub fn current_mood(&self) -> ChibiMood {
        match self.current_mode() {
            IslandMode::ToastNotification => ChibiMood::NotifyPing,
            IslandMode::ToastPeripheral => match &self.active_toast {
                Some(ToastPayload::Peripheral(ev)) => match ev.kind {
                    PeripheralKind::Gamepad => ChibiMood::GamepadOn,
                    PeripheralKind::Headphones => ChibiMood::HeadsetOn,
                    PeripheralKind::BatteryCharging => ChibiMood::ChargingZap,
                },
                _ => ChibiMood::NotifyPing,
            },
            IslandMode::HydrationPrompt => ChibiMood::DrinkWater,
            IslandMode::CompactPomodoro => ChibiMood::FocusTimer,
            IslandMode::CompactMedia => ChibiMood::MusicVibe,
            _ => ChibiMood::IdleDev,
        }
    }

    fn resolve_cat_action(&self) -> (CatAction, bool) {
        if let Some(react) = self.cat_reaction {
            return (react, false);
        }
        if self.pointer_inside && !self.is_expanded() {
            return (CatAction::PeekPull, true);
        }
        match self.current_mode() {
            IslandMode::HydrationPrompt => (CatAction::Drink, false),
            IslandMode::CompactMedia => (CatAction::Music, false),
            IslandMode::ExpandedDeck if self.active_page == DeckPage::Media => {
                if self.media.as_ref().is_some_and(|m| m.is_playing) {
                    (CatAction::Music, false)
                } else {
                    (CatAction::Sit, false)
                }
            }
            _ => {
                if self.is_late_night && !self.is_expanded() && !self.cat_roam_walking {
                    (CatAction::Sleep, false)
                } else if self.cat_roam_walking {
                    (CatAction::Walk, false)
                } else {
                    (CatAction::Sit, false)
                }
            }
        }
    }

    fn apply_target_layout(&mut self) {
        let s = self.config.ui_scale.clamp(0.85, 1.35);
        let round = self.config.corner_roundness.clamp(0.6, 1.2);

        let has_live_lyric = self
            .media
            .as_ref()
            .and_then(|m| m.active_lyrics().0)
            .is_some();

        // Generous, effortlessly readable logical dimensions (further scaled by monitor DPI!)
        let (w, h, r, op) = match self.current_mode() {
            IslandMode::Hidden => (96.0, 3.0, 1.5, 0.0),
            IslandMode::Dormant => (160.0, 3.0, 1.5, 0.85),
            IslandMode::CompactIdle => (276.0, 46.0, 23.0, 1.0),
            IslandMode::CompactMedia => {
                if has_live_lyric {
                    (428.0, 50.0, 25.0, 1.0)
                } else {
                    (336.0, 48.0, 24.0, 1.0)
                }
            }
            IslandMode::CompactPomodoro => (272.0, 46.0, 23.0, 1.0),
            IslandMode::ToastVolume => (316.0, 54.0, 27.0, 1.0),
            IslandMode::ToastPeripheral => (444.0, 100.0, 28.0, 1.0),
            IslandMode::ToastNotification => (476.0, 110.0, 30.0, 1.0),
            IslandMode::HydrationPrompt => (472.0, 122.0, 30.0, 1.0),
            IslandMode::ExpandedDeck => (544.0, 206.0, 32.0, 1.0),
        };

        self.width.set_target(w * s);
        self.height.set_target(h * s);
        self.radius.set_target((r * s * round).min(h * s * 0.5));
        self.opacity.set_target(op);
        self.content_opacity.set_target(if op > 0.1 { 1.0 } else { 0.0 });
    }

    pub fn tick(&mut self, dt_secs: f32) -> bool {
        let dt = dt_secs.clamp(0.0, 0.1);
        let mut layout_changed = false;

        // 1. Núp -> Ló after 250ms hover (only if mouse left after [Ẩn], never while hidden/fullscreen)
        if self.pointer_inside
            && !self.peek_active
            && !self.pinned_expanded
            && !self.user_hidden
            && !self.require_leave_before_peek
            && !(self.config.hide_in_fullscreen && self.fullscreen_occluded)
        {
            self.hover_intent_secs += dt;
            if self.hover_intent_secs >= PEEK_HOVER_DELAY_SECS {
                self.peek_active = true;
                self.pull_y.set_target(4.0);
                self.pull_y.impulse(90.0);
                layout_changed = true;
            }
        } else if !self.pointer_inside && (self.peek_active || self.pinned_expanded) {
            // Keep ExpandedDeck open while watching Video mode or reading live playing lyrics on Nhạc tab!
            let hold_for_video_or_lyrics = self.pinned_expanded
                && self.active_page == DeckPage::Media
                && (self.video_mode
                    || self
                        .media
                        .as_ref()
                        .is_some_and(|m| m.is_playing && !m.lyrics.is_empty()));
            if hold_for_video_or_lyrics {
                self.leave_grace_secs = 0.0;
            } else {
                // 2. Auto-collapse: 400ms from Ló (Peek), 600ms from Mở (ExpandedDeck) -> back to Núp!
                self.leave_grace_secs += dt;
                let grace = if self.pinned_expanded {
                    EXPANDED_LEAVE_GRACE_SECS
                } else {
                    PEEK_LEAVE_GRACE_SECS
                };
                if self.leave_grace_secs >= grace {
                    self.peek_active = false;
                    self.pinned_expanded = false;
                    self.leave_grace_secs = 0.0;
                    self.pull_y.set_target(0.0);
                    layout_changed = true;
                }
            }
        }

        if self.poke_window_secs > 0.0 {
            self.poke_window_secs = (self.poke_window_secs - dt).max(0.0);
            if self.poke_window_secs == 0.0 {
                self.poke_burst_count = 0;
            }
        }
        if self.cat_reaction_secs > 0.0 {
            self.cat_reaction_secs -= dt;
            if self.cat_reaction_secs <= 0.0 {
                self.cat_reaction = None;
                self.cat_speech = None;
            }
        }

        let (action_now, _) = self.resolve_cat_action();
        if action_now == CatAction::Walk || action_now == CatAction::Sit || action_now == CatAction::Sleep {
            self.cat_roam_timer -= dt;
            if self.cat_roam_walking {
                let speed = 0.14;
                let dir = if self.cat_facing_right { 1.0 } else { -1.0 };
                self.cat_x += dir * speed * dt;
                if self.cat_x >= 0.88 {
                    self.cat_x = 0.88;
                    self.cat_facing_right = false;
                    self.cat_roam_walking = false;
                    self.cat_roam_timer = 2.4;
                } else if self.cat_x <= 0.12 {
                    self.cat_x = 0.12;
                    self.cat_facing_right = true;
                    self.cat_roam_walking = false;
                    self.cat_roam_timer = 2.4;
                } else if self.cat_roam_timer <= 0.0 {
                    self.cat_roam_walking = false;
                    self.cat_roam_timer = 2.6;
                }
            } else if self.cat_roam_timer <= 0.0 {
                self.cat_roam_walking = true;
                self.cat_roam_timer = 4.4;
            }
        }

        self.last_video_sync_age = (self.last_video_sync_age + dt).min(999.0);
        if let Some(m) = &mut self.media {
            if m.is_playing {
                m.position_secs += dt;
                if m.duration_secs > 1.0 {
                    m.position_secs = m.position_secs.min(m.duration_secs);
                    m.progress = (m.position_secs / m.duration_secs).clamp(0.0, 1.0);
                }
            }
        }

        if self.active_toast.is_some() && !self.pointer_inside {
            self.toast_remaining_secs -= dt;
            if self.toast_remaining_secs <= 0.0 {
                self.active_toast = None;
                self.toast_remaining_secs = 0.0;
                layout_changed = true;
            }
        }

        self.second_accum += dt;
        while self.second_accum >= 1.0 {
            self.second_accum -= 1.0;
            self.refresh_clock();

            if self.config.modules.pomodoro_timer && self.pomodoro.running {
                if self.pomodoro.remaining_secs > 0 {
                    self.pomodoro.remaining_secs -= 1;
                } else {
                    match self.pomodoro.phase {
                        PomodoroPhase::Focus => {
                            self.pomodoro.completed_sessions += 1;
                            self.pet.add_xp(50);
                            self.pet.mood = (self.pet.mood.saturating_add(10)).min(100);
                            self.pomodoro.phase = PomodoroPhase::Break;
                            self.pomodoro.total_secs = self.config.pomodoro_break_mins * 60;
                            self.pomodoro.remaining_secs = self.pomodoro.total_secs;
                            self.push_toast(
                                ToastPayload::Notification(NotificationToast {
                                    app_name: "Pomodoro".into(),
                                    title: "Xong phiên tập trung!".into(),
                                    body: format!(
                                        "+50 XP Mèo Mướp · Nghỉ {} phút nhé.",
                                        self.config.pomodoro_break_mins
                                    ),
                                    badge_tag: "FOCUS".into(),
                                    url: None,
                                }),
                                5.0,
                            );
                        }
                        PomodoroPhase::Break => {
                            self.pomodoro.phase = PomodoroPhase::Focus;
                            self.pomodoro.total_secs = self.config.pomodoro_focus_mins * 60;
                            self.pomodoro.remaining_secs = self.pomodoro.total_secs;
                            self.push_toast(
                                ToastPayload::Notification(NotificationToast {
                                    app_name: "Pomodoro".into(),
                                    title: "Hết giờ nghỉ — Code tiếp thôi!".into(),
                                    body: format!(
                                        "Phiên #{} bắt đầu.",
                                        self.pomodoro.completed_sessions + 1
                                    ),
                                    badge_tag: "CODE".into(),
                                    url: None,
                                }),
                                4.0,
                            );
                        }
                        PomodoroPhase::Idle => {}
                    }
                    layout_changed = true;
                }
            }

            if self.config.modules.hydration_reminder && !self.hydration.alert_active {
                if self.hydration.secs_until_next > 0 {
                    self.hydration.secs_until_next -= 1;
                } else {
                    self.hydration.alert_active = true;
                    self.pet.hydration = self.pet.hydration.saturating_sub(15);
                    self.width.impulse(280.0);
                    self.height.impulse(180.0);
                    layout_changed = true;
                }
            }
        }

        if layout_changed {
            self.apply_target_layout();
        }

        self.glow_phase = (self.glow_phase + dt * 0.45) % 1.0;
        if let Some(m) = &mut self.media {
            if m.is_playing {
                self.eq_phase += dt * 7.2;
                for (i, bar) in m.eq_bars.iter_mut().enumerate() {
                    let f = i as f32 * 0.85;
                    let target = 0.25
                        + 0.42 * (self.eq_phase + f).sin().abs()
                        + 0.28 * (self.eq_phase * 1.7 - f * 1.3).cos().abs();
                    *bar = (*bar * 0.65 + target * 0.35).clamp(0.12, 1.0);
                }
            } else {
                for bar in &mut m.eq_bars {
                    *bar *= 0.85;
                }
            }
        }

        let params = self.config.spring_preset.params();
        let mut animating = false;
        animating |= self.width.step(dt, params);
        animating |= self.height.step(dt, params);
        animating |= self.radius.step(dt, params);
        animating |= self.opacity.step(dt, params);
        animating |= self.content_opacity.step(dt, params);
        animating |= self.pull_y.step(dt, params);
        animating |= self.page_slide_x.step(dt, params);
        self.springs_animating = animating;

        let mode_now = self.current_mode();
        if mode_now == IslandMode::Dormant || mode_now == IslandMode::Hidden {
            return animating;
        }

        animating
            || self.pointer_inside
            || self.cat_roam_walking
            || self.cat_reaction.is_some()
            || self.active_toast.is_some()
            || self.hydration.alert_active
            || self.media.as_ref().is_some_and(|m| m.is_playing)
    }

    pub fn snapshot(&self) -> IslandSnapshot {
        let toast_progress = if self.toast_total_secs > 0.0 && self.active_toast.is_some() {
            (self.toast_remaining_secs / self.toast_total_secs).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (cat_action, peeking_pull) = self.resolve_cat_action();

        IslandSnapshot {
            mode: self.current_mode(),
            page: self.active_page,
            layout: IslandLayout {
                width: self.width.value.max(80.0),
                height: self.height.value.max(4.0),
                corner_radius: self.radius.value.max(2.0),
                opacity: self.opacity.value.clamp(0.0, 1.0),
                content_opacity: self.content_opacity.value.clamp(0.0, 1.0),
                pull_offset_y: self.pull_y.value.clamp(-2.0, 16.0),
                page_slide_x: self.page_slide_x.value.clamp(-120.0, 120.0),
            },
            mood: self.current_mood(),
            cat: CatActorSnapshot {
                action: cat_action,
                x_norm: self.cat_x,
                facing_right: self.cat_facing_right,
                speech: self.cat_speech.clone(),
                peeking_pull,
            },
            pet: self.pet,
            shelf: self.shelf.clone(),
            antigravity: self.antigravity.clone(),
            user_hidden: self.user_hidden,
            time_text: self.cached_time.clone(),
            date_text: self.cached_date.clone(),
            pc_name: self.config.pc_name.clone(),
            media: self.media.clone(),
            toast: self.active_toast.clone(),
            toast_progress,
            pomodoro: self.pomodoro,
            hydration: self.hydration,
            telemetry: self.telemetry,
            weather: self.weather.clone(),
            video_session: self.video_session.clone(),
            video_frame_png: self.video_frame_png.clone(),
            video_frame_rgba: self.video_frame_rgba.clone(),
            video_frame_seq: self.video_frame_seq,
            cam_on: self.cam_on,
            cam_frame_rgba: self.cam_frame_rgba.clone(),
            video_mode: self.video_mode,
            notification_history: self.notification_history.clone(),
            win_toasts_suppressed: self.win_toasts_suppressed,
            gamepad_connected: self.gamepad_connected,
            gamepad_name: self.gamepad_name.clone(),
            gamepad_battery: self.gamepad_battery,
            headset_connected: self.headset_connected,
            headset_name: self.headset_name.clone(),
            headset_battery: self.headset_battery,
            connected_devices: self.connected_devices.clone(),
            server: self.server.clone(),
            kagedrop_addr: self.kagedrop_addr.clone(),
            hovered: self.pointer_inside,
            glow_phase: self.glow_phase,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_triggers_peek_only_never_auto_expands() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        assert_eq!(coord.current_mode(), IslandMode::Dormant);

        coord.handle(IslandCommand::SetHovered(true));
        coord.tick(0.10);
        assert_eq!(coord.current_mode(), IslandMode::Dormant);

        coord.tick(0.10);
        coord.tick(0.10);
        assert_eq!(coord.current_mode(), IslandMode::CompactIdle);

        // Even hovering for 5 seconds must NOT auto-expand to ExpandedDeck!
        for _ in 0..50 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::CompactIdle);

        // Only explicit click opens ExpandedDeck.
        coord.handle(IslandCommand::ToggleExpand);
        assert_eq!(coord.current_mode(), IslandMode::ExpandedDeck);
    }

    #[test]
    fn hide_button_requires_mouse_leave_before_peek() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::SetHovered(true));
        coord.handle(IslandCommand::ToggleExpand);
        assert_eq!(coord.current_mode(), IslandMode::ExpandedDeck);

        coord.handle(IslandCommand::HideToDormant);
        assert_eq!(coord.current_mode(), IslandMode::Dormant);

        // Still hovering -> MUST stay Dormant!
        for _ in 0..10 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::Dormant);

        // Leave, then re-enter and hold 250ms -> peeks again.
        coord.handle(IslandCommand::SetHovered(false));
        coord.handle(IslandCommand::SetHovered(true));
        for _ in 0..3 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::CompactIdle);
    }

    #[test]
    fn media_updates_never_wake_dormant() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        assert_eq!(coord.current_mode(), IslandMode::Dormant);
        coord.handle(IslandCommand::UpdateMedia(Some(MediaInfo {
            title: "giá như".into(),
            artist: "SOOBIN".into(),
            source_app: "Chrome".into(),
            is_playing: true,
            ..Default::default()
        })));
        assert_eq!(coord.current_mode(), IslandMode::Dormant);
    }

    #[test]
    fn poking_cat_rapidly_triggers_happy_then_angry() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::PokeCat);
        assert_eq!(coord.snapshot().cat.action, CatAction::Happy);
        coord.handle(IslandCommand::PokeCat);
        coord.handle(IslandCommand::PokeCat);
        assert_eq!(coord.snapshot().cat.action, CatAction::Angry);
    }

    #[test]
    fn drop_files_opens_shelf_and_toggle_hide_hides_island() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::DropFiles(vec![PathBuf::from("demo.txt")]));
        assert_eq!(coord.snapshot().page, DeckPage::Shelf);
        assert_eq!(coord.snapshot().shelf.len(), 1);

        coord.handle(IslandCommand::ToggleHide);
        assert_eq!(coord.current_mode(), IslandMode::Hidden);
        coord.handle(IslandCommand::ToggleHide);
        assert_ne!(coord.current_mode(), IslandMode::Hidden);
    }

    #[test]
    fn springs_come_to_rest_when_idle() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        for _ in 0..600 {
            coord.tick(1.0 / 60.0);
        }
        assert!(!coord.is_springing(), "springs never settle -> 60fps forever");
    }

    #[test]
    fn leave_grace_collapses_peek_and_expanded() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::SetHovered(true));
        for _ in 0..3 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::CompactIdle);

        coord.handle(IslandCommand::SetHovered(false));
        for _ in 0..2 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::CompactIdle);
        // Re-entering before 400ms cancels collapse!
        coord.handle(IslandCommand::SetHovered(true));
        for _ in 0..3 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::CompactIdle);

        coord.handle(IslandCommand::SetHovered(false));
        for _ in 0..5 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::Dormant);
    }

    #[test]
    fn video_mode_stays_open_when_mouse_leaves() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::SetHovered(true));
        coord.handle(IslandCommand::ToggleExpand);
        coord.handle(IslandCommand::SelectPage(DeckPage::Media));
        coord.handle(IslandCommand::SetVideoMode(true));
        coord.handle(IslandCommand::SetHovered(false));
        for _ in 0..15 {
            coord.tick(0.10);
        }
        assert_eq!(coord.current_mode(), IslandMode::ExpandedDeck);

        // Explicit [Ẩn] still closes cleanly!
        coord.handle(IslandCommand::HideToDormant);
        assert_eq!(coord.current_mode(), IslandMode::Dormant);
    }

    #[test]
    fn hidden_island_ignores_toasts() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::ToggleHide);
        coord.handle(IslandCommand::PushNotification(NotificationToast {
            app_name: "Zalo".into(),
            title: "A".into(),
            body: "B".into(),
            badge_tag: "Zalo".into(),
            url: None,
        }));
        assert_eq!(coord.current_mode(), IslandMode::Hidden);
    }

    #[test]
    fn page_switching_cycles_all_five_pages() {
        let mut coord = IslandCoordinator::new(AppConfig::default());
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Media);
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Shelf);
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Ai);
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Notifications);
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Devices);
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Server);
        coord.handle(IslandCommand::NextPage);
        assert_eq!(coord.snapshot().page, DeckPage::Tasks);
    }
}
