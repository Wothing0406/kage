"""
QuangIsland — Pixel-Art Neo Google Developer Chibi GIF Generator
Creates 9 ultra-crisp 64x64 transparent animated GIFs (24x24 pixel art -> 3x -> 64x64 crisp).
Re-runnable anytime: `py scripts/generate_chibi_gifs.py`
"""

from pathlib import Path
from PIL import Image

OUT_DIR = Path(__file__).resolve().parent.parent / "assets" / "chibi"
OUT_DIR.mkdir(parents=True, exist_ok=True)

# Neo Google Developer Palette (RGBA)
T = (0, 0, 0, 0)              # Transparent
OUT = (14, 18, 28, 255)       # Crisp dark outline
BODY = (232, 240, 254, 255)   # Soft snow-white cat body
SHADE = (190, 206, 232, 255)  # Cool subtle shading
EAR_IN = (244, 143, 177, 255) # Cute pink inner ear
HOOD = (27, 34, 48, 255)      # Dark Obsidian dev hoodie
HOOD_HI = (45, 56, 78, 255)   # Hoodie highlight
G_BLUE = (66, 133, 244, 255)  # Google Blue #4285F4
G_GREEN = (52, 168, 83, 255)  # Google Green #34A853
G_YELLOW = (251, 188, 4, 255) # Google Yellow #FBBC04
G_RED = (234, 67, 53, 255)    # Google Red #EA4335
CYAN = (56, 189, 248, 255)    # Neo Cyan
CYAN_LT = (186, 230, 253, 255)
BLUSH = (251, 113, 133, 255)
LAPTOP = (51, 65, 85, 255)
SCREEN = (15, 23, 42, 255)
WHITE = (255, 255, 255, 255)
GOLD = (253, 224, 71, 255)


def new_grid(w=24, h=24):
    return [[T for _ in range(w)] for _ in range(h)]


def px(g, x, y, c):
    if 0 <= y < len(g) and 0 <= x < len(g[0]):
        g[y][x] = c


def rect(g, x, y, w, h, c):
    for j in range(y, y + h):
        for i in range(x, x + w):
            px(g, i, j, c)


def draw_cat_base(g, ox=0, oy=0, blink=False, happy_eyes=False, eye_color=G_BLUE, hoodie_trim=G_BLUE, glasses=None):
    """Draws the iconic NeoCat dev chibi centered on a 24x24 pixel grid."""
    # Ears (pointed cute cat ears)
    for ex in [6, 14]:
        px(g, ex + ox, 4 + oy, OUT)
        px(g, ex + 1 + ox, 4 + oy, OUT)
        px(g, ex - 1 + ox, 5 + oy, OUT)
        px(g, ex + ox, 5 + oy, BODY)
        px(g, ex + 1 + ox, 5 + oy, EAR_IN)
        px(g, ex + 2 + ox, 5 + oy, OUT)
        px(g, ex - 1 + ox, 6 + oy, OUT)
        px(g, ex + ox, 6 + oy, BODY)
        px(g, ex + 1 + ox, 6 + oy, EAR_IN)
        px(g, ex + 2 + ox, 6 + oy, BODY)
        px(g, ex + 3 + ox, 6 + oy, OUT)

    # Head outline & fill (rounded chibi head)
    rect(g, 6 + ox, 6 + oy, 12, 1, OUT)
    rect(g, 5 + ox, 7 + oy, 14, 7, BODY)
    # Left & right outlines
    for y in range(7, 14):
        px(g, 4 + ox, y + oy, OUT)
        px(g, 19 + ox, y + oy, OUT)
    # Subtle side shading
    for y in range(8, 13):
        px(g, 5 + ox, y + oy, SHADE)
        px(g, 18 + ox, y + oy, SHADE)
    # Chin outline
    rect(g, 5 + ox, 14 + oy, 14, 1, OUT)

    # Eyes
    if blink:
        rect(g, 7 + ox, 10 + oy, 3, 1, OUT)
        rect(g, 14 + ox, 10 + oy, 3, 1, OUT)
    elif happy_eyes:
        px(g, 7 + ox, 10 + oy, OUT)
        px(g, 8 + ox, 9 + oy, OUT)
        px(g, 9 + ox, 10 + oy, OUT)
        px(g, 14 + ox, 10 + oy, OUT)
        px(g, 15 + ox, 9 + oy, OUT)
        px(g, 16 + ox, 10 + oy, OUT)
    else:
        # Bright glowing pixel eyes with specular catchlight
        rect(g, 7 + ox, 9 + oy, 2, 3, eye_color)
        rect(g, 15 + ox, 9 + oy, 2, 3, eye_color)
        px(g, 7 + ox, 9 + oy, WHITE)
        px(g, 15 + ox, 9 + oy, WHITE)

    # Glasses overlay if requested
    if glasses == "3d":
        rect(g, 6 + ox, 9 + oy, 4, 3, G_RED)
        rect(g, 14 + ox, 9 + oy, 4, 3, G_BLUE)
        rect(g, 10 + ox, 10 + oy, 4, 1, WHITE)
        px(g, 7 + ox, 9 + oy, WHITE)
        px(g, 15 + ox, 9 + oy, WHITE)
    elif glasses == "dev":
        rect(g, 6 + ox, 8 + oy, 4, 1, CYAN)
        rect(g, 6 + ox, 12 + oy, 4, 1, CYAN)
        rect(g, 14 + ox, 8 + oy, 4, 1, CYAN)
        rect(g, 14 + ox, 12 + oy, 4, 1, CYAN)
        rect(g, 10 + ox, 10 + oy, 4, 1, CYAN)

    # Cute blush & kitty mouth
    px(g, 6 + ox, 12 + oy, BLUSH)
    px(g, 17 + ox, 12 + oy, BLUSH)
    px(g, 11 + ox, 12 + oy, OUT)
    px(g, 12 + ox, 12 + oy, OUT)

    # Dark Obsidian Dev Hoodie body
    rect(g, 6 + ox, 15 + oy, 12, 6, HOOD)
    for y in range(15, 21):
        px(g, 5 + ox, y + oy, OUT)
        px(g, 18 + ox, y + oy, OUT)
    rect(g, 6 + ox, 21 + oy, 12, 1, OUT)
    # Hoodie highlight & Neo Google color trim
    rect(g, 7 + ox, 15 + oy, 10, 1, HOOD_HI)
    rect(g, 11 + ox, 16 + oy, 2, 4, hoodie_trim)
    # Little hoodie drawstrings
    px(g, 10 + ox, 16 + oy, WHITE)
    px(g, 13 + ox, 16 + oy, WHITE)


