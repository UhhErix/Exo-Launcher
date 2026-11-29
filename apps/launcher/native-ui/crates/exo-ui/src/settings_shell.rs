use crate::state::AppState;
use exo_kit::{
    BG, Btn, CHIP_GAP, CHIP_MIN_W, CHIP_PAD_X, Chip, ExoGlass, ExoScrollBar, FG, FOCUS_RING_OFFSET,
    FOCUS_RING_WIDTH, GAP, GlassBackdrop, ICON_BTN_SIZE, PAGE_GUTTER, PRESS_SCALE, RADIUS_PANEL,
    RADIUS_SHEET, RADIUS_SMALL, ROW_CONTROL_GAP, ROW_PRESS_SCALE, SECTION_HEAD_GAP,
    SETTINGS_COLUMN_MAX_W, SETTINGS_CONTENT_PAD_X, SETTINGS_SHEET_H, SETTINGS_SHEET_W,
    SETTINGS_SIDEBAR_W, SETTINGS_SLIDER_W, SPRING_BASE, SPRING_MOVE, SPRING_QUICK, SPRING_SMOOTH,
    TITLEBAR_HEIGHT, TRANSPARENT, apply_glass_over, card_border, fg_muted, focus_ring_color,
    hover_fill, icon_close, modal_card_transition, pressed_fill, scaled, scrim_fill,
    section_head_keyed, selected_fill, slider_range, surface_card, switch_pill_keyed, text_scale,
    type_body, type_control, type_page, type_small, type_title,
};
use rune::{
    Color, Cursor, El, ScrollFade, ScrollSpec, SpringPair, TextEdit, Transition, col, el, row, text,
};
use std::rc::Rc;

pub(crate) use exo_kit::{
    SetRow, card_block, card_note, card_of, controls, divider, row_extra, slider_control,
    text_field, value_row,
};

pub(crate) fn set_row(
    title: &str,
    subtitle: Option<&str>,
    error: Option<&str>,
    highlight: bool,
    control: El,
) -> El {
    SetRow::new(title)
        .compact()
        .detail(subtitle)
        .error(error)
        .highlight(highlight)
        .control(control)
        .build()
}

const SIDEBAR_PAD_X: f32 = 12.0;
const SIDEBAR_PAD_Y: f32 = 14.0;
const SIDEBAR_GAP: f32 = 12.0;
const HEADER_H: f32 = 34.0;
const HEADER_BTN: f32 = ICON_BTN_SIZE;
const NAV_ITEM_H: f32 = 36.0;
const NAV_ICON: f32 = 15.0;
const TITLE_H: f32 = 40.0;
const CONTENT_PT: f32 = SIDEBAR_PAD_Y + (HEADER_H - TITLE_H) * 0.5;
const CLOSE_PR: f32 = CONTENT_PT + (TITLE_H - HEADER_BTN) * 0.5;
const BODY_PT: f32 = 6.0;
const BODY_PB: f32 = 12.0;
const FADE_TOP: f32 = 16.0;
const FADE_BOTTOM: f32 = 28.0;
const STEP_VALUE_W: f32 = 64.0;
const CHOICE_INLINE_MAX_W: f32 = 220.0;
const CHAR_W: f32 = 7.2;

pub(crate) fn sheet_size(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width - 2.0 * PAGE_GUTTER
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        s.chrome.window_height - TITLEBAR_HEIGHT - 2.0 * 14.0
    } else {
        f32::MAX
    };
    (SETTINGS_SHEET_W.min(w_room), SETTINGS_SHEET_H.min(h_room))
}

pub(crate) fn set_btn(key: impl Into<String>, label: impl Into<String>, icon: Option<El>) -> El {
    Btn::secondary(key, label).icon_opt(icon).build()
}

pub(crate) fn set_danger_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
) -> El {
    Btn::danger(key, label).icon_opt(icon).build()
}

pub(crate) fn set_primary_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
) -> El {
    Btn::primary(key, label).icon_opt(icon).build()
}

