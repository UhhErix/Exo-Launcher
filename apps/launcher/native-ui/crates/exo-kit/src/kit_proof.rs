use crate::button::{Btn, Chip, IconBtn, ToolPill, chip_row};
use crate::controls::{Switch, search_field};
use crate::gallery::{Gallery, GalleryGround, gallery_view};
use crate::icons::{icon_check, icon_play, icon_refresh, icon_search, icon_trash};
use crate::layout::{
    EmptyTone, ListRow, empty_state, list_section, modal_host, page_frame, section_head,
};
use crate::material::{EXO_GLASS_POLICY, Ground};
use crate::menu::{ContextMenuSpec, MenuAnchor, MenuEntry, MenuItem, context_menu_layers};
use crate::proof::{Proof, as_window, out_dir, settle};
use crate::select::{
    SelectMenuSpec, SelectOption, SelectTrigger, select_menu_layers, select_trigger,
};
use crate::tokens::*;
use rune::render::{KIND_LIQUID_GLASS, KIND_RECT};
use rune::{Align, Color, Cx, El, Key, KeyEvent, Mods, Runtime, TextEdit, col, el, row, text};
use std::rc::Rc;

fn runtime<S: 'static>(state: S, view: fn(&S, &mut Cx<S>) -> El, size: (f32, f32)) -> Runtime<S> {
    let mut rt = Proof::runtime(state, view, size, 1.0);
    rt.set_glass_policy(EXO_GLASS_POLICY);
    settle(&mut rt);
    rt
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

fn fill_of<S: 'static>(rt: &Runtime<S>, key: &str) -> Color {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .fill
}

fn glass_draws<S: 'static>(rt: &Runtime<S>) -> usize {
    rt.instances
        .iter()
        .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
        .count()
}

fn has_a11y<S: 'static>(rt: &Runtime<S>, name: &str, role: &str) -> bool {
    rt.accessibility_tree()
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(name) && format!("{:?}", n.role()) == role)
}

#[derive(Default)]
struct BtnProbe {
    hits: Vec<&'static str>,
}

fn btn_view(_: &BtnProbe, cx: &mut Cx<BtnProbe>) -> El {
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
                        .icon(icon_check(16.0, PRIMARY_FG))
                        .on_press(|s: &mut BtnProbe| s.hits.push("primary")),
                )
                .child(Btn::primary("b-hero", "Play").hero().build())
                .child(
                    Btn::quiet("b-quiet", "Rescan")
                        .on_press(|s: &mut BtnProbe| s.hits.push("quiet")),
                )
                .child(Btn::quiet("b-art", "Details").on_art(true).build())
                .child(Btn::destructive("b-destroy", "Reset Exo…").build())
                .child(Btn::plain("b-plain", "Cancel").build())
                .child(Btn::quiet("b-compact", "Retry").compact().build()),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    Btn::quiet("b-disabled", "Disabled")
                        .disabled(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("disabled")),
                )
                .child(
                    Btn::primary("b-busy", "Saving")
                        .busy(true)
                        .on_press(|s: &mut BtnProbe| s.hits.push("busy")),
                )
                .child(
                    IconBtn::quiet("i-refresh", "Refresh devices", icon_refresh(16.0, FG))
                        .on_press(|s: &mut BtnProbe| s.hits.push("icon")),
                )
                .child(
                    ToolPill::new("t-search", "Search", icon_search(16.0, FG))
                        .count("48")
                        .build(),
                ),
        )
}

