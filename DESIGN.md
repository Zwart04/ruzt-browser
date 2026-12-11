# Ruzt Browser — Design System & Layout Specification

This document is the source of truth for Ruzt's visual design. It is derived
from the Search.dmg reverse-engineering study (`docs/REFERENCE_ANALYSIS.md`,
REA Evidence `ev_2040b1b2…`, binary SHA-256 `ab779910…` +
`8b66631b…`) and from Arc Browser's well-known layout patterns. **No
proprietary assets, artwork, or copy are reproduced** — only layout
behaviour and structure were studied; all visuals below are Ruzt's own.

## Layout (Search-faithful, desktop)

Observed Search behaviour (strings + screenshots on searchbrowser.app):

- "Above the page, the address has a row of its own across the top of the
  page … back, forward and reload before it, and the extensions after it.
  The sidebar gives those up while the row has them."
- Screenshots show the default arrangement: **sidebar on the left**,
  light page background tinted by the active space colour, pinned tiles
  at the top of the sidebar, tab rows below, spaces as dots along the
  bottom of the sidebar, small utility icons in the very bottom corner.
- "Other spaces as dots", "pinned rows", "Tabs in a row or down the side".

Ruzt layout implements that arrangement:

```
┌──────────────┬───────────────────────────────┐
│ ‹ › ↻    ›   │  [   address pill        ] ext↓+│  ← helm in sidebar,
├──────────────┤                               │    address over content
│ ▢ ▢ ▢  pins  │                               │
│ ▸ tab rows   │        web content            │
│ + New tab    │                               │
│  ● ○ ○  dots │                               │
│ ⌂ 🔖 ↓ Ctrl+B│                               │
└──────────────┴───────────────────────────────┘
  left sidebar (252px, resizable 180–460,
  3 states: tabs / icons-only 64px / hidden)
```

- **Left sidebar**, background = active space tint (pastel). Header row
  carries back/forward/reload. Pinned tabs are square tiles in a row at
  the top; regular tabs are rows (grip, favicon square, title, × on
  hover) with the active row filled white. "+ New tab" is a quiet text
  row. Spaces are dots along the bottom of the list; the very bottom row
  holds Home / Pin / Downloads icon buttons.
- **Sidebar width is draggable** (8px edge handle, 180–460px) and the
  sidebar animates between Full (252px), Icons-only (64px favicon
  column) and Hidden via Ctrl+B or the collapse button.
- **Topbar over content only**: pill address field centred, extension
  puzzle button with count badge after it, downloads, new tab, and the
  sidebar toggle at the far left of the row (aligned with its sidebar).
- **Content takes all remaining space.** No cards, borders or chrome
  over the page.

Mobile (Android): same single address row on top + tab chips; no sidebar.
iOS: same skeleton as macOS.

## Visual tokens

Flat only. **No gradients, no blur, no shadows-as-decoration, no emoji.**

| Token | Value | Use |
|---|---|---|
| `--bg-app` | `#0a0a0c` | welcome page background |
| `--bg-sidebar` | `#141417` | sidebar |
| `--bg-rail` | `#101013` | spaces rail |
| `--bg-topbar` | `#17171a` | address row |
| `--bg-field` | `#26262c` | address pill, rows on hover |
| `--bg-field-focus` | `#2e2e36` | focused pill |
| `--border` | `#222228` / `#26262b` | hairlines |
| `--text` | `#ececf0` / `#e8e8ea` | primary text |
| `--text-dim` | `#9a9aa2` / `#8a8a92` | secondary text |
| `--text-faint` | `#6d6d75` | hints, section labels |
| `--accent-blue` | `#8fbcff` | badges, Personal space |
| `--accent-green` | `#7ee2a0` | Work space |
| `--accent-amber` | `#ffd479` | Study space |
| radius | rows 8px, pills 999px, cards 12–14px | |
| type | system-ui stack; 13px UI, 11px section labels (600, tracking .08em uppercase) | |

Space dot colours are the only saturated fills, and they are small (27px).

## Welcome / first-run page

- Shown once (marker `<config>/Ruzt/welcome.done`); skipped when
  `RUZT_START_URL` is set.
- Walking crab: original line-art SVG echoing the Ruzt logo swirl (carapace
  curve, raised claws, three stepping legs per side). Silver stroke
  `#d9d9de` on near-black, no fill. Legs step with staggered rotation,
  body bobs, whole crab scuttles ±16px — alive but quiet.
- Setup is functional, not decorative: start-page pills (DuckDuckGo /
  Google / Bing) choose the real first navigation; feature explanations
  match shipped behaviour exactly (Downloads/Ruzt folder, magnet torrents,
  extension folders, idle-tab discarding).
- Motion respects `prefers-reduced-motion` (all animation disabled).

## Motion rules

- Micro-transitions only: hover background .15s, button press scale .98.
- No constant animation except the welcome crab (and only there).
- No parallax, no blur, no animated gradients. Ever.

## Forbidden (anti-slop checklist)

No linear/radial gradients · no emoji as icons · no stock/glassmorphism ·
no oversized hero illustrations · no placeholder copy · no fake buttons
(every control must do something real) · no purple/blue AI palettes.

## Provenance

Layout behaviour studied from Search.dmg via REA (`open_binary` +
`inspect_artifact`, DMG SHA-256 `ab779910…36ecc`) plus local Mach-O string
analysis (sidebar-right setting, spaces-as-dots, pinned rows, address-row
description quoted above). Arc Browser patterns (vertical tabs, spaces,
favorites grid) are behavioural inspiration only.
