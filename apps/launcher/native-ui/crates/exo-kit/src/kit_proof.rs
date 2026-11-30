use crate::button::{Btn, BtnKind, BtnSize, Chip, IconBtn, chip, chip_row, spinner};
use crate::components::{
    BadgeTone, Switch, SwitchSize, activity_bar, amoled_card, danger_button, danger_button_dyn,
    filter_pill, glass_button, glass_button_dyn, glass_button_opt, glass_icon_circle,
    glass_icon_circle_opt, nav_tab, primary_button, primary_button_dyn, progress_bar,
    progress_bar_fill, progress_bar_indeterminate, setting_row, status_badge, status_dot, switch,
    switch_pill_keyed,
};
use crate::glass::{EXO_GLASS_POLICY, ExoGlass};
use crate::icons::{
    icon_check, icon_close, icon_play, icon_plus, icon_refresh, icon_settings, icon_sliders,
    icon_trash,
};
use crate::layout::{
    EmptyTone, ListRow, SetRow, card_of, controls, empty_state, list_card, modal_host, page_card,
    page_frame, page_title, search_field, value_row,
};
use crate::menu::{ContextMenuSpec, MenuAnchor, MenuEntry, MenuItem, context_menu_layers};
use crate::select::{
    SelectMenuSpec, SelectOption, SelectTrigger, select_menu_layers, select_trigger,
};
use crate::tokens::{
    BG, BTN_H, BTN_H_COMPACT, CARD_PAD_X, CARD_PAD_Y, CHIP_H, FG, FOCUS_RING_OFFSET,
    FOCUS_RING_WIDTH, FONT_FAMILIES, FONTS, ICON_BTN_SIZE, ICON_BTN_SIZE_COMPACT, MENU_ROW_MIN_H,
    PAGE_GAP, PAGE_GUTTER, PAGE_TOP, PRIMARY_FG, PROGRESS_H, RADIUS_CARD, RADIUS_PANEL, ROW_GAP,
    ROW_MIN_H, ROW_PAD_X, SEARCH_FIELD_H, SPRING_BASE, SPRING_FLIGHT, SPRING_INTRO, SPRING_MOVE,
    SPRING_POPOVER, SPRING_PRESS, SPRING_QUICK, SPRING_SMOOTH, SPRING_SNAPPY, SWITCH_COMPACT_HIT_H,
    SWITCH_COMPACT_W, SWITCH_H, SWITCH_W, TITLEBAR_HEIGHT, bad, fg_muted, focus_ring_color, hex,
    scaled, track_fill, type_body, type_first_run, type_section, type_small,
};
use rune::render::{Gpu, KIND_LIQUID_GLASS, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};
use rune::{
    Align, Color, Cx, El, Env, Key, KeyEvent, Mods, Runtime, Spring, TextEdit, TextStyle, col, el,
    row, text,
};
use std::path::PathBuf;
use std::rc::Rc;

fn runtime_with_geist<S: 'static>(
    state: S,
    view: fn(&S, &mut Cx<S>) -> El,
    viewport: (f32, f32),
) -> Runtime<S> {
    let text_sys = rune::text::TextSystem::for_window(FONTS, FONT_FAMILIES);
    let mut rt = Runtime::with_text(state, view, viewport, Env::new(true, 1.0), text_sys);
    rt.set_max_backdrop_blurs(crate::tokens::EXO_MAX_BACKDROP_BLURS);
    rt.set_glass_policy(EXO_GLASS_POLICY);
    rt
}

fn settle<S: 'static>(rt: &mut Runtime<S>) {
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(2.0 / 60.0);
    rt.settle_all();
    rt.frame(3.0 / 60.0);
}

fn settle_at<S: 'static>(rt: &mut Runtime<S>, t: &mut f64) {
    *t += 1.0 / 60.0;
    rt.frame(*t);
    rt.settle_all();
    *t += 1.0 / 60.0;
    rt.frame(*t);
}

fn rect<S: 'static>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing presented key {key}"))
        .0
}

fn fills_at<S: 'static>(rt: &Runtime<S>, r: [f32; 4]) -> Vec<[f32; 4]> {
    rt.instances
        .iter()
        .filter(|i| {
            (i.rect[0] - r[0]).abs() <= 0.75
                && (i.rect[1] - r[1]).abs() <= 0.75
                && (i.rect[2] - r[2]).abs() <= 0.75
                && (i.rect[3] - r[3]).abs() <= 0.75
        })
        .map(|i| i.fill)
        .collect()
}

fn has_a11y_button<S: 'static>(
    rt: &Runtime<S>,
    name: &str,
    expect_disabled: bool,
    expect_busy: bool,
) {
    let tree = rt.accessibility_tree();
    let (_, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name) && format!("{:?}", n.role()) == "Button")
        .unwrap_or_else(|| panic!("missing a11y button named {name}"));
    assert_eq!(
        node.is_disabled(),
        expect_disabled,
        "{name} disabled state mismatch"
    );
    assert_eq!(node.is_busy(), expect_busy, "{name} busy state mismatch");
}

#[derive(Default)]
struct BtnProbe {
    hits: Vec<&'static str>,
}

fn btn_probe_view(_: &BtnProbe, cx: &mut Cx<BtnProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(
                    Btn::primary("b-primary", "Save")
                        .icon(icon_check(14.0, PRIMARY_FG))
                        .on_press(|s: &mut BtnProbe| s.hits.push("primary")),
                )
                .child(
                    Btn::secondary("b-sec-still", "Rescan")
                        .icon(icon_refresh(14.0, FG))
                        .on_press(|s: &mut BtnProbe| s.hits.push("sec-still")),
                )
                .child(
                    Btn::secondary("b-sec-glass", "Floating")
                        .glass(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("sec-glass")),
                )
                .child(
                    Btn::danger("b-danger", "Delete")
                        .icon(icon_trash(14.0, bad()))
                        .on_press(|s: &mut BtnProbe| s.hits.push("danger")),
                )
                .child(
                    Btn::quiet("b-quiet", "Cancel")
                        .on_press(|s: &mut BtnProbe| s.hits.push("quiet")),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    Btn::primary("b-compact", "Apply")
                        .compact()
                        .on_press(|s: &mut BtnProbe| s.hits.push("compact")),
                )
                .child(
                    Btn::secondary("b-disabled", "Disabled")
                        .disabled(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("disabled")),
                )
                .child(
                    Btn::primary("b-busy", "Saving")
                        .busy(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("busy")),
                )
                .child(
                    IconBtn::secondary("i-std", "Refresh devices", icon_refresh(14.0, FG))
                        .on_press(|s: &mut BtnProbe| s.hits.push("i-std")),
                )
                .child(
                    IconBtn::quiet("i-compact", "Close panel", icon_close(14.0, FG))
                        .compact()
                        .on_press(|s: &mut BtnProbe| s.hits.push("i-compact")),
                )
                .child(
                    IconBtn::secondary("i-disabled", "Disabled icon", icon_plus(14.0, FG))
                        .disabled(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("i-disabled")),
                )
                .child(
                    IconBtn::secondary("i-busy", "Busy icon", icon_refresh(14.0, FG))
                        .busy(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("i-busy")),
                ),
        )
}

#[test]
fn buttons_sizes_states_glass_opt_in_and_press_gating() {
    let mut rt = runtime_with_geist(BtnProbe::default(), btn_probe_view, (1000.0, 400.0));
    settle(&mut rt);

    for k in [
        "b-primary",
        "b-sec-still",
        "b-sec-glass",
        "b-danger",
        "b-quiet",
        "b-disabled",
        "b-busy",
    ] {
        assert_eq!(rect(&rt, k)[3], BTN_H, "{k} height");
    }
    assert_eq!(rect(&rt, "b-compact")[3], BTN_H_COMPACT);

    let i_std = rect(&rt, "i-std");
    assert_eq!((i_std[2], i_std[3]), (ICON_BTN_SIZE, ICON_BTN_SIZE));
    let i_cmp = rect(&rt, "i-compact");
    assert_eq!(
        (i_cmp[2], i_cmp[3]),
        (ICON_BTN_SIZE_COMPACT, ICON_BTN_SIZE_COMPACT)
    );

    assert!(rt.presented("b-busy-spinner").is_some());
    assert!(rt.presented("i-busy-spinner").is_some());

    assert_eq!(
        rt.liquid_glass_frame().shapes.len(),
        1,
        "only the explicit glass button should register a Liquid Glass shape"
    );
    let lg_draws = rt
        .instances
        .iter()
        .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
        .count();
    assert_eq!(lg_draws, 1);

    let (px, py) = rt.find("b-primary").expect("primary");
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.frame(1.0 / 60.0);
    let down_scale = rt.presented_pose("b-primary").expect("pose").scale();
    assert!(
        down_scale < 1.0,
        "pressing enabled button scales down: {down_scale}"
    );
    rt.pointer_up(px, py);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.hits, vec!["primary"]);

    for k in ["b-disabled", "b-busy", "i-disabled", "i-busy"] {
        let r = rect(&rt, k);
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.hits,
        vec!["primary"],
        "disabled and busy buttons must never fire on_press"
    );

    let (ix, iy) = rt.find("i-compact").expect("i-compact");
    rt.pointer_down(ix, iy);
    rt.pointer_up(ix, iy);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.hits, vec!["primary", "i-compact"]);

    has_a11y_button(&rt, "Save", false, false);
    has_a11y_button(&rt, "Refresh devices", false, false);
    has_a11y_button(&rt, "Disabled", true, false);
    has_a11y_button(&rt, "Saving", true, true);

    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.hits.len(), 3);
}

