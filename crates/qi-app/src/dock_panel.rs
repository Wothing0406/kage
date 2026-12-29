//! Floating Liquid-Glass **Control Center & Calendar Side-Panel** (inspired by `Z-n1ght/smooth-plus` & macOS).
//! - Live **Wi-Fi SSID** card + **Bluetooth / iPhone ANCS** live status card
//! - **Real interactive Windows Master Volume slider (0–100%) + Mute toggle** (`IAudioEndpointVolume`)
//! - **Live Clock (`HH:MM:SS`) + Battery % + Full Month Calendar Grid**
//! - Quick action chips (`Tìm app`, `Loa`, `TM`, `Khoá`)
//! Zero extra process / zero WebView2 — pure `tiny-skia` over a Win32 layered window.

use chrono::{Datelike, Local, NaiveDate};
use qi_render::text::{draw_text, FontPack, TextAlign};
use qi_render::theme::{
    rgba, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, ON_SURFACE, ON_SURFACE_VAR,
    OUTLINE_VARIANT, PRIMARY_M3, SURFACE, SURFACE_HIGH,
};
use std::cell::RefCell;
use std::process::Command;
use std::time::{Duration, Instant};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, IDC_ARROW, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const PANEL_W: u32 = 324;
const PANEL_H: u32 = 382;
const MA_NOACTIVATE: isize = 3;

#[derive(Clone, Copy)]
enum PanelAction {
    WifiSettings,
    BluetoothSettings,
    ToggleMute,
    Search,
    SoundSettings,
    TaskMgr,
    LockPc,
}

struct PanelState {
    hwnd: HWND,
    fonts: FontPack,
    open: bool,
    dragging_vol: bool,
    vol_pct: u8,
    muted: bool,
    wifi_ssid: Option<String>,
    last_refresh: Instant,
    vol_rect: (f32, f32, f32, f32),
    btns: Vec<(f32, f32, f32, f32, PanelAction)>,
}

thread_local! {
    static PANEL: RefCell<Option<PanelState>> = const { RefCell::new(None) };
}

pub fn toggle_quick_panel() {
    PANEL.with(|cell| {
        if cell.borrow().is_none() {
            if let Some(st) = create_panel() {
                *cell.borrow_mut() = Some(st);
            }
        }
        if let Some(st) = cell.borrow_mut().as_mut() {
            st.open = !st.open;
            unsafe {
                let sw = GetSystemMetrics(SM_CXSCREEN);
                let sh = GetSystemMetrics(SM_CYSCREEN);
                let x = (sw - PANEL_W as i32 - 20).max(16);
                let y = sh - PANEL_H as i32 - 74;
                let _ = SetWindowPos(
                    st.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    PANEL_W as i32,
                    PANEL_H as i32,
                    SWP_NOACTIVATE,
                );
                if st.open {
                    st.refresh_live_state();
                    st.render();
                    let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
                } else {
                    st.dragging_vol = false;
                    let _ = ShowWindow(st.hwnd, SW_HIDE);
                }
            }
        }
    });
}

pub fn hide_quick_panel() {
    PANEL.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            if st.open {
                st.open = false;
                st.dragging_vol = false;
                unsafe {
                    let _ = ShowWindow(st.hwnd, SW_HIDE);
                }
            }
        }
    });
}

pub fn tick_quick_panel() {
    PANEL.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            if !st.open {
                return;
            }
            if st.last_refresh.elapsed() >= Duration::from_secs(1) {
                let (v, m) = qi_platform::audio_device::get_master_volume();
                st.vol_pct = v;
                st.muted = m;
                st.last_refresh = Instant::now();
                st.render();
            }
        }
    });
}

fn create_panel() -> Option<PanelState> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let cls = w!("KageQuickPanelCls");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(panel_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            cls,
            w!("KageQuickPanel"),
            WS_POPUP,
            0,
            0,
            PANEL_W as i32,
            PANEL_H as i32,
            None,
            None,
            hinst,
            None,
        )
        .ok()?;
        Some(PanelState {
            hwnd,
            fonts: FontPack::load_windows_fonts(),
            open: false,
            dragging_vol: false,
            vol_pct: 50,
            muted: false,
            wifi_ssid: None,
            last_refresh: Instant::now() - Duration::from_secs(10),
            vol_rect: (0.0, 0.0, 0.0, 0.0),
            btns: Vec::new(),
        })
    }
}

