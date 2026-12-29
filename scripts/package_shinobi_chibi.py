"""
Kage — High-Craft Soft-Matte Chroma-Key & Animated Chibi GIF Packager
Processes our custom Shinobi Avatar + Mèo Mướp character sheets into crisp
transparent animated GIFs (128x128 RGBA -> zero magenta fringe on dark #0F1117).
"""

import math
import shutil
from collections import deque
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SRC_DIR = ROOT / "assets" / "source"
OUT_DIR = ROOT / "assets" / "chibi"
SRC_DIR.mkdir(parents=True, exist_ok=True)
OUT_DIR.mkdir(parents=True, exist_ok=True)

SCRATCH_MASTER = Path(
    r"C:\Users\QuangDev\.gemini\antigravity\brain\47d293fc-489c-4521-9f49-ed6a7a604e31\scratch\art_master\generated.png"
)
SCRATCH_EMOTIONS = Path(
    r"C:\Users\QuangDev\.gemini\antigravity\brain\47d293fc-489c-4521-9f49-ed6a7a604e31\scratch\art_emotions\generated.png"
)


def chroma_key_magenta_flood(im: Image.Image) -> Image.Image:
    """Exterior flood-fill magenta key + edge despill (protects interior cheeks & red scarf!)."""
    arr = np.array(im.convert("RGBA"), dtype=np.float32)
    h, w, _ = arr.shape
    r, g, b = arr[:, :, 0], arr[:, :, 1], arr[:, :, 2]

    # Magenta distance: high R, low G, high B
    mag_score = np.minimum(r, b) - g
    is_bg_candidate = (mag_score > 75.0) & (r > 135.0) & (b > 135.0)

    visited = np.zeros((h, w), dtype=bool)
    q = deque()
    for x in range(w):
        if is_bg_candidate[0, x]:
            visited[0, x] = True
            q.append((0, x))
        if is_bg_candidate[h - 1, x]:
            visited[h - 1, x] = True
            q.append((h - 1, x))
    for y in range(h):
        if is_bg_candidate[y, 0] and not visited[y, 0]:
            visited[y, 0] = True
            q.append((y, 0))
        if is_bg_candidate[y, w - 1] and not visited[y, w - 1]:
            visited[y, w - 1] = True
            q.append((y, w - 1))

    while q:
        cy, cx = q.popleft()
        for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
            if 0 <= ny < h and 0 <= nx < w and not visited[ny, nx] and is_bg_candidate[ny, nx]:
                visited[ny, nx] = True
                q.append((ny, nx))

    # Also key enclosed pure chroma-key magenta holes (e.g., under arms / headphones)
    # Pure neon magenta (high R, very low G, high B) never appears in skin/hair/scarf!
    enclosed_magenta = (r > 200.0) & (g < 65.0) & (b > 200.0) & (mag_score > 140.0)
    bg_mask = visited | enclosed_magenta
    alpha = np.where(bg_mask, 0.0, 255.0)

    # Dilate bg_mask 2px for clean edge despill & anti-fringe trim
    edge = bg_mask.copy()
    for _ in range(2):
        padded = np.pad(edge, 1, mode="constant", constant_values=False)
        edge = (
            padded[:-2, 1:-1]
            | padded[2:, 1:-1]
            | padded[1:-1, :-2]
            | padded[1:-1, 2:]
            | edge
        )
    fringe = edge & (~bg_mask)
    # Remove any residual pinkish-magenta spill on the 2px outline fringe
    fringe_mag = fringe & (mag_score > 24.0)
    arr[:, :, 0] = np.where(fringe_mag, np.minimum(r, g + 14.0), r)
    arr[:, :, 2] = np.where(fringe_mag, np.minimum(b, g + 14.0), b)
    # Trim ultra-magenta halo pixels completely
    alpha = np.where(fringe & (mag_score > 50.0), 0.0, alpha)

    arr[:, :, 3] = alpha
    return Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), "RGBA")


