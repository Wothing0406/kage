use crossbeam_channel::Sender;
use qi_core::IslandCommand;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::{implement, w, PCWSTR};
use windows::Win32::Foundation::{BOOL, DV_E_FORMATETC, E_NOTIMPL, E_UNEXPECTED, HANDLE, HWND, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, DVASPECT_CONTENT, FORMATETC,
    STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, DROPEFFECT,
    DROPEFFECT_COPY,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DragQueryFileW, SHFileOperationW, DROPFILES, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT,
    FO_DELETE, HDROP, SHFILEOPSTRUCTW,
};

const CF_DIB_ID: u32 = 8;
const CF_UNICODETEXT_ID: u32 = 13;
const CF_HDROP_ID: u32 = 15;

fn save_dib_to_bmp(dib_bytes: &[u8]) -> Option<(PathBuf, String)> {
    if dib_bytes.len() < 40 {
        return None;
    }
    let header_sz = u32::from_le_bytes(dib_bytes[0..4].try_into().ok()?) as usize;
    let width = i32::from_le_bytes(dib_bytes[4..8].try_into().ok()?).abs();
    let height = i32::from_le_bytes(dib_bytes[8..12].try_into().ok()?).abs();
    let bit_count = u16::from_le_bytes(dib_bytes[14..16].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib_bytes[32..36].try_into().ok()?) as usize;
    let palette_entries = if clr_used > 0 {
        clr_used
    } else if bit_count <= 8 {
        1usize << bit_count
    } else {
        0
    };
    let pixel_offset = (14 + header_sz + palette_entries * 4) as u32;
    let file_size = (14 + dib_bytes.len()) as u32;

    let dir = std::env::temp_dir().join("KageClipboard");
    let _ = std::fs::create_dir_all(&dir);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("clip_{ts}.bmp"));

    let mut bmp = Vec::with_capacity(file_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib_bytes);

    std::fs::write(&path, bmp).ok()?;
    Some((path, format!("{width}×{height}")))
}

fn alloc_hglobal_bytes(bytes: &[u8]) -> Option<windows::Win32::Foundation::HGLOBAL> {
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hmem);
        Some(hmem)
    }
}

fn build_hdrop_bytes(path: &Path) -> Vec<u8> {
    let mut wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    wide.push(0);
    wide.push(0);

    let header_size = std::mem::size_of::<DROPFILES>();
    let mut buf = vec![0u8; header_size + wide.len() * 2];
    let df = DROPFILES {
        pFiles: header_size as u32,
        pt: Default::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    unsafe {
        std::ptr::write(buf.as_mut_ptr() as *mut DROPFILES, df);
        std::ptr::copy_nonoverlapping(
            wide.as_ptr() as *const u8,
            buf.as_mut_ptr().add(header_size),
            wide.len() * 2,
        );
    }
    buf
}

fn build_utf16_bytes(text: &str) -> Vec<u8> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let mut buf = Vec::with_capacity(wide.len() * 2);
    for u in wide {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf
}

/// Copies a real file path onto the Windows Clipboard (`CF_HDROP`) so Ctrl+V pastes the actual file!
pub fn copy_file_to_clipboard(path: &Path) -> bool {
    let bytes = build_hdrop_bytes(path);
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = if let Some(hmem) = alloc_hglobal_bytes(&bytes) {
            SetClipboardData(CF_HDROP_ID, HANDLE(hmem.0)).is_ok()
        } else {
            false
        };
        let _ = CloseClipboard();
        ok
    }
}

/// Copies plain UTF-16 text onto the Windows Clipboard (`CF_UNICODETEXT`).
pub fn copy_text_to_clipboard(text: &str) -> bool {
    let bytes = build_utf16_bytes(text);
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = if let Some(hmem) = alloc_hglobal_bytes(&bytes) {
            SetClipboardData(CF_UNICODETEXT_ID, HANDLE(hmem.0)).is_ok()
        } else {
            false
        };
        let _ = CloseClipboard();
        ok
    }
}

