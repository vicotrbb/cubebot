---
name: Cubebot
description: Painted wooden blocks on a warm desk. A 3D orange cube with eyes is the agent; the site explains the product by stacking more blocks, and the console is a quiet neutral plane where only live things have colour.
colors:
  desk: '#f6efe4'
  desk-deep: '#efe3d1'
  wood: '#e9cfa5'
  wood-deep: '#d4b380'
  wood-grain: '#c9a26b'
  orange: '#f26a1b'
  orange-top: '#ff8a3d'
  orange-deep: '#c9530f'
  orange-base: '#a6420a'
  ink: '#2b2420'
  ink-soft: '#5e5249'
  sage: '#9bb7a4'
  sage-top: '#b4cbbb'
  sage-deep: '#6f8f7a'
  paper: '#fffdf9'
  paper-deep: '#e8e1d4'
  # Console (apps/web/src/styles/tokens.css): light values from :root, -dark from its dark theme.
  # --sidebar and --surface equal --ground; --code-bg equals --inset (light) or --ground (dark).
  console-ground: '#fcfcfc'
  console-raised: '#ffffff'
  console-inset: '#f3f3f3'
  console-ink: '#171717'
  console-ink-soft: '#4a4a4a'
  console-ink-faint: '#6a6a6a'
  console-on-paint: '#171717'
  console-line: 'rgb(23 23 23 / 0.09)'
  console-line-strong: 'rgb(23 23 23 / 0.16)'
  console-line-control: 'rgb(23 23 23 / 0.5)'
  console-hover: 'rgb(23 23 23 / 0.045)'
  console-current: 'rgb(23 23 23 / 0.07)'
  console-accent-wash: '#fdeee4'
  console-accent-text: '#a8440b'
  console-accent-line: '#d9560c'
  console-danger: '#bf1f3a'
  console-danger-wash: '#fce6ea'
  console-success: '#3d6a50'
  console-warn: '#7d6000'
  console-ground-dark: '#000000'
  console-raised-dark: '#121212'
  console-inset-dark: '#1b1b1b'
  console-ink-dark: '#ffffff'
  console-ink-soft-dark: '#a6a6a6'
  console-ink-faint-dark: '#858585'
  console-line-dark: 'rgb(255 255 255 / 0.09)'
  console-line-strong-dark: 'rgb(255 255 255 / 0.18)'
  console-line-control-dark: 'rgb(255 255 255 / 0.36)'
  console-hover-dark: 'rgb(255 255 255 / 0.06)'
  console-current-dark: 'rgb(255 255 255 / 0.09)'
  console-accent-top-dark: '#ff9d5c'
  console-accent-wash-dark: '#26160c'
  console-accent-text-dark: '#ff8a3d'
  console-accent-line-dark: '#f97a2c'
  console-danger-dark: '#ff6b81'
  console-danger-wash-dark: '#2b1118'
  console-success-dark: '#8fb09c'
  console-warn-dark: '#e8c547'
  # Avatar paints beyond the site's four (each a top / face / deep / base block triad)
  sage-base: '#587865'
  paper-top: '#ffffff'
  paper-base: '#d2c9b8'
  wood-top: '#f2dfbf'
  wood-base: '#b8955d'
  sky: '#8db9d6'
  sky-top: '#a9cde3'
  sky-deep: '#5f90b0'
  sky-base: '#4a7591'
  rose: '#e5a0b4'
  rose-top: '#f0bccb'
  rose-deep: '#c2708a'
  rose-base: '#a0586f'
  lemon: '#f0cf5a'
  lemon-top: '#f7df86'
  lemon-deep: '#c9a62f'
  lemon-base: '#a4861f'
  plum: '#9a86b8'
  plum-top: '#b6a6cd'
  plum-deep: '#6f5d8f'
  plum-base: '#574872'
  coral: '#ec8a6e'
  coral-top: '#f4a68f'
  coral-deep: '#c4654b'
  coral-base: '#a24f39'
  mint: '#93d3b9'
  mint-top: '#b1e2ce'
  mint-deep: '#62ad91'
  mint-base: '#4a8b73'
  ocean: '#4f7fb8'
  ocean-top: '#6f9bcc'
  ocean-deep: '#355f92'
  ocean-base: '#274a74'
  charcoal: '#4d4642'
  charcoal-top: '#675f5a'
  charcoal-deep: '#35302d'
  charcoal-base: '#24201e'
typography:
  display:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: 'clamp(2.8rem, 7.2vw, 5.6rem)'
    fontWeight: 900
    lineHeight: 0.98
    letterSpacing: '-0.035em'
  headline:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: 'clamp(2rem, 4.2vw, 3.1rem)'
    fontWeight: 800
    lineHeight: 1.05
    letterSpacing: '-0.02em'
  title:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: '1.2rem'
    fontWeight: 800
    lineHeight: 1.05
    letterSpacing: '-0.015em'
  lede:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: 'clamp(1.1rem, 1.6vw, 1.3rem)'
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 'normal'
  body:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: '1.0625rem'
    fontWeight: 400
    lineHeight: 1.55
    letterSpacing: 'normal'
  label:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: '0.9rem'
    fontWeight: 600
    lineHeight: 1.45
    letterSpacing: 'normal'
  stamp:
    fontFamily: 'Rubik, system-ui, sans-serif'
    fontSize: '0.92rem'
    fontWeight: 700
    lineHeight: 1.25
    letterSpacing: '-0.005em'
  # Console: fixed rem scale (--t-xs to --t-3xl), weights --w-title / --w-label / --w-strong / --w-head
  console-title:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '2rem'
    fontWeight: 300
    lineHeight: 1.15
    letterSpacing: '-0.04em'
  console-title-phone:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '1.625rem'
    fontWeight: 300
    lineHeight: 1.15
    letterSpacing: '-0.04em'
  console-h1:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '1.25rem'
    fontWeight: 500
    lineHeight: 1.2
    letterSpacing: '-0.02em'
  console-h2:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '1.0625rem'
    fontWeight: 500
    lineHeight: 1.2
    letterSpacing: '-0.02em'
  console-h3:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '0.9375rem'
    fontWeight: 500
    lineHeight: 1.2
    letterSpacing: '-0.02em'
  console-message:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '0.9375rem'
    fontWeight: 400
    lineHeight: 1.46
    letterSpacing: 'normal'
  console-body:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '0.875rem'
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 'normal'
  console-label:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '0.8125rem'
    fontWeight: 500
    lineHeight: 1.2
    letterSpacing: 'normal'
  console-micro:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '0.75rem'
    fontWeight: 500
    lineHeight: 1.4
    letterSpacing: 'normal'
  console-column:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '0.6875rem'
    fontWeight: 500
    lineHeight: 1.5
    letterSpacing: '0.08em'
  console-field-touch:
    fontFamily: 'Geist, system-ui, sans-serif'
    fontSize: '1rem'
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 'normal'
  console-mono:
    fontFamily: 'Geist Mono, ui-monospace, SF Mono, Menlo, Consolas, monospace'
    fontSize: '0.875em'
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 'normal'
rounded:
  focus: '6px'
  chip: '8px'
  block: '10px'
  face: '0'
  console-track: '2px'
  console-xs: '5px'
  console-sm: '8px'
  console-md: '10px'
  console-lg: '12px'
  console-xl: '14px'
  console-pill: '999px'
