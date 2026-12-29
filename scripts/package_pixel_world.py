"""
Kage — Packages the 16-bit Japanese Developer Room Background + Pixel Avatar Sprites
into crisp embedded assets inside `assets/pixel_world/`.
"""

import math
from collections import deque
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "assets" / "pixel_world"
OUT_DIR.mkdir(parents=True, exist_ok=True)

SCRATCH_BG = Path(
    r"C:\Users\QuangDev\.gemini\antigravity\brain\47d293fc-489c-4521-9f49-ed6a7a604e31\scratch\pixel_bg\generated.png"
)
SCRATCH_AVATAR = Path(
    r"C:\Users\QuangDev\.gemini\antigravity\brain\47d293fc-489c-4521-9f49-ed6a7a604e31\scratch\pixel_avatar\generated.png"
)


def chroma_key_magenta(im: Image.Image) -> Image.Image:
    arr = np.array(im.convert("RGBA"), dtype=np.float32)
    h, w, _ = arr.shape
    r, g, b = arr[:, :, 0], arr[:, :, 1], arr[:, :, 2]

    mag_score = np.minimum(r, b) - g
    is_bg = (mag_score > 65.0) & (r > 130.0) & (b > 130.0)

    visited = np.zeros((h, w), dtype=bool)
    q = deque()
    for x in range(w):
        if is_bg[0, x]:
            visited[0, x] = True
            q.append((0, x))
        if is_bg[h - 1, x]:
            visited[h - 1, x] = True
            q.append((h - 1, x))
    for y in range(h):
        if is_bg[y, 0] and not visited[y, 0]:
            visited[y, 0] = True
            q.append((y, 0))
        if is_bg[y, w - 1] and not visited[y, w - 1]:
            visited[y, w - 1] = True
            q.append((y, w - 1))

    while q:
        cy, cx = q.popleft()
        for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
            if 0 <= ny < h and 0 <= nx < w and not visited[ny, nx] and is_bg[ny, nx]:
                visited[ny, nx] = True
                q.append((ny, nx))

    enclosed = (r > 195.0) & (g < 70.0) & (b > 195.0) & (mag_score > 130.0)
    bg_mask = visited | enclosed
    alpha = np.where(bg_mask, 0.0, 255.0)

    # Clean 3px fringe despill (removes purple laptop-screen glow bleed onto magenta!)
    edge = bg_mask.copy()
    for _ in range(3):
        padded = np.pad(edge, 1, mode="constant", constant_values=False)
        edge = (
            padded[:-2, 1:-1]
            | padded[2:, 1:-1]
            | padded[1:-1, :-2]
            | padded[1:-1, 2:]
            | edge
        )
    fringe = edge & (~bg_mask)
    fringe_mag = fringe & (mag_score > 22.0)
    arr[:, :, 0] = np.where(fringe_mag, np.minimum(r, g + 12.0), r)
    arr[:, :, 2] = np.where(fringe_mag, np.minimum(b, g + 12.0), b)
    alpha = np.where(fringe & (mag_score > 48.0), 0.0, alpha)

    arr[:, :, 3] = alpha
    return Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), "RGBA")


