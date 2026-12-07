use crate::components::modal_card_transition;
use crate::material::{Ground, Material, material};
use crate::scrollbar::ExoScrollBar;
use crate::tokens::{
    BG, MOTION_IN, MOTION_OUT, SETTINGS_COLUMN_MAX_W, SETTINGS_CONTENT_PAD_END,
    SETTINGS_CONTENT_PAD_X, SETTINGS_HEAD_H, SETTINGS_SHEET_BOTTOM, SETTINGS_SHEET_COMPACT_W,
    SETTINGS_SHEET_GROWTH, SETTINGS_SHEET_H_MAX, SETTINGS_SHEET_SIDE, SETTINGS_SHEET_SIDE_COMPACT,
    SETTINGS_SHEET_TOP, SETTINGS_SHEET_W, SETTINGS_SHEET_W_MAX, SETTINGS_SIDEBAR_GAP,
    SETTINGS_SIDEBAR_PAD_BOTTOM, SETTINGS_SIDEBAR_PAD_LEFT, SETTINGS_SIDEBAR_PAD_RIGHT,
    SETTINGS_SIDEBAR_PAD_TOP, SETTINGS_SIDEBAR_W, TOP_BAR_H, scaled, scrim_fill, type_page_title,
};
use rune::{Cursor, El, ScrollFade, ScrollSpec, SpringPair, Transition, col, el, row, text};
use std::rc::Rc;

pub fn settings_sheet_size(window_w: f32, window_h: f32) -> (f32, f32) {
    let side = scaled(if window_w < scaled(SETTINGS_SHEET_COMPACT_W) {
        SETTINGS_SHEET_SIDE_COMPACT
    } else {
        SETTINGS_SHEET_SIDE
    });
    let top = scaled(SETTINGS_SHEET_TOP);
    let bottom = scaled(SETTINGS_SHEET_BOTTOM);
    let want_w = if window_w.is_finite() && window_w > 0.0 {
        (window_w * SETTINGS_SHEET_GROWTH)
            .clamp(scaled(SETTINGS_SHEET_W), scaled(SETTINGS_SHEET_W_MAX))
    } else {
        scaled(SETTINGS_SHEET_W_MAX)
    };
    let want_h = scaled(SETTINGS_SHEET_H_MAX);
    let room_w = if window_w.is_finite() && window_w > 0.0 {
        (window_w - 2.0 * side).max(0.0)
    } else {
        want_w
    };
    let room_h = if window_h.is_finite() && window_h > 0.0 {
        (window_h - top - bottom).max(0.0)
    } else {
        want_h
    };
    (want_w.min(room_w).max(1.0), want_h.min(room_h).max(1.0))
}

pub struct SettingsPage {
    pub key: String,
    pub title: String,
    pub action: Option<El>,
    pub body: El,
}

pub struct SettingsSheetPad {
    pub sidebar_w: f32,
    pub sidebar_pad_left: f32,
    pub sidebar_pad_right: f32,
    pub sidebar_pad_top: f32,
    pub sidebar_pad_bottom: f32,
    pub sidebar_gap: f32,
    pub column_max_w: f32,
    pub head_h: f32,
    pub head_pad_x: f32,
    pub head_pad_end: f32,
    pub body_pad_x: f32,
    pub body_pad_end: f32,
    pub body_pad_top: f32,
    pub body_pad_bottom: f32,
    pub centered: bool,
    pub divider_below_head: bool,
}

impl Default for SettingsSheetPad {
    fn default() -> Self {
        Self {
            sidebar_w: SETTINGS_SIDEBAR_W,
            sidebar_pad_left: SETTINGS_SIDEBAR_PAD_LEFT,
            sidebar_pad_right: SETTINGS_SIDEBAR_PAD_RIGHT,
            sidebar_pad_top: SETTINGS_SIDEBAR_PAD_TOP,
            sidebar_pad_bottom: SETTINGS_SIDEBAR_PAD_BOTTOM,
            sidebar_gap: SETTINGS_SIDEBAR_GAP,
            column_max_w: SETTINGS_COLUMN_MAX_W,
            head_h: SETTINGS_HEAD_H,
            head_pad_x: SETTINGS_CONTENT_PAD_X,
            head_pad_end: SETTINGS_CONTENT_PAD_END,
            body_pad_x: SETTINGS_CONTENT_PAD_X,
            body_pad_end: SETTINGS_CONTENT_PAD_END,
            body_pad_top: 16.0,
            body_pad_bottom: 30.0,
            centered: false,
            divider_below_head: false,
        }
    }
}

pub struct SettingsSheet<S: 'static> {
    pub prefix: &'static str,
    pub key: String,
    pub label: &'static str,
    pub size: (f32, f32),
    pub head: El,
    pub search: El,
    pub nav: El,
    pub compact_nav: Option<El>,
    pub foot: Option<El>,
    pub page: SettingsPage,
    pub close: El,
    pub pad: SettingsSheetPad,
    pub on_scrim: Rc<dyn Fn(&mut S)>,
    pub on_escape: Rc<dyn Fn(&mut S)>,
}

pub fn settings_sheet_is_compact(width: f32) -> bool {
    width < scaled(SETTINGS_SHEET_COMPACT_W)
}

fn sidebar<S: 'static>(prefix: &'static str, spec: &SettingsSheet<S>) -> El {
    col()
        .key(format!("{prefix}-sidebar"))
        .w(scaled(spec.pad.sidebar_w))
        .h_full()
        .min_h(0.0)
        .pt(spec.pad.sidebar_pad_top)
        .pb(spec.pad.sidebar_pad_bottom)
        .pl(spec.pad.sidebar_pad_left)
        .pr(spec.pad.sidebar_pad_right)
        .gap(spec.pad.sidebar_gap)
        .child(spec.head.clone())
        .child(spec.search.clone())
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .justify_between()
                .child(spec.nav.clone())
                .children(spec.foot.clone()),
        )
}

