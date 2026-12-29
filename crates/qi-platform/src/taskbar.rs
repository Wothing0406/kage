//! Native Windows 11 taskbar controller — replaces **TranslucentTB** (Clear / Blur)
//! AND safely hides/restores Explorer's taskbar when using **Kage Liquid-Glass Dock**.
//! Always saves original `ABM_GETSTATE` to `%AppData%\KageIsland\taskbar_state.txt` before hiding
//! so Explorer's taskbar is guaranteed to come back on exit or restart.

use qi_core::{AppConfig, TaskbarStyle};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC,
    SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, SHGetFileInfoW, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassLongPtrW, GetClassNameW, GetForegroundWindow, GetIconInfo,
    GetPropW, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SendMessageTimeoutW, SetForegroundWindow,
    ShowWindow, GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE, GW_OWNER, HICON, ICONINFO, ICON_BIG,
    ICON_SMALL, ICON_SMALL2, SMTO_ABORTIFHUNG, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    WM_GETICON, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attribute: u32,
    data: *mut c_void,
    size_of_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_TRANSPARENTGRADIENT: u32 = 2;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

fn state_note_path() -> PathBuf {
    AppConfig::config_dir().join("taskbar_state.txt")
}

static HIDDEN_BY_KAGE: AtomicBool = AtomicBool::new(false);

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 320];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Finds only Explorer's real primary/secondary taskbars (`Shell_TrayWnd`, `Shell_SecondaryTrayWnd`).
pub fn explorer_taskbars() -> Vec<HWND> {
    let mut out = Vec::new();
    unsafe {
        let me = GetCurrentProcessId();
        for cls in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = HWND::default();
            while let Ok(h) = FindWindowExW(HWND::default(), after, cls, None) {
                if h.0.is_null() {
                    break;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != me
                    && process_path(pid)
                        .is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe"))
                {
                    out.push(h);
                }
                after = h;
            }
        }
    }
    out
}

fn apply_composition_accent(hwnd: HWND, accent_state: u32, accent_flags: u32, gradient_color: u32) {
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return;
        };
        let Some(proc) = GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute"))
        else {
            return;
        };
        let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc);
        let mut policy = AccentPolicy {
            accent_state,
            accent_flags,
            gradient_color,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut policy as *mut _ as *mut c_void,
            size_of_data: std::mem::size_of::<AccentPolicy>(),
        };
        let _ = func(hwnd, &mut data);
    }
}

fn apply_accent_recursive(root: HWND, accent_state: u32, accent_flags: u32, gradient_color: u32) {
    use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;
    apply_composition_accent(root, accent_state, accent_flags, gradient_color);

    struct AccentCtx {
        state: u32,
        flags: u32,
        color: u32,
    }
    unsafe extern "system" fn child_cb(h: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const AccentCtx);
        let cls = win_class(h);
        if cls.contains("DesktopWindowContentBridge")
            || cls.contains("ReBarWindow32")
            || cls.contains("MSTaskSwWClass")
            || cls.contains("TrayNotifyWnd")
        {
            apply_composition_accent(h, ctx.state, ctx.flags, ctx.color);
        }
        BOOL(1)
    }
    let ctx = AccentCtx {
        state: accent_state,
        flags: accent_flags,
        color: gradient_color,
    };
    unsafe {
        let _ = EnumChildWindows(root, Some(child_cb), LPARAM(&ctx as *const _ as isize));
    }
}

fn set_appbar_state(state: u32) {
    if let Some(&h) = explorer_taskbars().first() {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: h,
            lParam: LPARAM(state as isize),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
        }
    }
}

