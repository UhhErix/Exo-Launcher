use crate::liquid_glass_proof::{Frost, overlap, same, scene, seed_solid_art};
use crate::state::{AppState, ContextMenuTarget};
use exo_kit::{
    glass,
    proof::{self, luminance},
};
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig, RgbaFrame};
use rune::{App, AppSpec, Cx, El, Runtime, el, row, text};

pub(crate) fn check_surface(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    let rect = proof::to_device(
        rt,
        rt.presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0,
    );
    let slot = rt
        .effect_slots()
        .find(|s| glass::is_floating(*s) && same(s.rect, rect))
        .unwrap_or_else(|| panic!("no floating glass at {key}: {rect:?}"));
    let tree = rt.elements();
    let root = tree
        .iter()
        .position(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap();
    for (i, node) in tree.iter().enumerate() {
        let mut parent = node.parent;
        while let Some(j) = parent {
            if j == root {
                assert_eq!(node.backdrop_blur, 0., "{key} child {i}");
                let r = proof::to_device(rt, node.rect);
                assert!(
                    !rt.effect_slots().any(|s| s.index > slot.index
                        && glass::is_glass_surface(s)
                        && same(s.rect, r)),
                    "nested glass at {key} child {i}"
                );
                break;
            }
            parent = tree[j].parent;
        }
    }
    rect
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn floating_library_menus() {
    let _reset = Frost;
    let _glass = glass::compositor();
    for key in [
        "library-more-menu",
        "library-add-menu",
        "dd-library-sort-menu",
    ] {
        let mut rt =
            proof::Proof::runtime(scene("all-games"), crate::shell::view, (1920., 1080.), 1.);
        proof::settle(&mut rt);
        rt.update(|s, _| match key {
            "library-more-menu" => s.library_more_open = true,
            "library-add-menu" => s.library_add_open = true,
            _ => s.toggle_dropdown(crate::state::OpenDropdown::LibrarySort),
        });
        proof::settle(&mut rt);
        check_surface(&rt, key);
    }
}

fn settings() -> AppState {
    let mut s = scene("settings");
    s.pc.settings_section = crate::settings_state::SettingsSection::General;
    s
}

#[test]
fn floating_real_overlays_and_idle_wakes() {
    let _reset = Frost;
    let _glass = glass::compositor();
    for (page, action, key) in [
        ("music-home", crate::today::TODAY_KEY, "today-panel"),
        ("settings", "set-text-size-select", "dd-text-size-menu"),
        (
            "settings",
            "set-music-service-select",
            "dd-music-service-menu",
        ),
        ("all-games", "search-capsule", "command-palette"),
        ("settings", "confirm", "set-import"),
    ] {
        let mut state = if page == "settings" {
            settings()
        } else {
            scene(page)
        };
        state.today = crate::today::TodayState::demo();
        let mut rt = proof::Proof::runtime(state, crate::shell::view, (1920., 1080.), 1.);
        proof::settle(&mut rt);
        if action == "confirm" {
            rt.update(|s, _| s.wp4.backup_confirm_import = true);
        } else if action == "search-capsule" {
            rt.update(|s, _| s.palette_open = true);
        } else {
            click(&mut rt, action);
        }
        proof::settle(&mut rt);
        check_surface(&rt, key);
    }
    let mut rt = proof::Proof::runtime(
        AppState::with_demo_games(),
        crate::shell::view,
        (1280., 800.),
        1.,
    );
    proof::settle(&mut rt);
    let (x, y) = rt.find("nav-settings").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    proof::settle(&mut rt);
    check_surface(&rt, "exo-ctx-menu");
    for i in 1..=60 {
        rt.frame(i as f64 / 60.);
    }
    let mut draws = 0;
    for i in 61..=260 {
        draws += usize::from(rt.frame(i as f64 / 60.));
    }
    assert_eq!(draws, 0);
    check_surface(&rt, "exo-ctx-menu");
}

fn stepper<S: 'static + Default>(
    size: (f32, f32),
    view: fn(&S, &mut Cx<S>) -> El,
) -> HeadlessStepper<S> {
    with_compositor(size, view, glass::compositor())
}

fn with_compositor<S: 'static + Default>(
    size: (f32, f32),
    view: fn(&S, &mut Cx<S>) -> El,
    compositor: glass::GlassCompositor,
) -> HeadlessStepper<S> {
    let mut spec = AppSpec::new("Floating glass", size, S::default, view);
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    App::new(spec)
        .effect_compositor(compositor)
        .headless_stepper(HeadlessStepperConfig {
            size: Some(size),
            scale: 1.,
            gpu_timestamps: false,
            ..Default::default()
        })
        .unwrap()
}