pub(crate) fn header_button(
    key: &'static str,
    label: &'static str,
    icon: El,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    exo_kit::IconBtn::quiet(key, label, icon).on_press(on_press)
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
    exo_kit::search_field(format!("{prefix}-search"), edit, label)
        .clear_key(format!("{prefix}-search-clear"))
        .clear_label(clear_label)
        .on_edit(access)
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
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(18.0)))
        .children(hits.into_iter().map(|hit| {
            let f = hit.on_press;
            col()
                .key(hit.key)
                .role("option")
                .label(hit.label)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(2.0)
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .focus_fill(selected_fill())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .on_press(move |s: &mut AppState| f(s))
                .child(text(hit.label).font(type_body()).color(FG).wrap())
                .child(text(hit.page_label).font(type_small()).color(fg_muted()))
        }))
        .amoled_scroll_bar()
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
        .focus_selected(active)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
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
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .on_press(on_press);
    if active {
        item = item.child(
            el().key(format!("{prefix}-nav-pill"))
                .matched(format!("{prefix}-nav-pill"))
                .motion(SPRING_MOVE)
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
    col()
        .role("tablist")
        .label("Sections")
        .focus_group()
        .w_full()
        .gap(2.0)
        .children(items)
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
                        .font(type_page())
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
        )
        .amoled_scroll_bar();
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

pub(crate) fn sheet_with_escape(
    s: &AppState,
    spec: Sheet,
    close: impl Fn(&mut AppState) + Clone + 'static,
    escape: impl Fn(&mut AppState) + 'static,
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
        .role("dialog")
        .label(spec.title)
        .w(w)
        .h(h)
        .padding(GAP)
        .gap(GAP)
        .items_start()
        .radius(RADIUS_SHEET)
        .continuous_corners()
        .transition(modal_card_transition())
        .hit()
        .on_press(|_: &mut AppState| {})
        .cursor(Cursor::Default)
        .child(sidebar(prefix, spec.title, spec.search, spec.nav))
        .child(pane(prefix, spec.page, close_btn));
    let catcher = close;
    el().key(format!("{prefix}-layer"))
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .center()
        .modal(false, escape)
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill())
        .child(
            el().key(format!("{prefix}-scrim"))
                .a11y_hidden()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.01))
                .hit()
                .on_press(move |s: &mut AppState| catcher(s)),
        )
        .child(apply_glass_over(
            body,
            ExoGlass::Sheet,
            GlassBackdrop::Black,
        ))
}

pub(crate) fn section_head(title: &str, action: Option<El>) -> El {
    section_head_keyed(format!("set-sec-head-{title}"), title, action).px(2.0)
}

pub(crate) fn settings_card() -> El {
    exo_kit::amoled_card(RADIUS_PANEL)
        .w_full()
        .clip_rounded(RADIUS_PANEL)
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
        .compact()
        .detail(detail)
        .highlight(highlight)
        .control(switch_pill_keyed(key, label, on).on_press(on_toggle))
        .build()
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
        .compact()
        .detail(detail)
        .control(slider_control(track, shown(live)))
        .build()
}

fn step_button(
    key: String,
    label: String,
    glyph: &'static str,
    live: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    exo_kit::IconBtn::secondary(key, label, text(glyph).font(type_control()).color(FG))
        .compact()
        .disabled(!live)
        .on_press(on_press)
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
        .gap(ROW_CONTROL_GAP)
        .center_y()
        .child(step_button(
            format!("{prefix}-dec"),
            format!("Decrease {label}"),
            "−",
            can_dec,
            on_dec,
        ))
        .child(
            row().w(STEP_VALUE_W).justify_center().child(
                text(value_text)
                    .font(type_control().features("'tnum' 1"))
                    .color(FG),
            ),
        )
        .child(step_button(
            format!("{prefix}-inc"),
            format!("Increase {label}"),
            "+",
            can_inc,
            on_inc,
        ))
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
        .compact()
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
            on_press: Rc::new(on_press),
        }
    }

    pub fn role(mut self, role: &'static str) -> Self {
        self.role = role;
        self
    }

    pub fn checked(self) -> Self {
        self
    }

    fn width(&self) -> f32 {
        (self.label.chars().count() as f32 * CHAR_W * text_scale() + 2.0 * CHIP_PAD_X + 2.0)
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
    Chip::new(c.key, c.label, c.active)
        .role(c.role)
        .min_w(CHIP_MIN_W)
        .on_press(move |s: &mut AppState| f(s))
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
    let r = SetRow::new(label).compact().detail(detail);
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
    weight: usize,
}

impl Group {
    pub fn card(title: &str, action: Option<El>, card: El) -> Self {
        Self {
            el: col()
                .w_full()
                .gap(SECTION_HEAD_GAP)
                .child(section_head(title, action))
                .child(card),
            title: title.to_string(),
            weight: 2,
        }
    }

    pub fn with_weight(mut self, weight: usize) -> Self {
        self.weight = weight.max(1);
        self
    }

    pub fn head_key(&self) -> String {
        format!("set-sec-head-{}", self.title)
    }
}

