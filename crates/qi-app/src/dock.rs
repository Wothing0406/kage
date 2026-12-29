//! Integrated **Kage Liquid-Glass Dock** (inspired by `Z-n1ght/smooth-plus`).
//! Shows **real open Windows applications with extracted `HICON` bitmaps**, hover lift,
//! active foreground dot, floating tooltip, and live `HH:MM:SS` clock — inside the same
//! `Kage.exe` process (zero Electron, zero WebView2, zero TranslucentTB).
//!
//! Only displays when `TaskbarStyle::HiddenUseKageDock` is active so users never get
//! two stacked taskbars.

use qi_core::TaskbarStyle;
use qi_platform::taskbar::{self, TaskWindow};
use qi_render::text::{draw_text, FontPack, TextAlign};
use qi_render::theme::{
    rgba, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, ON_SURFACE, ON_SURFACE_VAR,
    PRIMARY_M3,
};
use std::cell::RefCell;
use std::process::Command;
use std::time::{Duration, Instant};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform,
};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, IDC_ARROW, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_LBUTTONDOWN,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const DOCK_W: u32 = 720;
const DOCK_H: u32 = 88; // extra top headroom for hover lift + floating tooltip
const MA_NOACTIVATE: isize = 3;

struct DockState {
    hwnd: HWND,
    fonts: FontPack,
    style: TaskbarStyle,
    hovered: bool,
    hover_idx: Option<usize>,
    hover_taskmgr: bool,
    visible: bool,
    reveal: f32, // 0.0 = bottom hairline rail, 1.0 = full floating liquid-glass dock
    windows: Vec<TaskWindow>,
    hit_boxes: Vec<(f32, f32, f32, f32, Option<isize>)>, // None = TaskMgr button
    last_win_scan: Instant,
    last_accent_apply: Instant,
    last_second: u32,
}

thread_local! {
    static DOCK: RefCell<Option<DockState>> = const { RefCell::new(None) };
}

pub fn init_dock(style: TaskbarStyle) {
    taskbar::apply_taskbar_style(style);
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return;
        };
        let cls = w!("KageLiquidDockCls");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(dock_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let x = (sw - DOCK_W as i32) / 2;
        let y = sh - DOCK_H as i32;

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            cls,
            w!("KageDock"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            DOCK_W as i32,
            DOCK_H as i32,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            DOCK_W as i32,
            DOCK_H as i32,
            SWP_NOACTIVATE,
        );
        let use_dock = style == TaskbarStyle::HiddenUseKageDock;
        if !use_dock {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }

        DOCK.with(|cell| {
            let mut st = DockState {
                hwnd,
                fonts: FontPack::load_windows_fonts(),
                style,
                hovered: false,
                hover_idx: None,
                hover_taskmgr: false,
                visible: use_dock,
                reveal: 0.0,
                windows: if use_dock {
                    taskbar::list_taskbar_windows(10)
                } else {
                    Vec::new()
                },
                hit_boxes: Vec::new(),
                last_win_scan: Instant::now(),
                last_accent_apply: Instant::now(),
                last_second: 99,
            };
            if use_dock {
                st.render();
            }
            *cell.borrow_mut() = Some(st);
        });
    }
}

pub fn set_taskbar_style(style: TaskbarStyle) {
    taskbar::apply_taskbar_style(style);
    DOCK.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            st.style = style;
            st.last_accent_apply = Instant::now();
            let use_dock = style == TaskbarStyle::HiddenUseKageDock;
            st.visible = use_dock;
            unsafe {
                let _ = ShowWindow(
                    st.hwnd,
                    if use_dock { SW_SHOWNOACTIVATE } else { SW_HIDE },
                );
            }
            if use_dock {
                st.windows = taskbar::list_taskbar_windows(10);
                st.last_win_scan = Instant::now();
                st.reveal = 1.0; // preview immediately when switching into Kage Dock mode
                st.render();
            }
        }
    });
}

pub fn shutdown_dock() {
    taskbar::restore_taskbar_if_hidden();
}

