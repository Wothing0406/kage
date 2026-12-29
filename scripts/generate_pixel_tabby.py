"""
Kage — Frame-by-Frame Pixel-Art Mèo Mướp (Tabby Cat Shinobi) Game Sprite Generator
Draws true multi-frame 32x28 pixel-art animations (legs stepping, tail waving,
blinking, ear twitch, peeking/pulling, happy hearts, angry fur puff, headphones, sleeping).
Rendered 1:1 on crisp pixel grid -> exported as clean transparent RGBA GIFs (64x56 @ 2x)
so Nearest-Neighbor rendering looks like an authentic Japanese pixel game!
"""

from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "assets" / "pixel_cat"
OUT_DIR.mkdir(parents=True, exist_ok=True)

# Authentic Brown Tabby Cat ("Mèo Mướp") + Japanese Shinobi + Google Dev Pixel Palette
T = (0, 0, 0, 0)
OUT = (18, 20, 28, 255)        # Crisp dark pixel ink outline
FUR = (186, 152, 114, 255)     # Warm tabby light brown fur
FUR_HI = (214, 184, 148, 255)  # Warm tabby highlight
FUR_SH = (146, 114, 82, 255)   # Shaded tabby fur
STRIPE = (82, 58, 40, 255)     # Signature dark brown Mèo Mướp tabby stripes!
BELLY = (242, 232, 218, 255)   # Cream white muzzle, belly & paws
EAR_PK = (242, 152, 170, 255)  # Cute pink inner ear & nose
BLUSH = (244, 114, 138, 255)   # Rosy happy blush
EYE = (22, 24, 34, 255)        # Bright dark cat eyes
WHITE = (255, 255, 255, 255)   # Eye catchlight
SCARF = (226, 56, 56, 255)     # Japanese Shinobi red scarf
SCARF_D = (168, 32, 38, 255)   # Scarf shadow
G_BLUE = (66, 133, 244, 255)   # Google Blue
G_GREEN = (52, 168, 83, 255)   # Google Green
G_YELLOW = (251, 188, 4, 255)  # Google Yellow
G_RED = (234, 67, 53, 255)     # Google Red
CYAN = (56, 189, 248, 255)     # Water / Glow Cyan
MATCHA = (134, 197, 108, 255)  # Matcha green


def grid(w=32, h=28):
    return [[T for _ in range(w)] for _ in range(h)]


def px(g, x, y, c):
    if 0 <= y < len(g) and 0 <= x < len(g[0]):
        g[y][x] = c


def rect(g, x, y, w, h, c):
    for j in range(y, y + h):
        for i in range(x, x + w):
            px(g, i, j, c)