fn alias_view(_: &(), _: &mut Cx<()>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(Btn::primary("kit-pri", "Continue").build())
                .child(primary_button("alias-pri", "Continue", None))
                .child(primary_button_dyn("alias-pri-dyn", "Continue", None)),
        )
        .child(
            row()
                .gap(8.0)
                .child(Btn::secondary("kit-sec", "Back").build())
                .child(glass_button_opt("alias-sec-still", "Back", None, false))
                .child(glass_button_dyn("alias-sec-dyn", "Back", None, false))
                .child(glass_button("alias-sec-glass", "Back", None)),
        )
        .child(
            row()
                .gap(8.0)
                .child(Btn::danger("kit-dng", "Remove").build())
                .child(danger_button("alias-dng", "Remove", None))
                .child(danger_button_dyn("alias-dng-dyn", "Remove", None)),
        )
        .child(
            row()
                .gap(8.0)
                .child(IconBtn::secondary("kit-ic", "Settings", icon_settings(14.0, FG)).build())
                .child(glass_icon_circle_opt(
                    "alias-ic-still",
                    "Settings",
                    ICON_BTN_SIZE,
                    icon_settings(14.0, FG),
                    false,
                ))
                .child(glass_icon_circle(
                    "alias-ic-glass",
                    "Settings",
                    36.0,
                    icon_settings(14.0, FG),
                )),
        )
}

#[test]
fn button_aliases_match_shared_button() {
    let mut rt = runtime_with_geist((), alias_view, (800.0, 320.0));
    settle(&mut rt);

    let same_size = |a: &str, b: &str| {
        let ra = rect(&rt, a);
        let rb = rect(&rt, b);
        assert!(
            (ra[2] - rb[2]).abs() <= 0.5,
            "{a} vs {b} width: {ra:?} {rb:?}"
        );
        assert!(
            (ra[3] - rb[3]).abs() <= 0.5,
            "{a} vs {b} height: {ra:?} {rb:?}"
        );
    };
    same_size("kit-pri", "alias-pri");
    same_size("kit-pri", "alias-pri-dyn");
    same_size("kit-sec", "alias-sec-still");
    same_size("kit-sec", "alias-sec-dyn");
    same_size("kit-sec", "alias-sec-glass");
    same_size("kit-dng", "alias-dng");
    same_size("kit-dng", "alias-dng-dyn");
    same_size("kit-ic", "alias-ic-still");

    let glass_ic = rect(&rt, "alias-ic-glass");
    assert_eq!((glass_ic[2], glass_ic[3]), (36.0, 36.0));

    assert_eq!(
        fills_at(&rt, rect(&rt, "kit-pri")),
        fills_at(&rt, rect(&rt, "alias-pri"))
    );
    assert_eq!(
        fills_at(&rt, rect(&rt, "kit-sec")),
        fills_at(&rt, rect(&rt, "alias-sec-still"))
    );
    assert_eq!(
        fills_at(&rt, rect(&rt, "kit-dng")),
        fills_at(&rt, rect(&rt, "alias-dng"))
    );
    assert_eq!(
        rt.liquid_glass_frame().shapes.len(),
        2,
        "only glass_button and glass_icon_circle should use backdrop glass"
    );
}

#[derive(Default)]
struct ChipProbe {
    picked: usize,
    disabled_clicked: bool,
}

fn chip_view(s: &ChipProbe, _: &mut Cx<ChipProbe>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(chip_row([
            Chip::new("c-0", "Auto", s.picked == 0).on_press(|st: &mut ChipProbe| st.picked = 0),
            Chip::new("c-1", "Manual", s.picked == 1).on_press(|st: &mut ChipProbe| st.picked = 1),
            Chip::new("c-2", "Locked", false)
                .disabled(true)
                .on_press(|st: &mut ChipProbe| st.disabled_clicked = true),
        ]))
        .child(
            row()
                .gap(6.0)
                .child(chip("c-fn-on", "All", true))
                .child(filter_pill("fp-on", "All", true))
                .child(filter_pill("fp-off", "Installed", false)),
        )
}

#[test]
fn chips_and_filter_pill_share_metrics_and_ink_selection() {
    let mut rt = runtime_with_geist(ChipProbe::default(), chip_view, (800.0, 240.0));
    settle(&mut rt);

    for k in ["c-0", "c-1", "c-2", "c-fn-on", "fp-on", "fp-off"] {
        assert_eq!(rect(&rt, k)[3], CHIP_H, "{k} height");
    }
    assert_eq!(rect(&rt, "c-fn-on")[2], rect(&rt, "fp-on")[2]);

    let is_fg = |c: &[f32; 4]| {
        (c[0] - FG.r).abs() < 0.02
            && (c[1] - FG.g).abs() < 0.02
            && (c[2] - FG.b).abs() < 0.02
            && c[3] > 0.95
    };
    assert!(fills_at(&rt, rect(&rt, "c-0")).iter().any(is_fg));
    assert!(!fills_at(&rt, rect(&rt, "c-1")).iter().any(is_fg));
    assert!(fills_at(&rt, rect(&rt, "fp-on")).iter().any(is_fg));
    assert!(!fills_at(&rt, rect(&rt, "fp-off")).iter().any(is_fg));

    let (x1, y1) = rt.find("c-1").expect("c-1");
    rt.pointer_down(x1, y1);
    rt.pointer_up(x1, y1);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.picked, 1);

    let r2 = rect(&rt, "c-2");
    rt.pointer_down(r2[0] + r2[2] * 0.5, r2[1] + r2[3] * 0.5);
    rt.pointer_up(r2[0] + r2[2] * 0.5, r2[1] + r2[3] * 0.5);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.disabled_clicked);
}

fn row_wrap_view(_: &(), _: &mut Cx<()>) -> El {
    let long_title = "Automatically synchronize spatial audio equalization profiles across every connected USB DAC and wireless headset";
    let long_detail = "When this option is enabled, Exo monitors device arrival events and reapplies the matching calibration profile without interrupting active audio streams or game sessions.";
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(20.0)
        .gap(16.0)
        .child(
            el().w(420.0).child(
                list_card(
                    Some("Audio devices"),
                    Some(Btn::secondary("lc-action", "Rescan").compact().build()),
                    vec![
                        ListRow::new("Short row")
                            .key("row-short")
                            .control(Btn::secondary("ctrl-short", "Test").build())
                            .build(),
                        SetRow::new(long_title)
                            .key("row-long")
                            .detail(Some(long_detail))
                            .control(controls(vec![
                                Btn::secondary("ctrl-a", "Reset").compact().build(),
                                Btn::primary("ctrl-b", "Apply").compact().build(),
                            ]))
                            .build(),
                        ListRow::new("With icon and long description")
                            .key("row-icon")
                            .icon(icon_sliders(16.0, FG))
                            .detail(Some(long_detail))
                            .control(switch_pill_keyed("ctrl-sw", "Toggle", true))
                            .build(),
                    ],
                )
                .key("wrap-card"),
            ),
        )
        .child(row().key("ref-controls").child(controls(vec![
            Btn::secondary("ref-a", "Reset").compact().build(),
            Btn::primary("ref-b", "Apply").compact().build(),
        ])))
        .child(setting_row(
            "Alias row",
            "Thin alias delegates to ListRow",
            Btn::quiet("alias-row-btn", "Open").build(),
        ))
}

