#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dock;
mod dock_panel;
mod settings_ui;
mod tray;

use crossbeam_channel::{unbounded, Sender};
use qi_core::{
    AppConfig, IslandCommand, IslandCoordinator, IslandMode, NotificationToast, PeripheralEvent,
    PeripheralKind,
};
use qi_platform::{
    iphone, media, server, shelf, sound, sound::Sfx, video, MediaAction, PlatformMonitors,
};
use qi_render::{HitAction, IslandRenderer};
use settings_ui::{open_or_focus_settings, SettingsEvent};
use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tray::{
    TrayIcon, CMD_CYCLE_SCENE, CMD_DRINK_WATER, CMD_EXIT, CMD_OPEN_CHIBI_DIR, CMD_OPEN_SETTINGS,
    CMD_PET_CAT, CMD_POMODORO_RESET, CMD_POMODORO_TOGGLE, CMD_PREVIEW_BOUNCE, CMD_RELOAD_CHIBI,
    CMD_TEST_GAMEPAD, CMD_TEST_HEADSET, CMD_TEST_HYDRATION, CMD_TEST_NOTIFY, CMD_TOGGLE_HIDE,
    WM_TRAY_ICON,
};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, TrackMouseEvent, UnregisterHotKey, MOD_ALT, MOD_CONTROL,
    MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_LBUTTON,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetSystemMetrics, LoadCursorW,
    PeekMessageW, PostQuitMessage, RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage,
    CS_HREDRAW, CS_VREDRAW, HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, MSG,
    PM_REMOVE, SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WM_COMMAND,
    WM_DESTROY, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST,
    WM_QUIT, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const LOGICAL_W: u32 = 592;
const LOGICAL_H: u32 = 260;
const HOTKEY_TOGGLE_HIDE_ID: i32 = 1;
const HOTKEY_ALT_HIDE_ID: i32 = 2;

struct AppRuntime {
    hwnd: HWND,
    dpi_scale: f32,
    coordinator: IslandCoordinator,
    renderer: IslandRenderer,
    monitors: PlatformMonitors,
    cmd_tx: Sender<IslandCommand>,
    tray: TrayIcon,
    window_visible: bool,
    tracking_mouse: bool,
    reload_chibi_pending: bool,
    dirty: bool,
    /// Touchpad horizontal/vertical swipe accumulator (prevents skipping 3 pages per swipe!)
    wheel_accum: i32,
    last_swipe_at: Instant,
    /// Drag-swipe tracking
    drag_start_x: Option<f32>,
    drag_start_y: Option<f32>,
    drag_swiped: bool,
    drag_shelf_idx: Option<usize>,
    last_mode: IslandMode,
}

thread_local! {
    static APP: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
}

fn open_custom_chibi_folder() {
    let dir = AppConfig::custom_chibi_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = Command::new("explorer.exe").arg(dir).spawn();
}