def grid_to_image(g, size=64):
    h, w = len(g), len(g[0])
    im = Image.new("RGBA", (w, h))
    flat = [c for row in g for c in row]
    im.putdata(flat)
    # Nearest neighbor upscale keeps pixel edges razor-sharp!
    return im.resize((size, size), Image.Resampling.NEAREST)


def save_gif(frames, name, duration_ms=140):
    # Convert RGBA frames cleanly to P-mode GIF with crisp transparency (index 0)
    p_frames = []
    for im in frames:
        rgba = im.convert("RGBA")
        # Build adaptive palette from opaque pixels only
        alpha = rgba.getchannel("A")
        p = rgba.convert("RGB").quantize(colors=255, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE)
        # Shift palette indices by +1 so index 0 is strictly transparent
        pal = [0, 0, 0] + p.getpalette()[: 255 * 3]
        p_data = [0 if a < 128 else (v + 1) for v, a in zip(p.getdata(), alpha.getdata())]
        out = Image.new("P", rgba.size)
        out.putpalette(pal)
        out.putdata(p_data)
        p_frames.append(out)

    path = OUT_DIR / name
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
    print(f"Generated {path.name} ({len(p_frames)} frames @ {duration_ms}ms)")


def gen_idle_dev():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = 1 if f in (2, 3, 6, 7) else 0
        blink = f == 5
        draw_cat_base(g, ox=0, oy=oy, blink=blink, eye_color=CYAN, hoodie_trim=G_BLUE)
        # Mini dark laptop in front
        rect(g, 6, 17, 12, 5, OUT)
        rect(g, 7, 18, 10, 3, LAPTOP)
        # Glowing Google dev logo dot on laptop lid
        dot_colors = [G_BLUE, G_GREEN, G_YELLOW, G_RED]
        px(g, 11, 19, dot_colors[f % 4])
        px(g, 12, 19, dot_colors[(f + 1) % 4])
        # Floating green code spark >_
        spark_y = 2 - (f % 3)
        px(g, 19, spark_y + 1, G_GREEN)
        px(g, 20, spark_y + 2, G_GREEN)
        px(g, 21, spark_y + 2, CYAN)
        frames.append(grid_to_image(g))
    save_gif(frames, "idle_dev.gif", 160)