def draw_head(g, hx, hy, expr="normal", ear_twitch=0, headphones=False):
    """Draws unmistakable Mèo Mướp tabby head (12x10 px) with M-forehead stripes."""
    # Left & right pointed ears
    # Left ear
    ly = hy - 2 + (1 if ear_twitch == 1 else 0)
    px(g, hx + 1, ly, OUT)
    px(g, hx + 2, ly, OUT)
    px(g, hx, ly + 1, OUT)
    px(g, hx + 1, ly + 1, FUR)
    px(g, hx + 2, ly + 1, EAR_PK)
    px(g, hx + 3, ly + 1, OUT)
    px(g, hx, ly + 2, OUT)
    px(g, hx + 1, ly + 2, FUR)
    px(g, hx + 2, ly + 2, EAR_PK)
    px(g, hx + 3, ly + 2, FUR)

    # Right ear
    ry = hy - 2 + (1 if ear_twitch == 2 else 0)
    px(g, hx + 9, ry, OUT)
    px(g, hx + 10, ry, OUT)
    px(g, hx + 8, ry + 1, OUT)
    px(g, hx + 9, ry + 1, EAR_PK)
    px(g, hx + 10, ry + 1, FUR)
    px(g, hx + 11, ry + 1, OUT)
    px(g, hx + 8, ry + 2, FUR)
    px(g, hx + 9, ry + 2, EAR_PK)
    px(g, hx + 10, ry + 2, FUR)
    px(g, hx + 11, ry + 2, OUT)

    # Top head outline & rounded fill
    rect(g, hx + 3, hy, 6, 1, OUT)
    rect(g, hx + 1, hy + 1, 10, 7, FUR)
    for y in range(hy + 1, hy + 8):
        px(g, hx, y, OUT)
        px(g, hx + 11, y, OUT)
    rect(g, hx + 1, hy + 8, 10, 1, OUT)

    # Cream muzzle lower face
    rect(g, hx + 3, hy + 5, 6, 3, BELLY)
    # Soft fur highlight
    rect(g, hx + 2, hy + 1, 8, 1, FUR_HI)

    # Signature MÈO MƯỚP forehead "M" tabby stripes + cheek whiskers stripes!
    px(g, hx + 4, hy + 1, STRIPE)
    px(g, hx + 5, hy + 1, STRIPE)
    px(g, hx + 6, hy + 1, STRIPE)
    px(g, hx + 7, hy + 1, STRIPE)
    px(g, hx + 4, hy + 2, STRIPE)
    px(g, hx + 6, hy + 2, STRIPE)
    px(g, hx + 7, hy + 2, STRIPE)
    # Cheek tabby marks
    px(g, hx + 1, hy + 4, STRIPE)
    px(g, hx + 1, hy + 6, STRIPE)
    px(g, hx + 10, hy + 4, STRIPE)
    px(g, hx + 10, hy + 6, STRIPE)

    # Eyes & expression
    if expr == "blink":
        rect(g, hx + 2, hy + 4, 3, 1, OUT)
        rect(g, hx + 7, hy + 4, 3, 1, OUT)
    elif expr == "happy":
        px(g, hx + 2, hy + 4, OUT)
        px(g, hx + 3, hy + 3, OUT)
        px(g, hx + 4, hy + 4, OUT)
        px(g, hx + 7, hy + 4, OUT)
        px(g, hx + 8, hy + 3, OUT)
        px(g, hx + 9, hy + 4, OUT)
        px(g, hx + 2, hy + 5, BLUSH)
        px(g, hx + 9, hy + 5, BLUSH)
    elif expr == "angry":
        # Fierce slanted eyes > <
        px(g, hx + 2, hy + 3, OUT)
        px(g, hx + 3, hy + 4, OUT)
        px(g, hx + 4, hy + 4, G_YELLOW)
        px(g, hx + 9, hy + 3, OUT)
        px(g, hx + 8, hy + 4, OUT)
        px(g, hx + 7, hy + 4, G_YELLOW)
        # Open hiss mouth
        px(g, hx + 5, hy + 6, G_RED)
        px(g, hx + 6, hy + 6, G_RED)
    elif expr == "sleep":
        rect(g, hx + 2, hy + 5, 3, 1, OUT)
        rect(g, hx + 7, hy + 5, 3, 1, OUT)
        px(g, hx + 2, hy + 6, BLUSH)
        px(g, hx + 9, hy + 6, BLUSH)
    else:
        # Expressive big dark anime-pixel eyes with white sparkle
        rect(g, hx + 2, hy + 3, 2, 2, EYE)
        rect(g, hx + 8, hy + 3, 2, 2, EYE)
        px(g, hx + 2, hy + 3, WHITE)
        px(g, hx + 8, hy + 3, WHITE)
        px(g, hx + 2, hy + 5, BLUSH)
        px(g, hx + 9, hy + 5, BLUSH)

    # Tiny pink nose & kitty w-mouth
    if expr != "angry":
        px(g, hx + 5, hy + 5, EAR_PK)
        px(g, hx + 6, hy + 5, EAR_PK)
        px(g, hx + 5, hy + 6, OUT)
        px(g, hx + 6, hy + 6, OUT)

    # Optional Google Blue Pixel Headphones
    if headphones:
        rect(g, hx + 1, hy - 1, 10, 1, G_BLUE)
        rect(g, hx - 1, hy + 2, 2, 4, G_BLUE)
        rect(g, hx + 11, hy + 2, 2, 4, G_BLUE)
        px(g, hx - 1, hy + 3, CYAN)
        px(g, hx + 12, hy + 3, CYAN)