fn fill_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    let k = 0.5522848 * r;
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
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(c);
        paint.anti_alias = true;
        pix.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_rr(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    let k = 0.5522848 * r;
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
    if let Some(p) = pb.finish() {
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

impl PanelState {
    fn refresh_live_state(&mut self) {
        let (v, m) = qi_platform::audio_device::get_master_volume();
        self.vol_pct = v;
        self.muted = m;
        self.wifi_ssid = qi_platform::taskbar::read_wifi_ssid();
        self.last_refresh = Instant::now();
    }

    fn apply_volume_from_x(&mut self, x: f32) {
        let (vl, _, vr, _) = self.vol_rect;
        if vr <= vl {
            return;
        }
        let ratio = ((x - vl) / (vr - vl)).clamp(0.0, 1.0);
        if qi_platform::audio_device::set_master_volume(ratio) {
            self.vol_pct = (ratio * 100.0).round() as u8;
            self.muted = ratio <= 0.01;
            self.render();
        }
    }

    fn render(&mut self) {
        self.btns.clear();
        let mut pix = Pixmap::new(PANEL_W, PANEL_H).unwrap();
        pix.fill(Color::TRANSPARENT);
        let w = PANEL_W as f32;
        let h = PANEL_H as f32;

        // Frosted liquid-glass capsule body
        fill_rr(&mut pix, 2.0, 2.0, w - 4.0, h - 4.0, 18.0, rgba(13, 17, 29, 236));
        stroke_rr(
            &mut pix,
            2.5,
            2.5,
            w - 5.0,
            h - 5.0,
            18.0,
            rgba(185, 210, 255, 102),
        );
        fill_rr(&mut pix, 22.0, 3.5, w - 44.0, 1.5, 1.0, rgba(255, 255, 255, 72));

        // --- TOP: Live Wi-Fi & Bluetooth Cards ---
        let card_w = (w - 40.0) * 0.5;
        let wifi_on = self.wifi_ssid.is_some();
        let wifi_sub = self.wifi_ssid.as_deref().unwrap_or("Ngắt / LAN");
        fill_rr(
            &mut pix,
            16.0,
            16.0,
            card_w,
            46.0,
            11.0,
            rgba(
                if wifi_on { 22 } else { 22 },
                if wifi_on { 48 } else { 26 },
                if wifi_on { 92 } else { 38 },
                235,
            ),
        );
        stroke_rr(
            &mut pix,
            16.5,
            16.5,
            card_w - 1.0,
            45.0,
            11.0,
            rgba(
                if wifi_on { GOOGLE_BLUE[0] } else { OUTLINE_VARIANT[0] },
                if wifi_on { GOOGLE_BLUE[1] } else { OUTLINE_VARIANT[1] },
                if wifi_on { GOOGLE_BLUE[2] } else { OUTLINE_VARIANT[2] },
                215,
            ),
        );
        draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Wi-Fi", 12.5, 28.0, 31.0, card_w - 20.0, TextAlign::Left, ON_SURFACE, 1.0);
        draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, wifi_sub, 10.5, 28.0, 48.0, card_w - 20.0, TextAlign::Left, if wifi_on { PRIMARY_M3 } else { ON_SURFACE_VAR }, 1.0);
        self.btns.push((16.0, 16.0, 16.0 + card_w, 62.0, PanelAction::WifiSettings));

        let bx = 24.0 + card_w;
        let ancs_on = qi_platform::ble_ancs::is_ancs_connected();
        fill_rr(
            &mut pix,
            bx,
            16.0,
            card_w,
            46.0,
            11.0,
            rgba(
                if ancs_on { 20 } else { 22 },
                if ancs_on { 56 } else { 26 },
                if ancs_on { 40 } else { 38 },
                235,
            ),
        );
        stroke_rr(
            &mut pix,
            bx + 0.5,
            16.5,
            card_w - 1.0,
            45.0,
            11.0,
            rgba(
                if ancs_on { GOOGLE_GREEN[0] } else { OUTLINE_VARIANT[0] },
                if ancs_on { GOOGLE_GREEN[1] } else { OUTLINE_VARIANT[1] },
                if ancs_on { GOOGLE_GREEN[2] } else { OUTLINE_VARIANT[2] },
                215,
            ),
        );
        draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Bluetooth", 12.5, bx + 12.0, 31.0, card_w - 20.0, TextAlign::Left, ON_SURFACE, 1.0);
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_regular,
            if ancs_on { "iPhone ANCS OK" } else { "Mở cài đặt BT" },
            10.5,
            bx + 12.0,
            48.0,
            card_w - 20.0,
            TextAlign::Left,
            if ancs_on { GOOGLE_GREEN } else { ON_SURFACE_VAR },
            1.0,
        );
        self.btns.push((bx, 16.0, bx + card_w, 62.0, PanelAction::BluetoothSettings));

        // --- REAL INTERACTIVE MASTER VOLUME SLIDER + MUTE ---
        fill_rr(&mut pix, 16.0, 72.0, w - 32.0, 44.0, 11.0, rgba(SURFACE[0], SURFACE[1], SURFACE[2], 235));
        let mute_lbl = if self.muted { "TẮT" } else { "LOA" };
        fill_rr(
            &mut pix,
            24.0,
            80.0,
            44.0,
            28.0,
            8.0,
            rgba(
                if self.muted { 78 } else { 24 },
                if self.muted { 24 } else { 44 },
                if self.muted { 28 } else { 78 },
                240,
            ),
        );
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_bold,
            mute_lbl,
            10.5,
            24.0,
            94.0,
            44.0,
            TextAlign::Center,
            if self.muted { GOOGLE_RED } else { PRIMARY_M3 },
            1.0,
        );
        self.btns.push((24.0, 80.0, 68.0, 108.0, PanelAction::ToggleMute));

        let vl = 78.0;
        let vr = w - 66.0;
        let track_w = vr - vl;
        let vy = 90.0;
        self.vol_rect = (vl, vy - 10.0, vr, vy + 18.0);
        fill_rr(&mut pix, vl, vy, track_w, 8.0, 4.0, rgba(44, 52, 74, 240));
        let fill_w = (track_w * (self.vol_pct as f32 / 100.0)).max(6.0);
        let vol_col = if self.muted { GOOGLE_RED } else { GOOGLE_BLUE };
        fill_rr(&mut pix, vl, vy, fill_w, 8.0, 4.0, rgba(vol_col[0], vol_col[1], vol_col[2], 245));
        fill_rr(&mut pix, vl + fill_w - 6.0, vy - 3.0, 12.0, 14.0, 6.0, rgba(255, 255, 255, 245));
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            &format!("{}%", self.vol_pct),
            12.5,
            vr + 4.0,
            94.0,
            44.0,
            TextAlign::Right,
            ON_SURFACE,
            1.0,
        );

        // --- CLOCK, DATE & BATTERY ---
        let now = Local::now();
        let bat_txt = qi_platform::taskbar::read_battery_status()
            .map(|(p, c)| if c { format!("Sạc {p}%") } else { format!("Pin {p}%") })
            .unwrap_or_default();
        let hdr = format!("Tháng {} · {}", now.month(), now.year());
        draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, &hdr, 14.0, 18.0, 134.0, 140.0, TextAlign::Left, ON_SURFACE, 1.0);
        let right_info = if bat_txt.is_empty() {
            now.format("%H:%M:%S").to_string()
        } else {
            format!("{} · {}", bat_txt, now.format("%H:%M:%S"))
        };
        draw_text(&mut pix.as_mut(), &self.fonts.mono, &right_info, 13.0, w - 166.0, 134.0, 148.0, TextAlign::Right, PRIMARY_M3, 1.0);

        // --- MONTH CALENDAR GRID ---
        let days = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
        let cell_w = (w - 32.0) / 7.0;
        for (i, d) in days.iter().enumerate() {
            draw_text(
                &mut pix.as_mut(),
                &self.fonts.ui_bold,
                d,
                10.5,
                16.0 + i as f32 * cell_w,
                156.0,
                cell_w,
                TextAlign::Center,
                if i == 6 { GOOGLE_RED } else { ON_SURFACE_VAR },
                0.9,
            );
        }

        let first = NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap();
        let start_col = first.weekday().num_days_from_monday() as i32;
        let next_month = if now.month() == 12 {
            NaiveDate::from_ymd_opt(now.year() + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1).unwrap()
        };
        let days_in_month = (next_month - first).num_days() as u32;
        let today = now.day();

        for day in 1..=days_in_month {
            let slot = start_col + (day - 1) as i32;
            let row = (slot / 7) as f32;
            let col = (slot % 7) as f32;
            let x = 16.0 + col * cell_w;
            let y = 170.0 + row * 26.0;
            let is_today = day == today;
            if is_today {
                fill_rr(
                    &mut pix,
                    x + 5.0,
                    y,
                    cell_w - 10.0,
                    22.0,
                    7.0,
                    rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], 240),
                );
            }
            draw_text(
                &mut pix.as_mut(),
                &self.fonts.mono,
                &day.to_string(),
                12.5,
                x,
                y + 11.0,
                cell_w,
                TextAlign::Center,
                if is_today { [255, 255, 255] } else { ON_SURFACE },
                1.0,
            );
        }

        // --- BOTTOM QUICK CHIPS ---
        let actions = [
            ("Tìm", GOOGLE_BLUE, PanelAction::Search),
            ("Loa", GOOGLE_GREEN, PanelAction::SoundSettings),
            ("TM", GOOGLE_YELLOW, PanelAction::TaskMgr),
            ("Khoá", GOOGLE_RED, PanelAction::LockPc),
        ];
        let bw = (w - 44.0) / 4.0;
        let by = h - 42.0;
        for (i, (lbl, col, act)) in actions.iter().enumerate() {
            let bx = 16.0 + i as f32 * (bw + 4.0);
            fill_rr(&mut pix, bx, by, bw, 28.0, 8.0, rgba(SURFACE_HIGH[0], SURFACE_HIGH[1], SURFACE_HIGH[2], 235));
            stroke_rr(&mut pix, bx + 0.5, by + 0.5, bw - 1.0, 27.0, 8.0, rgba(OUTLINE_VARIANT[0], OUTLINE_VARIANT[1], OUTLINE_VARIANT[2], 200));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, lbl, 11.5, bx, by + 14.0, bw, TextAlign::Center, *col, 1.0);
            self.btns.push((bx, by, bx + bw, by + 28.0, *act));
        }

        unsafe {
            let hdc_screen = GetDC(None);
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: PANEL_W as i32,
                    biHeight: -(PANEL_H as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            if let Ok(hbmp) = CreateDIBSection(hdc_mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(hdc_mem, hbmp);
                let dst = std::slice::from_raw_parts_mut(
                    bits as *mut u8,
                    (PANEL_W * PANEL_H * 4) as usize,
                );
                for (d, s) in dst.chunks_exact_mut(4).zip(pix.data().chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let size = SIZE {
                    cx: PANEL_W as i32,
                    cy: PANEL_H as i32,
                };
                let _ = UpdateLayeredWindow(
                    self.hwnd,
                    hdc_screen,
                    None,
                    Some(&size),
                    hdc_mem,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(hdc_mem, old);
                let _ = DeleteObject(hbmp);
            }
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(None, hdc_screen);
        }
    }
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut close = false;
            PANEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    let (vl, vt, vr, vb) = st.vol_rect;
                    if x >= vl && x <= vr && y >= vt && y <= vb {
                        st.dragging_vol = true;
                        st.apply_volume_from_x(x);
                        return;
                    }
                    if let Some((_, _, _, _, act)) = st
                        .btns
                        .iter()
                        .find(|(l, t, r, b, _)| x >= *l && x <= *r && y >= *t && y <= *b)
                        .copied()
                    {
                        match act {
                            PanelAction::ToggleMute => {
                                st.muted = qi_platform::audio_device::toggle_master_mute();
                                st.render();
                            }
                            PanelAction::WifiSettings => {
                                let _ = Command::new("explorer.exe").arg("ms-settings:network-wifi").spawn();
                                close = true;
                            }
                            PanelAction::BluetoothSettings => {
                                let _ = Command::new("explorer.exe").arg("ms-settings:bluetooth").spawn();
                                close = true;
                            }
                            PanelAction::Search => {
                                keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
                                keybd_event(b'S', 0, Default::default(), 0);
                                keybd_event(b'S', 0, KEYEVENTF_KEYUP, 0);
                                keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
                                close = true;
                            }
                            PanelAction::SoundSettings => {
                                let _ = Command::new("explorer.exe").arg("ms-settings:sound").spawn();
                                close = true;
                            }
                            PanelAction::TaskMgr => {
                                let _ = Command::new("taskmgr.exe").spawn();
                                close = true;
                            }
                            PanelAction::LockPc => {
                                let _ = Command::new("rundll32.exe")
                                    .args(["user32.dll,LockWorkStation"])
                                    .spawn();
                                close = true;
                            }
                        }
                    }
                }
            });
            if close {
                hide_quick_panel();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            PANEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if st.dragging_vol {
                        st.apply_volume_from_x(x);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            PANEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.dragging_vol = false;
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