spacing:
  chip-gap: '10px'
  item-gap: '30px'
  para-gap: '20px'
  stack-gap: '36px'
  gutter: 'clamp(16px, 5vw, 64px)'
  section: 'clamp(56px, 9vw, 120px)'
  measure: '62ch'
  container: '1180px'
  console-sidebar-w: '240px'
  console-rail-w: '64px'
  console-topbar-h: '52px'
  console-settings-w: '216px'
  console-panel-w: '400px'
  console-header-h: '56px'
  console-bottombar-h: '58px'
  console-control-h: '36px'
  console-page-pad: '32px'
  console-form-gap: '20px'
  console-measure: '78ch'
components:
  button-block:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    typography: '{typography.body}'
    rounded: '{rounded.block}'
    padding: '14px 22px 16px'
  button-block-paper:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    typography: '{typography.body}'
    rounded: '{rounded.block}'
    padding: '14px 22px 16px'
  button-block-compact:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    rounded: '{rounded.block}'
    padding: '10px 16px 12px'
  chip-orange:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    typography: '{typography.stamp}'
    rounded: '{rounded.chip}'
    padding: '6px 12px 8px'
  chip-sage:
    backgroundColor: '{colors.sage}'
    textColor: '{colors.ink}'
    typography: '{typography.stamp}'
    rounded: '{rounded.chip}'
    padding: '6px 12px 8px'
  chip-paper:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    typography: '{typography.stamp}'
    rounded: '{rounded.chip}'
    padding: '6px 12px 8px'
  chip-wood:
    backgroundColor: '{colors.wood}'
    textColor: '{colors.ink}'
    typography: '{typography.stamp}'
    rounded: '{rounded.chip}'
    padding: '6px 12px 8px'
  chip-half:
    backgroundColor: '{colors.wood}'
    textColor: '{colors.ink}'
    typography: '{typography.stamp}'
    rounded: '{rounded.chip}'
    padding: '6px 12px 8px 20px'
  step-number:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    rounded: '{rounded.block}'
    size: '44px'
  stamp:
    textColor: '{colors.orange-base}'
    rounded: '{rounded.focus}'
    padding: '7px 14px'
  nav-link:
    textColor: '{colors.ink}'
    typography: '{typography.label}'
    padding: '6px 2px'
  # Site pages (site/src/components, site/src/layouts; added with the multi-page site)
  site-header:
    backgroundColor: '{colors.desk}'
    textColor: '{colors.ink}'
    typography: '{typography.label}'
    padding: '14px 0'
  site-header-panel:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    rounded: '14px'
    padding: '10px'
    width: '440px'
  site-menu-button:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    rounded: '{rounded.block}'
    size: '44px'
  button-block-header:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    rounded: '{rounded.block}'
    padding: '9px 14px 10px'
  star-count:
    backgroundColor: 'rgb(43 36 32 / 0.14)'
    textColor: '{colors.ink}'
    rounded: '6px'
    padding: '0 7px 1px 5px'
  pledge-star:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    rounded: '14px'
    padding: '22px 26px 24px'
  pledge-sponsor:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    rounded: '14px'
    padding: '22px 26px 24px'
  page-head-title:
    textColor: '{colors.ink}'
    typography: '{typography.display}'
    width: '16ch'
  connector-block:
    textColor: '{colors.ink}'
    padding: '0 14px 8px'
    size: '58px'
  capability-tile:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.ink}'
    rounded: '12px'
    padding: '14px 14px 16px'
  capability-tile-paper:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    rounded: '12px'
    padding: '14px 14px 16px'
  capability-tile-sage:
    backgroundColor: '{colors.sage}'
    textColor: '{colors.ink}'
    rounded: '12px'
    padding: '14px 14px 16px'
  doc-sheet:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    rounded: '6px 6px 2px 2px'
    padding: 'clamp(24px, 4vw, 52px)'
  doc-nav:
    backgroundColor: '{colors.wood}'
    textColor: '{colors.ink}'
    rounded: '14px'
    padding: '8px'
    width: '220px'
  doc-nav-current:
    backgroundColor: '{colors.paper}'
    textColor: '{colors.ink}'
    rounded: '9px'
    padding: '9px 12px'
  command:
    backgroundColor: '{colors.ink}'
    textColor: '{colors.paper}'
    rounded: '{rounded.block}'
    padding: '12px 52px 12px 16px'
  command-copy:
    backgroundColor: 'rgb(255 253 249 / 0.1)'
    textColor: '{colors.paper}'
    rounded: '{rounded.chip}'
    size: '34px'
  changelog-rail:
    backgroundColor: '{colors.wood}'
    rounded: '3px'
    width: '6px'
  # Console controls (src/styles/controls.css, features/shell/shell.css, features/home/home.css, features/chat/chat.css)
  console-button:
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-md}'
    padding: '0 14px'
    height: '{spacing.console-control-h}'
  console-button-primary:
    backgroundColor: '{colors.console-ink}'
    textColor: '{colors.console-ground}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-md}'
    padding: '0 14px'
    height: '{spacing.console-control-h}'
  console-button-danger:
    backgroundColor: '{colors.console-danger-wash}'
    textColor: '{colors.console-danger}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-md}'
    padding: '0 14px'
    height: '{spacing.console-control-h}'
  console-button-ghost:
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-md}'
    padding: '0 14px'
    height: '{spacing.console-control-h}'
  console-button-sm:
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-md}'
    padding: '0 10px'
    height: '30px'
  console-input:
    backgroundColor: '{colors.console-raised}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-body}'
    rounded: '{rounded.console-md}'
    padding: '6px 12px'
    height: '{spacing.console-control-h}'
  console-switch:
    backgroundColor: '{colors.console-inset}'
    rounded: '{rounded.console-pill}'
    width: '36px'
    height: '22px'
  console-switch-on:
    backgroundColor: '{colors.orange}'
    rounded: '{rounded.console-pill}'
    width: '36px'
    height: '22px'
  console-chip:
    backgroundColor: '{colors.console-inset}'
    textColor: '{colors.console-ink-soft}'
    typography: '{typography.console-micro}'
    rounded: '{rounded.console-xs}'
    padding: '1px 7px 2px'
  console-chip-paint:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.console-on-paint}'
    typography: '{typography.console-micro}'
    rounded: '{rounded.console-xs}'
    padding: '1px 7px 2px'
  console-chip-danger:
    backgroundColor: '{colors.console-danger-wash}'
    textColor: '{colors.console-danger}'
    typography: '{typography.console-micro}'
    rounded: '{rounded.console-xs}'
    padding: '1px 7px 2px'
  console-notice:
    backgroundColor: '{colors.console-inset}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-md}'
    padding: '9px 12px'
  console-sidebar-row:
    textColor: '{colors.console-ink-soft}'
    typography: '{typography.console-body}'
    rounded: '{rounded.console-md}'
    padding: '3px 10px'
    height: '32px'
  console-sidebar-row-current:
    backgroundColor: '{colors.console-inset}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-body}'
    rounded: '{rounded.console-md}'
    padding: '3px 10px'
    height: '32px'
  console-badge:
    backgroundColor: '{colors.orange}'
    textColor: '{colors.console-on-paint}'
    rounded: '9px'
    padding: '0 5px'
    height: '18px'
  console-tab:
    textColor: '{colors.console-ink-soft}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-sm}'
    padding: '6px 10px'
  console-tab-selected:
    backgroundColor: '{colors.console-current}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-sm}'
    padding: '6px 10px'
  console-card:
    backgroundColor: '{colors.console-raised}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-xl}'
    padding: '14px 16px'
  console-table:
    backgroundColor: '{colors.console-raised}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-label}'
    rounded: '{rounded.console-xl}'
  console-composer:
    backgroundColor: '{colors.console-raised}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-message}'
    rounded: '{rounded.console-lg}'
    padding: '11px 14px 4px'
  console-menu:
    backgroundColor: '{colors.console-raised}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-body}'
    rounded: '{rounded.console-lg}'
    padding: '6px'
  console-dialog:
    backgroundColor: '{colors.console-raised}'
    textColor: '{colors.console-ink}'
    typography: '{typography.console-body}'
    rounded: '{rounded.console-xl}'
    padding: '20px 24px 24px'
    width: 'min(520px, calc(100vw - 32px))'
  console-bottombar:
    backgroundColor: '{colors.console-ground}'
    textColor: '{colors.console-ink-faint}'
    typography: '{typography.console-micro}'
    height: '{spacing.console-bottombar-h}'