/// Applies the requested `TaskbarStyle` (`Normal`, `Clear`, `Blur`, `HiddenUseKageDock`).
pub fn apply_taskbar_style(style: TaskbarStyle) {
    match style {
        TaskbarStyle::Normal => {
            restore_taskbar_if_hidden();
            for h in explorer_taskbars() {
                apply_accent_recursive(h, ACCENT_DISABLED, 0, 0);
            }
        }
        TaskbarStyle::Clear => {
            restore_taskbar_if_hidden();
            for h in explorer_taskbars() {
                // 100% transparent taskbar replacing TranslucentTB Clear (including Win11 XAML child surfaces)!
                apply_accent_recursive(h, ACCENT_ENABLE_TRANSPARENTGRADIENT, 2, 0x0000_0000);
            }
        }
        TaskbarStyle::Blur => {
            restore_taskbar_if_hidden();
            for h in explorer_taskbars() {
                // Dark translucent liquid-glass acrylic tint (AABBGGRR)
                apply_accent_recursive(h, ACCENT_ENABLE_ACRYLICBLURBEHIND, 2, 0x6616_0F0B);
                let _ = ACCENT_ENABLE_BLURBEHIND;
            }
        }
        TaskbarStyle::HiddenUseKageDock => {
            let note = state_note_path();
            if !HIDDEN_BY_KAGE.load(Ordering::Relaxed) && !note.exists() {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    ..Default::default()
                };
                let orig = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
                if let Some(parent) = note.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&note, orig.to_string());
                set_appbar_state(ABS_AUTOHIDE);
            }
            HIDDEN_BY_KAGE.store(true, Ordering::Relaxed);
            for h in explorer_taskbars() {
                unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
    }
}

/// Guarantees Explorer's taskbar comes back cleanly whenever switching away or exiting Kage.
pub fn restore_taskbar_if_hidden() {
    let note = state_note_path();
    let had_note = note.exists();
    if HIDDEN_BY_KAGE.swap(false, Ordering::Relaxed) || had_note {
        if let Ok(raw) = std::fs::read_to_string(&note) {
            if let Ok(orig) = raw.trim().parse::<u32>() {
                set_appbar_state(orig);
            }
        }
        let _ = std::fs::remove_file(&note);
        for h in explorer_taskbars() {
            unsafe {
                let _ = ShowWindow(h, SW_SHOW);
            }
        }
    }
}

/// Represents a real open application window shown on Windows' taskbar.
#[derive(Clone, Debug)]
pub struct TaskWindow {
    pub hwnd: isize,
    pub title: String,
    pub exe: String,
    pub active: bool,
    pub minimized: bool,
    pub icon_rgba: Option<(u32, u32, Vec<u8>)>,
}

fn win_class(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn is_cloaked(h: HWND) -> bool {
    let mut val = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut val as *mut _ as *mut c_void, 4);
    }
    val != 0
}

fn is_taskbar_window(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let ex = windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(
            GetWindowLongW(h, GWL_EXSTYLE) as u32,
        );
        if ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED) {
            return false;
        }
        let forced = ex.contains(WS_EX_APPWINDOW);
        if !forced
            && (ex.contains(WS_EX_TOOLWINDOW)
                || ex.contains(WS_EX_NOACTIVATE)
                || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null()))
        {
            return false;
        }
        if !GetPropW(h, w!("ITaskList_Deleted")).0.is_null() || is_cloaked(h) {
            return false;
        }
        !matches!(
            win_class(h).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

fn hicon_to_rgba(hicon: HICON, target: u32) -> Option<(u32, u32, Vec<u8>)> {
    if hicon.0.is_null() {
        return None;
    }
    unsafe {
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii).is_err() {
            return None;
        }
        let hbm_color = ii.hbmColor;
        let hbm_mask = ii.hbmMask;
        if hbm_color.0.is_null() {
            if !hbm_mask.0.is_null() {
                let _ = DeleteObject(hbm_mask);
            }
            return None;
        }

        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            hbm_color,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut c_void),
        );
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            let _ = DeleteObject(hbm_color);
            if !hbm_mask.0.is_null() {
                let _ = DeleteObject(hbm_mask);
            }
            return None;
        }

        let w = bmp.bmWidth as u32;
        let h = bmp.bmHeight as u32;
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw = vec![0u8; (w * h * 4) as usize];
        let hdc_screen = GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let old = SelectObject(hdc_mem, hbm_color);
        let lines = GetDIBits(
            hdc_mem,
            hbm_color,
            0,
            h,
            Some(raw.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        SelectObject(hdc_mem, old);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);
        let _ = DeleteObject(hbm_color);
        if !hbm_mask.0.is_null() {
            let _ = DeleteObject(hbm_mask);
        }
        if lines == 0 {
            return None;
        }

        // Convert BGRA -> RGBA and downscale to crisp `target x target`
        let has_alpha = raw.chunks_exact(4).any(|p| p[3] != 0);
        let mut out = vec![0u8; (target * target * 4) as usize];
        for dy in 0..target {
            let sy = (dy * h) / target;
            for dx in 0..target {
                let sx = (dx * w) / target;
                let si = ((sy * w + sx) * 4) as usize;
                let di = ((dy * target + dx) * 4) as usize;
                let b = raw[si];
                let g = raw[si + 1];
                let r = raw[si + 2];
                let a = if has_alpha { raw[si + 3] } else { 255 };
                // Premultiply for tiny-skia
                let af = a as f32 / 255.0;
                out[di] = (r as f32 * af) as u8;
                out[di + 1] = (g as f32 * af) as u8;
                out[di + 2] = (b as f32 * af) as u8;
                out[di + 3] = a;
            }
        }
        Some((target, target, out))
    }
}