pub(crate) fn group(title: &str, rows: Vec<El>) -> Group {
    let w = rows.len().max(1);
    Group::card(title, None, card_of(rows)).with_weight(w)
}

pub(crate) fn stack(groups: Vec<Group>) -> El {
    if groups.len() <= 1 {
        return col()
            .w_full()
            .gap(16.0)
            .children(groups.into_iter().map(|g| g.el));
    }
    let mut left: Vec<El> = Vec::new();
    let mut right: Vec<El> = Vec::new();
    let mut left_w: usize = 0;
    let mut right_w: usize = 0;
    for (idx, g) in groups.into_iter().enumerate() {
        if idx == 0 || left_w <= right_w {
            left_w += g.weight;
            left.push(g.el);
        } else {
            right_w += g.weight;
            right.push(g.el);
        }
    }
    row()
        .w_full()
        .gap(16.0)
        .items_start()
        .child(col().w(0.0).grow(1.0).min_w(0.0).gap(10.0).children(left))
        .child(col().w(0.0).grow(1.0).min_w(0.0).gap(10.0).children(right))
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
            let a_col_w = rect(&app, "set-sec-head-Exo")[2];
            let d_col_w = rect(&dc, "set-sec-head-Microphone")[2];
            assert!(
                (a_switch[2] - d_switch[2]).abs() <= 0.5 && (a_col_w - d_col_w).abs() <= 0.5,
                "switches and bento columns match: {a_switch:?} {d_switch:?} cols {a_col_w}/{d_col_w}"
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
        let ink = |c: &[f32; 4]| {
            (c[0] - exo_kit::FG.r).abs() < 0.02
                && (c[1] - exo_kit::FG.g).abs() < 0.02
                && (c[2] - exo_kit::FG.b).abs() < 0.02
                && c[3] > 0.95
        };
        assert!(fill("dc-set-layout-0").iter().any(ink), "selected is ink");
        assert!(
            !fill("dc-set-layout-1").iter().any(ink),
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
    fn disabled_stepper_drops_handler_and_search_clear_is_at_least_24() {
        let mut s = discord_settings(DiscordSettingsPage::Voice);
        s.discord.settings_ext.search = rune::TextEdit::new("voice");
        let mut rt = settled(s, (1920.0, 1080.0));

        let clear = rect(&rt, "dc-set-search-clear");
        assert!(
            clear[2] >= 24.0 && clear[3] >= 24.0,
            "search clear button must be >= 24x24: {clear:?}"
        );

        let hits = super::super::discord_settings::search_discord_settings("voice");
        assert!(!hits.is_empty());
        let hit_key = format!("dc-set-hit-{}", hits[0].0);
        let before = rt.instances.len();
        rt.update(move |_, tx| tx.focus(hit_key.clone(), true));
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(
            rt.instances.len() > before,
            "focused settings search hit should render a visible keyboard focus ring"
        );

        let mut step_rt = Runtime::new(
            AppState::default(),
            |st: &AppState, cx: &mut rune::Cx<AppState>| {
                cx.focus_ring(
                    exo_kit::FOCUS_RING_WIDTH,
                    exo_kit::FOCUS_RING_OFFSET,
                    exo_kit::focus_ring_color(),
                );
                rune::col().padding(20.0).child(super::stepper(
                    "probe-step",
                    "Delay",
                    format!("{}", st.notice.is_some()),
                    false,
                    true,
                    |st: &mut AppState| st.notice = Some("dec-fired".into()),
                    |st: &mut AppState| st.notice = Some("inc-fired".into()),
                ))
            },
            (400.0, 120.0),
            Env::new(true, 1.0),
        );
        step_rt.frame(0.0);
        step_rt.settle_all();
        step_rt.frame(1.0 / 60.0);
        let dec = rect(&step_rt, "probe-step-dec");
        step_rt.pointer_down(dec[0] + dec[2] * 0.5, dec[1] + dec[3] * 0.5);
        step_rt.pointer_up(dec[0] + dec[2] * 0.5, dec[1] + dec[3] * 0.5);
        step_rt.frame(2.0 / 60.0);
        assert!(
            step_rt.state.notice.is_none(),
            "disabled stepper button must not fire its handler"
        );
        let (ix, iy) = step_rt.find("probe-step-inc").expect("inc");
        step_rt.pointer_down(ix, iy);
        step_rt.pointer_up(ix, iy);
        step_rt.frame(3.0 / 60.0);
        assert_eq!(step_rt.state.notice.as_deref(), Some("inc-fired"));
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
