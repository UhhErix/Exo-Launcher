use crate::state::AppState;
use exo_kit::{
    BG, ExoGlass, FG, GAP, PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL,
    RADIUS_PILL, RADIUS_SHEET, RADIUS_SMALL, SETTINGS_COLUMN_MAX_W, SETTINGS_CONTENT_PAD_X,
    SETTINGS_ROW_MIN_H, SETTINGS_ROW_PAD_X, SETTINGS_ROW_PAD_Y, SETTINGS_SHEET_H, SETTINGS_SHEET_W,
    SETTINGS_SIDEBAR_W, SETTINGS_SLIDER_W, SPRING_QUICK, SPRING_SMOOTH, SPRING_SNAPPY,
    TITLEBAR_HEIGHT, TRANSPARENT, apply_glass, bad, card_border, fg_faint, fg_muted,
    glass_rim_bottom, glass_rim_top, glass_still_control_fill, hairline, hover_fill, icon_close,
    icon_search, modal_card_transition, pressed_fill, scaled, scrim_fill, selected_fill,
    slider_range, surface_card, switch_pill_keyed, text_scale, type_body, type_control, type_page,
    type_section, type_small, type_title,
};
use rune::{
    Color, Cursor, El, ScrollFade, ScrollSpec, SpringPair, TextEdit, Transition, col, el, row,
    text, text_input,
};
use std::rc::Rc;

const SIDEBAR_PAD_X: f32 = 12.0;
const SIDEBAR_PAD_Y: f32 = 14.0;
const SIDEBAR_GAP: f32 = 12.0;
const HEADER_H: f32 = 34.0;
const HEADER_BTN: f32 = 30.0;
const NAV_ITEM_H: f32 = 36.0;
const NAV_ICON: f32 = 15.0;
const TITLE_H: f32 = 40.0;
const CONTENT_PT: f32 = SIDEBAR_PAD_Y + (HEADER_H - TITLE_H) * 0.5;
const CLOSE_PR: f32 = CONTENT_PT + (TITLE_H - HEADER_BTN) * 0.5;
const BODY_PT: f32 = 16.0;
const BODY_PB: f32 = 48.0;
const FADE_TOP: f32 = 16.0;
const FADE_BOTTOM: f32 = 28.0;
const HEAD_H: f32 = 28.0;
const HEAD_GAP: f32 = 8.0;
const CONTROL_GAP: f32 = 8.0;
const BUTTON_H: f32 = 32.0;
const BUTTON_PX: f32 = 14.0;
const CHIP_H: f32 = 28.0;
const CHIP_PX: f32 = 12.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_MIN_W: f32 = 48.0;
const STEP_BTN: f32 = 28.0;
const STEP_VALUE_W: f32 = 64.0;
const SLIDER_VALUE_W: f32 = 52.0;
const CHOICE_INLINE_MAX_W: f32 = 340.0;
const CHAR_W: f32 = 7.2;

pub(crate) fn sheet_size(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width - 2.0 * PAGE_GUTTER
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        s.chrome.window_height - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER
    } else {
        f32::MAX
    };
    (SETTINGS_SHEET_W.min(w_room), SETTINGS_SHEET_H.min(h_room))
}

fn button_base(key: String, label: String, icon: Option<El>) -> El {
    let mut btn = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .h(BUTTON_H)
        .px(BUTTON_PX)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_PILL)
        .motion(SPRING_QUICK);
    if let Some(ic) = icon {
        btn = btn.child(ic);
    }
    btn
}

fn quiet_button(key: String, label: String, icon: Option<El>, ink: Color) -> El {
    button_base(key, label.clone(), icon)
        .fill(glass_still_control_fill())
        .hover(hover_fill())
        .press(pressed_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .child(text(label).font(type_control()).color(ink))
}

pub(crate) fn set_btn(key: impl Into<String>, label: impl Into<String>, icon: Option<El>) -> El {
    quiet_button(key.into(), label.into(), icon, FG)
}

pub(crate) fn set_danger_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
) -> El {
    quiet_button(key.into(), label.into(), icon, bad())
}

pub(crate) fn set_primary_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
) -> El {
    let label = label.into();
    button_base(key.into(), label.clone(), icon)
        .fill(FG)
        .hover(FG.alpha(0.92))
        .press(FG.alpha(0.84))
        .child(text(label).font(type_control()).color(PRIMARY_FG))
}

pub(crate) fn header_button(
    key: &'static str,
    label: &'static str,
    icon: El,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(HEADER_BTN, HEADER_BTN)
        .center()
        .radius(RADIUS_PILL)
        .fill(TRANSPARENT)
        .hover(hover_fill())
        .press(pressed_fill())
        .motion(SPRING_QUICK)
        .on_press(on_press)
        .child(icon)
}

