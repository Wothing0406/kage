//! Integrated **Kage macOS Liquid-Glass Dock** (inspired by macOS Sequoia & `Z-n1ght/smooth-plus`).
//! - **Pinned apps** persisted in `%AppData%\KageIsland\config.json` (`dock_pinned_exes`),
//!   merged cleanly with **live open Windows apps** (`48x48 HICON` bitmaps).
//! - **Right-click any Dock icon** to Pin / Unpin instantly.
//! - True **60 FPS Gaussian fisheye magnification wave** + floating glass tooltip.
//! - **Click Clock/Date** to open the floating **Quick Calendar & System Panel** (`dock_panel.rs`).
//! - Only displays when `TaskbarStyle::HiddenUseKageDock` is active (never stacks over Explorer).

use qi_core::{AppConfig, TaskbarStyle};
use qi_platform::taskbar::{self, TaskWindow};
use qi_render::text::{draw_text, FontPack, TextAlign};
use qi_render::theme::{
    rgba, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, ON_SURFACE, ON_SURFACE_VAR,
    PRIMARY_M3,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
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
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, TrackMouseEvent, KEYEVENTF_KEYUP, TME_LEAVE, TRACKMOUSEEVENT, VK_LWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, IDC_ARROW, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_LBUTTONDOWN,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONDOWN, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const DOCK_W: u32 = 1120;
const DOCK_H: u32 = 126;
const MA_NOACTIVATE: isize = 3;

#[derive(Clone)]
struct DockEntry {
    exe: String,
    label: String,
    hwnd: Option<isize>,
    pinned: bool,
    active: bool,
    minimized: bool,
    icon_rgba: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Clone)]
enum DockTarget {
    Start,
    Search,
    Entry(usize),
    TaskMgr,
    ClockPanel,
}

struct DockState {
    hwnd: HWND,
    fonts: FontPack,
    style: TaskbarStyle,
    hovered: bool,
    cursor_x: Option<f32>,
    hover_idx: Option<usize>,
    hover_special: Option<u8>, // 0=Start, 1=Search, 2=TM, 3=Clock
    visible: bool,
    reveal: f32,
    pinned_exes: Vec<String>,
    exe_icon_cache: HashMap<String, Option<(u32, u32, Vec<u8>)>>,
    entries: Vec<DockEntry>,
    scales: Vec<f32>,
    hit_boxes: Vec<(f32, f32, f32, f32, DockTarget)>,
    toast_msg: Option<(String, Instant)>,
    last_win_scan: Instant,
    last_accent_apply: Instant,
    last_second: u32,
}

thread_local! {
    static DOCK: RefCell<Option<DockState>> = const { RefCell::new(None) };
}

fn exe_display_name(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "App".into())
}

fn merge_entries(
    pinned_exes: &[String],
    open_wins: Vec<TaskWindow>,
    icon_cache: &mut HashMap<String, Option<(u32, u32, Vec<u8>)>>,
) -> Vec<DockEntry> {
    let mut out = Vec::new();
    let mut used_hwnds = Vec::new();

    // 1. Pinned apps first (preserving user order)
    for pexe in pinned_exes {
        let plow = pexe.to_lowercase();
        let matched = open_wins
            .iter()
            .find(|w| w.exe.to_lowercase() == plow && !used_hwnds.contains(&w.hwnd));
        if let Some(w) = matched {
            used_hwnds.push(w.hwnd);
            out.push(DockEntry {
                exe: if w.exe.is_empty() { pexe.clone() } else { w.exe.clone() },
                label: w.title.clone(),
                hwnd: Some(w.hwnd),
                pinned: true,
                active: w.active,
                minimized: w.minimized,
                icon_rgba: w.icon_rgba.clone(),
            });
        } else {
            let icon = icon_cache
                .entry(plow)
                .or_insert_with(|| taskbar::icon_for_exe(pexe, 48))
                .clone();
            out.push(DockEntry {
                exe: pexe.clone(),
                label: exe_display_name(pexe),
                hwnd: None,
                pinned: true,
                active: false,
                minimized: false,
                icon_rgba: icon,
            });
        }
    }

    // 2. Remaining unpinned open windows
    for w in open_wins {
        if used_hwnds.contains(&w.hwnd) {
            continue;
        }
        out.push(DockEntry {
            exe: w.exe,
            label: w.title,
            hwnd: Some(w.hwnd),
            pinned: false,
            active: w.active,
            minimized: w.minimized,
            icon_rgba: w.icon_rgba,
        });
    }

    out.truncate(14);
    out
}

