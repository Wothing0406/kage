use crate::config::DojoScene;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatAction {
    Walk,
    Sit,
    PeekPull,
    Happy,
    Angry,
    Music,
    Sleep,
    Drink,
}

impl CatAction {
    pub fn filename(self) -> &'static str {
        match self {
            Self::Walk => "cat_walk.gif",
            Self::Sit => "cat_sit.gif",
            Self::PeekPull => "cat_peek.gif",
            Self::Happy => "cat_happy.gif",
            Self::Angry => "cat_angry.gif",
            Self::Music => "cat_music.gif",
            Self::Sleep => "cat_sleep.gif",
            Self::Drink => "cat_drink.gif",
        }
    }

    pub fn all() -> [Self; 8] {
        [
            Self::Walk,
            Self::Sit,
            Self::PeekPull,
            Self::Happy,
            Self::Angry,
            Self::Music,
            Self::Sleep,
            Self::Drink,
        ]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatActorSnapshot {
    pub action: CatAction,
    pub x_norm: f32,
    pub facing_right: bool,
    pub speech: Option<String>,
    pub peeking_pull: bool,
}

impl Default for CatActorSnapshot {
    fn default() -> Self {
        Self {
            action: CatAction::Walk,
            x_norm: 0.25,
            facing_right: true,
            speech: None,
            peeking_pull: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChibiMood {
    IdleDev,
    MusicVibe,
    MovieChill,
    DrinkWater,
    GamepadOn,
    HeadsetOn,
    NotifyPing,
    FocusTimer,
    ChargingZap,
    SleepyNight,
}

impl ChibiMood {
    pub fn filename(self) -> &'static str {
        match self {
            Self::IdleDev => "idle_dev.gif",
            Self::MusicVibe => "music_vibe.gif",
            Self::MovieChill => "movie_chill.gif",
            Self::DrinkWater => "drink_water.gif",
            Self::GamepadOn => "gamepad_on.gif",
            Self::HeadsetOn => "headset_on.gif",
            Self::NotifyPing => "notify_ping.gif",
            Self::FocusTimer => "focus_timer.gif",
            Self::ChargingZap => "charging_zap.gif",
            Self::SleepyNight => "sleepy_night.gif",
        }
    }

    pub fn all() -> [Self; 10] {
        [
            Self::IdleDev,
            Self::MusicVibe,
            Self::MovieChill,
            Self::DrinkWater,
            Self::GamepadOn,
            Self::HeadsetOn,
            Self::NotifyPing,
            Self::FocusTimer,
            Self::ChargingZap,
            Self::SleepyNight,
        ]
    }
}

/// 8 smooth horizontal touchpad-swipeable pages in Kage Island.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckPage {
    Dojo,
    Media,
    Shelf,
    Ai,
    Notifications,
    Devices,
    Server,
    Tasks,
}

impl DeckPage {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Dojo => "Mèo",
            Self::Media => "Nhạc",
            Self::Shelf => "Kệ File",
            Self::Ai => "AI",
            Self::Notifications => "Thông báo",
            Self::Devices => "Thiết bị",
            Self::Server => "Server",
            Self::Tasks => "Giờ & TT",
        }
    }

    pub fn all() -> [Self; 8] {
        [
            Self::Dojo,
            Self::Media,
            Self::Shelf,
            Self::Ai,
            Self::Notifications,
            Self::Devices,
            Self::Server,
            Self::Tasks,
        ]
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dojo => Self::Media,
            Self::Media => Self::Shelf,
            Self::Shelf => Self::Ai,
            Self::Ai => Self::Notifications,
            Self::Notifications => Self::Devices,
            Self::Devices => Self::Server,
            Self::Server => Self::Tasks,
            Self::Tasks => Self::Dojo,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Dojo => Self::Tasks,
            Self::Media => Self::Dojo,
            Self::Shelf => Self::Media,
            Self::Ai => Self::Shelf,
            Self::Notifications => Self::Ai,
            Self::Devices => Self::Notifications,
            Self::Server => Self::Devices,
            Self::Tasks => Self::Server,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfItem {
    pub path: PathBuf,
    pub name: String,
    pub size_label: String,
    /// If `Some`, this is a captured clipboard text snippet rather than a file path.
    pub text_content: Option<String>,
    /// True if saved from clipboard bitmap (`CF_DIB`) to `path`.
    pub is_image: bool,
}

impl ShelfItem {
    pub fn is_text(&self) -> bool {
        self.text_content.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceCategory {
    Gamepad,
    Headset,
    Bluetooth,
    Wireless24,
    Battery,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectedDevice {
    pub name: String,
    pub category: DeviceCategory,
    pub link_label: String,
    pub connected: bool,
    pub battery_percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerContainerInfo {
    pub name: String,
    pub state: String,
    pub status: String,
    pub healthy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerStatus {
    pub target: String,
    pub online: bool,
    pub load_1m: String,
    pub ram_pct: u8,
    pub disk_pct: u8,
    pub uptime: String,
    pub containers: Vec<DockerContainerInfo>,
    pub last_error: Option<String>,
}

impl Default for ServerStatus {
    fn default() -> Self {
        Self {
            target: String::new(),
            online: false,
            load_1m: String::new(),
            ram_pct: 0,
            disk_pct: 0,
            uptime: String::new(),
            containers: Vec::new(),
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherInfo {
    pub temp_c: f32,
    pub condition_vi: String,
    pub location_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoSession {
    pub url: String,
    pub title: String,
    pub timestamp_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationHistoryEntry {
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub url: Option<String>,
    pub timestamp_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaBucket {
    pub id: String,
    pub window: String,
    pub remaining_pct: u8,
    pub disabled: bool,
    pub reset_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelQuotaGroup {
    pub name: String,
    pub weekly_pct: u8,
    pub weekly_reset: String,
    pub five_hour_pct: Option<u8>,
    pub five_hour_reset: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntigravityStatus {
    pub is_running: bool,
    pub active_task: String,
    pub last_message: String,
    pub active_sessions_today: u32,
    pub session_elapsed_mins: u32,
    pub quotas: Vec<ModelQuotaGroup>,
    pub quota_note: String,
}

impl Default for AntigravityStatus {
    fn default() -> Self {
        Self {
            is_running: false,
            active_task: "Antigravity sẵn sàng".into(),
            last_message: "Chưa có tác vụ AI nào đang chạy".into(),
            active_sessions_today: 0,
            session_elapsed_mins: 0,
            quotas: Vec::new(),
            quota_note: "Đang tải quota từ agy...".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetState {
    pub xp: u32,
    pub level: u32,
    pub hydration: u8,
    pub mood: u8,
    pub energy: u8,
    pub pets_given: u32,
    pub pokes_given: u32,
    pub scene: DojoScene,
}

impl Default for PetState {
    fn default() -> Self {
        Self {
            xp: 40,
            level: 1,
            hydration: 82,
            mood: 90,
            energy: 88,
            pets_given: 0,
            pokes_given: 0,
            scene: DojoScene::TokyoNight,
        }
    }
}

impl PetState {
    pub fn rank_vi(&self) -> &'static str {
        match self.level {
            1..=2 => "Genin",
            3..=5 => "Chunin",
            6..=9 => "Jonin",
            10..=14 => "Anbu",
            _ => "Kage",
        }
    }

    pub fn add_xp(&mut self, delta: u32) {
        self.xp += delta;
        let needed = self.level * 100;
        if self.xp >= needed {
            self.xp -= needed;
            self.level += 1;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LyricLine {
    pub time_secs: f32,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Music,
    Movie,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub is_playing: bool,
    pub kind: MediaKind,
    pub position_secs: f32,
    pub duration_secs: f32,
    pub progress: f32,
    pub thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    pub eq_bars: [f32; 8],
    pub lyrics: Vec<LyricLine>,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            source_app: String::new(),
            is_playing: false,
            kind: MediaKind::Music,
            position_secs: 0.0,
            duration_secs: 0.0,
            progress: 0.0,
            thumbnail_rgba: None,
            eq_bars: [0.2; 8],
            lyrics: Vec::new(),
        }
    }
}

impl MediaInfo {
    pub fn active_lyrics(&self) -> (Option<&str>, Option<&str>) {
        if self.lyrics.is_empty() {
            return (None, None);
        }
        let pos = self.position_secs + 0.25;
        let mut active_idx: Option<usize> = None;
        for (i, line) in self.lyrics.iter().enumerate() {
            if line.time_secs <= pos {
                active_idx = Some(i);
            } else {
                break;
            }
        }
        match active_idx {
            Some(i) => (
                Some(self.lyrics[i].text.as_str()),
                self.lyrics.get(i + 1).map(|l| l.text.as_str()),
            ),
            None => (None, self.lyrics.first().map(|l| l.text.as_str())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationToast {
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub badge_tag: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeripheralKind {
    Gamepad,
    Headphones,
    BatteryCharging,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralEvent {
    pub kind: PeripheralKind,
    pub device_name: String,
    pub connected: bool,
    pub battery_percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VolumeHudState {
    pub volume_percent: u8,
    pub muted: bool,
    pub device_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToastPayload {
    Notification(NotificationToast),
    Peripheral(PeripheralEvent),
    Volume(VolumeHudState),
    HydrationAlert { cups_today: u32, daily_goal: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroPhase {
    Idle,
    Focus,
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PomodoroState {
    pub phase: PomodoroPhase,
    pub running: bool,
    pub remaining_secs: u32,
    pub total_secs: u32,
    pub completed_sessions: u32,
}

impl PomodoroState {
    pub fn progress(&self) -> f32 {
        if self.total_secs == 0 {
            return 0.0;
        }
        1.0 - (self.remaining_secs as f32 / self.total_secs as f32).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HydrationState {
    pub cups_today: u32,
    pub daily_goal: u32,
    pub secs_until_next: u32,
    pub alert_active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TelemetrySnapshot {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            cpu_percent: 0.0,
            ram_percent: 0.0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            battery_percent: None,
            is_charging: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandMode {
    Hidden,
    /// Nothing happening -> sinks into a thin hairline at the screen edge; hover/touch wakes it.
    Dormant,
    CompactIdle,
    CompactMedia,
    CompactPomodoro,
    ExpandedDeck,
    ToastNotification,
    ToastPeripheral,
    ToastVolume,
    HydrationPrompt,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IslandLayout {
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub opacity: f32,
    pub content_opacity: f32,
    pub pull_offset_y: f32,
    /// Horizontal spring slide offset (px) when swiping pages with touchpad!
    pub page_slide_x: f32,
}

#[derive(Debug, Clone)]
pub struct IslandSnapshot {
    pub mode: IslandMode,
    pub page: DeckPage,
    pub layout: IslandLayout,
    pub mood: ChibiMood,
    pub cat: CatActorSnapshot,
    pub pet: PetState,
    pub shelf: Vec<ShelfItem>,
    pub antigravity: AntigravityStatus,
    pub user_hidden: bool,
    pub time_text: String,
    pub date_text: String,
    pub pc_name: String,
    pub media: Option<MediaInfo>,
    pub toast: Option<ToastPayload>,
    pub toast_progress: f32,
    pub pomodoro: PomodoroState,
    pub hydration: HydrationState,
    pub telemetry: TelemetrySnapshot,
    pub weather: Option<WeatherInfo>,
    pub video_session: Option<VideoSession>,
    pub video_frame_png: Option<Vec<u8>>,
    pub cam_on: bool,
    pub cam_frame_rgba: Option<(u32, u32, Vec<u8>)>,
    pub video_mode: bool,
    pub notification_history: Vec<NotificationHistoryEntry>,
    pub win_toasts_suppressed: bool,
    pub gamepad_connected: bool,
    pub gamepad_name: String,
    pub gamepad_battery: Option<u8>,
    pub headset_connected: bool,
    pub headset_name: String,
    pub headset_battery: Option<u8>,
    pub connected_devices: Vec<ConnectedDevice>,
    pub server: ServerStatus,
    pub kagedrop_addr: String,
    pub hovered: bool,
    pub glow_phase: f32,
}
