use qi_core::AccentTheme;
use tiny_skia::Color;

#[inline]
pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

#[inline]
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

// Stitch DESIGN.md — Material 3 Dark Obsidian + Google Developer Neo palette
pub const OBSIDIAN: [u8; 3] = [15, 17, 23];          // #0F1117
pub const SURFACE_LOW: [u8; 3] = [21, 24, 33];       // #151821
pub const SURFACE: [u8; 3] = [26, 30, 41];           // #1A1E29
pub const SURFACE_HIGH: [u8; 3] = [34, 39, 54];      // #222736
pub const OUTLINE_VARIANT: [u8; 3] = [44, 49, 61];   // #2C313D

pub const ON_SURFACE: [u8; 3] = [232, 234, 237];     // #E8EAED
pub const ON_SURFACE_VAR: [u8; 3] = [154, 160, 166]; // #9AA0A6
pub const ON_PRIMARY: [u8; 3] = [0, 46, 105];        // #002E69
pub const PRIMARY_M3: [u8; 3] = [138, 180, 248];     // #8AB4F8

pub const GOOGLE_BLUE: [u8; 3] = [66, 133, 244];     // #4285F4
pub const GOOGLE_GREEN: [u8; 3] = [52, 168, 83];     // #34A853
pub const GOOGLE_YELLOW: [u8; 3] = [251, 188, 4];    // #FBBC04
pub const GOOGLE_RED: [u8; 3] = [234, 67, 53];       // #EA4335

pub struct ThemeColors {
    pub bg: Color,
    pub surface: Color,
    pub surface_high: Color,
    pub outline: Color,
    pub text_primary: [u8; 3],
    pub text_secondary: [u8; 3],
    pub accent: [u8; 3],
    pub accent_soft: [u8; 3],
    pub is_google_neo: bool,
}

impl ThemeColors {
    pub fn from_theme(theme: AccentTheme, opacity: f32) -> Self {
        let a = (opacity.clamp(0.75, 0.99) * 255.0) as u8;
        let bg = rgba(OBSIDIAN[0], OBSIDIAN[1], OBSIDIAN[2], a);
        let surface = rgba(SURFACE[0], SURFACE[1], SURFACE[2], 242);
        let surface_high = rgba(SURFACE_HIGH[0], SURFACE_HIGH[1], SURFACE_HIGH[2], 245);
        let outline = rgba(OUTLINE_VARIANT[0], OUTLINE_VARIANT[1], OUTLINE_VARIANT[2], 230);

        match theme {
            AccentTheme::NeoGoogle => Self {
                bg,
                surface,
                surface_high,
                outline,
                text_primary: ON_SURFACE,
                text_secondary: ON_SURFACE_VAR,
                accent: GOOGLE_BLUE,
                accent_soft: PRIMARY_M3,
                is_google_neo: true,
            },
            AccentTheme::Emerald => Self {
                bg,
                surface,
                surface_high,
                outline,
                text_primary: ON_SURFACE,
                text_secondary: ON_SURFACE_VAR,
                accent: GOOGLE_GREEN,
                accent_soft: [129, 201, 149],
                is_google_neo: false,
            },
            AccentTheme::Cyan => Self {
                bg,
                surface,
                surface_high,
                outline,
                text_primary: ON_SURFACE,
                text_secondary: ON_SURFACE_VAR,
                accent: [56, 189, 248],
                accent_soft: [125, 211, 252],
                is_google_neo: false,
            },
            AccentTheme::Amber => Self {
                bg,
                surface,
                surface_high,
                outline,
                text_primary: ON_SURFACE,
                text_secondary: ON_SURFACE_VAR,
                accent: GOOGLE_YELLOW,
                accent_soft: [253, 214, 99],
                is_google_neo: false,
            },
            AccentTheme::Monochrome => Self {
                bg,
                surface,
                surface_high,
                outline,
                text_primary: ON_SURFACE,
                text_secondary: ON_SURFACE_VAR,
                accent: [226, 232, 240],
                accent_soft: [148, 163, 184],
                is_google_neo: false,
            },
        }
    }
}
