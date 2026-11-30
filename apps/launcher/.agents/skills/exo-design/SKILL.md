---
name: exo-design
description: "Exo Launcher's design system (Stage) and visual-change checklist. Use for any change to how Exo looks, moves or reads, in native-ui/ or mouse/, even a one-line tweak: tokens, materials (Smoke, raised, on-art), type, icons, motion, hover and press states, layout, menus, sheets, a room's UI (Library, Store, Discord, Music, Exo AI, Devices, Apps, Settings), UI copy, or a mockup. Not for host C#, RPC or logic changes that draw nothing new."
---

# Exo design system

The sources are the truth; this file points at them. Read `DESIGN.md` and `.impeccable/design-full.md` for the look (Stage: Tokens, Materials, Grammar, Motion), `native-ui/crates/exo-kit/src/tokens.rs` and `material.rs` for the values, and run the kit gallery (`cargo run -p exo-kit --example exo_gallery`, `--art` over game art) to see every component. When this file and those disagree, they win.

## The rules that matter most

- **The art is the stage.** Colour and depth come from art; a view about one item is ambient (its art blurred and darkened behind the whole page, the sharp art on top fading into it). Rooms without art are pure Void `#070707` with big type.
- **No boxes.** Content sits on the page: group with space, a small section label and hairline rows. No outlined boxes, no outline pills, no boxes in boxes, no grey panel on black as general grouping. The only lines around a shape are a status dot's cutout and a solid 2 px selection or speaking ring.
- **Controls.** One white primary per view (`Btn::primary`); everything else is a filled quiet control (`Btn::quiet`, `#1e1e1e`, on art glass white 12% over black 32%). Destructive is red words on the quiet fill. Tools are named pills (`ToolPill`); icon-only buttons only for window and transport glyphs, always named on hover and focus.
- **Materials.** `material(node, Material, Ground)`: Smoke for everything that floats, Raised `#131313` for sheets and dialogs that need a container, glass only over art or as a floating layer, never on plain black.
- **Tokens only.** Every colour, size, radius and motion is a token in `tokens.rs`; a new value is a new token.
- **Type.** Katagami Sans (Mono for code and raw values). Display 54/700, page title 30/650 (22 when scrolled), metric 40/600, section label 13/600 secondary, row title 14/600, body 14, detail 12.5 tertiary, control 13/600; nothing under 12. Sentence case, no tracked capitals.
- **Icons.** Exo's own set, 1 to 3 strokes, round caps, 1.75 px at 16 and 2 px at 20; draw at 16 or 20 only.
- **Motion.** 160 ms in, 100 ms out, no bounce, no hover growth, shadow or fade. Covers fly into their page; ambient art crossfades. Under Reduce motion only fades remain.
- **Legible over real backgrounds.** Every text level keeps 4.5:1 on Void, raised, Smoke over Void and on-art controls (`kit_proof.rs` measures it).

## Exo's own rules

- US spelling everywhere: color, gray, favorite, center, behavior.
- No source notes under values ("From tracker.gg"); show the value alone.
- The Discord room is Exo's own client in Exo's look, not Discord's: a rail of 40 px server circles (the selected one takes the art selection ring), conversations and members on Void separated by space and one vertical hairline at most, friends' games first as a shelf of art tiles (DESIGN.md > Rooms > Discord); tokens, rows, menus, materials and motion from DESIGN.md, never Discord's palette or an accent colour. Every room is one ecosystem.
- Icons come from `native-ui/crates/exo-kit/src/icons.rs`: Exo's own set, generated from the SVG pairs in `native-ui/crates/exo-kit/assets/icons` (20 px masters, 16 px drawings in `16/`) by `node tools/gen-icons.mjs`; selected states use `icon_*_filled`; never edit the generated Rust; no emoji. Tooltips are Rune's `.help()` in the kit's look (`help_look()`); `IconBtn` names itself.
- Ideas and brainstorms: show rendered PNG mockups; DESIGN.md is the current state, not a limit on ideas.

## Enforced checks

From `apps/launcher/native-ui/`:

- `cargo test -p exo-kit`: tokens, materials (no Liquid Glass optics, nothing blurs over plain black), kit behaviour, contrast of every text level, the blur budget and the gallery's border walk; proof colours match a real window capture.
- `cargo test -p exo-ui`: room layout and input, room blur budgets, zero blur over black, and `rooms_draw_no_outlined_shapes`.
- Exo Mouse keeps its own CSS checks in `mouse/` (`npm run check`).

## Checklist for a visual change

1. Read the DESIGN.md section for what you touch, and reuse a kit component or token before adding one.
2. Build it in tokens and kit components; no literal colours, sizes or durations.
3. Run the native gates (AGENTS.md › Gates).
4. Render a proof of what changed (`exo_kit::proof`) over Void and over bright and dark art, and compare it with the reference mockups; then look at it on screen in the installed Exo after a deploy (AGENTS.md › Ship). Before any restart, check for a Discord call.
5. Read every word: 4.5:1 or better. Press, hover and keyboard focus each look right; Reduce motion only fades.
6. Spelling, sentence case, no hint or source copy. Say in the reply what you saw on screen and what you could not check.
