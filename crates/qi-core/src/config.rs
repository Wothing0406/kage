use crate::spring::SpringPreset;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentTheme {
    NeoGoogle,
    Emerald,
    Cyan,
    Amber,
    Monochrome,
}

impl Default for AccentTheme {
    fn default() -> Self {
        Self::NeoGoogle
    }
}

impl AccentTheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeoGoogle => "Google Dev 4 Màu",
            Self::Emerald => "Xanh Ngọc Code",
            Self::Cyan => "Xanh Neon",
            Self::Amber => "Vàng Hổ Phách",
            Self::Monochrome => "Tối Giản",
        }
    }

    pub fn all() -> [Self; 5] {
        [
            Self::NeoGoogle,
            Self::Emerald,
            Self::Cyan,
            Self::Amber,
            Self::Monochrome,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DojoScene {
    TokyoNight,
    GoogleDesk,
    MatchaRoom,
}

impl Default for DojoScene {
    fn default() -> Self {
        Self::TokyoNight
    }
}

impl DojoScene {
    pub fn label(self) -> &'static str {
        match self {
            Self::TokyoNight => "Đêm Shinobi",
            Self::GoogleDesk => "Bàn Code Neo",
            Self::MatchaRoom => "Phòng Trà",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::TokyoNight => Self::GoogleDesk,
            Self::GoogleDesk => Self::MatchaRoom,
            Self::MatchaRoom => Self::TokyoNight,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarStyle {
    /// Leaves Windows taskbar untouched.
    Normal,
    /// Replaces TranslucentTB: makes Windows 11 taskbar 100% transparent over wallpaper.
    Clear,
    /// Liquid glass blur behind Windows 11 taskbar.
    Blur,
    /// Safely hides Windows taskbar and uses Kage's integrated Liquid-Glass Dock.
    HiddenUseKageDock,
}

impl Default for TaskbarStyle {
    fn default() -> Self {
        Self::Clear
    }
}

impl TaskbarStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Mặc định Win",
            Self::Clear => "Trong suốt (Clear)",
            Self::Blur => "Kính mờ (Blur)",
            Self::HiddenUseKageDock => "Kage Dock (Ẩn TB)",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Clear,
            Self::Clear => Self::Blur,
            Self::Blur => Self::HiddenUseKageDock,
            Self::HiddenUseKageDock => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestingLabel {
    ClockOnly,
    PcNameAndClock,
    PcNameOnly,
}

impl Default for RestingLabel {
    fn default() -> Self {
        Self::PcNameAndClock
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleToggles {
    pub chibi_mascot: bool,
    pub media_player: bool,
    pub notifications: bool,
    pub peripheral_hud: bool,
    pub volume_battery_hud: bool,
    pub hydration_reminder: bool,
    pub pomodoro_timer: bool,
    pub clock_display: bool,
    pub code_telemetry: bool,
    #[serde(default = "default_true")]
    pub liquid_dock: bool,
}

fn default_true() -> bool {
    true
}

fn default_pinned_exes() -> Vec<String> {
    let mut out = Vec::new();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let candidates = [
        r"C:\Windows\explorer.exe".to_string(),
        r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
        format!(r"{local}\Programs\Microsoft VS Code\Code.exe"),
        format!(r"{local}\Programs\antigravity\Antigravity.exe"),
        format!(r"{local}\Microsoft\WindowsApps\wt.exe"),
    ];
    for p in candidates {
        if std::path::Path::new(&p).exists() {
            out.push(p);
        }
    }
    out
}

impl Default for ModuleToggles {
    fn default() -> Self {
        Self {
            chibi_mascot: true,
            media_player: true,
            notifications: true,
            peripheral_hud: true,
            volume_battery_hud: true,
            hydration_reminder: true,
            pomodoro_timer: true,
            clock_display: true,
            code_telemetry: false, // Clean by default: no cluttered CPU/RAM on resting pill
            liquid_dock: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub app_name: String,
    pub pc_name: String,
    pub resting_label: RestingLabel,
    pub dojo_scene: DojoScene,
    #[serde(default)]
    pub taskbar_style: TaskbarStyle,
    /// Full executable paths pinned on the Kage Liquid-Glass Dock (right-click any Dock icon to pin/unpin).
    #[serde(default = "default_pinned_exes")]
    pub dock_pinned_exes: Vec<String>,
    pub start_with_windows: bool,
    pub hide_in_fullscreen: bool,
    pub offset_x: i32,
    pub offset_y: i32,
    pub ui_scale: f32,
    pub corner_roundness: f32,
    pub background_opacity: f32,
    pub spring_preset: SpringPreset,
    pub accent_theme: AccentTheme,
    pub chibi_crisp_pixel: bool,
    pub show_24h_clock: bool,
    pub hydration_interval_mins: u32,
    pub hydration_daily_goal: u32,
    pub pomodoro_focus_mins: u32,
    pub pomodoro_break_mins: u32,
    pub toast_duration_secs: f32,
    /// Optional SSH target (e.g. `ubuntu-ts` or `user@100.x.y.z`) for the Ubuntu/Docker Server tab.
    pub server_ssh_target: String,
    pub modules: ModuleToggles,
}

impl Default for AppConfig {
    fn default() -> Self {
        let host = std::env::var("COMPUTERNAME")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "KAGE-PC".into());
        Self {
            app_name: "Kage".into(),
            pc_name: host,
            resting_label: RestingLabel::PcNameAndClock,
            dojo_scene: DojoScene::TokyoNight,
            taskbar_style: TaskbarStyle::Clear,
            dock_pinned_exes: default_pinned_exes(),
            start_with_windows: false,
            hide_in_fullscreen: true,
            offset_x: 0,
            offset_y: 0,
            ui_scale: 1.0,
            corner_roundness: 1.0,
            background_opacity: 0.94,
            spring_preset: SpringPreset::IosBouncy,
            accent_theme: AccentTheme::NeoGoogle,
            chibi_crisp_pixel: false, // Smooth HD anti-aliased chibi art by default
            show_24h_clock: true,
            hydration_interval_mins: 45,
            hydration_daily_goal: 8,
            pomodoro_focus_mins: 25,
            pomodoro_break_mins: 5,
            toast_duration_secs: 4.5,
            server_ssh_target: String::new(),
            modules: ModuleToggles::default(),
        }
    }
}

impl AppConfig {
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("KageIsland")
    }

    pub fn default_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    pub fn custom_chibi_dir() -> PathBuf {
        Self::config_dir().join("chibi")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            // Strip UTF-8 BOM (PowerShell 5.1 Set-Content -Encoding UTF8 writes 0xEF 0xBB 0xBF)
            Ok(raw) => serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default(),
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save_to(path);
                cfg
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::default_path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_persists_cleanly() {
        let dir = std::env::temp_dir().join("kage_config_test");
        let path = dir.join("config.json");
        let _ = fs::remove_file(&path);

        let mut cfg = AppConfig::default();
        cfg.accent_theme = AccentTheme::Cyan;
        cfg.hydration_interval_mins = 30;
        cfg.spring_preset = SpringPreset::SnappyNeo;
        cfg.dojo_scene = DojoScene::GoogleDesk;
        cfg.save_to(&path).expect("save config");

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded.accent_theme, AccentTheme::Cyan);
        assert_eq!(loaded.hydration_interval_mins, 30);
        assert_eq!(loaded.spring_preset, SpringPreset::SnappyNeo);
        assert_eq!(loaded.dojo_scene, DojoScene::GoogleDesk);

        let _ = fs::remove_file(&path);
    }
}