pub(crate) fn search_field<F>(
    prefix: &'static str,
    edit: &TextEdit,
    label: &'static str,
    clear_label: &'static str,
    access: F,
) -> El
where
    F: for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + Copy + 'static,
{
    let mut bar = row()
        .w_full()
        .h(HEADER_H)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .hit()
        .cursor(Cursor::Text)
        .radius(RADIUS_PILL)
        .fill(glass_still_control_fill())
        .border(1.0, card_border())
        .child(icon_search(14.0, fg_muted()))
        .child(
            text_input(edit, type_body())
                .key(format!("{prefix}-search"))
                .label(label)
                .grow(1.0)
                .single_line()
                .color(FG)
                .placeholder(label, fg_muted())
                .on_edit(access),
        );
    if !edit.text.trim().is_empty() {
        bar = bar.child(
            el().key(format!("{prefix}-search-clear"))
                .role("button")
                .label(clear_label)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .size(22.0, 22.0)
                .radius(RADIUS_PILL)
                .center()
                .hover(hover_fill())
                .on_press(move |s: &mut AppState| {
                    let e = access(s);
                    e.text.clear();
                    e.sync_invariants();
                })
                .child(icon_close(12.0, fg_muted())),
        );
    }
    bar
}

pub(crate) struct SearchHit {
    pub key: String,
    pub label: &'static str,
    pub page_label: &'static str,
    pub on_press: Rc<dyn Fn(&mut AppState)>,
}

pub(crate) fn search_hits(prefix: &'static str, hits: Vec<SearchHit>) -> El {
    if hits.is_empty() {
        return el().w_full().px(12.0).py(8.0).child(
            text("No matching settings")
                .font(type_small())
                .color(fg_muted()),
        );
    }
    col()
        .key(format!("{prefix}-search-hits"))
        .role("listbox")
        .label("Matching settings")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .children(hits.into_iter().map(|hit| {
            let f = hit.on_press;
            col()
                .key(hit.key)
                .role("option")
                .label(hit.label)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(2.0)
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .press(pressed_fill())
                .on_press(move |s: &mut AppState| f(s))
                .child(text(hit.label).font(type_body()).color(FG).wrap())
                .child(text(hit.page_label).font(type_small()).color(fg_muted()))
        }))
}

pub(crate) fn nav_item(
    prefix: &'static str,
    key: &'static str,
    label: &'static str,
    icon: fn(f32, Color) -> El,
    active: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let ink = if active { FG } else { fg_muted() };
    let mut item = el()
        .key(key)
        .role("tab")
        .label(label)
        .checked(active)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .w_full()
        .h(NAV_ITEM_H)
        .radius(RADIUS_SMALL)
        .fill(TRANSPARENT)
        .hover(if active { TRANSPARENT } else { hover_fill() })
        .press(if active { TRANSPARENT } else { pressed_fill() })
        .motion(SPRING_QUICK)
        .on_press(on_press);
    if active {
        item = item.child(
            el().key(format!("{prefix}-nav-pill"))
                .matched(format!("{prefix}-nav-pill"))
                .motion(SPRING_SNAPPY)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_SMALL)
                .fill(selected_fill())
                .inert(),
        );
    }
    item.child(
        row()
            .key(format!("{key}-row"))
            .w_full()
            .h_full()
            .px(12.0)
            .gap(10.0)
            .center_y()
            .child(icon(NAV_ICON, ink))
            .child(text(label).font(type_control()).color(ink).truncate()),
    )
}

pub(crate) fn nav_list(items: Vec<El>) -> El {
    col().w_full().gap(2.0).children(items)
}

fn sidebar(prefix: &'static str, title: &'static str, search: El, nav: El) -> El {
    col()
        .key(format!("{prefix}-sidebar"))
        .w(scaled(SETTINGS_SIDEBAR_W))
        .h_full()
        .min_h(0.0)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .clip_rounded(RADIUS_PANEL)
        .fill(surface_card())
        .border(1.0, card_border())
        .py(SIDEBAR_PAD_Y)
        .px(SIDEBAR_PAD_X)
        .gap(SIDEBAR_GAP)
        .child(
            row().w_full().h(HEADER_H).px(4.0).center_y().child(
                text(title)
                    .key(format!("{prefix}-sidebar-title"))
                    .font(type_title())
                    .color(FG)
                    .truncate(),
            ),
        )
        .child(search)
        .child(nav)
}

pub(crate) struct Page {
    pub pane: String,
    pub title: String,
    pub action: Option<El>,
    pub body: El,
}