pub fn init_dock(style: TaskbarStyle) {
    taskbar::apply_taskbar_style(style);
    let cfg = AppConfig::load();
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
            let mut icon_cache = HashMap::new();
            let entries = if use_dock {
                merge_entries(
                    &cfg.dock_pinned_exes,
                    taskbar::list_taskbar_windows(12),
                    &mut icon_cache,
                )
            } else {
                Vec::new()
            };
            let scales = vec![1.0; entries.len()];
            let mut st = DockState {
                hwnd,
                fonts: FontPack::load_windows_fonts(),
                style,
                hovered: false,
                cursor_x: None,
                hover_idx: None,
                hover_special: None,
                visible: use_dock,
                reveal: 0.0,
                pinned_exes: cfg.dock_pinned_exes,
                exe_icon_cache: icon_cache,
                entries,
                scales,
                hit_boxes: Vec::new(),
                toast_msg: None,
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
    if style != TaskbarStyle::HiddenUseKageDock {
        crate::dock_panel::hide_quick_panel();
    }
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
                st.entries = merge_entries(
                    &st.pinned_exes,
                    taskbar::list_taskbar_windows(12),
                    &mut st.exe_icon_cache,
                );
                st.scales = vec![1.0; st.entries.len()];
                st.last_win_scan = Instant::now();
                st.reveal = 1.0;
                st.render();
            }
        }
    });
}

pub fn shutdown_dock() {
    crate::dock_panel::hide_quick_panel();
    taskbar::restore_taskbar_if_hidden();
}