def gen_music_vibe():
    frames = []
    notes_colors = [G_BLUE, G_GREEN, G_YELLOW, G_RED]
    for f in range(8):
        g = new_grid()
        ox = [-1, 0, 1, 0, -1, 0, 1, 0][f]
        oy = [0, 1, 0, 1, 0, 1, 0, 1][f]
        draw_cat_base(g, ox=ox, oy=oy, happy_eyes=(f % 4 < 2), eye_color=G_GREEN, hoodie_trim=G_GREEN)
        # Over-ear Neo Headphones
        rect(g, 5 + ox, 5 + oy, 14, 1, G_BLUE)
        rect(g, 3 + ox, 8 + oy, 2, 5, G_BLUE)
        rect(g, 19 + ox, 8 + oy, 2, 5, G_BLUE)
        px(g, 3 + ox, 10 + oy, G_GREEN if f % 2 == 0 else CYAN)
        px(g, 20 + ox, 10 + oy, G_GREEN if f % 2 == 0 else CYAN)
        # Floating music note
        nc = notes_colors[f % 4]
        ny = 3 - (f % 3)
        nx = 19 if f % 2 == 0 else 2
        px(g, nx, ny + 2, nc)
        px(g, nx + 1, ny + 2, nc)
        px(g, nx + 1, ny + 1, nc)
        px(g, nx + 1, ny, nc)
        px(g, nx + 2, ny, nc)
        frames.append(grid_to_image(g))
    save_gif(frames, "music_vibe.gif", 110)


def gen_movie_chill():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = 1 if f in (3, 4) else 0
        draw_cat_base(g, ox=0, oy=oy, eye_color=CYAN, hoodie_trim=G_RED, glasses="3d")
        # Striped popcorn bucket in front
        rect(g, 8, 16, 8, 6, OUT)
        for i in range(9, 15):
            col = G_RED if (i % 2 == 0) else WHITE
            rect(g, i, 17, 1, 4, col)
        # Fluffy golden popcorn kernels on top
        rect(g, 8, 15, 8, 2, GOLD)
        px(g, 10, 14, WHITE)
        px(g, 13, 14, GOLD)
        # Popcorn kernel popping into mouth on frames 2 & 6
        if f in (2, 6):
            px(g, 11, 13, GOLD)
            px(g, 12, 13, WHITE)
        # Soft cinema screen flicker dots in corners
        if f % 2 == 0:
            px(g, 2, 4, CYAN)
            px(g, 21, 5, G_BLUE)
        frames.append(grid_to_image(g))
    save_gif(frames, "movie_chill.gif", 150)


def gen_drink_water():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = -1 if f in (1, 2, 5, 6) else 0
        draw_cat_base(g, ox=0, oy=oy, happy_eyes=(f % 4 < 2), eye_color=CYAN, hoodie_trim=CYAN)
        # Sparkling glass of water held on the right side
        gx = 15
        gy = 14 + oy
        rect(g, gx, gy, 6, 7, OUT)
        rect(g, gx + 1, gy + 1, 4, 5, CYAN_LT)
        water_h = 3 + (f % 2)
        rect(g, gx + 1, gy + 6 - water_h, 4, water_h, CYAN)
        px(g, gx + 2, gy + 2, WHITE)
        # Falling / floating water droplet above
        dy = 1 + (f % 3)
        px(g, 18, dy, CYAN)
        px(g, 18, dy + 1, CYAN_LT)
        px(g, 19, dy + 1, CYAN)
        frames.append(grid_to_image(g))
    save_gif(frames, "drink_water.gif", 140)


def gen_gamepad_on():
    frames = []
    led = [G_BLUE, G_GREEN, G_YELLOW, G_RED]
    for f in range(8):
        g = new_grid()
        oy = -1 if f % 2 == 0 else 0
        draw_cat_base(g, ox=0, oy=oy, eye_color=G_GREEN, hoodie_trim=G_GREEN)
        # Sleek Gamepad held in front
        rect(g, 5, 16 + oy, 14, 5, OUT)
        rect(g, 6, 17 + oy, 12, 3, LAPTOP)
        # D-pad on left
        px(g, 7, 18 + oy, WHITE)
        px(g, 8, 18 + oy, WHITE)
        px(g, 8, 17 + oy, WHITE)
        px(g, 8, 19 + oy, WHITE)
        # 4-color Neo ABXY buttons flashing!
        px(g, 15, 17 + oy, led[f % 4])
        px(g, 16, 18 + oy, led[(f + 1) % 4])
        px(g, 15, 19 + oy, led[(f + 2) % 4])
        px(g, 14, 18 + oy, led[(f + 3) % 4])
        # Excited wireless signal arcs above head
        if f % 2 == 0:
            rect(g, 10, 2, 4, 1, G_GREEN)
            rect(g, 11, 1, 2, 1, CYAN)
        frames.append(grid_to_image(g))
    save_gif(frames, "gamepad_on.gif", 115)