def draw_shinobi_scarf(g, sx, sy, w=9, flutter=0):
    """Red Japanese Shinobi scarf with mini fluttering tail & Google Dev pin."""
    rect(g, sx, sy, w, 2, SCARF)
    rect(g, sx, sy + 1, w, 1, SCARF_D)
    # Mini glowing Google Blue/Green pin on knot
    px(g, sx + w - 2, sy, G_BLUE)
    # Fluttering scarf tail behind neck
    tx = sx - 2
    ty = sy + flutter
    px(g, tx, ty, SCARF)
    px(g, tx + 1, ty, SCARF)
    px(g, tx - 1, ty + 1, SCARF_D)


def draw_tail(g, tx, ty, phase=0, upright=False):
    """Striped brown tabby tail waving smoothly across frames."""
    if upright:
        pts = [(0, 0), (-1, -1), (-1, -2), (-2, -3), (-2, -4), (-1, -5)]
        if phase % 2 == 1:
            pts = [(0, 0), (-1, -1), (-2, -2), (-2, -3), (-1, -4), (0, -5)]
    else:
        waves = [
            [(0, 0), (-1, -1), (-2, -2), (-3, -3), (-4, -3)],
            [(0, 0), (-1, -1), (-2, -1), (-3, -2), (-4, -2)],
            [(0, 0), (-1, 0), (-2, -1), (-3, -1), (-4, -2)],
            [(0, 0), (-1, -1), (-2, -2), (-3, -2), (-4, -3)],
        ]
        pts = waves[phase % len(waves)]

    for idx, (dx, dy) in enumerate(pts):
        c = STRIPE if idx % 2 == 1 else FUR
        px(g, tx + dx, ty + dy, c)
        px(g, tx + dx, ty + dy - 1, OUT if idx == len(pts) - 1 else c)


def draw_heart(g, x, y, c=G_RED):
    px(g, x, y, c)
    px(g, x + 2, y, c)
    rect(g, x, y + 1, 3, 1, c)
    px(g, x + 1, y + 2, c)


def draw_anger_mark(g, x, y):
    # Classic Japanese anime pixel anger vein 💢
    for dx, dy in [(0, 0), (1, 1), (3, 0), (2, 1), (0, 3), (1, 2), (3, 3), (2, 2)]:
        px(g, x + dx, y + dy, G_RED)


def draw_note(g, x, y, c):
    px(g, x, y + 2, c)
    px(g, x + 1, y + 2, c)
    px(g, x + 1, y + 1, c)
    px(g, x + 1, y, c)
    px(g, x + 2, y, c)


def grid_to_img(g, scale=2):
    h, w = len(g), len(g[0])
    im = Image.new("RGBA", (w, h))
    im.putdata([c for row in g for c in row])
    return im.resize((w * scale, h * scale), Image.Resampling.NEAREST)


def save_gif(frames, name, delay_ms):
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

    path = OUT_DIR / name
    p_frames[0].save(
        path,
        save_all=True,
        append_images=p_frames[1:],
        duration=delay_ms,
        loop=0,
        transparency=0,
        disposal=2,
        optimize=False,
    )
    print(f"Created {path.name} ({len(p_frames)} frames @ {delay_ms}ms)")


