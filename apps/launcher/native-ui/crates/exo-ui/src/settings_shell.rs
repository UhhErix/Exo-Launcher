use crate::state::AppState;
use exo_kit::{
    Btn, SECTION_GAP_COMPACT, SECTION_HEAD_TO_ROWS, close_group, section_head_keyed,
    switch_pill_keyed,
};
use rune::{El, col};

use std::rc::Rc;

pub(crate) use exo_kit::{
    SetRow, controls, divider, row_note, rows_of, set_row, slider_control, text_field_for,
};

const SECTION_SPACE: f32 = SECTION_GAP_COMPACT;

pub(crate) fn sheet_size(s: &AppState) -> (f32, f32) {
    exo_kit::settings_sheet_size(s.chrome.top_bar_width, s.chrome.window_height)
}

pub(crate) fn set_btn(key: impl Into<String>, label: impl Into<String>, icon: Option<El>) -> El {
    Btn::quiet(key, label).on_art(true).icon_opt(icon).build()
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
    pub foot: El,
    pub page: Page,
    pub close_key: &'static str,
    pub close_label: &'static str,
}

fn sidebar_head(prefix: &'static str, title: &'static str) -> El {
    exo_kit::settings_sidebar_head(format!("{prefix}-sidebar-title"), title)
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
        foot: Some(spec.foot),
        page: exo_kit::SettingsPage {
            key: spec.page.pane,
            title: spec.page.title,
            action: spec.page.action,
            body: spec.page.body,
        },
        close: close_btn,
        pad: exo_kit::SettingsSheetPad::default(),
        reduce_motion: s.effective_reduce_motion(),
        on_scrim: Rc::new(move |s: &mut AppState| catcher(s)),
        on_escape: Rc::new(escape),
    })
}