def gen_headset_on():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = 1 if f in (2, 3, 6, 7) else 0
        draw_cat_base(g, ox=0, oy=oy, eye_color=CYAN, hoodie_trim=CYAN)
        # Glowing Bluetooth Headset
        rect(g, 5, 5 + oy, 14, 1, CYAN)
        rect(g, 3, 8 + oy, 2, 5, CYAN)
        rect(g, 19, 8 + oy, 2, 5, CYAN)
        # Expanding wireless waves left & right
        r = f % 4
        if r >= 1:
            px(g, 1, 9 + oy, G_BLUE)
            px(g, 1, 11 + oy, G_BLUE)
            px(g, 22, 9 + oy, G_BLUE)
            px(g, 22, 11 + oy, G_BLUE)
        if r >= 2:
            px(g, 0, 10 + oy, CYAN)
            px(g, 23, 10 + oy, CYAN)
        frames.append(grid_to_image(g))
    save_gif(frames, "headset_on.gif", 125)


def gen_notify_ping():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = -1 if f in (0, 1, 4, 5) else 0
        draw_cat_base(g, ox=0, oy=oy, happy_eyes=(f % 4 == 0), eye_color=G_YELLOW, hoodie_trim=G_YELLOW)
        # Glowing notification exclamation badge overhead
        badge_c = G_YELLOW if f % 2 == 0 else G_RED
        rect(g, 17, 1, 5, 6, OUT)
        rect(g, 18, 2, 3, 4, badge_c)
        px(g, 19, 2, WHITE)
        px(g, 19, 3, WHITE)
        px(g, 19, 5, WHITE)
        frames.append(grid_to_image(g))
    save_gif(frames, "notify_ping.gif", 110)


def gen_focus_timer():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = 1 if f in (4, 5) else 0
        draw_cat_base(g, ox=0, oy=oy, eye_color=G_BLUE, hoodie_trim=G_BLUE, glasses="dev")
        # Mini Neo hourglass on the right
        rect(g, 18, 14, 5, 7, OUT)
        rect(g, 19, 15, 3, 2, G_YELLOW if f < 4 else SCREEN)
        px(g, 20, 17, G_YELLOW if f % 2 == 0 else CYAN)
        rect(g, 19, 18, 3, 2, G_YELLOW if f >= 3 else SCREEN)
        # Focus halo dot above head
        halo_c = [G_BLUE, CYAN, G_GREEN, G_BLUE][f % 4]
        rect(g, 9, 2, 6, 1, halo_c)
        frames.append(grid_to_image(g))
    save_gif(frames, "focus_timer.gif", 160)


def gen_charging_zap():
    frames = []
    for f in range(8):
        g = new_grid()
        oy = -1 if f % 2 == 0 else 0
        draw_cat_base(g, ox=0, oy=oy, happy_eyes=True, eye_color=G_GREEN, hoodie_trim=G_GREEN)
        # Lightning bolt pulsing above & beside
        bolt_c = G_YELLOW if f % 2 == 0 else G_GREEN
        px(g, 19, 2, bolt_c)
        px(g, 18, 3, bolt_c)
        rect(g, 18, 4, 3, 1, bolt_c)
        px(g, 19, 5, bolt_c)
        px(g, 18, 6, bolt_c)
        # Green power aura sparks
        if f % 2 == 0:
            px(g, 3, 5, G_GREEN)
            px(g, 21, 14, G_YELLOW)
        else:
            px(g, 2, 13, G_GREEN)
            px(g, 20, 9, G_YELLOW)
        frames.append(grid_to_image(g))
    save_gif(frames, "charging_zap.gif", 110)


if __name__ == "__main__":
    gen_idle_dev()
    gen_music_vibe()
    gen_movie_chill()
    gen_drink_water()
    gen_gamepad_on()
    gen_headset_on()
    gen_notify_ping()
    gen_focus_timer()
    gen_charging_zap()
    print(f"All 9 crisp Neo Dev Chibi GIFs written to: {OUT_DIR}")