pub fn tick_dock(dt: f32, hide_fullscreen: bool) -> bool {
    let mut animating = false;
    DOCK.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            // Re-assert Clear/Blur/Hidden periodically because Explorer resets accent on Start menu / theme events.
            if st.last_accent_apply.elapsed() >= Duration::from_millis(1800) {
                taskbar::apply_taskbar_style(st.style);
                st.last_accent_apply = Instant::now();
            }

            if st.style != TaskbarStyle::HiddenUseKageDock {
                return;
            }
            let want_vis = !hide_fullscreen;
            if want_vis != st.visible {
                st.visible = want_vis;
                unsafe {
                    let _ = ShowWindow(
                        st.hwnd,
                        if want_vis { SW_SHOWNOACTIVATE } else { SW_HIDE },
                    );
                }
            }
            if !st.visible {
                return;
            }

            let target = if st.hovered { 1.0 } else { 0.0 };
            let speed = if st.hovered { 13.0 } else { 8.5 };
            let prev = st.reveal;
            st.reveal += (target - st.reveal) * (speed * dt).min(1.0);
            if (st.reveal - target).abs() < 0.004 {
                st.reveal = target;
            }
            let moving = (st.reveal - prev).abs() > 0.002;
            animating = moving || st.reveal > 0.04;

            let need_scan = st.reveal > 0.05 && st.last_win_scan.elapsed() >= Duration::from_millis(1200);
            if need_scan {
                st.windows = taskbar::list_taskbar_windows(10);
                st.last_win_scan = Instant::now();
            }
            let sec = chrono::Local::now().timestamp() as u32 % 60;
            let clock_tick = st.reveal > 0.05 && sec != st.last_second;
            if moving || need_scan || clock_tick {
                st.last_second = sec;
                st.render();
            }
        }
    });
    animating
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

