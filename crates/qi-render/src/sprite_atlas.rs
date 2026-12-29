use gif::{ColorOutput, DecodeOptions, DisposalMethod};
use qi_core::{AppConfig, CatAction};
use std::collections::HashMap;
use std::fs::File;
use std::io::Cursor;
use std::path::Path;
use tiny_skia::Pixmap;

// Embedded frame-by-frame Pixel Mèo Mướp sprites
const EMBED_CAT_WALK: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_walk.gif");
const EMBED_CAT_SIT: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_sit.gif");
const EMBED_CAT_PEEK: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_peek.gif");
const EMBED_CAT_HAPPY: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_happy.gif");
const EMBED_CAT_ANGRY: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_angry.gif");
const EMBED_CAT_MUSIC: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_music.gif");
const EMBED_CAT_SLEEP: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_sleep.gif");
const EMBED_CAT_DRINK: &[u8] = include_bytes!("../../../assets/pixel_cat/cat_drink.gif");

// Embedded 16-bit Japanese Google Dev Workspace Background + Pixel Avatar Sprites!
const EMBED_BG_DOJO: &[u8] = include_bytes!("../../../assets/pixel_world/bg_dojo.png");
const EMBED_AVATAR_CODE: &[u8] = include_bytes!("../../../assets/pixel_world/avatar_code.gif");
const EMBED_AVATAR_MATCHA: &[u8] = include_bytes!("../../../assets/pixel_world/avatar_matcha.gif");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AvatarPose {
    Coding,
    Matcha,
}

pub struct SpriteFrame {
    pub pixmap: Pixmap,
    pub delay_secs: f32,
}

pub struct SpriteClip {
    pub frames: Vec<SpriteFrame>,
    pub current_idx: usize,
    pub elapsed: f32,
}

impl SpriteClip {
    pub fn advance(&mut self, dt: f32) -> bool {
        if self.frames.len() <= 1 {
            return false;
        }
        self.elapsed += dt;
        let delay = self.frames[self.current_idx].delay_secs.max(0.04);
        if self.elapsed >= delay {
            self.elapsed %= delay;
            self.current_idx = (self.current_idx + 1) % self.frames.len();
            return true;
        }
        false
    }

    pub fn current(&self) -> Option<&Pixmap> {
        self.frames.get(self.current_idx).map(|f| &f.pixmap)
    }
}

/// Self-contained CPU pixel-art atlas: 16-bit Dojo background + Pixel Avatar + 8 Pixel Mèo Mướp actions.
pub struct ChibiSpriteAtlas {
    cat_clips: HashMap<CatAction, SpriteClip>,
    avatar_clips: HashMap<AvatarPose, SpriteClip>,
    pub bg_dojo: Option<Pixmap>,
}

impl ChibiSpriteAtlas {
    pub fn load_all() -> Self {
        let mut cat_clips = HashMap::new();
        let custom_dir = AppConfig::custom_chibi_dir();

        for action in CatAction::all() {
            let custom_path = custom_dir.join(action.filename());
            let loaded = if custom_path.exists() {
                Self::decode_gif_file(&custom_path).ok()
            } else {
                None
            };

            let clip = loaded.or_else(|| {
                let bytes = Self::embedded_cat_bytes(action);
                Self::decode_gif_reader(Cursor::new(bytes)).ok()
            });

            if let Some(c) = clip {
                cat_clips.insert(action, c);
            }
        }

        let mut avatar_clips = HashMap::new();
        if let Ok(c) = Self::decode_gif_reader(Cursor::new(EMBED_AVATAR_CODE)) {
            avatar_clips.insert(AvatarPose::Coding, c);
        }
        if let Ok(c) = Self::decode_gif_reader(Cursor::new(EMBED_AVATAR_MATCHA)) {
            avatar_clips.insert(AvatarPose::Matcha, c);
        }

        let bg_dojo = Pixmap::decode_png(EMBED_BG_DOJO).ok();

        Self {
            cat_clips,
            avatar_clips,
            bg_dojo,
        }
    }

    pub fn reload(&mut self) {
        *self = Self::load_all();
    }