def crop_and_fit(im: Image.Image, size: int = 128, pad: int = 8) -> Image.Image:
    bbox = im.getbbox()
    if bbox:
        im = im.crop(bbox)
    w, h = im.size
    avail = size - pad * 2
    scale = min(avail / max(w, 1), avail / max(h, 1))
    nw, nh = max(1, int(round(w * scale))), max(1, int(round(h * scale)))
    resized = im.resize((nw, nh), Image.Resampling.LANCZOS)
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas.paste(resized, ((size - nw) // 2, size - pad - nh), resized)
    return canvas


def animate_pose(base: Image.Image, style: str, size: int = 128) -> tuple[list[Image.Image], int]:
    """Creates fluid 8-frame micro-motion animation anchored at the bottom (no float/jitter)."""
    frames = []
    n = 8
    w, h = base.size

    for i in range(n):
        t = i / n * math.tau
        canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))

        if style == "breathe":
            sy = 1.0 + 0.022 * math.sin(t)
            sx = 1.0 - 0.012 * math.sin(t)
            dx = 0
            dy = int(round(-1.5 * math.sin(t)))
            rot = 0.8 * math.sin(t)
            delay = 140
        elif style == "music":
            sy = 1.0 + 0.035 * abs(math.sin(t))
            sx = 1.0 - 0.02 * abs(math.sin(t))
            dx = int(round(2.5 * math.sin(t)))
            dy = int(round(-3.5 * abs(math.sin(t))))
            rot = 3.2 * math.sin(t)
            delay = 95
        elif style == "focus":
            sy = 1.0 + 0.018 * math.sin(t)
            sx = 1.0
            dx = 0
            dy = int(round(-1.2 * math.sin(t)))
            rot = 0.0
            delay = 130
        elif style == "hydrate":
            sy = 1.0 + 0.025 * math.sin(t)
            sx = 1.0 - 0.01 * math.sin(t)
            dx = 0
            dy = int(round(-3.0 * abs(math.sin(t))))
            rot = 2.0 * math.sin(t)
            delay = 120
        elif style == "gamepad":
            sy = 1.0 + 0.03 * abs(math.sin(t * 2))
            sx = 1.0 - 0.015 * abs(math.sin(t * 2))
            dx = int(round(2.0 * math.sin(t)))
            dy = int(round(-2.5 * abs(math.sin(t * 2))))
            rot = 2.4 * math.sin(t)
            delay = 100
        elif style == "sleep":
            sy = 1.0 + 0.028 * math.sin(t)
            sx = 1.0 - 0.014 * math.sin(t)
            dx = 0
            dy = int(round(1.5 * math.sin(t)))
            rot = 1.2 * math.sin(t)
            delay = 190
        else:
            sy = 1.0 + 0.025 * math.sin(t)
            sx = 1.0
            dx = 0
            dy = int(round(-2.0 * abs(math.sin(t))))
            rot = 1.5 * math.sin(t)
            delay = 120

        nw = max(1, int(round(w * sx)))
        nh = max(1, int(round(h * sy)))
        pose = base.resize((nw, nh), Image.Resampling.LANCZOS)
        if abs(rot) > 0.1:
            pose = pose.rotate(rot, resample=Image.Resampling.BICUBIC, expand=False)

        px = (size - nw) // 2 + dx
        py = (size - nh) + dy
        canvas.paste(pose, (px, py), pose)

        # Crisp Google-colored floating micro-particles per mood
        draw = ImageDraw.Draw(canvas)
        if style == "focus":
            # Subtle pulsing Google Blue chakra spark
            r_dot = 2 + (i % 2)
            cy = 24 - (i % 4) * 3
            draw.ellipse((100 - r_dot, cy - r_dot, 100 + r_dot, cy + r_dot), fill=(66, 133, 244, 220))
            draw.ellipse((24 - 1, cy + 8 - 1, 24 + 1, cy + 8 + 1), fill=(56, 189, 248, 200))
        elif style == "music":
            cols = [(66, 133, 244, 235), (52, 168, 83, 235), (251, 188, 4, 235), (234, 67, 53, 235)]
            c = cols[i % 4]
            ny = 20 - (i % 4) * 3
            draw.ellipse((104, ny, 111, ny + 7), fill=c)
        elif style == "hydrate":
            dy2 = 16 + (i % 4) * 4
            draw.ellipse((18, dy2, 24, dy2 + 7), fill=(56, 189, 248, 225))
            draw.ellipse((104, dy2 + 4, 109, dy2 + 9), fill=(138, 180, 248, 220))
        elif style == "charging":
            c = (52, 168, 83, 240) if i % 2 == 0 else (251, 188, 4, 240)
            draw.polygon([(104, 10), (96, 22), (103, 22), (98, 34), (112, 19), (105, 19)], fill=c)

        frames.append(canvas)

    return frames, delay


