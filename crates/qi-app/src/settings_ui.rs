use qi_core::{AccentTheme, AppConfig, DojoScene, RestingLabel, SpringPreset};
use qi_render::text::{draw_text, FontPack, TextAlign};
use qi_render::theme::{
    rgba, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, OBSIDIAN, ON_PRIMARY, ON_SURFACE,
    ON_SURFACE_VAR, OUTLINE_VARIANT, PRIMARY_M3, SURFACE, SURFACE_HIGH,
};
use std::cell::RefCell;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics, IsWindow,
    LoadCursorW, RegisterClassW, SetForegroundWindow, ShowWindow, CS_HREDRAW, CS_VREDRAW,
    IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY,
    WM_LBUTTONDOWN, WM_PAINT, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX, WS_SYSMENU, WS_VISIBLE,
};

#[derive(Debug, Clone)]
pub enum SettingsEvent {
    ConfigChanged(AppConfig),
    PreviewBounce,
    TestNotify,
    TestGamepad,
    TestHeadset,
    TestHydration,
    OpenChibiFolder,
    ReloadChibi,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Modules,
    Devices,
    Appearance,
}

#[derive(Clone)]
enum UiControlAction {
    SelectTab(SettingsTab),
    ToggleAutostart,
    ToggleFullscreenHide,
    CycleRestingLabel,
    CycleDojoScene,
    OffsetX(i32),
    OffsetY(i32),
    Scale(f32),
    Preset(SpringPreset),
    HydrationInterval(i32),
    HydrationGoal(i32),
    PomodoroMins(i32),
    BgOpacity(f32),
    ToastSecs(f32),
    ToggleModule(usize),
    ToggleWinToasts,
    OpenConfigFile,
    CycleTaskbarStyle,
    OpenBluetoothSettings,
    RescanDevices,
    OpenKageDropPage,
    Theme(AccentTheme),
    Toggle24h,
    ToggleCrispPixel,
    PreviewBounce,
    TestNotify,
    TestGamepad,
    TestHeadset,
    TestHydration,
    OpenChibiFolder,
    ReloadChibi,
}

struct ClickZone {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
    action: UiControlAction,
}

struct SettingsState {
    hwnd: HWND,
    cfg: AppConfig,
    tab: SettingsTab,
    on_event: Box<dyn FnMut(SettingsEvent)>,
    fonts: FontPack,
    zones: Vec<ClickZone>,
}

thread_local! {
    static SETTINGS_WIN: RefCell<Option<SettingsState>> = const { RefCell::new(None) };
}

const WIN_W: i32 = 680;
const WIN_H: i32 = 680;

pub fn open_or_focus_settings(cfg: AppConfig, on_event: impl FnMut(SettingsEvent) + 'static) {
    SETTINGS_WIN.with(|cell| {
        if let Some(st) = cell.borrow().as_ref() {
            unsafe {
                if IsWindow(st.hwnd).as_bool() {
                    let _ = ShowWindow(st.hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(st.hwnd);
                    return;
                }
            }
        }
        if let Ok(state) = create_settings_window(cfg, Box::new(on_event)) {
            *cell.borrow_mut() = Some(state);
        }
    });
}

fn create_settings_window(
    cfg: AppConfig,
    on_event: Box<dyn FnMut(SettingsEvent)>,
) -> windows::core::Result<SettingsState> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let cls = w!("KageSettingsCls");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            cls,
            w!("Kage — Cài đặt Google Developer Neo"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            (sx - WIN_W) / 2,
            (sy - WIN_H) / 2,
            WIN_W,
            WIN_H,
            None,
            None,
            hinst,
            None,
        )?;

        let dark: u32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let state = SettingsState {
            hwnd,
            cfg,
            tab: SettingsTab::General,
            on_event,
            fonts: FontPack::load_windows_fonts(),
            zones: Vec::new(),
        };
        let _ = InvalidateRect(hwnd, None, false);
        Ok(state)
    }
}

fn rr_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = r * 0.55228475;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn fill_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    if let Some(p) = rr_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(c);
        paint.anti_alias = true;
        pix.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    if let Some(p) = rr_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(c);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 1.0,
            ..Stroke::default()
        };
        pix.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
}