impl DockState {
    fn render(&mut self) {
        self.hit_boxes.clear();
        let mut pix = Pixmap::new(DOCK_W, DOCK_H).unwrap();
        pix.fill(Color::TRANSPARENT);
        let w = DOCK_W as f32;
        let h = DOCK_H as f32;

        if self.reveal < 0.04 {
            // Sleek auto-hidden 4-color Google glass rail flush at bottom edge
            let rw = 160.0;
            let rx = (w - rw) * 0.5;
            let seg = rw / 4.0;
            for (i, c) in [GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_YELLOW, GOOGLE_RED]
                .iter()
                .enumerate()
            {
                fill_rr(
                    &mut pix,
                    rx + i as f32 * seg,
                    h - 3.0,
                    seg,
                    3.0,
                    1.0,
                    rgba(c[0], c[1], c[2], 215),
                );
            }
            present_pixmap(self.hwnd, &pix);
            return;
        }

        let slot = 46.0;
        let count = self.windows.len().max(1);
        let right_cluster_w = 134.0;
        let panel_w = (24.0 + count as f32 * slot + 16.0 + right_cluster_w).min(w - 16.0);
        let panel_h = 52.0;
        let px = (w - panel_w) * 0.5;
        let py = h - 6.0 - panel_h * self.reveal;

        // Soft outer glass glow/shadow
        fill_rr(
            &mut pix,
            px - 2.0,
            py + 2.0,
            panel_w + 4.0,
            panel_h + 2.0,
            19.0,
            rgba(0, 0, 0, (70.0 * self.reveal) as u8),
        );
        // Translucent liquid-glass obsidian body
        fill_rr(
            &mut pix,
            px,
            py,
            panel_w,
            panel_h,
            18.0,
            rgba(12, 16, 28, (206.0 * self.reveal) as u8),
        );
        // Bright liquid-glass specular border rim
        stroke_rr(
            &mut pix,
            px + 0.5,
            py + 0.5,
            panel_w - 1.0,
            panel_h - 1.0,
            18.0,
            rgba(180, 205, 255, (78.0 * self.reveal) as u8),
        );
        // Subtle inner top specular reflection strip
        fill_rr(
            &mut pix,
            px + 18.0,
            py + 1.5,
            panel_w - 36.0,
            1.5,
            1.0,
            rgba(255, 255, 255, (48.0 * self.reveal) as u8),
        );

        // Render REAL open Windows applications with extracted `HICON` RGBA bitmaps!
        let mut ix = px + 12.0;
        let mut tooltip: Option<(f32, &str)> = None;

        for (i, win) in self.windows.iter().enumerate() {
            let is_hov = self.hover_idx == Some(i);
            let lift = if is_hov { 6.0 } else { 0.0 };
            let icon_sz = if is_hov { 34.0 } else { 30.0 };
            let icx = ix + (slot - icon_sz) * 0.5;
            let icy = py + (panel_h - icon_sz) * 0.5 - 2.0 - lift;

            if is_hov {
                fill_rr(
                    &mut pix,
                    ix + 3.0,
                    py + 4.0 - lift * 0.5,
                    slot - 6.0,
                    panel_h - 12.0,
                    12.0,
                    rgba(255, 255, 255, (28.0 * self.reveal) as u8),
                );
                tooltip = Some((ix + slot * 0.5, win.title.as_str()));
            }

            if let Some((iw, ih, ref px_bytes)) = win.icon_rgba {
                if let Some(mut icon_pix) = Pixmap::new(iw, ih) {
                    let dst = icon_pix.data_mut();
                    let n = dst.len().min(px_bytes.len());
                    dst[..n].copy_from_slice(&px_bytes[..n]);
                    let op = if win.minimized { 0.65 } else { 1.0 } * self.reveal;
                    let paint = PixmapPaint {
                        opacity: op,
                        quality: FilterQuality::Bilinear,
                        ..Default::default()
                    };
                    let scale = icon_sz / iw as f32;
                    pix.draw_pixmap(
                        0,
                        0,
                        icon_pix.as_ref(),
                        &paint,
                        Transform::from_scale(scale, scale).post_translate(icx, icy),
                        None,
                    );
                }
            } else {
                // Fallback crisp initial badge if app provides no HICON
                let ch = win.title.chars().next().unwrap_or('?').to_string();
                fill_rr(&mut pix, icx, icy, icon_sz, icon_sz, 8.0, rgba(40, 50, 74, 220));
                draw_text(
                    &mut pix.as_mut(),
                    &self.fonts.ui_bold,
                    &ch,
                    15.0,
                    icx,
                    icy + icon_sz * 0.5,
                    icon_sz,
                    TextAlign::Center,
                    ON_SURFACE,
                    self.reveal,
                );
            }

            // Active foreground glow pill / running dot underneath icon
            let dot_w = if win.active { 14.0 } else { 5.0 };
            let dot_col = if win.active {
                GOOGLE_BLUE
            } else if win.minimized {
                [120, 132, 156]
            } else {
                [190, 205, 232]
            };
            fill_rr(
                &mut pix,
                ix + (slot - dot_w) * 0.5,
                py + panel_h - 6.0,
                dot_w,
                3.0,
                1.5,
                rgba(dot_col[0], dot_col[1], dot_col[2], (235.0 * self.reveal) as u8),
            );

            self.hit_boxes
                .push((ix, py - 8.0, ix + slot, py + panel_h, Some(win.hwnd)));
            ix += slot;
        }

        // Subtle divider before right-side cluster (Task Manager + Live Clock with seconds)
        let div_x = px + panel_w - right_cluster_w - 8.0;
        fill_rr(
            &mut pix,
            div_x,
            py + 12.0,
            1.0,
            panel_h - 24.0,
            0.0,
            rgba(120, 140, 180, (105.0 * self.reveal) as u8),
        );

        let tm_x = div_x + 10.0;
        let tm_y = py + 12.0;
        let tm_w = 34.0;
        let tm_h = 28.0;
        fill_rr(
            &mut pix,
            tm_x,
            tm_y,
            tm_w,
            tm_h,
            8.0,
            rgba(
                if self.hover_taskmgr { 50 } else { 26 },
                if self.hover_taskmgr { 62 } else { 32 },
                if self.hover_taskmgr { 88 } else { 48 },
                (215.0 * self.reveal) as u8,
            ),
        );
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_bold,
            "TM",
            11.0,
            tm_x,
            tm_y + tm_h * 0.5,
            tm_w,
            TextAlign::Center,
            if self.hover_taskmgr { ON_SURFACE } else { ON_SURFACE_VAR },
            self.reveal,
        );
        self.hit_boxes
            .push((tm_x, py, tm_x + tm_w, py + panel_h, None));