#[test]
fn list_row_wraps_long_text_and_control_keeps_its_place() {
    let mut rt = runtime_with_geist((), row_wrap_view, (800.0, 720.0));
    settle(&mut rt);

    let card = rect(&rt, "wrap-card");
    let short = rect(&rt, "row-short");
    assert!(
        short[3] >= ROW_MIN_H - 0.5,
        "row minimum height is 56: got {short:?}"
    );

    let short_ctrl = rect(&rt, "ctrl-short");
    assert!(
        ((short_ctrl[0] + short_ctrl[2]) - (card[0] + card[2] - ROW_PAD_X)).abs() <= 1.0,
        "control aligns to right inner edge: ctrl={short_ctrl:?} card={card:?}"
    );

    let long_row = rect(&rt, "row-long");
    assert!(
        long_row[3] > ROW_MIN_H + 20.0,
        "long text should wrap onto multiple lines: {long_row:?}"
    );

    let label_r = rect(&rt, "row-long-label");
    let sub_r = rect(&rt, "row-long-sub");
    let ctrl_a = rect(&rt, "ctrl-a");
    let ctrl_b = rect(&rt, "ctrl-b");
    let ref_a = rect(&rt, "ref-a");
    let ref_b = rect(&rt, "ref-b");

    assert!(
        label_r[0] + label_r[2] <= ctrl_a[0] - ROW_GAP + 1.0,
        "title must not run under controls: label={label_r:?} ctrl={ctrl_a:?}"
    );
    assert!(
        sub_r[0] + sub_r[2] <= ctrl_a[0] - ROW_GAP + 1.0,
        "detail must not run under controls: sub={sub_r:?} ctrl={ctrl_a:?}"
    );
    assert!(
        (ctrl_a[2] - ref_a[2]).abs() <= 0.5 && (ctrl_b[2] - ref_b[2]).abs() <= 0.5,
        "controls must keep their natural width: got ({}, {}) vs ref ({}, {})",
        ctrl_a[2],
        ctrl_b[2],
        ref_a[2],
        ref_b[2]
    );
    assert!(
        ((ctrl_b[0] + ctrl_b[2]) - (card[0] + card[2] - ROW_PAD_X)).abs() <= 1.0,
        "rightmost control stays pinned to right inner edge: {ctrl_b:?} card={card:?}"
    );

    let icon_sub = rect(&rt, "row-icon-sub");
    let sw = rect(&rt, "ctrl-sw");
    assert!(
        icon_sub[0] + icon_sub[2] <= sw[0] - ROW_GAP + 1.0,
        "icon row detail must not overlap switch: sub={icon_sub:?} sw={sw:?}"
    );

    let lc_act = rect(&rt, "lc-action");
    assert!(
        ((lc_act[0] + lc_act[2]) - (card[0] + card[2] - CARD_PAD_X)).abs() <= 1.0,
        "card action aligns to right CARD_PAD_X edge: {lc_act:?} card={card:?}"
    );
}

fn page_frame_view(_: &(), _: &mut Cx<()>) -> El {
    page_frame("Storage")
        .key("pf-root")
        .title_key("pf-title")
        .status(status_badge("3 drives".into(), BadgeTone::Good).key("pf-status"))
        .action(Btn::secondary("pf-scan", "Scan space").build())
        .action(Btn::primary("pf-clean", "Clean").build())
        .child(
            page_card(
                Some("Overview"),
                Some(Btn::quiet("pc-more", "Details").compact().build()),
            )
            .key("pf-card")
            .child(
                text("Card content inside page_card")
                    .key("pf-card-body")
                    .font(type_body())
                    .color(fg_muted()),
            ),
        )
        .child(
            amoled_card(RADIUS_CARD)
                .key("pf-tile")
                .size(180.0, 64.0)
                .padding(12.0)
                .child(text("Tile").font(type_section()).color(FG)),
        )
        .build()
}

#[test]
fn page_frame_and_page_card_metrics_match_decisions() {
    assert_eq!(PAGE_TOP, 64.0);
    assert_eq!(PAGE_GUTTER, 24.0);
    assert_eq!(PAGE_GAP, 16.0);
    assert_eq!(ROW_MIN_H, 56.0);
    assert_eq!(MENU_ROW_MIN_H, 34.0);
    assert_eq!(BTN_H, 32.0);
    assert_eq!(BTN_H_COMPACT, 28.0);
    assert_eq!(CHIP_H, 28.0);
    assert_eq!(RADIUS_PANEL, 18.0);
    assert_eq!(RADIUS_CARD, 14.0);
    assert_eq!(CARD_PAD_X, 20.0);
    assert_eq!(CARD_PAD_Y, 16.0);

    let mut rt = runtime_with_geist((), page_frame_view, (1280.0, 720.0));
    settle(&mut rt);

    let title = rect(&rt, "pf-title");
    let status = rect(&rt, "pf-status");
    let clean = rect(&rt, "pf-clean");
    let card = rect(&rt, "pf-card");
    let body = rect(&rt, "pf-card-body");
    let more = rect(&rt, "pc-more");

    assert!(
        (title[0] - PAGE_GUTTER).abs() <= 0.5,
        "title x = PAGE_GUTTER: {title:?}"
    );
    assert!(
        title[1] >= PAGE_TOP - 1.0 && title[1] <= PAGE_TOP + 6.0,
        "title top aligns with PAGE_TOP (64): {title:?}"
    );
    assert!(
        status[0] > title[0] + title[2],
        "status chip sits beside title: title={title:?} status={status:?}"
    );
    assert!(
        ((clean[0] + clean[2]) - (1280.0 - PAGE_GUTTER)).abs() <= 1.0,
        "right action aligns to right PAGE_GUTTER: {clean:?}"
    );
    assert!(
        (card[0] - PAGE_GUTTER).abs() <= 0.5
            && (card[2] - (1280.0 - 2.0 * PAGE_GUTTER)).abs() <= 1.0,
        "card spans page gutter to gutter: {card:?}"
    );
    assert!(
        (body[0] - (card[0] + CARD_PAD_X)).abs() <= 0.5,
        "page_card horizontal padding = 20: body={body:?} card={card:?}"
    );
    assert!(
        ((more[0] + more[2]) - (card[0] + card[2] - CARD_PAD_X)).abs() <= 1.0,
        "page_card heading action right-aligned: more={more:?} card={card:?}"
    );
    assert!(rt.presented("pf-tile").is_some());
}

#[test]
fn tokens_springs_have_zero_bounce_and_type_first_run_has_no_letter_spacing() {
    for (name, spring) in [
        ("SPRING_PRESS", SPRING_PRESS),
        ("SPRING_QUICK", SPRING_QUICK),
        ("SPRING_BASE", SPRING_BASE),
        ("SPRING_SNAPPY", SPRING_SNAPPY),
        ("SPRING_POPOVER", SPRING_POPOVER),
        ("SPRING_MOVE", SPRING_MOVE),
        ("SPRING_SMOOTH", SPRING_SMOOTH),
        ("SPRING_FLIGHT", SPRING_FLIGHT),
        ("SPRING_INTRO", SPRING_INTRO),
    ] {
        assert_eq!(
            spring,
            Spring::new(spring.response(), 0.0),
            "{name} must have bounce == 0.0"
        );
    }
    assert_eq!(
        type_first_run(),
        TextStyle::new(scaled(32.0), 650.0).features(crate::tokens::OT_UI),
        "type_first_run should carry no letter spacing"
    );
}

#[derive(Default)]
struct SwitchProbe {
    std_on: bool,
    cmp_on: bool,
    disabled_hits: usize,
}

fn switch_probe_view(s: &SwitchProbe, cx: &mut Cx<SwitchProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(
            Switch::new("sw-std", "Standard switch", s.std_on)
                .on_press(|st: &mut SwitchProbe| st.std_on = !st.std_on),
        )
        .child(
            switch("sw-cmp", "Compact switch", s.cmp_on)
                .compact()
                .on_press(|st: &mut SwitchProbe| st.cmp_on = !st.cmp_on),
        )
        .child(
            Switch::new("sw-dis", "Disabled switch", true)
                .size(SwitchSize::Standard)
                .disabled(true)
                .on_press(|st: &mut SwitchProbe| st.disabled_hits += 1),
        )
        .child(
            Switch::new("sw-cmp-dis", "Disabled compact switch", false)
                .compact()
                .disabled(true)
                .on_press(|st: &mut SwitchProbe| st.disabled_hits += 1),
        )
}