def fit_pixel_sprite(im: Image.Image, size: int = 80, pad: int = 4) -> Image.Image:
    bbox = im.getbbox()
    if bbox:
        im = im.crop(bbox)
    w, h = im.size
    avail = size - pad * 2
    scale = min(avail / max(w, 1), avail / max(h, 1))
    nw, nh = max(1, int(round(w * scale))), max(1, int(round(h * scale)))
    # Crisp nearest-neighbor keeps pixel edges razor sharp!
    resized = im.resize((nw, nh), Image.Resampling.NEAREST)
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas.paste(resized, ((size - nw) // 2, size - pad - nh), resized)
    return canvas


def save_pixel_gif(base: Image.Image, path: Path, mode: str, size: int = 80):
    frames = []
    n = 6
    for i in range(n):
        canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        dy = -2 if (mode == "code" and i in (1, 4)) else (-1 if i in (2, 3) else 0)
        canvas.paste(base, (0, dy), base)

        draw = ImageDraw.Draw(canvas)
        if mode == "code":
            # Tiny floating Google-colored pixel code bits above laptop!
            cols = [(66, 133, 244, 240), (52, 168, 83, 240), (251, 188, 4, 240), (56, 189, 248, 240)]
            c = cols[i % 4]
            py = 14 - (i % 3) * 3
            draw.rectangle((62, py, 65, py + 2), fill=c)
            draw.rectangle((67, py + 4, 71, py + 6), fill=cols[(i + 1) % 4])
        else:
            # Gentle white pixel steam rising from matcha cup
            sy = 18 - (i % 4) * 3
            draw.rectangle((14, sy, 16, sy + 2), fill=(232, 240, 254, 210))
            draw.rectangle((18, sy - 4, 20, sy - 2), fill=(232, 240, 254, 175))
        frames.append(canvas)

    p_frames = []
    for im in frames:
        rgba = im.convert("RGBA")
        alpha = rgba.getchannel("A")
        p = rgba.convert("RGB").quantize(colors=255, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE)
        pal = [0, 0, 0] + p.getpalette()[: 255 * 3]
        p_data = [0 if a < 128 else (v + 1) for v, a in zip(p.get_flattened_data(), alpha.get_flattened_data())]
        out = Image.new("P", rgba.size)
        out.putpalette(pal)
        out.putdata(p_data)
        p_frames.append(out)

    p_frames[0].save(
        path,
        save_all=True,
        append_images=p_frames[1:],
        duration=130 if mode == "code" else 170,
        loop=0,
        transparency=0,
        disposal=2,
        optimize=False,
    )
    print(f"Packaged {path.name} ({path.stat().st_size // 1024} KB)")


def main():
    # 1. Package crisp 16-bit pixel background (468x170 cropped cleanly keeping the full desk & window!)
    bg = Image.open(SCRATCH_BG).convert("RGBA")
    # Crop panoramic strip centered vertically to fit 468x170 (ratio 2.75:1) nicely while keeping desk + moon + lantern!
    bw, bh = bg.size
    target_ratio = 468.0 / 170.0
    crop_h = int(bw / target_ratio)
    # Bias slightly downward so desk, monitors, matcha, bonsai & veranda floor are all visible!
    y0 = max(0, min(bh - crop_h, int((bh - crop_h) * 0.62)))
    cropped = bg.crop((0, y0, bw, y0 + crop_h))
    bg_out = cropped.resize((468, 170), Image.Resampling.NEAREST)
    bg_path = OUT_DIR / "bg_dojo.png"
    bg_out.save(bg_path, optimize=True)
    print(f"Packaged {bg_path.name} ({bg_path.stat().st_size // 1024} KB)")

    # 2. Slice & key left (coding) and right (matcha) pixel avatar poses!
    av = Image.open(SCRATCH_AVATAR).convert("RGBA")
    aw, ah = av.size
    left_pose = fit_pixel_sprite(chroma_key_magenta(av.crop((0, 0, aw // 2, ah))), size=80, pad=2)
    right_pose = fit_pixel_sprite(chroma_key_magenta(av.crop((aw // 2, 0, aw, ah))), size=80, pad=2)

    save_pixel_gif(left_pose, OUT_DIR / "avatar_code.gif", "code", size=80)
    save_pixel_gif(right_pose, OUT_DIR / "avatar_matcha.gif", "matcha", size=80)

    # Preview composite: background + avatar + tabby cat check!
    prev = bg_out.copy()
    prev.paste(left_pose, (14, 86), left_pose)
    prev.paste(right_pose, (108, 86), right_pose)
    prev.save(OUT_DIR / "preview_world_check.png")
    print("Saved preview:", OUT_DIR / "preview_world_check.png")


if __name__ == "__main__":
    main()
