use crate::state::AppState;
use exo_kit::{
    Btn, CHIP_MIN_W, CHIP_PAD_X, CONTROL_GAP, Chip, ExoScrollBar, FG, MOTION_IN, MOTION_OUT,
    PRESS_SCALE, RADIUS_FIELD, ROW_PRESS_SCALE, SETTINGS_NAV_H, SETTINGS_SEARCH_H,
    SETTINGS_SLIDER_W, TRANSPARENT, close_group, fg_quiet, fg_secondary, focus_rings, hover_fill,
    pressed_fill, scaled, section_head_keyed, selected_fill, selected_fill_raised, slider_range,
    switch_pill_keyed, text_scale, type_body, type_control, type_detail, type_menu, type_title,
};
use rune::{Color, Cursor, El, ScrollFade, ScrollSpec, TextEdit, col, el, row, text};

use std::rc::Rc;

pub(crate) use exo_kit::{
    SetRow, controls, divider, row_block, row_note, rows_of, set_row, slider_control, text_field,
    value_row,
};

const NAV_ICON: f32 = 16.0;
const NAV_ITEM_RADIUS: f32 = RADIUS_FIELD;
const TITLE_H: f32 = 40.0;
const SECTION_SPACE: f32 = 30.0;
const STEP_VALUE_W: f32 = 64.0;
const CHOICE_INLINE_MAX_W: f32 = 340.0;
const CHAR_W: f32 = 7.2;

pub(crate) fn sheet_size(s: &AppState) -> (f32, f32) {
    exo_kit::settings_sheet_size(s.chrome.top_bar_width, s.chrome.window_height)
}

pub(crate) fn set_btn(key: impl Into<String>, label: impl Into<String>, icon: Option<El>) -> El {
    Btn::quiet(key, label).icon_opt(icon).build()
}

pub(crate) fn set_danger_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
) -> El {
    Btn::destructive(key, label).icon_opt(icon).build()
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
    exo_kit::IconBtn::plain(key, label, icon).on_press(on_press)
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
        .height(SETTINGS_SEARCH_H)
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
            text("No matching settings. Try another search.")
                .font(type_detail())
                .color(fg_secondary()),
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
            focus_rings(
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
                    .radius(NAV_ITEM_RADIUS)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .focus_fill(selected_fill())
                    .on_press(move |s: &mut AppState| f(s))
                    .child(text(hit.label).font(type_body()).color(FG).wrap())
                    .child(
                        text(hit.page_label)
                            .font(type_detail())
                            .color(fg_secondary()),
                    ),
                NAV_ITEM_RADIUS,
            )
        }))
        .exo_scroll_bar()
}

