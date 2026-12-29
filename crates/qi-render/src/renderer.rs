use crate::sprite_atlas::{AvatarPose, ChibiSpriteAtlas};
use crate::text::{draw_text_with_fallback, FontPack, TextAlign};
use crate::theme::{
    rgba, ThemeColors, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_RED, GOOGLE_YELLOW, ON_PRIMARY,
    ON_SURFACE, ON_SURFACE_VAR, OUTLINE_VARIANT, PRIMARY_M3, SURFACE_HIGH,
};
use qi_core::{
    AppConfig, CatAction, DeckPage, IslandMode, IslandSnapshot, MediaKind, PeripheralKind,
    PomodoroPhase, RestingLabel, ToastPayload,
};
use std::ffi::c_void;
use tiny_skia::{
    Color, FillRule, FilterQuality, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Transform,
};
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitAction {
    PillBody,
    PokeCat,
    SelectPage(DeckPage),
    CycleScene,
    PetCat,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    OpenMediaApp,
    OpenVideoMini,
    CloseVideoMini,
    ServerOpenSsh,
    ServerOpenConfig,
    ServerLogs(usize),
    ServerRestart(usize),
    OpenToastSource,
    OpenNotifHistory(usize),
    ClearNotifHistory,
    ToggleWinToasts,
    ShelfCopy(usize),
    ShelfOpen(usize),
    ShelfDelete(usize),
    ShelfDragItem(usize),
    ShelfClear,
    HydrationDone,
    HydrationSnooze,
    PomodoroToggle,
    PomodoroReset,
    ToggleCamWidget,
    CallAnswer,
    CallDecline,
    CollapseToDormant,
    ToggleHide,
    OpenSettings,
}

#[derive(Debug, Clone, Copy)]
pub struct HitRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub action: HitAction,
}

impl HitRect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// 100% Pixel-Art Japanese × Google Developer Neo HiDPI Renderer (`tiny-skia` + `UpdateLayeredWindow`).
pub struct IslandRenderer {
    hwnd: HWND,
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    old_obj: HGDIOBJ,
    dib_bits: *mut u8,
    pixmap: Pixmap,
    fonts: FontPack,
    pub chibi_atlas: ChibiSpriteAtlas,
    cached_video_seq: u64,
    cached_video_pix: Option<Pixmap>,
    cached_qr_text: String,
    cached_qr_pix: Option<Pixmap>,
    thumb_cache: std::collections::HashMap<std::path::PathBuf, Option<Pixmap>>,
    pub dpi_scale: f32,
    pub logical_w: f32,
    pub logical_h: f32,
    pub surface_w: u32,
    pub surface_h: u32,
    pub last_pill_rect: RectF,
    pub last_dormant: bool,
    pub hit_rects: Vec<HitRect>,
}

impl IslandRenderer {
    pub fn new(hwnd: HWND, logical_w: u32, logical_h: u32, dpi_scale: f32) -> Result<Self, String> {
        let dpi = dpi_scale.clamp(1.0, 2.5);
        let phys_w = (logical_w as f32 * dpi).round() as u32;
        let phys_h = (logical_h as f32 * dpi).round() as u32;

        unsafe {
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return Err("CreateCompatibleDC failed".into());
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: phys_w as i32,
                    biHeight: -(phys_h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib_bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
            let old_obj = SelectObject(mem_dc, dib_bmp);

            let pixmap = Pixmap::new(phys_w, phys_h).ok_or("Pixmap alloc failed")?;
            let fonts = FontPack::load_windows_fonts();
            let chibi_atlas = ChibiSpriteAtlas::load_all();

            Ok(Self {
                hwnd,
                mem_dc,
                dib_bmp,
                old_obj,
                dib_bits: bits as *mut u8,
                pixmap,
                fonts,
                chibi_atlas,
                cached_video_seq: 0,
                cached_video_pix: None,
                cached_qr_text: String::new(),
                cached_qr_pix: None,
                thumb_cache: std::collections::HashMap::new(),
                dpi_scale: dpi,
                logical_w: logical_w as f32,
                logical_h: logical_h as f32,
                surface_w: phys_w,
                surface_h: phys_h,
                last_pill_rect: RectF::default(),
                last_dormant: false,
                hit_rects: Vec::new(),
            })
        }
    }

    pub fn reload_chibi(&mut self) {
        self.chibi_atlas.reload();
    }

    pub fn hit_test(&self, px: f32, py: f32) -> Option<HitAction> {
        let lx = px / self.dpi_scale;
        let ly = py / self.dpi_scale;
        for hr in self.hit_rects.iter().rev() {
            if hr.contains(lx, ly) {
                return Some(hr.action);
            }
        }
        None
    }

    pub fn is_inside_pill(&self, px: f32, py: f32) -> bool {
        let lx = px / self.dpi_scale;
        let ly = py / self.dpi_scale;
        let r = self.last_pill_rect;
        if self.last_dormant {
            // Strict top-edge 160x10 strip so browser tabs below are NEVER blocked!
            return lx >= r.left && lx <= r.right && (0.0..=10.0).contains(&ly);
        }
        lx >= r.left - 8.0 && lx <= r.right + 8.0 && ly >= (r.top - 26.0).max(0.0) && ly <= r.bottom + 8.0
    }

    /// Headless PNG snapshot (used by visual verification tests).
    pub fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
        self.pixmap.save_png(path).map_err(|e| e.to_string())
    }

    fn resolve_avatar_pose(snap: &IslandSnapshot) -> AvatarPose {
        if snap.pomodoro.running
            || snap.antigravity.is_running
            || snap.page == DeckPage::Ai
            || snap.page == DeckPage::Tasks
        {
            AvatarPose::Coding
        } else {
            AvatarPose::Matcha
        }
    }

    pub fn advance_sprite(&mut self, snap: &IslandSnapshot, dt: f32) -> bool {
        let (cat_act, pose) = if snap.page == DeckPage::Tasks && !snap.cam_on {
            if snap.pomodoro.running {
                (CatAction::Sit, AvatarPose::Coding)
            } else {
                (CatAction::Walk, AvatarPose::Matcha)
            }
        } else {
            (snap.cat.action, Self::resolve_avatar_pose(snap))
        };
        self.chibi_atlas.advance(cat_act, pose, dt)
    }

    #[inline]
    fn s(&self, v: f32) -> f32 {
        v * self.dpi_scale
    }

    pub fn render(&mut self, snap: &IslandSnapshot, cfg: &AppConfig) {
        self.render_internal(snap, cfg);
        self.present_layered();
    }