fn make_custom_icon(kind: &str, size: u32) -> (u32, u32, Vec<u8>) {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let set = |buf: &mut [u8], x: u32, y: u32, r: u8, g: u8, b: u8, a: u8| {
        if x < size && y < size {
            let i = ((y * size + x) * 4) as usize;
            let af = a as f32 / 255.0;
            buf[i] = (r as f32 * af) as u8;
            buf[i + 1] = (g as f32 * af) as u8;
            buf[i + 2] = (b as f32 * af) as u8;
            buf[i + 3] = a;
        }
    };
    let pad = size / 10;
    for y in pad..(size - pad) {
        for x in pad..(size - pad) {
            // Rounded square dark badge
            let corner = ((x < pad + 6 || x >= size - pad - 6) && (y < pad + 6 || y >= size - pad - 6))
                && ((x as i32 - (if x < size / 2 { (pad + 6) as i32 } else { (size - pad - 7) as i32 })).pow(2)
                    + (y as i32 - (if y < size / 2 { (pad + 6) as i32 } else { (size - pad - 7) as i32 })).pow(2) > 36);
            if corner {
                continue;
            }
            let border = x == pad || x == size - pad - 1 || y == pad || y == size - pad - 1;
            if kind == "term" {
                if border {
                    set(&mut out, x, y, 66, 133, 244, 245);
                } else {
                    set(&mut out, x, y, 18, 22, 34, 250);
                }
            } else {
                // Settings crisp blue-slate icon
                if border {
                    set(&mut out, x, y, 138, 180, 248, 245);
                } else {
                    set(&mut out, x, y, 30, 42, 66, 250);
                }
            }
        }
    }
    if kind == "term" {
        // Green `>_` prompt glyph
        let cx = size / 4;
        let cy = size / 2;
        for d in 0..(size / 5) {
            for t in 0..3u32 {
                set(&mut out, cx + d, cy.saturating_sub(size / 8) + d + t, 52, 168, 83, 255);
                set(&mut out, cx + d, cy + size / 8 - d.min(size / 8) + t, 52, 168, 83, 255);
            }
        }
        for x in (size / 2)..(size * 3 / 4) {
            for t in 0..3u32 {
                set(&mut out, x, cy + size / 8 + t, 232, 234, 237, 255);
            }
        }
    } else {
        // Crisp Google-Blue ring gear center for Settings
        let c = size as i32 / 2;
        let r_out = (size as i32 / 4).pow(2);
        let r_in = (size as i32 / 8).pow(2);
        for y in 0..size as i32 {
            for x in 0..size as i32 {
                let d = (x - c).pow(2) + (y - c).pow(2);
                if d <= r_out && d >= r_in {
                    set(&mut out, x as u32, y as u32, 138, 180, 248, 255);
                }
            }
        }
    }
    (size, size, out)
}