fn reposition_island(hwnd: HWND, cfg: &AppConfig, dpi_scale: f32) {
    unsafe {
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let phys_w = (LOGICAL_W as f32 * dpi_scale).round() as i32;
        let x = (screen_w - phys_w) / 2 + (cfg.offset_x as f32 * dpi_scale).round() as i32;
        // Always anchor top edge flush at y=0 so the 160x3 dormant rail kisses the screen bezel!
        let y = 0;
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn trigger_open_settings(cmd_tx: Sender<IslandCommand>, cfg: AppConfig) {
    open_or_focus_settings(cfg, move |ev| match ev {
        SettingsEvent::ConfigChanged(new_cfg) => {
            dock::set_taskbar_style(new_cfg.taskbar_style);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    reposition_island(app.hwnd, &new_cfg, app.dpi_scale);
                    app.dirty = true;
                }
            });
            let _ = cmd_tx.send(IslandCommand::UpdateConfig(new_cfg));
        }
        SettingsEvent::PreviewBounce => {
            let _ = cmd_tx.send(IslandCommand::PreviewBounce);
        }
        SettingsEvent::TestNotify => {
            let _ = cmd_tx.send(IslandCommand::PushNotification(NotificationToast {
                app_name: "Zalo".into(),
                title: "Minh Anh".into(),
                body: "Đã merge PR #142, vào kiểm tra giúp nhé!".into(),
                badge_tag: "Zalo".into(),
                url: None,
            }));
        }
        SettingsEvent::TestGamepad => {
            let _ = cmd_tx.send(IslandCommand::PushPeripheral(PeripheralEvent {
                kind: PeripheralKind::Gamepad,
                device_name: "Flydigi Vader 5 Pro".into(),
                connected: true,
                battery_percent: Some(92),
            }));
        }
        SettingsEvent::TestHeadset => {
            let _ = cmd_tx.send(IslandCommand::PushPeripheral(PeripheralEvent {
                kind: PeripheralKind::Headphones,
                device_name: "AirPods Pro 2 (Bluetooth)".into(),
                connected: true,
                battery_percent: Some(88),
            }));
        }
        SettingsEvent::TestHydration => {
            let _ = cmd_tx.send(IslandCommand::TriggerHydrationAlert);
        }
        SettingsEvent::OpenChibiFolder => open_custom_chibi_folder(),
        SettingsEvent::ReloadChibi => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.reload_chibi_pending = true;
                    app.dirty = true;
                }
            });
        }
    });
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let config = AppConfig::load();
        let (cmd_tx, cmd_rx) = unbounded::<IslandCommand>();

        let hinst = GetModuleHandleW(None).expect("GetModuleHandleW");
        let cls = w!("KageIslandOverlayCls");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(island_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        // Create window first, query exact monitor DPI, then resize cleanly for crisp HiDPI!
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            cls,
            w!("Kage"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            LOGICAL_W as i32,
            LOGICAL_H as i32,
            None,
            None,
            hinst,
            None,
        )
        .expect("CreateWindowExW failed");

        let dpi = GetDpiForWindow(hwnd);
        let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let phys_w = (LOGICAL_W as f32 * dpi_scale).round() as i32;
        let phys_h = (LOGICAL_H as f32 * dpi_scale).round() as i32;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let x = (screen_w - phys_w) / 2 + (config.offset_x as f32 * dpi_scale).round() as i32;
        let y = 0;

        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, phys_w, phys_h, SWP_NOACTIVATE);

        // Enable native Drag & Drop File Shelf + Global Ctrl+Shift+K / Ctrl+Alt+K Hotkeys!
        DragAcceptFiles(hwnd, true);
        let _ = RegisterHotKey(hwnd, HOTKEY_TOGGLE_HIDE_ID, MOD_CONTROL | MOD_SHIFT, 0x4B); // 'K'
        let _ = RegisterHotKey(hwnd, HOTKEY_ALT_HIDE_ID, MOD_CONTROL | MOD_ALT, 0x4B); // Ctrl+Alt+K

        let renderer = IslandRenderer::new(hwnd, LOGICAL_W, LOGICAL_H, dpi_scale)
            .expect("tiny-skia layered renderer init failed");
        let mut coordinator = IslandCoordinator::new(config.clone());
        coordinator.handle(IslandCommand::SetWinToastsSuppressed(
            qi_platform::notifications::is_win_toasts_disabled(),
        ));
        let monitors = PlatformMonitors::start(cmd_tx.clone());
        let tray = TrayIcon::new(hwnd);
        dock::init_dock(config.taskbar_style);

        APP.with(|cell| {
            *cell.borrow_mut() = Some(AppRuntime {
                hwnd,
                dpi_scale,
                coordinator,
                renderer,
                monitors,
                cmd_tx,
                tray,
                window_visible: true,
                tracking_mouse: false,
                reload_chibi_pending: false,
                dirty: true,
                wheel_accum: 0,
                last_swipe_at: Instant::now() - Duration::from_secs(1),
                drag_start_x: None,
                drag_start_y: None,
                drag_swiped: false,
                drag_shelf_idx: None,
                last_mode: IslandMode::Dormant,
            });
        });

        let mut msg = MSG::default();
        let mut last_frame = Instant::now();
        let mut last_idle_paint = Instant::now();

        'main_loop: loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    dock_panel::hide_quick_panel();
                    dock::shutdown_dock();
                    break 'main_loop;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let now = Instant::now();
            let dt = (now - last_frame).as_secs_f32().clamp(0.001, 0.05);
            last_frame = now;
            let hide_dock = APP.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|a| a.coordinator.config.hide_in_fullscreen && !a.window_visible)
                    .unwrap_or(false)
            });
            let dock_anim = dock::tick_dock(dt, hide_dock);
            dock_panel::tick_quick_panel();

            let mut active = false;
            let mut fast = false;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.reload_chibi_pending {
                        app.renderer.reload_chibi();
                        app.reload_chibi_pending = false;
                        app.dirty = true;
                    }
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match &cmd {
                            IslandCommand::PushNotification(n) if n.badge_tag == "AI" => {
                                sound::play(Sfx::AiDone);
                            }
                            IslandCommand::PushNotification(_) => {
                                sound::play(Sfx::Notify);
                            }
                            IslandCommand::PushPeripheral(_) => {
                                sound::play(Sfx::Connect);
                            }
                            _ => {}
                        }
                        app.coordinator.handle(cmd);
                        app.dirty = true;
                        active = true;
                    }
                    let ticking = app.coordinator.tick(dt);
                    let snap = app.coordinator.snapshot();
                    if snap.mode != app.last_mode {
                        match (app.last_mode, snap.mode) {
                            (IslandMode::Dormant, IslandMode::CompactIdle | IslandMode::CompactMedia | IslandMode::CompactPomodoro) => {
                                sound::play(Sfx::Peek);
                            }
                            (_, IslandMode::ExpandedDeck) => sound::play(Sfx::Open),
                            (IslandMode::ExpandedDeck, IslandMode::Dormant) => {
                                sound::play(Sfx::Close);
                                if snap.cam_on {
                                    qi_platform::camera::stop_camera();
                                    app.coordinator.handle(IslandCommand::SetCamOn(false));
                                }
                            }
                            (_, IslandMode::Hidden) => {
                                if snap.cam_on {
                                    qi_platform::camera::stop_camera();
                                    app.coordinator.handle(IslandCommand::SetCamOn(false));
                                }
                            }
                            _ => {}
                        }
                        app.last_mode = snap.mode;
                    }

                    // TRUE Hide / Show via Win32 ShowWindow(SW_HIDE / SW_SHOWNOACTIVATE)!
                    let should_be_visible =
                        !(snap.mode == IslandMode::Hidden && snap.layout.opacity <= 0.03);
                    if !should_be_visible && app.window_visible {
                        let _ = ShowWindow(app.hwnd, SW_HIDE);
                        app.window_visible = false;
                        app.tracking_mouse = false;
                    } else if should_be_visible && !app.window_visible {
                        let _ = ShowWindow(app.hwnd, SW_SHOWNOACTIVATE);
                        app.window_visible = true;
                        app.dirty = true;
                    }

                    let mut is_dormant_settled = false;
                    if app.window_visible {
                        let dormant = snap.mode == IslandMode::Dormant;
                        is_dormant_settled = dormant && !ticking && !app.dirty;
                        if is_dormant_settled {
                            // Zero-CPU sleeping hairline: skip sprite advancing & periodic repaints!
                            active = false;
                        } else {
                            let sprite_stepped = if dormant {
                                false
                            } else {
                                app.renderer.advance_sprite(&snap, dt)
                            };
                            active |= ticking || snap.cam_on;

                            let periodic_clock =
                                !dormant && last_idle_paint.elapsed() >= Duration::from_millis(500);
                            if active || sprite_stepped || app.dirty || periodic_clock {
                                fast = app.dirty || app.coordinator.is_springing();
                                app.renderer.render(&snap, &app.coordinator.config);
                                app.dirty = false;
                                last_idle_paint = now;
                            }
                        }
                    } else {
                        active = false;
                    }
                    let _ = is_dormant_settled;
                }
            });

            let elapsed = now.elapsed();
            if active || dock_anim {
                // 60 FPS only while springs/dock move; ambient pixel motion at ~15 FPS.
                let frame = Duration::from_millis(if fast || dock_anim { 16 } else { 66 });
                if elapsed < frame {
                    std::thread::sleep(frame - elapsed);
                }
            } else {
                // Deep idle (~0% CPU) while dormant hairline or hidden.
                std::thread::sleep(Duration::from_millis(120));
            }
        }

        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_HIDE_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_HIDE_ID);
        APP.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