def save_transparent_gif(frames: list[Image.Image], path: Path, duration_ms: int):
    p_frames = []
    for im in frames:
        rgba = im.convert("RGBA")
        alpha = rgba.getchannel("A")
        # Composite onto obsidian #0F1117 for anti-aliased edge blending before quantize
        bg = Image.new("RGBA", rgba.size, (15, 17, 23, 255))
        comp = Image.alpha_composite(bg, rgba).convert("RGB")
        p = comp.quantize(colors=255, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE)
        pal = [0, 0, 0] + p.getpalette()[: 255 * 3]
        p_vals = list(p.get_flattened_data())
        a_vals = list(alpha.get_flattened_data())
        p_data = [0 if a < 96 else (v + 1) for v, a in zip(p_vals, a_vals)]
        out = Image.new("P", rgba.size)
        out.putpalette(pal)
        out.putdata(p_data)
        p_frames.append(out)

    p_frames[0].save(
        path,
        save_all=True,
        append_images=p_frames[1:],
        duration=duration_ms,
        loop=0,
        transparency=0,
        disposal=2,
        optimize=False,
    )
    print(f"Packaged {path.name} ({len(p_frames)} frames, {path.stat().st_size // 1024} KB)")


def main():
    if SCRATCH_MASTER.exists():
        shutil.copy2(SCRATCH_MASTER, SRC_DIR / "master_shinobi.png")
    if SCRATCH_EMOTIONS.exists():
        shutil.copy2(SCRATCH_EMOTIONS, SRC_DIR / "emotions_3x2.png")

    master_raw = Image.open(SRC_DIR / "master_shinobi.png")
    emotions_raw = Image.open(SRC_DIR / "emotions_3x2.png")

    ew, eh = emotions_raw.size
    cw, ch = ew // 3, eh // 2

    def slice_cell(col: int, row: int) -> Image.Image:
        cell = emotions_raw.crop((col * cw, row * ch, (col + 1) * cw, (row + 1) * ch))
        return crop_and_fit(chroma_key_magenta_flood(cell), size=128, pad=6)

    master_pose = crop_and_fit(chroma_key_magenta_flood(master_raw), size=128, pad=6)
    pose_idle = slice_cell(0, 0)
    pose_music = slice_cell(1, 0)
    pose_focus = slice_cell(2, 0)
    pose_water = slice_cell(0, 1)
    pose_gamepad = slice_cell(1, 1)
    pose_sleep = slice_cell(2, 1)

    jobs = [
        ("idle_dev.gif", master_pose, "breathe"),
        ("music_vibe.gif", pose_music, "music"),
        ("movie_chill.gif", pose_idle, "breathe"),
        ("drink_water.gif", pose_water, "hydrate"),
        ("gamepad_on.gif", pose_gamepad, "gamepad"),
        ("headset_on.gif", pose_music, "music"),
        ("notify_ping.gif", pose_idle, "hydrate"),
        ("focus_timer.gif", pose_focus, "focus"),
        ("charging_zap.gif", pose_focus, "charging"),
        ("sleepy_night.gif", pose_sleep, "sleep"),
    ]

    for fname, pose, style in jobs:
        frames, delay = animate_pose(pose, style, size=128)
        save_transparent_gif(frames, OUT_DIR / fname, delay)

    # Save a quick dark-background preview contact sheet so we can visually inspect quality!
    preview = Image.new("RGBA", (128 * 5 + 24, 128 * 2 + 16), (15, 17, 23, 255))
    for idx, (_, pose, _) in enumerate(jobs[:10]):
        col = idx % 5
        row = idx // 5
        preview.paste(pose, (8 + col * 128, 8 + row * 128), pose)
    preview.save(SRC_DIR / "preview_dark_check.png")
    print("Saved dark-bg inspection sheet:", SRC_DIR / "preview_dark_check.png")


if __name__ == "__main__":
    main()