/// Extracts a crisp premultiplied RGBA icon for any executable path (used for pinned closed apps).
pub fn icon_for_exe(exe: &str, target: u32) -> Option<(u32, u32, Vec<u8>)> {
    if exe.is_empty() {
        return None;
    }
    let low = exe.to_lowercase();
    if low.ends_with("\\wt.exe") || low.ends_with("\\windowsterminal.exe") {
        return Some(make_custom_icon("term", target));
    }
    if low.ends_with("\\applicationframehost.exe") || low.ends_with("\\systemsettings.exe") {
        return Some(make_custom_icon("settings", target));
    }
    unsafe {
        let wide: Vec<u16> = exe.encode_utf16().chain(std::iter::once(0)).collect();
        let mut shfi = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if r != 0 && !shfi.hIcon.0.is_null() {
            let px = hicon_to_rgba(shfi.hIcon, target);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(shfi.hIcon);
            return px;
        }
    }
    None
}

fn fetch_window_icon(h: HWND, exe: &str) -> Option<(u32, u32, Vec<u8>)> {
    let low = exe.to_lowercase();
    if low.ends_with("\\wt.exe") || low.ends_with("\\windowsterminal.exe") {
        return Some(make_custom_icon("term", 48));
    }
    if low.ends_with("\\applicationframehost.exe") || low.ends_with("\\systemsettings.exe") {
        return Some(make_custom_icon("settings", 48));
    }
    unsafe {
        // 1) WM_GETICON (BIG -> SMALL2 -> SMALL) at crisp 48x48 for macOS Dock magnification
        for kind in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
            let mut res = 0usize;
            let _ = SendMessageTimeoutW(
                h,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut res),
            );
            if res != 0 {
                if let Some(px) = hicon_to_rgba(HICON(res as *mut c_void), 48) {
                    return Some(px);
                }
            }
        }
        // 2) Class icon
        for idx in [GCLP_HICON, GCLP_HICONSM] {
            let p = GetClassLongPtrW(h, idx);
            if p != 0 {
                if let Some(px) = hicon_to_rgba(HICON(p as *mut c_void), 48) {
                    return Some(px);
                }
            }
        }
        // 3) Shell exe icon fallback (`SHGetFileInfoW`)
        if !exe.is_empty() {
            let wide: Vec<u16> = exe.encode_utf16().chain(std::iter::once(0)).collect();
            let mut shfi = SHFILEINFOW::default();
            let r = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                Default::default(),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if r != 0 && !shfi.hIcon.0.is_null() {
                let px = hicon_to_rgba(shfi.hIcon, 48);
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(shfi.hIcon);
                return px;
            }
        }
        None
    }
}

