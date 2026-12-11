# Ruzt Browser — Design System & Layout Specification

This document is the source of truth for Ruzt's visual design. It is derived
from the Search.dmg reverse-engineering study (`docs/REFERENCE_ANALYSIS.md`,
REA Evidence `ev_2040b1b2…`, binary SHA-256 `ab779910…` +
`8b66631b…`) and from Arc Browser's well-known layout patterns. **No
proprietary assets, artwork, or copy are reproduced** — only layout
behaviour and structure were studied; all visuals below are Ruzt's own.

## Layout (Search-faithful, desktop)

Observed Search behaviour (strings in the shipped binary):

- "Above the page, the address has a row of its own across the top of the
  page … back, forward and reload before it, and the extensions after it.
  The sidebar gives those up while the row has them."
- "Sidebar on the right" is a setting; "A new install starts with the tabs
  down the side."
- "Other spaces as dots" — spaces are a vertical dot rail.
- "Tabs in a row or down the side, pinned tabs that keep their place, and
  one field for addresses and searches."
- Pinned rows, folders in pinned rows, favorites squares.

Ruzt layout implements exactly that structure:

```
┌──────────────────────────────┬──────────────┬─────┐
│ ‹ › ↻   [  address pill  ] ext ↓ + ☰     │  R  │  P  │  ← topbar over content
├──────────────────────────────┤  ⋮ sidebar   │  W  │
│                              │  FAVORITES   │  S  │
│        web content           │  PINNED      │     │
│                              │  TODAY tabs  │  R  │  ← rail: spaces dots
│                              │  + New Tab   │     │    (far right edge)
│                              │  DOWNLOADS   │     │
│                              │  magnet…     │     │
└──────────────────────────────┴──────────────┴─────┘
        content column                 right sidebar (252px)
```

- **Right sidebar (252 logical px, collapsible, Ctrl+B)** — rail with space
  dots on the far-right edge (active space ringed), then wordmark, Favorites
  circle grid, PINNED rows, TODAY tab rows (favicon letter avatar, title,
  hover ×), dashed "+ New Tab", Downloads section with magnet input,
  footer hint.
- **Topbar over content only** — back/forward/reload before the pill
  address field; extensions indicator, downloads badge button, new-tab and
  sidebar-toggle buttons after it. Never duplicate nav controls in sidebar.
- **Content takes all remaining space.** No cards, borders or chrome over
  the page.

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