    fn embedded_cat_bytes(action: CatAction) -> &'static [u8] {
        match action {
            CatAction::Walk => EMBED_CAT_WALK,
            CatAction::Sit => EMBED_CAT_SIT,
            CatAction::PeekPull => EMBED_CAT_PEEK,
            CatAction::Happy => EMBED_CAT_HAPPY,
            CatAction::Angry => EMBED_CAT_ANGRY,
            CatAction::Music => EMBED_CAT_MUSIC,
            CatAction::Sleep => EMBED_CAT_SLEEP,
            CatAction::Drink => EMBED_CAT_DRINK,
        }
    }

    fn decode_gif_file(path: &Path) -> Result<SpriteClip, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        Self::decode_gif_reader(file)
    }

    fn decode_gif_reader<R: std::io::Read>(reader: R) -> Result<SpriteClip, String> {
        let mut opts = DecodeOptions::new();
        opts.set_color_output(ColorOutput::RGBA);
        let mut decoder = opts.read_info(reader).map_err(|e| e.to_string())?;

        let cw = decoder.width() as usize;
        let ch = decoder.height() as usize;
        if cw == 0 || ch == 0 {
            return Err("Empty GIF".into());
        }

        let mut canvas = vec![0u8; cw * ch * 4];
        let mut frames = Vec::new();

        while let Some(frame) = decoder.read_next_frame().map_err(|e| e.to_string())? {
            let prev_canvas = if frame.dispose == DisposalMethod::Previous {
                Some(canvas.clone())
            } else {
                None
            };

            let fw = frame.width as usize;
            let fh = frame.height as usize;
            let fl = frame.left as usize;
            let ft = frame.top as usize;

            for y in 0..fh {
                let dy = ft + y;
                if dy >= ch {
                    continue;
                }
                for x in 0..fw {
                    let dx = fl + x;
                    if dx >= cw {
                        continue;
                    }
                    let si = (y * fw + x) * 4;
                    let a = frame.buffer[si + 3];
                    if a > 0 {
                        let di = (dy * cw + dx) * 4;
                        canvas[di..di + 4].copy_from_slice(&frame.buffer[si..si + 4]);
                    }
                }
            }

            let mut pix = Pixmap::new(cw as u32, ch as u32).ok_or("Pixmap alloc failed")?;
            let dst = pix.data_mut();
            for i in (0..canvas.len()).step_by(4) {
                let r = canvas[i] as u16;
                let g = canvas[i + 1] as u16;
                let b = canvas[i + 2] as u16;
                let a = canvas[i + 3] as u16;
                dst[i] = ((r * a + 127) / 255) as u8;
                dst[i + 1] = ((g * a + 127) / 255) as u8;
                dst[i + 2] = ((b * a + 127) / 255) as u8;
                dst[i + 3] = a as u8;
            }

            let delay_secs = (frame.delay.max(4) as f32) * 0.01;
            frames.push(SpriteFrame {
                pixmap: pix,
                delay_secs,
            });

            match frame.dispose {
                DisposalMethod::Background => {
                    for y in 0..fh {
                        let dy = ft + y;
                        if dy >= ch {
                            continue;
                        }
                        for x in 0..fw {
                            let dx = fl + x;
                            if dx >= cw {
                                continue;
                            }
                            let di = (dy * cw + dx) * 4;
                            canvas[di..di + 4].fill(0);
                        }
                    }
                }
                DisposalMethod::Previous => {
                    if let Some(prev) = prev_canvas {
                        canvas = prev;
                    }
                }
                _ => {}
            }
        }

        if frames.is_empty() {
            return Err("No frames".into());
        }

        Ok(SpriteClip {
            frames,
            current_idx: 0,
            elapsed: 0.0,
        })
    }

    pub fn advance(&mut self, action: CatAction, avatar_pose: AvatarPose, dt: f32) -> bool {
        let mut changed = false;
        if let Some(clip) = self.cat_clips.get_mut(&action) {
            changed |= clip.advance(dt);
        }
        if let Some(clip) = self.avatar_clips.get_mut(&avatar_pose) {
            changed |= clip.advance(dt);
        }
        changed
    }

    pub fn cat_frame(&self, action: CatAction) -> Option<&Pixmap> {
        self.cat_clips
            .get(&action)
            .or_else(|| self.cat_clips.get(&CatAction::Sit))
            .and_then(|c| c.current())
    }

    pub fn avatar_frame(&self, pose: AvatarPose) -> Option<&Pixmap> {
        self.avatar_clips
            .get(&pose)
            .or_else(|| self.avatar_clips.get(&AvatarPose::Coding))
            .and_then(|c| c.current())
    }
}
