//! Lightweight on-demand inline webcam capture using native WinRT `MediaCapture` + `MediaFrameReader`.
//! Zero external crates (no OpenCV/FFmpeg/nokhwa): opens ONLY when user clicks `CAM BẬT`,
//! downscales & center-crops (mirrored) to `128x68` RGBA (~15 FPS), and closes immediately on `TẮT`.

use crossbeam_channel::Sender;
use qi_core::IslandCommand;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameSourceKind};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
    StreamingCaptureMode,
};
use windows::Storage::Streams::{Buffer, DataReader};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

pub const CAM_OUT_W: u32 = 128;
pub const CAM_OUT_H: u32 = 68;

static CAM_ACTIVE: AtomicBool = AtomicBool::new(false);
static CAM_STOP: AtomicBool = AtomicBool::new(false);

pub fn is_camera_running() -> bool {
    CAM_ACTIVE.load(Ordering::Relaxed)
}

pub fn stop_camera() {
    CAM_STOP.store(true, Ordering::Relaxed);
    CAM_ACTIVE.store(false, Ordering::Relaxed);
}

/// Center-crops, mirrors horizontally, and downscales a BGRA8 frame to `dst_w × dst_h` RGBA8 (uncompressed).
pub fn downscale_mirror_bgra_to_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let src_aspect = src_w as f32 / src_h as f32;
    let dst_aspect = dst_w as f32 / dst_h as f32;

    let (crop_w, crop_h, off_x, off_y) = if src_aspect > dst_aspect {
        let cw = (src_h as f32 * dst_aspect).round().max(1.0) as u32;
        let ox = src_w.saturating_sub(cw) / 2;
        (cw, src_h, ox, 0)
    } else {
        let ch = (src_w as f32 / dst_aspect).round().max(1.0) as u32;
        let oy = src_h.saturating_sub(ch) / 2;
        (src_w, ch, 0, oy)
    };

    let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
    for dy in 0..dst_h {
        let sy = (off_y + (dy * crop_h) / dst_h).min(src_h - 1);
        for dx in 0..dst_w {
            // Mirror horizontally so the widget behaves like a natural desk mirror.
            let mx = dst_w - 1 - dx;
            let sx = (off_x + (mx * crop_w) / dst_w).min(src_w - 1);
            let si = ((sy * src_w + sx) * 4) as usize;
            let di = ((dy * dst_w + dx) * 4) as usize;
            if si + 3 < src.len() {
                out[di] = src[si + 2];     // R
                out[di + 1] = src[si + 1]; // G
                out[di + 2] = src[si];     // B
                out[di + 3] = 255;         // A
            }
        }
    }
    out
}

fn run_capture(cmd_tx: Sender<IslandCommand>, stop: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let ok = (|| -> Option<()> {
        let settings = MediaCaptureInitializationSettings::new().ok()?;
        settings.SetStreamingCaptureMode(StreamingCaptureMode::Video).ok()?;
        settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu).ok()?;

        let capture = MediaCapture::new().ok()?;
        capture
            .InitializeWithSettingsAsync(&settings)
            .ok()?
            .get()
            .ok()?;

        let sources = capture.FrameSources().ok()?;
        let mut chosen_source = None;
        for pair in sources {
            if let Ok(src) = pair.Value() {
                if let Ok(info) = src.Info() {
                    if info.SourceKind().ok() == Some(MediaFrameSourceKind::Color) {
                        chosen_source = Some(src);
                        break;
                    }
                }
            }
        }
        let source = chosen_source?;
        let reader: MediaFrameReader = capture
            .CreateFrameReaderAsync(&source)
            .ok()?
            .get()
            .ok()?;

        reader.StartAsync().ok()?.get().ok()?;

        while !stop.load(Ordering::Relaxed) && !CAM_STOP.load(Ordering::Relaxed) {
            if let Ok(frame) = reader.TryAcquireLatestFrame() {
                if let Ok(vmf) = frame.VideoMediaFrame() {
                    if let Ok(sb) = vmf.SoftwareBitmap() {
                        let bgra = match sb.BitmapPixelFormat().ok() {
                            Some(BitmapPixelFormat::Bgra8) => sb,
                            _ => match SoftwareBitmap::ConvertWithAlpha(
                                &sb,
                                BitmapPixelFormat::Bgra8,
                                BitmapAlphaMode::Ignore,
                            ) {
                                Ok(c) => c,
                                Err(_) => {
                                    let _ = frame.Close();
                                    thread::sleep(Duration::from_millis(66));
                                    continue;
                                }
                            },
                        };
                        let sw = bgra.PixelWidth().unwrap_or(0) as u32;
                        let sh = bgra.PixelHeight().unwrap_or(0) as u32;
                        let byte_len = sw.saturating_mul(sh).saturating_mul(4);
                        if byte_len > 0 && byte_len <= 32 * 1024 * 1024 {
                            if let Ok(buf) = Buffer::Create(byte_len) {
                                if bgra.CopyToBuffer(&buf).is_ok() {
                                    if let Ok(rdr) = DataReader::FromBuffer(&buf) {
                                        let mut raw = vec![0u8; byte_len as usize];
                                        if rdr.ReadBytes(&mut raw).is_ok() {
                                            let rgba = downscale_mirror_bgra_to_rgba(
                                                &raw, sw, sh, CAM_OUT_W, CAM_OUT_H,
                                            );
                                            let _ = cmd_tx.send(IslandCommand::UpdateCamFrame(Some((
                                                CAM_OUT_W,
                                                CAM_OUT_H,
                                                rgba,
                                            ))));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = frame.Close();
            }
            thread::sleep(Duration::from_millis(66));
        }

        let _ = reader.StopAsync().and_then(|op| op.get());
        let _ = reader.Close();
        let _ = capture.Close();
        Some(())
    })();

    if ok.is_none() {
        let _ = cmd_tx.send(IslandCommand::SetCamOn(false));
    } else {
        let _ = cmd_tx.send(IslandCommand::UpdateCamFrame(None));
    }
    CAM_ACTIVE.store(false, Ordering::Relaxed);

    unsafe {
        CoUninitialize();
    }
}

pub fn start_camera(cmd_tx: Sender<IslandCommand>, app_stop: Arc<AtomicBool>) {
    if CAM_ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    CAM_STOP.store(false, Ordering::Relaxed);
    thread::Builder::new()
        .name("qi-camera".into())
        .spawn(move || run_capture(cmd_tx, app_stop))
        .ok();
}

#[cfg(test)]
mod tests {
    use super::downscale_mirror_bgra_to_rgba;

    #[test]
    fn mirrors_and_converts_bgra_to_rgba() {
        // 2x1 BGRA: left pixel = blue (255,0,0,255), right pixel = red (0,0,255,255)
        let src = [255, 0, 0, 255, 0, 0, 255, 255];
        let out = downscale_mirror_bgra_to_rgba(&src, 2, 1, 2, 1);
        // Mirrored RGBA: left pixel should now be red (255,0,0,255), right pixel blue (0,0,255,255)
        assert_eq!(&out[0..4], &[255, 0, 0, 255]);
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
    }
}
