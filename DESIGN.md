# Ruzt Browser — Design System & Layout Specification

This document is the source of truth for Ruzt's visual design. It is derived
from the Search.dmg reverse-engineering study (`docs/REFERENCE_ANALYSIS.md`,
REA Evidence `ev_2040b1b2…`, binary SHA-256 `ab779910…` +
`8b66631b…`) and from Arc Browser's well-known layout patterns. **No
proprietary assets, artwork, or copy are reproduced** — only layout
behaviour and structure were studied; all visuals below are Ruzt's own.

> Shared desktop chrome follows the system light/dark preference. See
> [`progres.md`](progres.md) for verified environments and release gates.

## Desktop layout

- **One top row** for window controls, sidebar toggle, back/forward/reload,
  address/search, and actions. The browser owns that row; the operating
  system still handles window resize, maximize, minimize, and fullscreen.
- **Left sidebar**: pinned tiles, favicon and title rows, a new-tab button,
  and Space dots below. The divider resizes the sidebar from 180–460 px
  (224 px by default); on narrow windows the page retains 300 px. `Ctrl+B`
  cycles full, 52 px icons-only, and hidden. Only the selected layout
  displays tab rows. Downloads, Extensions and Task Manager share one panel.
- **Top-tabs alternative**: switch from the toolbar. Drag the bottom edge
  or use its arrow keys to adjust the height, 28–84 px. Ruzt remembers it.
- **Browsing**: the page uses the remaining area. The single address field
  gets search and URL input; suggestions come from known sites and open
  tabs, without sending unsubmitted text to a search provider.

Mobile (Android): same single address row on top + tab chips; no sidebar.
iOS: same skeleton as macOS.

## Visual tokens

Flat only. **No gradients, no blur, no shadows-as-decoration, no emoji.**
Ruzt follows the desktop light/dark preference; both variants use the same
flat tokens.

Toolbar and sidebar share flat tokens in `apps/desktop/assets/chrome.css`.
Selected rows are neutral; color is reserved for Space dots, focus, badges
and window controls.

## Welcome / first-run page

- Shown once. Marker: `<config>/welcome.done`
  (Linux: `~/.config/ruzt/welcome.done`); skipped when `RUZT_START_URL`
  is set. Setup keeps its footer visible while the body scrolls, applies
  window and tab choices immediately, and remembers the search engine.
- Multi-step setup: welcome + crab, sidebar vs tab strip, letter vs site
  icons, macOS-left vs Windows-right window controls, start page and
  shortcut list, with Back / Skip / Continue / Start browsing.
- Walking crab: original line-art SVG echoing the Ruzt logo swirl (carapace
  curve, raised claws, three stepping legs per side). Legs step with
  staggered rotation, body bobs, whole crab scuttles ±14px — alive but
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