        let clock = chrono::Local::now().format("%H:%M:%S").to_string();
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            &clock,
            18.0,
            tm_x + tm_w + 6.0,
            py + panel_h * 0.5,
            px + panel_w - (tm_x + tm_w + 14.0),
            TextAlign::Center,
            PRIMARY_M3,
            self.reveal,
        );

        // Floating glass tooltip pill above the hovered app icon!
        if let Some((cx, title)) = tooltip {
            let short = if title.chars().count() > 26 {
                format!("{}...", title.chars().take(24).collect::<String>())
            } else {
                title.to_string()
            };
            let tip_w = (short.chars().count() as f32 * 6.8 + 20.0).clamp(72.0, 220.0);
            let tip_x = (cx - tip_w * 0.5).clamp(4.0, w - tip_w - 4.0);
            let tip_y = py - 24.0;
            fill_rr(
                &mut pix,
                tip_x,
                tip_y,
                tip_w,
                20.0,
                7.0,
                rgba(14, 18, 30, (238.0 * self.reveal) as u8),
            );
            stroke_rr(
                &mut pix,
                tip_x + 0.5,
                tip_y + 0.5,
                tip_w - 1.0,
                19.0,
                7.0,
                rgba(140, 175, 255, (100.0 * self.reveal) as u8),
            );
            draw_text(
                &mut pix.as_mut(),
                &self.fonts.ui_regular,
                &short,
                11.0,
                tip_x + 4.0,
                tip_y + 10.0,
                tip_w - 8.0,
                TextAlign::Center,
                ON_SURFACE,
                self.reveal,
            );
        }

        present_pixmap(self.hwnd, &pix);
    }

    fn handle_click(&self, x: f32, y: f32) {
        if let Some((_, _, _, _, target)) = self
            .hit_boxes
            .iter()
            .find(|(l, t, r, b, _)| x >= *l && x <= *r && y >= *t && y <= *b)
        {
            match target {
                Some(hwnd_raw) => taskbar::toggle_focus_window(*hwnd_raw),
                None => {
                    let _ = Command::new("taskmgr.exe").spawn();
                }
            }
        }
    }
}

fn present_pixmap(hwnd: HWND, pix: &Pixmap) {
    unsafe {
        let hdc_screen = GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: DOCK_W as i32,
                biHeight: -(DOCK_H as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(hdc_mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(None, hdc_screen);
            return;
        };
        let old = SelectObject(hdc_mem, hbmp);
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (DOCK_W * DOCK_H * 4) as usize);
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
            cx: DOCK_W as i32,
            cy: DOCK_H as i32,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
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
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);
    }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            DOCK.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if !st.hovered {
                        st.hovered = true;
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    let mut new_idx = None;
                    let mut new_tm = false;
                    for (idx, (l, t, r, b, target)) in st.hit_boxes.iter().enumerate() {
                        if x >= *l && x <= *r && y >= *t && y <= *b {
                            if target.is_some() {
                                new_idx = Some(idx);
                            } else {
                                new_tm = true;
                            }
                            break;
                        }
                    }
                    if new_idx != st.hover_idx || new_tm != st.hover_taskmgr {
                        st.hover_idx = new_idx;
                        st.hover_taskmgr = new_tm;
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            DOCK.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.hovered = false;
                    st.hover_idx = None;
                    st.hover_taskmgr = false;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            DOCK.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    st.handle_click(x, y);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