pub(crate) struct Sheet {
    pub prefix: &'static str,
    pub key: &'static str,
    pub title: &'static str,
    pub search: El,
    pub nav: El,
    pub page: Page,
    pub close_key: &'static str,
    pub close_label: &'static str,
}

fn pane(prefix: &'static str, page: Page, close: El) -> El {
    let header = row()
        .key(format!("{prefix}-page-title"))
        .w_full()
        .h(scaled(TITLE_H))
        .pl(SETTINGS_CONTENT_PAD_X)
        .pr(CLOSE_PR)
        .gap(12.0)
        .center_y()
        .child(
            el().key(format!("{prefix}-page-title-{}", page.pane))
                .grow(1.0)
                .min_w(0.0)
                .transition(
                    Transition::opacity().springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK)),
                )
                .child(
                    text(page.title)
                        .key(format!("{prefix}-page-title-text"))
                        .font(type_page().letter_spacing(-0.02))
                        .color(FG)
                        .truncate(),
                ),
        )
        .children(page.action)
        .child(close);
    let scroll = col()
        .key(format!("{prefix}-scroll"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(FADE_TOP).with_end(ScrollFade::strength(FADE_BOTTOM)))
        .child(
            col()
                .w_full()
                .px(SETTINGS_CONTENT_PAD_X)
                .pt(BODY_PT)
                .pb(BODY_PB)
                .child(
                    col()
                        .key(format!("{prefix}-column"))
                        .w_full()
                        .max_w(scaled(SETTINGS_COLUMN_MAX_W))
                        .child(page.body),
                ),
        );
    col()
        .key(format!("{prefix}-pane"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(el().w_full().pt(CONTENT_PT).child(header))
        .child(
            col()
                .key(format!("{prefix}-pane-{}", page.pane))
                .transition(
                    Transition::offset(0.0, 10.0)
                        .combined(Transition::opacity())
                        .springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK)),
                )
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(scroll),
        )
}

pub(crate) fn sheet(
    s: &AppState,
    spec: Sheet,
    close: impl Fn(&mut AppState) + Clone + 'static,
) -> El {
    let prefix = spec.prefix;
    let close_btn = header_button(
        spec.close_key,
        spec.close_label,
        icon_close(16.0, fg_muted()),
        close.clone(),
    );
    let (w, h) = sheet_size(s);
    let body = row()
        .key(spec.key)
        .w(w)
        .h(h)
        .padding(GAP)
        .gap(GAP)
        .items_start()
        .radius(RADIUS_SHEET)
        .continuous_corners()
        .transition(modal_card_transition())
        .hit()
        .cursor(Cursor::Default)
        .child(sidebar(prefix, spec.title, spec.search, spec.nav))
        .child(pane(prefix, spec.page, close_btn));
    let catcher = close.clone();
    el().key(format!("{prefix}-layer"))
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .center()
        .modal(false, close)
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill())
        .child(
            el().key(format!("{prefix}-scrim"))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.01))
                .hit()
                .on_press(move |s: &mut AppState| catcher(s)),
        )
        .child(apply_glass(body, ExoGlass::Sheet))
}

pub(crate) fn section_head(title: &str, action: Option<El>) -> El {
    row()
        .w_full()
        .min_h(HEAD_H)
        .px(2.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            text(title.to_string())
                .key(format!("set-sec-head-{title}"))
                .font(type_section())
                .color(FG),
        )
        .children(action)
}

pub(crate) fn settings_card() -> El {
    exo_kit::amoled_card(RADIUS_CARD)
        .w_full()
        .clip_rounded(RADIUS_CARD)
}

pub(crate) fn divider() -> El {
    el().w_full().h(1.0).fill(hairline())
}

pub(crate) fn card_of(rows: Vec<El>) -> El {
    let mut card = settings_card();
    for (idx, r) in rows.into_iter().enumerate() {
        if idx > 0 {
            card = card.child(divider());
        }
        card = card.child(r);
    }
    card
}

pub(crate) fn card_note(words: impl Into<String>, ink: Color) -> El {
    el().w_full()
        .px(SETTINGS_ROW_PAD_X)
        .py(SETTINGS_ROW_PAD_Y)
        .child(text(words.into()).font(type_small()).color(ink).wrap())
}

pub(crate) fn text_field(input: El) -> El {
    row()
        .w_full()
        .min_h(HEADER_H)
        .px(12.0)
        .center_y()
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .child(input.grow(1.0).color(FG))
}

pub(crate) fn card_block(child: El) -> El {
    el().w_full()
        .px(SETTINGS_ROW_PAD_X)
        .py(SETTINGS_ROW_PAD_Y)
        .child(child)
}