fn pane<S: 'static>(prefix: &'static str, spec: &SettingsSheet<S>, compact: bool) -> El {
    let header = row()
        .key(format!("{prefix}-page-title"))
        .w_full()
        .h(scaled(spec.pad.head_h))
        .pl(spec.pad.head_pad_x)
        .pr(spec.pad.head_pad_end)
        .gap(12.0)
        .center_y()
        .child(
            el().key(format!("{prefix}-page-title-{}", spec.page.key))
                .grow(1.0)
                .min_w(0.0)
                .transition(Transition::opacity().springs(SpringPair::new(MOTION_IN, MOTION_OUT)))
                .child(
                    text(spec.page.title.clone())
                        .key(format!("{prefix}-page-title-text"))
                        .font(type_page_title())
                        .color(crate::tokens::FG)
                        .truncate(),
                ),
        )
        .children(spec.page.action.clone())
        .child(spec.close.clone());
    let column = col()
        .key(format!("{prefix}-column"))
        .w_full()
        .max_w(scaled(spec.pad.column_max_w))
        .child(spec.page.body.clone());
    let column = if compact {
        col()
            .w_full()
            .gap(16.0)
            .child(spec.search.clone())
            .children(spec.compact_nav.clone())
            .child(column)
    } else {
        column
    };
    let content = if spec.pad.centered {
        row().w_full().justify_center().child(column)
    } else {
        col().w_full().child(column)
    };
    let scroll = col()
        .key(format!("{prefix}-scroll"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(16.0).with_end(ScrollFade::strength(28.0)))
        .child(
            col()
                .w_full()
                .pl(spec.pad.body_pad_x)
                .pr(spec.pad.body_pad_end)
                .pt(spec.pad.body_pad_top)
                .pb(spec.pad.body_pad_bottom)
                .child(content),
        )
        .exo_scroll_bar();
    col()
        .key(format!("{prefix}-pane"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(
            el().w_full()
                .pt(if compact {
                    16.0
                } else {
                    spec.pad.sidebar_pad_top
                })
                .child(header),
        )
        .children(
            spec.pad
                .divider_below_head
                .then(|| el().w_full().h(1.0).fill(crate::tokens::hairline())),
        )
        .child(
            col()
                .key(format!("{prefix}-pane-{}", spec.page.key))
                .transition(
                    Transition::offset(0.0, 10.0)
                        .combined(Transition::opacity())
                        .springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
                )
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(scroll),
        )
}

pub fn settings_sheet<S: 'static>(spec: SettingsSheet<S>) -> El {
    let prefix = spec.prefix;
    let (w, h) = spec.size;
    let compact = spec.compact_nav.is_some() && settings_sheet_is_compact(w);
    let body = row()
        .key(spec.key.clone())
        .role("dialog")
        .label(spec.label)
        .w(w)
        .h(h)
        .items_start()
        .transition(modal_card_transition())
        .hit()
        .on_press(|_: &mut S| {})
        .cursor(Cursor::Default)
        .children((!compact).then(|| sidebar(prefix, &spec)))
        .child(pane(prefix, &spec, compact));
    let on_scrim = spec.on_scrim.clone();
    let on_escape = spec.on_escape.clone();
    el().key(format!("{prefix}-layer"))
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .pt(SETTINGS_SHEET_TOP - TOP_BAR_H)
        .pb(SETTINGS_SHEET_BOTTOM)
        .center()
        .modal(false, move |s: &mut S| on_escape(s))
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill())
        .child(
            el().key(format!("{prefix}-scrim"))
                .a11y_hidden()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.01))
                .hit()
                .on_press(move |s: &mut S| on_scrim(s)),
        )
        .child(material(body, Material::Raised, Ground::Void))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_grows_with_the_window_and_stops_at_its_comfortable_max() {
        let small = settings_sheet_size(1280.0, 800.0);
        assert!((small.0 - SETTINGS_SHEET_W).abs() <= 0.5, "{small:?}");
        assert!(
            (small.1 - (800.0 - SETTINGS_SHEET_TOP - SETTINGS_SHEET_BOTTOM)).abs() <= 0.5,
            "{small:?}"
        );
        let big = settings_sheet_size(2560.0, 1440.0);
        assert!(
            (big.0 - SETTINGS_SHEET_W_MAX).abs() <= 0.5
                && (big.1 - SETTINGS_SHEET_H_MAX).abs() <= 0.5,
            "{big:?}"
        );
        let mut last = 0.0;
        for w in (640..=3840).step_by(80) {
            let (width, _) = settings_sheet_size(w as f32, 1440.0);
            assert!(width + 0.5 >= last, "the sheet narrows at {w}");
            assert!(width <= SETTINGS_SHEET_W_MAX + 0.5, "width {width} at {w}");
            last = width;
        }
    }

    #[test]
    fn sheet_fits_the_smallest_window_and_breaks_to_compact() {
        let (w, h) = settings_sheet_size(640.0, 400.0);
        assert!(w <= 640.0 - 2.0 * SETTINGS_SHEET_SIDE_COMPACT + 0.5, "{w}");
        assert!(
            h <= 400.0 - SETTINGS_SHEET_TOP - SETTINGS_SHEET_BOTTOM + 0.5,
            "{h}"
        );
        assert!(w >= 320.0, "the smallest sheet keeps a usable pane: {w}");
        assert!(settings_sheet_is_compact(w));
        assert!(!settings_sheet_is_compact(
            settings_sheet_size(1280.0, 800.0).0
        ));
    }
}
