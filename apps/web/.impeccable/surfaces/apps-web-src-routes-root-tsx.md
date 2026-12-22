---
version: 1
slug: 'apps-web-src-routes-root-tsx'
primary_target: 'apps/web/src/routes/__root.tsx'
related_targets:
  ['apps/web/src/features/shell/Shell.tsx', 'apps/web/src/styles/tokens.css']
---

# Surface: Cubebot console (apps/web)

Mode: Operate. Scope: the whole console and PWA, the app kit that inherits its styles, and nothing on the public site.

Audience and job: the administrator who lives in the installation and the member with scoped grants; both arrive to message an agent or room, read its work, or step in. Constraints: permission-shaped everywhere, TanStack Start file routes, one component system, Playwright harness hooks kept, complexity gate, no invented capabilities. Pinned by the user on 2026-12-21: a complete redesign that is lean, clean and simple, design only (no new features), and agents stay cubes.

## Direction contract

THESIS: the console is one quiet plane where only live things have colour. It refuses the warm card world it replaces (paper grounds, painted buttons, stacked panels, soft shadows) and it refuses the dashboard of tiles.

OWN-WORLD: near-white #fcfcfc or true black, split by hairlines, with two steps only: Raised for what you type in or press, Inset for what is selected or hovered. Ink does the pointing: primary buttons, focus and selection are ink. Orange is a signal and nothing else: an agent working, something unread, someone waiting for you, a switch that is on, today and now. Geist throughout, with tabular figures for times, counts and money, and Geist Mono only for ids, addresses and code; page titles at 2rem, weight 300, tracked in. Flat 36px controls, small radii, no lift. The painted 3D cube with eyes is the only illustration, so it is the one saturated thing on a quiet page, and its mood comes from activity.

STORY: a person opens Home, sees who needs them first, then who is working, and goes into a conversation. Everything about an agent is one tab away from its chat. Everything configurable, their own and the installation's, is one place called Settings.

FIRST VIEWPORT: 1440×900. Left, a 240px sidebar that folds to a 64px rail with ⌘\: brand, a short list of places, then agents by cube and name, teams and rooms. Across the top, a 52px bar: breadcrumb, search with ⌘K, New, account. Below, Home at full width: a light 2rem sentence that says what is happening, then agent cards ordered waiting, working, rest, an orange border on the ones that are live, and the ledger of work and spend. On a phone the sidebar becomes a menu page behind a bottom bar. Primary action on a conversation: the composer's Send.

FORM: the category canon for operate surfaces (Linear, Vercel), user-pinned; no concept roll was run because the direction was pinned.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance.