def gen_walk():
    """6-frame real walking cycle facing RIGHT (app flips horizontally for walking LEFT!)."""
    frames = []
    # Paw offsets (back_l, back_r, front_l, front_r)
    strides = [
        (-1, 1, 1, -1, 0),
        (0, 1, 0, -1, -1),
        (1, 0, -1, 0, 0),
        (1, -1, -1, 1, 0),
        (0, -1, 0, 1, -1),
        (-1, 0, 1, 0, 0),
    ]
    for f, (bl, br, fl, fr, bob) in enumerate(strides):
        g = grid()
        by = 15 + bob
        # Tail behind body
        draw_tail(g, 7, by + 2, phase=f)
        # Body (plump horizontal tabby cat torso)
        rect(g, 8, by, 12, 6, FUR)
        rect(g, 8, by - 1, 12, 1, OUT)
        rect(g, 7, by, 1, 6, OUT)
        rect(g, 20, by, 1, 6, OUT)
        rect(g, 8, by + 6, 12, 1, OUT)
        # Cream belly & dark tabby back stripes!
        rect(g, 10, by + 4, 8, 2, BELLY)
        rect(g, 10, by, 1, 3, STRIPE)
        rect(g, 13, by, 1, 3, STRIPE)
        rect(g, 16, by, 1, 3, STRIPE)

        # 4 Stepping Paws with cream socks!
        for leg_x, dy_step, col in [
            (9 + bl, 0 if bl <= 0 else -1, FUR_SH),
            (11 + br, 0 if br <= 0 else -1, FUR),
            (16 + fl, 0 if fl <= 0 else -1, FUR_SH),
            (18 + fr, 0 if fr <= 0 else -1, FUR),
        ]:
            rect(g, leg_x, by + 6 + dy_step, 2, 3, col)
            rect(g, leg_x, by + 8 + dy_step, 2, 1, BELLY)
            px(g, leg_x - 1, by + 7 + dy_step, OUT)
            px(g, leg_x + 2, by + 7 + dy_step, OUT)

        # Head facing right + red shinobi scarf fluttering!
        draw_head(g, 15, 7 + bob, expr="blink" if f == 4 else "normal", ear_twitch=1 if f == 2 else 0)
        draw_shinobi_scarf(g, 15, 15 + bob, w=8, flutter=1 if f % 2 == 0 else 0)
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_walk.gif", 105)


def gen_sit():
    """6-frame cute sitting idle with blinking, tail wave & ear twitch."""
    frames = []
    for f in range(6):
        g = grid()
        bob = 1 if f in (2, 3) else 0
        draw_tail(g, 9, 21, phase=f)
        # Plump sitting body
        rect(g, 10, 15 + bob, 11, 8 - bob, FUR)
        rect(g, 9, 16 + bob, 1, 7 - bob, OUT)
        rect(g, 21, 16 + bob, 1, 7 - bob, OUT)
        rect(g, 10, 23, 11, 1, OUT)
        rect(g, 12, 17 + bob, 7, 6 - bob, BELLY)
        # Tabby side stripes
        px(g, 10, 18 + bob, STRIPE)
        px(g, 11, 18 + bob, STRIPE)
        px(g, 20, 18 + bob, STRIPE)
        # Cute front paws together
        rect(g, 12, 22, 3, 2, BELLY)
        rect(g, 16, 22, 3, 2, BELLY)
        px(g, 15, 22, OUT)
        draw_head(g, 10, 7 + bob, expr="blink" if f == 4 else "normal", ear_twitch=2 if f == 1 else 0)
        draw_shinobi_scarf(g, 11, 15 + bob, w=9, flutter=0)
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_sit.gif", 160)