fn handle_swipe_delta(app: &mut AppRuntime, raw_delta: i16) {
    // Precision touchpad emits many small smooth deltas -> accumulate cleanly with 220ms debounce!
    if app.last_swipe_at.elapsed() < Duration::from_millis(220) {
        return;
    }
    app.wheel_accum += raw_delta as i32;
    if app.wheel_accum.abs() >= 60 {
        if app.wheel_accum > 0 {
            app.coordinator.handle(IslandCommand::NextPage);
        } else {
            app.coordinator.handle(IslandCommand::PrevPage);
        }
        app.wheel_accum = 0;
        app.last_swipe_at = Instant::now();
        app.dirty = true;
    }
}

unsafe extern "system" fn island_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        0x0219 => {
            // WM_DEVICECHANGE: USB / 2.4GHz / Bluetooth arrival or removal -> immediate rescan!
            qi_platform::devices::trigger_device_rescan();
            LRESULT(1)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            if id == HOTKEY_TOGGLE_HIDE_ID || id == HOTKEY_ALT_HIDE_ID {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.coordinator.handle(IslandCommand::ToggleHide);
                        app.dirty = true;
                    }
                });
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.coordinator.handle(IslandCommand::HideToDormant);
                        app.dirty = true;
                    }
                });
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    let written = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if written > 0 {
                        let s = String::from_utf16_lossy(&buf[..written as usize]);
                        paths.push(PathBuf::from(s));
                    }
                }
            }
            DragFinish(hdrop);
            if !paths.is_empty() {
                sound::play(Sfx::Open);
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.coordinator.handle(IslandCommand::DropFiles(paths));
                        app.dirty = true;
                    }
                });
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = ScreenToClient(hwnd, &mut pt);

            let inside = APP.with(|cell| {
                cell.borrow().as_ref().map_or(false, |app| {
                    app.window_visible
                        && app.coordinator.current_mode() != IslandMode::Hidden
                        && app.renderer.is_inside_pill(pt.x as f32, pt.y as f32)
                })
            });

            if inside {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut drag_out: Option<(Option<PathBuf>, Option<String>)> = None;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if !app.tracking_mouse {
                        // Never wake from Núp while dragging browser tabs or selecting text!
                        let left_btn_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
                        if left_btn_down && app.coordinator.current_mode() == IslandMode::Dormant {
                            return;
                        }
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                        app.tracking_mouse = true;
                        app.coordinator.handle(IslandCommand::SetHovered(true));
                        app.dirty = true;
                    }
                    // If user drags a Kệ File item out -> initiate real OLE DoDragDrop!
                    if let (Some(idx), Some(sx), Some(sy)) =
                        (app.drag_shelf_idx, app.drag_start_x, app.drag_start_y)
                    {
                        let dist = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() / app.dpi_scale;
                        if dist >= 8.0 {
                            app.drag_shelf_idx = None;
                            app.drag_start_x = None;
                            app.drag_start_y = None;
                            app.drag_swiped = true;
                            let snap = app.coordinator.snapshot();
                            if let Some(item) = snap.shelf.get(idx) {
                                sound::play(Sfx::Click);
                                if let Some(txt) = &item.text_content {
                                    drag_out = Some((None, Some(txt.clone())));
                                } else {
                                    drag_out = Some((Some(item.path.clone()), None));
                                }
                            }
                            return;
                        }
                    }
                    // Click-and-drag horizontal swipe support!
                    if let Some(start_x) = app.drag_start_x {
                        let dx = (x - start_x) / app.dpi_scale;
                        if dx.abs() >= 36.0 && !app.drag_swiped {
                            app.drag_swiped = true;
                            sound::play(Sfx::Click);
                            if dx < 0.0 {
                                app.coordinator.handle(IslandCommand::NextPage);
                            } else {
                                app.coordinator.handle(IslandCommand::PrevPage);
                            }
                            app.dirty = true;
                        }
                    }
                }
            });
            if let Some((path, text)) = drag_out {
                shelf::start_drag_out(path.as_deref(), text.as_deref());
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.tracking_mouse = false;
                    app.drag_start_x = None;
                    app.drag_start_y = None;
                    app.drag_shelf_idx = None;
                    app.drag_swiped = false;
                    app.wheel_accum = 0;
                    app.coordinator.handle(IslandCommand::SetHovered(false));
                    app.dirty = true;
                }
            });
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            // Precision Touchpad 2-finger horizontal swipe!
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    handle_swipe_delta(app, delta);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // Precision Touchpad 2-finger vertical scroll:
            // - While Peeking -> scroll down opens ExpandedDeck!
            // - While Expanded -> cycles pages cleanly.
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let mode = app.coordinator.current_mode();
                    if delta < 0
                        && matches!(
                            mode,
                            IslandMode::CompactIdle
                                | IslandMode::CompactMedia
                                | IslandMode::CompactPomodoro
                        )
                    {
                        app.coordinator.handle(IslandCommand::ToggleExpand);
                        app.dirty = true;
                    } else {
                        handle_swipe_delta(app, -delta);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.drag_start_x = Some(x);
                    app.drag_start_y = Some(y);
                    app.drag_swiped = false;
                    app.drag_shelf_idx = match app.renderer.hit_test(x, y) {
                        Some(HitAction::ShelfDragItem(idx)) => Some(idx),
                        _ => None,
                    };
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;

            let mut open_settings_args: Option<(Sender<IslandCommand>, AppConfig)> = None;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let was_drag = app.drag_swiped;
                    app.drag_start_x = None;
                    app.drag_start_y = None;
                    app.drag_shelf_idx = None;
                    app.drag_swiped = false;
                    if was_drag {
                        return;
                    }

                    if let Some(action) = app.renderer.hit_test(x, y) {
                        match action {
                            HitAction::PillBody => {
                                app.coordinator.handle(IslandCommand::ToggleExpand);
                            }
                            HitAction::PokeCat => {
                                sound::play(Sfx::Pet);
                                app.coordinator.handle(IslandCommand::PokeCat);
                            }
                            HitAction::SelectPage(p) => {
                                sound::play(Sfx::Click);
                                app.coordinator.handle(IslandCommand::SelectPage(p));
                            }
                            HitAction::CycleScene => {
                                sound::play(Sfx::Click);
                                app.coordinator.handle(IslandCommand::CycleDojoScene);
                            }
                            HitAction::PetCat => {
                                sound::play(Sfx::Pet);
                                app.coordinator.handle(IslandCommand::PetCat);
                            }
                            HitAction::MediaPrev => {
                                app.monitors.send_media_action(MediaAction::Previous);
                            }
                            HitAction::MediaPlayPause => {
                                app.monitors.send_media_action(MediaAction::TogglePlayPause);
                            }
                            HitAction::MediaNext => {
                                app.monitors.send_media_action(MediaAction::Next);
                            }
                            HitAction::OpenMediaApp => {
                                let src = app
                                    .coordinator
                                    .snapshot()
                                    .media
                                    .map(|m| m.source_app)
                                    .unwrap_or_else(|| "Chrome".into());
                                media::focus_media_app(&src);
                            }
                            HitAction::OpenVideoMini => {
                                sound::play(Sfx::Click);
                                app.coordinator.handle(IslandCommand::SetVideoMode(true));
                            }
                            HitAction::CloseVideoMini => {
                                sound::play(Sfx::Click);
                                app.coordinator.handle(IslandCommand::SetVideoMode(false));
                                video::close_mini_video();
                            }
                            HitAction::OpenLocalSend => {
                                sound::play(Sfx::Click);
                                let _ = iphone::open_localsend();
                            }
                            HitAction::ServerOpenSsh => {
                                sound::play(Sfx::Click);
                                let t = app.coordinator.config.server_ssh_target.clone();
                                server::open_ssh_terminal(&t);
                            }
                            HitAction::ServerOpenConfig => {
                                sound::play(Sfx::Click);
                                let p = AppConfig::default_path();
                                if !p.exists() {
                                    let _ = app.coordinator.config.save();
                                }
                                let _ = Command::new("notepad.exe").arg(p).spawn();
                            }
                            HitAction::ServerLogs(idx) => {
                                sound::play(Sfx::Click);
                                let snap = app.coordinator.snapshot();
                                if let Some(c) = snap.server.containers.get(idx) {
                                    server::open_container_logs(&snap.server.target, &c.name);
                                }
                            }
                            HitAction::ServerRestart(idx) => {
                                sound::play(Sfx::Close);
                                let snap = app.coordinator.snapshot();
                                if let Some(c) = snap.server.containers.get(idx) {
                                    server::restart_container(&snap.server.target, &c.name);
                                }
                            }
                            HitAction::OpenToastSource => {
                                let target = app.coordinator.snapshot().toast.and_then(|t| match t {
                                    qi_core::ToastPayload::Notification(n) => {
                                        Some((n.app_name, n.title, n.body, n.url))
                                    }
                                    _ => None,
                                });
                                if let Some((app_name, title, body, url_opt)) = target {
                                    sound::play(Sfx::Click);
                                    if !media::open_notification_target(
                                        &app_name,
                                        &title,
                                        &body,
                                        url_opt.as_deref(),
                                    ) {
                                        sound::play(Sfx::Error);
                                    }
                                }
                                app.coordinator.handle(IslandCommand::HideToDormant);
                            }
                            HitAction::OpenNotifHistory(idx) => {
                                let snap = app.coordinator.snapshot();
                                if let Some(item) = snap.notification_history.get(idx) {
                                    sound::play(Sfx::Click);
                                    if !media::open_notification_target(
                                        &item.app_name,
                                        &item.title,
                                        &item.body,
                                        item.url.as_deref(),
                                    ) {
                                        sound::play(Sfx::Error);
                                    }
                                }
                            }
                            HitAction::ClearNotifHistory => {
                                sound::play(Sfx::Close);
                                app.coordinator.handle(IslandCommand::ClearNotificationHistory);
                            }
                            HitAction::ToggleWinToasts => {
                                let cur = app.coordinator.snapshot().win_toasts_suppressed;
                                let next = !cur;
                                if qi_platform::notifications::set_win_toasts_disabled(next) {
                                    sound::play(Sfx::Click);
                                    app.coordinator.handle(IslandCommand::SetWinToastsSuppressed(next));
                                } else {
                                    sound::play(Sfx::Error);
                                }
                            }
                            HitAction::ShelfCopy(idx) => {
                                let snap = app.coordinator.snapshot();
                                if let Some(item) = snap.shelf.get(idx) {
                                    sound::play(Sfx::Click);
                                    let ok = if let Some(txt) = &item.text_content {
                                        shelf::copy_text_to_clipboard(txt)
                                    } else {
                                        shelf::copy_file_to_clipboard(&item.path)
                                    };
                                    if ok {
                                        app.coordinator.handle(IslandCommand::PushNotification(
                                            NotificationToast {
                                                app_name: "Kệ File".into(),
                                                title: if item.is_text() {
                                                    "Đã Copy Nội dung!".into()
                                                } else {
                                                    "Đã Copy File!".into()
                                                },
                                                body: format!("Ctrl+V để dán {}", item.name),
                                                badge_tag: "COPY".into(),
                                                url: None,
                                            },
                                        ));
                                    }
                                }
                            }
                            HitAction::ShelfDragItem(idx) => {
                                let snap = app.coordinator.snapshot();
                                if let Some(item) = snap.shelf.get(idx) {
                                    sound::play(Sfx::Click);
                                    if let Some(txt) = &item.text_content {
                                        let _ = shelf::copy_text_to_clipboard(txt);
                                    } else {
                                        shelf::open_file(&item.path);
                                    }
                                }
                            }
                            HitAction::ShelfOpen(idx) => {
                                let snap = app.coordinator.snapshot();
                                if let Some(item) = snap.shelf.get(idx) {
                                    if item.is_text() {
                                        if let Some(txt) = &item.text_content {
                                            let _ = shelf::copy_text_to_clipboard(txt);
                                        }
                                    } else {
                                        shelf::open_file(&item.path);
                                    }
                                }
                            }
                            HitAction::ShelfDelete(idx) => {
                                sound::play(Sfx::Close);
                                let snap = app.coordinator.snapshot();
                                if let Some(item) = snap.shelf.get(idx) {
                                    if !item.is_text() {
                                        let _ = shelf::recycle_file(&item.path);
                                    }
                                    app.coordinator.handle(IslandCommand::ShelfRemove(idx));
                                }
                            }
                            HitAction::ShelfClear => {
                                app.coordinator.handle(IslandCommand::ShelfClear);
                            }
                            HitAction::HydrationDone => {
                                sound::play(Sfx::Drink);
                                app.coordinator.handle(IslandCommand::DrinkWaterDone);
                            }
                            HitAction::HydrationSnooze => {
                                app.coordinator.handle(IslandCommand::SnoozeHydration(10));
                            }
                            HitAction::PomodoroToggle => {
                                app.coordinator.handle(IslandCommand::PomodoroStartOrToggle);
                            }
                            HitAction::PomodoroReset => {
                                app.coordinator.handle(IslandCommand::PomodoroReset);
                            }
                            HitAction::ToggleCamWidget => {
                                sound::play(Sfx::Click);
                                let next = !app.coordinator.snapshot().cam_on;
                                app.coordinator.handle(IslandCommand::SetCamOn(next));
                                if next {
                                    let tx = app.cmd_tx.clone();
                                    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                                    qi_platform::camera::start_camera(tx, stop);
                                } else {
                                    qi_platform::camera::stop_camera();
                                }
                                app.dirty = true;
                            }
                            HitAction::CallAnswer => {
                                sound::play(Sfx::Click);
                                let _ = qi_platform::ble_ancs::answer_active_call();
                                app.coordinator.handle(IslandCommand::HideToDormant);
                                app.dirty = true;
                            }
                            HitAction::CallDecline => {
                                sound::play(Sfx::Close);
                                let _ = qi_platform::ble_ancs::decline_active_call();
                                app.coordinator.handle(IslandCommand::HideToDormant);
                                app.dirty = true;
                            }
                            HitAction::CollapseToDormant => {
                                app.coordinator.handle(IslandCommand::HideToDormant);
                            }
                            HitAction::ToggleHide => {
                                app.coordinator.handle(IslandCommand::ToggleHide);
                            }
                            HitAction::OpenSettings => {
                                open_settings_args =
                                    Some((app.cmd_tx.clone(), app.coordinator.config.clone()));
                            }
                        }
                        app.dirty = true;
                    }
                }
            });
            if let Some((tx, cfg)) = open_settings_args {
                trigger_open_settings(tx, cfg);
            }
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow().as_ref() {
                        app.tray.show_menu();
                    }
                });
            } else if ev == WM_LBUTTONDBLCLK {
                let args = APP.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .map(|app| (app.cmd_tx.clone(), app.coordinator.config.clone()))
                });
                if let Some((tx, cfg)) = args {
                    trigger_open_settings(tx, cfg);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = (wparam.0 & 0xFFFF) as usize;
            let mut open_settings_args: Option<(Sender<IslandCommand>, AppConfig)> = None;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    match cmd_id {
                        CMD_OPEN_SETTINGS => {
                            open_settings_args =
                                Some((app.cmd_tx.clone(), app.coordinator.config.clone()));
                        }
                        CMD_TOGGLE_HIDE => app.coordinator.handle(IslandCommand::ToggleHide),
                        CMD_PET_CAT => app.coordinator.handle(IslandCommand::PetCat),
                        CMD_DRINK_WATER => app.coordinator.handle(IslandCommand::DrinkWaterDone),
                        CMD_CYCLE_SCENE => app.coordinator.handle(IslandCommand::CycleDojoScene),
                        CMD_POMODORO_TOGGLE => {
                            app.coordinator.handle(IslandCommand::PomodoroStartOrToggle);
                        }
                        CMD_POMODORO_RESET => {
                            app.coordinator.handle(IslandCommand::PomodoroReset);
                        }
                        CMD_PREVIEW_BOUNCE => {
                            app.coordinator.handle(IslandCommand::PreviewBounce);
                        }
                        CMD_TEST_NOTIFY => {
                            app.coordinator.handle(IslandCommand::PushNotification(
                                NotificationToast {
                                    app_name: "Zalo".into(),
                                    title: "Minh Anh".into(),
                                    body: "Đã merge PR #142, check giúp mình nhé!".into(),
                                    badge_tag: "Zalo".into(),
                                    url: None,
                                },
                            ));
                        }
                        CMD_TEST_GAMEPAD => {
                            app.coordinator.handle(IslandCommand::PushPeripheral(
                                PeripheralEvent {
                                    kind: PeripheralKind::Gamepad,
                                    device_name: "Flydigi Vader 5 Pro".into(),
                                    connected: true,
                                    battery_percent: Some(92),
                                },
                            ));
                        }
                        CMD_TEST_HEADSET => {
                            app.coordinator.handle(IslandCommand::PushPeripheral(
                                PeripheralEvent {
                                    kind: PeripheralKind::Headphones,
                                    device_name: "AirPods Pro 2 (Bluetooth)".into(),
                                    connected: true,
                                    battery_percent: Some(88),
                                },
                            ));
                        }
                        CMD_TEST_HYDRATION => {
                            app.coordinator.handle(IslandCommand::TriggerHydrationAlert);
                        }
                        CMD_OPEN_CHIBI_DIR => open_custom_chibi_folder(),
                        CMD_RELOAD_CHIBI => {
                            app.reload_chibi_pending = true;
                        }
                        CMD_EXIT => {
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                    app.dirty = true;
                }
            });
            if let Some((tx, cfg)) = open_settings_args {
                trigger_open_settings(tx, cfg);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