#[test]
fn buttons_have_stage_sizes_fills_and_press_gating() {
    let mut rt = runtime(BtnProbe::default(), btn_view, (1000.0, 300.0));
    for k in [
        "b-primary",
        "b-quiet",
        "b-art",
        "b-destroy",
        "b-plain",
        "b-disabled",
        "b-busy",
    ] {
        assert_eq!(rect(&rt, k)[3], CONTROL_H, "{k} height");
    }
    assert_eq!(rect(&rt, "b-hero")[3], CONTROL_H_HERO);
    assert_eq!(rect(&rt, "b-compact")[3], CONTROL_H_COMPACT);
    assert_eq!(rect(&rt, "t-search")[3], CONTROL_H);
    let i = rect(&rt, "i-refresh");
    assert_eq!((i[2], i[3]), (CONTROL_H, CONTROL_H));

    assert_eq!(fill_of(&rt, "b-primary"), FG);
    assert_eq!(fill_of(&rt, "b-quiet"), control_fill());
    assert_eq!(
        fill_of(&rt, "b-destroy"),
        control_fill(),
        "destructive sits on the quiet fill, never a red fill"
    );
    assert_eq!(fill_of(&rt, "b-plain"), TRANSPARENT);
    assert_eq!(glass_draws(&rt), 1, "only the on-art button blurs");

    let (px, py) = rt.find("b-primary").expect("primary");
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.frame(1.0);
    assert!(rt.presented_pose("b-primary").expect("pose").scale() < 1.0);
    rt.pointer_up(px, py);
    rt.frame(1.1);
    for k in ["b-disabled", "b-busy"] {
        let r = rect(&rt, k);
        rt.pointer_down(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_up(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.frame(1.2);
    }
    assert_eq!(rt.state.hits, vec!["primary"]);
    assert!(has_a11y(&rt, "Save", "Button"));
    assert!(has_a11y(&rt, "Refresh devices", "Button"));
    assert!(has_a11y(&rt, "Search 48", "Button"));
    let tree = rt.accessibility_tree();
    let busy = &tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Saving"))
        .expect("busy")
        .1;
    assert!(busy.is_busy() && busy.is_disabled());
}

#[test]
fn icon_buttons_always_carry_their_name_as_a_tooltip() {
    let rt = runtime(BtnProbe::default(), btn_view, (1000.0, 300.0));
    let tree = rt.elements();
    let help = tree
        .iter()
        .find(|e| e.path.ends_with("i-refresh"))
        .and_then(|e| e.help.clone());
    assert_eq!(help.as_deref(), Some("Refresh devices"));
}

#[derive(Default)]
struct ChipProbe {
    picked: usize,
}

fn chip_view(s: &ChipProbe, _: &mut Cx<ChipProbe>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .child(chip_row([
            Chip::new("c-0", "All", s.picked == 0).on_press(|st: &mut ChipProbe| st.picked = 0),
            Chip::new("c-1", "Installed", s.picked == 1)
                .count("21")
                .on_press(|st: &mut ChipProbe| st.picked = 1),
            Chip::new("c-2", "Locked", false).disabled(true).build(),
        ]))
}

#[test]
fn active_chip_is_white_and_others_take_the_control_fill() {
    let mut rt = runtime(ChipProbe::default(), chip_view, (600.0, 120.0));
    assert_eq!(fill_of(&rt, "c-0"), FG);
    assert_eq!(fill_of(&rt, "c-1"), control_fill());
    assert_eq!(rect(&rt, "c-1")[3], CONTROL_H);
    let (x, y) = rt.find("c-1").expect("c-1");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    assert_eq!(rt.state.picked, 1);
    assert!(has_a11y(&rt, "Installed 21", "Tab"));
}

fn rows_view(_: &(), _: &mut Cx<()>) -> El {
    let long = "Automatically synchronize spatial audio equalization profiles across every connected USB DAC and wireless headset";
    col().w_full().h_full().fill(BG).padding(24.0).child(
        el().w(460.0).child(
            list_section(
                Some("Audio devices"),
                Some(Btn::quiet("rs-action", "Rescan").build()),
                vec![
                    ListRow::new("Short row")
                        .key("row-short")
                        .control(Btn::quiet("ctrl-short", "Test").build())
                        .build(),
                    ListRow::new(long)
                        .key("row-long")
                        .detail(Some(
                            "Exo reapplies the profile without interrupting audio.",
                        ))
                        .control(Btn::primary("ctrl-apply", "Apply").build())
                        .build(),
                    ListRow::new("Polling rate")
                        .key("row-changed")
                        .changed(Some("Changed from 1000 Hz"))
                        .control(Switch::new("ctrl-sw", "Polling", true).build())
                        .build(),
                ],
            )
            .key("rows-card"),
        ),
    )
}

#[test]
fn rows_are_open_with_a_hairline_below_and_controls_keep_their_place() {
    let rt = runtime((), rows_view, (800.0, 600.0));
    let card = rect(&rt, "rows-card");
    let short = rect(&rt, "row-short");
    assert!(short[3] >= ROW_MIN_H - 0.5, "{short:?}");
    let ctrl = rect(&rt, "ctrl-short");
    assert!(((ctrl[0] + ctrl[2]) - (card[0] + card[2])).abs() <= 1.0);
    let long = rect(&rt, "row-long");
    assert!(long[3] > ROW_MIN_H + 16.0, "long title wraps: {long:?}");
    let label = rect(&rt, "row-long-label");
    let apply = rect(&rt, "ctrl-apply");
    assert!(label[0] + label[2] <= apply[0] - ROW_GAP + 1.0);
    let hairline_below = rt.instances.iter().any(|i| {
        (i.rect[1] - (short[1] + short[3] - 1.0)).abs() <= 1.0
            && i.rect[3] <= 1.01
            && (i.fill[3] - hairline().a).abs() < 0.02
    });
    assert!(hairline_below, "row draws a 7% hairline below itself");
    assert!(rt.presented("row-changed-sub").is_some());
}

fn page_view(_: &(), _: &mut Cx<()>) -> El {
    page_frame("Storage")
        .key("pf")
        .title_key("pf-title")
        .action(Btn::quiet("pf-scan", "Scan").build())
        .action(Btn::primary("pf-clean", "Clean").build())
        .children((0..30).map(|i| {
            ListRow::new(format!("Drive {i}"))
                .key(format!("pf-row-{i}"))
                .build()
        }))
        .build()
}

#[test]
fn page_header_starts_at_88_and_turns_to_glass_when_content_scrolls_under() {
    let mut rt = runtime((), page_view, (1280.0, 800.0));
    let title = rect(&rt, "pf-title");
    assert!((title[0] - PAGE_X).abs() <= 0.5, "{title:?}");
    assert!(
        (title[1] - PAGE_TOP).abs() <= 3.0,
        "title top at 88: {title:?}"
    );
    let clean = rect(&rt, "pf-clean");
    assert!(((clean[0] + clean[2]) - (1280.0 - PAGE_X)).abs() <= 1.0);
    let glass_at_rest = rt.presented("pf-header-glass").map(|p| p.1).unwrap_or(0.0);
    assert!(glass_at_rest < 0.01, "no glass at rest: {glass_at_rest}");

    let mut t = 1.0;
    let (x, y) = (640.0, 500.0);
    rt.pointer_move(x, y);
    for _ in 0..20 {
        rt.wheel(x, y, -120.0);
        settle_at(&mut rt, &mut t);
    }
    rt.settle_all();
    settle_at(&mut rt, &mut t);
    let glass = rt.presented("pf-header-glass").expect("glass").1;
    assert!(glass > 0.95, "glass shows once rows scroll under: {glass}");
    let header = rect(&rt, "pf-header");
    assert!(
        (header[1] - TOP_BAR_H).abs() <= 1.0,
        "header holds under the top bar: {header:?}"
    );
    let scale = rt.presented_pose("pf-title").expect("title").scale();
    assert!(
        (scale - 22.0 / 30.0).abs() < 0.02,
        "title shrinks to 22: {scale}"
    );
}

#[derive(Default)]
struct SwitchProbe {
    on: bool,
    disabled_hits: usize,
}

fn switch_view(s: &SwitchProbe, _: &mut Cx<SwitchProbe>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(Switch::new("sw", "Standard", s.on).on_press(|st: &mut SwitchProbe| st.on = !st.on))
        .child(
            Switch::new("sw-dis", "Locked", true)
                .disabled(true)
                .on_press(|st: &mut SwitchProbe| st.disabled_hits += 1),
        )
}

#[test]
fn switch_is_44_by_26_and_disabled_never_fires() {
    let mut rt = runtime(SwitchProbe::default(), switch_view, (400.0, 200.0));
    let r = rect(&rt, "sw");
    assert_eq!((r[2], r[3]), (SWITCH_W, SWITCH_H));
    let (x, y) = rt.find("sw").expect("sw");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
    assert!(rt.state.on);
    let d = rect(&rt, "sw-dis");
    rt.pointer_down(d[0] + 4.0, d[1] + 4.0);
    rt.pointer_up(d[0] + 4.0, d[1] + 4.0);
    rt.frame(1.1);
    assert_eq!(rt.state.disabled_hits, 0);
    assert!(has_a11y(&rt, "Standard", "Switch"));
}

#[derive(Default)]
struct MenuProbe {
    menu_open: bool,
    select_open: bool,
    picked: String,
}

fn menu_view(s: &MenuProbe, cx: &mut Cx<MenuProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    let mut root = col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .child(select_trigger(
            SelectTrigger::new("sel", "Display mode", "Borderless").open(s.select_open),
            |st: &mut MenuProbe, _| st.select_open = !st.select_open,
        ));
    if s.menu_open {
        root = root.children(context_menu_layers(ContextMenuSpec {
            id: "ctx".into(),
            anchor: MenuAnchor::Point(40.0, 120.0),
            width: 200.0,
            open_submenu: None,
            return_focus: None,
            gamepad_focus: false,
            entries: vec![
                MenuEntry::Section("Game".into()),
                MenuEntry::item(
                    MenuItem::new("mi-play", "Play")
                        .icon(icon_play(16.0, FG))
                        .hint("Enter")
                        .on_select(|st: &mut MenuProbe, _| st.picked = "play".into()),
                ),
                MenuEntry::item(MenuItem::new("mi-fav", "Favorite").checked(true)),
                MenuEntry::Separator,
                MenuEntry::item(
                    MenuItem::new("mi-del", "Uninstall")
                        .icon(icon_trash(16.0, bad()))
                        .danger(),
                ),
                MenuEntry::item(MenuItem::new("mi-off", "Unavailable").disabled(true)),
            ],
            on_dismiss: Rc::new(|st: &mut MenuProbe, _| st.menu_open = false),
            on_submenu: Rc::new(|_: &mut MenuProbe, _, _| {}),
        }));
    }
    if s.select_open {
        root = root.children(select_menu_layers(SelectMenuSpec {
            id: "sl".into(),
            trigger_key: "sel".into(),
            selected: "borderless".into(),
            options: vec![
                SelectOption::new("full", "Fullscreen"),
                SelectOption::new("borderless", "Borderless"),
            ],
            width: 184.0,
            align: Align::Start,
            gamepad_focus: false,
            on_select: Rc::new(|st: &mut MenuProbe, v, _| st.picked = v.into()),
            on_dismiss: Rc::new(|st: &mut MenuProbe, _| st.select_open = false),
        }));
    }
    root
}

#[test]
fn menus_are_smoke_with_34_rows_and_keep_their_keyboard_paths() {
    let mut rt = runtime(
        MenuProbe {
            menu_open: true,
            ..MenuProbe::default()
        },
        menu_view,
        (800.0, 500.0),
    );
    for k in ["mi-play", "mi-fav", "mi-del", "mi-off"] {
        assert_eq!(rect(&rt, k)[3], MENU_ROW_H, "{k}");
    }
    assert_eq!(glass_draws(&rt), 1, "the menu is one Smoke surface");
    let frame = rt.liquid_glass_frame();
    assert!((frame.shapes[0].tint[3] - smoke_tint().a).abs() < 1e-3);
    let tree = rt.accessibility_tree();
    let fav = &tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Favorite"))
        .expect("fav")
        .1;
    assert_eq!(format!("{:?}", fav.toggled()), "Some(True)");
    let mut t = 1.0;
    let before = rt.instances.len();
    rt.update(|_, tx| tx.focus("mi-play", true));
    settle_at(&mut rt, &mut t);
    assert!(
        rt.instances.len() > before,
        "keyboard focus draws a visible row fill"
    );
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle_at(&mut rt, &mut t);
    assert_eq!(rt.state.picked, "play");
    assert!(!rt.state.menu_open);

    let (sx, sy) = rt.find("sel").expect("sel");
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    settle_at(&mut rt, &mut t);
    assert!(rt.state.select_open);
    assert_eq!(rect(&rt, "sl-opt-full")[3], MENU_ROW_H);
    assert_eq!(rect(&rt, "sel")[3], CONTROL_H);
}

#[derive(Default)]
struct ModalProbe {
    open: bool,
}

fn modal_view(s: &ModalProbe, cx: &mut Cx<ModalProbe>) -> El {
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    let mut root = el().w_full().h_full().fill(BG).child(
        row()
            .key("top-bar")
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(TOP_BAR_H),
    );
    if s.open {
        root = root.child(
            modal_host("m", |st: &mut ModalProbe| st.open = false)
                .title("Long dialog")
                .width(560.0)
                .children((0..40).map(|i| {
                    el().key(format!("m-row-{i}"))
                        .w_full()
                        .h(44.0)
                        .child(text(format!("Item {i}")).font(type_body()).color(FG))
                }))
                .build(),
        );
    }
    root
}

#[test]
fn raised_sheet_clamps_inside_the_window_and_closes_on_escape() {
    let mut rt = runtime(ModalProbe { open: true }, modal_view, (1280.0, 800.0));
    let card = rect(&rt, "m");
    assert!(
        card[1] >= TOP_BAR_H && card[1] + card[3] <= 800.0,
        "{card:?}"
    );
    assert_eq!(glass_draws(&rt), 0, "a raised sheet never blurs");
    assert_eq!(fill_of(&rt, "m"), raised());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(!rt.state.open);
}

#[test]
fn modal_open_and_close_pass_the_motion_gate() {
    use rune::motion_gate::Run;
    for reduce in [false, true] {
        let mut rt = runtime(ModalProbe { open: false }, modal_view, (1280.0, 800.0));
        rt.set_system_reduced_motion(reduce);
        let mut run = Run::new(rt, 120.0);
        run.idle(0.5);
        run.step();
        run.act("open", |r| r.update(|s, _| s.open = true));
        run.play(0.5);
        run.act("close", |r| r.update(|s, _| s.open = false));
        run.play(0.5);
        let pops: Vec<_> = run
            .finish()
            .into_iter()
            .filter(|f| matches!(f.kind, "pop-in" | "pop-out"))
            .collect();
        assert!(pops.is_empty(), "reduce_motion={reduce}: {pops:?}");
    }
}

#[derive(Default)]
struct SearchProbe {
    query: TextEdit,
    submitted: Vec<String>,
}

fn search_view(s: &SearchProbe, _: &mut Cx<SearchProbe>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(BG)
        .padding(24.0)
        .gap(12.0)
        .child(
            search_field("sf", &s.query, "Search your games")
                .width(260.0)
                .on_submit(|st: &mut SearchProbe| st.submitted.push(st.query.text.clone()))
                .on_edit(|st: &mut SearchProbe| &mut st.query)
                .key("sf-box"),
        )
        .child(empty_state(
            "No captures yet",
            Some("Record a clip to see it here."),
            None,
            EmptyTone::Neutral,
            vec![],
        ))
}

#[test]
fn search_pill_is_34_high_submits_and_clears() {
    let mut rt = runtime(
        SearchProbe {
            query: TextEdit::new("Hades"),
            submitted: Vec::new(),
        },
        search_view,
        (600.0, 400.0),
    );
    assert_eq!(rect(&rt, "sf-box")[3], CONTROL_H);
    rt.update(|_, tx| tx.focus("sf", true));
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.submitted, vec!["Hades"]);
    let clear = rect(&rt, "sf-clear");
    rt.pointer_down(clear[0] + clear[2] * 0.5, clear[1] + clear[3] * 0.5);
    rt.pointer_up(clear[0] + clear[2] * 0.5, clear[1] + clear[3] * 0.5);
    settle(&mut rt);
    assert!(rt.state.query.text.is_empty());
}

fn luminance(c: [f32; 3]) -> f32 {
    let lin = |v: f32| {
        let s = v / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn encoded(c: Color) -> [f32; 3] {
    [c.r, c.g, c.b].map(|v| rune::color::srgb_encode(v) * 255.0)
}

fn over(c: Color, under: [f32; 3]) -> [f32; 3] {
    let fg = encoded(c);
    std::array::from_fn(|i| c.a * fg[i] + (1.0 - c.a) * under[i])
}

#[test]
fn every_text_level_reads_at_4_5_on_every_stage_surface() {
    let void = encoded(BG);
    let raised_px = encoded(raised());
    let smoke_over_void = over(smoke_tint(), void);
    let control_on_void = encoded(control_fill());
    let control_on_raised = encoded(control_fill_raised());
    let surfaces = [
        ("Void", void),
        ("raised", raised_px),
        ("Smoke over Void", smoke_over_void),
        ("control on Void", control_on_void),
        ("control on raised", control_on_raised),
    ];
    let levels = [
        ("primary", encoded(FG)),
        ("secondary", encoded(fg_secondary())),
        ("tertiary", encoded(fg_tertiary())),
    ];
    for (surface, bg) in surfaces {
        for (level, fg) in levels {
            let c = contrast(fg, bg);
            assert!(c >= 4.5, "{level} on {surface}: {c:.2}:1");
        }
        let steps: Vec<f32> = levels.iter().map(|(_, fg)| contrast(*fg, bg)).collect();
        assert!(
            steps[0] > steps[1] && steps[1] > steps[2],
            "levels step down on {surface}"
        );
    }
    for (name, status) in [("good", good()), ("warn", warn()), ("bad", bad())] {
        for (surface, bg) in [
            ("Void", void),
            ("raised", raised_px),
            ("Smoke", smoke_over_void),
        ] {
            let c = contrast(encoded(status), bg);
            assert!(c >= 4.5, "{name} on {surface}: {c:.2}:1");
        }
    }
    let art = on_art_fill();
    for (backdrop, under) in [("dark art", [20.0; 3]), ("mid-grey art", [128.0; 3])] {
        let control = over(art, under);
        let c = contrast(encoded(FG), control);
        assert!(
            c >= 4.5,
            "white on an on-art control over {backdrop}: {c:.2}:1"
        );
    }
    let primary_ink = contrast(encoded(PRIMARY_FG), encoded(FG));
    assert!(primary_ink >= 15.0);
}

#[test]
fn smoke_over_void_renders_at_the_css_value_on_the_gpu() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        el().w_full()
            .h_full()
            .fill(BG)
            .child(crate::material::smoke(
                el().key("smoke").absolute(20.0, 20.0).size(200.0, 120.0),
            ))
    }
    let mut proof = Proof::new();
    let mut rt = Proof::runtime((), view, (240.0, 160.0), 1.0);
    settle(&mut rt);
    let px = proof.render(&mut rt, (240, 160));
    let inside = crate::proof::pixel(&px, 240, 120, 80);
    let want = crate::proof::srgb_over([30, 30, 30], 0.70, [7, 7, 7]);
    for c in 0..3 {
        assert!(
            inside[c].abs_diff(want[c]) <= 2,
            "Smoke over Void drew {inside:?}, CSS draws {want:?}"
        );
    }
}

fn gallery_runtime(ground: GalleryGround, size: (u32, u32)) -> Runtime<Gallery> {
    let mut g = Gallery::new(ground);
    g.height = size.1 as f32;
    if ground == GalleryGround::Art {
        g.art = Some(synthetic_art(320, 180));
    }
    g.covers = (0..4).map(|i| Some(synthetic_cover(i))).collect();
    let mut rt = Proof::runtime(g, gallery_view, (size.0 as f32, size.1 as f32), 1.0);
    for i in 0..30 {
        rt.frame(f64::from(i) / 60.0);
        rt.settle_all();
    }
    rt
}

fn synthetic_art(w: u32, h: u32) -> rune::Pixels {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let tx = x as f32 / w as f32;
            let ty = y as f32 / h as f32;
            let i = ((y * w + x) * 4) as usize;
            rgba[i] = (210.0 - 80.0 * ty + 30.0 * tx) as u8;
            rgba[i + 1] = (190.0 - 110.0 * ty) as u8;
            rgba[i + 2] = (150.0 - 120.0 * ty + 40.0 * (1.0 - tx)) as u8;
            rgba[i + 3] = 255;
        }
    }
    let px = rune::Pixels::new();
    px.set(w, h, rgba);
    px
}