#[test]
fn switch_disabled_has_no_press_effect_and_compact_hit_is_at_least_24() {
    let mut rt = runtime_with_geist(SwitchProbe::default(), switch_probe_view, (480.0, 260.0));
    settle(&mut rt);

    let std_r = rect(&rt, "sw-std");
    assert_eq!((std_r[2], std_r[3]), (SWITCH_W, SWITCH_H));
    let cmp_r = rect(&rt, "sw-cmp");
    assert_eq!(cmp_r[2], SWITCH_COMPACT_W);
    assert!(
        cmp_r[3] >= SWITCH_COMPACT_HIT_H && cmp_r[3] >= 24.0,
        "compact switch hit height must be >= 24: {cmp_r:?}"
    );

    let (sx, sy) = rt.find("sw-std").expect("sw-std");
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.frame(1.0 / 60.0);
    let std_down_scale = rt.presented_pose("sw-std").expect("pose").scale();
    assert!(std_down_scale < 1.0, "enabled switch should scale on press");
    rt.pointer_up(sx, sy);
    settle(&mut rt);
    assert!(rt.state.std_on);

    let (cx, cy) = rt.find("sw-cmp").expect("sw-cmp");
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    assert!(rt.state.cmp_on);

    for key in ["sw-dis", "sw-cmp-dis"] {
        let r = rect(&rt, key);
        let (dx, dy) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_move(dx, dy);
        rt.pointer_down(dx, dy);
        rt.frame(1.0 / 60.0);
        let scale = rt.presented_pose(key).expect("pose").scale();
        assert!(
            (scale - 1.0).abs() < 1e-4,
            "disabled switch {key} must not scale on press: {scale}"
        );
        rt.pointer_up(dx, dy);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.disabled_hits, 0,
        "disabled switch must drop its press handler"
    );

    let tree = rt.accessibility_tree();
    let find_switch = |name: &str| {
        &tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name) && format!("{:?}", n.role()) == "Switch")
            .unwrap_or_else(|| panic!("missing switch {name}"))
            .1
    };
    assert_eq!(
        format!("{:?}", find_switch("Standard switch").toggled()),
        "Some(True)"
    );
    assert!(!find_switch("Standard switch").is_disabled());
    assert!(find_switch("Disabled switch").is_disabled());
    assert!(find_switch("Disabled compact switch").is_disabled());
}

fn danger_probe_view(_: &(), _: &mut Cx<()>) -> El {
    row()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(Btn::danger("d-rest", "Delete").build())
        .child(danger_button("d-alias", "Delete", None))
        .child(danger_button_dyn("d-dyn", "Delete", None))
        .child(Btn::danger("d-armed", "Confirm delete").armed(true).build())
        .child(Btn::secondary("d-sec", "Secondary").build())
}

#[test]
fn danger_buttons_share_quiet_control_fill_and_solid_red_only_when_armed() {
    let mut rt = runtime_with_geist((), danger_probe_view, (800.0, 160.0));
    settle(&mut rt);

    let rest_fills = fills_at(&rt, rect(&rt, "d-rest"));
    let alias_fills = fills_at(&rt, rect(&rt, "d-alias"));
    let dyn_fills = fills_at(&rt, rect(&rt, "d-dyn"));
    let sec_fills = fills_at(&rt, rect(&rt, "d-sec"));
    let armed_fills = fills_at(&rt, rect(&rt, "d-armed"));

    assert_eq!(rest_fills, alias_fills);
    assert_eq!(rest_fills, dyn_fills);
    assert_eq!(
        rest_fills, sec_fills,
        "resting danger button uses control fill"
    );
    let is_red = |c: &[f32; 4]| c[0] > 0.7 && c[1] < 0.25 && c[2] < 0.25 && c[3] > 0.9;
    assert!(
        !rest_fills.iter().any(is_red),
        "resting danger must not be solid red"
    );
    assert!(
        armed_fills.iter().any(is_red),
        "armed danger button must have solid red fill: {armed_fills:?}"
    );
}

fn progress_probe_view(_: &(), _: &mut Cx<()>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(16.0)
        .child(progress_bar(200.0, 0.5).key("pb-fixed"))
        .child(
            el().w(300.0)
                .child(progress_bar_fill(0.4).key("pb-frac-300")),
        )
        .child(
            el().w(500.0)
                .child(activity_bar(Some(0.25)).key("pb-frac-500")),
        )
        .child(
            el().w(400.0)
                .child(progress_bar_indeterminate().key("pb-indet")),
        )
}

#[test]
fn progress_bar_fraction_fills_parent_width_and_uses_track_fill() {
    let mut rt = runtime_with_geist((), progress_probe_view, (600.0, 240.0));
    settle(&mut rt);

    let fixed = rect(&rt, "pb-fixed");
    assert_eq!((fixed[2], fixed[3]), (200.0, PROGRESS_H));

    let track_a = track_fill().a;
    let fixed_fills = fills_at(&rt, fixed);
    assert!(
        fixed_fills.iter().any(|c| (c[3] - track_a).abs() < 0.02),
        "progress_bar track should use track_fill: {fixed_fills:?}"
    );

    let r300 = rect(&rt, "pb-frac-300");
    assert_eq!((r300[2], r300[3]), (300.0, PROGRESS_H));
    let fill_300 = rt.instances.iter().find(|i| {
        (i.rect[0] - r300[0]).abs() <= 0.75
            && (i.rect[1] - r300[1]).abs() <= 0.75
            && (i.rect[3] - PROGRESS_H).abs() <= 0.75
            && (i.rect[2] - 120.0).abs() <= 1.0
    });
    assert!(
        fill_300.is_some(),
        "progress_bar_fill(0.4) in 300 px parent should draw 120 px fill"
    );

    let r500 = rect(&rt, "pb-frac-500");
    assert_eq!((r500[2], r500[3]), (500.0, PROGRESS_H));
    let fill_500 = rt.instances.iter().find(|i| {
        (i.rect[0] - r500[0]).abs() <= 0.75
            && (i.rect[1] - r500[1]).abs() <= 0.75
            && (i.rect[3] - PROGRESS_H).abs() <= 0.75
            && (i.rect[2] - 125.0).abs() <= 1.0
    });
    assert!(
        fill_500.is_some(),
        "activity_bar(Some(0.25)) in 500 px parent should draw 125 px fill"
    );

    let indet = rect(&rt, "pb-indet");
    assert_eq!((indet[2], indet[3]), (400.0, PROGRESS_H));
}

#[derive(Default)]
struct MenuSelectProbe {
    menu_open: bool,
    select_open: bool,
    trigger_hits: usize,
    picked: String,
    checked_item: bool,
}

fn menu_select_probe_view(s: &MenuSelectProbe, cx: &mut Cx<MenuSelectProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    let mut root = col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(
            row()
                .gap(8.0)
                .child(select_trigger(
                    SelectTrigger::new("sel-glass-scale", "Scale probe", "Auto"),
                    |st: &mut MenuSelectProbe, _| st.trigger_hits += 1,
                ))
                .child(select_trigger(
                    SelectTrigger::new("sel-glass", "Glass select", "Normal").open(s.select_open),
                    |st: &mut MenuSelectProbe, _| st.select_open = !st.select_open,
                ))
                .child(nav_tab(
                    "nav-probe-tab",
                    "Library",
                    true,
                    icon_play(13.0, PRIMARY_FG),
                )),
        );

    if s.menu_open {
        let checked = s.checked_item;
        root = root.children(context_menu_layers(ContextMenuSpec {
            id: "probe-ctx".into(),
            anchor: MenuAnchor::Point(40.0, 90.0),
            width: 220.0,
            open_submenu: None,
            return_focus: None,
            gamepad_focus: false,
            entries: vec![
                MenuEntry::Section("Options".into()),
                MenuEntry::item(
                    MenuItem::new("mi-on", "Show hidden")
                        .checked(checked)
                        .hint("Ctrl+H")
                        .on_select(|st: &mut MenuSelectProbe, _| {
                            st.checked_item = !st.checked_item;
                        }),
                ),
                MenuEntry::item(
                    MenuItem::new("mi-off", "Sort reverse")
                        .checked(false)
                        .on_select(|st: &mut MenuSelectProbe, _| {
                            st.picked = "reverse".into();
                        }),
                ),
                MenuEntry::item(
                    MenuItem::new("mi-plain", "Refresh")
                        .on_select(|st: &mut MenuSelectProbe, _| st.picked = "refresh".into()),
                ),
                MenuEntry::item(
                    MenuItem::new("mi-dis", "Unavailable")
                        .disabled(true)
                        .on_select(|st: &mut MenuSelectProbe, _| st.picked = "bad".into()),
                ),
            ],
            on_dismiss: Rc::new(|st: &mut MenuSelectProbe, _| st.menu_open = false),
            on_submenu: Rc::new(|_: &mut MenuSelectProbe, _, _| {}),
        }));
    }

    if s.select_open {
        root = root.children(select_menu_layers(SelectMenuSpec {
            id: "probe-sel".into(),
            trigger_key: "sel-glass".into(),
            selected: "normal".into(),
            options: vec![
                SelectOption::new("small", "Small"),
                SelectOption::new("normal", "Normal"),
            ],
            width: 200.0,
            align: Align::Start,
            gamepad_focus: false,
            on_select: Rc::new(|st: &mut MenuSelectProbe, v, _| st.picked = v.into()),
            on_dismiss: Rc::new(|st: &mut MenuSelectProbe, _| st.select_open = false),
        }));
    }
    root
}