impl SettingsState {
    fn render_to_pixmap(&mut self, cw: u32, ch: u32) -> Pixmap {
        self.zones.clear();
        let mut pix = Pixmap::new(cw.max(1), ch.max(1)).unwrap();
        pix.fill(rgba(OBSIDIAN[0], OBSIDIAN[1], OBSIDIAN[2], 255));
        let w = cw as f32;
        let h = ch as f32;

        // Top 4-color Google Developer accent strip
        let seg = w / 4.0;
        for (i, c) in [GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_YELLOW, GOOGLE_RED]
            .iter()
            .enumerate()
        {
            fill_rr(&mut pix, i as f32 * seg, 0.0, seg, 3.0, 0.0, rgba(c[0], c[1], c[2], 255));
        }

        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_bold,
            "Kage · Cài đặt",
            22.0,
            24.0,
            30.0,
            w - 48.0,
            TextAlign::Left,
            ON_SURFACE,
            1.0,
        );

        // 4 Vietnamese Tabs (Chung · Mô-đun · Thiết bị · Giao diện)
        let tabs = [
            (SettingsTab::General, "Chung"),
            (SettingsTab::Modules, "Mô-đun"),
            (SettingsTab::Devices, "Thiết bị"),
            (SettingsTab::Appearance, "Giao diện"),
        ];
        let tw = (w - 74.0) / 4.0;
        for (i, (t, lbl)) in tabs.iter().enumerate() {
            let x = 22.0 + i as f32 * (tw + 10.0);
            let active = self.tab == *t;
            self.btn(
                &mut pix,
                lbl,
                x,
                56.0,
                tw,
                38.0,
                if active { [0, 68, 148] } else { SURFACE },
                if active { GOOGLE_BLUE } else { OUTLINE_VARIANT },
                if active { PRIMARY_M3 } else { ON_SURFACE_VAR },
                UiControlAction::SelectTab(*t),
            );
        }

