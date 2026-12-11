# Ruzt Browser — Design System & Layout Specification

This document is the source of truth for Ruzt's visual design. It is derived
from the Search.dmg reverse-engineering study (`docs/REFERENCE_ANALYSIS.md`,
REA Evidence `ev_2040b1b2…`, binary SHA-256 `ab779910…` +
`8b66631b…`) and from Arc Browser's well-known layout patterns. **No
proprietary assets, artwork, or copy are reproduced** — only layout
behaviour and structure were studied; all visuals below are Ruzt's own.

> **Status:** the current implementation follows the light, tinted-sidebar
> direction in this document and follows the system light/dark preference.
> Per-feature verification and the active Linux GTK/Wayland fix are tracked
> in [`progres.md`](progres.md).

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
Ruzt follows the desktop light/dark preference; both variants use the same
flat tokens.

| Token | Light | Dark | Use |
|---|---|---|---|
| app / page | `#ffffff` | `#17171a` | content and topbar base |
| sidebar | space tint: `#dfe8f5` (Personal), `#dcefdf` (Work), `#f3e0e3` (Study) | `#232c3d`, `#223528`, `#382a2e` | tinted by active space |
| active row | `rgba(255,255,255,.85)` | `rgba(255,255,255,.12)` | selected tab |
| hover row | `rgba(255,255,255,.45)` | `rgba(255,255,255,.07)` | tab hover |
| address pill | `rgba(0,0,0,.06)` | `rgba(255,255,255,.10)` | `#addr` |
| address focus | `rgba(0,0,0,.09)` | `rgba(255,255,255,.16)` | focused pill |
| primary text | `#1a1a1e` | `#ececf0` | labels |
| secondary text | `#5a5a62` | `#c9c9cf` | hints |
| faint text | `#82828b` | `#8a8a92` | section labels |
| accent blue | `#3d7bff` | `#3d7bff` | badges, active pin, toggle |
| radii | rows 8px, tiles 9px, pills 999px | same | |
| type | system-ui stack; 13px UI, 10.5px section labels (600, tracking .08em uppercase) | same | |

Space tints and the blue accent are the only saturated fills, and they are
small (dots, badges, active icons).

## Welcome / first-run page

- Shown once. Marker: `<config>/welcome.done`
  (Linux: `~/.config/ruzt/welcome.done`); skipped when `RUZT_START_URL`
  is set. The wizard saves layout, tab-icon style, window-control style and
  start page to `<config>/settings.json`.
- Multi-step setup: welcome + crab, sidebar vs tab strip, letter vs site
  icons, macOS-left vs Windows-right window controls, start page and
  shortcut list, with Back / Skip / Continue / Start browsing.
- Walking crab: original line-art SVG echoing the Ruzt logo swirl (carapace
  curve, raised claws, three stepping legs per side). Legs step with
  staggered rotation, body bobs, whole crab scuttles ±16px — alive but
  quiet. This animation must remain in every future edit.
- Setup is functional, not decorative: choices change the real chrome and
  the real first navigation; feature explanations match shipped behaviour
  exactly (Downloads/Ruzt folder, magnet torrents, extension folders,
  idle-tab discarding).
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