#[test]
fn menu_row_checked_state_height_34_keyboard_focus_and_select_press_scale() {
    let mut rt = runtime_with_geist(
        MenuSelectProbe {
            menu_open: true,
            checked_item: true,
            ..MenuSelectProbe::default()
        },
        menu_select_probe_view,
        (600.0, 420.0),
    );
    settle(&mut rt);

    for key in ["mi-on", "mi-off", "mi-plain", "mi-dis"] {
        assert_eq!(rect(&rt, key)[3], MENU_ROW_MIN_H, "{key} height must be 34");
    }

    let tree = rt.accessibility_tree();
    let menu_item = |name: &str| {
        &tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name) && format!("{:?}", n.role()) == "MenuItem")
            .unwrap_or_else(|| panic!("missing menuitem {name}"))
            .1
    };
    assert_eq!(
        format!("{:?}", menu_item("Show hidden").toggled()),
        "Some(True)"
    );
    assert_eq!(
        format!("{:?}", menu_item("Sort reverse").toggled()),
        "Some(False)"
    );
    assert_eq!(format!("{:?}", menu_item("Refresh").toggled()), "None");
    assert!(menu_item("Unavailable").is_disabled());

    let mut t = 1.0;
    let before_count = rt.instances.len();
    rt.update(|_, tx| tx.focus("mi-on", true));
    settle_at(&mut rt, &mut t);
    let after_count = rt.instances.len();
    assert!(
        after_count > before_count,
        "keyboard focus on menu row without gamepad mode must draw a visible focus indicator: before={before_count}, after={after_count}"
    );

    let dis_r = rect(&rt, "mi-dis");
    rt.pointer_down(dis_r[0] + dis_r[2] * 0.5, dis_r[1] + dis_r[3] * 0.5);
    rt.pointer_up(dis_r[0] + dis_r[2] * 0.5, dis_r[1] + dis_r[3] * 0.5);
    settle_at(&mut rt, &mut t);
    assert!(rt.state.picked.is_empty());

    rt.update(|s, _| {
        s.menu_open = false;
        s.select_open = false;
    });
    settle_at(&mut rt, &mut t);

    let tab_tree = rt.accessibility_tree();
    let nav_node = &tab_tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Library") && format!("{:?}", n.role()) == "Tab")
        .expect("nav tab")
        .1;
    assert_eq!(format!("{:?}", nav_node.toggled()), "Some(True)");

    let (kx, ky) = rt.find("sel-glass-scale").expect("sel-glass-scale");
    rt.pointer_move(kx, ky);
    rt.pointer_down(kx, ky);
    t += 1.0 / 60.0;
    rt.frame(t);
    let sel_scale = rt.presented_pose("sel-glass-scale").expect("pose").scale();
    assert!(
        sel_scale < 1.0,
        "glass select_trigger must apply press scale: {sel_scale}"
    );
    rt.pointer_up(kx, ky);
    settle_at(&mut rt, &mut t);
    assert_eq!(rt.state.trigger_hits, 1);

    let (sx, sy) = rt.find("sel-glass").expect("sel-glass");
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle_at(&mut rt, &mut t);
    assert!(rt.state.select_open);
    assert_eq!(rect(&rt, "probe-sel-opt-small")[3], MENU_ROW_MIN_H);
    assert_eq!(rect(&rt, "probe-sel-opt-normal")[3], MENU_ROW_MIN_H);
    let sel_before = rt.instances.len();
    rt.update(|_, tx| tx.focus("probe-sel-opt-small", true));
    settle_at(&mut rt, &mut t);
    assert!(
        rt.instances.len() > sel_before,
        "keyboard focus on select option without gamepad mode must draw a visible focus indicator"
    );
}

#[derive(Default)]
struct ModalProbe {
    open: bool,
    tall: bool,
    action_hits: usize,
}

fn modal_probe_view(s: &ModalProbe, cx: &mut Cx<ModalProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    let mut root = el().w_full().h_full().fill(BG).child(
        row()
            .key("top-bar")
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(TITLEBAR_HEIGHT)
            .child(Btn::quiet("bg-btn", "Background").build()),
    );
    if s.open {
        let count = if s.tall { 40 } else { 2 };
        let rows: Vec<El> = (0..count)
            .map(|i| {
                el().key(format!("m-row-{i}"))
                    .w_full()
                    .h(44.0)
                    .child(text(format!("Item {i}")).font(type_body()).color(FG))
            })
            .collect();
        root = root.child(
            modal_host("probe-modal", |st: &mut ModalProbe| st.open = false)
                .title("Long dialog")
                .label("Long dialog")
                .width(560.0)
                .children(rows)
                .footer(
                    row().w_full().px(CARD_PAD_X).py(12.0).justify_end().child(
                        Btn::primary("probe-modal-ok", "Done")
                            .on_press(|st: &mut ModalProbe| st.action_hits += 1),
                    ),
                )
                .build(),
        );
    }
    root
}