def gen_peek():
    """6-frame peeking over top edge & pulling the pill downward with little paws!"""
    frames = []
    drops = [0, 1, 2, 3, 2, 2]
    for f, dy in enumerate(drops):
        g = grid()
        draw_head(g, 10, 8 + dy, expr="happy" if f >= 3 else "normal")
        draw_shinobi_scarf(g, 11, 16 + dy, w=9, flutter=1 if f % 2 == 0 else 0)
        # Two cute cream tabby paws gripping the bar edge and tugging downward!
        for px_x in (8, 20):
            rect(g, px_x, 15 + dy, 4, 4, FUR)
            rect(g, px_x + 1, 17 + dy, 2, 2, BELLY)
            rect(g, px_x, 14 + dy, 4, 1, OUT)
            rect(g, px_x, 19 + dy, 4, 1, OUT)
        # Little sparkle showing grip action
        if f in (2, 3):
            px(g, 6, 12 + dy, G_BLUE)
            px(g, 25, 12 + dy, G_YELLOW)
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_peek.gif", 95)


def gen_happy():
    """6-frame petted/happy tabby bouncing with floating pixel hearts."""
    frames = []
    bounces = [0, -2, -3, -1, -2, 0]
    for f, by in enumerate(bounces):
        g = grid()
        draw_tail(g, 9, 21 + by, phase=f, upright=True)
        rect(g, 10, 16 + by, 11, 7, FUR)
        rect(g, 9, 16 + by, 1, 7, OUT)
        rect(g, 21, 16 + by, 1, 7, OUT)
        rect(g, 10, 23 + by, 11, 1, OUT)
        rect(g, 12, 18 + by, 7, 5, BELLY)
        draw_head(g, 10, 8 + by, expr="happy")
        draw_shinobi_scarf(g, 11, 16 + by, w=9, flutter=1 if f % 2 else 0)
        # Floating pixel hearts!
        draw_heart(g, 4, 7 - (f % 4), G_RED)
        draw_heart(g, 24, 5 - ((f + 2) % 4), BLUSH)
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_happy.gif", 105)


def gen_angry():
    """6-frame poked too much: puffed fur, swiping paw, pulsing red 💢 anger mark!"""
    frames = []
    for f in range(6):
        g = grid()
        shake = -1 if f % 2 == 0 else 1
        draw_tail(g, 8 + shake, 20, phase=f, upright=True)
        # Arched puffed-up fur silhouette
        rect(g, 9 + shake, 15, 13, 8, FUR)
        px(g, 8 + shake, 16, STRIPE)
        px(g, 22 + shake, 16, STRIPE)
        rect(g, 9 + shake, 23, 13, 1, OUT)
        rect(g, 12 + shake, 18, 7, 5, BELLY)
        # Swiping paw on alternating frames!
        if f % 2 == 0:
            rect(g, 22 + shake, 15, 4, 3, BELLY)
            px(g, 26 + shake, 15, WHITE)
            px(g, 26 + shake, 17, WHITE)
        draw_head(g, 10 + shake, 7, expr="angry")
        draw_shinobi_scarf(g, 11 + shake, 15, w=9, flutter=1)
        draw_anger_mark(g, 24, 2 + (f % 2))
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_angry.gif", 95)


def gen_music():
    """6-frame vibing with Google-blue pixel headphones & 4-color floating notes."""
    frames = []
    note_cols = [G_BLUE, G_GREEN, G_YELLOW, G_RED]
    for f in range(6):
        g = grid()
        ox = [-1, 0, 1, 0, -1, 0][f]
        oy = [0, 1, 0, 1, 0, 1][f]
        draw_tail(g, 9, 21, phase=f, upright=True)
        rect(g, 10, 16 + oy, 11, 7 - oy, FUR)
        rect(g, 9, 16 + oy, 1, 7 - oy, OUT)
        rect(g, 21, 16 + oy, 1, 7 - oy, OUT)
        rect(g, 10, 23, 11, 1, OUT)
        rect(g, 12, 18 + oy, 7, 5 - oy, BELLY)
        draw_head(g, 10 + ox, 8 + oy, expr="happy" if f % 3 != 0 else "normal", headphones=True)
        draw_shinobi_scarf(g, 11 + ox, 16 + oy, w=9, flutter=1 if f % 2 else 0)
        draw_note(g, 25, 5 - (f % 3), note_cols[f % 4])
        draw_note(g, 2, 7 - ((f + 2) % 3), note_cols[(f + 2) % 4])
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_music.gif", 105)