pub(crate) fn section_head(title: &str, action: Option<El>) -> El {
    section_head_keyed(format!("set-sec-head-{title}"), title, action)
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

pub(crate) struct Group {
    title: String,
    action: Option<El>,
    card: El,
}

impl Group {
    pub fn card(title: &str, action: Option<El>, card: El) -> Self {
        Self {
            title: title.to_string(),
            action,
            card,
        }
    }

    pub fn into_el(self) -> El {
        if self.title.is_empty() {
            return col().w_full().child(self.card);
        }
        col()
            .w_full()
            .gap(SECTION_HEAD_TO_ROWS)
            .child(section_head(&self.title, self.action))
            .child(self.card)
    }

    pub fn head_key(&self) -> String {
        format!("set-sec-head-{}", self.title)
    }
}

pub(crate) fn group(title: &str, rows: Vec<El>) -> Group {
    Group::card(title, None, rows_of(rows))
}

/// A page's first rows, straight under the page title: a heading there would only repeat it.
pub(crate) fn untitled(rows: Vec<El>) -> Group {
    group("", rows)
}

pub(crate) fn stack(groups: Vec<Group>) -> El {
    col()
        .w_full()
        .gap(SECTION_SPACE)
        .children(groups.into_iter().map(Group::into_el))
}

#[cfg(test)]
pub(crate) mod tests {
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
    fn settings_surfaces_keep_their_own_frame() {
        for size in SIZES {
            let app = settled(app_settings(SettingsSection::General), size);
            let a_sheet = rect(&app, "settings-modal");
            let (view_w, view_h) = app.viewport();
            assert!(
                a_sheet[1] >= exo_kit::TOP_BAR_H,
                "{a_sheet:?} under the bar"
            );
            assert!(
                a_sheet[1] + a_sheet[3] <= view_h,
                "{a_sheet:?} leaves {size:?}"
            );
            assert!(
                ((a_sheet[0] + a_sheet[2] * 0.5) - view_w * 0.5).abs() <= 1.0,
                "centered {a_sheet:?}"
            );
            let close = rel(rect(&app, "settings-back"), a_sheet);
            let title = rel(rect(&app, "settings-page-title"), a_sheet);
            assert!(
                (a_sheet[2]
                    - (close[0] + close[2])
                    - (exo_kit::SETTINGS_CONTENT_PAD_END - exo_kit::CLOSE_OPTICAL_INSET))
                    .abs()
                    <= 1.0
                    && (close[1] + close[3] * 0.5 - (title[1] + title[3] * 0.5)).abs() <= 1.0,
                "close sits in the top-right corner, on the title's line: {close:?} {title:?}"
            );
            let column = rect(&app, "settings-column");
            assert!(
                column[2] <= exo_kit::SETTINGS_COLUMN_MAX_W + 0.5,
                "{column:?}"
            );
            assert!(app.presented("settings-nav-pill").is_some());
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
        }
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
                let (view_w, view_h) = rt.viewport();
                let want = exo_kit::settings_sheet_size(view_w, view_h);
                assert!(
                    (sheet[2] - want.0).abs() <= 1.0 && (sheet[3] - want.1).abs() <= 1.0,
                    "{tag}: {sheet:?} wants {want:?}"
                );
                assert!(
                    sheet[1] >= exo_kit::TOP_BAR_H - 0.5 && sheet[1] + sheet[3] <= view_h,
                    "{tag}: {sheet:?} leaves the window"
                );
                assert!(
                    (sheet[0] + sheet[2] * 0.5 - view_w * 0.5).abs() <= 1.0,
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
            // On screen the sheet is its width times the zoom: it never narrows as the window widens.
            let on_screen = sheet[2] * rt.zoom();
            assert!(
                on_screen + 0.5 >= last,
                "the sheet narrows at {w}: {on_screen} after {last}"
            );
            assert!(
                sheet[2] <= exo_kit::SETTINGS_SHEET_W_MAX + 0.5,
                "sheet {sheet:?}"
            );
            last = on_screen;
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
    fn settings_rows_share_one_height() {
        let mid = |r: [f32; 4]| r[1] + r[3] * 0.5;
        let rt = settled(app_settings(SettingsSection::General), (1920.0, 1080.0));
        let step = mid(rect(&rt, "set-start-win")) - mid(rect(&rt, "set-text-size-select"));
        assert!(
            (step - exo_kit::SETTINGS_ROW_H).abs() <= 0.5,
            "one row and its hairline are {step}"
        );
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
            s.settings.app_version = Some("0.1.0".into());
            s.pc.update_check = Some(
                serde_json::from_value(serde_json::json!({
                    "ok": true, "alreadyLatest": true, "current": "0.1.0"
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
        assert!(
            words.iter().any(|w| w == "Exo Launcher Beta 0.1.0"),
            "{words:?}"
        );
        assert!(words.iter().any(|w| w == "Up to date"), "{words:?}");
        assert!(rt.presented("settings-version-update").is_none());

        let mut s = latest();
        s.pc.update_check = Some(
            serde_json::from_value(serde_json::json!({
                "ok": true, "updateAvailable": true, "current": "0.1.0", "latest": "0.1.1"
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
    fn settings_sheet_edge_wraps_both_columns_with_divider_between_them() {
        let mut proof = exo_kit::proof::Proof::new();
        let peak_in_strip = |buf: &[u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32| -> u8 {
            let mut peak = 0u8;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    peak = peak.max(buf[i]).max(buf[i + 1]).max(buf[i + 2]);
                }
            }
            peak
        };
        for (w, h) in [(1920u32, 1080u32), (2560u32, 1440u32)] {
            let mut rt = settled_at(app_settings(SettingsSection::Library), (w, h), 1.0);
            let sheet = rect(&rt, "settings-modal");
            let side = rect(&rt, "settings-sidebar");
            let px = proof.render(&mut rt, (w, h));
            // Layout is in view points; the pixels are the window's, at the zoom.
            let k = rt.env().scale;
            let at = |v: f32| (v * k).round() as u32;

            let sx = at(sheet[0]);
            let sy = at(sheet[1]);
            let sr = at(sheet[0] + sheet[2]);
            let sb = at(sheet[1] + sheet[3]);
            let mid_y = at(sheet[1] + sheet[3] * 0.5);
            let side_mid_x = at(side[0] + side[2] * 0.5);
            let pane_mid_x = at(side[0] + side[2] + 120.0);
            let div_x = at(side[0] + side[2]);

            let left_edge = peak_in_strip(&px, w, sx, mid_y - 2, sx + 2, mid_y + 2);
            let top_left_edge = peak_in_strip(&px, w, side_mid_x - 4, sy, side_mid_x + 4, sy + 2);
            let bottom_left_edge = peak_in_strip(
                &px,
                w,
                side_mid_x - 4,
                sb.saturating_sub(2),
                side_mid_x + 4,
                sb,
            );
            let right_edge = peak_in_strip(&px, w, sr.saturating_sub(2), mid_y - 2, sr, mid_y + 2);
            let top_right_edge = peak_in_strip(&px, w, pane_mid_x - 4, sy, pane_mid_x + 4, sy + 2);
            let divider_edge = peak_in_strip(&px, w, div_x, mid_y - 2, div_x + 2, mid_y + 2);

            assert!(
                left_edge >= 12
                    && top_left_edge >= 12
                    && bottom_left_edge >= 12
                    && right_edge >= 12
                    && top_right_edge >= 12
                    && divider_edge >= 12,
                "{w}x{h} settings sheet edge must wrap both columns with hairline between: left={left_edge} top_left={top_left_edge} bottom_left={bottom_left_edge} right={right_edge} top_right={top_right_edge} div={divider_edge}"
            );
        }
    }
}