#[test]
fn modal_host_clamps_to_800_tall_window_focuses_in_and_closes_on_escape() {
    let mut rt = runtime_with_geist(
        ModalProbe {
            open: false,
            tall: true,
            action_hits: 0,
        },
        modal_probe_view,
        (1280.0, 800.0),
    );
    settle(&mut rt);

    rt.update(|s, _| s.open = true);
    settle(&mut rt);

    let card = rect(&rt, "probe-modal");
    assert!(
        card[1] >= TITLEBAR_HEIGHT,
        "modal_host must stay below TITLEBAR_HEIGHT (52): {card:?}"
    );
    assert!(
        card[1] + card[3] <= 800.0,
        "modal_host must clamp inside an 800 px tall window: {card:?}"
    );
    assert!(
        card[3] <= 800.0 - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER + 1.0,
        "modal_host height must leave gutter margin: {card:?}"
    );
    let scroll_r = rect(&rt, "probe-modal-scroll");
    assert!(
        scroll_r[3] > 100.0 && scroll_r[3] < 40.0 * 44.0,
        "inner scroll viewport must clamp smaller than total content: {scroll_r:?}"
    );

    let tree = rt.accessibility_tree();
    let has_dialog = tree
        .nodes
        .iter()
        .any(|(_, n)| format!("{:?}", n.role()) == "Dialog" && n.label() == Some("Long dialog"));
    assert!(has_dialog, "modal_host must expose role dialog and label");

    let focused_node = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .map(|(_, n)| n.label().unwrap_or(""))
        .unwrap_or("");
    assert!(
        focused_node == "Close dialog" || focused_node == "Done" || focused_node == "Long dialog",
        "opening modal_host must move focus into the dialog, got focus on '{focused_node}'"
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(!rt.state.open, "Escape must dismiss modal_host");

    rt.update(|s, _| {
        s.tall = false;
        s.open = true;
    });
    settle(&mut rt);
    let short_card = rect(&rt, "probe-modal");
    assert!(
        short_card[1] >= TITLEBAR_HEIGHT && short_card[3] < 360.0,
        "short modal should keep compact natural height: {short_card:?}"
    );
}

#[derive(Default)]
struct SearchEmptyProbe {
    query: TextEdit,
    retry_hits: usize,
}

fn search_empty_probe_view(s: &SearchEmptyProbe, cx: &mut Cx<SearchEmptyProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(16.0)
        .child(
            page_title(
                "Devices",
                Some("Configure audio, mouse, and controllers"),
                Some(Btn::secondary("pt-action", "Rescan").build()),
            )
            .key("pt-row"),
        )
        .child(
            row()
                .gap(12.0)
                .child(
                    search_field("sf-still", &s.query, "Search settings")
                        .width(260.0)
                        .on_edit(|st: &mut SearchEmptyProbe| &mut st.query)
                        .key("sf-still-wrap"),
                )
                .child(
                    search_field("sf-glass", &s.query, "Search games")
                        .width(260.0)
                        .glass(true)
                        .build()
                        .key("sf-glass-wrap"),
                )
                .child(status_dot(BadgeTone::Good, 10.0, Some((2.0, BG))).key("sd-good")),
        )
        .child(
            empty_state(
                "Could not reach the store",
                Some("Check your connection and try again."),
                Some("Offline mode is active."),
                EmptyTone::Error,
                vec![
                    Btn::primary("es-retry", "Try again")
                        .on_press(|st: &mut SearchEmptyProbe| st.retry_hits += 1),
                ],
            )
            .key("es-error"),
        )
}

#[test]
fn search_field_empty_state_status_dot_and_page_title() {
    let mut rt = runtime_with_geist(
        SearchEmptyProbe {
            query: TextEdit::new("audio"),
            retry_hits: 0,
        },
        search_empty_probe_view,
        (900.0, 480.0),
    );
    settle(&mut rt);

    let still = rect(&rt, "sf-still-wrap");
    let glass = rect(&rt, "sf-glass-wrap");
    assert_eq!(still[3], SEARCH_FIELD_H);
    assert_eq!(glass[3], SEARCH_FIELD_H);
    assert_eq!(
        rt.liquid_glass_frame().shapes.len(),
        1,
        "only the glass search_field should register a Liquid Glass shape"
    );

    let clear = rect(&rt, "sf-still-clear");
    assert!(
        clear[2] >= 24.0 && clear[3] >= 24.0,
        "search_field clear button must be at least 24x24: {clear:?}"
    );
    rt.pointer_down(clear[0] + clear[2] * 0.5, clear[1] + clear[3] * 0.5);
    rt.pointer_up(clear[0] + clear[2] * 0.5, clear[1] + clear[3] * 0.5);
    settle(&mut rt);
    assert!(
        rt.state.query.text.is_empty(),
        "clear button must clear TextEdit"
    );

    let dot = rect(&rt, "sd-good");
    assert_eq!((dot[2], dot[3]), (10.0, 10.0));

    let pt = rect(&rt, "pt-row");
    let pt_act = rect(&rt, "pt-action");
    assert!(((pt_act[0] + pt_act[2]) - (pt[0] + pt[2])).abs() <= 1.0);

    assert!(rt.presented("es-error").is_some());
    let (rx, ry) = rt.find("es-retry").expect("es-retry");
    rt.pointer_down(rx, ry);
    rt.pointer_up(rx, ry);
    settle(&mut rt);
    assert_eq!(rt.state.retry_hits, 1);
}

#[test]
fn page_frame_non_scrollable_grows_full_height_children() {
    fn full_height_view(_: &(), _: &mut Cx<()>) -> El {
        page_frame("Devices")
            .key("pf-non-scroll")
            .scrollable(false)
            .child(
                el().key("pf-fill-body")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .fill(hex(0x111116, 1.0)),
            )
            .build()
    }

    let mut rt = runtime_with_geist((), full_height_view, (1280.0, 800.0));
    settle(&mut rt);

    let body = rect(&rt, "pf-fill-body");
    assert!(
        body[3] > 600.0,
        "non-scrollable page_frame child should fill remaining height, got {body:?}"
    );
    assert!(
        (body[1] + body[3] - (800.0 - PAGE_GUTTER)).abs() <= 1.5,
        "non-scrollable page_frame child should reach bottom gutter: {body:?}"
    );
}

#[test]
fn modal_host_open_and_close_passes_motion_gate_without_pop_findings() {
    use rune::motion_gate::Run;

    for reduce_motion in [false, true] {
        let mut rt = runtime_with_geist(
            ModalProbe {
                open: false,
                tall: false,
                action_hits: 0,
            },
            modal_probe_view,
            (1280.0, 800.0),
        );
        rt.set_system_reduced_motion(reduce_motion);
        let mut run = Run::new(rt, 120.0);
        run.idle(0.5);
        run.step();
        run.act("open modal", |r| r.update(|s, _| s.open = true));
        run.play(0.5);
        run.act("close modal", |r| r.update(|s, _| s.open = false));
        run.play(0.5);
        let findings: Vec<_> = run
            .finish()
            .into_iter()
            .filter(|f| matches!(f.kind, "pop-in" | "pop-out"))
            .collect();
        assert!(
            findings.is_empty(),
            "modal_host motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
        );
    }
}

#[test]
fn list_row_derives_text_keys_from_row_key_and_preserves_legacy_keys() {
    fn rows_view(_: &(), _: &mut Cx<()>) -> El {
        list_card(
            Some("Audio"),
            None,
            vec![
                ListRow::new("Volume")
                    .key("aud-output-vol")
                    .detail(Some("Speakers"))
                    .build(),
                ListRow::new("Volume")
                    .key("aud-mic-vol")
                    .detail(Some("Microphone"))
                    .build(),
                ListRow::new("Legacy row")
                    .detail(Some("Unkeyed subtitle"))
                    .build(),
            ],
        )
    }

    let mut rt = runtime_with_geist((), rows_view, (800.0, 400.0));
    settle(&mut rt);

    let out_l = rect(&rt, "aud-output-vol-label");
    let mic_l = rect(&rt, "aud-mic-vol-label");
    assert!(rt.presented("aud-output-vol-sub").is_some());
    assert!(rt.presented("aud-mic-vol-sub").is_some());
    assert!(
        mic_l[1] > out_l[1] + 20.0,
        "keyed rows with same label must have distinct label keys: out={out_l:?} mic={mic_l:?}"
    );
    assert!(rt.presented("set-label-Volume").is_none());
    assert!(rt.presented("set-label-Legacy row").is_some());
    assert!(rt.presented("set-sub-Legacy row").is_some());
}

#[test]
fn icon_btn_size_px_renders_custom_diameter_and_gates_disabled() {
    #[derive(Default)]
    struct SizeProbe {
        hits: usize,
    }
    fn size_view(_: &SizeProbe, _: &mut Cx<SizeProbe>) -> El {
        row()
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(12.0)
            .child(
                IconBtn::primary("play-40", "Play", icon_play(18.0, PRIMARY_FG))
                    .size_px(40.0)
                    .on_press(|s: &mut SizeProbe| s.hits += 1),
            )
            .child(
                IconBtn::primary("play-44", "Play immersion", icon_play(20.0, PRIMARY_FG))
                    .size_px(44.0)
                    .disabled(true)
                    .on_press(|s: &mut SizeProbe| s.hits += 10),
            )
    }

    let mut rt = runtime_with_geist(SizeProbe::default(), size_view, (400.0, 160.0));
    settle(&mut rt);

    let r40 = rect(&rt, "play-40");
    let r44 = rect(&rt, "play-44");
    assert_eq!((r40[2], r40[3]), (40.0, 40.0));
    assert_eq!((r44[2], r44[3]), (44.0, 44.0));

    let (x, y) = rt.find("play-40").expect("play-40");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.hits, 1);

    rt.pointer_down(r44[0] + r44[2] * 0.5, r44[1] + r44[3] * 0.5);
    rt.pointer_up(r44[0] + r44[2] * 0.5, r44[1] + r44[3] * 0.5);
    settle(&mut rt);
    assert_eq!(rt.state.hits, 1);
}