---

# Design System: Cubebot

## Overview

**Creative North Star: "Wooden Blocks on the Desk"**

Cubebot is a warm desk with painted wooden blocks on it. The ground is pale paper-warm desk, a birch shelf runs through the scenes, and the only saturated color is the orange paint on the blocks. One painted block has eyes: that block is the agent, and every other block is a part of its body or a neighbor in its cluster. The page explains the product by stacking blocks rather than by framing screenshots or laying out feature cards. Sections sit directly on the desk; depth comes from a block's own darker bottom edge and a soft contact shadow underneath it, never from floating panels.

The type is one face, Rubik, used heavy and tight for headings (stamped letterforms) and regular for reading. Motion is physical and small: a block lands once with a single ease-out settle, the hero cube bobs, blinks, and turns toward the pointer. Nothing glows, nothing slides in from the side, nothing is dark.

The world carries one content rule from the product: honesty about state. Implemented, in progress, and planned are always visually distinct (painted, half-painted, raw wood), so a reader can tell what runs today without reading the copy.

**Key Characteristics:**

- Light warm desk ground; one saturated paint color (orange); sage as the single cool relief
- Blocks, not cards: a painted face with a darker bottom edge and a blurred contact shadow
- Rubik throughout; Black/ExtraBold headings with negative tracking, Regular body
- Material tones double as status: orange = painted/active, sage = sleeping, paper = infrastructure, wood = raw/planned
- Motion is one settle, one blink, one bob; reduced motion freezes every pose

## Colors

A pale warm desk with birch wood, one orange paint, a cool sage relief, and warm near-black ink. Every block tone ships as a triad (top, face, side) plus a base.

### Primary

- **Painted Orange** (`orange`): the only saturated color. Block faces, block buttons, chips for implemented work, link underlines, selection, focus ring, favicon. Lit top face is `orange-top`; side faces and the bottom edge of buttons and chips are `orange-deep`; the block's underside and the stamp outline are `orange-base`.

### Secondary

- **Sage** (`sage`): the single cool note. Sleeping agents (closed eyes), the memory block, secondary cluster residents. Top `sage-top`, side and bottom edge `sage-deep`.

### Tertiary

- **Paper** (`paper`): unpainted white blocks for infrastructure and system pieces (journal, console, PostgreSQL) and the secondary block button. Edge `paper-deep`.
- **Birch Wood** (`wood`): raw, unpainted blocks for planned work, the shelf and tray surfaces, and the half-painted chip body. Shade `wood-deep`; the shelf's front lip and grain lines are `wood-grain`.

### Neutral

- **Desk** (`desk`): page background. Alternating sections drop to **Desk Deep** (`desk-deep`); there is no other section treatment.
- **Ink** (`ink`): all headings, button and chip text, cube eyes, cluster edges. **Ink Soft** (`ink-soft`): body copy under headings, captions, dates for planned milestones.
- **Shadow** (`43 36 32`, used as `rgb(var(--shadow) / a)`): every shadow, divider, and contact blur is this warm ink at low alpha (0.10 dividers, 0.26–0.28 contact, 0.35–0.38 button lift).

### Named Rules

**The One Paint Rule.** Orange is paint, not decoration. It appears on blocks, block buttons, chips, underlines, and the focus ring, and nowhere else: no orange text headings, no orange backgrounds, no gradient text.

**The Tone Is Status Rule.** A block's material tells its state. Orange is painted/implemented/active, half-painted (orange end on raw wood) is in progress, raw wood is planned, paper is infrastructure, sage is sleeping. Never use these tones decoratively against their meaning.

**The Warm Shadow Rule.** No black or cool shadows. Every shadow and divider is `rgb(43 36 32 / a)`.

## Typography

**Display Font:** Rubik (variable, 300–900, self-hosted `/fonts/rubik-latin.woff2`; fallback system-ui, sans-serif)
**Body Font:** Rubik (same file)

**Character:** One rounded, block-stamped face does everything. Weight and tracking carry the hierarchy: headings go heavy and tight like letters pressed into a block; body stays regular and open.

### Hierarchy

- **Display** (900, `clamp(2.8rem, 7.2vw, 5.6rem)`, 0.98, −0.035em): the hero headline only. Balanced wrapping.
- **Headline** (800, `clamp(2rem, 4.2vw, 3.1rem)`, 1.05, −0.02em): section headings, max 18ch wide.
- **Title** (800, 1.2–1.25rem, −0.015em): anatomy terms, step titles, status row heads, wordmark (1.25rem).
- **Lede** (400, `clamp(1.1rem, 1.6vw, 1.3rem)`, 1.5, Ink Soft): hero subline and section intros (intros are 1.1rem), max 62ch.
- **Body** (400, 1.0625rem, 1.55): running copy; descriptions under titles are Ink Soft.
- **Label** (600, 0.9rem): nav links, footer links, cluster captions, milestone copy (0.85–0.9rem, dates 700 in Orange Base).
- **Stamp** (700, 0.92rem, 1.25, −0.005em): chip text and the rotated outline stamp (0.95rem).
- **Face label** (800, 20% of block size, lowercase, −0.02em): the word stamped on a block's front face.

### Named Rules

**The Heavy Heading Rule.** Headings are 800 or 900 with negative tracking and line-height ≤ 1.05. There is no light or thin display setting.

**The No Kicker Rule.** Nothing sits above a heading. Status and date stamps live below the actions, not as an eyebrow.

## Layout

Content sits in a centered container `min(1180px, 100% − 2 × gutter)` with gutter `clamp(16px, 5vw, 64px)`. Sections stack with `clamp(56px, 9vw, 120px)` vertical padding and alternate between Desk and Desk Deep backgrounds; no section borders except a 2px low-alpha divider on status rows and the footer. Reading copy is capped at 62ch.