/// Opens the file or reveals it with Windows default handler.
pub fn open_file(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// Safely sends a file to Windows Recycle Bin (`FOF_ALLOWUNDO`) — never permanently wipes without undo!
pub fn recycle_file(path: &Path) -> bool {
    let mut wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    wide.push(0);
    wide.push(0);

    unsafe {
        let mut op = SHFILEOPSTRUCTW {
            hwnd: HWND::default(),
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            pTo: PCWSTR::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16,
            ..Default::default()
        };
        SHFileOperationW(&mut op) == 0
    }
}

/// Lightweight clipboard history watcher: checks `GetClipboardSequenceNumber()` every 700ms (~0% CPU).
/// Automatically ignores content marked by password managers (`ExcludeClipboardContentFromMonitorProcessing`).
pub fn spawn_clipboard_monitor(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("qi-clipboard".into())
        .spawn(move || {
            let exclude_fmt = unsafe {
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))
            };
            let mut last_seq = unsafe { GetClipboardSequenceNumber() };

            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(700));
                let seq = unsafe { GetClipboardSequenceNumber() };
                if seq == last_seq {
                    continue;
                }
                last_seq = seq;

                unsafe {
                    if exclude_fmt != 0 && IsClipboardFormatAvailable(exclude_fmt).is_ok() {
                        continue; // Skip password managers!
                    }
                    if OpenClipboard(HWND::default()).is_err() {
                        continue;
                    }

                    if IsClipboardFormatAvailable(CF_HDROP_ID).is_ok() {
                        if let Ok(h) = GetClipboardData(CF_HDROP_ID) {
                            let hdrop = HDROP(h.0);
                            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                            let mut paths = Vec::new();
                            for i in 0..count.min(6) {
                                let len = DragQueryFileW(hdrop, i, None);
                                if len > 0 {
                                    let mut buf = vec![0u16; len as usize + 1];
                                    let written = DragQueryFileW(hdrop, i, Some(&mut buf));
                                    if written > 0 {
                                        paths.push(PathBuf::from(String::from_utf16_lossy(
                                            &buf[..written as usize],
                                        )));
                                    }
                                }
                            }
                            if !paths.is_empty() {
                                let _ = cmd_tx.send(IslandCommand::PushClipboardFiles(paths));
                            }
                        }
                    } else if IsClipboardFormatAvailable(CF_DIB_ID).is_ok() {
                        if let Ok(h) = GetClipboardData(CF_DIB_ID) {
                            let hglob = windows::Win32::Foundation::HGLOBAL(h.0);
                            let sz = windows::Win32::System::Memory::GlobalSize(hglob);
                            if (40..=24 * 1024 * 1024).contains(&sz) {
                                let ptr = GlobalLock(hglob) as *const u8;
                                if !ptr.is_null() {
                                    let slice = std::slice::from_raw_parts(ptr, sz);
                                    let saved = save_dib_to_bmp(slice);
                                    let _ = GlobalUnlock(hglob);
                                    if let Some((path, dims_label)) = saved {
                                        let _ = cmd_tx.send(IslandCommand::PushClipboardImage {
                                            path,
                                            dims_label,
                                        });
                                    }
                                }
                            }
                        }
                    } else if IsClipboardFormatAvailable(CF_UNICODETEXT_ID).is_ok() {
                        if let Ok(h) = GetClipboardData(CF_UNICODETEXT_ID) {
                            let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(h.0)) as *const u16;
                            if !ptr.is_null() {
                                let mut len = 0usize;
                                while len < 4096 && *ptr.add(len) != 0 {
                                    len += 1;
                                }
                                let slice = std::slice::from_raw_parts(ptr, len);
                                let text = String::from_utf16_lossy(slice);
                                let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(h.0));
                                if !text.trim().is_empty() {
                                    let _ = cmd_tx.send(IslandCommand::PushClipboardText(text));
                                }
                            }
                        }
                    }

                    let _ = CloseClipboard();
                }
            }
        })
        .ok();
}

// --- Outgoing OLE Drag-and-Drop (`DoDragDrop`) so users can drag Files or Text straight into any app! ---

#[implement(IDropSource)]
struct SimpleDropSource;

impl IDropSource_Impl for SimpleDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> windows::core::HRESULT {
        if fescapepressed.as_bool() {
            return windows::Win32::Foundation::DRAGDROP_S_CANCEL;
        }
        // MK_LBUTTON == 1
        if (grfkeystate.0 & 1) == 0 {
            return windows::Win32::Foundation::DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> windows::core::HRESULT {
        windows::Win32::Foundation::DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDataObject)]
struct SimpleDataObject {
    format_id: u16,
    bytes: Vec<u8>,
}

impl IDataObject_Impl for SimpleDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        let fmt = unsafe { &*pformatetcin };
        if fmt.cfFormat != self.format_id || (fmt.tymed & TYMED_HGLOBAL.0 as u32) == 0 {
            return Err(DV_E_FORMATETC.into());
        }
        let hmem = alloc_hglobal_bytes(&self.bytes).ok_or(E_UNEXPECTED)?;
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hmem },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        })
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> windows::core::HRESULT {
        let fmt = unsafe { &*pformatetc };
        if fmt.cfFormat == self.format_id
            && (fmt.tymed & TYMED_HGLOBAL.0 as u32) != 0
            && fmt.dwAspect == DVASPECT_CONTENT.0
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        _pformatetcout: *mut FORMATETC,
    ) -> windows::core::HRESULT {
        S_FALSE
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, _dwdirection: u32) -> windows::core::Result<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Option<&IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _dwconnection: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<windows::Win32::System::Com::IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

/// Initiates a real Windows OLE Drag-and-Drop operation for a file or copied text snippet.
/// Drop directly into VS Code, Chrome, Zalo, Discord, Explorer, Notepad, etc.
pub fn start_drag_out(path: Option<&Path>, text: Option<&str>) {
    let (format_id, bytes) = if let Some(t) = text {
        (CF_UNICODETEXT_ID as u16, build_utf16_bytes(t))
    } else if let Some(p) = path {
        (CF_HDROP_ID as u16, build_hdrop_bytes(p))
    } else {
        return;
    };

    unsafe {
        let _ = OleInitialize(None);
        let data_obj: IDataObject = SimpleDataObject { format_id, bytes }.into();
        let drop_src: IDropSource = SimpleDropSource.into();
        let mut effect = DROPEFFECT::default();
        let _ = DoDragDrop(&data_obj, &drop_src, DROPEFFECT_COPY, &mut effect);
        OleUninitialize();
    }
}