    pub fn render_internal(&mut self, snap: &IslandSnapshot, cfg: &AppConfig) {
        self.hit_rects.clear();
        self.pixmap.fill(Color::TRANSPARENT);

        let theme = ThemeColors::from_theme(cfg.accent_theme, cfg.background_opacity);
        let layout = snap.layout;

        let pill_w = layout.width.min(self.logical_w - 24.0);
        let pill_h = layout.height.min(self.logical_h - 38.0);
        let left = ((self.logical_w - pill_w) * 0.5).round();
        // Flush with top edge (y=0) when dormant (160x3), glides down smoothly when peeking/expanded.
        let rise = ((pill_h - 3.0) / 37.0).clamp(0.0, 1.0);
        let top = (18.0 * rise + layout.pull_offset_y).round();
        self.last_dormant = snap.mode == IslandMode::Dormant;
        let rect = RectF {
            left,
            top,
            right: left + pill_w,
            bottom: top + pill_h,
        };
        self.last_pill_rect = rect;

        if snap.mode == IslandMode::Dormant && pill_h < 12.0 {
            self.draw_dormant_rail(rect, layout.opacity, snap.glow_phase);
            return;
        }

        if layout.opacity > 0.02 {
            self.hit_rects.push(HitRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
                action: HitAction::PillBody,
            });

            // 1. Crisp 2px stepped Pixel-Game drop shadow
            self.draw_pixel_frame_fill(
                rect.left + 4.0,
                rect.top + 4.0,
                pill_w,
                pill_h,
                rgba(0, 0, 0, (125.0 * layout.opacity) as u8),
            );

            // 2. Stepped Pixel Window Base (#0B0E17 Obsidian)
            let bg_a = ((cfg.background_opacity.clamp(0.90, 0.99) * 255.0) * layout.opacity) as u8;
            self.draw_pixel_frame_fill(rect.left, rect.top, pill_w, pill_h, rgba(11, 14, 23, bg_a));

            // 3. Full-bleed 16-bit Japanese Developer Room pixel background inside Expanded Deck!
            if snap.mode == IslandMode::ExpandedDeck {
                self.draw_dojo_bg_image(rect, layout.opacity);
                // Falling pixel sakura petals across the whole room!
                for i in 0..5 {
                    let p = (snap.glow_phase + i as f32 * 0.20) % 1.0;
                    let px = rect.left + 20.0 + ((i as f32 * 84.0 + p * 60.0) % (pill_w - 40.0));
                    let py = rect.top + 12.0 + p * (pill_h - 32.0);
                    self.fill_px(px, py, 3.0, 2.0, rgba(244, 143, 177, (205.0 * layout.opacity) as u8));
                }
            }

            // 4. Double-line 100% Pixel-Art Game Frame Border + 4 Google Dev Pixel Corner Studs!
            self.draw_pixel_frame_border(
                rect.left,
                rect.top,
                pill_w,
                pill_h,
                rgba(62, 74, 102, (235.0 * layout.opacity) as u8),
                rgba(255, 255, 255, (42.0 * layout.opacity) as u8),
            );
            // 4 tiny crisp Google Developer corner pixels (Blue · Green · Yellow · Red)
            let a_stud = (235.0 * layout.opacity) as u8;
            self.fill_px(rect.left + 4.0, rect.top + 4.0, 3.0, 3.0, rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], a_stud));
            self.fill_px(rect.right - 7.0, rect.top + 4.0, 3.0, 3.0, rgba(GOOGLE_GREEN[0], GOOGLE_GREEN[1], GOOGLE_GREEN[2], a_stud));
            self.fill_px(rect.left + 4.0, rect.bottom - 7.0, 3.0, 3.0, rgba(GOOGLE_YELLOW[0], GOOGLE_YELLOW[1], GOOGLE_YELLOW[2], a_stud));
            self.fill_px(rect.right - 7.0, rect.bottom - 7.0, 3.0, 3.0, rgba(GOOGLE_RED[0], GOOGLE_RED[1], GOOGLE_RED[2], a_stud));

            // 5. Mode content
            if layout.content_opacity > 0.05 {
                match snap.mode {
                    IslandMode::CompactIdle => self.draw_resting_pill(snap, cfg, &theme, rect),
                    IslandMode::CompactMedia => self.draw_compact_media(snap, cfg, &theme, rect),
                    IslandMode::CompactPomodoro => {
                        self.draw_compact_pomodoro(snap, cfg, &theme, rect)
                    }
                    IslandMode::ToastNotification => {
                        self.draw_toast_notification(snap, cfg, &theme, rect)
                    }
                    IslandMode::ToastPeripheral => {
                        self.draw_toast_peripheral(snap, cfg, &theme, rect)
                    }
                    IslandMode::ToastVolume => self.draw_toast_volume(snap, &theme, rect),
                    IslandMode::HydrationPrompt => {
                        self.draw_hydration_prompt(snap, cfg, &theme, rect)
                    }
                    IslandMode::ExpandedDeck => self.draw_expanded_deck(snap, cfg, &theme, rect),
                    IslandMode::Hidden | IslandMode::Dormant => {}
                }
            }
        }
    }

    /// Sleeping hairline: 4 Google-color pixel segments + a slow breathing glow. Nothing else.
    fn draw_dormant_rail(&mut self, rect: RectF, op: f32, phase: f32) {
        let w = rect.right - rect.left;
        let h = (rect.bottom - rect.top).max(3.0);
        let breathe = 0.55 + 0.45 * (phase * std::f32::consts::TAU).sin().abs();
        self.fill_px(rect.left, rect.top, w, h, rgba(11, 14, 23, (230.0 * op) as u8));
        let cols = [GOOGLE_BLUE, GOOGLE_RED, GOOGLE_YELLOW, GOOGLE_GREEN];
        let seg = (w - 8.0) / 4.0;
        for (i, c) in cols.iter().enumerate() {
            self.fill_px(
                rect.left + 4.0 + i as f32 * seg,
                rect.top + h * 0.5 - 1.0,
                seg - 3.0,
                2.0,
                rgba(c[0], c[1], c[2], (235.0 * op * breathe) as u8),
            );
        }
    }

    fn draw_dojo_bg_image(&mut self, rect: RectF, op: f32) {
        let Some(bg) = self.chibi_atlas.bg_dojo.as_ref() else {
            return;
        };
        let sx = self.s(rect.right - rect.left - 4.0) / bg.width() as f32;
        let sy = self.s(rect.bottom - rect.top - 4.0) / bg.height() as f32;
        let paint = PixmapPaint {
            opacity: op,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: FilterQuality::Nearest, // 100% crisp 16-bit pixel background!
        };
        let xf = Transform::from_scale(sx, sy).post_translate(self.s(rect.left + 2.0), self.s(rect.top + 2.0));

        if let Some(mut mask) = Mask::new(self.surface_w, self.surface_h) {
            if let Some(p) = pixel_stepped_path(
                self.s(rect.left + 2.0),
                self.s(rect.top + 2.0),
                self.s(rect.right - rect.left - 4.0),
                self.s(rect.bottom - rect.top - 4.0),
                self.s(6.0),
            ) {
                mask.fill_path(&p, FillRule::Winding, false, Transform::identity());
                self.pixmap
                    .draw_pixmap(0, 0, bg.as_ref(), &paint, xf, Some(&mask));
                return;
            }
        }
        self.pixmap.draw_pixmap(0, 0, bg.as_ref(), &paint, xf, None);
    }

    fn present_layered(&self) {
        unsafe {
            let src = self.pixmap.data();
            let dst = std::slice::from_raw_parts_mut(self.dib_bits, src.len());
            for (d, s) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0.iter())
            {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }

            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: self.surface_w as i32,
                cy: self.surface_h as i32,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let _ = UpdateLayeredWindow(
                self.hwnd,
                HDC::default(),
                None,
                Some(&sz),
                self.mem_dc,
                Some(&pt_src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn draw_pixel_frame_fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if let Some(p) = pixel_stepped_path(self.s(x), self.s(y), self.s(w), self.s(h), self.s(6.0))
        {
            let mut paint = Paint::default();
            paint.set_color(color);
            paint.anti_alias = false;
            self.pixmap
                .fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    fn draw_pixel_frame_border(&mut self, x: f32, y: f32, w: f32, h: f32, outer: Color, inner: Color) {
        let b = 2.0;
        let c = 6.0;
        // Top & Bottom outer pixel rails
        self.fill_px(x + c, y, w - c * 2.0, b, outer);
        self.fill_px(x + c, y + h - b, w - c * 2.0, b, outer);
        // Left & Right outer pixel rails
        self.fill_px(x, y + c, b, h - c * 2.0, outer);
        self.fill_px(x + w - b, y + c, b, h - c * 2.0, outer);
        // Stepped pixel corners (classic 16-bit RPG / Tamagotchi bevel!)
        for (cx, cy) in [
            (x + 2.0, y + 2.0),
            (x + 4.0, y + 2.0),
            (x + 2.0, y + 4.0),
            (x + w - 4.0, y + 2.0),
            (x + w - 6.0, y + 2.0),
            (x + w - 4.0, y + 4.0),
            (x + 2.0, y + h - 4.0),
            (x + 4.0, y + h - 4.0),
            (x + 2.0, y + h - 6.0),
            (x + w - 4.0, y + h - 4.0),
            (x + w - 6.0, y + h - 4.0),
            (x + w - 4.0, y + h - 6.0),
        ] {
            self.fill_px(cx, cy, 2.0, 2.0, outer);
        }
        // Subtle 1px inner top highlight
        self.fill_px(x + c + 2.0, y + 2.0, w - (c + 2.0) * 2.0, 1.5, inner);
    }

    fn fill_px(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let px = self.s(x).round();
        let py = self.s(y).round();
        let pw = self.s(w).round().max(1.0);
        let ph = self.s(h).round().max(1.0);
        if let Some(rect) = tiny_skia::Rect::from_xywh(px, py, pw, ph) {
            let mut paint = Paint::default();
            paint.set_color(color);
            paint.anti_alias = false;
            self.pixmap
                .fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    /// Draws a chunky segmented Pixel-Art Progress Bar (100% pixel game vibe!)
    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_bar(&mut self, x: f32, y: f32, w: f32, h: f32, frac: f32, color: [u8; 3], op: f32) {
        self.fill_px(x, y, w, h, rgba(16, 20, 30, (230.0 * op) as u8));
        self.fill_px(x, y, w, 1.0, rgba(58, 68, 92, (200.0 * op) as u8));
        self.fill_px(x, y + h - 1.0, w, 1.0, rgba(58, 68, 92, (200.0 * op) as u8));
        let inner_w = (w - 4.0).max(4.0);
        let fill_w = inner_w * frac.clamp(0.0, 1.0);
        let step = 6.0_f32;
        let mut cx = x + 2.0;
        while cx < x + 2.0 + fill_w {
            let seg_w = (step - 1.5).min(x + 2.0 + fill_w - cx);
            if seg_w > 1.0 {
                self.fill_px(cx, y + 2.0, seg_w, (h - 4.0).max(2.0), rgba(color[0], color[1], color[2], (245.0 * op) as u8));
            }
            cx += step;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_ui(
        &mut self,
        bold: bool,
        mono: bool,
        text: &str,
        size_logical: f32,
        x: f32,
        y_center: f32,
        max_w: f32,
        align: TextAlign,
        color: [u8; 3],
        op: f32,
    ) {
        // VT323 has a small x-height, Chakra Petch is compact: bump both for effortless reading.
        let boost = if mono { 1.38 } else { 1.14 };
        let (sz, sx, sy, mw) = (
            self.s(size_logical * boost),
            self.s(x),
            self.s(y_center),
            self.s(max_w),
        );
        let font = if mono {
            &self.fonts.mono
        } else if bold {
            &self.fonts.ui_bold
        } else {
            &self.fonts.ui_regular
        };
        draw_text_with_fallback(
            &mut self.pixmap.as_mut(),
            font,
            self.fonts.fallback.as_ref(),
            text,
            sz,
            sx,
            sy,
            mw,
            align,
            color,
            op,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_cat(
        &mut self,
        action: CatAction,
        cx: f32,
        bottom_y: f32,
        logical_scale: f32,
        facing_right: bool,
        op: f32,
        register_poke_hit: bool,
    ) {
        let Some(sprite) = self.chibi_atlas.cat_frame(action) else {
            return;
        };
        let eff_scale = logical_scale * self.dpi_scale;
        let sw_l = sprite.width() as f32 * logical_scale;
        let sh_l = sprite.height() as f32 * logical_scale;
        let left_l = cx - sw_l * 0.5;
        let top_l = bottom_y - sh_l;

        let paint = PixmapPaint {
            opacity: op,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };

        let left_p = self.s(left_l).round();
        let top_p = self.s(top_l).round();
        let sw_p = self.s(sw_l);

        let xf = if facing_right {
            Transform::from_scale(eff_scale, eff_scale).post_translate(left_p, top_p)
        } else {
            Transform::from_scale(-eff_scale, eff_scale).post_translate(left_p + sw_p, top_p)
        };

        self.pixmap
            .draw_pixmap(0, 0, sprite.as_ref(), &paint, xf, None);

        if register_poke_hit {
            self.hit_rects.push(HitRect {
                left: left_l - 6.0,
                top: top_l - 6.0,
                right: left_l + sw_l + 6.0,
                bottom: bottom_y + 6.0,
                action: HitAction::PokeCat,
            });
        }
    }

    /// Draws YOUR custom 16-bit Pixel Avatar working at the desk (coding or sipping matcha!)
    fn draw_pixel_avatar(
        &mut self,
        pose: AvatarPose,
        cx: f32,
        bottom_y: f32,
        logical_scale: f32,
        op: f32,
        click_action: Option<HitAction>,
    ) {
        let Some(sprite) = self.chibi_atlas.avatar_frame(pose) else {
            return;
        };
        let eff_scale = logical_scale * self.dpi_scale;
        let sw_l = sprite.width() as f32 * logical_scale;
        let sh_l = sprite.height() as f32 * logical_scale;
        let left_l = cx - sw_l * 0.5;
        let top_l = bottom_y - sh_l;

        let paint = PixmapPaint {
            opacity: op,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };
        let xf = Transform::from_scale(eff_scale, eff_scale)
            .post_translate(self.s(left_l).round(), self.s(top_l).round());
        self.pixmap
            .draw_pixmap(0, 0, sprite.as_ref(), &paint, xf, None);

        if let Some(act) = click_action {
            self.hit_rects.push(HitRect {
                left: left_l,
                top: top_l,
                right: left_l + sw_l,
                bottom: bottom_y,
                action: act,
            });
        }
    }

    /// 01 · Resting Pill — Crisp Pixel Frame + Walking Pixel Mèo Mướp on top + KAGE & Clock
    fn draw_resting_pill(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let cy = (rect.top + rect.bottom) * 0.5;
        let op = snap.layout.content_opacity;

        self.draw_mini_lantern(rect.left + 12.0, cy - 5.5, op);

        let label = match cfg.resting_label {
            RestingLabel::ClockOnly => snap.time_text.clone(),
            RestingLabel::PcNameOnly => snap.pc_name.clone(),
            RestingLabel::PcNameAndClock => {
                if snap.pc_name.len() <= 10 {
                    format!("{} · {}", snap.pc_name, snap.time_text)
                } else {
                    format!("KAGE · {}", snap.time_text)
                }
            }
        };
        self.text_ui(
            true,
            true,
            &label,
            15.0,
            rect.left + 26.0,
            cy,
            rect.right - rect.left - 64.0,
            TextAlign::Center,
            theme.text_primary,
            op,
        );

        let dot_cols = if snap.antigravity.is_running {
            [GOOGLE_GREEN, GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_BLUE]
        } else {
            [GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_YELLOW, GOOGLE_RED]
        };
        for (i, c) in dot_cols.iter().enumerate() {
            self.fill_px(
                rect.right - 36.0 + i as f32 * 6.5,
                cy - 2.0,
                4.0,
                4.0,
                rgba(c[0], c[1], c[2], (245.0 * op) as u8),
            );
        }

        if cfg.modules.chibi_mascot {
            let track_l = rect.left + 32.0;
            let track_r = rect.right - 32.0;
            let cat_cx = if snap.cat.peeking_pull {
                (rect.left + rect.right) * 0.5
            } else {
                track_l + (track_r - track_l) * snap.cat.x_norm
            };
            let cat_bottom = if snap.cat.peeking_pull {
                rect.top + 16.0
            } else {
                rect.top + 11.0
            };
            self.draw_pixel_cat(
                snap.cat.action,
                cat_cx,
                cat_bottom,
                0.70,
                snap.cat.facing_right,
                op,
                true,
            );
        }

        if let Some(speech) = &snap.cat.speech {
            let bw = 196.0;
            let bx = (rect.left + rect.right - bw) * 0.5;
            let by = rect.bottom + 5.0;
            self.fill_px(bx, by, bw, 24.0, rgba(11, 14, 23, (245.0 * op) as u8));
            self.draw_pixel_frame_border(bx, by, bw, 24.0, rgba(66, 133, 244, (220.0 * op) as u8), rgba(255, 255, 255, 30));
            self.text_ui(true, false, speech, 12.5, bx + 6.0, by + 12.0, bw - 12.0, TextAlign::Center, PRIMARY_M3, op);
        }
    }

    fn draw_compact_media(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let cy = (rect.top + rect.bottom) * 0.5;
        let op = snap.layout.content_opacity;

        if cfg.modules.chibi_mascot {
            self.draw_pixel_cat(CatAction::Music, rect.left + 26.0, rect.bottom - 2.0, 0.66, true, op, true);
        }

        if let Some(m) = &snap.media {
            let (cur_lyric, _) = m.active_lyrics();
            let (text, color) = match cur_lyric {
                Some(line) => (line, PRIMARY_M3),
                None => (m.title.as_str(), theme.text_primary),
            };
            self.text_ui(true, false, text, 14.5, rect.left + 50.0, cy, rect.right - rect.left - 94.0, TextAlign::Left, color, op);
            self.draw_eq_bars(&m.eq_bars, rect.right - 38.0, cy, 17.0, 4, op);
        }
    }

    fn draw_compact_pomodoro(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let cy = (rect.top + rect.bottom) * 0.5;
        let op = snap.layout.content_opacity;

        if cfg.modules.chibi_mascot {
            self.draw_pixel_cat(CatAction::Sit, rect.left + 24.0, rect.bottom - 2.0, 0.62, true, op, true);
        }
        let accent = match snap.pomodoro.phase {
            PomodoroPhase::Focus => GOOGLE_BLUE,
            PomodoroPhase::Break => GOOGLE_GREEN,
            PomodoroPhase::Idle => theme.accent,
        };
        let mins = snap.pomodoro.remaining_secs / 60;
        let secs = snap.pomodoro.remaining_secs % 60;
        self.text_ui(true, true, &format!("{:02}:{:02}", mins, secs), 15.5, rect.left + 46.0, cy, 66.0, TextAlign::Left, theme.text_primary, op);

        let bar_l = rect.left + 114.0;
        let bar_w = (rect.right - 16.0 - bar_l).max(32.0);
        self.draw_pixel_bar(bar_l, cy - 4.0, bar_w, 8.0, snap.pomodoro.progress().clamp(0.06, 1.0), accent, op);
    }

    fn draw_expanded_deck(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        let sx = snap.layout.page_slide_x;

        // Top crisp pixel header bar with custom KageNeko Pixel Logo + title + live clock + [Ẩn]
        self.fill_px(rect.left + 6.0, rect.top + 3.0, rect.right - rect.left - 12.0, 20.0, rgba(9, 12, 20, (205.0 * op) as u8));
        self.draw_kage_logo(rect.left + 12.0, rect.top + 6.0, op);
        self.text_ui(true, true, "KAGENEKO", 11.8, rect.left + 30.0, rect.top + 13.0, 96.0, TextAlign::Left, PRIMARY_M3, op);
        self.fill_px(rect.left + 114.0, rect.top + 7.0, 1.0, 12.0, rgba(62, 74, 102, (190.0 * op) as u8));
        self.text_ui(false, false, snap.page.label_vi(), 10.8, rect.left + 122.0, rect.top + 13.0, 120.0, TextAlign::Left, ON_SURFACE_VAR, op);
        self.text_ui(true, true, &snap.time_text, 11.0, rect.right - 102.0, rect.top + 13.0, 48.0, TextAlign::Right, ON_SURFACE, op * 0.9);

        self.text_ui(true, false, "[Ẩn]", 11.5, rect.right - 46.0, rect.top + 13.0, 34.0, TextAlign::Right, GOOGLE_YELLOW, op);
        self.hit_rects.push(HitRect {
            left: rect.right - 54.0,
            top: rect.top + 2.0,
            right: rect.right - 8.0,
            bottom: rect.top + 24.0,
            action: HitAction::CollapseToDormant,
        });

        let content_rect = RectF {
            left: rect.left + sx,
            top: rect.top + 24.0,
            right: rect.right + sx,
            bottom: rect.bottom - 26.0,
        };

        match snap.page {
            DeckPage::Dojo => self.draw_page_dojo(snap, cfg, theme, content_rect),
            DeckPage::Media => self.draw_page_media(snap, cfg, theme, content_rect),
            DeckPage::Shelf => self.draw_page_shelf(snap, theme, content_rect),
            DeckPage::Ai => self.draw_page_ai(snap, cfg, theme, content_rect),
            DeckPage::Notifications => self.draw_page_notifications(snap, theme, content_rect),
            DeckPage::Devices => self.draw_page_devices(snap, theme, content_rect),
            DeckPage::Server => self.draw_page_server(snap, theme, content_rect),
            DeckPage::Tasks => self.draw_page_tasks(snap, cfg, theme, content_rect),
        }

        // Bottom 8-page crisp pixel tab rail
        self.fill_px(rect.left + 6.0, rect.bottom - 25.0, rect.right - rect.left - 12.0, 22.0, rgba(9, 12, 20, (205.0 * op) as u8));
        let pages = DeckPage::all();
        let tab_w = 62.0;
        let gap = 2.5;
        let total_w = tab_w * 8.0 + gap * 7.0;
        let mut dx = (rect.left + rect.right - total_w) * 0.5;
        let dy = rect.bottom - 23.0;

        for p in pages {
            let active = snap.page == p;
            let bg = if active { [20, 48, 96] } else { [18, 22, 32] };
            let fg = if active { PRIMARY_M3 } else { ON_SURFACE_VAR };
            self.fill_px(dx, dy, tab_w, 18.0, rgba(bg[0], bg[1], bg[2], (240.0 * op) as u8));
            if active {
                self.fill_px(dx, dy + 16.0, tab_w, 2.0, rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], (245.0 * op) as u8));
            }
            self.text_ui(true, false, p.label_vi(), 9.2, dx, dy + 9.0, tab_w, TextAlign::Center, fg, op);
            self.hit_rects.push(HitRect {
                left: dx,
                top: dy - 2.0,
                right: dx + tab_w,
                bottom: dy + 20.0,
                action: HitAction::SelectPage(p),
            });
            dx += tab_w + gap;
        }
    }

    /// Page 1 — Living 16-bit Pixel Workspace: YOUR Avatar working at desk + Pixel Mèo Mướp patrolling veranda!
    fn draw_page_dojo(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        let stage_x = rect.left + 12.0;
        let stage_w = 212.0;

        // Left open stage shows the full 16-bit glowing window + coding desk + BOTH characters!
        if cfg.modules.chibi_mascot {
            // 1. YOUR Pixel Avatar sitting right at the glowing desk (Coding when Pomodoro/AI active, else Matcha!)
            let av_pose = Self::resolve_avatar_pose(snap);
            self.draw_pixel_avatar(
                av_pose,
                stage_x + 56.0,
                rect.bottom - 2.0,
                1.05,
                op,
                Some(HitAction::PetCat),
            );

            // 2. YOUR Pixel Mèo Mướp walking freely along the veranda beside you!
            let walk_l = stage_x + 110.0;
            let walk_r = stage_x + stage_w - 22.0;
            let cat_cx = walk_l + (walk_r - walk_l) * snap.cat.x_norm;
            self.draw_pixel_cat(
                snap.cat.action,
                cat_cx,
                rect.bottom - 4.0,
                1.05,
                snap.cat.facing_right,
                op,
                true,
            );
        }

        if let Some(speech) = &snap.cat.speech {
            self.fill_px(stage_x + 4.0, rect.top + 4.0, stage_w - 8.0, 22.0, rgba(9, 12, 20, (240.0 * op) as u8));
            self.fill_px(stage_x + 4.0, rect.top + 25.0, stage_w - 8.0, 2.0, rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], (220.0 * op) as u8));
            self.text_ui(true, false, speech, 12.0, stage_x + 8.0, rect.top + 15.0, stage_w - 16.0, TextAlign::Center, ON_SURFACE, op);
        }

        // Right HUD Panel over dark tatami half (crisp semi-dark pixel card for razor readability!)
        let rx = stage_x + stage_w + 6.0;
        let rw = rect.right - 12.0 - rx;
        self.fill_px(rx - 6.0, rect.top + 2.0, rw + 10.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (205.0 * op) as u8));

        self.text_ui(true, false, "Kage & Mướp", 16.5, rx, rect.top + 14.0, rw - 78.0, TextAlign::Left, theme.text_primary, op);
        let rank_txt = format!("{} Lv.{}", snap.pet.rank_vi(), snap.pet.level);
        self.fill_px(rect.right - 14.0 - 76.0, rect.top + 5.0, 76.0, 19.0, rgba(16, 52, 110, (240.0 * op) as u8));
        self.text_ui(true, true, &rank_txt, 11.5, rect.right - 14.0 - 76.0, rect.top + 14.5, 76.0, TextAlign::Center, PRIMARY_M3, op);

        let focus_pct = ((snap.pet.xp.min(100)) as u8).max(20);
        let stats = [
            ("Nước", snap.pet.hydration, GOOGLE_BLUE),
            ("Code", focus_pct, GOOGLE_GREEN),
            ("Vui", snap.pet.mood, GOOGLE_YELLOW),
        ];
        let mut sy = rect.top + 34.0;
        for (lbl, val, col) in stats {
            self.text_ui(false, false, lbl, 13.0, rx, sy + 4.5, 48.0, TextAlign::Left, ON_SURFACE_VAR, op);
            self.draw_pixel_bar(rx + 50.0, sy, (rw - 52.0).max(40.0), 9.0, (val as f32 / 100.0).clamp(0.06, 1.0), col, op);
            sy += 17.0;
        }

        // Daily status mini-chips filling rhythm cleanly between bars and action buttons
        let chip_y = rect.top + 88.0;
        let chip_w = (rw - 12.0) / 3.0;
        let chips = [
            (format!("H2O {}/{}", snap.hydration.cups_today, snap.hydration.daily_goal), GOOGLE_BLUE),
            (format!("XP {}/{}", snap.pet.xp, snap.pet.level * 100), GOOGLE_GREEN),
            (format!("Phiên {}", snap.pomodoro.completed_sessions), GOOGLE_YELLOW),
        ];
        for (i, (txt, col)) in chips.iter().enumerate() {
            let cx = rx + i as f32 * (chip_w + 6.0);
            self.fill_px(cx, chip_y, chip_w, 20.0, rgba(18, 24, 38, (235.0 * op) as u8));
            self.fill_px(cx, chip_y, chip_w, 1.5, rgba(col[0], col[1], col[2], (180.0 * op) as u8));
            self.text_ui(true, true, txt, 9.8, cx, chip_y + 10.5, chip_w, TextAlign::Center, *col, op);
        }

        let bw = (rw - 8.0) * 0.5;
        let by = rect.bottom - 30.0;
        self.draw_pixel_btn("Uống nước", rx, by, bw, 25.0, [20, 44, 84], GOOGLE_BLUE, PRIMARY_M3, op, HitAction::HydrationDone);
        self.draw_pixel_btn("Vuốt mèo", rx + bw + 8.0, by, bw, 25.0, [28, 34, 48], OUTLINE_VARIANT, ON_SURFACE, op, HitAction::PetCat);
    }

    /// Page 2 — YouTube / YouTube Music / Spotify + Zero-Lag Realtime Synced Lyrics!
    fn draw_page_media(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        // Scrim panel for crystal-clear lyrics legibility over pixel room
        self.fill_px(rect.left + 10.0, rect.top + 2.0, rect.right - rect.left - 20.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (212.0 * op) as u8));

        let ax = rect.left + 16.0;
        let ay = rect.top + 6.0;
        let asz_w = if snap.video_mode { 104.0 } else { 74.0 };
        let asz = 74.0;

        self.fill_px(ax, ay, asz_w, asz, rgba(18, 22, 34, (240.0 * op) as u8));
        self.draw_pixel_frame_border(ax, ay, asz_w, asz, rgba(66, 133, 244, (190.0 * op) as u8), rgba(255, 255, 255, 30));
        self.hit_rects.push(HitRect {
            left: ax,
            top: ay,
            right: ax + asz_w,
            bottom: ay + asz,
            action: HitAction::OpenMediaApp,
        });

        let mut drew_video = false;
        if snap.video_mode {
            if snap.video_frame_seq != self.cached_video_seq {
                if let Some((w, h, rgba)) = &snap.video_frame_rgba {
                    if let Some(sz) = tiny_skia::IntSize::from_wh(*w, *h) {
                        self.cached_video_pix = Pixmap::from_vec(rgba.clone(), sz);
                    }
                } else if let Some(png) = &snap.video_frame_png {
                    self.cached_video_pix = Pixmap::decode_png(png).ok();
                }
                self.cached_video_seq = snap.video_frame_seq;
            }
            if let Some(vid_pix) = &self.cached_video_pix {
                // Crisp center-crop aspect-fill inside the preview frame (zero stretching!).
                let inner_w = asz_w - 4.0;
                let inner_h = asz - 4.0;
                let vw = vid_pix.width().max(1) as f32;
                let vh = vid_pix.height().max(1) as f32;
                let target_pw = inner_w * self.dpi_scale;
                let target_ph = inner_h * self.dpi_scale;
                let scale = (target_pw / vw).max(target_ph / vh);
                let draw_w = vw * scale;
                let draw_h = vh * scale;
                let dx = (ax + 2.0) * self.dpi_scale + (target_pw - draw_w) * 0.5;
                let dy = (ay + 2.0) * self.dpi_scale + (target_ph - draw_h) * 0.5;
                let xf = Transform::from_scale(scale, scale).post_translate(dx, dy);
                let paint = PixmapPaint {
                    opacity: op,
                    blend_mode: tiny_skia::BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                };
                if let Some(clip_rect) = tiny_skia::Rect::from_xywh(
                    (ax + 2.0) * self.dpi_scale,
                    (ay + 2.0) * self.dpi_scale,
                    target_pw,
                    target_ph,
                ) {
                    let mut pb = tiny_skia::PathBuilder::new();
                    pb.push_rect(clip_rect);
                    if let Some(clip_path) = pb.finish() {
                        if let Some(mut mask) = tiny_skia::Mask::new(self.pixmap.width(), self.pixmap.height()) {
                            mask.fill_path(&clip_path, tiny_skia::FillRule::Winding, false, Transform::identity());
                            self.pixmap.draw_pixmap(0, 0, vid_pix.as_ref(), &paint, xf, Some(&mask));
                        } else {
                            self.pixmap.draw_pixmap(0, 0, vid_pix.as_ref(), &paint, xf, None);
                        }
                    }
                }
                drew_video = true;
            }
            if !drew_video {
                self.text_ui(true, false, "Đợi frame", 10.5, ax + 4.0, ay + 24.0, asz_w - 8.0, TextAlign::Center, PRIMARY_M3, op);
                self.text_ui(true, false, "video...", 10.5, ax + 4.0, ay + 40.0, asz_w - 8.0, TextAlign::Center, PRIMARY_M3, op);
                self.text_ui(false, false, "Chờ video...", 9.0, ax + 4.0, ay + 56.0, asz_w - 8.0, TextAlign::Center, ON_SURFACE_VAR, op);
            }
        } else if cfg.modules.chibi_mascot {
            self.draw_pixel_cat(CatAction::Music, ax + asz_w * 0.5, ay + asz - 6.0, 1.05, true, op, false);
        }

        let tx = ax + asz_w + 12.0;
        self.hit_rects.push(HitRect {
            left: tx,
            top: ay,
            right: (rect.right - 116.0).max(tx + 40.0),
            bottom: ay + 38.0,
            action: HitAction::OpenMediaApp,
        });
        let (title, artist, source, playing, pos, dur, progress, cur_lrc, next_lrc, is_movie) =
            match &snap.media {
                Some(m) if !m.title.is_empty() => {
                    let (c, n) = m.active_lyrics();
                    (
                        m.title.as_str(),
                        if m.artist.is_empty() { m.source_app.as_str() } else { m.artist.as_str() },
                        m.source_app.as_str(),
                        m.is_playing,
                        m.position_secs,
                        m.duration_secs,
                        m.progress,
                        c,
                        n,
                        m.kind == MediaKind::Movie,
                    )
                }
                _ => (
                    "Mở YouTube / YT Music",
                    "Tự đồng bộ lời bài hát theo giây",
                    "Media",
                    false,
                    0.0,
                    0.0,
                    0.0,
                    None,
                    None,
                    false,
                ),
            };

        let badge_col = if is_movie || source.contains("YouTube") { GOOGLE_RED } else { GOOGLE_GREEN };

        self.text_ui(true, false, title, 16.0, tx, ay + 12.0, rect.right - 116.0 - tx, TextAlign::Left, theme.text_primary, op);
        self.text_ui(false, false, &format!("{} · {}", artist, source), 12.5, tx, ay + 29.0, rect.right - 116.0 - tx, TextAlign::Left, ON_SURFACE_VAR, op);

        // Drawn crisp pixel music note icon (NO missing □ glyph!) + 2-line wrapped Realtime Synced Lyrics!
        self.draw_pixel_note_icon(tx, ay + 47.0, PRIMARY_M3, op);
        let lrc_txt = cur_lrc
            .or(next_lrc)
            .unwrap_or(if playing { "Đang tìm lời bài hát..." } else { "Chưa có lời đồng bộ" });
        let lrc_col = if cur_lrc.is_some() { PRIMARY_M3 } else { ON_SURFACE_VAR };
        let lrc_w = (rect.right - 122.0 - (tx + 14.0)).max(80.0);
        let (line1, line2) = wrap_two_lines(lrc_txt, 34);
        if let Some(l2) = line2 {
            self.text_ui(true, false, &line1, 13.0, tx + 14.0, ay + 49.0, lrc_w, TextAlign::Left, lrc_col, op);
            self.text_ui(true, false, &l2, 13.0, tx + 14.0, ay + 66.0, lrc_w, TextAlign::Left, lrc_col, op);
        } else {
            self.text_ui(true, false, &line1, 13.5, tx + 14.0, ay + 51.0, lrc_w, TextAlign::Left, lrc_col, op);
            if cur_lrc.is_some() {
                if let Some(next) = next_lrc {
                    self.text_ui(false, false, next, 11.5, tx + 14.0, ay + 68.0, lrc_w, TextAlign::Left, ON_SURFACE_VAR, op * 0.85);
                }
            }
        }

        // Pixel tactile media controls
        let ctrl_cy = ay + 20.0;
        let play_cx = rect.right - 56.0;
        let prev_cx = play_cx - 30.0;
        let next_cx = play_cx + 30.0;

        self.draw_prev_icon(prev_cx, ctrl_cy, ON_SURFACE, op);
        self.hit_rects.push(HitRect { left: prev_cx - 13.0, top: ctrl_cy - 13.0, right: prev_cx + 13.0, bottom: ctrl_cy + 13.0, action: HitAction::MediaPrev });

        self.fill_px(play_cx - 14.0, ctrl_cy - 14.0, 28.0, 28.0, rgba(GOOGLE_BLUE[0], GOOGLE_BLUE[1], GOOGLE_BLUE[2], (240.0 * op) as u8));
        if playing {
            self.draw_pause_icon(play_cx, ctrl_cy, [255, 255, 255], op);
        } else {
            self.draw_play_icon(play_cx + 1.0, ctrl_cy, [255, 255, 255], op);
        }
        self.hit_rects.push(HitRect { left: play_cx - 14.0, top: ctrl_cy - 14.0, right: play_cx + 14.0, bottom: ctrl_cy + 14.0, action: HitAction::MediaPlayPause });

        self.draw_next_icon(next_cx, ctrl_cy, ON_SURFACE, op);
        self.hit_rects.push(HitRect { left: next_cx - 13.0, top: ctrl_cy - 13.0, right: next_cx + 13.0, bottom: ctrl_cy + 13.0, action: HitAction::MediaNext });

        // YouTube Music-style `Song | Video` segmented toggle pill!
        let sw_x = rect.right - 110.0;
        let sw_y = ay + 44.0;
        let sw_w = 96.0;
        let sw_h = 24.0;
        self.fill_px(sw_x, sw_y, sw_w, sw_h, rgba(28, 32, 44, (245.0 * op) as u8));
        self.draw_pixel_frame_border(sw_x, sw_y, sw_w, sw_h, rgba(64, 72, 92, (220.0 * op) as u8), rgba(255, 255, 255, 24));
        // Active pill highlight on `Song` (default) or `Video` (in-place preview inside pill!)
        let song_active = !snap.video_mode;
        if song_active {
            self.fill_px(sw_x + 2.0, sw_y + 2.0, 44.0, sw_h - 4.0, rgba(62, 70, 90, (245.0 * op) as u8));
        } else {
            self.fill_px(sw_x + 48.0, sw_y + 2.0, 46.0, sw_h - 4.0, rgba(62, 70, 90, (245.0 * op) as u8));
        }
        self.text_ui(true, false, "Song", 10.5, sw_x + 2.0, sw_y + sw_h * 0.5, 44.0, TextAlign::Center, if song_active { [255, 255, 255] } else { ON_SURFACE_VAR }, op);
        self.text_ui(true, false, "Video", 10.5, sw_x + 48.0, sw_y + sw_h * 0.5, 46.0, TextAlign::Center, if !song_active { [255, 255, 255] } else { ON_SURFACE_VAR }, op);
        self.hit_rects.push(HitRect {
            left: sw_x,
            top: sw_y,
            right: sw_x + 46.0,
            bottom: sw_y + sw_h,
            action: HitAction::CloseVideoMini,
        });
        self.hit_rects.push(HitRect {
            left: sw_x + 46.0,
            top: sw_y,
            right: sw_x + sw_w,
            bottom: sw_y + sw_h,
            action: HitAction::OpenVideoMini,
        });

        // Live animated EQ visualizer strip right along the lower-right of the media card
        if playing {
            let eq_bars = snap.media.as_ref().map(|m| m.eq_bars).unwrap_or([0.2; 8]);
            self.draw_eq_bars(&eq_bars, rect.right - 72.0, ay + 84.0, 14.0, 8, op * 0.9);
        }

        // Bottom timeline mm:ss / mm:ss + chunky pixel progress bar
        let bar_y = rect.bottom - 16.0;
        let fmt_mmss = |s: f32| -> String {
            let t = s.max(0.0) as u32;
            format!("{:02}:{:02}", t / 60, t % 60)
        };
        self.text_ui(false, true, &fmt_mmss(pos), 12.0, rect.left + 16.0, bar_y + 4.0, 44.0, TextAlign::Left, ON_SURFACE_VAR, op);
        self.text_ui(false, true, &fmt_mmss(dur), 12.0, rect.right - 60.0, bar_y + 4.0, 44.0, TextAlign::Right, ON_SURFACE_VAR, op);
        self.draw_pixel_bar(rect.left + 64.0, bar_y, (rect.right - 64.0 - (rect.left + 64.0)).max(40.0), 8.0, progress, badge_col, op);
    }

    /// Page 3 — Kệ File & Lịch sử Clipboard (Files + Copied Text, Drag-Out to Any App!)
    fn draw_page_shelf(&mut self, snap: &IslandSnapshot, theme: &ThemeColors, rect: RectF) {
        let op = snap.layout.content_opacity;
        let lx = rect.left + 14.0;
        let rx = rect.right - 14.0;
        let w = rx - lx;
        self.fill_px(lx - 4.0, rect.top + 2.0, w + 8.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (216.0 * op) as u8));

        if snap.shelf.is_empty() {
            self.fill_px(lx + 4.0, rect.top + 10.0, w - 8.0, 108.0, rgba(16, 20, 32, (220.0 * op) as u8));
            self.draw_pixel_frame_border(lx + 4.0, rect.top + 10.0, w - 8.0, 108.0, rgba(66, 133, 244, (170.0 * op) as u8), rgba(255, 255, 255, 24));
            self.text_ui(true, false, "Kéo thả file hoặc Copy bất kỳ nội dung nào!", 15.0, lx, rect.top + 48.0, w, TextAlign::Center, theme.text_primary, op);
            self.text_ui(false, false, "Tự lưu lịch sử copy · Kéo thả thẳng sang app khác", 12.2, lx, rect.top + 74.0, w, TextAlign::Center, ON_SURFACE_VAR, op);
            return;
        }

        let mut y = rect.top + 6.0;
        for (idx, item) in snap.shelf.iter().take(3).enumerate() {
            self.fill_px(lx, y, w, 34.0, rgba(20, 25, 38, (240.0 * op) as u8));
            let mut title_x = lx + 44.0;
            let mut drew_thumb = false;
            if item.is_image && item.path.exists() {
                if !self.thumb_cache.contains_key(&item.path) {
                    if self.thumb_cache.len() > 24 {
                        self.thumb_cache.clear();
                    }
                    let t = load_thumbnail_pixmap(&item.path);
                    self.thumb_cache.insert(item.path.clone(), t);
                }
                if let Some(Some(pix)) = self.thumb_cache.get(&item.path) {
                    let tw = 34.0;
                    let th = 26.0;
                    let sx = (tw * self.dpi_scale) / pix.width().max(1) as f32;
                    let sy = (th * self.dpi_scale) / pix.height().max(1) as f32;
                    let xf = Transform::from_scale(sx, sy)
                        .post_translate((lx + 5.0) * self.dpi_scale, (y + 4.0) * self.dpi_scale);
                    let paint = PixmapPaint {
                        opacity: op,
                        blend_mode: tiny_skia::BlendMode::SourceOver,
                        quality: FilterQuality::Bilinear,
                    };
                    self.pixmap.draw_pixmap(0, 0, pix.as_ref(), &paint, xf, None);
                    drew_thumb = true;
                    title_x = lx + 44.0;
                }
            }
            if !drew_thumb {
                let (tag, tag_bg, tag_fg) = if item.is_text() {
                    ("TXT", [64, 52, 20], GOOGLE_YELLOW)
                } else if item.is_image {
                    ("IMG", [18, 56, 36], GOOGLE_GREEN)
                } else {
                    ("FILE", [20, 44, 84], PRIMARY_M3)
                };
                self.fill_px(lx + 5.0, y + 7.0, 34.0, 20.0, rgba(tag_bg[0], tag_bg[1], tag_bg[2], (245.0 * op) as u8));
                self.text_ui(true, true, tag, 10.0, lx + 5.0, y + 17.0, 34.0, TextAlign::Center, tag_fg, op);
            }

            self.text_ui(true, false, &item.name, 12.5, title_x, y + 17.0, w - 256.0, TextAlign::Left, theme.text_primary, op);
            self.text_ui(false, true, &item.size_label, 10.2, rx - 210.0, y + 17.0, 68.0, TextAlign::Right, ON_SURFACE_VAR, op);

            // Drag handle covers badge + title (hold & drag out into any app!)
            self.hit_rects.push(HitRect {
                left: lx,
                top: y,
                right: rx - 142.0,
                bottom: y + 34.0,
                action: HitAction::ShelfDragItem(idx),
            });

            self.draw_pixel_btn("Copy", rx - 138.0, y + 5.0, 44.0, 24.0, [20, 44, 84], GOOGLE_BLUE, PRIMARY_M3, op, HitAction::ShelfCopy(idx));
            if item.is_text() {
                self.draw_pixel_btn("Kéo", rx - 90.0, y + 5.0, 40.0, 24.0, SURFACE_HIGH, OUTLINE_VARIANT, GOOGLE_YELLOW, op, HitAction::ShelfDragItem(idx));
            } else {
                self.draw_pixel_btn("Mở", rx - 90.0, y + 5.0, 40.0, 24.0, SURFACE_HIGH, OUTLINE_VARIANT, ON_SURFACE, op, HitAction::ShelfOpen(idx));
            }
            self.draw_pixel_btn("Xoá", rx - 46.0, y + 5.0, 42.0, 24.0, [58, 22, 26], GOOGLE_RED, [242, 139, 130], op, HitAction::ShelfDelete(idx));
            y += 38.0;
        }
        self.text_ui(
            false,
            false,
            &format!("{} mục · Giữ tên mục và kéo sang app khác", snap.shelf.len()),
            10.5,
            lx + 4.0,
            rect.bottom - 10.0,
            w - 8.0,
            TextAlign::Left,
            ON_SURFACE_VAR,
            op * 0.85,
        );
    }

    /// Page 4 — Antigravity AI Live Progress + Real `agy /usage` Model Quota Battery Bars!
    fn draw_page_ai(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        self.fill_px(rect.left + 10.0, rect.top + 2.0, rect.right - rect.left - 20.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (214.0 * op) as u8));

        let lx = rect.left + 16.0;
        let ay = rect.top + 6.0;
        let status_col = if snap.antigravity.is_running { GOOGLE_GREEN } else { GOOGLE_BLUE };

        // Left: YOUR Pixel Avatar actively coding alongside Antigravity AI
        if cfg.modules.chibi_mascot {
            self.draw_pixel_avatar(
                if snap.antigravity.is_running { AvatarPose::Coding } else { AvatarPose::Matcha },
                lx + 38.0,
                ay + 84.0,
                0.98,
                op,
                None,
            );
        }

        let tx = lx + 86.0;
        let tw = rect.right - 16.0 - tx;

        let status_lbl = if snap.antigravity.is_running {
            "AI ĐANG CHẠY..."
        } else {
            "ANTIGRAVITY SẴN SÀNG"
        };
        self.fill_px(tx, ay + 5.0, 8.0, 8.0, rgba(status_col[0], status_col[1], status_col[2], (245.0 * op) as u8));
        self.text_ui(true, true, status_lbl, 11.5, tx + 13.0, ay + 9.0, tw - 13.0, TextAlign::Left, status_col, op);
        self.text_ui(true, false, &snap.antigravity.active_task, 14.0, tx, ay + 28.0, tw, TextAlign::Left, theme.text_primary, op);

        // Model family ninja quota rows (real live data from `agy -p /usage --output-format json`)
        if snap.antigravity.quotas.is_empty() {
            self.text_ui(false, false, &snap.antigravity.quota_note, 12.5, tx, ay + 58.0, tw, TextAlign::Left, ON_SURFACE_VAR, op);
            let stats_bar = format!(
                "Phiên hôm nay: {} · {} phút",
                snap.antigravity.active_sessions_today, snap.antigravity.session_elapsed_mins
            );
            self.text_ui(false, false, &stats_bar, 12.0, tx, ay + 82.0, tw, TextAlign::Left, PRIMARY_M3, op);
        } else {
            let mut ry = ay + 46.0;
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as f32)
                .unwrap_or(0.0);
            let t = now_ms * 0.004;
            for (idx, q) in snap.antigravity.quotas.iter().take(2).enumerate() {
                let lower_name = q.name.to_lowercase();
                let is_gemini = lower_name.contains("gemini");
                let is_claude = lower_name.contains("claude");
                let (accent, filled_col) = if is_gemini {
                    (GOOGLE_BLUE, if q.weekly_pct == 0 { GOOGLE_RED } else { GOOGLE_BLUE })
                } else if is_claude {
                    ([217, 119, 87], if q.weekly_pct == 0 { GOOGLE_RED } else { [217, 119, 87] })
                } else {
                    (GOOGLE_YELLOW, if q.weekly_pct == 0 { GOOGLE_RED } else { GOOGLE_YELLOW })
                };
                let bob = ((t + idx as f32 * 1.9).sin() * 1.8).round();
                let blink = ((now_ms as u64 / 180 + idx as u64 * 11) % 19) == 0;
                if is_gemini {
                    self.draw_spirit_fox(tx, ry + 1.0 + bob, t, blink, op);
                } else if is_claude {
                    self.draw_spirit_claude(tx, ry + 1.0 + bob, t, blink, op);
                } else {
                    self.draw_spirit_owl(tx, ry + 1.0 + bob, t, blink, op);
                }

                // Line 1: Model name + Weekly % + Reset
                let w_lbl = format!("{} · Tuần {}%", q.name, q.weekly_pct);
                self.text_ui(true, false, &w_lbl, 11.5, tx + 26.0, ry + 7.0, 170.0, TextAlign::Left, theme.text_primary, op);
                let w_reset = if q.weekly_reset.is_empty() { "tuần".to_string() } else { format!("hồi {}", q.weekly_reset) };
                self.text_ui(false, true, &w_reset, 10.0, rect.right - 98.0, ry + 7.0, 82.0, TextAlign::Right, accent, op);

                // Weekly 8 Energy Seals
                let bar_x = tx + 26.0;
                let total_w = (rect.right - 18.0 - bar_x).max(96.0);
                self.draw_eight_seals(bar_x, ry + 15.0, total_w, 6.5, q.weekly_pct, filled_col, op);

                // Line 2: 5-Hour Limit bar (or "tạm khóa" when weekly hit 0%)
                if let Some(h5) = q.five_hour_pct {
                    let h5_col = if h5 == 0 { GOOGLE_RED } else { GOOGLE_GREEN };
                    let h5_lbl = format!("5 giờ: {}%", h5);
                    self.text_ui(false, true, &h5_lbl, 9.8, bar_x, ry + 28.0, 72.0, TextAlign::Left, ON_SURFACE_VAR, op);
                    self.draw_eight_seals(bar_x + 76.0, ry + 25.0, (total_w - 156.0).max(52.0), 5.0, h5, h5_col, op);
                    if !q.five_hour_reset.is_empty() {
                        self.text_ui(false, true, &q.five_hour_reset, 9.5, rect.right - 94.0, ry + 28.0, 78.0, TextAlign::Right, GOOGLE_GREEN, op);
                    }
                } else {
                    self.text_ui(false, true, "5 giờ: tạm khóa (hết tuần)", 9.8, bar_x, ry + 28.0, total_w, TextAlign::Left, GOOGLE_RED, op * 0.85);
                }

                ry += 40.0;
            }
        }
    }

    /// Draws 8 discrete glowing ninja spirit seals ("8 ấn") for quota percentages.
    #[allow(clippy::too_many_arguments)]
    fn draw_eight_seals(&mut self, x: f32, y: f32, total_w: f32, h: f32, pct: u8, color: [u8; 3], op: f32) {
        let gap = 3.5;
        let seal_w = (total_w - gap * 7.0) / 8.0;
        let active_seals = ((pct as f32 / 100.0) * 8.0).ceil() as usize;
        for s_idx in 0..8 {
            let sx = x + s_idx as f32 * (seal_w + gap);
            let lit = pct > 0 && s_idx < active_seals;
            let col = if lit {
                rgba(color[0], color[1], color[2], (245.0 * op) as u8)
            } else {
                rgba(32, 38, 52, (220.0 * op) as u8)
            };
            self.fill_px(sx, y, seal_w, h, col);
            if lit && h >= 6.0 {
                self.fill_px(sx + 2.0, y + 1.0, (seal_w - 4.0).max(2.0), 1.5, rgba(255, 255, 255, (75.0 * op) as u8));
            }
        }
    }

    /// Gemini spirit: Animated Blue Fire Fox (cáo lửa xanh, đuôi lửa bập bùng & chớp mắt).
    fn draw_spirit_fox(&mut self, x: f32, y: f32, t: f32, blink: bool, op: f32) {
        let a = (248.0 * op) as u8;
        let flicker = (t * 2.4).sin();
        // Pointed fox ears
        self.fill_px(x + 2.0, y, 4.0, 5.0, rgba(66, 133, 244, a));
        self.fill_px(x + 12.0, y, 4.0, 5.0, rgba(66, 133, 244, a));
        // Head
        self.fill_px(x + 2.0, y + 4.0, 14.0, 10.0, rgba(66, 133, 244, a));
        // White snout & cheeks
        self.fill_px(x + 4.0, y + 9.0, 10.0, 5.0, rgba(232, 240, 254, a));
        // Blinking eyes + dark nose
        if blink {
            self.fill_px(x + 5.0, y + 8.0, 3.0, 1.0, rgba(16, 20, 32, a));
            self.fill_px(x + 10.0, y + 8.0, 3.0, 1.0, rgba(16, 20, 32, a));
        } else {
            self.fill_px(x + 5.0, y + 7.0, 2.0, 2.0, rgba(16, 20, 32, a));
            self.fill_px(x + 11.0, y + 7.0, 2.0, 2.0, rgba(16, 20, 32, a));
        }
        self.fill_px(x + 8.0, y + 10.0, 2.0, 2.0, rgba(16, 20, 32, a));
        // Animated flickering blue flame tail
        let fy = if flicker > 0.0 { y + 4.0 } else { y + 6.0 };
        self.fill_px(x + 16.0, fy, 3.0, 5.0, rgba(138, 180, 248, a));
        self.fill_px(x + 17.0, fy - 2.0, 2.0, 2.0, rgba(210, 230, 255, a));
    }

    /// Claude spirit: Animated Terracotta Sun-Spark (`#D97757`, tia lửa xoay nhịp & chớp mắt).
    fn draw_spirit_claude(&mut self, x: f32, y: f32, t: f32, blink: bool, op: f32) {
        let a = (250.0 * op) as u8;
        let pulse = (t * 1.9).sin();
        // Sunburst rays (top/bottom/sides)
        let r_ext = if pulse > 0.0 { 2.0 } else { 1.0 };
        self.fill_px(x + 8.0, y - r_ext, 3.0, 3.0 + r_ext, rgba(244, 162, 128, a));
        self.fill_px(x + 8.0, y + 13.0, 3.0, 3.0, rgba(244, 162, 128, a));
        self.fill_px(x - 1.0, y + 6.0, 3.0, 3.0, rgba(244, 162, 128, a));
        self.fill_px(x + 17.0, y + 6.0, 3.0, 3.0, rgba(244, 162, 128, a));
        // Warm terracotta body
        self.fill_px(x + 2.0, y + 2.0, 15.0, 12.0, rgba(217, 119, 87, a));
        self.fill_px(x + 4.0, y + 4.0, 11.0, 8.0, rgba(235, 146, 112, a));
        // Calm blinking eyes
        if blink {
            self.fill_px(x + 5.0, y + 8.0, 3.0, 1.0, rgba(28, 22, 20, a));
            self.fill_px(x + 11.0, y + 8.0, 3.0, 1.0, rgba(28, 22, 20, a));
        } else {
            self.fill_px(x + 6.0, y + 7.0, 2.0, 3.0, rgba(28, 22, 20, a));
            self.fill_px(x + 11.0, y + 7.0, 2.0, 3.0, rgba(28, 22, 20, a));
        }
        // Floating tiny spark orb
        let oy = if pulse > 0.2 { y + 1.0 } else { y + 3.0 };
        self.fill_px(x + 18.0, oy, 2.0, 2.0, rgba(254, 215, 170, a));
    }

    /// GPT / Other spirit: Animated Golden Wise Owl (cú hiền triết vàng, vỗ cánh nhẹ & chớp mắt).
    fn draw_spirit_owl(&mut self, x: f32, y: f32, t: f32, blink: bool, op: f32) {
        let a = (248.0 * op) as u8;
        let flap = if (t * 2.0).sin() > 0.0 { 1.0 } else { 0.0 };
        // Ear tufts
        self.fill_px(x + 2.0, y, 3.0, 4.0, rgba(251, 188, 4, a));
        self.fill_px(x + 13.0, y, 3.0, 4.0, rgba(251, 188, 4, a));
        // Owl body + animated wings
        self.fill_px(x + 2.0, y + 3.0, 14.0, 13.0, rgba(234, 179, 8, a));
        self.fill_px(x, y + 6.0 - flap, 2.0, 6.0, rgba(202, 138, 4, a));
        self.fill_px(x + 16.0, y + 6.0 - flap, 2.0, 6.0, rgba(202, 138, 4, a));
        // Big wise eyes
        self.fill_px(x + 3.0, y + 6.0, 5.0, 5.0, rgba(254, 249, 195, a));
        self.fill_px(x + 10.0, y + 6.0, 5.0, 5.0, rgba(254, 249, 195, a));
        if blink {
            self.fill_px(x + 4.0, y + 8.0, 3.0, 1.0, rgba(24, 24, 27, a));
            self.fill_px(x + 11.0, y + 8.0, 3.0, 1.0, rgba(24, 24, 27, a));
        } else {
            self.fill_px(x + 5.0, y + 8.0, 2.0, 2.0, rgba(24, 24, 27, a));
            self.fill_px(x + 11.0, y + 8.0, 2.0, 2.0, rgba(24, 24, 27, a));
        }
        // Beak
        self.fill_px(x + 8.0, y + 10.0, 2.0, 3.0, rgba(234, 67, 53, a));
    }

    /// Page 5 — Lịch sử thông báo (7 ngày, bấm trực tiếp mở app/link) + Tắt banner Windows!
    fn draw_page_notifications(&mut self, snap: &IslandSnapshot, theme: &ThemeColors, rect: RectF) {
        let op = snap.layout.content_opacity;
        let lx = rect.left + 14.0;
        let rx = rect.right - 14.0;
        let w = rx - lx;
        self.fill_px(lx - 4.0, rect.top + 2.0, w + 8.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (216.0 * op) as u8));

        // Top controls: clean viewing header + Clear all (Windows banner toggle moved to Settings)
        self.text_ui(true, false, &format!("Thông báo ({})", snap.notification_history.len()), 13.5, lx, rect.top + 14.0, w - 80.0, TextAlign::Left, theme.text_primary, op);
        self.draw_pixel_btn("Xoá hết", rx - 66.0, rect.top + 4.0, 64.0, 22.0, SURFACE_HIGH, OUTLINE_VARIANT, ON_SURFACE_VAR, op, HitAction::ClearNotifHistory);

        if snap.notification_history.is_empty() {
            self.fill_px(lx + 4.0, rect.top + 36.0, w - 8.0, 82.0, rgba(16, 20, 32, (220.0 * op) as u8));
            self.text_ui(true, false, "Chưa có thông báo nào trong 7 ngày", 13.5, lx, rect.top + 68.0, w, TextAlign::Center, theme.text_primary, op);
            self.text_ui(false, false, "Bấm trực tiếp vào mỗi dòng để mở app / link gốc", 11.2, lx, rect.top + 92.0, w, TextAlign::Center, ON_SURFACE_VAR, op);
            return;
        }

        let mut y = rect.top + 30.0;
        for (idx, item) in snap.notification_history.iter().take(3).enumerate() {
            self.fill_px(lx, y, w, 34.0, rgba(20, 25, 38, (240.0 * op) as u8));
            let badge_col = if item.url.is_some() { GOOGLE_BLUE } else { GOOGLE_YELLOW };
            self.fill_px(lx, y, 3.0, 34.0, rgba(badge_col[0], badge_col[1], badge_col[2], (245.0 * op) as u8));

            let line1 = format!("[{}] {}", item.app_name, item.title);
            self.text_ui(true, false, &line1, 11.8, lx + 10.0, y + 11.0, w - 76.0, TextAlign::Left, theme.text_primary, op);
            self.text_ui(false, false, &item.body, 10.5, lx + 10.0, y + 25.0, w - 76.0, TextAlign::Left, ON_SURFACE_VAR, op);

            let act_lbl = if item.url.is_some() { "Mở link" } else { "Mở app" };
            self.text_ui(true, true, act_lbl, 9.8, rx - 62.0, y + 17.0, 56.0, TextAlign::Right, badge_col, op);

            self.hit_rects.push(HitRect {
                left: lx,
                top: y,
                right: rx,
                bottom: y + 34.0,
                action: HitAction::OpenNotifHistory(idx),
            });
            y += 38.0;
        }
    }

    /// Page 6 — Dynamic real peripherals (BT / 2.4GHz / XInput / Battery) with animated pixel icons + built-in KageDrop!
    fn draw_page_devices(&mut self, snap: &IslandSnapshot, theme: &ThemeColors, rect: RectF) {
        let op = snap.layout.content_opacity;
        self.fill_px(rect.left + 10.0, rect.top + 2.0, rect.right - rect.left - 20.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (214.0 * op) as u8));

        // Build dynamic cards from real discovered peripherals (zero hardcoded device names!)
        let mut cards: Vec<(String, qi_core::DeviceCategory, String, Option<u8>, bool)> = Vec::new();
        if snap.gamepad_connected {
            cards.push((
                snap.gamepad_name.clone(),
                qi_core::DeviceCategory::Gamepad,
                "XInput".into(),
                snap.gamepad_battery,
                true,
            ));
        }
        for d in &snap.connected_devices {
            if cards.iter().any(|c| c.0.eq_ignore_ascii_case(&d.name)) {
                continue;
            }
            cards.push((
                d.name.clone(),
                d.category,
                d.link_label.clone(),
                d.battery_percent,
                d.connected,
            ));
            if cards.len() >= 3 {
                break;
            }
        }
        // Always include live laptop battery as last card (up to 4 cards total)
        let lap_pct = snap.telemetry.battery_percent;
        let lap_link = if snap.telemetry.is_charging { "Sạc" } else { "Pin" };
        cards.push((
            snap.pc_name.clone(),
            qi_core::DeviceCategory::Battery,
            lap_link.into(),
            lap_pct,
            true,
        ));
        cards.truncate(4);

        let count = cards.len().max(1);
        let gap = 6.0;
        let avail_w = rect.right - rect.left - 28.0;
        let card_w = (avail_w - gap * (count as f32 - 1.0)) / count as f32;
        let card_h = 80.0;
        let cy = rect.top + 8.0;
        let phase = snap.glow_phase;

        for (i, (name, cat, link, bat, connected)) in cards.iter().enumerate() {
            let cx = rect.left + 14.0 + i as f32 * (card_w + gap);
            let accent = match cat {
                qi_core::DeviceCategory::Phone => [197, 138, 249],
                qi_core::DeviceCategory::Gamepad => GOOGLE_GREEN,
                qi_core::DeviceCategory::Headset => GOOGLE_BLUE,
                qi_core::DeviceCategory::Wireless24 => [56, 189, 248],
                qi_core::DeviceCategory::Bluetooth => PRIMARY_M3,
                qi_core::DeviceCategory::Battery => GOOGLE_YELLOW,
            };
            self.fill_px(cx, cy, card_w, card_h, rgba(18, 22, 34, (238.0 * op) as u8));
            self.fill_px(cx, cy, card_w, 2.5, rgba(accent[0], accent[1], accent[2], (245.0 * op) as u8));

            // Animated pixel device icon (bobbing / pulsing wave driven by glow_phase!)
            self.draw_device_pixel_icon(*cat, cx + 10.0, cy + 12.0, accent, phase + i as f32 * 0.25, op);

            // Connection link pill (2.4G / BT / XInput / Sạc / Pin)
            self.fill_px(cx + card_w - 42.0, cy + 10.0, 34.0, 16.0, rgba(28, 34, 50, (240.0 * op) as u8));
            self.text_ui(true, true, link, 9.2, cx + card_w - 42.0, cy + 18.0, 34.0, TextAlign::Center, accent, op);

            self.text_ui(true, false, name, 10.8, cx + 8.0, cy + 40.0, card_w - 16.0, TextAlign::Left, theme.text_primary, op);
            let st_txt = if *connected { "Đang kết nối" } else { "Ngắt kết nối" };
            self.text_ui(false, false, st_txt, 9.4, cx + 8.0, cy + 54.0, card_w - 16.0, TextAlign::Left, if *connected { accent } else { ON_SURFACE_VAR }, op);

            if let Some(p) = bat {
                self.text_ui(true, true, &format!("{p}%"), 10.5, cx + card_w - 38.0, cy + 54.0, 30.0, TextAlign::Right, theme.text_primary, op);
                self.draw_pixel_bar(cx + 8.0, cy + 67.0, card_w - 16.0, 6.0, (*p as f32 / 100.0).clamp(0.0, 1.0), accent, op);
            } else {
                self.draw_pixel_bar(cx + 8.0, cy + 67.0, card_w - 16.0, 6.0, if *connected { 1.0 } else { 0.0 }, accent, op * 0.45);
            }
        }

        // Built-in KageDrop LAN receiver info + REAL scannable QR code on the right!
        let kd_url = if snap.kagedrop_addr.is_empty() {
            String::new()
        } else {
            format!("http://{}", snap.kagedrop_addr)
        };
        let card_h_all = 92.0;
        let qr_sz = 92.0;
        let right_qr_x = rect.right - 14.0 - qr_sz;
        let has_qr = !kd_url.is_empty();
        let avail_w = if has_qr {
            rect.right - rect.left - 28.0 - qr_sz - 8.0
        } else {
            rect.right - rect.left - 28.0
        };
        let _ = (card_h_all, right_qr_x, avail_w);

        // Draw crisp scannable QR code box right beside the device cards bottom bar!
        if has_qr {
            if self.cached_qr_text != kd_url {
                self.cached_qr_pix = build_qr_pixmap(&kd_url);
                self.cached_qr_text = kd_url.clone();
            }
            if self.cached_qr_pix.is_some() {
                let qsz = 56.0;
                let qx = rect.right - 14.0 - qsz;
                let qy = rect.bottom - 58.0;
                self.fill_px(qx - 2.0, qy - 2.0, qsz + 4.0, qsz + 4.0, rgba(255, 255, 255, (250.0 * op) as u8));
                if let Some(qr_pix) = &self.cached_qr_pix {
                    let sx = (qsz * self.dpi_scale) / qr_pix.width().max(1) as f32;
                    let sy = (qsz * self.dpi_scale) / qr_pix.height().max(1) as f32;
                    let xf = Transform::from_scale(sx, sy)
                        .post_translate(qx * self.dpi_scale, qy * self.dpi_scale);
                    let paint = PixmapPaint {
                        opacity: op,
                        blend_mode: tiny_skia::BlendMode::SourceOver,
                        quality: FilterQuality::Nearest,
                    };
                    self.pixmap.draw_pixmap(0, 0, qr_pix.as_ref(), &paint, xf, None);
                }
            }
        }

        let bar_w = rect.right - rect.left - 28.0 - if has_qr { 64.0 } else { 0.0 };
        let kd_txt = if snap.kagedrop_addr.is_empty() {
            "KageDrop LAN đang khởi động...".to_string()
        } else {
            format!("KageDrop · {}", snap.kagedrop_addr)
        };
        self.fill_px(rect.left + 14.0, rect.bottom - 28.0, bar_w, 22.0, rgba(16, 22, 34, (238.0 * op) as u8));
        self.fill_px(rect.left + 14.0, rect.bottom - 28.0, 3.0, 22.0, rgba(GOOGLE_GREEN[0], GOOGLE_GREEN[1], GOOGLE_GREEN[2], (245.0 * op) as u8));
        self.text_ui(true, true, &kd_txt, 10.5, rect.left + 24.0, rect.bottom - 17.0, 230.0, TextAlign::Left, GOOGLE_GREEN, op);
        self.text_ui(false, false, "KageDrop LAN", 10.0, rect.left + bar_w - 130.0, rect.bottom - 17.0, 124.0, TextAlign::Right, ON_SURFACE_VAR, op);
    }

    /// Animated pixel-art icons for each real device category.
    fn draw_device_pixel_icon(
        &mut self,
        cat: qi_core::DeviceCategory,
        x: f32,
        y: f32,
        c: [u8; 3],
        phase: f32,
        op: f32,
    ) {
        let a = (245.0 * op) as u8;
        let pulse = (phase * std::f32::consts::TAU).sin();
        let bob = if pulse > 0.35 { -1.5 } else { 0.0 };
        let yy = y + bob;

        match cat {
            qi_core::DeviceCategory::Phone => {
                // Pixel smartphone body + lit screen + top notch + pulsing notification dot
                self.fill_px(x + 4.0, yy + 1.0, 12.0, 17.0, rgba(c[0], c[1], c[2], a));
                self.fill_px(x + 6.0, yy + 3.0, 8.0, 12.0, rgba(16, 20, 30, a));
                self.fill_px(x + 8.0, yy + 2.0, 4.0, 1.5, rgba(16, 20, 30, a));
                self.fill_px(x + 9.0, yy + 16.0, 2.0, 1.0, rgba(232, 240, 254, a));
                if pulse > -0.1 {
                    self.fill_px(x + 8.0, yy + 7.0, 4.0, 4.0, rgba(c[0], c[1], c[2], a));
                }
            }
            qi_core::DeviceCategory::Gamepad => {
                self.fill_px(x + 2.0, yy + 4.0, 18.0, 10.0, rgba(44, 52, 72, a));
                self.fill_px(x + 1.0, yy + 8.0, 4.0, 8.0, rgba(44, 52, 72, a));
                self.fill_px(x + 17.0, yy + 8.0, 4.0, 8.0, rgba(44, 52, 72, a));
                self.fill_px(x + 5.0, yy + 7.0, 4.0, 2.0, rgba(232, 240, 254, a));
                let led = if pulse > 0.0 { c } else { [255, 255, 255] };
                self.fill_px(x + 14.0, yy + 7.0, 3.0, 3.0, rgba(led[0], led[1], led[2], a));
            }
            qi_core::DeviceCategory::Headset => {
                self.fill_px(x + 4.0, yy + 2.0, 12.0, 3.0, rgba(c[0], c[1], c[2], a));
                self.fill_px(x + 2.0, yy + 5.0, 4.0, 9.0, rgba(c[0], c[1], c[2], a));
                self.fill_px(x + 14.0, yy + 5.0, 4.0, 9.0, rgba(c[0], c[1], c[2], a));
                // Animated sound-wave bars between earcups
                let h1 = if pulse > 0.0 { 6.0 } else { 3.0 };
                let h2 = if pulse > 0.0 { 3.0 } else { 6.0 };
                self.fill_px(x + 8.0, yy + 11.0 - h1 * 0.5, 2.0, h1, rgba(138, 180, 248, a));
                self.fill_px(x + 11.0, yy + 11.0 - h2 * 0.5, 2.0, h2, rgba(138, 180, 248, a));
            }
            qi_core::DeviceCategory::Wireless24 => {
                self.fill_px(x + 6.0, yy + 6.0, 6.0, 10.0, rgba(44, 52, 72, a));
                self.fill_px(x + 7.0, yy + 3.0, 4.0, 3.0, rgba(c[0], c[1], c[2], a));
                if pulse > -0.2 {
                    self.fill_px(x + 14.0, yy + 4.0, 2.0, 8.0, rgba(c[0], c[1], c[2], a));
                }
                if pulse > 0.3 {
                    self.fill_px(x + 18.0, yy + 2.0, 2.0, 12.0, rgba(c[0], c[1], c[2], a));
                }
            }
            qi_core::DeviceCategory::Bluetooth => {
                self.fill_px(x + 8.0, yy + 1.0, 3.0, 15.0, rgba(c[0], c[1], c[2], a));
                self.fill_px(x + 11.0, yy + 3.0, 4.0, 3.0, rgba(c[0], c[1], c[2], a));
                self.fill_px(x + 11.0, yy + 10.0, 4.0, 3.0, rgba(c[0], c[1], c[2], a));
                self.fill_px(x + 5.0, yy + 6.0, 3.0, 2.0, rgba(138, 180, 248, a));
                if pulse > 0.2 {
                    self.fill_px(x + 16.0, yy + 7.0, 2.0, 3.0, rgba(255, 255, 255, a));
                }
            }
            qi_core::DeviceCategory::Battery => {
                self.fill_px(x + 1.0, yy + 4.0, 16.0, 10.0, rgba(44, 52, 72, a));
                self.fill_px(x + 17.0, yy + 7.0, 2.5, 4.0, rgba(c[0], c[1], c[2], a));
                let fill_w = if pulse > 0.0 { 12.0 } else { 8.0 };
                self.fill_px(x + 3.0, yy + 6.0, fill_w, 6.0, rgba(c[0], c[1], c[2], a));
            }
        }
    }

    /// Page 7 — Ubuntu + Docker Server Monitor over Tailscale / SSH Key (zero extra RAM!).
    fn draw_page_server(&mut self, snap: &IslandSnapshot, theme: &ThemeColors, rect: RectF) {
        let op = snap.layout.content_opacity;
        let lx = rect.left + 14.0;
        let rx = rect.right - 14.0;
        let w = rx - lx;
        self.fill_px(lx - 4.0, rect.top + 2.0, w + 8.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (216.0 * op) as u8));

        let st = &snap.server;
        if st.target.is_empty() {
            self.fill_px(lx + 4.0, rect.top + 16.0, w - 8.0, 88.0, rgba(16, 20, 32, (224.0 * op) as u8));
            self.text_ui(true, false, "Chưa gắn máy chủ SSH", 14.0, lx, rect.top + 44.0, w, TextAlign::Center, theme.text_primary, op);
            self.text_ui(false, false, "Thiết lập địa chỉ SSH trong Cài đặt để theo dõi Docker", 11.5, lx, rect.top + 68.0, w, TextAlign::Center, ON_SURFACE_VAR, op);
            return;
        }

        // Top stats strip (Config moved to Settings; clean view + quick SSH action)
        let dot_col = if st.online { GOOGLE_GREEN } else { GOOGLE_RED };
        self.fill_px(lx, rect.top + 10.0, 8.0, 8.0, rgba(dot_col[0], dot_col[1], dot_col[2], (245.0 * op) as u8));
        let hdr = if st.online {
            format!("{} · Load {} · RAM {}% · Disk {}%", st.target, st.load_1m, st.ram_pct, st.disk_pct)
        } else {
            format!("{} · Offline", st.target)
        };
        self.text_ui(true, true, &hdr, 10.5, lx + 13.0, rect.top + 14.0, w - 88.0, TextAlign::Left, theme.text_primary, op);
        self.draw_pixel_btn("SSH", rx - 62.0, rect.top + 4.0, 60.0, 21.0, [20, 44, 84], GOOGLE_BLUE, PRIMARY_M3, op, HitAction::ServerOpenSsh);

        if !st.online {
            let err = st.last_error.as_deref().unwrap_or("Không thể kết nối qua SSH / Tailscale");
            self.text_ui(false, false, err, 12.0, lx, rect.top + 74.0, w, TextAlign::Center, GOOGLE_RED, op);
            return;
        }

        if st.containers.is_empty() {
            self.text_ui(false, false, "Không thấy container Docker nào đang chạy", 12.5, lx, rect.top + 74.0, w, TextAlign::Center, ON_SURFACE_VAR, op);
            return;
        }

        let mut y = rect.top + 32.0;
        for (idx, c) in st.containers.iter().take(3).enumerate() {
            self.fill_px(lx, y, w, 30.0, rgba(20, 25, 38, (240.0 * op) as u8));
            let col = if c.healthy { GOOGLE_GREEN } else { GOOGLE_RED };
            self.fill_px(lx, y, 3.0, 30.0, rgba(col[0], col[1], col[2], (245.0 * op) as u8));
            self.text_ui(true, false, &c.name, 11.8, lx + 10.0, y + 10.0, w - 160.0, TextAlign::Left, theme.text_primary, op);
            self.text_ui(false, true, &c.status, 9.6, lx + 10.0, y + 22.0, w - 160.0, TextAlign::Left, col, op);

            self.draw_pixel_btn("Logs", rx - 122.0, y + 4.0, 52.0, 22.0, SURFACE_HIGH, OUTLINE_VARIANT, PRIMARY_M3, op, HitAction::ServerLogs(idx));
            self.draw_pixel_btn("Restart", rx - 66.0, y + 4.0, 64.0, 22.0, [58, 22, 26], GOOGLE_RED, [248, 178, 172], op, HitAction::ServerRestart(idx));
            y += 34.0;
        }
    }

    /// Page 8 — Big Pixel Clock + Weather (Open-Meteo) + Pomodoro + Your Coding Avatar!
    fn draw_page_tasks(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        self.fill_px(rect.left + 10.0, rect.top + 2.0, rect.right - rect.left - 20.0, rect.bottom - rect.top - 4.0, rgba(10, 13, 22, (208.0 * op) as u8));

        let lx = rect.left + 18.0;
        let ay = rect.top + 6.0;

        self.text_ui(true, true, &snap.time_text, 32.0, lx, ay + 24.0, 148.0, TextAlign::Left, theme.text_primary, op);
        let date_weather = match &snap.weather {
            Some(w) => format!("{} · {} {:.0}°C {}", snap.date_text, w.location_name, w.temp_c, w.condition_vi),
            None => format!("Ngày {} · {}", snap.date_text, snap.pc_name),
        };
        self.text_ui(false, false, &date_weather, 11.8, lx, ay + 54.0, 220.0, TextAlign::Left, ON_SURFACE_VAR, op);

        let rx = rect.left + 196.0;
        let mins = snap.pomodoro.remaining_secs / 60;
        let secs = snap.pomodoro.remaining_secs % 60;
        let phase_vi = match (snap.pomodoro.phase, snap.pomodoro.running) {
            (PomodoroPhase::Focus, true) => "Đang tập trung",
            (PomodoroPhase::Break, true) => "Đang nghỉ ngơi",
            (PomodoroPhase::Focus | PomodoroPhase::Break, false) => "Đang tạm dừng",
            (PomodoroPhase::Idle, _) => "Sẵn sàng",
        };
        self.text_ui(true, true, &format!("{:02}:{:02}", mins, secs), 23.0, rx, ay + 18.0, 118.0, TextAlign::Left, PRIMARY_M3, op);
        self.text_ui(false, false, &format!("{} · {}/{} ly", phase_vi, snap.hydration.cups_today, snap.hydration.daily_goal), 12.5, rx, ay + 44.0, 160.0, TextAlign::Left, ON_SURFACE_VAR, op);

        // Cute Pixel Mini Widget Cam slot:
        // - OFF: live animated chibi + walking cat (matched with advance_sprite!)
        // - ON: real inline mirrored webcam feed right inside this exact 128x68 box!
        let cw = 128.0;
        let ch = 68.0;
        let cx = rect.right - cw - 18.0;
        let cy = rect.top + 8.0;
        self.fill_px(cx, cy, cw, ch, rgba(12, 16, 28, (242.0 * op) as u8));

        if snap.cam_on {
            if let Some((fw, fh, ref rgba_bytes)) = snap.cam_frame_rgba {
                if let Some(size) = tiny_skia::IntSize::from_wh(fw, fh) {
                    if let Some(mut cam_pix) = tiny_skia::Pixmap::new(size.width(), size.height()) {
                        let dst = cam_pix.data_mut();
                        let n = dst.len().min(rgba_bytes.len());
                        dst[..n].copy_from_slice(&rgba_bytes[..n]);
                        let sx = (cw - 4.0) / fw as f32 * self.dpi_scale;
                        let sy = (ch - 4.0) / fh as f32 * self.dpi_scale;
                        let tx = (cx + 2.0) * self.dpi_scale;
                        let ty = (cy + 2.0) * self.dpi_scale;
                        let paint = tiny_skia::PixmapPaint {
                            opacity: op,
                            quality: tiny_skia::FilterQuality::Bilinear,
                            ..Default::default()
                        };
                        self.pixmap.draw_pixmap(
                            0,
                            0,
                            cam_pix.as_ref(),
                            &paint,
                            tiny_skia::Transform::from_scale(sx, sy).post_translate(tx, ty),
                            None,
                        );
                    }
                }
            } else {
                self.text_ui(true, false, "Đang mở cam...", 10.5, cx, cy + ch * 0.5, cw, TextAlign::Center, PRIMARY_M3, op);
            }
        } else if cfg.modules.chibi_mascot {
            // Animated coding chibi + walking Mèo Mướp inside the pixel cam frame
            self.draw_pixel_avatar(
                if snap.pomodoro.running { AvatarPose::Coding } else { AvatarPose::Matcha },
                cx + 38.0,
                cy + 60.0,
                0.56,
                op,
                None,
            );
            let cat_x = cx + 62.0 + (snap.cat.x_norm * 46.0);
            self.draw_pixel_cat(
                if snap.pomodoro.running { CatAction::Sit } else { CatAction::Walk },
                cat_x,
                cy + 60.0,
                0.85,
                snap.cat.facing_right,
                op,
                false,
            );
        }

        let brd_col = if snap.cam_on { GOOGLE_RED } else { GOOGLE_BLUE };
        let brd = rgba(brd_col[0], brd_col[1], brd_col[2], (230.0 * op) as u8);
        self.fill_px(cx, cy, cw, 2.0, brd);
        self.fill_px(cx, cy + ch - 2.0, cw, 2.0, brd);
        self.fill_px(cx, cy, 2.0, ch, brd);
        self.fill_px(cx + cw - 2.0, cy, 2.0, ch, brd);

        // Status dot + CAM toggle pill badge
        let dot_col = if snap.cam_on { GOOGLE_RED } else { GOOGLE_GREEN };
        self.fill_px(cx + 6.0, cy + 7.0, 6.0, 6.0, rgba(dot_col[0], dot_col[1], dot_col[2], (245.0 * op) as u8));
        self.text_ui(true, true, if snap.cam_on { "LIVE" } else { "CAM" }, 9.0, cx + 15.0, cy + 10.0, 36.0, TextAlign::Left, ON_SURFACE, op);
        self.text_ui(true, true, if snap.cam_on { "TẮT" } else { "BẬT" }, 9.0, cx + cw - 30.0, cy + 10.0, 24.0, TextAlign::Right, if snap.cam_on { GOOGLE_RED } else { PRIMARY_M3 }, op);
        self.hit_rects.push(HitRect {
            left: cx,
            top: cy,
            right: cx + cw,
            bottom: cy + ch,
            action: HitAction::ToggleCamWidget,
        });

        // Balanced live system telemetry strip eliminating empty middle-bottom void!
        let ty = rect.top + 82.0;
        let tw = (rect.right - rect.left - 44.0) / 3.0;
        let bat_s = snap
            .telemetry
            .battery_percent
            .map(|b| format!("{b}%"))
            .unwrap_or_else(|| "AC".into());
        let tel = [
            (format!("CPU {:.0}%", snap.telemetry.cpu_percent), GOOGLE_BLUE),
            (format!("RAM {:.0}%", snap.telemetry.ram_percent), GOOGLE_GREEN),
            (format!("Pin {}", bat_s), GOOGLE_YELLOW),
        ];
        for (i, (lbl, col)) in tel.iter().enumerate() {
            let cx = lx + i as f32 * (tw + 4.0);
            self.fill_px(cx, ty, tw, 22.0, rgba(18, 24, 38, (235.0 * op) as u8));
            self.fill_px(cx, ty, 3.0, 22.0, rgba(col[0], col[1], col[2], (240.0 * op) as u8));
            self.text_ui(true, true, lbl, 10.8, cx + 8.0, ty + 11.0, tw - 12.0, TextAlign::Center, *col, op);
        }

        let by = rect.bottom - 32.0;
        let full_w = rect.right - rect.left - 36.0;
        let b1 = (full_w * 0.46).round();
        let b2 = (full_w * 0.25).round();
        let b3 = full_w - b1 - b2 - 12.0;
        let pomo_btn_lbl = if snap.pomodoro.running {
            "Tạm dừng"
        } else if snap.pomodoro.phase != PomodoroPhase::Idle {
            "Tiếp tục"
        } else {
            "Bắt đầu tập trung"
        };
        self.draw_pixel_btn(
            pomo_btn_lbl,
            lx,
            by,
            b1,
            26.0,
            GOOGLE_BLUE,
            PRIMARY_M3,
            [255, 255, 255],
            op,
            HitAction::PomodoroToggle,
        );
        self.draw_pixel_btn("Đặt lại", lx + b1 + 6.0, by, b2, 26.0, SURFACE_HIGH, OUTLINE_VARIANT, ON_SURFACE, op, HitAction::PomodoroReset);
        self.draw_pixel_btn("Cài đặt", lx + b1 + b2 + 12.0, by, b3, 26.0, SURFACE_HIGH, OUTLINE_VARIANT, PRIMARY_M3, op, HitAction::OpenSettings);
    }

    fn draw_toast_notification(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        let cy = (rect.top + rect.bottom) * 0.5;
        // Clicking ANYWHERE on the notification toast opens its URL or source app directly!
        self.hit_rects.push(HitRect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
            action: HitAction::OpenToastSource,
        });
        if cfg.modules.chibi_mascot {
            self.draw_pixel_cat(CatAction::Happy, rect.left + 40.0, cy + 22.0, 0.84, true, op, false);
        }
        if let Some(ToastPayload::Notification(n)) = &snap.toast {
            let is_call = n.badge_tag == "CALL";
            let tx = rect.left + 76.0;
            let right_reserve = if is_call { 164.0 } else { 104.0 };
            self.text_ui(true, false, &format!("[{}] {}", n.badge_tag, n.title), 15.0, tx, rect.top + 28.0, rect.right - right_reserve - tx, TextAlign::Left, if is_call { GOOGLE_GREEN } else { theme.text_primary }, op);
            self.text_ui(false, false, &n.body, 13.0, tx, rect.top + 54.0, rect.right - right_reserve - tx, TextAlign::Left, ON_SURFACE_VAR, op);
            if is_call {
                // iPhone Dynamic Island inline Answer / Decline buttons over BLE ANCS!
                self.draw_pixel_btn("Từ chối", rect.right - 156.0, cy - 14.0, 72.0, 28.0, [74, 20, 24], GOOGLE_RED, [255, 198, 194], op, HitAction::CallDecline);
                self.draw_pixel_btn("Nghe", rect.right - 78.0, cy - 14.0, 64.0, 28.0, [18, 66, 38], GOOGLE_GREEN, [215, 255, 228], op, HitAction::CallAnswer);
            } else {
                self.draw_pixel_btn("Xem ngay", rect.right - 96.0, cy - 14.0, 82.0, 28.0, PRIMARY_M3, PRIMARY_M3, ON_PRIMARY, op, HitAction::OpenToastSource);
            }
        }
        self.draw_pixel_bar(rect.left + 16.0, rect.bottom - 9.0, rect.right - rect.left - 32.0, 5.0, snap.toast_progress, GOOGLE_BLUE, op);
    }

    fn draw_toast_peripheral(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        let cy = (rect.top + rect.bottom) * 0.5;
        if cfg.modules.chibi_mascot {
            let act = match &snap.toast {
                Some(ToastPayload::Peripheral(e)) if e.kind == PeripheralKind::Headphones => CatAction::Music,
                _ => CatAction::Happy,
            };
            self.draw_pixel_cat(act, rect.left + 38.0, cy + 20.0, 0.78, true, op, true);
        }
        if let Some(ToastPayload::Peripheral(ev)) = &snap.toast {
            let accent = match ev.kind {
                PeripheralKind::Gamepad => GOOGLE_GREEN,
                PeripheralKind::Headphones => GOOGLE_BLUE,
                PeripheralKind::BatteryCharging => GOOGLE_YELLOW,
            };
            let status = if ev.connected { "Đã kết nối" } else { "Đã ngắt kết nối" };
            self.text_ui(true, false, &ev.device_name, 15.0, rect.left + 72.0, cy - 10.0, rect.right - rect.left - 144.0, TextAlign::Left, theme.text_primary, op);
            self.text_ui(false, false, status, 13.0, rect.left + 72.0, cy + 12.0, rect.right - rect.left - 144.0, TextAlign::Left, accent, op);
            if let Some(bat) = ev.battery_percent {
                self.fill_px(rect.right - 66.0, cy - 12.0, 52.0, 24.0, rgba(24, 30, 44, (245.0 * op) as u8));
                self.text_ui(true, true, &format!("{}%", bat), 13.0, rect.right - 66.0, cy, 52.0, TextAlign::Center, GOOGLE_GREEN, op);
            }
            self.draw_pixel_bar(rect.left + 16.0, rect.bottom - 9.0, rect.right - rect.left - 32.0, 5.0, snap.toast_progress, accent, op);
        }
    }

    fn draw_toast_volume(&mut self, snap: &IslandSnapshot, theme: &ThemeColors, rect: RectF) {
        let op = snap.layout.content_opacity;
        let cy = (rect.top + rect.bottom) * 0.5;
        if let Some(ToastPayload::Volume(v)) = &snap.toast {
            let col = if v.muted { GOOGLE_RED } else { GOOGLE_BLUE };
            self.text_ui(true, true, if v.muted { "TẮT" } else { "ÂM" }, 13.0, rect.left + 16.0, cy, 36.0, TextAlign::Left, col, op);
            let frac = if v.muted { 0.0 } else { v.volume_percent as f32 / 100.0 };
            self.draw_pixel_bar(rect.left + 56.0, cy - 4.5, rect.right - 116.0 - rect.left, 9.0, frac, col, op);
            self.text_ui(true, true, &format!("{}%", v.volume_percent), 13.5, rect.right - 52.0, cy, 40.0, TextAlign::Right, theme.text_primary, op);
        }
    }

    fn draw_hydration_prompt(
        &mut self,
        snap: &IslandSnapshot,
        cfg: &AppConfig,
        theme: &ThemeColors,
        rect: RectF,
    ) {
        let op = snap.layout.content_opacity;
        if cfg.modules.chibi_mascot {
            self.draw_pixel_cat(CatAction::Drink, rect.left + 48.0, rect.top + 82.0, 0.98, true, op, true);
        }
        let rx = rect.left + 94.0;
        self.text_ui(true, false, "Uống nước thôi bạn ơi!", 16.0, rx, rect.top + 28.0, rect.right - 16.0 - rx, TextAlign::Left, theme.text_primary, op);
        self.text_ui(false, false, &format!("Hôm nay: {}/{} ly · Mèo mướp nhắc đó", snap.hydration.cups_today, snap.hydration.daily_goal), 13.0, rx, rect.top + 50.0, rect.right - 16.0 - rx, TextAlign::Left, ON_SURFACE_VAR, op);

        self.draw_pixel_btn("+1 Đã uống", rx, rect.bottom - 36.0, 118.0, 26.0, PRIMARY_M3, PRIMARY_M3, ON_PRIMARY, op, HitAction::HydrationDone);
        self.draw_pixel_btn("Nhắc sau 10p", rx + 126.0, rect.bottom - 36.0, 116.0, 26.0, SURFACE_HIGH, OUTLINE_VARIANT, ON_SURFACE_VAR, op, HitAction::HydrationSnooze);
    }

    /// 100% Pixel-Art Tactile RPG/Tamagotchi Button (2px pixel border + top bevel highlight)
    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_btn(
        &mut self,
        label: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bg: [u8; 3],
        border: [u8; 3],
        fg: [u8; 3],
        op: f32,
        action: HitAction,
    ) {
        self.fill_px(x, y, w, h, rgba(bg[0], bg[1], bg[2], (242.0 * op) as u8));
        // Top bevel highlight + crisp 2px pixel outline
        self.fill_px(x + 2.0, y + 2.0, w - 4.0, 1.5, rgba(255, 255, 255, (42.0 * op) as u8));
        self.fill_px(x, y, w, 2.0, rgba(border[0], border[1], border[2], (220.0 * op) as u8));
        self.fill_px(x, y + h - 2.0, w, 2.0, rgba(border[0], border[1], border[2], (220.0 * op) as u8));
        self.fill_px(x, y, 2.0, h, rgba(border[0], border[1], border[2], (220.0 * op) as u8));
        self.fill_px(x + w - 2.0, y, 2.0, h, rgba(border[0], border[1], border[2], (220.0 * op) as u8));

        self.text_ui(true, false, label, 12.8, x, y + h * 0.5, w, TextAlign::Center, fg, op);
        self.hit_rects.push(HitRect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
            action,
        });
    }

    /// Custom KageNeko Pixel Brand Emblem (shinobi tabby ears, Google-blue glowing eyes, red scarf).
    fn draw_kage_logo(&mut self, x: f32, y: f32, op: f32) {
        let a = (250.0 * op) as u8;
        // Ears
        self.fill_px(x + 1.0, y, 3.0, 3.0, rgba(206, 168, 128, a));
        self.fill_px(x + 10.0, y, 3.0, 3.0, rgba(206, 168, 128, a));
        // Head
        self.fill_px(x + 1.0, y + 3.0, 12.0, 7.0, rgba(164, 128, 92, a));
        // Shinobi headband
        self.fill_px(x, y + 4.0, 14.0, 2.0, rgba(26, 32, 48, a));
        // Glowing Google-blue eyes
        self.fill_px(x + 3.0, y + 7.0, 2.0, 2.0, rgba(138, 180, 248, a));
        self.fill_px(x + 9.0, y + 7.0, 2.0, 2.0, rgba(138, 180, 248, a));
        // Red shinobi scarf
        self.fill_px(x + 1.0, y + 10.0, 12.0, 2.5, rgba(234, 67, 53, a));
    }

    fn draw_mini_lantern(&mut self, x: f32, y: f32, op: f32) {
        let a = (242.0 * op) as u8;
        self.fill_px(x + 2.0, y, 5.0, 2.0, rgba(32, 36, 48, a));
        self.fill_px(x, y + 2.0, 9.0, 7.0, rgba(GOOGLE_RED[0], GOOGLE_RED[1], GOOGLE_RED[2], a));
        self.fill_px(x + 2.0, y + 4.0, 5.0, 3.0, rgba(GOOGLE_YELLOW[0], GOOGLE_YELLOW[1], GOOGLE_YELLOW[2], a));
        self.fill_px(x + 2.0, y + 9.0, 5.0, 2.0, rgba(32, 36, 48, a));
    }

    fn draw_pixel_note_icon(&mut self, x: f32, y: f32, c: [u8; 3], op: f32) {
        let col = rgba(c[0], c[1], c[2], (245.0 * op) as u8);
        self.fill_px(x, y + 6.0, 4.0, 3.0, col);
        self.fill_px(x + 2.0, y, 2.0, 7.0, col);
        self.fill_px(x + 4.0, y, 5.0, 2.0, col);
        self.fill_px(x + 7.0, y + 2.0, 2.0, 6.0, col);
        self.fill_px(x + 5.0, y + 5.0, 4.0, 3.0, col);
    }

    fn draw_eq_bars(&mut self, bars: &[f32; 8], x: f32, cy: f32, max_h: f32, count: usize, op: f32) {
        let cols = [GOOGLE_BLUE, GOOGLE_GREEN, GOOGLE_YELLOW, GOOGLE_RED];
        for i in 0..count.min(8) {
            let h = (bars[i] * max_h).max(4.0);
            let c = cols[i % cols.len()];
            self.fill_px(x + i as f32 * 6.5, cy - h * 0.5, 4.0, h, rgba(c[0], c[1], c[2], (245.0 * op) as u8));
        }
    }

    fn draw_play_icon(&mut self, cx: f32, cy: f32, c: [u8; 3], op: f32) {
        let col = rgba(c[0], c[1], c[2], (245.0 * op) as u8);
        // Pixel-stepped play triangle!
        self.fill_px(cx - 4.0, cy - 5.0, 2.0, 10.0, col);
        self.fill_px(cx - 2.0, cy - 3.0, 2.0, 6.0, col);
        self.fill_px(cx, cy - 2.0, 2.0, 4.0, col);
        self.fill_px(cx + 2.0, cy - 1.0, 2.0, 2.0, col);
    }

    fn draw_pause_icon(&mut self, cx: f32, cy: f32, c: [u8; 3], op: f32) {
        let col = rgba(c[0], c[1], c[2], (245.0 * op) as u8);
        self.fill_px(cx - 4.0, cy - 5.0, 3.0, 10.0, col);
        self.fill_px(cx + 1.0, cy - 5.0, 3.0, 10.0, col);
    }

    fn draw_prev_icon(&mut self, cx: f32, cy: f32, c: [u8; 3], op: f32) {
        let col = rgba(c[0], c[1], c[2], (235.0 * op) as u8);
        self.fill_px(cx - 5.0, cy - 4.0, 2.0, 8.0, col);
        self.fill_px(cx - 1.0, cy - 1.0, 2.0, 2.0, col);
        self.fill_px(cx + 1.0, cy - 3.0, 2.0, 6.0, col);
        self.fill_px(cx + 3.0, cy - 4.0, 2.0, 8.0, col);
    }

    fn draw_next_icon(&mut self, cx: f32, cy: f32, c: [u8; 3], op: f32) {
        let col = rgba(c[0], c[1], c[2], (235.0 * op) as u8);
        self.fill_px(cx + 3.0, cy - 4.0, 2.0, 8.0, col);
        self.fill_px(cx - 5.0, cy - 4.0, 2.0, 8.0, col);
        self.fill_px(cx - 3.0, cy - 3.0, 2.0, 6.0, col);
        self.fill_px(cx - 1.0, cy - 1.0, 2.0, 2.0, col);
    }
}