/// Lists real open taskbar windows with extracted 32×32 premultiplied RGBA app icons.
pub fn list_taskbar_windows(max_count: usize) -> Vec<TaskWindow> {
    struct Ctx {
        fg: HWND,
        out: Vec<TaskWindow>,
        max_count: usize,
    }

    unsafe extern "system" fn enum_proc(h: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if ctx.out.len() >= ctx.max_count {
            return BOOL(0);
        }
        if !is_taskbar_window(h) {
            return BOOL(1);
        }
        let mut tbuf = [0u16; 128];
        let tn = GetWindowTextW(h, &mut tbuf);
        let title = String::from_utf16_lossy(&tbuf[..tn.max(0) as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let exe = process_path(pid).unwrap_or_default();
        let icon_rgba = fetch_window_icon(h, &exe);
        let minimized = IsIconic(h).as_bool();
        ctx.out.push(TaskWindow {
            hwnd: h.0 as isize,
            title,
            exe,
            active: h == ctx.fg && !minimized,
            minimized,
            icon_rgba,
        });
        BOOL(1)
    }

    let fg = unsafe { GetForegroundWindow() };
    let mut ctx = Ctx {
        fg,
        out: Vec::new(),
        max_count,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    let _ = RECT::default();
    ctx.out
}

/// Reads active Wi-Fi SSID (or None if disconnected / Ethernet).
pub fn read_wifi_ssid() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("netsh")
        .args(["wlan", "show", "interfaces"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut connected = false;
    let mut ssid = None;
    for line in text.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("state") && lower.contains("connected") && !lower.contains("disconnected") {
            connected = true;
        } else if lower.starts_with("ssid") && !lower.starts_with("bssid") {
            if let Some((_, v)) = trimmed.split_once(':') {
                let s = v.trim();
                if !s.is_empty() {
                    ssid = Some(s.to_string());
                }
            }
        }
    }
    if connected { ssid } else { None }
}

/// Lists nearby Wi-Fi networks via `netsh wlan show networks` (no Settings redirect needed!).
pub fn list_wifi_networks() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(out) = std::process::Command::new("netsh")
        .args(["wlan", "show", "networks"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut nets = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let low = t.to_ascii_lowercase();
        if low.starts_with("ssid ") && !low.starts_with("bssid") {
            if let Some((_, v)) = t.split_once(':') {
                let name = v.trim();
                if !name.is_empty() && !nets.iter().any(|x: &String| x == name) {
                    nets.push(name.to_string());
                }
            }
        }
    }
    nets.truncate(6);
    nets
}

/// Lists paired Bluetooth devices and their live connection state for the inline Control Center panel.
pub fn list_bt_devices_quick() -> Vec<(String, bool)> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ps = r#"
Get-PnpDevice -Class Bluetooth -ErrorAction SilentlyContinue |
    Where-Object { $_.FriendlyName -and $_.FriendlyName -notmatch 'Microsoft|Enumer|RFCOMM|Phonebook|Avrcp|Service|Adapter|Generic' } |
    ForEach-Object {
        $c = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{83DA6326-97A6-4088-9453-A1923F573B29} 15' -ErrorAction SilentlyContinue).Data
        $n = ($_.FriendlyName -replace '[^\x20-\x7E\u00C0-\u024F\u1E00-\u1EFF]', '').Trim()
        if ($n.Length -ge 2) { "$n|$(if($c -eq $true){'1'}else{'0'})" }
    } | Sort-Object -Unique
"#;
    let Ok(out) = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some((name, flag)) = line.trim().rsplit_once('|') {
            let n = name.trim();
            if !n.is_empty() {
                list.push((n.to_string(), flag == "1"));
            }
        }
    }
    list.sort_by_key(|(_, c)| !*c);
    list.truncate(6);
    list
}

/// Connects directly to a saved Wi-Fi SSID via `netsh wlan connect`.
pub fn connect_wifi(ssid: &str) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let arg = format!("name={ssid}");
    std::process::Command::new("netsh")
        .args(["wlan", "connect", &arg])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Reads laptop internal display brightness (`0..=100`) via WMI.
pub fn get_brightness() -> Option<u8> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1).CurrentBrightness",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<u8>().ok()
}

/// Sets laptop internal display brightness (`0..=100`) directly via WMI.
pub fn set_brightness(pct: u8) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let val = pct.clamp(5, 100);
    let cmd = format!(
        "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1) | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=1;Brightness={val}}} | Out-Null"
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Reads instant laptop battery percent and charging state via Win32 `GetSystemPowerStatus`.
pub fn read_battery_status() -> Option<(u8, bool)> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut sps = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut sps).is_ok() && sps.BatteryLifePercent <= 100 {
            Some((sps.BatteryLifePercent, sps.ACLineStatus == 1))
        } else {
            None
        }
    }
}

/// Switches to (restores if minimized) or minimizes a window when clicked on Kage Dock.
pub fn toggle_focus_window(hwnd_raw: isize) {
    let h = HWND(hwnd_raw as *mut c_void);
    unsafe {
        let fg = GetForegroundWindow();
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        } else if h == fg {
            let _ = ShowWindow(h, SW_MINIMIZE);
        } else {
            let _ = SetForegroundWindow(h);
        }
    }
}