#[test]
fn search_field_on_submit_fires_on_enter_and_supports_custom_clear() {
    #[derive(Default)]
    struct SubmitProbe {
        query: TextEdit,
        submitted: Vec<String>,
        cleared: usize,
    }
    fn submit_view(s: &SubmitProbe, _: &mut Cx<SubmitProbe>) -> El {
        col().w_full().h_full().padding(24.0).child(
            search_field("sf-sub-input", &s.query, "Search music")
                .placeholder("Search")
                .clear_key("sf-sub-clear")
                .width(260.0)
                .on_submit(|st: &mut SubmitProbe| st.submitted.push(st.query.text.clone()))
                .on_edit_with_clear(
                    |st: &mut SubmitProbe| &mut st.query,
                    |st: &mut SubmitProbe| {
                        st.query.text.clear();
                        st.query.sync_invariants();
                        st.cleared += 1;
                    },
                )
                .key("sf-sub-box"),
        )
    }

    let mut rt = runtime_with_geist(
        SubmitProbe {
            query: TextEdit::new("Daft Punk"),
            submitted: Vec::new(),
            cleared: 0,
        },
        submit_view,
        (480.0, 160.0),
    );
    settle(&mut rt);

    assert!(rt.presented("sf-sub-box").is_some());
    rt.update(|_, tx| tx.focus("sf-sub-input", true));
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.submitted, vec!["Daft Punk"]);

    let clear = rect(&rt, "sf-sub-clear");
    rt.pointer_down(clear[0] + clear[2] * 0.5, clear[1] + clear[3] * 0.5);
    rt.pointer_up(clear[0] + clear[2] * 0.5, clear[1] + clear[3] * 0.5);
    settle(&mut rt);
    assert!(rt.state.query.text.is_empty());
    assert_eq!(rt.state.cleared, 1);
}

fn proof_art_backdrop() -> El {
    let stripe = |c: Color| el().grow(1.0).h_full().fill(c);
    row()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(stripe(hex(0x2866ff, 1.0)))
        .child(stripe(hex(0x28c882, 1.0)))
        .child(stripe(hex(0xf5b82e, 1.0)))
        .child(stripe(hex(0xe84855, 1.0)))
        .child(stripe(hex(0x7c3aed, 1.0)))
        .child(stripe(hex(0x18181b, 1.0)))
}

fn proof_view(_: &(), cx: &mut Cx<()>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    let caption = |s: &str| text(s.to_string()).font(type_small()).color(fg_muted());

    let buttons_card = page_card(
        Some("Buttons"),
        Some(
            row()
                .gap(8.0)
                .child(Btn::quiet("proof-btn-reset", "Reset").compact().build())
                .child(Btn::secondary("proof-btn-docs", "Standard 32 / Compact 28").compact().build()),
        ),
    )
    .child(caption("Standard (32 px) — Primary, Secondary (still), Danger, Quiet, with icons, Disabled, Busy, Focus"))
    .child(
        row()
            .w_full()
            .gap(10.0)
            .flex_wrap()
            .center_y()
            .child(Btn::primary("p-std-pri", "Primary").icon(icon_play(13.0, PRIMARY_FG)).build())
            .child(Btn::secondary("p-std-sec", "Secondary").icon(icon_refresh(14.0, FG)).build())
            .child(Btn::danger("p-std-dng", "Delete").icon(icon_trash(14.0, bad())).build())
            .child(
                Btn::danger("p-std-dng-armed", "Confirm delete")
                    .armed(true)
                    .icon(icon_trash(14.0, PRIMARY_FG))
                    .build(),
            )
            .child(Btn::quiet("p-std-quiet", "Quiet").icon(icon_settings(14.0, FG)).build())
            .child(Btn::secondary("p-std-focus", "Focused").build())
            .child(Btn::primary("p-std-pri-dis", "Disabled").disabled(true).build())
            .child(Btn::secondary("p-std-sec-dis", "Disabled").disabled(true).build())
            .child(Btn::danger("p-std-dng-dis", "Disabled").disabled(true).build())
            .child(Btn::primary("p-std-pri-busy", "Saving").busy(true).build())
            .child(Btn::secondary("p-std-sec-busy", "Scanning").busy(true).build()),
    )
    .child(caption("Compact (28 px) & Round Icon Buttons (32 / 28)"))
    .child(
        row()
            .w_full()
            .gap(10.0)
            .flex_wrap()
            .center_y()
            .child(Btn::primary("p-cmp-pri", "Apply").compact().build())
            .child(Btn::secondary("p-cmp-sec", "Edit").compact().icon(icon_sliders(13.0, FG)).build())
            .child(Btn::danger("p-cmp-dng", "Remove").compact().build())
            .child(Btn::quiet("p-cmp-quiet", "Cancel").compact().build())
            .child(Btn::secondary("p-cmp-busy", "Working").compact().busy(true).build())
            .child(IconBtn::primary("p-ic-pri", "Play", icon_play(13.0, PRIMARY_FG)).build())
            .child(IconBtn::secondary("p-ic-sec", "Refresh", icon_refresh(14.0, FG)).build())
            .child(IconBtn::danger("p-ic-dng", "Delete", icon_trash(14.0, bad())).build())
            .child(IconBtn::quiet("p-ic-quiet", "Close", icon_close(14.0, FG)).build())
            .child(IconBtn::secondary("p-ic-dis", "Disabled", icon_plus(14.0, FG)).disabled(true).build())
            .child(IconBtn::secondary("p-ic-busy", "Loading", icon_refresh(14.0, FG)).busy(true).build())
            .child(IconBtn::secondary("p-ic-cmp", "Refresh compact", icon_refresh(13.0, FG)).compact().build())
            .child(IconBtn::quiet("p-ic-cmp-q", "Close compact", icon_close(13.0, FG)).compact().build()),
    )
    .child(caption("Explicit Glass Option (floating over art)"))
    .child(
        el().w_full()
            .h(60.0)
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(RADIUS_CARD)
                    .clip_rounded(RADIUS_CARD)
                    .child(proof_art_backdrop()),
            )
            .child(
                row()
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .px(16.0)
                    .gap(10.0)
                    .center_y()
                    .child(
                        Btn::secondary("p-gl-sec", "Glass secondary")
                            .icon(icon_refresh(14.0, FG))
                            .glass(true)
                            .build(),
                    )
                    .child(Btn::danger("p-gl-dng", "Glass danger").glass(true).build())
                    .child(
                        IconBtn::secondary("p-gl-ic", "Glass icon", icon_settings(14.0, FG))
                            .glass(true)
                            .build(),
                    )
                    .child(Chip::new("p-gl-chip-on", "Selected", true).glass(true).build())
                    .child(Chip::new("p-gl-chip-off", "Over art", false).glass(true).build())
                    .child(
                        search_field("p-gl-search", &TextEdit::new(""), "Search over art")
                            .width(200.0)
                            .glass(true)
                            .build(),
                    ),
            ),
    );

    let switches_progress_card = page_card(
        Some("Switches, progress, status dots & search (Phase B)"),
        None,
    )
    .child(
        row()
            .w_full()
            .gap(16.0)
            .center_y()
            .flex_wrap()
            .child(caption("Standard 40x24:"))
            .child(Switch::new("p-sw-on", "On", true).build())
            .child(Switch::new("p-sw-off", "Off", false).build())
            .child(
                Switch::new("p-sw-dis", "Disabled", true)
                    .disabled(true)
                    .build(),
            )
            .child(caption("Compact 38x22 (24 hit):"))
            .child(
                Switch::new("p-swc-on", "Compact on", true)
                    .compact()
                    .build(),
            )
            .child(
                Switch::new("p-swc-off", "Compact off", false)
                    .compact()
                    .build(),
            )
            .child(
                Switch::new("p-swc-dis", "Compact disabled", false)
                    .compact()
                    .disabled(true)
                    .build(),
            )
            .child(caption("Status dots:"))
            .child(status_dot(BadgeTone::Good, 10.0, None))
            .child(status_dot(BadgeTone::Warn, 10.0, None))
            .child(status_dot(BadgeTone::Bad, 10.0, None))
            .child(status_dot(BadgeTone::Neutral, 10.0, Some((2.0, BG))))
            .child(caption("Spinner:"))
            .child(spinner("p-spinner", 16.0, FG)),
    )
    .child(
        row()
            .w_full()
            .gap(16.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .child(caption("Fluid fraction (62%)"))
                    .child(progress_bar_fill(0.62)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .child(caption("Indeterminate"))
                    .child(progress_bar_indeterminate()),
            )
            .child(
                col()
                    .w(280.0)
                    .gap(6.0)
                    .child(caption("Still search field (34 px)"))
                    .child(
                        search_field("p-still-search", &TextEdit::new("Audio"), "Search settings")
                            .build(),
                    ),
            ),
    );

    let title_empty_row = row()
        .w_full()
        .gap(16.0)
        .items_start()
        .child(
            el().grow(1.0).min_w(0.0).child(
                page_card(Some("Page title & empty state"), None)
                    .child(page_title(
                        "Captures",
                        Some("Clips and screenshots saved on this PC"),
                        Some(Btn::secondary("p-pt-open", "Open folder").compact().build()),
                    ))
                    .child(empty_state(
                        "No captures yet",
                        Some("Record a clip or snip your screen to see it here."),
                        None,
                        EmptyTone::Neutral,
                        vec![
                            Btn::primary("p-es-rec", "Start recording")
                                .compact()
                                .build(),
                        ],
                    )),
            ),
        )
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(page_card(Some("Error state"), None).child(empty_state(
                    "Could not load library",
                    Some("Check your connection and try again."),
                    Some("Steam did not answer in time."),
                    EmptyTone::Error,
                    vec![
                        Btn::primary("p-es-retry", "Try again").compact().build(),
                        Btn::quiet("p-es-diag", "View details").compact().build(),
                    ],
                ))),
        );

    let chips_card = page_card(Some("Chips and segmented choices (28 px)"), None).child(
        row()
            .w_full()
            .gap(16.0)
            .center_y()
            .flex_wrap()
            .child(chip_row([
                Chip::new("pc-all", "All", true).build(),
                Chip::new("pc-installed", "Installed", false).build(),
                Chip::new("pc-favorites", "Favorites", false)
                    .icon(icon_check(13.0, FG))
                    .build(),
                Chip::new("pc-disabled", "Disabled", false)
                    .disabled(true)
                    .build(),
            ]))
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(caption("filter_pill alias:"))
                    .child(filter_pill("pfp-1", "Auto", true))
                    .child(filter_pill("pfp-2", "Manual", false)),
            ),
    );

    let rows_card = list_card(
        Some("List rows (56 px min, 18 / 10 pad, wrapping text)"),
        Some(Btn::secondary("pr-rescan", "Rescan").compact().icon(icon_refresh(13.0, FG)).build()),
        vec![
            ListRow::new("Open Exo when Windows starts")
                .detail(Some("Keeps background updates ready without opening the window."))
                .control(switch_pill_keyed("pr-sw", "Open Exo when Windows starts", true))
                .build(),
            ListRow::new("Spatial audio calibration and automatic per-device profile switching for connected USB headsets")
                .icon(icon_sliders(16.0, FG))
                .detail(Some("Long detail text wraps cleanly inside the flexible left column and never runs underneath the right-aligned control cluster even when multiple buttons sit beside it."))
                .error(Some("Could not verify profile checksum on secondary device."))
                .control(controls(vec![
                    Btn::quiet("pr-reset", "Reset").compact().build(),
                    Btn::secondary("pr-test", "Test").compact().build(),
                    Btn::primary("pr-apply", "Apply").compact().build(),
                ]))
                .build(),
            value_row(
                "Installed library size",
                "412 GB across 3 drives",
                Some(Btn::secondary("pr-manage", "Manage").compact().build()),
            ),
            ListRow::new("Highlighted search match")
                .detail(Some("Uses hover_fill() highlight tint while keeping row rhythm."))
                .highlight(true)
                .control(status_badge("Ready".into(), BadgeTone::Good))
                .build(),
        ],
    );

    let narrow_wrap_card = el().w(520.0).child(list_card(
        Some("Narrow wrap proof (520 px)"),
        Some(Btn::quiet("pr-narrow-act", "Edit").compact().build()),
        vec![
            ListRow::new("Spatial audio calibration and automatic per-device profile switching for connected USB headsets")
                .key("pr-narrow-spatial")
                .icon(icon_sliders(16.0, FG))
                .detail(Some("Long detail text wraps onto multiple lines inside the flexible left column and never runs underneath the right-aligned controls."))
                .error(Some("Could not verify profile checksum on secondary device."))
                .control(controls(vec![
                    Btn::secondary("pr-n-reset", "Reset").compact().build(),
                    Btn::primary("pr-n-apply", "Apply").compact().build(),
                ]))
                .build(),
            ListRow::new("Highlighted search match")
                .key("pr-narrow-highlight")
                .detail(Some("Uses hover_fill() highlight tint while keeping 56 px row rhythm."))
                .highlight(true)
                .control(status_badge("Ready".into(), BadgeTone::Good))
                .build(),
        ],
    ));

    let rows_section = row()
        .w_full()
        .gap(16.0)
        .items_start()
        .child(el().grow(1.0).min_w(0.0).child(rows_card))
        .child(narrow_wrap_card);

    let tiles_row = row().w_full().gap(12.0).children(
        ["Tile card (radius 14)", "Secondary tile", "Tertiary tile"].map(|name| {
            amoled_card(RADIUS_CARD)
                .grow(1.0)
                .min_w(0.0)
                .px(16.0)
                .py(14.0)
                .gap(4.0)
                .child(text(name).font(type_section()).color(FG))
                .child(
                    text("amoled_card(RADIUS_CARD) for compact tiles")
                        .font(type_small())
                        .color(fg_muted()),
                )
        }),
    );

    let _ = card_of(Vec::new());
    let _ = BtnKind::Primary;
    let _ = BtnSize::Standard;

    page_frame("Exo kit")
        .key("proof-page")
        .status(status_badge("Phase B".into(), BadgeTone::Good))
        .action(
            Btn::secondary("proof-head-sec", "Rescan")
                .icon(icon_refresh(14.0, FG))
                .build(),
        )
        .action(Btn::primary("proof-head-pri", "Save changes").build())
        .child(buttons_card)
        .child(switches_progress_card)
        .child(chips_card)
        .child(title_empty_row)
        .child(rows_section)
        .child(tiles_row)
        .build()
}