impl Drop for IslandRenderer {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.dib_bmp);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

fn build_qr_pixmap(url: &str) -> Option<Pixmap> {
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    let w = code.width() as u32;
    let quiet = 1u32;
    let side = w + quiet * 2;
    let mut pix = Pixmap::new(side, side)?;
    pix.fill(Color::WHITE);
    let data = pix.data_mut();
    for y in 0..w {
        for x in 0..w {
            if code[(x as usize, y as usize)] == qrcode::Color::Dark {
                let px = x + quiet;
                let py = y + quiet;
                let idx = ((py * side + px) * 4) as usize;
                data[idx] = 11;
                data[idx + 1] = 14;
                data[idx + 2] = 23;
                data[idx + 3] = 255;
            }
        }
    }
    Some(pix)
}

fn load_thumbnail_pixmap(path: &std::path::Path) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 24 * 1024 * 1024 {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "png" {
        return Pixmap::decode_png(&bytes).ok();
    }
    if ext == "bmp" && bytes.len() >= 54 && &bytes[0..2] == b"BM" {
        let data_off = u32::from_le_bytes(bytes[10..14].try_into().ok()?) as usize;
        let width = i32::from_le_bytes(bytes[18..22].try_into().ok()?);
        let height_raw = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
        let bpp = u16::from_le_bytes(bytes[28..30].try_into().ok()?);
        if width <= 0 || height_raw == 0 || (bpp != 24 && bpp != 32) {
            return None;
        }
        let top_down = height_raw < 0;
        let height = height_raw.unsigned_abs();
        let w = width as u32;
        let step = (bpp / 8) as usize;
        let row_stride = ((w as usize * step) + 3) & !3;
        // Downsample straight to 40x30 for tiny memory footprint!
        let tw = 40u32;
        let th = 30u32;
        let mut pix = Pixmap::new(tw, th)?;
        let out = pix.data_mut();
        for ty in 0..th {
            let sy = (ty as usize * height as usize) / th as usize;
            let file_y = if top_down { sy } else { height as usize - 1 - sy };
            let row_start = data_off + file_y * row_stride;
            for tx in 0..tw {
                let sx = (tx as usize * w as usize) / tw as usize;
                let si = row_start + sx * step;
                if si + 2 < bytes.len() {
                    let b = bytes[si];
                    let g = bytes[si + 1];
                    let r = bytes[si + 2];
                    let di = ((ty * tw + tx) * 4) as usize;
                    out[di] = r;
                    out[di + 1] = g;
                    out[di + 2] = b;
                    out[di + 3] = 255;
                }
            }
        }
        return Some(pix);
    }
    None
}