fn settle<S: 'static>(step: &mut HeadlessStepper<S>) {
    for _ in 0..5 {
        step.runtime_mut().invalidate();
        step.step_frame().unwrap();
        step.runtime_mut().settle_all();
    }
}

#[derive(Default)]
struct Field {
    kind: u8,
    labels: bool,
    scrim: bool,
    selected: bool,
}

fn sample(s: &Field, _: &mut Cx<Field>) -> El {
    use exo_kit::*;
    glass::begin_frame();
    let mut root = el().size(480., 240.).fill(match s.kind {
        0 => FG,
        1 => rune::Color {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.,
        },
        _ => BG,
    });
    if s.kind == 2 {
        for i in 0..14 {
            root = root.child(
                text("Bright lettering on black ".repeat(5))
                    .font(type_menu())
                    .color(FG)
                    .absolute(0., i as f32 * 18.),
            );
        }
    }
    root = root.child(glass::frame_capture());
    if s.scrim {
        root = root.child(el().absolute(0., 0.).size(480., 240.).fill(scrim_fill()));
    }
    let mut line = row()
        .w_full()
        .h(48.)
        .center_y()
        .justify_between()
        .px(exo_kit::SPACE_16)
        .key("sample-row")
        .hit()
        .hover(hover_fill());
    if s.labels {
        line = line
            .child(text("Library").font(type_menu()).color(FG))
            .child(menu_hint("Shift"));
    }
    let selected = palette_row_with_action("selected", el(), "", None, None, s.selected);
    root.child(
        menu_surface(
            "test-menu".into(),
            320.,
            rune::Vec2::new(0., 0.),
            vec![line, selected],
        )
        .absolute(80., 50.),
    )
}

fn lum(frame: &RgbaFrame, x: u32, y: u32) -> f32 {
    let [r, g, b, _] = proof::pixel(&frame.bytes, frame.width, x, y);
    luminance([r, g, b])
}

#[test]
fn floating_rendered_contrast_and_scrim() {
    let _reset = Frost;
    let mut step = stepper((480., 240.), sample);
    for kind in 0..4 {
        *step.state_mut() = Field {
            kind,
            ..Field::default()
        };
        step.runtime_mut().pointer_move(1., 1.);
        settle(&mut step);
        let plain = step.read_rgba_buffer().unwrap();
        let (_, cy) = step.runtime().find("sample-row").unwrap();
        let (_, sy) = step.runtime().find("selected").unwrap();
        let mut brightest = 0f32;
        for y in cy as u32 - 20..cy as u32 + 20 {
            for x in 106..374 {
                brightest = brightest.max(lum(&plain, x, y));
            }
        }
        if kind == 3 {
            assert_eq!(brightest, 0.);
        }
        step.state_mut().labels = true;
        settle(&mut step);
        let ink = step.read_rgba_buffer().unwrap();
        let mut max = [0f32; 2];
        for y in cy as u32 - 20..cy as u32 + 20 {
            for x in 95..385 {
                let i = usize::from(x > 240);
                max[i] = max[i].max(lum(&ink, x, y));
            }
        }
        let ratios = max.map(|v| (v + 0.05) / (brightest + 0.05));
        eprintln!("field={kind} luminance={brightest:.4} ink={ratios:?}");
        assert!(ratios[0] >= 4.5 && ratios[1] >= 3.);
        if kind == 0 || kind == 3 {
            step.state_mut().selected = true;
            step.runtime_mut().pointer_move(235., cy);
            settle(&mut step);
            let active = step.read_rgba_buffer().unwrap();
            for (name, y) in [("hover", cy), ("selected", sy)] {
                let ratio =
                    (lum(&active, 235, y as u32) + 0.05) / (lum(&plain, 235, y as u32) + 0.05);
                eprintln!("field={kind} {name}={ratio:.3}");
                assert!(ratio > 1.05);
            }
        }
        if kind == 0 {
            step.runtime_mut().pointer_move(1., 1.);
            step.state_mut().scrim = true;
            settle(&mut step);
            let dim = step.read_rgba_buffer().unwrap();
            let inside = lum(&dim, 235, cy as u32);
            let outside = lum(&dim, 10, cy as u32);
            eprintln!("scrim inside={inside} outside={outside}");
            assert!(inside > 0. && inside < brightest && outside > inside);
        }
    }
}

