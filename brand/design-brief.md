# Brand Direction — Working Notes

Status: **Sweep selected.** The app, bundle identifier, icons and docs now use this name. The shortlist below is kept as the record of the exploration.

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

## Selected: Sweep

**Sweep** — *One sweep. Zero clutter.*

The comet mark keeps the motion of cleaning in the logo itself: a bright head with a tail that fades into dust, so scanning and finished states can animate the same shape. Amber on near-black ties it to the app's dark shell, and the design stays legible at tray size.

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

- `brand/sweep-app-icon.svg` — production master (824 px tile on a 1024 canvas)
- `brand/concepts/aster.svg`
- `brand/concepts/tideline.svg`
- `brand/concepts/sweep.svg`

## Implementation (done)

1. `src-tauri/tauri.conf.json`: `productName` → `Sweep`, `identifier` → `com.sweep.desktop`, window titles, tray icon resource.
2. `package.json` / `Cargo.toml`: `sweep-desktop` / `sweep`; README title and tagline.
3. Tray tooltip, menu labels and window `<title>`; renderer brand mark.
4. `npx tauri icon brand/sweep-app-icon.svg` regenerated `src-tauri/icons/*`.
5. App data moved to `com.sweep.desktop` with a one-time fallback to the old `local.mole.pc.clone/state.json`.
6. CI artifacts renamed to `sweep-*`; installer/DMG names follow `productName`.
7. Still worth checking before publishing: trademark, domain and GitHub handle availability.