pub(crate) fn nav_item(
    prefix: &'static str,
    key: &'static str,
    label: &'static str,
    icon: fn(f32, Color) -> El,
    active: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let ink = if active { FG } else { fg_quiet() };
    let icon_ink = if active { FG } else { fg_secondary() };
    let mut item = el()
        .key(key)
        .role("tab")
        .label(label)
        .checked(active)
        .focus_selected(active)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .w_full()
        .min_h(scaled(SETTINGS_NAV_H))
        .radius(NAV_ITEM_RADIUS)
        .fill(TRANSPARENT)
        .hover(if active { TRANSPARENT } else { hover_fill() })
        .press(if active { TRANSPARENT } else { pressed_fill() })
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(on_press);
    if active {
        item = item.child(
            el().key(format!("{prefix}-nav-pill"))
                .matched(format!("{prefix}-nav-pill"))
                .motion(MOTION_IN)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(NAV_ITEM_RADIUS)
                .fill(selected_fill_raised())
                .inert(),
        );
    }
    let item = item.child(
        row()
            .key(format!("{key}-row"))
            .w_full()
            .min_h(scaled(SETTINGS_NAV_H))
            .px(12.0)
            .py(6.0)
            .gap(12.0)
            .center_y()
            .child(icon(NAV_ICON, icon_ink))
            .child(
                text(label)
                    .font(rune::TextStyle {
                        weight: 600.0,
                        ..type_menu()
                    })
                    .color(ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            ),
    );
    focus_rings(item, NAV_ITEM_RADIUS)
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
    pub compact_nav: Option<El>,
    pub page: Page,
    pub close_key: &'static str,
    pub close_label: &'static str,
}

fn sidebar_head(prefix: &'static str, title: &'static str) -> El {
    row().w_full().h(scaled(TITLE_H)).px(12.0).center_y().child(
        text(title)
            .key(format!("{prefix}-sidebar-title"))
            .font(type_title())
            .color(FG)
            .truncate(),
    )
}

pub(crate) fn sheet_with_escape(
    s: &AppState,
    spec: Sheet,
    close: impl Fn(&mut AppState) + Clone + 'static,
    escape: impl Fn(&mut AppState) + 'static,
) -> El {
    let prefix = spec.prefix;
    let close_btn = close_group(spec.close_key, spec.close_label, close.clone());
    let (w, h) = sheet_size(s);
    let catcher = close;
    exo_kit::settings_sheet(exo_kit::SettingsSheet {
        prefix,
        key: spec.key.to_string(),
        label: spec.title,
        size: (w, h),
        head: sidebar_head(prefix, spec.title),
        search: spec.search,
        nav: spec.nav,
        compact_nav: spec.compact_nav,
        foot: None,
        page: exo_kit::SettingsPage {
            key: spec.page.pane,
            title: spec.page.title,
            action: spec.page.action,
            body: spec.page.body,
        },
        close: close_btn,
        pad: exo_kit::SettingsSheetPad::default(),
        on_scrim: Rc::new(move |s: &mut AppState| catcher(s)),
        on_escape: Rc::new(escape),
    })
}

pub(crate) fn section_head(title: &str, action: Option<El>) -> El {
    section_head_keyed(format!("set-sec-head-{title}"), title, action)
}

pub(crate) fn settings_card() -> El {
    col().w_full()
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

fn step_button(
    key: String,
    label: String,
    glyph: &'static str,
    live: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    exo_kit::IconBtn::quiet(key, label, text(glyph).font(type_control()).color(FG))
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
        .gap(CONTROL_GAP)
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
        .gap(CONTROL_GAP)
        .flex_wrap()
        .children(choices.into_iter().map(chip))
}

pub(crate) fn chips_width(choices: &[Choice]) -> f32 {
    choices.iter().map(Choice::width).sum::<f32>()
        + CONTROL_GAP * choices.len().saturating_sub(1) as f32
}

pub(crate) fn choice_row(label: &str, detail: Option<&str>, choices: Vec<Choice>) -> El {
    let r = SetRow::new(label).detail(detail);
    if chips_width(&choices) > CHOICE_INLINE_MAX_W {
        r.build_stacked(chips(choices))
    } else {
        r.control(
            row()
                .gap(CONTROL_GAP)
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
                .child(section_head(title, action))
                .child(card),
            title: title.to_string(),
        }
    }

    pub fn into_el(self) -> El {
        self.el
    }

    pub fn head_key(&self) -> String {
        format!("set-sec-head-{}", self.title)
    }
}

pub(crate) fn group(title: &str, rows: Vec<El>) -> Group {
    Group::card(title, None, rows_of(rows))
}

pub(crate) fn stack(groups: Vec<Group>) -> El {
    col()
        .w_full()
        .gap(SECTION_SPACE)
        .children(groups.into_iter().map(|g| g.el))
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::discord_state::{DiscordSettingsPage, DiscordState};
    use crate::settings_state::SettingsSection;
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
        s.switch_room(Room::Music);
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

    fn selected_row(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(key) && e.item_selected && e.fill.a > 0.0 && !e.inert)
    }

    #[test]
    fn settings_surfaces_keep_their_own_frame() {
        for size in SIZES {
            let app = settled(app_settings(SettingsSection::General), size);
            let dc = settled(discord_settings(DiscordSettingsPage::Voice), size);
            let a_sheet = rect(&app, "settings-modal");
            let d_sheet = rect(&dc, "dc-settings-modal");
            assert!(
                a_sheet[1] >= exo_kit::TOP_BAR_H,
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
            let close = rel(rect(&app, "settings-back"), a_sheet);
            let title = rel(rect(&app, "settings-page-title"), a_sheet);
            assert!(
                (a_sheet[2] - (close[0] + close[2]) - exo_kit::SETTINGS_CONTENT_PAD_END).abs()
                    <= 1.0
                    && (close[1] + close[3] * 0.5 - (title[1] + title[3] * 0.5)).abs() <= 1.0,
                "close sits in the top-right corner, on the title's line: {close:?} {title:?}"
            );
            let column = rect(&app, "settings-column");
            assert!(
                column[2] <= exo_kit::SETTINGS_COLUMN_MAX_W + 0.5,
                "{column:?}"
            );

            let want_w = 1400.0_f32.min(size.0 - 48.0);
            let want_h = 1296.0_f32.min(size.1 - exo_kit::TOP_BAR_H - 48.0);
            assert!(
                (d_sheet[2] - want_w).abs() <= 1.0 && (d_sheet[3] - want_h).abs() <= 1.0,
                "discord sheet {d_sheet:?} wants {want_w}x{want_h}"
            );
            assert!(
                ((d_sheet[0] + d_sheet[2] * 0.5) - size.0 * 0.5).abs() <= 1.0
                    && (d_sheet[1]
                        - (exo_kit::TOP_BAR_H + (size.1 - exo_kit::TOP_BAR_H - d_sheet[3]) * 0.5
                            - 2.0))
                        .abs()
                        <= 1.0,
                "discord sheet sits like Phoenix's window-centred sheet, 2 above the room centre: {d_sheet:?}"
            );
            let sidebar = rect(&dc, "dc-set-sidebar");
            assert!((sidebar[2] - 253.0).abs() <= 0.5, "sidebar {sidebar:?}");
            let nav = rect(&dc, "dc-set-nav-voice");
            let next = rect(&dc, "dc-set-nav-chat");
            assert!(
                (nav[3] - 36.0).abs() <= 0.5 && (next[1] - (nav[1] + nav[3]) - 4.0).abs() <= 0.5,
                "nav rows {nav:?} {next:?}"
            );
            assert!(
                selected_row(&dc, "dc-set-nav-voice"),
                "the selected page fills its own nav row"
            );
            let d_close = rel(rect(&dc, "dc-set-close"), d_sheet);
            assert!(
                d_close[2] <= 34.0 && d_close[2] >= 30.0,
                "close {d_close:?}"
            );
            let d_column = rect(&dc, "dc-set-column");
            assert!(
                d_column[2] <= exo_kit::SETTINGS_COLUMN_MAX_W + 0.5,
                "{d_column:?}"
            );

            let head = rect(&dc, "set-sec-head-Devices");
            assert!(
                (head[0] - d_column[0]).abs() <= 1.0,
                "row inset {head:?} in {d_column:?}"
            );
            let select = rect(&dc, "dc-in-select");
            assert!(
                (select[3] - 34.0).abs() <= 0.5
                    && select[0] + select[2] <= d_column[0] + d_column[2] + 0.5,
                "dropdown {select:?} in {d_column:?}"
            );
            assert!(app.presented("settings-nav-pill").is_some());
            assert!(
                selected_row(&dc, "dc-set-nav-voice"),
                "the selected page fills its own nav row"
            );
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
            let dc_first = rect(
                &settled(discord_settings(DiscordSettingsPage::Voice), size),
                "dc-settings-modal",
            );
            for page in DiscordSettingsPage::ALL {
                let rt = settled(discord_settings(page), size);
                same(
                    rect(&rt, "dc-settings-modal"),
                    dc_first,
                    &format!("{page:?}"),
                );
                assert!(
                    selected_row(&rt, page.key()),
                    "{page:?} must mark its own nav row"
                );
            }
        }
    }

    #[test]
    fn selected_chip_is_solid_ink_and_others_take_the_control_fill() {
        let rt = settled(
            discord_settings(DiscordSettingsPage::Chat),
            (1920.0, 2200.0),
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
        assert!(fill("dc-set-density-0").iter().any(ink), "selected is ink");
        assert!(
            !fill("dc-set-density-1").iter().any(ink),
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

    const ANY_RESOLUTION: [(u32, u32, f32); 9] = [
        (640, 400, 1.0),
        (1280, 720, 1.0),
        (1366, 768, 1.0),
        (1600, 900, 1.0),
        (1920, 1080, 1.0),
        (2560, 1440, 1.0),
        (3440, 1440, 1.0),
        (3840, 2160, 1.0),
        (900, 1400, 1.0),
    ];

    fn settled_at(state: AppState, (w, h): (u32, u32), scale: f32) -> Runtime<AppState> {
        let mut rt = Runtime::new(
            state,
            shell::view,
            (w as f32, h as f32),
            Env::new(true, scale),
        );
        rt.set_system_reduced_motion(true);
        for step in 0..4 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        rt
    }

    #[test]
    fn settings_pages_fit_the_any_resolution_list() {
        for (w, h, scale) in ANY_RESOLUTION {
            for sec in SettingsSection::ALL {
                let rt = settled_at(app_settings(sec), (w, h), scale);
                crate::menus::fit::assert_fits(&rt, "settings-modal", w, h, scale);
                let tag = format!("{sec:?} at {w}x{h}@{scale}");
                let sheet = rect(&rt, "settings-modal");
                let want = exo_kit::settings_sheet_size(w as f32, h as f32);
                assert!(
                    (sheet[2] - want.0).abs() <= 1.0 && (sheet[3] - want.1).abs() <= 1.0,
                    "{tag}: {sheet:?} wants {want:?}"
                );
                assert!(
                    sheet[1] >= exo_kit::TOP_BAR_H - 0.5 && sheet[1] + sheet[3] <= h as f32,
                    "{tag}: {sheet:?} leaves the window"
                );
                assert!(
                    (sheet[0] + sheet[2] * 0.5 - w as f32 * 0.5).abs() <= 1.0,
                    "{tag}: off centre {sheet:?}"
                );
                let pane = rect(&rt, "settings-pane");
                match rt.presented("settings-sidebar") {
                    Some((side, _)) => {
                        assert!(
                            (side[2] + pane[2] - sheet[2]).abs() <= 1.0,
                            "{tag}: sidebar {side:?} and pane {pane:?} in {sheet:?}"
                        );
                        assert!(pane[0] >= side[0] + side[2] - 1.0, "{tag}: panes overlap");
                    }
                    None => assert!(
                        (pane[2] - sheet[2]).abs() <= 1.0,
                        "{tag}: the compact pane fills the sheet {pane:?} in {sheet:?}"
                    ),
                }
                let title = rect(&rt, "settings-page-title");
                assert!(
                    title[0] >= pane[0] - 0.5 && title[0] + title[2] <= pane[0] + pane[2] + 0.5,
                    "{tag}: title {title:?} in {pane:?}"
                );
                let close = rect(&rt, "settings-back");
                assert!(
                    close[2] >= 28.0 && close[3] >= 28.0,
                    "{tag}: close target {close:?}"
                );
                assert!(
                    close[1] >= title[1] - 0.5 && close[1] + close[3] <= title[1] + title[3] + 1.0,
                    "{tag}: close {close:?} on the title line {title:?}"
                );
            }
        }
    }

    #[test]
    fn settings_sheet_widens_without_shrinking_and_rows_keep_one_control_column() {
        let right = |r: [f32; 4]| r[0] + r[2];
        let mut last = 0.0_f32;
        for w in (640..=3840).step_by(80) {
            let rt = settled(app_settings(SettingsSection::General), (w as f32, 1440.0));
            let sheet = rect(&rt, "settings-modal");
            assert!(
                sheet[2] + 0.5 >= last,
                "the sheet narrows at {w}: {} after {last}",
                sheet[2]
            );
            assert!(
                sheet[2] <= exo_kit::SETTINGS_SHEET_W_MAX + 0.5,
                "sheet {sheet:?}"
            );
            last = sheet[2];
            let select = rect(&rt, "set-text-size-select");
            let toggle = rect(&rt, "set-start-win");
            let backup = rect(&rt, "set-backup-now");
            assert!(
                (right(select) - right(toggle)).abs() <= 1.0
                    && (right(toggle) - right(backup)).abs() <= 1.0,
                "at {w}: {select:?} {toggle:?} {backup:?} do not share a column"
            );
        }
    }

    #[test]
    fn compact_settings_nav_switches_pages_in_a_640_window() {
        let mut rt = settled_at(app_settings(SettingsSection::General), (640, 400), 1.0);
        assert!(
            rt.presented("settings-sidebar").is_none(),
            "the sidebar collapses below 720 wide"
        );
        let chip = format!("{}-compact", SettingsSection::Library.key());
        let (x, y) = rt.find(&chip).expect("compact chip");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
        rt.settle_all();
        assert_eq!(rt.state.pc.settings_section, SettingsSection::Library);
        crate::menus::fit::assert_fits(&rt, "settings-modal", 640, 400, 1.0);
    }

    #[test]
    fn settings_search_and_nav_keep_minimum_targets() {
        let mut s = app_settings(SettingsSection::General);
        s.pc.settings_query = rune::TextEdit::new("update");
        let rt = settled_at(s, (1280, 720), 1.0);
        crate::menus::fit::assert_fits(&rt, "settings-modal", 1280, 720, 1.0);
        let clear = rect(&rt, "settings-search-clear");
        assert!(clear[2] >= 28.0 && clear[3] >= 28.0, "clear {clear:?}");
        let nav = rect(&rt, SettingsSection::Library.key());
        assert!(nav[3] >= 28.0, "nav target {nav:?}");
        let hit = rect(&rt, "set-hit-downloads-auto-update-surface");
        assert!(hit[3] >= 28.0, "search row {hit:?}");
    }

    #[test]
    fn settings_nav_foot_names_the_version_and_its_update_state() {
        let latest = || {
            let mut s = app_settings(SettingsSection::General);
            s.settings.app_version = Some("4.2.0".into());
            s.pc.update_check = Some(
                serde_json::from_value(serde_json::json!({
                    "ok": true, "alreadyLatest": true, "current": "4.2.0"
                }))
                .expect("update check decodes"),
            );
            s
        };
        let rt = settled_at(latest(), (1280, 720), 1.0);
        let sheet = rect(&rt, "settings-modal");
        let foot = rect(&rt, "settings-version");
        assert!(
            foot[1] + foot[3] <= sheet[1] + sheet[3] - 4.0,
            "foot {foot:?} in {sheet:?}"
        );
        let words: Vec<String> = rt
            .elements()
            .iter()
            .filter_map(|e| e.text.clone())
            .collect();
        assert!(words.iter().any(|w| w == "Exo 4.2.0"), "{words:?}");
        assert!(words.iter().any(|w| w == "Up to date"), "{words:?}");
        assert!(rt.presented("settings-version-update").is_none());

        let mut s = latest();
        s.pc.update_check = Some(
            serde_json::from_value(serde_json::json!({
                "ok": true, "updateAvailable": true, "current": "4.2.0", "latest": "4.3.0"
            }))
            .expect("update check decodes"),
        );
        let rt = settled_at(s, (1280, 720), 1.0);
        let words: Vec<String> = rt
            .elements()
            .iter()
            .filter_map(|e| e.text.clone())
            .collect();
        assert!(words.iter().any(|w| w == "Update available"), "{words:?}");
        let update = rect(&rt, "settings-version-update");
        assert!(update[2] >= 28.0 && update[3] >= 28.0, "update {update:?}");
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_settings_proof() {
        use rune::render::{Gpu, Offscreen};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let mut capture = |name: String, state: AppState, (w, h): (u32, u32)| {
            let mut rt = Runtime::new(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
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
        for size in [(1920u32, 1080u32), (1280u32, 720u32), (2560u32, 1440u32)] {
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