#[test]
fn palette_selection_reads_on_light_middle_and_dark_glass_and_responds_to_the_pointer() {
    fn commands(s: &Field, _: &mut Cx<Field>) -> El {
        use exo_kit::*;
        glass::begin_frame();
        let background = match s.kind {
            0 => FG,
            1 => hex(0xb0b0b0, 1.0),
            2 => hex(0x808080, 1.0),
            3 => segment_selected(),
            _ => BG,
        };
        // Keep the isolated row mounted to measure its held ink. Pin closes on down.
        let choice = palette_row_with_action("command", el(), "Library", None, None, s.selected)
            .on_press(|_: &mut Field| {});
        let card = if s.scrim {
            palette_sheet("choices", 320., el(), choice)
                .continuous_corners()
                .modal_tx(true, |_: &mut Field, _| {})
                .modal_scrim(scrim_fill())
        } else {
            menu_surface(
                "choices".into(),
                320.,
                rune::Vec2::new(0., 0.),
                vec![choice],
            )
        };
        el().size(480., 240.)
            .fill(background)
            .child(glass::frame_capture())
            .child(card.absolute(80., 24.))
    }
    let _reset = Frost;
    let mut step = stepper((480., 240.), commands);
    for (kind, scrim) in (0..5).flat_map(|kind| [(kind, false), (kind, true)]) {
        *step.state_mut() = Field {
            kind,
            scrim,
            ..Field::default()
        };
        step.runtime_mut().pointer_move(1., 1.);
        settle(&mut step);
        let plain = step.read_rgba_buffer().unwrap();
        let (_, y) = step.runtime().find("command").unwrap();
        let backdrop = |frame: &RgbaFrame| lum(frame, 270, y as u32);
        let ink = |frame: &RgbaFrame, from: u32, to: u32| {
            (y as u32 - 14..y as u32 + 14)
                .flat_map(|line| (from..to).map(move |x| lum(frame, x, line)))
                .fold(0f32, f32::max)
        };
        step.state_mut().selected = true;
        settle(&mut step);
        let rest = step.read_rgba_buffer().unwrap();
        let floor = backdrop(&rest);
        assert!(
            (floor + 0.05) / (backdrop(&plain) + 0.05) > 1.05,
            "{kind} {floor}"
        );
        let hint = ink(&rest, 300, 383);
        assert!(
            (hint + 0.05) / (floor + 0.05) >= 4.5,
            "Enter {kind}: {hint} over {floor}"
        );
        step.runtime_mut().pointer_move(270., y);
        settle(&mut step);
        let hovered = step.read_rgba_buffer().unwrap();
        let hover = backdrop(&hovered);
        assert!(
            (floor + 0.05) / (hover + 0.05) > 1.05,
            "hover {kind}: {floor} to {hover}"
        );
        let plain = backdrop(&plain);
        eprintln!(
            "palette {kind} scrim={scrim}: plain={plain:.4} rest={floor:.4} hover={hover:.4}"
        );
        if scrim {
            assert!(
                (hover + 0.05) / (plain + 0.05) > 1.05,
                "hover still marks the selection in the palette on {kind}"
            );
        }
        assert!(
            (ink(&hovered, 300, 383) + 0.05) / (hover + 0.05) >= 4.5,
            "hovered Enter {kind} scrim={scrim}"
        );
        step.runtime_mut().pointer_down(270., y);
        settle(&mut step);
        let held = step.read_rgba_buffer().unwrap();
        let title = ink(&held, 163, 264);
        assert!(title < ink(&hovered, 163, 264), "press {kind}");
        assert!(
            (title + 0.05) / (backdrop(&held) + 0.05) >= 4.5,
            "held title {kind}"
        );
        step.runtime_mut().pointer_up(270., y);
    }
}

