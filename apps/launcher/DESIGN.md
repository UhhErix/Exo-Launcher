<!-- impeccable:design-map -->
Map: native-ui/crates/exo-kit/src/tokens.rs
Map: native-ui/crates/exo-kit/src/material.rs
Map: native-ui/crates/exo-kit/src/sheet.rs
Map: native-ui/crates/exo-kit/src/gallery.rs
Map: native-ui/crates/exo-kit/assets/fonts
Full: .impeccable/design-full.md

Look: Stage. The art is the stage; Exo's own UI is quiet, white, typographic. Neutral monochrome palette; game art supplies colour. No outlined boxes: space, section labels, hairline rows. One white primary per view; the rest filled quiet controls.
Fonts: Katagami Sans and Mono.
Page: Void `#070707` (`BG`).
One shell: same Bar, page gutter (`page_x`: 24/32/48 at 1280/1920/2560), sheet (`sheet.rs`) and rows in every room.
Tokens: `native-ui/crates/exo-kit/src/tokens.rs`. Materials: `native-ui/crates/exo-kit/src/material.rs` (`material(node, surface, Ground)`).
Blur only where something is behind it: Smoke for what floats, on-art glass over art, the bar capsules, the scroll header. Never glass on plain black.