Two-column scenes use asymmetric grids: hero 11fr/9fr (text left, cube right), anatomy 1fr/160px/1fr with a sticky intro and a block tower in the middle, how-it-works and closing 1fr/1fr or 2fr/3fr. Blocks rest on a wood shelf or tray that spans the scene; text hangs beneath the shelf on the roadmap.

Rhythm: 20px between a heading and its intro, 30px between list items, 36px above an action row, 10px between chips, 28px between status rows.

Breakpoints: at 960px every grid collapses to one column, the nav hides (the GitHub block button stays), the cube scene moves above the headline, the tower lies down as a row, the roadmap becomes a vertical list with 88px block column and the roadmap shelf hides. At 560px blocks shrink (tower 52px, cluster agents 56px) and cluster gaps tighten.

## Elevation & Depth

Depth is material, not elevation. A block reads as solid because its front face carries a darker bottom edge (4px on buttons, 3px on chips and step numbers) and a soft, blurred contact shadow sits on the desk under it. The 3D cube gets a lit top face, darker sides, and a darkest underside. There is no layered surface system and no card shadow; sections are flat regions of the desk.

### Shadow Vocabulary

- **Button lift** (`box-shadow: 0 8px 18px -6px rgb(43 36 32 / 0.35)`): resting block button. Hover `0 12px 22px -6px / 0.38`, pressed `0 4px 10px -4px / 0.35`.
- **Shelf drop** (`0 10px 24px -10px rgb(43 36 32 / 0.35), inset 0 2px 0 rgb(255 255 255 / 0.35)`): the wood shelf and tray, with a highlight on the top edge.
- **Contact shadow** (`radial-gradient(closest-side, rgb(43 36 32 / 0.28), transparent)` ellipse 1.35× wide and 0.28× tall of the block, offset 0.22× below): under any block resting on the desk.
- **Face light** (no shadow): cube faces meet at crisp edges and carry a lighting gradient instead of a highlight line. Front: `linear-gradient(165deg, color-mix(in oklab, face, white 7%), face 45%, color-mix(in oklab, face, black 7%))`; sides darken 12% toward the bottom; the top lightens 14% toward the top-left.

### Named Rules