#[test]
fn a_closing_dialog_retains_the_latest_same_size_artwork() {
    #[derive(Default)]
    struct Card {
        art: rune::Pixels,
        closing: bool,
    }

    fn view(s: &Card, _: &mut Cx<Card>) -> El {
        glass::begin_frame();
        let card = exo_kit::material(
            el().key("art-dialog").size(144., 80.),
            exo_kit::Material::Dialog,
            exo_kit::Ground::Void,
        );
        let host = el()
            .size(144., 80.)
            .absolute(80., 24.)
            .layer_opacity(if s.closing { 0.9 } else { 1.0 })
            .child(card)
            .child(el().size(8., 8.).fill(exo_kit::FG).absolute(46., 10.));
        el().size(256., 128.)
            .fill(exo_kit::BG)
            .child(
                el().size(256., 128.)
                    .pixels_fit(&s.art, rune::SurfaceFit::Fill),
            )
            .child(glass::frame_capture())
            .child(host)
    }

    let _reset = Frost;
    glass::follow_system(false);
    let mut step = with_compositor(
        (256., 128.),
        view,
        glass::compositor().track_frame_identity(),
    );
    let art = step.state_mut().art.clone();
    art.set(64, 32, [215, 28, 12, 255].repeat(64 * 32));
    settle(&mut step);
    let pixel = |frame: &RgbaFrame, x, y| proof::pixel(&frame.bytes, frame.width, x, y);
    let before = step.read_rgba_buffer().unwrap();
    let [r, _, b, _] = pixel(&before, 128, 64);
    assert!(r > b, "expected the original red art");
    assert!(glass::identical_to_last_frame());
    let frame = |step: &mut HeadlessStepper<Card>| {
        step.runtime_mut().invalidate();
        step.step_frame().unwrap();
        step.read_rgba_buffer().unwrap()
    };
    let mut row = [16, 28, 215, 255].repeat(46);
    row.extend([215, 28, 12, 255].repeat(18));
    art.set(64, 32, row.repeat(32));
    let updated = frame(&mut step);
    let changed = !glass::identical_to_last_frame();
    let [r, _, b, _] = pixel(&updated, 152, 64);
    assert!(b > r, "expected the new blue art");
    let [r, _, b, _] = pixel(&updated, 208, 64);
    assert!(r > b, "the right edge still sees red");
    step.state_mut().closing = true;
    art.set(64, 32, [0, 0, 0, 255].repeat(64 * 32));
    for width in [256., 255., 273.] {
        if width != 256. {
            step.resize((width, 128.), 1.).unwrap();
        }
        let closing = frame(&mut step);
        assert_eq!(
            glass::retained_floating_last_frame(),
            1,
            "view lost at width {width}"
        );
        assert_eq!(glass::fallback_draws_last_frame(), 0);
        assert_eq!(pixel(&closing, 4, 4), [0, 0, 0, 255]);
        let [r, _, b, _] = pixel(&closing, 208, 64);
        assert!(r > b, "retained right edge should still be red");
        for (x, y) in [(152, 64), (152, 26), (92, 36)] {
            let [r, _, b, _] = pixel(&closing, x, y);
            assert!(b > r && b >= 64, "stale retained art at {x},{y}: {r} {b}");
        }
    }
    assert!(
        changed,
        "same-size replacement incorrectly counted as identical"
    );
}

#[test]
fn an_anonymous_card_never_reuses_a_previous_cards_capture() {
    fn view(closing: &bool, _: &mut Cx<bool>) -> El {
        glass::begin_frame();
        let card = exo_kit::material(
            el().size(144., 80.),
            exo_kit::Material::Dialog,
            exo_kit::Ground::Void,
        );
        el().size(256., 128.)
            .fill(if *closing { exo_kit::BG } else { exo_kit::FG })
            .child(glass::frame_capture())
            .child(
                el().size(144., 80.)
                    .absolute(80., 24.)
                    .layer_opacity(if *closing { 0.9 } else { 1. })
                    .child(card)
                    .child(el().size(8., 8.).fill(exo_kit::FG).absolute(46., 10.)),
            )
    }
    let _reset = Frost;
    let mut step = stepper((256., 128.), view);
    settle(&mut step);
    assert_eq!(glass::fallback_draws_last_frame(), 0);
    assert_eq!(glass::glass_draws_last_frame(), 1);
    *step.state_mut() = true;
    step.runtime_mut().invalidate();
    step.step_frame().unwrap();
    assert_eq!(glass::retained_floating_last_frame(), 0);
    assert_eq!(glass::fallback_draws_last_frame(), 1);
    let frame = step.read_rgba_buffer().unwrap();
    assert_eq!(
        proof::pixel(&frame.bytes, frame.width, 152, 64),
        [0, 0, 0, 255]
    );
}