fn proof_modal_view(_: &(), cx: &mut Cx<()>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    let rows: Vec<El> = (0..18)
        .map(|i| {
            ListRow::new(format!("Calibration step {}", i + 1))
                .detail(Some("Clamped inside the window below the 52 px title bar with an inner scroll area."))
                .control(Switch::new(format!("pm-sw-{i}"), format!("Step {}", i + 1), i % 2 == 0).compact().build())
                .build()
        })
        .collect();
    el().w_full()
        .h_full()
        .fill(BG)
        .child(proof_view(&(), cx))
        .child(
            modal_host("proof-modal", |_: &mut ()| {})
                .title("Modal host proof")
                .label("Modal host proof")
                .surface(ExoGlass::Sheet)
                .width(640.0)
                .child(list_card(None, None, rows))
                .footer(
                    row()
                        .w_full()
                        .px(CARD_PAD_X)
                        .py(12.0)
                        .gap(8.0)
                        .justify_end()
                        .child(Btn::quiet("pm-cancel", "Cancel").build())
                        .child(Btn::primary("pm-save", "Save").build()),
                )
                .build(),
        )
}

fn render_proof_png(
    gpu: &Gpu,
    renderer: &mut Renderer,
    view: fn(&(), &mut Cx<()>) -> El,
    size: (u32, u32),
    focus_key: Option<&'static str>,
    path: PathBuf,
) {
    let (w, h) = size;
    let mut rt = runtime_with_geist((), view, (w as f32, h as f32));
    settle(&mut rt);
    if let Some(k) = focus_key {
        rt.update(move |_, tx| tx.focus(k, true));
        settle(&mut rt);
    }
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
    write_png(&path, w, h, &pixels).expect("save kit proof png");
}

#[test]
#[ignore = "writes a real GPU proof PNG to EXO_PROOF_DIR when requested"]
fn render_kit_proof() {
    let out_dir = PathBuf::from(
        std::env::var("EXO_PROOF_DIR")
            .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
    );
    std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    render_proof_png(
        &gpu,
        &mut renderer,
        proof_view,
        (1920, 1080),
        Some("p-std-focus"),
        out_dir.join("proof-kit-1920x1080.png"),
    );
    render_proof_png(
        &gpu,
        &mut renderer,
        proof_view,
        (1280, 800),
        Some("p-std-focus"),
        out_dir.join("proof-kit-1280x800.png"),
    );
    render_proof_png(
        &gpu,
        &mut renderer,
        proof_modal_view,
        (1920, 1080),
        None,
        out_dir.join("proof-kit-modal-1920x1080.png"),
    );
    render_proof_png(
        &gpu,
        &mut renderer,
        proof_modal_view,
        (1280, 800),
        None,
        out_dir.join("proof-kit-modal-1280x800.png"),
    );
}
