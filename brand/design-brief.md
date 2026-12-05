# Brand Direction — Working Notes

Status: exploration only. No rename has been applied to the app yet.

## Constraints

- Must not read as Mole or reuse any Mole mark.
- Must work at 16 px and as a macOS menu-bar template icon.
- Should sit naturally with the current ink / off-white orbital UI.
- Short, easy to say and type for both English and Chinese speakers.

## Shortlist

| Name | Meaning | Strength | Watch-outs |
| --- | --- | --- | --- |
| **Aster** | star; asteroid field = many small objects cleared | Short, warm, fits the planet UI; strong one-shape mark | Common word — check local trademarks and domains |
| **Tideline** | the line the tide leaves as it cleans the shore | Calm, premium, distinctive; less literal | Less explicit about "cleaning" |
| **Sweep** | to clear in one motion | Instantly understood; action-first | Generic; likely many existing products |

Also considered: **Lyra** (constellation, short), **Vesper** (evening star), **Kepler** (orbits, precision) — readable, but more crowded in software naming.

## Recommendation

**Aster** — tagline: *A cleaner orbit.*

Why: it connects to the existing planet visual language without imitating Mole, reads well at small sizes, and the mark (a star with a broken orbit) can double as the scanning / cleaning state. If a calmer, less cosmic identity is preferred, **Tideline** with *Nothing left behind.* is the alternative.

## Palette

| Token | Value | Use |
| --- | --- | --- |
| Ink 900 | `#080E1A` | Icon background base |
| Ink 800 | `#111B2E` | Icon background lift |
| Ink 700 | `#1A2136` | App background (existing) |
| Bone | `#F7F5F2` | Primary mark / text |
| Amber | `#F0B24A` | Aster accent |
| Seafoam | `#74D3C0` | Tideline accent |
| Sand | `#E9DFCB` | Tideline secondary |

## Icon system

- Master canvas 1024×1024, squircle radius 224, clear space ≥ 1/4 icon width.
- App icon: dark squircle + one bright mark; at most three colors.
- Small sizes: drop glow and dust particles; keep the ring at ≥ 30 px and test at 16 / 32 / 64 px.
- Tray: monochrome template image (black + alpha), 22 pt, no squircle, no color.
- Avoid: literal brooms, emoji sparkles, gradient wordmarks, glossy bevels.

## Files

- `brand/concepts/aster.svg`
- `brand/concepts/tideline.svg`
- `brand/concepts/sweep.svg`

## If Aster is chosen — implementation checklist

1. `src-tauri/tauri.conf.json`: `productName` → `Aster`, `identifier` → `com.<you>.aster`, window titles, bundle icon list.
2. `package.json`: `name` → `aster-desktop`; README title and tagline.
3. Tray tooltip and menu labels; main window `<title>`.
4. `npx tauri icon brand/concepts/aster.svg` to regenerate `src-tauri/icons/*`.
5. Note the app-data path changes with the identifier (`state.json` migration).
6. Rename CI artifact names and installer/DMG filenames.
7. Check trademark, domain, and GitHub handle availability before locking the name.