#[derive(Clone, Copy, Default)]
enum CardState {
    #[default]
    Open,
    Closing,
    Gone,
}

#[derive(Default)]
struct Stack {
    drawer: CardState,
    dialog: CardState,
    update: bool,
    stripes: bool,
}

fn stack_view(state: &Stack, _: &mut Cx<Stack>) -> El {
    use CardState::*;
    use exo_kit::{BG, FG, Ground, Material, material};
    glass::begin_frame();
    let panel = |key: &'static str, x, phase| {
        let card = material(
            el().key(key).size(108., 88.),
            Material::Dialog,
            Ground::Void,
        );
        el().size(108., 88.)
            .absolute(x, 20.)
            .layer_opacity(if matches!(phase, Closing) { 0.9 } else { 1.0 })
            .child(card)
            .child(el().size(8., 8.).fill(FG).absolute(20., 8.))
    };
    let mut base = el().size(256., 128.).fill(BG).child(glass::frame_capture());
    if matches!(state.drawer, Open) {
        let color = if state.update {
            rune::Color { g: 1., ..BG }
        } else {
            rune::Color { r: 1., ..BG }
        };
        base = base.child(el().size(256., 128.).absolute(0., 0.).fill(color));
    }
    if state.stripes {
        for x in (34..100).step_by(2) {
            base = base.child(el().absolute(x as f32, 44.).size(1., 40.).fill(BG));
        }
    }
    if !matches!(state.drawer, Gone) {
        base = base.child(panel("drawer", 12., state.drawer));
    }
    if matches!(state.dialog, Open) {
        base = base.child(
            el().size(256., 128.)
                .absolute(0., 0.)
                .fill(rune::Color { b: 1., ..BG }),
        );
    }
    if !matches!(state.dialog, Gone) {
        base = base.child(panel("confirm", 136., state.dialog));
    }
    base
}

#[test]
fn stacked_dialogs_keep_separate_views_through_simultaneous_and_staggered_exits() {
    use CardState::*;
    let _reset = Frost;
    glass::follow_system(false);
    let mut step = stepper((256., 128.), stack_view);
    let frame = |step: &mut HeadlessStepper<Stack>, drawer, dialog| {
        *step.state_mut() = Stack {
            drawer,
            dialog,
            update: true,
            stripes: false,
        };
        step.runtime_mut().invalidate();
        step.step_frame().unwrap();
        assert_eq!(glass::fallback_draws_last_frame(), 0);
        step.read_rgba_buffer().unwrap()
    };
    let check = |image: &RgbaFrame, x, channel: usize| {
        let rgb = proof::pixel(&image.bytes, image.width, x, 64);
        assert!(
            rgb[channel] > 60 && (0..3).all(|c| c == channel || rgb[c] < 40),
            "wrong backdrop for card at {x}: {rgb:?} expected channel {channel}"
        );
    };
    settle(&mut step);
    let both = frame(&mut step, Closing, Closing);
    assert_eq!(glass::retained_floating_last_frame(), 2);
    check(&both, 66, 0);
    check(&both, 190, 2);
    *step.state_mut() = Stack::default();
    settle(&mut step);
    let top = frame(&mut step, Open, Closing);
    check(&top, 66, 1);
    check(&top, 190, 2);
    let bottom = frame(&mut step, Closing, Gone);
    check(&bottom, 66, 1);
    assert_eq!(glass::retained_floating_last_frame(), 1);
}

