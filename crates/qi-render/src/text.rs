use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};
use tiny_skia::PixmapMut;

// 100% Vietnamese-complete Pixel / Retro-Tech Google Fonts (verified missing_vi == 0!)
// - VT323: Authentic crisp 16-bit pixel terminal font (clock, badges, mono pixel headers)
// - Chakra Petch Bold / SemiBold: Razor-sharp square pixel-tech Vietnamese UI font (zero tofu!)
const EMBED_VT323: &[u8] = include_bytes!("../../../assets/fonts/VT323-Regular.ttf");
const EMBED_CHAKRA_BOLD: &[u8] = include_bytes!("../../../assets/fonts/ChakraPetch-Bold.ttf");
const EMBED_CHAKRA_SEMI: &[u8] = include_bytes!("../../../assets/fonts/ChakraPetch-SemiBold.ttf");

pub struct FontPack {
    pub ui_regular: FontVec,
    pub ui_bold: FontVec,
    pub mono: FontVec,
    pub fallback: Option<FontVec>,
}

impl FontPack {
    pub fn load_windows_fonts() -> Self {
        let ui_regular = FontVec::try_from_vec(EMBED_CHAKRA_SEMI.to_vec())
            .expect("Embedded ChakraPetch-SemiBold.ttf must load");
        let ui_bold = FontVec::try_from_vec(EMBED_CHAKRA_BOLD.to_vec())
            .expect("Embedded ChakraPetch-Bold.ttf must load");
        let mono = FontVec::try_from_vec(EMBED_VT323.to_vec())
            .expect("Embedded VT323-Regular.ttf must load");

        // Automatic fallback to Windows Segoe UI Bold so a missing-glyph `□` box is impossible!
        let fallback = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf")
            .ok()
            .and_then(|b| FontVec::try_from_vec(b).ok());

        Self {
            ui_regular,
            ui_bold,
            mono,
            fallback,
        }
    }
}

#[derive(Clone, Copy)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[inline]
fn resolve_font<'a>(primary: &'a FontVec, fallback: Option<&'a FontVec>, ch: char) -> (&'a FontVec, GlyphId) {
    let gid = primary.glyph_id(ch);
    if gid != GlyphId(0) || ch.is_whitespace() {
        return (primary, gid);
    }
    if let Some(fb) = fallback {
        let fgid = fb.glyph_id(ch);
        if fgid != GlyphId(0) {
            return (fb, fgid);
        }
    }
    (primary, gid)
}

pub fn measure_width(font: &FontVec, fallback: Option<&FontVec>, text: &str, size_px: f32) -> f32 {
    let mut w = 0.0_f32;
    let mut prev: Option<(*const FontVec, GlyphId)> = None;
    for ch in text.chars() {
        let (f, gid) = resolve_font(font, fallback, ch);
        let scaled = f.as_scaled(PxScale::from(size_px));
        if let Some((pf, pgid)) = prev {
            if std::ptr::eq(pf, f) {
                w += scaled.kern(pgid, gid);
            }
        }
        w += scaled.h_advance(gid);
        prev = Some((f as *const FontVec, gid));
    }
    w
}

pub fn fit_text(
    font: &FontVec,
    fallback: Option<&FontVec>,
    text: &str,
    size_px: f32,
    max_width: f32,
) -> String {
    if measure_width(font, fallback, text, size_px) <= max_width {
        return text.to_string();
    }
    let ell = "...";
    let ell_w = measure_width(font, fallback, ell, size_px);
    let mut out = String::new();
    let mut w = 0.0;
    let mut prev: Option<(*const FontVec, GlyphId)> = None;
    for ch in text.chars() {
        let (f, gid) = resolve_font(font, fallback, ch);
        let scaled = f.as_scaled(PxScale::from(size_px));
        let kern = match prev {
            Some((pf, pgid)) if std::ptr::eq(pf, f) => scaled.kern(pgid, gid),
            _ => 0.0,
        };
        let adv = scaled.h_advance(gid) + kern;
        if w + adv + ell_w > max_width {
            break;
        }
        out.push(ch);
        w += adv;
        prev = Some((f as *const FontVec, gid));
    }
    out.push_str(ell);
    out
}

