# KageNeko Design System (`DESIGN.md`)

**Brand:** KageNeko (`影猫`) — Ultra-lightweight native Rust Dynamic Island for Windows.  
**Aesthetic:** **Neo Google Developer × 16-bit Japanese Sakura Night Dojo**.

## 1. Color Tokens
| Token | Hex | Usage |
|---|---|---|
| `obsidian-bg` | `#0B0E17` | Primary island surface & card scrim (`92–96%` opacity) |
| `surface-elevated` | `#121622` | Device cards, list rows, button bases |
| `border-pixel` | `#3E4A66` | Double-stepped 2px pixel outer border |
| `divider-subtle` | `#2B3550` | Internal section dividers |
| `google-blue` | `#4285F4` | Active tab underline, primary CTA, Gemini Fox |
| `primary-m3` | `#8AB4F8` | Active lyric line, links, brand accent |
| `google-green` | `#34A853` | Healthy server, online dot, `[IMG]` badge, KageDrop |
| `google-yellow` | `#FBBC04` | Claude/GPT Owl, `[TXT]` badge, charging, `[Ẩn]` |
| `google-red` | `#EA4335` | Failed container, muted/error, delete button |
| `on-surface` | `#E8EAED` | Primary text |
| `on-surface-var` | `#9AA0A6` | Secondary metadata & inactive tabs |

## 2. Typography
- **Display / Clock / Mono Badges:** `VT323` (`assets/fonts/VT323-Regular.ttf`, Vietnamese complete)
- **UI Body / Headers / Buttons:** `Chakra Petch Bold / SemiBold` (zero missing Vietnamese diacritics)
- **Fallback:** `C:\Windows\Fonts\segoeuib.ttf` (guarantees zero `□` tofu glyphs)

## 3. Layout & Rhythm
- **Window:** `592 × 260` logical px, flush `y = 0` top anchor.
- **Dormant (`Núp`):** `160 × 3 px` 4-color Google pixel rail flush with screen bezel.
- **Peek (`Ló`):** `276 × 46 px` compact pill (time + PC name + peeking tabby cat).
- **Expanded Deck (`Mở`):** `544 × 206 px` with full-bleed 16-bit Sakura Dojo backdrop, 24px top header (Brand Logo + Title + Clock + `[Ẩn]`), 154px content zone (balanced left/right grids, zero dead voids), 24px 8-tab rail.
- **Motion:** Sub-stepped damped harmonic springs (`IosBouncy` default), 60 FPS only during active transitions, `0 FPS` when dormant.

## 4. Brand Characters
- **Logo:** Pixel shinobi tabby emblem (`14×12 px`) with red scarf & glowing blue eyes.
- **Mascots:** Brown Tabby Cat (`Mèo Mướp`), Personal Developer Avatar (4-frame animated typing/matcha/wave), Gemini Blue Fire Fox, Claude/GPT Golden Wise Owl.