#[test]
fn floating_frame_identity_distinguishes_direct_from_blurred_samples() {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            glass::set_look(glass::Look::default());
            glass::set_diffusion_override(None);
        }
    }
    let _reset = (Frost, Reset);
    glass::follow_system(false);
    glass::set_look(glass::Look::CalmClear);
    let mut step = with_compositor(
        (256., 128.),
        stack_view,
        glass::compositor().track_frame_identity(),
    );
    step.state_mut().dialog = CardState::Gone;
    step.state_mut().stripes = true;
    settle(&mut step);
    assert!(glass::identical_to_last_frame());
    assert!(glass::blur_passes_last_frame() > 0);
    let blurred = step.read_rgba_buffer().unwrap();
    glass::set_diffusion_override(Some(0.));
    step.runtime_mut().invalidate();
    step.step_frame().unwrap();
    assert_eq!(glass::blur_passes_last_frame(), 0);
    assert!(
        !glass::identical_to_last_frame(),
        "direct samples replaced blurred glass"
    );
    let direct = step.read_rgba_buffer().unwrap();
    let red = |x| proof::pixel(&direct.bytes, direct.width, x, 64)[0];
    assert!(
        red(66) < 8 && red(67) > 64,
        "lost direct stripes: {} {}",
        red(66),
        red(67)
    );
    assert!(blurred.bytes != direct.bytes);
    glass::set_diffusion_override(None);
    step.runtime_mut().invalidate();
    step.step_frame().unwrap();
    assert!(!glass::identical_to_last_frame());
    assert!(step.read_rgba_buffer().unwrap().bytes == blurred.bytes);
}

type Change = fn(&mut AppState);

/// Steps through a card's open or close. Returns the first frame whose floating glass drew
/// without the window behind it (with the elements under each floating slot), and how many
/// frames drew a card from the compositor's retained view of the window.
fn glass_through_motion(step: &mut HeadlessStepper<AppState>, what: &str) -> (Option<String>, u32) {
    let mut retained = 0;
    for frame in 0..40 {
        step.step_frame().unwrap();
        retained += u32::from(glass::retained_floating_last_frame() > 0);
        let bad = (
            glass::unsampled_floating_last_frame(),
            glass::fallback_draws_last_frame(),
        );
        if bad != (0, 0) {
            let rt = step.runtime();
            let tree = rt.elements();
            let slots: Vec<_> = rt
                .effect_slots()
                .filter(|s| glass::is_floating(*s))
                .map(|slot| {
                    let owners: Vec<_> = tree
                        .iter()
                        .filter(|e| same(proof::to_device(rt, e.rect), slot.rect))
                        .map(|e| (e.key.clone(), e.exiting))
                        .collect();
                    (slot.rect, owners)
                })
                .collect();
            return (
                Some(format!(
                    "{what}, frame {frame}: (unsampled, fallback) = {bad:?}, floating {slots:?}"
                )),
                retained,
            );
        }
    }
    (None, retained)
}