fn synthetic_cover(seed: u32) -> rune::Pixels {
    let (w, h) = (60u32, 90u32);
    let base = [[64, 92, 158], [200, 180, 40], [150, 40, 50], [40, 90, 80]][seed as usize % 4];
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let k = 1.0 - y as f32 / h as f32 * 0.6;
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                rgba[i + c] = (base[c] as f32 * k) as u8;
            }
            rgba[i + 3] = 255;
        }
    }
    let px = rune::Pixels::new();
    px.set(w, h, rgba);
    px
}

#[test]
fn gallery_glass_stays_inside_the_blur_budget_and_off_void_controls() {
    let mut proof = Proof::new();
    let mut void = gallery_runtime(GalleryGround::Void, (1920, 1200));
    proof.render(&mut void, (1920, 1200));
    let void_stats = proof.glass_stats();
    let mut art = gallery_runtime(GalleryGround::Art, (1920, 1200));
    proof.render(&mut art, (1920, 1200));
    let art_stats = proof.glass_stats();
    assert!(
        void_stats.epochs <= EXO_MAX_BACKDROP_BLURS,
        "void band captures: {void_stats:?}"
    );
    assert!(
        art_stats.epochs <= EXO_MAX_BACKDROP_BLURS,
        "art band captures: {art_stats:?}"
    );
    assert!(
        art_stats.shapes > void_stats.shapes,
        "controls over art blur, over Void they do not: art {art_stats:?} void {void_stats:?}"
    );
    let void_controls_blurring = void
        .elements()
        .into_iter()
        .filter(|e| e.role == "button" && e.key.as_deref().is_some_and(|k| k.starts_with("g-")))
        .count();
    assert!(void_controls_blurring > 0);
    assert!(
        void_stats.shapes <= 16,
        "over Void only the bar capsules and floating layers blur: {void_stats:?}"
    );
}