pub(crate) fn row_extra(child: El) -> El {
    col()
        .w_full()
        .px(SETTINGS_ROW_PAD_X)
        .pb(SETTINGS_ROW_PAD_Y + 4.0)
        .gap(10.0)
        .child(child)
}

pub(crate) struct SetRow {
    label: String,
    detail: Option<String>,
    error: Option<String>,
    highlight: bool,
    key: Option<String>,
    icon: Option<El>,
    control: Option<El>,
}

impl SetRow {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            error: None,
            highlight: false,
            key: None,
            icon: None,
            control: None,
        }
    }

    pub fn detail(mut self, detail: Option<impl Into<String>>) -> Self {
        self.detail = detail.map(Into::into);
        self
    }

    pub fn error(mut self, error: Option<impl Into<String>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    pub fn highlight(mut self, on: bool) -> Self {
        self.highlight = on;
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn control(mut self, control: El) -> Self {
        self.control = Some(control);
        self
    }

    fn text_col(&self) -> El {
        let mut left = col().grow(1.0).min_w(0.0).gap(2.0).child(
            text(self.label.clone())
                .key(format!("set-label-{}", self.label))
                .font(type_control())
                .color(FG)
                .wrap(),
        );
        if let Some(ref sub) = self.detail {
            left = left.child(
                text(sub.clone())
                    .key(format!("set-sub-{}", self.label))
                    .font(type_small())
                    .color(fg_muted())
                    .wrap(),
            );
        }
        if let Some(ref err) = self.error {
            left = left.child(text(err.clone()).font(type_small()).color(bad()).wrap());
        }
        left
    }

    fn wrap(&self) -> El {
        let mut wrap = col().w_full().px(SETTINGS_ROW_PAD_X).py(SETTINGS_ROW_PAD_Y);
        if let Some(ref k) = self.key {
            wrap = wrap.key(k.clone());
        }
        if self.highlight {
            wrap = wrap.fill(hover_fill());
        }
        wrap
    }

    pub fn build(mut self) -> El {
        let text_col = self.text_col();
        let left = match self.icon.take() {
            Some(ic) => row()
                .grow(1.0)
                .min_w(0.0)
                .gap(14.0)
                .center_y()
                .child(ic)
                .child(text_col),
            None => text_col,
        };
        self.wrap().child(
            row()
                .w_full()
                .min_h(SETTINGS_ROW_MIN_H)
                .gap(16.0)
                .justify_between()
                .center_y()
                .child(left)
                .children(self.control.take()),
        )
    }

    pub fn build_stacked(mut self, below: El) -> El {
        let text_col = self.text_col();
        let _ = self.control.take();
        self.wrap().child(
            col()
                .w_full()
                .gap(10.0)
                .child(row().w_full().min_h(20.0).center_y().child(text_col))
                .child(below),
        )
    }
}

pub(crate) fn set_row(
    title: &str,
    subtitle: Option<&str>,
    error: Option<&str>,
    highlight: bool,
    control: El,
) -> El {
    SetRow::new(title)
        .detail(subtitle)
        .error(error)
        .highlight(highlight)
        .control(control)
        .build()
}

pub(crate) fn toggle_row(
    key: impl Into<String>,
    label: &str,
    detail: Option<&str>,
    on: bool,
    highlight: bool,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    SetRow::new(label)
        .detail(detail)
        .highlight(highlight)
        .control(switch_pill_keyed(key, label, on).on_press(on_toggle))
        .build()
}

pub(crate) fn value_text(value: impl Into<String>) -> El {
    text(value.into()).font(type_body()).color(fg_muted())
}

pub(crate) fn controls(items: Vec<El>) -> El {
    row().gap(CONTROL_GAP).center_y().children(items)
}

pub(crate) fn value_row(label: &str, value: impl Into<String>, trailing: Option<El>) -> El {
    let mut items = vec![value_text(value)];
    items.extend(trailing);
    SetRow::new(label).control(controls(items)).build()
}

pub(crate) fn slider_control(track: El, value: impl Into<String>) -> El {
    row().gap(12.0).center_y().child(track).child(
        row().w(scaled(SLIDER_VALUE_W)).justify_end().child(
            text(value.into())
                .font(type_small())
                .color(fg_muted())
                .truncate(),
        ),
    )
}

pub(crate) struct Level {
    pub key: &'static str,
    pub label: &'static str,
    pub detail: Option<&'static str>,
    pub at: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub shown: fn(f64) -> String,
}

pub(crate) fn level_row(
    s: &AppState,
    level: Level,
    commit: impl Fn(&mut AppState, f64) + Clone + 'static,
) -> El {
    let Level {
        key,
        label,
        detail,
        at,
        min,
        max,
        step,
        shown,
    } = level;
    let span = (max - min).max(f64::EPSILON);
    let snap = move |f: f32| {
        let v = min + f64::from(f.clamp(0.0, 1.0)) * span;
        ((v / step).round() * step).clamp(min, max)
    };
    let frac = ((at - min) / span).clamp(0.0, 1.0) as f32;
    let live = s.chrome.slider_held(key).map(snap).unwrap_or(at);
    let release = commit.clone();
    let track = crate::shell::release_slider(
        s,
        key,
        label,
        scaled(SETTINGS_SLIDER_W),
        frac,
        false,
        move |s: &mut AppState, f| release(s, snap(f)),
    );
    let track = slider_range(
        track,
        at,
        min,
        max,
        step,
        true,
        move |s: &mut AppState, v| commit(s, ((v / step).round() * step).clamp(min, max)),
    );
    SetRow::new(label)
        .detail(detail)
        .control(slider_control(track, shown(live)))
        .build()
}

fn step_button(key: String, label: String, glyph: &'static str, live: bool) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(live)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(STEP_BTN, STEP_BTN)
        .radius(RADIUS_PILL)
        .fill(glass_still_control_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .hover(hover_fill())
        .press(pressed_fill())
        .motion(SPRING_QUICK)
        .center()
        .child(
            text(glyph)
                .font(type_control())
                .color(if live { FG } else { fg_faint() }),
        )
}

pub(crate) fn stepper(
    prefix: &str,
    label: &str,
    value_text: String,
    can_dec: bool,
    can_inc: bool,
    on_dec: impl Fn(&mut AppState) + 'static,
    on_inc: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .gap(CONTROL_GAP)
        .center_y()
        .child(
            step_button(
                format!("{prefix}-dec"),
                format!("Decrease {label}"),
                "−",
                can_dec,
            )
            .on_press(on_dec),
        )
        .child(
            row()
                .w(STEP_VALUE_W)
                .justify_center()
                .child(text(value_text).font(type_control()).color(FG)),
        )
        .child(
            step_button(
                format!("{prefix}-inc"),
                format!("Increase {label}"),
                "+",
                can_inc,
            )
            .on_press(on_inc),
        )
}

pub(crate) fn step_row(
    prefix: &str,
    label: &str,
    value_text: String,
    can_dec: bool,
    can_inc: bool,
    on_dec: impl Fn(&mut AppState) + 'static,
    on_inc: impl Fn(&mut AppState) + 'static,
) -> El {
    SetRow::new(label)
        .control(stepper(
            prefix, label, value_text, can_dec, can_inc, on_dec, on_inc,
        ))
        .build()
}

pub(crate) struct Choice {
    key: String,
    label: String,
    active: bool,
    role: &'static str,
    checked: bool,
    on_press: Rc<dyn Fn(&mut AppState)>,
}

impl Choice {
    pub fn new(
        key: impl Into<String>,
        label: impl Into<String>,
        active: bool,
        on_press: impl Fn(&mut AppState) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            active,
            role: "tab",
            checked: false,
            on_press: Rc::new(on_press),
        }
    }

    pub fn role(mut self, role: &'static str) -> Self {
        self.role = role;
        self
    }

    pub fn checked(mut self) -> Self {
        self.checked = true;
        self
    }

    fn width(&self) -> f32 {
        (self.label.chars().count() as f32 * CHAR_W * text_scale() + 2.0 * CHIP_PX + 2.0)
            .max(CHIP_MIN_W)
    }
}

pub(crate) fn choice_values<T: Clone + PartialEq + 'static>(
    prefix: &str,
    value: T,
    choices: Vec<(T, &'static str)>,
    on_change: impl Fn(&mut AppState, T) + Clone + 'static,
) -> Vec<Choice> {
    choices
        .into_iter()
        .enumerate()
        .map(|(idx, (v, lbl))| {
            let active = v == value;
            let cb = on_change.clone();
            Choice::new(format!("{prefix}-{idx}"), lbl, active, move |s| {
                cb(s, v.clone())
            })
        })
        .collect()
}

pub(crate) fn chip(c: Choice) -> El {
    let f = c.on_press;
    let base = el()
        .key(c.key)
        .role(c.role)
        .label(c.label.clone())
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .h(CHIP_H)
        .min_w(CHIP_MIN_W)
        .px(CHIP_PX)
        .radius(RADIUS_PILL)
        .center()
        .motion(SPRING_QUICK)
        .on_press(move |s: &mut AppState| f(s));
    let chip = if c.active {
        base.fill(FG)
            .hover(FG)
            .press(FG.alpha(0.84))
            .child(text(c.label).font(type_control()).color(PRIMARY_FG))
    } else {
        base.fill(glass_still_control_fill())
            .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
            .hover(hover_fill())
            .press(pressed_fill())
            .child(text(c.label).font(type_control()).color(FG))
    };
    if c.checked {
        chip.checked(c.active)
    } else {
        chip
    }
}

pub(crate) fn chips(choices: Vec<Choice>) -> El {
    row()
        .w_full()
        .gap(CHIP_GAP)
        .flex_wrap()
        .children(choices.into_iter().map(chip))
}

pub(crate) fn chips_width(choices: &[Choice]) -> f32 {
    choices.iter().map(Choice::width).sum::<f32>()
        + CHIP_GAP * choices.len().saturating_sub(1) as f32
}

pub(crate) fn choice_row(label: &str, detail: Option<&str>, choices: Vec<Choice>) -> El {
    let r = SetRow::new(label).detail(detail);
    if chips_width(&choices) > CHOICE_INLINE_MAX_W {
        r.build_stacked(chips(choices))
    } else {
        r.control(
            row()
                .gap(CHIP_GAP)
                .center_y()
                .children(choices.into_iter().map(chip)),
        )
        .build()
    }
}

pub(crate) struct Group {
    el: El,
    title: String,
}

impl Group {
    pub fn card(title: &str, action: Option<El>, card: El) -> Self {
        Self {
            el: col()
                .w_full()
                .gap(HEAD_GAP)
                .child(section_head(title, action))
                .child(card),
            title: title.to_string(),
        }
    }

    pub fn head_key(&self) -> String {
        format!("set-sec-head-{}", self.title)
    }
}

pub(crate) fn group(title: &str, rows: Vec<El>) -> Group {
    Group::card(title, None, card_of(rows))
}

pub(crate) fn stack(groups: Vec<Group>) -> El {
    col()
        .w_full()
        .gap(PAGE_GUTTER)
        .children(groups.into_iter().map(|g| g.el))
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::discord_state::{DiscordSettingsPage, DiscordState};
    use crate::pc_state::SettingsSection;
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::{Env, Runtime};

    const SIZES: [(f32, f32); 2] = [(1920.0, 1080.0), (1280.0, 720.0)];

    pub(crate) fn settled(state: AppState, size: (f32, f32)) -> Runtime<AppState> {
        let mut rt = Runtime::new(state, shell::view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        rt
    }

    pub(crate) fn app_settings(section: SettingsSection) -> AppState {
        let mut s = AppState::default();
        s.switch_room(Room::Store);
        s.pc.settings_section = section;
        s.open_settings();
        s
    }

    fn demo_audio() -> exo_rpc::DiscordAudioReply {
        let device = |id: &str, name: &str| exo_rpc::DiscordAudioDevice {
            id: id.into(),
            name: name.into(),
        };
        exo_rpc::DiscordAudioReply {
            inputs: vec![
                device("mic-1", "Microphone (Shure MV7 USB Audio Interface Input)"),
                device("mic-2", "Headset microphone"),
            ],
            outputs: vec![device("spk-1", "Speakers (Realtek Audio)")],
            input: Some("mic-1".into()),
            output: None,
            input_volume: 100.0,
            output_volume: 80.0,
            soundboard_volume: 60.0,
            soundboard_muted: false,
        }
    }

    pub(crate) fn discord_settings(page: DiscordSettingsPage) -> AppState {
        let mut s = AppState::default();
        s.discord = DiscordState::demo();
        s.switch_room(Room::Discord);
        s.open_discord_settings(page);
        s.discord.voice_ui.audio = Some(demo_audio());
        s
    }

    fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
        rt.presented(key).unwrap_or_else(|| panic!("{key}")).0
    }

    fn rel(r: [f32; 4], to: [f32; 4]) -> [f32; 4] {
        [r[0] - to[0], r[1] - to[1], r[2], r[3]]
    }

    fn same(a: [f32; 4], b: [f32; 4], what: &str) {
        for i in 0..4 {
            assert!((a[i] - b[i]).abs() <= 0.5, "{what}: {a:?} vs {b:?}");
        }
    }

    #[test]
    fn both_settings_surfaces_are_one_frame() {
        for size in SIZES {
            let app = settled(app_settings(SettingsSection::General), size);
            let dc = settled(discord_settings(DiscordSettingsPage::Voice), size);
            let a_sheet = rect(&app, "settings-modal");
            let d_sheet = rect(&dc, "dc-settings-modal");
            same(a_sheet, d_sheet, "sheet");
            assert!(
                a_sheet[1] >= exo_kit::TITLEBAR_HEIGHT,
                "{a_sheet:?} under the bar"
            );
            assert!(
                a_sheet[1] + a_sheet[3] <= size.1,
                "{a_sheet:?} leaves {size:?}"
            );
            assert!(
                ((a_sheet[0] + a_sheet[2] * 0.5) - size.0 * 0.5).abs() <= 1.0,
                "centered {a_sheet:?}"
            );
            for (a, d) in [
                ("settings-sidebar", "dc-set-sidebar"),
                ("settings-sidebar-title", "dc-set-sidebar-title"),
                ("settings-page-title-text", "dc-set-page-title-text"),
                ("settings-back", "dc-set-close"),
                ("settings-scroll", "dc-set-scroll"),
                ("settings-column", "dc-set-column"),
            ] {
                let (mut x, mut y) = (rel(rect(&app, a), a_sheet), rel(rect(&dc, d), d_sheet));
                if a.ends_with("column") || a.ends_with("scroll") {
                    (x[3], y[3]) = (0.0, 0.0);
                }
                if a.ends_with("title") || a.ends_with("text") {
                    (x[2], y[2]) = (0.0, 0.0);
                }
                same(x, y, a);
            }
            let a_nav = rel(rect(&app, "set-sec-general"), a_sheet);
            let d_nav = rel(rect(&dc, "dc-set-nav-voice"), d_sheet);
            same(a_nav, d_nav, "first nav item");
            let close = rel(rect(&app, "settings-back"), a_sheet);
            assert!(
                (a_sheet[2] - (close[0] + close[2]) - close[1]).abs() <= 1.0,
                "close sits in the top-right corner: {close:?}"
            );
            let column = rect(&app, "settings-column");
            assert!(
                column[2] <= exo_kit::SETTINGS_COLUMN_MAX_W + 0.5,
                "{column:?}"
            );

            let a_head = rel(rect(&app, "set-sec-head-Exo"), a_sheet);
            let d_head = rel(rect(&dc, "set-sec-head-Devices"), d_sheet);
            assert!(
                (a_head[0] - d_head[0]).abs() <= 0.5 && (a_head[1] - d_head[1]).abs() <= 0.5,
                "first head {a_head:?} {d_head:?}"
            );
            let a_label = rel(rect(&app, "set-label-Text size"), a_sheet);
            let d_label = rel(rect(&dc, "set-label-Microphone"), d_sheet);
            assert!(
                (a_label[0] - d_label[0]).abs() <= 0.5,
                "row inset {a_label:?} {d_label:?}"
            );

            let a_select = rel(rect(&app, "set-text-size-select"), a_sheet);
            let d_select = rel(rect(&dc, "dc-in-select"), d_sheet);
            assert!((a_select[3] - d_select[3]).abs() <= 0.5, "dropdown height");
            assert!(
                ((a_select[0] + a_select[2]) - (d_select[0] + d_select[2])).abs() <= 0.5,
                "dropdowns end on one edge: {a_select:?} {d_select:?}"
            );
            let a_switch = rel(rect(&app, "set-start-win"), a_sheet);
            let d_switch = rel(rect(&dc, "dc-set-mic-monitor"), d_sheet);
            assert!(
                (a_switch[2] - d_switch[2]).abs() <= 0.5
                    && ((a_switch[0] + a_switch[2]) - (d_switch[0] + d_switch[2])).abs() <= 0.5,
                "switches {a_switch:?} {d_switch:?}"
            );

            let ingame = settled(app_settings(SettingsSection::InGame), size);
            let i_sheet = rect(&ingame, "settings-modal");
            let a_slider = rel(rect(&ingame, "set-ach-volume-slider"), i_sheet);
            let d_slider = rel(rect(&dc, "dc-in-vol"), d_sheet);
            assert!(
                (a_slider[2] - d_slider[2]).abs() <= 0.5
                    && (a_slider[0] - d_slider[0]).abs() <= 0.5,
                "sliders {a_slider:?} {d_slider:?}"
            );
            assert!(app.presented("settings-nav-pill").is_some());
            assert!(dc.presented("dc-set-nav-pill").is_some());
        }
    }

    #[test]
    fn every_tab_and_page_keeps_one_sheet_and_a_selected_item() {
        for size in SIZES {
            let first = rect(
                &settled(app_settings(SettingsSection::General), size),
                "settings-modal",
            );
            for sec in SettingsSection::ALL {
                let rt = settled(app_settings(sec), size);
                same(rect(&rt, "settings-modal"), first, &format!("{sec:?}"));
                same(
                    rect(&rt, "settings-nav-pill"),
                    rect(&rt, sec.tab().key()),
                    &format!("{sec:?} nav pill"),
                );
            }
            for page in DiscordSettingsPage::ALL {
                let rt = settled(discord_settings(page), size);
                same(rect(&rt, "dc-settings-modal"), first, &format!("{page:?}"));
                same(
                    rect(&rt, "dc-set-nav-pill"),
                    rect(&rt, page.key()),
                    &format!("{page:?} nav pill"),
                );
            }
        }
    }

    #[test]
    fn selected_chip_is_solid_ink_and_others_take_the_control_fill() {
        let rt = settled(
            discord_settings(DiscordSettingsPage::Chat),
            (1920.0, 1080.0),
        );
        let fill = |key: &str| {
            let r = rect(&rt, key);
            rt.instances
                .iter()
                .filter(|i| {
                    (i.rect[0] - r[0]).abs() <= 0.5
                        && (i.rect[1] - r[1]).abs() <= 0.5
                        && (i.rect[2] - r[2]).abs() <= 0.5
                })
                .map(|i| i.fill)
                .collect::<Vec<_>>()
        };
        let white = |c: &[f32; 4]| c.iter().all(|v| *v > 0.95);
        assert!(fill("dc-set-layout-0").iter().any(white), "selected is ink");
        assert!(
            !fill("dc-set-layout-1").iter().any(white),
            "unselected is a control"
        );
    }

    #[test]
    fn discord_device_rows_are_dropdowns_and_levels_are_sliders() {
        let mut rt = settled(
            discord_settings(DiscordSettingsPage::Voice),
            (1920.0, 1080.0),
        );
        for key in ["dc-in-vol", "dc-out-vol", "dc-sb-vol"] {
            assert!(rt.presented(key).is_some(), "{key}");
            assert!(rt.find(&format!("{key}-dec")).is_none(), "{key} stepper");
        }
        assert!(rt.find("dc-in-mic-2").is_none(), "no device chips");
        let label = rect(&rt, "set-label-Microphone");
        let select = rect(&rt, "dc-in-select");
        assert!(
            label[0] + label[2] <= select[0],
            "{label:?} runs under {select:?}"
        );

        let (x, y) = rt.find("dc-in-select").expect("trigger");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert_eq!(rt.state.discord.settings_ext.device_menu, Some("input"));
        assert!(rt.find("dd-dc-in-select-opt-mic-2").is_some());

        rt.update(|s, _| s.discord.settings_ext.device_menu = None);
        rt.frame(6.0 / 60.0);
        let track = rect(&rt, "dc-in-vol");
        let thumb_x = track[0] + track[2] * 0.5 + 6.0;
        let y = track[1] + track[3] * 0.5;
        rt.pointer_down(thumb_x, y);
        rt.frame(7.0 / 60.0);
        assert!(rt.state.chrome.slider_held("dc-in-vol").is_some());
        rt.pointer_up(thumb_x, y);
        rt.frame(8.0 / 60.0);
        assert!(rt.state.chrome.slider_held("dc-in-vol").is_none());
    }

    #[test]
    fn discord_settings_search_jumps_to_the_page() {
        let mut rt = settled(
            discord_settings(DiscordSettingsPage::Voice),
            (1920.0, 1080.0),
        );
        rt.update(|s, _| s.discord.settings_ext.search = rune::TextEdit::new("spam"));
        rt.frame(4.0 / 60.0);
        let hits = super::super::discord_settings::search_discord_settings("spam");
        assert!(!hits.is_empty());
        let key = format!("dc-set-hit-{}", hits[0].0);
        let (x, y) = rt.find(&key).expect("hit");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(5.0 / 60.0);
        assert_eq!(rt.state.discord.settings_page, DiscordSettingsPage::Privacy);
        assert!(rt.state.discord.settings_ext.search.text.is_empty());
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_settings_proof() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture = |name: String, state: AppState, (w, h): (u32, u32)| {
            let mut rt = Runtime::new(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(rune::GlassPolicy::Glass);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            rt.frame(4.0 / 60.0);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        };
        for size in [(1920u32, 1080u32), (1280u32, 720u32)] {
            for sec in SettingsSection::ALL {
                capture(
                    format!("proof-settings-{sec:?}-{}x{}.png", size.0, size.1),
                    app_settings(sec),
                    size,
                );
            }
            for page in DiscordSettingsPage::ALL {
                capture(
                    format!("proof-dc-settings-{page:?}-{}x{}.png", size.0, size.1),
                    discord_settings(page),
                    size,
                );
            }
            let mut menu = discord_settings(DiscordSettingsPage::Voice);
            menu.discord.settings_ext.device_menu = Some("input");
            capture(
                format!("proof-dc-settings-VoiceMenu-{}x{}.png", size.0, size.1),
                menu,
                size,
            );
        }
    }
}