fn wrap_two_lines(text: &str, max_chars: usize) -> (String, Option<String>) {
    if text.chars().count() <= max_chars {
        return (text.to_string(), None);
    }
    let mut line1 = String::new();
    let mut line2 = String::new();
    let mut on_second = false;
    for word in text.split_whitespace() {
        if !on_second {
            let next_len = line1.chars().count() + word.chars().count() + usize::from(!line1.is_empty());
            if next_len <= max_chars || line1.is_empty() {
                if !line1.is_empty() {
                    line1.push(' ');
                }
                line1.push_str(word);
                continue;
            }
            on_second = true;
        }
        if !line2.is_empty() {
            line2.push(' ');
        }
        line2.push_str(word);
    }
    if line2.is_empty() {
        (line1, None)
    } else {
        (line1, Some(line2))
    }
}

fn pixel_stepped_path(x: f32, y: f32, w: f32, h: f32, cut: f32) -> Option<Path> {
    let c = cut.min(w * 0.25).min(h * 0.25);
    let mut pb = PathBuilder::new();
    pb.move_to(x + c, y);
    pb.line_to(x + w - c, y);
    pb.line_to(x + w, y + c);
    pb.line_to(x + w, y + h - c);
    pb.line_to(x + w - c, y + h);
    pb.line_to(x + c, y + h);
    pb.line_to(x, y + h - c);
    pb.line_to(x, y + c);
    pb.close();
    pb.finish()
}
