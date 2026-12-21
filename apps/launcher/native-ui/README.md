# Native UI

From `apps/launcher/native-ui`:

```powershell
cargo test --workspace --locked
```

## Rune for this checkout

Both Rune dependencies in `Cargo.toml` point at one commit of the Exo fork: `UhhErix/rune` branch `exo-sync-1218`, `32d7595d3`. It is upstream Rune `dev` at `1a39fbcf4` plus Exo's own commits: letter spacing, modal scrims and live nodes (`El::modal_live`), fractional surface anchors, external layers under the UI, caption-button styling, held windows and stable compositors, plus fixes from review. Exo Browser and Exo Cinema pin the same commit. Cargo fetches it like any Git dependency; `git log 1a39fbcf4..32d7595d3` in a Rune checkout lists the Exo commits.

Apps may build Rune with `default-features = false`; `exo-kit` asks for the Rune features it needs itself (PNG decoding, the WGSL compiler for its glass shader, backdrop blur and native surfaces), so the kit draws the same in every app.

### What to keep when updating Rune

These are selected checks for the next upgrade. Launcher also uses modal scrims, fractional anchors, held windows and DirectComposition web layers. The following three APIs still need the fork as of [Rune `959f2f0f0`](https://github.com/anomalyco/rune/commit/959f2f0f07448ce17909e0764108e4d03262babb). Keep these behaviors when evaluating an upstream equivalent:

| API | Behavior to preserve | Where to check |
| --- | --- | --- |
| `Titlebar::caption_style` | Native caption hit areas and glyphs follow UI zoom. Preserve the maximize/restore cross-fade. | `exo-kit/src/components.rs`; Rune `a56d96d25` and `4b74a7943` |
| `EffectCompositor::stable_when_unchanged` | Idle glass can skip presentation. A new image at the same texture coordinates, an animation or an explicit redraw must still update the surface. | `exo-kit/src/glass/compositor.rs`; Rune `shared_compositor_tests/stable.rs`. Separate this part of `7f2f3e986` from held windows. |
| `El::modal_live` | Named controls accept pointer input through a menu. Dismiss eligible menus inside out before activation. Keep keys, focus and accessibility inside the modal, including nested menus and portals. | `exo-kit/src/menu.rs`, `exo-ui/src/palette.rs`; Rune `modal_live_tests.rs` and the follow-up fixes through `04d41caf9` |

