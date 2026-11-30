<!-- impeccable:design-map -->
Map: native-ui/crates/exo-kit/src/tokens.rs
Map: native-ui/crates/exo-kit/src/material.rs
Map: native-ui/crates/exo-kit/src/gallery.rs
Map: native-ui/crates/exo-kit/assets/fonts
Full: .impeccable/design-full.md (read a section when you need its detail)

Look: Stage. The art is the stage; Exo's own UI is quiet, white and typographic on top of it.
Fonts: Katagami Sans and Katagami Mono.
Page background: Void `#070707` (`BG` in `native-ui/crates/exo-kit/src/tokens.rs`).
Tokens: `native-ui/crates/exo-kit/src/tokens.rs`. Materials: `native-ui/crates/exo-kit/src/material.rs` (`material(node, Material, Ground)`).
The native palette is neutral monochrome; game art supplies colour. No outlined boxes; group with space, section labels and hairline rows. One white primary per view; everything else is a filled quiet control.
Blur only where something is behind it: Smoke on what floats, on-art glass for controls over art, the bar capsules over art, the scroll header. Never glass on plain black.
