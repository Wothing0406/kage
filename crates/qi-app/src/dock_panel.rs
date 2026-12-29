//! Floating Liquid-Glass **Control Center & Calendar Panel** (`396 × 476 px`, translucent glass).
//! - **Inline Wi-Fi picker:** click the Wi-Fi card to list & connect to nearby networks right inside Kage!
//! - **Live Bluetooth / iPhone ANCS** status card + Quick Settings (`Win+A` / Airplane mode)
//! - **Real interactive Windows Master Volume slider (0–100%) + Mute toggle** (`IAudioEndpointVolume`)
//! - **Real interactive Display Brightness slider (5–100%)** (`WmiMonitorBrightnessMethods`)
//! - **Full Month Calendar Grid + Live Clock (`HH:MM:SS`) + Battery %**
//! Zero extra process / zero WebView2 — pure `tiny-skia` over a Win32 layered window.

use chrono::{Datelike, Local, NaiveDate};
use qi_render::text::{draw_text, FontPack, TextAlign};
use qi_render::theme::{
    rgba, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, ON_SURFACE, ON_SURFACE_VAR,
    OUTLINE_VARIANT, PRIMARY_M3, SURFACE_HIGH,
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

const PANEL_W: u32 = 396;
const PANEL_H: u32 = 478;
const MA_NOACTIVATE: isize = 3;

#[derive(Clone)]
enum PanelAction {
    ToggleWifiList,
    ToggleBtList,
    ConnectWifi(String),
    BluetoothSettings,
    QuickSettingsWinA,
    ToggleMute,
    Search,
    TaskMgr,
    LockPc,
}

struct PanelState {
    hwnd: HWND,
    fonts: FontPack,
    open: bool,
    show_wifi_list: bool,
    show_bt_list: bool,
    wifi_networks: Vec<String>,
    bt_devices: Vec<(String, bool)>,
    dragging_vol: bool,
    dragging_bri: bool,
    vol_pct: u8,
    bri_pct: u8,
    muted: bool,
    wifi_ssid: Option<String>,
    last_refresh: Instant,
    vol_rect: (f32, f32, f32, f32),
    bri_rect: (f32, f32, f32, f32),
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
                    st.dragging_bri = false;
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
                st.dragging_bri = false;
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
            show_wifi_list: false,
            show_bt_list: false,
            wifi_networks: Vec::new(),
            bt_devices: Vec::new(),
            dragging_vol: false,
            dragging_bri: false,
            vol_pct: 50,
            bri_pct: 80,
            muted: false,
            wifi_ssid: None,
            last_refresh: Instant::now() - Duration::from_secs(10),
            vol_rect: (0.0, 0.0, 0.0, 0.0),
            bri_rect: (0.0, 0.0, 0.0, 0.0),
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

fn press_win_key(ch: u8) {
    unsafe {
        keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
        keybd_event(ch, 0, Default::default(), 0);
        keybd_event(ch, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

impl PanelState {
    fn refresh_live_state(&mut self) {
        let (v, m) = qi_platform::audio_device::get_master_volume();
        self.vol_pct = v;
        self.muted = m;
        if let Some(b) = qi_platform::taskbar::get_brightness() {
            self.bri_pct = b;
        }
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

    fn apply_brightness_from_x(&mut self, x: f32) {
        let (bl, _, br, _) = self.bri_rect;
        if br <= bl {
            return;
        }
        let pct = (((x - bl) / (br - bl)).clamp(0.05, 1.0) * 100.0).round() as u8;
        self.bri_pct = pct;
        qi_platform::taskbar::set_brightness(pct);
        self.render();
    }

    fn render(&mut self) {
        self.btns.clear();
        let mut pix = Pixmap::new(PANEL_W, PANEL_H).unwrap();
        pix.fill(Color::TRANSPARENT);
        let w = PANEL_W as f32;
        let h = PANEL_H as f32;

        // Translucent liquid-glass obsidian body (lets wallpaper breathe through!)
        fill_rr(&mut pix, 2.0, 2.0, w - 4.0, h - 4.0, 20.0, rgba(13, 17, 29, 208));
        stroke_rr(
            &mut pix,
            2.5,
            2.5,
            w - 5.0,
            h - 5.0,
            20.0,
            rgba(195, 220, 255, 108),
        );
        fill_rr(&mut pix, 26.0, 3.5, w - 52.0, 1.5, 1.0, rgba(255, 255, 255, 82));

        // --- ROW 1: Wi-Fi (inline network list!), Bluetooth/ANCS, Airplane/Win+A ---
        let gap = 8.0;
        let c3 = (w - 36.0 - gap * 2.0) / 3.0;
        let wifi_on = self.wifi_ssid.is_some();
        let wifi_sub = if self.show_wifi_list {
            "Đóng danh sách"
        } else {
            self.wifi_ssid.as_deref().unwrap_or("Chạm xem mạng")
        };
        fill_rr(&mut pix, 18.0, 18.0, c3, 52.0, 12.0, rgba(if wifi_on || self.show_wifi_list { 24 } else { 24 }, if wifi_on || self.show_wifi_list { 54 } else { 30 }, if wifi_on || self.show_wifi_list { 104 } else { 44 }, 215));
        stroke_rr(&mut pix, 18.5, 18.5, c3 - 1.0, 51.0, 12.0, rgba(if wifi_on { GOOGLE_BLUE[0] } else { OUTLINE_VARIANT[0] }, if wifi_on { GOOGLE_BLUE[1] } else { OUTLINE_VARIANT[1] }, if wifi_on { GOOGLE_BLUE[2] } else { OUTLINE_VARIANT[2] }, 225));
        draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Wi-Fi", 14.0, 28.0, 34.0, c3 - 16.0, TextAlign::Left, ON_SURFACE, 1.0);
        draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, wifi_sub, 11.2, 28.0, 54.0, c3 - 16.0, TextAlign::Left, PRIMARY_M3, 1.0);
        self.btns.push((18.0, 18.0, 18.0 + c3, 70.0, PanelAction::ToggleWifiList));

        let bx = 18.0 + c3 + gap;
        let ancs_on = qi_platform::ble_ancs::is_ancs_connected();
        let bt_sub = if self.show_bt_list {
            "Đóng DS"
        } else if ancs_on {
            "iPhone OK"
        } else {
            "Xem thiết bị"
        };
        fill_rr(&mut pix, bx, 18.0, c3, 52.0, 12.0, rgba(if ancs_on || self.show_bt_list { 20 } else { 24 }, if ancs_on || self.show_bt_list { 60 } else { 30 }, if ancs_on || self.show_bt_list { 42 } else { 44 }, 215));
        stroke_rr(&mut pix, bx + 0.5, 18.5, c3 - 1.0, 51.0, 12.0, rgba(if ancs_on { GOOGLE_GREEN[0] } else { OUTLINE_VARIANT[0] }, if ancs_on { GOOGLE_GREEN[1] } else { OUTLINE_VARIANT[1] }, if ancs_on { GOOGLE_GREEN[2] } else { OUTLINE_VARIANT[2] }, 225));
        draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Bluetooth", 14.0, bx + 10.0, 34.0, c3 - 16.0, TextAlign::Left, ON_SURFACE, 1.0);
        draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, bt_sub, 11.2, bx + 10.0, 54.0, c3 - 16.0, TextAlign::Left, if ancs_on { GOOGLE_GREEN } else { ON_SURFACE_VAR }, 1.0);
        self.btns.push((bx, 18.0, bx + c3, 70.0, PanelAction::ToggleBtList));

        let ax = bx + c3 + gap;
        fill_rr(&mut pix, ax, 18.0, c3, 52.0, 12.0, rgba(24, 30, 44, 215));
        stroke_rr(&mut pix, ax + 0.5, 18.5, c3 - 1.0, 51.0, 12.0, rgba(OUTLINE_VARIANT[0], OUTLINE_VARIANT[1], OUTLINE_VARIANT[2], 210));
        draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Máy bay", 13.5, ax + 10.0, 34.0, c3 - 16.0, TextAlign::Left, ON_SURFACE, 1.0);
        draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, "Win + A", 10.8, ax + 10.0, 54.0, c3 - 16.0, TextAlign::Left, GOOGLE_YELLOW, 1.0);
        self.btns.push((ax, 18.0, ax + c3, 70.0, PanelAction::QuickSettingsWinA));

        let mut content_y = 82.0;

        // Inline Wi-Fi networks OR inline Bluetooth devices right inside the panel!
        if self.show_wifi_list {
            fill_rr(&mut pix, 18.0, content_y, w - 36.0, 326.0, 12.0, rgba(16, 22, 36, 224));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Mạng Wi-Fi quanh đây:", 13.5, 30.0, content_y + 20.0, w - 60.0, TextAlign::Left, PRIMARY_M3, 1.0);
            if self.wifi_networks.is_empty() {
                draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, "Không tìm thấy mạng Wi-Fi nào", 13.5, 18.0, content_y + 130.0, w - 36.0, TextAlign::Center, ON_SURFACE_VAR, 1.0);
            } else {
                for (i, ssid) in self.wifi_networks.iter().take(6).enumerate() {
                    let ry = content_y + 40.0 + i as f32 * 40.0;
                    let is_cur = self.wifi_ssid.as_deref() == Some(ssid.as_str());
                    fill_rr(&mut pix, 26.0, ry, w - 52.0, 34.0, 9.0, rgba(if is_cur { 24 } else { 26 }, if is_cur { 58 } else { 32 }, if is_cur { 104 } else { 48 }, 235));
                    draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, ssid, 13.5, 38.0, ry + 17.0, w - 130.0, TextAlign::Left, if is_cur { [255, 255, 255] } else { ON_SURFACE }, 1.0);
                    draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, if is_cur { "Đã nối" } else { "Kết nối" }, 11.8, w - 108.0, ry + 17.0, 74.0, TextAlign::Right, if is_cur { GOOGLE_GREEN } else { PRIMARY_M3 }, 1.0);
                    self.btns.push((26.0, ry, w - 26.0, ry + 34.0, PanelAction::ConnectWifi(ssid.clone())));
                }
            }
        } else if self.show_bt_list {
            fill_rr(&mut pix, 18.0, content_y, w - 36.0, 326.0, 12.0, rgba(16, 22, 36, 224));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Thiết bị Bluetooth đã ghép đôi:", 13.5, 30.0, content_y + 20.0, w - 60.0, TextAlign::Left, GOOGLE_GREEN, 1.0);
            if self.bt_devices.is_empty() {
                draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, "Chưa thấy thiết bị Bluetooth nào", 13.5, 18.0, content_y + 130.0, w - 36.0, TextAlign::Center, ON_SURFACE_VAR, 1.0);
            } else {
                for (i, (name, connected)) in self.bt_devices.iter().take(6).enumerate() {
                    let ry = content_y + 40.0 + i as f32 * 40.0;
                    fill_rr(&mut pix, 26.0, ry, w - 52.0, 34.0, 9.0, rgba(if *connected { 20 } else { 26 }, if *connected { 56 } else { 32 }, if *connected { 40 } else { 48 }, 235));
                    draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, name, 13.5, 38.0, ry + 17.0, w - 134.0, TextAlign::Left, if *connected { [255, 255, 255] } else { ON_SURFACE }, 1.0);
                    draw_text(&mut pix.as_mut(), &self.fonts.ui_regular, if *connected { "Đã nối" } else { "Ngắt" }, 11.8, w - 108.0, ry + 17.0, 74.0, TextAlign::Right, if *connected { GOOGLE_GREEN } else { ON_SURFACE_VAR }, 1.0);
                    self.btns.push((26.0, ry, w - 26.0, ry + 34.0, PanelAction::BluetoothSettings));
                }
            }
            let bt_btn_y = content_y + 286.0;
            fill_rr(&mut pix, 26.0, bt_btn_y, w - 52.0, 30.0, 8.0, rgba(SURFACE_HIGH[0], SURFACE_HIGH[1], SURFACE_HIGH[2], 235));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "Quản lý ghép đôi Bluetooth (Windows)", 12.0, 26.0, bt_btn_y + 15.0, w - 52.0, TextAlign::Center, PRIMARY_M3, 1.0);
            self.btns.push((26.0, bt_btn_y, w - 26.0, bt_btn_y + 30.0, PanelAction::BluetoothSettings));
        } else {
            // --- VOLUME SLIDER ---
            fill_rr(&mut pix, 18.0, content_y, w - 36.0, 48.0, 12.0, rgba(22, 28, 42, 215));
            fill_rr(&mut pix, 26.0, content_y + 9.0, 50.0, 30.0, 8.0, rgba(if self.muted { 78 } else { 24 }, if self.muted { 24 } else { 46 }, if self.muted { 28 } else { 84 }, 235));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, if self.muted { "TẮT" } else { "LOA" }, 11.5, 26.0, content_y + 24.0, 50.0, TextAlign::Center, if self.muted { GOOGLE_RED } else { PRIMARY_M3 }, 1.0);
            self.btns.push((26.0, content_y + 9.0, 76.0, content_y + 39.0, PanelAction::ToggleMute));

            let vl = 86.0;
            let vr = w - 72.0;
            let tw = vr - vl;
            let vy = content_y + 20.0;
            self.vol_rect = (vl, vy - 12.0, vr, vy + 20.0);
            fill_rr(&mut pix, vl, vy, tw, 8.0, 4.0, rgba(44, 52, 74, 240));
            let fw = (tw * (self.vol_pct as f32 / 100.0)).max(6.0);
            let vc = if self.muted { GOOGLE_RED } else { GOOGLE_BLUE };
            fill_rr(&mut pix, vl, vy, fw, 8.0, 4.0, rgba(vc[0], vc[1], vc[2], 245));
            fill_rr(&mut pix, vl + fw - 7.0, vy - 4.0, 14.0, 16.0, 7.0, rgba(255, 255, 255, 250));
            draw_text(&mut pix.as_mut(), &self.fonts.mono, &format!("{}%", self.vol_pct), 14.0, vr + 4.0, content_y + 24.0, 48.0, TextAlign::Right, ON_SURFACE, 1.0);
            content_y += 56.0;

            // --- SCREEN BRIGHTNESS SLIDER ---
            fill_rr(&mut pix, 18.0, content_y, w - 36.0, 48.0, 12.0, rgba(22, 28, 42, 215));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, "SÁNG", 11.5, 26.0, content_y + 24.0, 50.0, TextAlign::Center, GOOGLE_YELLOW, 1.0);
            let by = content_y + 20.0;
            self.bri_rect = (vl, by - 12.0, vr, by + 20.0);
            fill_rr(&mut pix, vl, by, tw, 8.0, 4.0, rgba(44, 52, 74, 240));
            let bw = (tw * (self.bri_pct as f32 / 100.0)).max(6.0);
            fill_rr(&mut pix, vl, by, bw, 8.0, 4.0, rgba(GOOGLE_YELLOW[0], GOOGLE_YELLOW[1], GOOGLE_YELLOW[2], 245));
            fill_rr(&mut pix, vl + bw - 7.0, by - 4.0, 14.0, 16.0, 7.0, rgba(255, 255, 255, 250));
            draw_text(&mut pix.as_mut(), &self.fonts.mono, &format!("{}%", self.bri_pct), 14.0, vr + 4.0, content_y + 24.0, 48.0, TextAlign::Right, ON_SURFACE, 1.0);
            content_y += 60.0;

            // --- CLOCK, BATTERY & FULL MONTH CALENDAR ---
            let now = Local::now();
            let bat_txt = qi_platform::taskbar::read_battery_status()
                .map(|(p, c)| if c { format!("Sạc {p}%") } else { format!("Pin {p}%") })
                .unwrap_or_default();
            let hdr = format!("Tháng {} · {}", now.month(), now.year());
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, &hdr, 16.0, 20.0, content_y + 12.0, 160.0, TextAlign::Left, ON_SURFACE, 1.0);
            let right_info = if bat_txt.is_empty() {
                now.format("%H:%M:%S").to_string()
            } else {
                format!("{} · {}", bat_txt, now.format("%H:%M:%S"))
            };
            draw_text(&mut pix.as_mut(), &self.fonts.mono, &right_info, 15.0, w - 186.0, content_y + 12.0, 166.0, TextAlign::Right, PRIMARY_M3, 1.0);
            content_y += 34.0;

            let days = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
            let cell_w = (w - 36.0) / 7.0;
            for (i, d) in days.iter().enumerate() {
                draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, d, 11.5, 18.0 + i as f32 * cell_w, content_y, cell_w, TextAlign::Center, if i == 6 { GOOGLE_RED } else { ON_SURFACE_VAR }, 0.95);
            }
            content_y += 14.0;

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
                let x = 18.0 + col * cell_w;
                let y = content_y + row * 30.0;
                let is_today = day == today;
                if is_today {
                    fill_rr(&mut pix, x + 6.0, y, cell_w - 12.0, 26.0, 8.0, rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], 240));
                }
                draw_text(&mut pix.as_mut(), &self.fonts.mono, &day.to_string(), 14.0, x, y + 13.0, cell_w, TextAlign::Center, if is_today { [255, 255, 255] } else { ON_SURFACE }, 1.0);
            }
        }

        // --- BOTTOM QUICK CHIPS ---
        let actions = [
            ("Tìm app", GOOGLE_BLUE, PanelAction::Search),
            ("Task Mgr", GOOGLE_YELLOW, PanelAction::TaskMgr),
            ("Khoá máy", GOOGLE_RED, PanelAction::LockPc),
        ];
        let bw = (w - 48.0) / 3.0;
        let by = h - 48.0;
        for (i, (lbl, col, act)) in actions.iter().enumerate() {
            let bx = 18.0 + i as f32 * (bw + 6.0);
            fill_rr(&mut pix, bx, by, bw, 32.0, 9.0, rgba(SURFACE_HIGH[0], SURFACE_HIGH[1], SURFACE_HIGH[2], 220));
            stroke_rr(&mut pix, bx + 0.5, by + 0.5, bw - 1.0, 31.0, 9.0, rgba(OUTLINE_VARIANT[0], OUTLINE_VARIANT[1], OUTLINE_VARIANT[2], 200));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, lbl, 12.5, bx, by + 16.0, bw, TextAlign::Center, *col, 1.0);
            self.btns.push((bx, by, bx + bw, by + 32.0, act.clone()));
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
                    if !st.show_wifi_list && !st.show_bt_list {
                        let (vl, vt, vr, vb) = st.vol_rect;
                        if x >= vl && x <= vr && y >= vt && y <= vb {
                            st.dragging_vol = true;
                            st.apply_volume_from_x(x);
                            return;
                        }
                        let (bl, bt, br, bb) = st.bri_rect;
                        if x >= bl && x <= br && y >= bt && y <= bb {
                            st.dragging_bri = true;
                            st.apply_brightness_from_x(x);
                            return;
                        }
                    }
                    let hit = st
                        .btns
                        .iter()
                        .find(|(l, t, r, b, _)| x >= *l && x <= *r && y >= *t && y <= *b)
                        .map(|(_, _, _, _, a)| a.clone());
                    if let Some(act) = hit {
                        match act {
                            PanelAction::ToggleWifiList => {
                                st.show_wifi_list = !st.show_wifi_list;
                                if st.show_wifi_list {
                                    st.show_bt_list = false;
                                    st.wifi_networks = qi_platform::taskbar::list_wifi_networks();
                                }
                                st.render();
                            }
                            PanelAction::ToggleBtList => {
                                st.show_bt_list = !st.show_bt_list;
                                if st.show_bt_list {
                                    st.show_wifi_list = false;
                                    st.bt_devices = qi_platform::taskbar::list_bt_devices_quick();
                                }
                                st.render();
                            }
                            PanelAction::ConnectWifi(ssid) => {
                                let _ = qi_platform::taskbar::connect_wifi(&ssid);
                                st.wifi_ssid = Some(ssid);
                                st.show_wifi_list = false;
                                st.render();
                            }
                            PanelAction::ToggleMute => {
                                st.muted = qi_platform::audio_device::toggle_master_mute();
                                st.render();
                            }
                            PanelAction::QuickSettingsWinA => {
                                press_win_key(b'A');
                                close = true;
                            }
                            PanelAction::BluetoothSettings => {
                                let _ = Command::new("explorer.exe").arg("ms-settings:bluetooth").spawn();
                                close = true;
                            }
                            PanelAction::Search => {
                                press_win_key(b'S');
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
                    } else if st.dragging_bri {
                        st.apply_brightness_from_x(x);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            PANEL.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.dragging_vol = false;
                    st.dragging_bri = false;
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