#[test]
fn glass_cards_see_the_window_behind_them_while_they_open_and_close() {
    let _reset = Frost;
    glass::set_adaptive_override(Some(false));
    let cases: [(&str, &str, Change, Change); 9] = [
        (
            "all-games",
            "library-drop-card",
            |s| s.lib.library_file_hover = true,
            |s| s.lib.library_file_hover = false,
        ),
        (
            "all-games",
            "exo-ctx-menu",
            |s| {
                let id = s.games[0].id.clone();
                s.open_context_menu(ContextMenuTarget::GameCard(id), 900., 500.);
            },
            AppState::close_context_menu,
        ),
        (
            "all-games",
            "settings-modal",
            AppState::open_settings,
            AppState::close_settings,
        ),
        (
            "settings",
            "dd-text-size-menu",
            |s| s.toggle_dropdown(crate::state::OpenDropdown::TextSize),
            AppState::close_dropdown,
        ),
        (
            "settings",
            "set-import",
            |s| s.wp4.backup_confirm_import = true,
            |s| s.wp4.backup_confirm_import = false,
        ),
        (
            "music-home",
            "today-panel",
            AppState::today_toggle,
            AppState::today_close,
        ),
        (
            "all-games",
            "downloads-sheet",
            AppState::open_downloads,
            AppState::close_downloads,
        ),
        (
            "all-games",
            "activate-key-modal",
            |s| s.key_modal_open = true,
            AppState::close_key_modal,
        ),
        (
            "all-games",
            "command-palette",
            |s| s.palette_open = true,
            AppState::close_palette,
        ),
    ];
    let mut black = Vec::new();
    for (page, key, open, close) in cases {
        let mut state = if page == "settings" {
            settings()
        } else {
            scene(page)
        };
        state.today = crate::today::TodayState::demo();
        for game in &state.games {
            if let Some(url) = &game.cover_url {
                seed_solid_art(&state, url, [255; 3], (300, 450));
            }
        }
        let mut step = stepper((1920., 1080.), crate::shell::view);
        *step.state_mut() = state;
        settle(&mut step);
        step.runtime().state.images.borrow_mut().wait_pending();
        settle(&mut step);
        // Real input where the test can give it: Rune plays entrances only for commits input
        // caused, so these two open with their fade-in as they do for a user.
        if key == "exo-ctx-menu" {
            open_card(step.runtime_mut());
        } else if key == "settings-modal" {
            click(step.runtime_mut(), "nav-settings");
        } else {
            step.runtime_mut().update(move |s, tx| {
                tx.animated();
                open(s);
            });
        }
        black.extend(glass_through_motion(&mut step, &format!("{key} opening")).0);
        check_surface(step.runtime(), key);
        step.runtime_mut().update(move |s, tx| {
            tx.animated();
            close(s);
        });
        let (closing, retained) = glass_through_motion(&mut step, &format!("{key} closing"));
        black.extend(closing);
        // Settings and the sheets close by fading their holder, so their glass must have drawn
        // from the retained view rather than fading out as a black card.
        if matches!(
            key,
            "settings-modal" | "downloads-sheet" | "activate-key-modal" | "library-drop-card"
        ) {
            assert!(retained > 0, "{key} closed without the retained view");
        }
        assert!(
            !step
                .runtime()
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(key)),
            "{key} is still mounted"
        );
    }
    assert!(
        black.is_empty(),
        "glass drawn without the window behind it: {black:#?}"
    );
}

fn open_card(rt: &mut Runtime<AppState>) {
    let [x, y, _, _] = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.as_ref())
        .filter(|key| key.starts_with("grid-cover-"))
        .filter_map(|key| rt.presented(key).map(|p| p.0))
        .filter(|r| r[0] > 360. && r[1] > 80.)
        .min_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])))
        .expect("library cover");
    rt.secondary_down(x + 16., y + 24.);
    rt.secondary_up(x + 16., y + 24.);
}

#[test]
fn floating_library_returns_to_base_passes() {
    let _reset = Frost;
    glass::set_adaptive_override(Some(false));
    let mut step = stepper((1920., 1080.), crate::shell::view);
    *step.state_mut() = scene("all-games-scrolled");
    settle(&mut step);
    let base = (
        glass::surfaces_total_last_frame(),
        glass::blur_passes_last_frame(),
    );
    eprintln!("closed Library {base:?}");
    assert_eq!(base.1, 4);
    assert_eq!(glass::backdrop_captures_last_frame(), 1);
    assert!(!step.runtime().effect_slots().any(glass::is_floating));
    open_card(step.runtime_mut());
    settle(&mut step);
    check_surface(step.runtime(), "exo-ctx-menu");
    assert_eq!(glass::surfaces_total_last_frame(), base.0 + 1);
    step.runtime_mut().update(|s, _| s.close_context_menu());
    settle(&mut step);
    assert_eq!(
        (
            glass::surfaces_total_last_frame(),
            glass::blur_passes_last_frame()
        ),
        base
    );
}

