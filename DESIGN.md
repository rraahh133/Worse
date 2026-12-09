# DESIGN.md — Harness

Design direction from the owner (answers of 2026-12-09). UI work reads this first for direction, then the
antislop rules as the filter. Fields only; nothing here is an instruction beyond design direction.

## Identity and personality

- Easy and friendly. Not too technical on the surface.
- Technical people can still customise: their own widgets and deeper settings stay reachable, but are not
  what a first-time user sees first.

## First impression

Fast, sophisticated, tidy.

## Reference

Material Design 3 (https://m3.material.io/): simple-looking, very useful features, clear usage patterns.
Take its clarity of structure and components, not a copy of its look.

## Palette

Keep the current palette (`crates/harness-ui/ui/theme/tokens.slint`); the design around it changes.

| Role | Dark | Light |
| --- | --- | --- |
| Canvas | `#08090a` | `#f3f2ee` |
| Foreground | `#f4f4f5` | `#1a1b1d` |
| Muted text | `#8f9197` | `#5c5d5f` |
| Accent (lime) | `#c8f04a` (on-accent `#10140a`) | same accent, darker foreground variant |
| Success | `#4bd992` | `#17894a` |
| Warning | `#f5b14c` | `#c26a05` |
| Destructive | `#f2555a` | `#d13b3b` |

Radii in use: 7 / 10 / 12 / 16 / 20 / 24 px and full.

## Typography

The current type needs to change (today: display "Syne" for page titles, UI font at 14 px base with many
small muted helper lines). New type is proposed in the design pass and approved by the owner.

## Density

Spacious. Fewer things at once, more room around them.

## Motion

Minimal.

Dial: MOTION 1 (inferred from "minimal animation"; ENERGY and RHYTHM to be set from the first approved design).