pub fn tick_dock(dt: f32, hide_fullscreen: bool) -> bool {
    let mut animating = false;
    DOCK.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            if st.last_accent_apply.elapsed() >= Duration::from_millis(1600) {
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
            let speed = if st.hovered { 14.0 } else { 9.0 };
            let prev = st.reveal;
            st.reveal += (target - st.reveal) * (speed * dt).min(1.0);
            if (st.reveal - target).abs() < 0.004 {
                st.reveal = target;
            }
            let mut dirty = (st.reveal - prev).abs() > 0.002;

            if let Some((_, at)) = &st.toast_msg {
                if at.elapsed() > Duration::from_millis(1400) {
                    st.toast_msg = None;
                    dirty = true;
                }
            }

            let need_scan =
                st.reveal > 0.05 && st.last_win_scan.elapsed() >= Duration::from_millis(1200);
            if need_scan {
                st.entries = merge_entries(
                    &st.pinned_exes,
                    taskbar::list_taskbar_windows(12),
                    &mut st.exe_icon_cache,
                );
                st.scales.resize(st.entries.len(), 1.0);
                st.last_win_scan = Instant::now();
                dirty = true;
            }

            let base_slot = 54.0;
            let count = st.entries.len().max(1);
            let left_w = 166.0;
            let right_w = 168.0;
            let panel_w =
                (left_w + count as f32 * base_slot + right_w + 18.0).min(DOCK_W as f32 - 20.0);
            let px = (DOCK_W as f32 - panel_w) * 0.5;
            let icons_start = px + left_w;

            let mut scale_moving = false;
            for (i, s) in st.scales.iter_mut().enumerate() {
                let target_s = if st.hovered {
                    if let Some(cx) = st.cursor_x {
                        let ic_center = icons_start + i as f32 * base_slot + base_slot * 0.5;
                        let dist = (cx - ic_center).abs();
                        1.0 + 0.56 * (-(dist * dist) / (58.0 * 58.0)).exp()
                    } else {
                        1.0
                    }
                } else {
                    1.0
                };
                let diff = target_s - *s;
                if diff.abs() > 0.004 {
                    *s += diff * (18.0 * dt).min(1.0);
                    scale_moving = true;
                } else {
                    *s = target_s;
                }
            }
            if scale_moving {
                dirty = true;
            }

            let sec = chrono::Local::now().timestamp() as u32 % 60;
            if st.reveal > 0.05 && sec != st.last_second {
                st.last_second = sec;
                dirty = true;
            }

            animating = dirty || scale_moving || (st.hovered && st.reveal > 0.04);
            if dirty {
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

fn press_win_key(with_s: bool) {
    unsafe {
        keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
        if with_s {
            keybd_event(b'S', 0, Default::default(), 0);
            keybd_event(b'S', 0, KEYEVENTF_KEYUP, 0);
        }
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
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
                    rgba(c[0], c[1], c[2], 220),
                );
            }
            present_pixmap(self.hwnd, &pix);
            return;
        }

        let base_slot = 54.0;
        let count = self.entries.len().max(1);
        let left_w = 166.0;
        let right_w = 168.0;
        let panel_w = (left_w + count as f32 * base_slot + right_w + 22.0).min(w - 20.0);
        let panel_h = 64.0;
        let px = (w - panel_w) * 0.5;
        let py = h - 8.0 - panel_h * self.reveal;

        fill_rr(
            &mut pix,
            px - 3.0,
            py + 3.0,
            panel_w + 6.0,
            panel_h + 2.0,
            21.0,
            rgba(0, 0, 0, (90.0 * self.reveal) as u8),
        );
        fill_rr(
            &mut pix,
            px,
            py,
            panel_w,
            panel_h,
            20.0,
            rgba(14, 18, 30, (202.0 * self.reveal) as u8),
        );
        stroke_rr(
            &mut pix,
            px + 0.5,
            py + 0.5,
            panel_w - 1.0,
            panel_h - 1.0,
            20.0,
            rgba(195, 218, 255, (92.0 * self.reveal) as u8),
        );
        fill_rr(
            &mut pix,
            px + 20.0,
            py + 1.5,
            panel_w - 40.0,
            1.5,
            1.0,
            rgba(255, 255, 255, (68.0 * self.reveal) as u8),
        );

        // LEFT: Start + Search + divider
        let sx = px + 14.0;
        let sy = py + 13.0;
        let start_hov = self.hover_special == Some(0);
        fill_rr(
            &mut pix,
            sx,
            sy,
            38.0,
            38.0,
            11.0,
            rgba(
                if start_hov { 60 } else { 30 },
                if start_hov { 80 } else { 38 },
                if start_hov { 120 } else { 58 },
                (195.0 * self.reveal) as u8,
            ),
        );
        let sq = 7.5;
        let sp = 2.5;
        let cols = [GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_YELLOW, GOOGLE_RED];
        for r in 0..2 {
            for c in 0..2 {
                let col = cols[r * 2 + c];
                fill_rr(
                    &mut pix,
                    sx + 10.0 + c as f32 * (sq + sp),
                    sy + 10.0 + r as f32 * (sq + sp),
                    sq,
                    sq,
                    1.8,
                    rgba(col[0], col[1], col[2], (245.0 * self.reveal) as u8),
                );
            }
        }
        self.hit_boxes
            .push((sx, py, sx + 38.0, py + panel_h, DockTarget::Start));

        let qx = sx + 44.0;
        let qw = 100.0;
        let srch_hov = self.hover_special == Some(1);
        fill_rr(
            &mut pix,
            qx,
            sy,
            qw,
            38.0,
            12.0,
            rgba(
                if srch_hov { 46 } else { 26 },
                if srch_hov { 60 } else { 32 },
                if srch_hov { 88 } else { 48 },
                (195.0 * self.reveal) as u8,
            ),
        );
        stroke_rr(
            &mut pix,
            qx + 0.5,
            sy + 0.5,
            qw - 1.0,
            37.0,
            12.0,
            rgba(160, 185, 230, if srch_hov { 145 } else { 70 }),
        );
        stroke_rr(
            &mut pix,
            qx + 12.0,
            sy + 13.0,
            10.0,
            10.0,
            5.0,
            rgba(ON_SURFACE_VAR[0], ON_SURFACE_VAR[1], ON_SURFACE_VAR[2], (235.0 * self.reveal) as u8),
        );
        fill_rr(
            &mut pix,
            qx + 21.0,
            sy + 22.0,
            5.5,
            2.0,
            1.0,
            rgba(ON_SURFACE_VAR[0], ON_SURFACE_VAR[1], ON_SURFACE_VAR[2], (235.0 * self.reveal) as u8),
        );
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_regular,
            "Tìm app...",
            13.0,
            qx + 31.0,
            sy + 19.0,
            qw - 36.0,
            TextAlign::Left,
            if srch_hov { ON_SURFACE } else { ON_SURFACE_VAR },
            self.reveal,
        );
        self.hit_boxes
            .push((qx, py, qx + qw, py + panel_h, DockTarget::Search));

        fill_rr(
            &mut pix,
            px + left_w - 8.0,
            py + 12.0,
            1.0,
            panel_h - 24.0,
            0.0,
            rgba(140, 165, 210, (105.0 * self.reveal) as u8),
        );

        // CENTER: Pinned apps + separator + Unpinned open windows (macOS fisheye magnification!)
        let mut ix = px + left_w;
        let mut tooltip: Option<(f32, f32, String)> = None;
        let mut drew_pin_sep = false;

        for (i, entry) in self.entries.iter().enumerate() {
            if !entry.pinned && !drew_pin_sep && i > 0 {
                fill_rr(
                    &mut pix,
                    ix - 1.0,
                    py + 14.0,
                    1.0,
                    panel_h - 28.0,
                    0.0,
                    rgba(140, 165, 210, (85.0 * self.reveal) as u8),
                );
                drew_pin_sep = true;
            }

            let scale_f = *self.scales.get(i).unwrap_or(&1.0);
            let icon_sz = (36.0 * scale_f).min(56.0);
            let lift = (scale_f - 1.0) * 28.0;
            let icx = ix + (base_slot - icon_sz) * 0.5;
            let icy = py + (panel_h - icon_sz) * 0.5 - 2.0 - lift;

            if self.hover_idx == Some(i) {
                let tag = if entry.pinned { " (chuột phải bỏ ghim)" } else { " (chuột phải ghim)" };
                let base_lbl = if entry.label.chars().count() > 22 {
                    format!("{}...", entry.label.chars().take(20).collect::<String>())
                } else {
                    entry.label.clone()
                };
                tooltip = Some((ix + base_slot * 0.5, icy - 6.0, format!("{base_lbl}{tag}")));
            }

            if let Some((iw, ih, ref px_bytes)) = entry.icon_rgba {
                if let Some(mut icon_pix) = Pixmap::new(iw, ih) {
                    let dst = icon_pix.data_mut();
                    let n = dst.len().min(px_bytes.len());
                    dst[..n].copy_from_slice(&px_bytes[..n]);
                    let op = if entry.hwnd.is_none() {
                        0.82
                    } else if entry.minimized {
                        0.65
                    } else {
                        1.0
                    } * self.reveal;
                    let paint = PixmapPaint {
                        opacity: op,
                        quality: FilterQuality::Bilinear,
                        ..Default::default()
                    };
                    let sc = icon_sz / iw as f32;
                    pix.draw_pixmap(
                        0,
                        0,
                        icon_pix.as_ref(),
                        &paint,
                        Transform::from_scale(sc, sc).post_translate(icx, icy),
                        None,
                    );
                }
            } else {
                let ch = entry.label.chars().next().unwrap_or('?').to_string();
                fill_rr(&mut pix, icx, icy, icon_sz, icon_sz, 9.0, rgba(42, 52, 78, 225));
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

            // Running / active indicator dot (hidden when pinned app is closed)
            if entry.hwnd.is_some() {
                let dot_w = if entry.active { 14.0 } else { 5.0 };
                let dot_col = if entry.active {
                    GOOGLE_BLUE
                } else if entry.minimized {
                    [120, 134, 158]
                } else {
                    [210, 224, 248]
                };
                fill_rr(
                    &mut pix,
                    ix + (base_slot - dot_w) * 0.5,
                    py + panel_h - 6.0,
                    dot_w,
                    3.0,
                    1.5,
                    rgba(dot_col[0], dot_col[1], dot_col[2], (240.0 * self.reveal) as u8),
                );
            }

            self.hit_boxes.push((
                ix,
                py - 18.0,
                ix + base_slot,
                py + panel_h,
                DockTarget::Entry(i),
            ));
            ix += base_slot;
        }

        // RIGHT: Divider + TM + Clickable Clock/Date (opens Quick Calendar & System Side-Panel!)
        let div_x = px + panel_w - right_w - 6.0;
        fill_rr(
            &mut pix,
            div_x,
            py + 12.0,
            1.0,
            panel_h - 24.0,
            0.0,
            rgba(140, 165, 210, (105.0 * self.reveal) as u8),
        );

        let tm_x = div_x + 10.0;
        let tm_y = py + 12.0;
        let tm_hov = self.hover_special == Some(2);
        fill_rr(
            &mut pix,
            tm_x,
            tm_y,
            34.0,
            30.0,
            8.0,
            rgba(
                if tm_hov { 58 } else { 28 },
                if tm_hov { 74 } else { 36 },
                if tm_hov { 108 } else { 54 },
                (205.0 * self.reveal) as u8,
            ),
        );
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.ui_bold,
            "TM",
            11.0,
            tm_x,
            tm_y + 15.0,
            34.0,
            TextAlign::Center,
            if tm_hov { ON_SURFACE } else { ON_SURFACE_VAR },
            self.reveal,
        );
        self.hit_boxes
            .push((tm_x, py, tm_x + 34.0, py + panel_h, DockTarget::TaskMgr));

        let cx = tm_x + 40.0;
        let cw = px + panel_w - cx - 12.0;
        let clk_hov = self.hover_special == Some(3);
        if clk_hov {
            fill_rr(
                &mut pix,
                cx - 2.0,
                py + 7.0,
                cw + 4.0,
                panel_h - 14.0,
                10.0,
                rgba(255, 255, 255, (22.0 * self.reveal) as u8),
            );
        }
        let now = chrono::Local::now();
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            &now.format("%H:%M:%S").to_string(),
            16.0,
            cx,
            py + 19.0,
            cw,
            TextAlign::Center,
            PRIMARY_M3,
            self.reveal,
        );
        draw_text(
            &mut pix.as_mut(),
            &self.fonts.mono,
            &now.format("%d/%m/%Y").to_string(),
            10.5,
            cx,
            py + 37.0,
            cw,
            TextAlign::Center,
            ON_SURFACE_VAR,
            self.reveal,
        );
        self.hit_boxes
            .push((cx - 2.0, py, px + panel_w, py + panel_h, DockTarget::ClockPanel));

        // Floating tooltip (or pin/unpin feedback toast)
        if let Some((msg, _)) = &self.toast_msg {
            let tip_w = (msg.chars().count() as f32 * 7.2 + 24.0).clamp(110.0, 260.0);
            let tip_x = (w - tip_w) * 0.5;
            let tip_y = (py - 26.0).max(2.0);
            fill_rr(&mut pix, tip_x, tip_y, tip_w, 22.0, 8.0, rgba(20, 44, 84, 240));
            stroke_rr(&mut pix, tip_x + 0.5, tip_y + 0.5, tip_w - 1.0, 21.0, 8.0, rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], 220));
            draw_text(&mut pix.as_mut(), &self.fonts.ui_bold, msg, 11.2, tip_x, tip_y + 11.0, tip_w, TextAlign::Center, ON_SURFACE, 1.0);
        } else if let Some((tx, top_y, text)) = tooltip {
            let tip_w = (text.chars().count() as f32 * 6.3 + 22.0).clamp(100.0, 320.0);
            let tip_x = (tx - tip_w * 0.5).clamp(4.0, w - tip_w - 4.0);
            let tip_y = (top_y - 20.0).max(2.0);
            fill_rr(
                &mut pix,
                tip_x,
                tip_y,
                tip_w,
                20.0,
                7.0,
                rgba(14, 18, 30, (240.0 * self.reveal) as u8),
            );
            stroke_rr(
                &mut pix,
                tip_x + 0.5,
                tip_y + 0.5,
                tip_w - 1.0,
                19.0,
                7.0,
                rgba(155, 188, 255, (115.0 * self.reveal) as u8),
            );
            draw_text(
                &mut pix.as_mut(),
                &self.fonts.ui_regular,
                &text,
                10.5,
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

    fn handle_left_click(&mut self, x: f32, y: f32) {
        let hit = self
            .hit_boxes
            .iter()
            .find(|(l, t, r, b, _)| x >= *l && x <= *r && y >= *t && y <= *b)
            .map(|(_, _, _, _, t)| t.clone());
        let Some(target) = hit else { return };
        match target {
            DockTarget::Start => press_win_key(false),
            DockTarget::Search => press_win_key(true),
            DockTarget::TaskMgr => {
                let _ = Command::new("taskmgr.exe").spawn();
            }
            DockTarget::ClockPanel => crate::dock_panel::toggle_quick_panel(),
            DockTarget::Entry(i) => {
                if let Some(entry) = self.entries.get(i) {
                    if let Some(hwnd_raw) = entry.hwnd {
                        taskbar::toggle_focus_window(hwnd_raw);
                    } else if !entry.exe.is_empty() {
                        let _ = Command::new(&entry.exe).spawn();
                    }
                }
            }
        }
    }

    fn handle_right_click(&mut self, x: f32, y: f32) {
        let hit = self
            .hit_boxes
            .iter()
            .find(|(l, t, r, b, _)| x >= *l && x <= *r && y >= *t && y <= *b)
            .map(|(_, _, _, _, t)| t.clone());
        let Some(DockTarget::Entry(i)) = hit else {
            return;
        };
        let Some(entry) = self.entries.get(i).cloned() else {
            return;
        };
        if entry.exe.is_empty() {
            return;
        }
        let low = entry.exe.to_lowercase();
        let msg = if let Some(pos) = self.pinned_exes.iter().position(|p| p.to_lowercase() == low) {
            self.pinned_exes.remove(pos);
            format!("Đã bỏ ghim {}", exe_display_name(&entry.exe))
        } else {
            self.pinned_exes.push(entry.exe.clone());
            format!("Đã ghim {}", exe_display_name(&entry.exe))
        };
        let mut cfg = AppConfig::load();
        cfg.dock_pinned_exes = self.pinned_exes.clone();
        let _ = cfg.save();

        self.entries = merge_entries(
            &self.pinned_exes,
            taskbar::list_taskbar_windows(12),
            &mut self.exe_icon_cache,
        );
        self.scales.resize(self.entries.len(), 1.0);
        self.toast_msg = Some((msg, Instant::now()));
        self.render();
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
                    st.cursor_x = Some(x);
                    let mut new_idx = None;
                    let mut new_sp = None;
                    for (l, t, r, b, target) in st.hit_boxes.iter() {
                        if x >= *l && x <= *r && y >= *t && y <= *b {
                            match target {
                                DockTarget::Start => new_sp = Some(0),
                                DockTarget::Search => new_sp = Some(1),
                                DockTarget::TaskMgr => new_sp = Some(2),
                                DockTarget::ClockPanel => new_sp = Some(3),
                                DockTarget::Entry(i) => new_idx = Some(*i),
                            }
                            break;
                        }
                    }
                    st.hover_idx = new_idx;
                    st.hover_special = new_sp;
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            DOCK.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.hovered = false;
                    st.cursor_x = None;
                    st.hover_idx = None;
                    st.hover_special = None;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            DOCK.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.handle_left_click(x, y);
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            DOCK.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.handle_right_click(x, y);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