**The Blurred Contact Rule.** Every external shadow is blurred and warm. Hard, zero-blur offset shadows do not exist here; the one zero-blur inset (the half-painted chip's orange end) is paint, not shadow.

**The Bottom Edge Rule.** A pressable or status-bearing block always shows its darker bottom edge in the same tone family (`*-deep`). Pressing shrinks the edge from 4px to 2px and moves the block down 2px.

## Shapes

Softly rounded blocks. Block radius is 10px (buttons, step numbers); chips are 8px; shelves 8px, trays and the stamp 6px; the focus ring 6px; cube faces are square so the six faces meet without seams. No pills, no sharp corners, no circles except the eyes and contact ellipse. Borders are rare: a 2px low-alpha ink divider between status rows and above the footer, and the 2px Orange Base outline of the rotated (−1.4°) speckled stamp. Cluster edges are 3px ink bars at 50% opacity, dashed for external connections.

## Components

### Buttons

Block buttons: a painted block you press.

- **Shape:** rounded block (10px), darker 4px bottom edge
- **Primary (`button-block`):** Orange face, Orange Deep edge, Ink text at 700 / −0.01em, padding 14px 22px 16px, 10px gap to a 20px inline SVG icon, button-lift shadow. Compact header variant pads 10px 16px 12px.
- **Hover / Focus:** lifts 2px (`translateY(-2px)`) with the larger shadow over 0.18s on the settle ease; focus uses the global 3px orange ring offset 3px.
- **Active:** drops 2px, edge shrinks to 2px, shadow tightens.
- **Secondary (`button-block-paper`):** same block in Paper with a Paper Deep edge.
- **Text link (`.link`):** 600 weight, inherits ink, 18px arrow icon that nudges 3px right on hover. Links everywhere underline in orange, 2px thick, offset 0.18em; hover turns the underline ink.

### Chips

Small blocks seen from the front.

- **Style:** 8px radius, 3px bottom edge, Ink text 700 at 0.92rem, padding 6px 12px 8px, 10px gap when wrapped.
- **Tones:** orange (implemented), sage (sleeping/secondary), paper (infrastructure), wood (planned).
- **Half-painted (`chip-half`):** wood body with a 10px orange end (`box-shadow: inset 10px 0 0 var(--orange)`) and 20px left padding, for work in progress. The matching legend swatch is an 18px block split 50/50 orange/wood.
- **Pick-up:** in a chip list, hover lifts the chip 3px (0.2s settle) and adds a blurred lift shadow (`0 10px 16px -8px` warm ink at 0.4). Chip lists land as a list: each chip drops in with the 90ms stagger.

### Step number

A 44px orange block (10px radius, 3px Orange Deep edge) holding an 800-weight numeral; used for ordered steps.

### Stamp

A rubber-stamp tag: 2px Orange Base outline, Orange Base text at 700, 6px radius, rotated −1.4°, speckled through a radial mask, 18px icon. Sits below the hero actions.

### Navigation

Header row with the 36px logo and 800-weight wordmark left, 600-weight links with a transparent 2px bottom border that turns orange on hover and on the section currently mid-viewport (`is-current`, set by an IntersectionObserver with a −35% / −55% band), and a compact orange GitHub block button right. The header sticks to the top on the Desk color and gains a blurred drop shadow (`0 12px 24px -16px` warm ink at 0.4) over the first 120px of scroll through a scroll-driven animation; sections carry a 72px `scroll-margin-top`. Links hide under 960px; the block button stays. Footer repeats logo, one-line description in Ink Soft, and plain 600-weight links.

### Slab (shelf and tray)

A short wooden shelf blocks rest on, built like the desk: a 20px top surface (`#f3deba` to `#e6c99c`, the desk's two grain stripe frequencies at 93°, white top highlight, 8px top radius) over a 14px front edge (Wood Deep to Wood Grain, 6px bottom radius, `0 12px 24px -12px` warm drop at 0.45). The same 34px slab is the tower base under the anatomy stack, the floor of the paint shop, the cluster's provider tray, and the roadmap shelf behind the milestone blocks (it extends 16px past the grid on each side).

### Desk (hero)

The hero stands its blocks on a real desk seen slightly from above: a 34px top surface (`#f3deba` to `#e6c99c` with two grain stripe frequencies at 93°, white top highlight), a 22px front edge (Wood Deep to Wood Grain, shelf-drop shadow), and two 22px legs (`#b8955d` to `#a37f49`, rounded feet) set 6% in from each end. Blocks sit on the top surface with contact shadows; the big cube's shadow breathes with its bob. A potted plant keeps the cube company: an Orange trapezoid pot with an Orange Top rim and three sage leaves (`sage-top` to `sage-deep`) that sway 5° over 5.2s.

The closing section repeats the desk with the cube (150px, pointer-following, bobbing), the sleeping sage block, the raw block, and a mug in front: a Paper body (`#fffdf9` to `#ece4d5`, 5px top and 14px bottom radius) with a 7px Orange band, a Paper Deep elliptical rim, a 7px handle ring on the right, a contact shadow, and three blurred white steam wisps that rise 28px over 2.8s, 0.9s apart.

### Scenes

Blocks explain the product by being arranged, never by icons or cards.

- **Tower (anatomy):** six 92px labeled blocks stacked pod → skills on a slab. They drop in from 140px above with a small overshoot (`cubic-bezier(0.34, 1.35, 0.64, 1)`, 0.6s, 120ms apart, pod first) and, where scroll-driven animations exist, each block turns 70° to face the reader as it enters the viewport. Hovering a part in the list turns its block to 58° and slides it 18px right and 6px up; the hovered row gets a faint Paper wash (55%). On phones the tower is two rows of three on the slab.
- **Cluster (how it works):** a wooden rack, 620 × 600 scene units, scaled with its container (block sizes in `cqw`). Two posts (`#b8955d` to `#a37f49`) hold three slab shelves: console on top, orchestrator and PostgreSQL in the middle, a sleeping pod and two awake pods at the bottom; the provider block stands on its own small slab outside the rack. Cables are 3px ink-at-45% SVG paths drawn from block to block behind the shelves, dashed for the external provider link, and six-unit Orange dots ride them in sequence on a 4.4s cycle (console → orchestrator → database → pods → providers), parking hidden inside the destination block. Labels are paper tags (Paper face, 2px Paper Deep edge, 6px radius) hanging under each shelf with the cables passing behind. Under 560px the rack stretches to 620 × 820 and tags wrap to 9ch.
- **Paint shop (status):** the orange cube (turned −34°, bobbing) watches a 128px raw block being painted on a slab. The painted block (`paint` prop) carries four horizontal brush strokes up 57% of its front face, laid bottom-up with rounded, slightly ragged right ends and alternating 3–6% lighter mixes so they read as separate passes; the right face is painted to the top of the last finished stroke (43%) in Orange Deep. The paint shop uses the live form (`paint="live"`): all four side faces carry four stroke rects, and a paintbrush SVG (wood handle with a highlight, warm-grey ferrule, Orange Deep bristles with wet Orange tips, tilted −22°, drop-shadowed) floats in a `cube__hand` plane 2px in front of the resting front face, so it does not turn with the block. Each cycle is 22.4s: four 5.6s phases. In a phase the brush lays four left-to-right passes climbing the face (0.9s each, 0.3s back to the left), each stroke's width growing 0 → 96% in step with it; then over 0.8s the block turns a quarter backwards (`quarter` keyframes, ease-in-out) so the fresh face comes forward and the painted one shows as the left side, while the brush dips toward the can at the lower left and returns. Faces come forward in the order front, right, back, left, and a face's strokes reset only while it is hidden at the back, so the loop never jumps. Under reduced motion the block is still: three strokes on the front, the brush resting at the fourth. A paint can stands on the floor beside it (Paper body, Orange label band, Orange Deep open top with an Orange rim, a drip, contact shadow). This is the half-painted state in three dimensions: use it wherever a block is being qualified, including the roadmap's current milestone.
- **Roadmap:** nine 58px blocks on one slab: painted with eyes for shipped milestones, the paint-in-progress block for the current one, raw wood for what is planned. Hovering a milestone lifts its block 8px and turns it to 44°.

### Cube (signature)

A CSS-3D block built from six faces on a body rotated `rotateX(-18deg) rotateY(28deg)` at rest, perspective 9× its size. Tones: orange (default), sage, paper, wood, each with lit top, darker sides, darkest base. The front face may carry eyes or a lowercase stamped label. Eyes are two ink blobs with a Paper glint at the upper left (open = active agent) or two ink smile strokes (closed = sleeping); no eyes = an inert object (volume, journal, console). Open eyes come with two faint white blush ovals (22% white, 16% × 9% of the block) low on the cheeks. Open eyes blink every 5.4s (scaleY to 0.08, second eye 60ms behind) and, on blocks that do not follow the pointer, glance left then right once every 9s (4.5% of the block each way, offset by `--blink-delay` so no two blocks look at once). Sleeping blocks breathe three Ink z's (16–24% of the block, 900 weight) that drift up and right over 3.9s, 1.3s apart. A `contact` shadow may be added when the block rests on the desk. The hero cube bobs 9px over 4.6s, turns toward the pointer (±16° yaw, ±10° pitch, eased by 12% per frame), and its eyes glance the same way (up to 7px × 5px via `--look-x` / `--look-y`). The logo and favicon are the same cube flattened: Orange Top cap, Orange left face, Orange Deep right face, two Ink eyes.

### Motion grammar

One easing: `--settle: cubic-bezier(0.16, 1, 0.3, 1)`. Blocks land from 34px above over 0.55s on the settle ease with opacity in over 0.3s, staggered 90ms per item, once, when their group scrolls into view (12% bottom margin); the 3D tower only drops, never fades, and is the one place with overshoot. Buttons and links transition 0.18–0.2s. `--rx` and `--ry` are registered angles, so a block turns smoothly (0.45s settle) when its pose changes on hover. Idle life is slow and offset: bobs at 4.6s, glances at 9s, z's at 3.9s, steam at 2.8s, message dots at 3.6s, so nothing pulses in sync. Under `prefers-reduced-motion`, reveals are static, eyes do not blink or glance, z's, steam, message dots, and the brush stop, the cubes do not bob, turn on scroll, or follow the pointer, and scrolling is instant.

### Browser surface

Selection is orange with paper text; focus is a 3px orange outline offset 3px with 6px radius; `theme-color` is orange.

### Site header

Shared by every page (`SiteHeader.astro`). Sticky on Desk with 14px vertical padding, the same scroll-driven drop shadow as before, a 34px logo and 800-weight wordmark. Three 600-weight items: Integrations, a Resources disclosure, About; the current section and an open disclosure carry the 2px orange bottom border. Resources is a native `<details>`: its chevron turns 180° on the settle ease and it opens a Paper panel (14px radius, 4px Paper Deep bottom edge, `0 24px 48px -20px` warm drop at 0.45, lands from 6px above over 0.22s) holding a two-column list of 700-weight titles over 0.86rem Ink Soft lines, hover washing Desk, and a GitHub link under a 2px low-alpha divider. Right side: a compact paper block button (`btn--paper btn--compact`, padding 9px 14px 10px) reading Sponsor with an Orange heart, then a compact orange Star block with the GitHub mark and a count chip (`star-count`: 14% ink wash, 6px radius, star icon, tabular numerals); the count is read at build and refreshed in the browser at most hourly. Under 900px the links and Sponsor give way to a 44px Paper menu block (3px Paper Deep edge) that opens the same Paper panel as a single column ending in a full-width Sponsor block; under 420px the Star block drops its word and keeps the count.

### Support band (pledge blocks)

Every page but 404 closes on a Desk Deep band before the footer: a heading and intro left, two pledge blocks right. A pledge is a large block link (14px radius, 5px bottom edge, padding 22px 26px 24px, `0 16px 30px -16px` warm drop at 0.5): an 84px stage with a 64px eyed cube, an 800-weight 1.35rem title over a 600-weight line at 80% ink, and a 26px arrow. Star is Orange with the live star count; Sponsor is Paper with a paper cube and a 26px Orange heart perched on its upper right. Hover lifts 3px, deepens the shadow, turns the cube to 8° and nudges the arrow 4px. Under 560px the stage shrinks to 64px and the cube to 50px.

### Page head

Inner pages open with `PageHead.astro`: a 1.5fr / 1fr grid aligned to the bottom. Left, a 900-weight H1 at `clamp(2.4rem, 5.6vw, 4.4rem)`, −0.035em, line-height 1, capped at 16ch; a lede in Ink Soft at `clamp(1.08rem, 1.5vw, 1.25rem)` capped at the 62ch measure; then the actions row (14px × 24px gaps, 30px above), usually one block button and one arrow link. Right, a cube trio standing on a slab that overhangs 4% each side: 76px, 132px and 58px blocks turned 36°, default and 14°; the middle one has open eyes, follows the pointer and bobs 8px over 4.6s, a sage block sleeps, others are inert. Tones default to paper, orange, wood and change per page; a page may replace the trio through the `scene` slot but keeps the slab. Under 860px the scene moves above the copy and the blocks shrink to 58 / 96 / 46px. Under reduced motion the bob stops.

### Connector shelf

The integrations catalog (`ConnectorBlock.astro`) shows each connector as a 58px cube carrying the vendor's brand mark on a paper sticker (66% of the face, 18% radius, Paper Deep inner edge; marks from Simple Icons and official sources in `data/logos.ts`, drawn glyphs where a connector has no brand) standing on a plank: a slab whose corners are squared, so neighbouring planks in an `auto-fill, minmax(230px, 1fr)` grid with no column gap butt into one continuous shelf per category (36px between rows, 52px between categories, 1.35rem category heading). The cube sinks 10px into the plank. Below it: an 800-weight name, a 0.95rem Ink Soft summary, and a 0.82rem 600-weight meta row (tools, events, self-hosted). Material is the test status: a painted orange cube was tested against the live service; a half-painted wood cube (`paint`) was tested against recorded vendor responses only, and says so in visually hidden text. A legend with a 30px example of each sits above the shelves. Hover lifts the cube 8px, turns it to 6° and underlines the name in orange. Category filters are small press blocks (9px radius, 3px Desk Deep edge, 60% Paper face; pressed turns Orange with an Orange Deep edge).

### Capabilities wall

The home page's signature: three columns of block tiles (orange, paper, sage, each headed by a matching chip) drifting vertically inside a 540px window that fades out over its top and bottom 14%. A tile is a 12px-radius block with a 4px `*-deep` edge, padding 14px 14px 16px, 700-weight text, a `0 10px 18px -12px` warm drop at 0.45, and a 22px cube of its tone (every fourth orange one has eyes). Columns drift linearly at 38s, 46s (reversed, offset 48px down) and 42s, through a duplicated track so the loop never jumps; hovering or focusing anywhere in the wall pauses all three. Under reduced motion the tracks stop, the duplicate disappears, the window opens to full height and the offset is removed. Under 560px tiles drop their cube and tighten to 10px 9px 12px.

### Docs sheet

Resource pages (`Doc.astro`) set their text on a sheet of paper resting on a shelf: a page head, then a 220px sticky resource nav beside the sheet. The nav is a Wood block (14px radius, 4px Wood Deep edge, 8px padding) of 600-weight links with a 45% Paper hover wash; the current page sits as a Paper slip with a small warm drop. The sheet (max 82ch) is Paper with a 6px top and 2px bottom radius, padding `clamp(24px, 4vw, 52px)`, an inset 3px Paper Deep bottom edge and a tight `0 14px 10px -12px` drop, inset 14px from a full slab it rests on. Inside: h2 at `clamp(1.6rem, 2.6vw, 2.1rem)`, bullets as tiny orange blocks with an Orange Deep edge, ordered markers in 800 Orange Base, inline code on Desk Deep, code blocks in Ink, tables divided by 2px low-alpha ink rules, and callouts as Desk blocks with a 3px Desk Deep edge. Under 860px the nav moves below the sheet as a two-column block.

### Command block

`Command.astro` wraps the Ink install line (`.install`, 10px radius, Paper monospace text, 0.875rem, wraps anywhere) with a copy button inside its right end: a 34px, 8px-radius square of 10% Paper (20% on hover) holding an 18px copy icon that turns into an Orange Top check after copying. The button stays hidden until script can copy, so without JavaScript the line is still selectable whole.

### Changelog rail

Releases hang from a vertical wood rail: a 6px Wood bar with a 2px Wood Deep inset edge and 3px radius running down a 60px gutter. Each release sits a cube on it (44px with open eyes for the latest, 30px inert for the rest), then an 800-weight tag link and date column (160px), then the 1.5rem title and a list bulleted with 7px orange squares. The latest also carries a small orange `Latest` chip. Under 760px the meta folds into one row above the body.

## Do's and Don'ts

### Do:

- **Do** build every interactive or status element as a block: tone face, `*-deep` bottom edge, 8–10px radius, ink text.
- **Do** show state through material: orange painted, half-painted, raw wood, paper, sage. Implemented, in progress, and planned must be distinguishable without reading.
- **Do** keep orange the only saturated color and sage the only cool one.
- **Do** rest blocks on wood shelves or trays with a blurred contact shadow when they sit on the desk.
- **Do** use one settle easing and land things once; give reduced-motion users a static pose.
- **Do** set headings in Rubik 800–900 with negative tracking and cap reading copy at 62ch.

### Don't:

- **Don't** use cards or bordered panels as page structure; sections are flat regions of the desk, alternating Desk and Desk Deep.
- **Don't** put a kicker or eyebrow above a heading.
- **Don't** use gradient text, orange headings, or a dark hero.
- **Don't** use zero-blur offset shadows or black/cool shadows; shadows are warm ink, blurred.
- **Don't** add a second typeface, light display weights, or uppercase tracking.
- **Don't** give eyes to a block that is not an agent, or open eyes to one that is sleeping.

<!-- console:start — the console (apps/web) register of the same world. Tokens prefixed `console-` in the frontmatter are normative here; everything above this line is the landing site and stays as written. -->

## Console

The product surface (`apps/web`), and the app kit generated from the same styles (`modules/kit/kit.css`). It is its own system: nothing above this line applies here except the cube and its paints, and nothing here applies to the site.

### Overview

**Creative North Star: "The Quiet Plane"**

The console is one flat plane, near-white by day and true black by night, split by hairlines. What sits still has no colour. Orange appears only where something is happening or someone is needed, so a glance at the page answers "who needs me?". Everything a person points at, presses or types in is drawn in ink. The painted cube is the only illustration, and it is the one saturated object on a quiet page.

**Key Characteristics:**

- One plane under the sidebar, top bar and page, with two steps only: Raised and Inset
- Orange is a signal, ink is the pointer; crimson means danger and yellow means caution
- Geist throughout with tabular figures; page titles are large and light
- Flat 36px controls, small radii, 1px lines, and shadows only on things that float
- One frame for every page, and one Settings area

### Colors

Neutral greys with no tint, one signal and three status colours. Light values are the `console-*` tokens; dark values are `console-*-dark`. Dark follows the system unless the person picks a theme (`data-theme`).

#### Primary

- **Signal Orange** (`orange`): the fill for unread counts, the checked switch, today's date, the now label and the "asks for you" tag. Text on it is `console-on-paint` in both themes.
- **Signal Line** (`console-accent-line`): dots, strokes and thin bars, such as the working and waiting dots, the unread mark, the now line and a task's progress.
- **Signal Text** (`console-accent-text`): words such as "Waiting for you" and "Working". **Signal Wash** (`console-accent-wash`): the ground under a request, an approval bar or a "Needs you" flag.

#### Secondary

- **Success** (`console-success`): finished work, saved and connected states, live dots. Always a mark or a word, never a large fill.
- **Crimson Danger** (`console-danger`, on `console-danger-wash`): errors, failures, over budget and destructive actions.
- **Yellow Warning** (`console-warn`): close to a limit (a budget from 80%), an uncertain result, an agent waiting for room, a medium finding.

#### Neutral

- **Plane** (`console-ground`): the body. `--sidebar` and `--surface` hold the same value on purpose.
- **Raised** (`console-raised`): what you type in or open: fields, the composer, cards, tables, menus, dialogs.
- **Inset** (`console-inset`): what is selected or set back: the current row, chips, notices, icon wells, segmented trays, code.
- **Ink** (`console-ink`), **Ink Soft** (`console-ink-soft`), **Ink Faint** (`console-ink-faint`): text; secondary text and rows at rest; captions, hints, times and icons. Faint is the lightest text allowed (5.3:1 on the light plane, 5.7:1 on the dark one).
- **Line** (`console-line`): every divider and card edge. **Line Strong** (`console-line-strong`): button and composer edges, hovered cards. **Line Control** (`console-line-control`): field edges and link underlines, which must be seen to be used.
- **Hover** (`console-hover`) and **Current** (`console-current`): ink washes for the row under the pointer and the pressed tab.

#### Named Rules

**The Signal Rule.** Orange means one of five things: an agent is working, something is unread or new, someone is waiting for you, a switch is on, or this is today or now. It is never a button, a focus ring, a selection or a decoration.

**The Ink Points Rule.** The primary button, the focus outline (2px, offset 2px), the focused field edge, text selection, checkboxes and the selected table row's 2px bar are ink. Current rows are Inset with a hairline and ink text.

**The Three Alarms Rule.** Danger is crimson and warning is yellow because both must be told apart from the signal at a glance. Orange says "look here"; it does not say that anything is wrong.

**The One Plane Rule.** Do not tint a region to separate it. Use a hairline or space. Raised and Inset are the only steps.

A few uses of orange in the build fall outside the signal: links inside messages, mentions, drop targets, the update hint, tick marks in menus, the team manager mark and one-time secrets. They are exceptions, not patterns to copy.

### Typography

**Display / Body Font:** Geist (with system-ui, sans-serif), self-hosted, `ss01` on
**Mono Font:** Geist Mono (with ui-monospace, SF Mono, Menlo, Consolas), only for ids, addresses, commands and code. The kit ships Geist alone, so an app's code uses the system monospace.

**Character:** One plain face. Rank comes from size and from ink against grey, not from heavy weight. Figures are tabular everywhere, set once on the body, so times, counts and money line up.

#### Hierarchy

Fixed rem steps, `--t-xs` to `--t-3xl`: 0.75, 0.8125, 0.875, 0.9375, 1.0625, 1.25 and 2rem. Weights: 300 titles, 400 reading, 500 headings, labels and buttons, 600 names, key figures and unread rows.

- **Title** (`console-title`, 300, 2rem, 1.15, -0.04em): the page's name, or Home's sentence. 1.625rem under 640px (`console-title-phone`).
- **H1** (`console-h1`, 500, 1.25rem): dialog heads and the profile name. Agent and room heads use `console-h2`.
- **H2** (`console-h2`, 500, 1.0625rem) and **H3** (`console-h3`, 500, 0.9375rem): sections and groups.
- **Message** (`console-message`, 400, 0.9375rem, 1.46): messages and the composer, up to 78ch.
- **Body** (`console-body`, 400, 0.875rem, 1.5): rows, fields and menus. Page leads stop at 72ch, forms at 62ch.
- **Label** (`console-label`, 500, 0.8125rem): buttons, tabs, field labels, table text, breadcrumb.
- **Micro** (`console-micro`, 500, 0.75rem): chips, hints, times, menu groups.
- **Column head** (`console-column`, 500, 0.6875rem, 0.08em, uppercase): table heads, and nothing else.

#### Named Rules

**The Light Title Rule.** Each page has one light title with its actions on the same line. Nothing sits above it but the breadcrumb.

**The Sixteen Pixel Rule.** On touch screens every field is set at 1rem, because iOS zooms the page into smaller ones.

### Layout

One frame holds every page: a sidebar, a top bar and a full-width page.

- **Sidebar** (240px, `console-sidebar-w`): the brand cube, the places (Home, Activity, Tasks, Calendar, Meetings), the library (Apps, Files, Skills, Knowledge base), then Favorites, Agents, Rooms and Teams. Settings is pinned at the foot, with Broadcast and Watchdog for administrators.
- **Rail** (64px, `console-rail-w`): the folded sidebar, by choice (`⌘\`). A window of 1100px or less starts folded, and the same button opens it. It shows icons and cubes; an ink tip names the row under the pointer.
- **Top bar** (52px, `console-topbar-h`): fold button and breadcrumb, search with `⌘K` in the middle (up to 360px), New and the account menu on the right.
- **Page:** 32px side padding (`console-page-pad`). Agent and room heads are 56px, with a 400px panel on the right (360px under 1100px).
- **Settings:** a 216px menu beside the page, grouped as You, Access, Agents and System. Each role sees only the pages it can use.

**Home** opens with a sentence that says what needs a person. Agents follow in one fixed order: waiting for you, working, then the rest as they came. The side column (300 to 360px) starts with **Now**, the open work, then spend and platform facts. Now scrolls within 304px so spend stays in the first view. When Home's body is under 860px wide the columns become three tabs: Agents, Work and Spend.

**Phones (820px and under):** the sidebar and top bar go away. A 58px bottom bar (`console-bottombar-h`, plus the safe area) holds Home, Tasks, Activity, Calendar and You. Home's Browse button opens the sidebar as a full page, with New at its head and the account at its foot. Settings becomes a **Settings** picker above the page, and the agent panel covers the conversation. Page padding is 16px from 640px down. On touch screens, buttons, rows and tabs are 44px tall.

Rhythm: 1px between rows, 8 to 12px between controls and cards, 20px between form fields, 32 to 40px between page sections.

### Elevation & Depth

Flat. Depth is a hairline, then Raised or Inset. Buttons, cards, rows, tables and the composer have no drop shadow and do not move on hover; a hover changes the edge or the ground.

#### Shadow Vocabulary

- **Hairline** (`inset 0 0 0 1px var(--line)`, or a 1px border): the edge of everything at rest.
- **Float** (`--float: 0 0 0 1px var(--line-strong), 0 16px 40px -16px rgb(var(--shadow) / 0.4)`): things that leave the plane: menus and pickers, dialogs and sheets, the calendar card, the agent hover card, the desktop preview, toasts, meeting notices and the "latest" button over a transcript. The message tools carry a smaller one.
- **Backdrop** (`rgb(0 0 0 / 0.5)`, `blur(2px)`): behind a dialog.

#### Named Rules

**The True Float Rule.** A shadow means the thing is over the page and will go away. If it stays in the layout, it gets a line. An open menu always stays on the page: it opens upwards when there is no room below, so nothing that holds one may clip its content.

### Shapes

Small, even radii: 5px chips and `kbd` (`console-xs`), 8px tabs and menu items (`console-sm`), 10px buttons, fields and rows (`console-md`), 12px the composer, menus and requests (`console-lg`), 14px cards, tables and dialogs (`console-xl`). Meter tracks and the unread mark are 2px (`console-track`). Pills (`999px`) are for the switch and round counts; circles are for dots and people. A person is round in the frame and lists, and a 10px square beside a message, next to the agent's cube. Lines are 1px. The cube keeps square corners.

### Components

#### Buttons

- **Default (`console-button`):** 36px, 10px radius, 0 14px padding, no fill, a Line Strong edge that darkens to Line Control on hover; 16px icon at stroke 1.75
- **Primary (`console-button-primary`):** ink fill with plane-coloured text, one per surface (Send, Save, Create)
- **Danger (`console-button-danger`):** crimson text on Danger Wash, no edge
- **Ghost (`console-button-ghost`):** text or icon only, a Hover wash under the pointer
- **Small (`console-button-sm`):** 30px, 0 10px. Icon buttons are square at either height.
- **States:** 160ms (`--quick`) on the settle ease (`cubic-bezier(0.22, 1, 0.36, 1)`); disabled is 45% opacity. Nothing lifts or sinks.
- **Links:** ink with a 1px Line Control underline that turns to full ink on hover.

#### Fields, switches and chips

- **Field (`console-input`):** Raised, a 1px Line Control edge, 36px, 10px radius, 6px 12px. On focus the edge turns to ink, with no halo.
- **Composer (`console-composer`):** a Raised 12px box with a Line Strong edge around a borderless text area; the note is on the left of its bar and Send on the right.
- **Switch (`console-switch`):** 36 × 22px, Inset when off, orange when on (`console-switch-on`).
- **Chip (`console-chip`):** Inset with a hairline and Ink Soft text. Tones: orange fill, success at 14%, danger wash.
- **Notice (`console-notice`):** Inset with a hairline, 9px 12px; danger and signal versions use their wash.

#### Navigation

- **Row (`console-sidebar-row`):** 32px, 10px radius, 17px icon at stroke 1.6 or the agent's 24px cube, Ink Soft text. Hover adds a wash. The current row (`console-sidebar-row-current`) is Inset with a hairline. What an agent is doing shows beside its name only while it works.
- **Unread mark:** the name turns ink at 600, with a 4 × 14px orange bar at the sidebar's edge for agents and rooms. Activity, Tasks and Watchdog show an orange count (`console-badge`, 18px); Broadcast shows an 8px dot.
- **Tabs (`console-tab`):** plain labels; the current one has the Current wash and a hairline. **Segmented** controls sit in an Inset tray with a Raised current item.
- **Menus and palette:** Raised, 12px, Float, 6px padding, items at 7px 10px with a Hover wash. They enter over 120ms. The palette's selected hit is Inset.
- **Bottom bar (`console-bottombar`):** 21px icons over micro labels in Ink Faint; the current item is ink.

#### Cards, tables and lists

- **Agent card (`console-card`):** Raised, 14px radius, a hairline, 14px 16px: a 48px cube, name, what it is doing, then budget and open work. A card that is waiting or working has an orange edge at 55% and orange words. No other card is tinted.
- **Table (`console-table`):** one Raised panel; rows are split by lines, cells are 12px 16px, numbers align right.
- **Entry:** a 56px row with a 32px Inset icon well, a name over a faint detail, and its meta on the right.
- **Meter:** a 3px track, Ink Soft by default, yellow near the limit, crimson over it. Charts are ink at 34%, and the bar being read is full ink.

#### Messages and work

An exchange is a 36px avatar column beside the name (600), a faint time and the text. Work steps are quiet one-line rows with a 22px round mark on a 1px rule; the mark turns orange while the step runs, then green or crimson. A request that waits for a person is a Raised or washed block with an orange edge at about 30%. Terminals and live screens stay dark in both themes.

#### Dialogs

Raised, 14px radius, Float, up to 520px wide, 20px 24px 24px padding, a 1.25rem head, actions on the right.

#### Status dots

7px circles. **Working:** orange, pulsing over 1.6s. **Waiting:** orange, still. **Idle:** filled Ink Faint, hidden in the sidebar. **Sleeping:** a faint ring, no fill. **Dreaming:** Plum. **Waiting for room:** yellow. **Failed:** crimson. **Retired:** Wood Deep. The meaning is also given in words or in the dot's title.

#### Cube (signature)

The site's block with eyes, at 24px in rows, 36px in messages, 48px on cards, and larger on an agent's own page. Twelve paints (`orange`, `sage`, `paper`, `wood`, `sky`, `rose`, `lemon`, `plum`, `coral`, `mint`, `ocean`, `charcoal`) or a picked colour, eight eye shapes and nine accessories. On dark paint the eyes and accessories turn to paper. The paint is who the agent is, so an orange cube is not a signal. The mood comes from activity and is never stored:

- **Idle:** open eyes, a blink every 5.4s, a slow glance
- **Working:** the body nods and the eyes look down
- **Desktop:** a cool screen glow on its face
- **Waiting:** larger eyes, looking up
- **Dreaming:** the body drifts, with half-closed eyes
- **Sleeping:** closed eyes and three rising z's
- **Stopped:** closed eyes and faded paint
- **Retired:** bare wood, no eyes

The brand cube in the sidebar follows the pointer, works while any agent works, and looks up when something needs you. Under reduced motion every cube holds still and the first z stays visible.

### Do's and Don'ts

#### Do:

- **Do** keep orange for the five signals, and pair it with a word, a count or a position.
- **Do** put waiting first, working second and the rest last wherever agents are listed by urgency.
- **Do** separate regions with a hairline or space, and use Raised and Inset only for what they mean.
- **Do** build a new page from the shared frame: one light title, its actions beside it, content at full width.
- **Do** put anything configurable in Settings, in one of its four groups.
- **Do** show an agent as its cube and a person as their picture or initial.
- **Do** check both themes, a 390px phone and reduced motion.

#### Don't:

- **Don't** use orange for a button, a link in the frame, focus, selection, an error or a warning.
- **Don't** put a shadow or a hover lift on something that stays in the page.
- **Don't** bring in the site's desk, wood, block buttons, warm grounds or Rubik.
- **Don't** add an illustration, a second accent or a tinted panel; the cube is the picture.
- **Don't** set prose, labels or figures in Geist Mono; tabular Geist already lines up.
- **Don't** put a kicker above a title or use uppercase outside table heads.