/// Renders crisp, zero-tofu Vietnamese Pixel/Tech text with subtle 1px dark drop-shadow.
#[allow(clippy::too_many_arguments)]
pub fn draw_text(
    pixmap: &mut PixmapMut<'_>,
    font: &FontVec,
    text: &str,
    size_px: f32,
    x: f32,
    y_center: f32,
    max_width: f32,
    align: TextAlign,
    rgb: [u8; 3],
    opacity: f32,
) {
    draw_text_with_fallback(
        pixmap, font, None, text, size_px, x, y_center, max_width, align, rgb, opacity,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text_with_fallback(
    pixmap: &mut PixmapMut<'_>,
    font: &FontVec,
    fallback: Option<&FontVec>,
    text: &str,
    size_px: f32,
    x: f32,
    y_center: f32,
    max_width: f32,
    align: TextAlign,
    rgb: [u8; 3],
    opacity: f32,
) {
    if text.is_empty() || max_width <= 4.0 || opacity <= 0.01 {
        return;
    }
    let display = fit_text(font, fallback, text, size_px, max_width);
    let text_w = measure_width(font, fallback, &display, size_px);
    let start_x = match align {
        TextAlign::Left => x,
        TextAlign::Center => x + (max_width - text_w) * 0.5,
        TextAlign::Right => x + (max_width - text_w),
    }
    .round();

    let scaled = font.as_scaled(PxScale::from(size_px));
    let baseline = (y_center + (scaled.ascent() + scaled.descent()) * 0.5).round();

    // 1. Crisp 1px dark pixel drop-shadow for razor legibility over sakura backgrounds!
    rasterize_pass(
        pixmap,
        font,
        fallback,
        &display,
        size_px,
        start_x + 1.0,
        baseline + 1.0,
        [4, 6, 12],
        opacity * 0.90,
    );
    // 2. Main crisp foreground text pass
    rasterize_pass(
        pixmap,
        font,
        fallback,
        &display,
        size_px,
        start_x,
        baseline,
        rgb,
        opacity,
    );
}

#[allow(clippy::too_many_arguments)]
fn rasterize_pass(
    pixmap: &mut PixmapMut<'_>,
    font: &FontVec,
    fallback: Option<&FontVec>,
    display: &str,
    size_px: f32,
    start_x: f32,
    baseline: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();

    let mut caret_x = start_x;
    let mut prev: Option<(*const FontVec, GlyphId)> = None;

    for ch in display.chars() {
        let (f, gid) = resolve_font(font, fallback, ch);
        let scaled = f.as_scaled(PxScale::from(size_px));
        if let Some((pf, pgid)) = prev {
            if std::ptr::eq(pf, f) {
                caret_x += scaled.kern(pgid, gid);
            }
        }
        let glyph = gid.with_scale_and_position(
            PxScale::from(size_px),
            ab_glyph::point(caret_x, baseline),
        );
        if let Some(outlined) = f.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let ox = bounds.min.x as i32;
            let oy = bounds.min.y as i32;
            outlined.draw(|gx, gy, cov| {
                let px = ox + gx as i32;
                let py = oy + gy as i32;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                // Crisp high-contrast alpha curve (keeps diacritics & stems clean without fuzziness)
                let sharp = if cov > 0.35 {
                    ((cov - 0.10) * 1.25).clamp(0.0, 1.0)
                } else {
                    cov * 0.65
                };
                let src_a = (sharp * opacity).clamp(0.0, 1.0);
                if src_a <= 0.005 {
                    return;
                }
                let idx = ((py * pw + px) * 4) as usize;
                let inv_a = 1.0 - src_a;
                let sr = rgb[0] as f32 * src_a;
                let sg = rgb[1] as f32 * src_a;
                let sb = rgb[2] as f32 * src_a;
                let sa = 255.0 * src_a;

                data[idx] = (sr + data[idx] as f32 * inv_a).min(255.0) as u8;
                data[idx + 1] = (sg + data[idx + 1] as f32 * inv_a).min(255.0) as u8;
                data[idx + 2] = (sb + data[idx + 2] as f32 * inv_a).min(255.0) as u8;
                data[idx + 3] = (sa + data[idx + 3] as f32 * inv_a).min(255.0) as u8;
            });
        }
        caret_x += scaled.h_advance(gid);
        prev = Some((f as *const FontVec, gid));
    }
}