#[test]
fn gallery_emits_no_border_outside_rings_and_dividers() {
    for ground in [GalleryGround::Void, GalleryGround::Art] {
        let rt = gallery_runtime(ground, (1920, 1200));
        let ring_owners = ["g-cover-a", "g-cover-b"];
        let mut offenders = Vec::new();
        for inst in &rt.instances {
            let is_rect = inst.params[1] == KIND_RECT;
            let width = inst.params[0];
            if !is_rect || width <= 0.0 || inst.border[3] <= 0.0 {
                continue;
            }
            let ring = ring_owners.iter().any(|k| {
                rt.presented(k).is_some_and(|(r, _)| {
                    let out = ART_RING_GAP + ART_RING_WIDTH;
                    inst.rect[2] > r[2] + out && inst.rect[3] > r[3] + out
                })
            });
            if !ring {
                offenders.push((inst.rect, width, inst.border));
            }
        }
        assert!(
            offenders.is_empty(),
            "{ground:?}: elements drew borders: {offenders:?}"
        );
    }
}

#[test]
#[ignore = "writes the kit gallery GPU proofs to EXO_PROOF_DIR"]
fn render_kit_gallery() {
    let dir = out_dir("exo-proofs-stage");
    let mut proof = Proof::new();
    let art = std::env::var_os("EXO_PROOF_ART")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|l| {
                std::path::PathBuf::from(l)
                    .join("ExoLauncher")
                    .join("covers")
                    .join("hero_steam_2215430.jpg")
            })
        })
        .and_then(|p| std::fs::read(p).ok());
    let covers_dir = std::env::var_os("LOCALAPPDATA").map(|l| {
        std::path::PathBuf::from(l)
            .join("ExoLauncher")
            .join("covers")
    });
    let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 512 << 20);
    let decode = |bytes: Vec<u8>| -> Option<rune::Pixels> {
        let img = cache.load(bytes);
        img.wait().ok()?;
        Some(img.pixels().clone())
    };
    let art_px = art.and_then(&decode);
    let cover_px: Vec<Option<rune::Pixels>> = ["1245620", "1091500", "814380", "292030"]
        .iter()
        .map(|id| {
            covers_dir
                .as_ref()
                .and_then(|d| std::fs::read(d.join(format!("{id}_2x.jpg"))).ok())
                .and_then(&decode)
        })
        .collect();
    for (ground, name) in [
        (GalleryGround::Void, "kit-gallery-void"),
        (GalleryGround::Art, "kit-gallery-art"),
    ] {
        for size in [(1920u32, 1200u32)] {
            let mut g = Gallery::new(ground);
            g.height = size.1 as f32;
            g.art = if ground == GalleryGround::Art {
                art_px.clone().or_else(|| Some(synthetic_art(320, 180)))
            } else {
                None
            };
            g.covers = cover_px
                .iter()
                .enumerate()
                .map(|(i, c)| c.clone().or_else(|| Some(synthetic_cover(i as u32))))
                .collect();
            let mut rt = Proof::runtime(g, gallery_view, (size.0 as f32, size.1 as f32), 1.0);
            for i in 0..45 {
                rt.frame(f64::from(i) / 60.0);
                rt.settle_all();
            }
            as_window(&mut rt);
            let path = dir.join(format!("{name}-{}x{}.png", size.0, size.1));
            proof.save(&mut rt, size, &path);
        }
    }
}

#[test]
fn section_head_is_a_label_on_a_ten_percent_hairline() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col().w_full().h_full().fill(BG).padding(24.0).child(
            section_head("Health", Some(Btn::quiet("sh-act", "Check again").build())).key("sh"),
        )
    }
    let rt = runtime((), view, (600.0, 200.0));
    let sh = rect(&rt, "sh");
    let line = rt.instances.iter().any(|i| {
        (i.rect[1] - (sh[1] + sh[3] - 1.0)).abs() <= 1.0
            && i.rect[3] <= 1.01
            && (i.fill[3] - hairline_strong().a).abs() < 0.02
    });
    assert!(line, "section header sits on a 10% hairline");
    let _ = Ground::Void;
}