def gen_sleep():
    """6-frame curled sleeping tabby cat ball with gentle breathing & floating Zzz."""
    frames = []
    for f in range(6):
        g = grid()
        bh = 1 if f in (2, 3, 4) else 0
        # Curled striped loaf body
        rect(g, 6, 15 - bh, 19, 8 + bh, FUR)
        rect(g, 7, 14 - bh, 17, 1, OUT)
        rect(g, 5, 16 - bh, 1, 7 + bh, OUT)
        rect(g, 25, 16 - bh, 1, 7 + bh, OUT)
        rect(g, 6, 23, 19, 1, OUT)
        # Tabby stripes on curled back
        rect(g, 17, 15 - bh, 2, 4, STRIPE)
        rect(g, 21, 16 - bh, 2, 4, STRIPE)
        # Head tucked snugly
        draw_head(g, 6, 11, expr="sleep")
        draw_shinobi_scarf(g, 7, 19, w=8, flutter=0)
        # Floating pixel Zzz
        zy = 6 - (f % 4)
        rect(g, 22, zy, 3, 1, CYAN)
        px(g, 23, zy + 1, CYAN)
        rect(g, 22, zy + 2, 3, 1, CYAN)
        if f >= 2:
            rect(g, 26, zy - 3, 2, 1, G_BLUE)
            rect(g, 26, zy - 1, 2, 1, G_BLUE)
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_sleep.gif", 210)


def gen_drink():
    """6-frame tabby lapping from a little Japanese ceramic matcha/water bowl."""
    frames = []
    for f in range(6):
        g = grid()
        dip = 2 if f in (1, 2, 4, 5) else 0
        draw_tail(g, 7, 21, phase=f)
        rect(g, 8, 16, 11, 7, FUR)
        rect(g, 7, 16, 1, 7, OUT)
        rect(g, 19, 16, 1, 7, OUT)
        rect(g, 8, 23, 11, 1, OUT)
        rect(g, 10, 19, 7, 4, BELLY)
        draw_head(g, 10, 9 + dip, expr="happy" if dip else "normal")
        draw_shinobi_scarf(g, 11, 17 + (dip // 2), w=8, flutter=0)
        # Cute pixel water/matcha bowl in front right
        rect(g, 21, 20, 8, 4, OUT)
        rect(g, 22, 21, 6, 2, WHITE)
        rect(g, 22, 20, 6, 1, CYAN if f % 2 == 0 else MATCHA)
        # Splash droplets
        if dip:
            px(g, 24, 17, CYAN)
            px(g, 27, 18, CYAN)
        frames.append(grid_to_img(g))
    save_gif(frames, "cat_drink.gif", 130)


if __name__ == "__main__":
    gen_walk()
    gen_sit()
    gen_peek()
    gen_happy()
    gen_angry()
    gen_music()
    gen_sleep()
    gen_drink()

    # Build dark-background contact sheet for instant visual inspection
    names = [
        "cat_walk.gif",
        "cat_sit.gif",
        "cat_peek.gif",
        "cat_happy.gif",
        "cat_angry.gif",
        "cat_music.gif",
        "cat_sleep.gif",
        "cat_drink.gif",
    ]
    sheet = Image.new("RGBA", (64 * 6 + 14, 56 * len(names) + 18), (15, 17, 23, 255))
    for row, nm in enumerate(names):
        im = Image.open(OUT_DIR / nm)
        for col in range(min(6, getattr(im, "n_frames", 1))):
            im.seek(col)
            fr = im.convert("RGBA")
            sheet.paste(fr, (6 + col * 64, 8 + row * 56), fr)
    check_path = OUT_DIR / "pixel_cat_sheet_check.png"
    sheet.save(check_path)
    print("Saved pixel cat inspection sheet:", check_path)