        let mut y = 108.0;
        match self.tab {
            SettingsTab::General => {
                self.toggle_row(&mut pix, "Khởi động cùng Windows", self.cfg.start_with_windows, y, w, UiControlAction::ToggleAutostart);
                y += 42.0;
                self.toggle_row(&mut pix, "Tự ẩn khi vào game / xem phim toàn màn hình", self.cfg.hide_in_fullscreen, y, w, UiControlAction::ToggleFullscreenHide);
                y += 42.0;
                let lbl_mode = match self.cfg.resting_label {
                    RestingLabel::ClockOnly => "Chỉ giờ",
                    RestingLabel::PcNameOnly => "Chỉ tên PC",
                    RestingLabel::PcNameAndClock => "Tên PC · Giờ",
                };
                self.action_row(&mut pix, "Hiển thị trên viên thuốc nghỉ", lbl_mode, y, w, UiControlAction::CycleRestingLabel);
                y += 42.0;
                self.stepper_row(&mut pix, "Vị trí ngang X", &format!("{} px", self.cfg.offset_x), y, w, UiControlAction::OffsetX(-10), UiControlAction::OffsetX(10));
                y += 42.0;
                self.stepper_row(&mut pix, "Khoảng cách đỉnh Y", &format!("{} px", self.cfg.offset_y), y, w, UiControlAction::OffsetY(-2), UiControlAction::OffsetY(2));
                y += 42.0;
                self.stepper_row(&mut pix, "Tỉ lệ phóng to", &format!("{:.2}x", self.cfg.ui_scale), y, w, UiControlAction::Scale(-0.05), UiControlAction::Scale(0.05));
                y += 42.0;
                self.stepper_row(&mut pix, "Nhắc uống nước mỗi", &format!("{} phút", self.cfg.hydration_interval_mins), y, w, UiControlAction::HydrationInterval(-5), UiControlAction::HydrationInterval(5));
                y += 42.0;
                self.stepper_row(&mut pix, "Mục tiêu uống nước / ngày", &format!("{} ly", self.cfg.hydration_daily_goal), y, w, UiControlAction::HydrationGoal(-1), UiControlAction::HydrationGoal(1));
                y += 42.0;
                self.stepper_row(&mut pix, "Thời lượng Pomodoro", &format!("{} phút", self.cfg.pomodoro_focus_mins), y, w, UiControlAction::PomodoroMins(-5), UiControlAction::PomodoroMins(5));
                y += 42.0;
                self.stepper_row(&mut pix, "Thời lượng hiện thông báo", &format!("{:.1}s", self.cfg.toast_duration_secs), y, w, UiControlAction::ToastSecs(-0.5), UiControlAction::ToastSecs(0.5));
                y += 42.0;
                self.stepper_row(&mut pix, "Độ mờ nền", &format!("{}%", (self.cfg.background_opacity * 100.0).round() as u32), y, w, UiControlAction::BgOpacity(-0.05), UiControlAction::BgOpacity(0.05));
                y += 46.0;

                let pw = (w - 64.0) / 3.0;
                for (i, p) in SpringPreset::all().iter().enumerate() {
                    let active = self.cfg.spring_preset == *p;
                    let px = 22.0 + i as f32 * (pw + 10.0);
                    self.btn(
                        &mut pix,
                        p.label(),
                        px,
                        y,
                        pw,
                        36.0,
                        if active { [0, 68, 148] } else { SURFACE },
                        if active { GOOGLE_BLUE } else { OUTLINE_VARIANT },
                        if active { PRIMARY_M3 } else { ON_SURFACE_VAR },
                        UiControlAction::Preset(*p),
                    );
                }
            }
            SettingsTab::Modules => {
                let m = &self.cfg.modules;
                let items = [
                    ("Nhân vật Chibi Shinobi & Mèo Mướp", m.chibi_mascot),
                    ("Nhạc / Phim Mini (Spotify, YouTube, VLC)", m.media_player),
                    ("Thông báo Windows (Zalo, Discord, AI...)", m.notifications),
                    ("Tay cầm (Vader 5 Pro) & Tai nghe Bluetooth", m.peripheral_hud),
                    ("Thanh âm lượng & Báo cắm sạc pin", m.volume_battery_hud),
                    ("Nhắc uống nước chăm Pet (H2O)", m.hydration_reminder),
                    ("Đồng hồ tập trung Pomodoro", m.pomodoro_timer),
                    ("Hiển thị giờ hệ thống", m.clock_display),
                ];
                for (idx, (lbl, on)) in items.iter().enumerate() {
                    self.toggle_row(&mut pix, lbl, *on, y, w, UiControlAction::ToggleModule(idx));
                    y += 46.0;
                }
                self.action_row(
                    &mut pix,
                    "Thanh Taskbar (thay TranslucentTB)",
                    self.cfg.taskbar_style.label(),
                    y,
                    w,
                    UiControlAction::CycleTaskbarStyle,
                );
                y += 46.0;
                let win_off = qi_platform::notifications::is_win_toasts_disabled();
                self.toggle_row(&mut pix, "Chặn banner thông báo Windows gốc", win_off, y, w, UiControlAction::ToggleWinToasts);
                y += 50.0;
                self.btn(
                    &mut pix,
                    "Mở config.json (cấu hình SSH Server...)",
                    22.0,
                    y,
                    w - 44.0,
                    38.0,
                    SURFACE_HIGH,
                    GOOGLE_BLUE,
                    PRIMARY_M3,
                    UiControlAction::OpenConfigFile,
                );
            }
            SettingsTab::Devices => {
                let ancs_on = qi_platform::ble_ancs::is_ancs_connected();
                let lan_url = format!(
                    "http://{}:{}",
                    qi_platform::kagedrop::local_lan_ip(),
                    qi_platform::kagedrop::KAGEDROP_PORT
                );
                self.action_row(
                    &mut pix,
                    "iPhone Bluetooth LE (ANCS)",
                    if ancs_on { "Đang kết nối" } else { "Chờ iPhone" },
                    y,
                    w,
                    UiControlAction::OpenBluetoothSettings,
                );
                y += 46.0;
                fill_rr(&mut pix, 22.0, y, w - 44.0, 54.0, 9.0, rgba(SURFACE[0], SURFACE[1], SURFACE[2], 255));
                draw_text(
                    &mut pix.as_mut(),
                    &self.fonts.ui_regular,
                    "Bật trên iPhone: Cài đặt → Bluetooth → (i) cạnh tên PC → bật Chia sẻ thông báo hệ thống.",
                    13.0,
                    36.0,
                    y + 18.0,
                    w - 72.0,
                    TextAlign::Left,
                    ON_SURFACE_VAR,
                    1.0,
                );
                draw_text(
                    &mut pix.as_mut(),
                    &self.fonts.mono,
                    "Chỉ đẩy thông báo & cuộc gọi MỚI (bỏ qua thông báo cũ khi mới nối).",
                    12.5,
                    36.0,
                    y + 39.0,
                    w - 72.0,
                    TextAlign::Left,
                    PRIMARY_M3,
                    1.0,
                );
                y += 66.0;
                self.action_row(
                    &mut pix,
                    "KageDrop LAN (file & /notify)",
                    &lan_url,
                    y,
                    w,
                    UiControlAction::OpenKageDropPage,
                );
                y += 52.0;

                let half = (w - 54.0) * 0.5;
                self.btn(
                    &mut pix,
                    "Mở Bluetooth Windows",
                    22.0,
                    y,
                    half,
                    40.0,
                    SURFACE_HIGH,
                    GOOGLE_BLUE,
                    PRIMARY_M3,
                    UiControlAction::OpenBluetoothSettings,
                );
                self.btn(
                    &mut pix,
                    "Quét lại thiết bị ngay",
                    32.0 + half,
                    y,
                    half,
                    40.0,
                    SURFACE_HIGH,
                    GOOGLE_GREEN,
                    [129, 201, 149],
                    UiControlAction::RescanDevices,
                );
            }
            SettingsTab::Appearance => {
                self.action_row(
                    &mut pix,
                    "Không gian nền Dojo động",
                    self.cfg.dojo_scene.label(),
                    y,
                    w,
                    UiControlAction::CycleDojoScene,
                );
                y += 46.0;
                self.toggle_row(&mut pix, "Đồng hồ định dạng 24 giờ", self.cfg.show_24h_clock, y, w, UiControlAction::Toggle24h);
                y += 46.0;
                self.toggle_row(&mut pix, "Vẽ sprite pixel sắc cạnh (Nearest-Neighbor)", self.cfg.chibi_crisp_pixel, y, w, UiControlAction::ToggleCrispPixel);
                y += 54.0;

                let bw = (w - 64.0) / 3.0;
                for (i, t) in AccentTheme::all().iter().enumerate() {
                    let row = (i / 3) as f32;
                    let col = (i % 3) as f32;
                    let active = self.cfg.accent_theme == *t;
                    self.btn(
                        &mut pix,
                        t.label(),
                        22.0 + col * (bw + 10.0),
                        y + row * 44.0,
                        bw,
                        36.0,
                        if active { [0, 68, 148] } else { SURFACE },
                        if active { GOOGLE_BLUE } else { OUTLINE_VARIANT },
                        if active { PRIMARY_M3 } else { ON_SURFACE_VAR },
                        UiControlAction::Theme(*t),
                    );
                }
                y += 98.0;

                let half = (w - 54.0) * 0.5;
                self.btn(
                    &mut pix,
                    "Mở thư mục GIF Chibi",
                    22.0,
                    y,
                    half,
                    38.0,
                    SURFACE_HIGH,
                    GOOGLE_BLUE,
                    PRIMARY_M3,
                    UiControlAction::OpenChibiFolder,
                );
                self.btn(
                    &mut pix,
                    "Tải lại bộ GIF",
                    32.0 + half,
                    y,
                    half,
                    38.0,
                    SURFACE_HIGH,
                    GOOGLE_GREEN,
                    [129, 201, 149],
                    UiControlAction::ReloadChibi,
                );
                y += 54.0;

                draw_text(
                    &mut pix.as_mut(),
                    &self.fonts.ui_regular,
                    "Thử nhanh hiệu ứng & thông báo:",
                    13.5,
                    22.0,
                    y + 8.0,
                    w - 44.0,
                    TextAlign::Left,
                    ON_SURFACE_VAR,
                    1.0,
                );
                y += 28.0;

                let tests = [
                    ("Nảy Spring", UiControlAction::PreviewBounce, GOOGLE_BLUE),
                    ("Thông báo Zalo", UiControlAction::TestNotify, GOOGLE_YELLOW),
                    ("Vader 5 Pro", UiControlAction::TestGamepad, GOOGLE_GREEN),
                    ("Tai nghe BT", UiControlAction::TestHeadset, PRIMARY_M3),
                    ("Nhắc uống nước", UiControlAction::TestHydration, GOOGLE_RED),
                ];
                for (i, (lbl, act, brd)) in tests.into_iter().enumerate() {
                    let row = (i / 3) as f32;
                    let col = (i % 3) as f32;
                    self.btn(
                        &mut pix,
                        lbl,
                        20.0 + col * (bw + 8.0),
                        y + row * 34.0,
                        bw,
                        28.0,
                        SURFACE,
                        brd,
                        ON_SURFACE,
                        act,
                    );
                }
            }
        }

        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            "Tự động lưu tại %AppData%\\KageIsland\\config.json",
            10.5,
            20.0,
            h - 18.0,
            w - 40.0,
            TextAlign::Center,
            ON_SURFACE_VAR,
            0.85,
        );
        pix
    }

    #[allow(clippy::too_many_arguments)]
    fn btn(
        &mut self,
        pix: &mut Pixmap,
        label: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bg: [u8; 3],
        brd: [u8; 3],
        fg: [u8; 3],
        action: UiControlAction,
    ) {
        fill_rr(pix, x, y, w, h, 8.0, rgba(bg[0], bg[1], bg[2], 255));
        stroke_rr(pix, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 8.0, rgba(brd[0], brd[1], brd[2], 235));
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_bold,
            label,
            13.5,
            x,
            y + h * 0.5,
            w,
            TextAlign::Center,
            fg,
            1.0,
        );
        self.zones.push(ClickZone {
            l: x,
            t: y,
            r: x + w,
            b: y + h,
            action,
        });
    }

    fn toggle_row(&mut self, pix: &mut Pixmap, label: &str, on: bool, y: f32, w: f32, action: UiControlAction) {
        fill_rr(pix, 22.0, y, w - 44.0, 40.0, 9.0, rgba(SURFACE[0], SURFACE[1], SURFACE[2], 255));
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_regular,
            label,
            14.5,
            36.0,
            y + 20.0,
            w - 134.0,
            TextAlign::Left,
            ON_SURFACE,
            1.0,
        );
        self.btn(
            pix,
            if on { "BẬT" } else { "TẮT" },
            w - 102.0,
            y + 5.0,
            70.0,
            30.0,
            if on { PRIMARY_M3 } else { SURFACE_HIGH },
            if on { PRIMARY_M3 } else { OUTLINE_VARIANT },
            if on { ON_PRIMARY } else { ON_SURFACE_VAR },
            action,
        );
    }

    fn action_row(&mut self, pix: &mut Pixmap, label: &str, val: &str, y: f32, w: f32, action: UiControlAction) {
        fill_rr(pix, 22.0, y, w - 44.0, 40.0, 9.0, rgba(SURFACE[0], SURFACE[1], SURFACE[2], 255));
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_regular,
            label,
            14.5,
            36.0,
            y + 20.0,
            w - 256.0,
            TextAlign::Left,
            ON_SURFACE,
            1.0,
        );
        self.btn(
            pix,
            val,
            w - 232.0,
            y + 5.0,
            200.0,
            30.0,
            SURFACE_HIGH,
            GOOGLE_BLUE,
            PRIMARY_M3,
            action,
        );
    }

    fn stepper_row(
        &mut self,
        pix: &mut Pixmap,
        label: &str,
        val: &str,
        y: f32,
        w: f32,
        dec: UiControlAction,
        inc: UiControlAction,
    ) {
        fill_rr(pix, 22.0, y, w - 44.0, 40.0, 9.0, rgba(SURFACE[0], SURFACE[1], SURFACE[2], 255));
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_regular,
            label,
            14.5,
            36.0,
            y + 20.0,
            w - 220.0,
            TextAlign::Left,
            ON_SURFACE,
            1.0,
        );
        self.btn(pix, "-", w - 190.0, y + 5.0, 34.0, 30.0, SURFACE_HIGH, OUTLINE_VARIANT, ON_SURFACE, dec);
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            val,
            14.0,
            w - 152.0,
            y + 20.0,
            82.0,
            TextAlign::Center,
            PRIMARY_M3,
            1.0,
        );
        self.btn(pix, "+", w - 66.0, y + 5.0, 34.0, 30.0, SURFACE_HIGH, OUTLINE_VARIANT, ON_SURFACE, inc);
    }

    fn handle_click(&mut self, x: f32, y: f32) {
        let hit = self
            .zones
            .iter()
            .rev()
            .find(|z| x >= z.l && x <= z.r && y >= z.t && y <= z.b)
            .map(|z| z.action.clone());

        let Some(action) = hit else { return };
        let mut cfg_dirty = false;

        match action {
            UiControlAction::SelectTab(t) => self.tab = t,
            UiControlAction::ToggleAutostart => {
                self.cfg.start_with_windows = !self.cfg.start_with_windows;
                qi_platform::autostart::set_autostart(self.cfg.start_with_windows);
                cfg_dirty = true;
            }
            UiControlAction::ToggleFullscreenHide => {
                self.cfg.hide_in_fullscreen = !self.cfg.hide_in_fullscreen;
                cfg_dirty = true;
            }
            UiControlAction::CycleRestingLabel => {
                self.cfg.resting_label = match self.cfg.resting_label {
                    RestingLabel::PcNameAndClock => RestingLabel::PcNameOnly,
                    RestingLabel::PcNameOnly => RestingLabel::ClockOnly,
                    RestingLabel::ClockOnly => RestingLabel::PcNameAndClock,
                };
                cfg_dirty = true;
            }
            UiControlAction::CycleDojoScene => {
                self.cfg.dojo_scene = match self.cfg.dojo_scene {
                    DojoScene::TokyoNight => DojoScene::GoogleDesk,
                    DojoScene::GoogleDesk => DojoScene::MatchaRoom,
                    DojoScene::MatchaRoom => DojoScene::TokyoNight,
                };
                cfg_dirty = true;
            }
            UiControlAction::OffsetX(d) => {
                self.cfg.offset_x = (self.cfg.offset_x + d).clamp(-600, 600);
                cfg_dirty = true;
            }
            UiControlAction::OffsetY(d) => {
                self.cfg.offset_y = (self.cfg.offset_y + d).clamp(0, 120);
                cfg_dirty = true;
            }
            UiControlAction::Scale(d) => {
                self.cfg.ui_scale = (self.cfg.ui_scale + d).clamp(0.80, 1.35);
                cfg_dirty = true;
            }
            UiControlAction::Preset(p) => {
                self.cfg.spring_preset = p;
                cfg_dirty = true;
            }
            UiControlAction::HydrationInterval(d) => {
                self.cfg.hydration_interval_mins =
                    (self.cfg.hydration_interval_mins as i32 + d).clamp(15, 120) as u32;
                cfg_dirty = true;
            }
            UiControlAction::HydrationGoal(d) => {
                self.cfg.hydration_daily_goal =
                    (self.cfg.hydration_daily_goal as i32 + d).clamp(4, 16) as u32;
                cfg_dirty = true;
            }
            UiControlAction::PomodoroMins(d) => {
                self.cfg.pomodoro_focus_mins =
                    (self.cfg.pomodoro_focus_mins as i32 + d).clamp(15, 60) as u32;
                cfg_dirty = true;
            }
            UiControlAction::BgOpacity(d) => {
                self.cfg.background_opacity = (self.cfg.background_opacity + d).clamp(0.55, 1.0);
                cfg_dirty = true;
            }
            UiControlAction::ToastSecs(d) => {
                self.cfg.toast_duration_secs = (self.cfg.toast_duration_secs + d).clamp(2.0, 10.0);
                cfg_dirty = true;
            }
            UiControlAction::ToggleWinToasts => {
                let next = !qi_platform::notifications::is_win_toasts_disabled();
                let _ = qi_platform::notifications::set_win_toasts_disabled(next);
            }
            UiControlAction::CycleTaskbarStyle => {
                self.cfg.taskbar_style = self.cfg.taskbar_style.next();
                cfg_dirty = true;
            }
            UiControlAction::OpenConfigFile => {
                let path = AppConfig::default_path();
                if !path.exists() {
                    let _ = self.cfg.save();
                }
                let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
            }
            UiControlAction::OpenBluetoothSettings => {
                let _ = std::process::Command::new("explorer.exe")
                    .arg("ms-settings:bluetooth")
                    .spawn();
            }
            UiControlAction::RescanDevices => {
                qi_platform::devices::trigger_device_rescan();
            }
            UiControlAction::OpenKageDropPage => {
                let url = format!(
                    "http://{}:{}",
                    qi_platform::kagedrop::local_lan_ip(),
                    qi_platform::kagedrop::KAGEDROP_PORT
                );
                let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
            }
            UiControlAction::ToggleCrispPixel => {
                self.cfg.chibi_crisp_pixel = !self.cfg.chibi_crisp_pixel;
                cfg_dirty = true;
            }
            UiControlAction::ToggleModule(idx) => {
                let m = &mut self.cfg.modules;
                match idx {
                    0 => m.chibi_mascot = !m.chibi_mascot,
                    1 => m.media_player = !m.media_player,
                    2 => m.notifications = !m.notifications,
                    3 => m.peripheral_hud = !m.peripheral_hud,
                    4 => m.volume_battery_hud = !m.volume_battery_hud,
                    5 => m.hydration_reminder = !m.hydration_reminder,
                    6 => m.pomodoro_timer = !m.pomodoro_timer,
                    7 => m.clock_display = !m.clock_display,
                    8 => m.liquid_dock = !m.liquid_dock,
                    _ => {}
                }
                cfg_dirty = true;
            }
            UiControlAction::Theme(t) => {
                self.cfg.accent_theme = t;
                cfg_dirty = true;
            }
            UiControlAction::Toggle24h => {
                self.cfg.show_24h_clock = !self.cfg.show_24h_clock;
                cfg_dirty = true;
            }
            UiControlAction::PreviewBounce => (self.on_event)(SettingsEvent::PreviewBounce),
            UiControlAction::TestNotify => (self.on_event)(SettingsEvent::TestNotify),
            UiControlAction::TestGamepad => (self.on_event)(SettingsEvent::TestGamepad),
            UiControlAction::TestHeadset => (self.on_event)(SettingsEvent::TestHeadset),
            UiControlAction::TestHydration => (self.on_event)(SettingsEvent::TestHydration),
            UiControlAction::OpenChibiFolder => (self.on_event)(SettingsEvent::OpenChibiFolder),
            UiControlAction::ReloadChibi => (self.on_event)(SettingsEvent::ReloadChibi),
        }

        if cfg_dirty {
            let _ = self.cfg.save();
            (self.on_event)(SettingsEvent::ConfigChanged(self.cfg.clone()));
        }

        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let cw = (rc.right - rc.left).max(1) as u32;
            let ch = (rc.bottom - rc.top).max(1) as u32;

            SETTINGS_WIN.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let pix = st.render_to_pixmap(cw, ch);
                    let mut bgra = vec![0u8; pix.data().len()];
                    for (d, s) in bgra.chunks_exact_mut(4).zip(pix.data().chunks_exact(4)) {
                        d[0] = s[2];
                        d[1] = s[1];
                        d[2] = s[0];
                        d[3] = s[3];
                    }
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: cw as i32,
                            biHeight: -(ch as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let _ = StretchDIBits(
                        hdc,
                        0,
                        0,
                        cw as i32,
                        ch as i32,
                        0,
                        0,
                        cw as i32,
                        ch as i32,
                        Some(bgra.as_ptr() as *const _),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            SETTINGS_WIN.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.handle_click(x, y);
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SETTINGS_WIN.with(|cell| {
                *cell.borrow_mut() = None;
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
