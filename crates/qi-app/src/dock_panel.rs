//! Floating Liquid-Glass **Quick Calendar & System Panel** triggered from the right side of Kage Dock.
//! Zero extra process / zero WebView2 — pure `tiny-skia` over a Win32 layered window.

use chrono::{Datelike, Local, NaiveDate};
use qi_render::text::{draw_text, FontPack, TextAlign};
use qi_render::theme::{
    rgba, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, ON_SURFACE, ON_SURFACE_VAR,
    OUTLINE_VARIANT, PRIMARY_M3, SURFACE_HIGH,
};
use std::cell::RefCell;
use std::process::Command;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, IDC_ARROW, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_LBUTTONDOWN,
    WM_MOUSEACTIVATE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

const PANEL_W: u32 = 286;
const PANEL_H: u32 = 252;
const MA_NOACTIVATE: isize = 3;

#[derive(Clone, Copy)]
enum PanelAction {
    LockPc,
    TaskMgr,
    Bluetooth,
    Sound,
}

struct PanelState {
    hwnd: HWND,
    fonts: FontPack,
    open: bool,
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
                    st.render();
                    let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
                } else {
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
                unsafe {
                    let _ = ShowWindow(st.hwnd, SW_HIDE);
                }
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
    fn render(&mut self) {
        self.btns.clear();
        let mut pix = Pixmap::new(PANEL_W, PANEL_H).unwrap();
        pix.fill(Color::TRANSPARENT);
        let w = PANEL_W as f32;
        let h = PANEL_H as f32;

        // Frosted liquid-glass capsule body
        fill_rr(&mut pix, 2.0, 2.0, w - 4.0, h - 4.0, 18.0, rgba(14, 18, 30, 232));
        stroke_rr(
            &mut pix,
            2.5,
            2.5,
            w - 5.0,
            h - 5.0,
            18.0,
            rgba(185, 210, 255, 96),
        );
        fill_rr(&mut pix, 22.0, 3.5, w - 44.0, 1.5, 1.0, rgba(255, 255, 255, 65));

        let now = Local::now();
        let hdr = format!("Tháng {} · {}", now.month(), now.year());
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_bold,
            &hdr,
            14.0,
            18.0,
            22.0,
            160.0,
            TextAlign::Left,
            ON_SURFACE,
            1.0,
        );
        let clock = now.format("%H:%M:%S").to_string();
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            &clock,
            15.0,
            w - 110.0,
            22.0,
            92.0,
            TextAlign::Right,
            PRIMARY_M3,
            1.0,
        );

        // Weekday headers
        let days = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
        let cell_w = (w - 32.0) / 7.0;
        for (i, d) in days.iter().enumerate() {
            draw_text(
                &mut pix.as_mut(),
                &self.fonts.ui_bold,
                d,
                10.5,
                16.0 + i as f32 * cell_w,
                46.0,
                cell_w,
                TextAlign::Center,
                if i == 6 { GOOGLE_RED } else { ON_SURFACE_VAR },
                0.9,
            );
        }

        // Real calendar grid for current month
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
            let y = 58.0 + row * 24.0;
            let is_today = day == today;
            if is_today {
                fill_rr(
                    &mut pix,
                    x + 4.0,
                    y,
                    cell_w - 8.0,
                    20.0,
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
                y + 10.0,
                cell_w,
                TextAlign::Center,
                if is_today { [255, 255, 255] } else { ON_SURFACE },
                1.0,
            );
        }

        // Bottom 4 quick action chips (Bluetooth, Sound, TaskMgr, Lock)
        let actions = [
            ("BT", GOOGLE_BLUE, PanelAction::Bluetooth),
            ("Loa", GOOGLE_GREEN, PanelAction::Sound),
            ("TM", GOOGLE_YELLOW, PanelAction::TaskMgr),
            ("Khoá", GOOGLE_RED, PanelAction::LockPc),
        ];
        let bw = (w - 44.0) / 4.0;
        let by = h - 42.0;
        for (i, (lbl, col, act)) in actions.iter().enumerate() {
            let bx = 16.0 + i as f32 * (bw + 4.0);
            fill_rr(
                &mut pix,
                bx,
                by,
                bw,
                28.0,
                8.0,
                rgba(SURFACE_HIGH[0], SURFACE_HIGH[1], SURFACE_HIGH[2], 235),
            );
            stroke_rr(
                &mut pix,
                bx + 0.5,
                by + 0.5,
                bw - 1.0,
                27.0,
                8.0,
                rgba(OUTLINE_VARIANT[0], OUTLINE_VARIANT[1], OUTLINE_VARIANT[2], 200),
            );
            draw_text(
                &mut pix.as_mut(),
                &self.fonts.ui_bold,
                lbl,
                11.0,
                bx,
                by + 14.0,
                bw,
                TextAlign::Center,
                *col,
                1.0,
            );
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
            PANEL.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    if let Some((_, _, _, _, act)) = st
                        .btns
                        .iter()
                        .find(|(l, t, r, b, _)| x >= *l && x <= *r && y >= *t && y <= *b)
                    {
                        match *act {
                            PanelAction::Bluetooth => {
                                let _ = Command::new("explorer.exe")
                                    .arg("ms-settings:bluetooth")
                                    .spawn();
                            }
                            PanelAction::Sound => {
                                let _ = Command::new("explorer.exe")
                                    .arg("ms-settings:sound")
                                    .spawn();
                            }
                            PanelAction::TaskMgr => {
                                let _ = Command::new("taskmgr.exe").spawn();
                            }
                            PanelAction::LockPc => {
                                let _ = Command::new("rundll32.exe")
                                    .args(["user32.dll,LockWorkStation"])
                                    .spawn();
                            }
                        }
                    }
                }
            });
            hide_quick_panel();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
