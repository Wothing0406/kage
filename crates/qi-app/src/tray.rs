use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_APP,
};

pub const WM_TRAY_ICON: u32 = WM_APP + 1;

pub const CMD_OPEN_SETTINGS: usize = 1001;
pub const CMD_TOGGLE_HIDE: usize = 1014;
pub const CMD_POMODORO_TOGGLE: usize = 1002;
pub const CMD_POMODORO_RESET: usize = 1003;
pub const CMD_DRINK_WATER: usize = 1004;
pub const CMD_PET_CAT: usize = 1005;
pub const CMD_CYCLE_SCENE: usize = 1006;
pub const CMD_PREVIEW_BOUNCE: usize = 1007;
pub const CMD_TEST_NOTIFY: usize = 1008;
pub const CMD_TEST_GAMEPAD: usize = 1009;
pub const CMD_TEST_HEADSET: usize = 1010;
pub const CMD_TEST_HYDRATION: usize = 1011;
pub const CMD_OPEN_CHIBI_DIR: usize = 1012;
pub const CMD_RELOAD_CHIBI: usize = 1013;
pub const CMD_EXIT: usize = 1099;

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_TRAY_ICON,
                hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
                ..Default::default()
            };

            let tip = "Kage — Shinobi Neo Dynamic Island";
            for (i, ch) in tip.encode_utf16().take(127).enumerate() {
                nid.szTip[i] = ch;
            }

            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
        Self { hwnd, id: 1 }
    }

    pub fn show_menu(&self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let add = |id: usize, label: PCWSTR| {
                let _ = AppendMenuW(menu, MF_STRING, id, label);
            };
            let sep = || {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            };

            add(CMD_OPEN_SETTINGS, w!("Mở Cài đặt Kage"));
            add(CMD_TOGGLE_HIDE, w!("Ẩn / Hiện Kage (Ctrl+Shift+K)"));
            sep();
            add(CMD_PET_CAT, w!("Vuốt mèo mướp (+XP)"));
            add(CMD_DRINK_WATER, w!("Uống nước (+1 ly)"));
            add(CMD_CYCLE_SCENE, w!("Đổi không gian nền Dojo"));
            sep();
            add(CMD_POMODORO_TOGGLE, w!("Pomodoro: Bắt đầu / Tạm dừng"));
            add(CMD_POMODORO_RESET, w!("Pomodoro: Đặt lại"));
            sep();
            add(CMD_PREVIEW_BOUNCE, w!("Thử hiệu ứng nảy Spring"));
            add(CMD_TEST_NOTIFY, w!("Thử thông báo Zalo / AI"));
            add(CMD_TEST_GAMEPAD, w!("Thử kết nối Vader 5 Pro"));
            add(CMD_TEST_HEADSET, w!("Thử kết nối Tai nghe"));
            add(CMD_TEST_HYDRATION, w!("Thử nhắc uống nước"));
            sep();
            add(CMD_OPEN_CHIBI_DIR, w!("Mở thư mục GIF Chibi riêng"));
            add(CMD_RELOAD_CHIBI, w!("Tải lại bộ GIF Chibi"));
            sep();
            add(CMD_EXIT, w!("Thoát Kage"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: self.id,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}