fn save(step: &mut HeadlessStepper<AppState>, name: &str, keys: &[&str]) {
    let dir = proof::out_dir("glass-menus");
    let frame = step.read_rgba_buffer().unwrap();
    let stem = format!("{name}-{}", frame.width);
    let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.bytes).unwrap();
    image.save(dir.join(format!("{stem}.png"))).unwrap();
    for key in keys {
        let rt = step.runtime();
        let [x, y, w, h] = check_surface(rt, key);
        eprintln!("{stem} {key} {x} {y} {w} {h}");
        let left = (x - 14.).floor() as u32;
        let top = (y - 14.).floor() as u32;
        let width = ((x + w + 14.).ceil() as u32).min(image.width()) - left;
        let height = ((y + h + 14.).ceil() as u32).min(image.height()) - top;
        let crop = image::imageops::crop_imm(&image, left, top, width, height).to_image();
        crop.save(dir.join(format!("{stem}-{key}-1x.png"))).unwrap();
        image::imageops::resize(
            &crop,
            width * 3,
            height * 3,
            image::imageops::FilterType::Nearest,
        )
        .save(dir.join(format!("{stem}-{key}-3x.png")))
        .unwrap();
    }
    assert_eq!(glass::fallback_draws_last_frame(), 0);
}

fn proofs() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = Frost;
    assert!(crate::liquid_glass_proof::has_covers());
    for (w, h) in [(1920., 1080.), (2560., 1440.)] {
        for name in [
            "library", "today", "white", "red", "black", "select", "palette", "confirm", "dock",
            "opening",
        ] {
            if w > 1920. && !matches!(name, "library" | "today") {
                continue;
            }
            let mut s = match name {
                "today" | "dock" => scene("music-home"),
                "select" | "confirm" => settings(),
                "black" => scene("home"),
                _ => scene("all-games-scrolled"),
            };
            s.chrome.top_bar_width = w;
            s.chrome.window_height = h;
            s.today = crate::today::TodayState::demo();
            if matches!(name, "white" | "red") {
                let rgb = if name == "white" {
                    [255; 3]
                } else {
                    [255, 0, 0]
                };
                for game in s.games.iter().take(10) {
                    if let Some(url) = &game.cover_url {
                        seed_solid_art(&s, url, rgb, (300, 450));
                    }
                }
            }
            let mut step = stepper((w, h), crate::shell::view);
            *step.state_mut() = s;
            settle(&mut step);
            step.runtime().state.images.borrow_mut().wait_pending();
            settle(&mut step);
            let rt = step.runtime_mut();
            let key = match name {
                "today" => {
                    click(rt, crate::today::TODAY_KEY);
                    "today-panel"
                }
                "select" => {
                    click(rt, "set-text-size-select");
                    "dd-text-size-menu"
                }
                "confirm" => {
                    rt.update(|s, _| s.wp4.backup_confirm_import = true);
                    "set-import"
                }
                "palette" => {
                    rt.update(|s, _| s.palette_open = true);
                    "command-palette"
                }
                "dock" => {
                    let (x, y) = rt.find("music-transport-bar").unwrap();
                    rt.update(move |s, _| {
                        s.media.music_menu = Some(crate::media_state::MusicMenu::CardMore {
                            card: s.media.music_home_sections[6].items[0].clone(),
                            point: (x - 100., y + 20.),
                        })
                    });
                    "music-menu-card-menu"
                }
                "black" => {
                    rt.update(|s, _| {
                        s.open_context_menu(
                            ContextMenuTarget::GameCard(s.games[0].id.clone()),
                            1550.,
                            650.,
                        )
                    });
                    "exo-ctx-menu"
                }
                _ => {
                    open_card(rt);
                    "exo-ctx-menu"
                }
            };
            if name == "opening" {
                for i in 0..14 {
                    step.step_frame().unwrap();
                    if [1, 3, 6, 13].contains(&i) {
                        save(&mut step, &format!("opening-{i:02}"), &[key]);
                    }
                }
                continue;
            }
            settle(&mut step);
            if name == "library" {
                let rt = step.runtime_mut();
                let (x, y) = rt.find("ctx-game-move-folder").unwrap();
                rt.pointer_move(x, y);
                settle(&mut step);
                save(&mut step, name, &[key, "exo-ctx-submenu"]);
            } else {
                save(&mut step, name, &[key]);
                if name == "dock" {
                    let rt = step.runtime();
                    assert!(overlap(
                        rt.presented(key).unwrap().0,
                        rt.presented("music-transport-bar").unwrap().0
                    ));
                }
            }
        }
    }
}

#[test]
#[ignore = "GPU proof set with real covers"]
fn render_floating_glass_proofs() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(proofs)
        .unwrap()
        .join()
        .unwrap();
}
