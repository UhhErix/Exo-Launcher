use crate::settings_state::{clients_fix_copy, clients_heading};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, FG, PAGE_BOTTOM, PAGE_SCROLL_FADE_BOTTOM, PAGE_SCROLL_FADE_TOP, PAGE_TOP, PAGE_X, bad,
    divider, fg_secondary, good, icon_check, modal_card_transition, store_logo_or_fallback,
    type_body, type_detail, type_page_title, warn,
};
use exo_rpc::ClientsStatus;
use rune::{El, ScrollFade, ScrollSpec, col, el, row, text};

fn client_tile(store: &str, name: &str, status_text: &str, ready: bool) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .padding(16.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(store_logo_or_fallback(store, 20.0))
                        .child(text(name.to_string()).font(type_body()).color(FG)),
                )
                .children(ready.then(|| icon_check(16.0, good()))),
        )
        .child(
            text(status_text.to_string())
                .font(type_detail())
                .color(if ready { good() } else { warn() })
                .w_full()
                .wrap(),
        )
}

fn client_tiles(status: &ClientsStatus) -> El {
    let mut tiles = row().w_full().gap(12.0).flex_wrap();
    if status.steam.channel != "none" {
        let (label, ok) = match status.steam.channel.as_str() {
            "beta" => ("Steam Beta", true),
            "stable" => ("Standard Steam (needs Beta)", false),
            _ => ("Couldn’t read Steam branch", false),
        };
        tiles = tiles.child(client_tile("steam", "Steam", label, ok));
    }
    if status.epic.layout != "none" {
        let (label, ok) = match status.epic.layout.as_str() {
            "new" => ("New Epic launcher", true),
            "old" => ("Old Epic launcher (needs an update)", false),
            _ => ("Couldn’t read Epic launcher", false),
        };
        tiles = tiles.child(client_tile("epic", "Epic", label, ok));
    }
    tiles
}

pub fn clients_card_view(s: &AppState, status: &ClientsStatus, allow_later: bool) -> El {
    let ready = !status.needs_fix;
    let installing = status.epic.installing;
    let unreadable = status.problem.as_deref();
    let busy = s.wp4.clients_busy;
    let note = s.wp4.clients_note.as_ref();
    let retry = unreadable.is_some() || note.is_some_and(|n| n.error);
    let offer_later =
        allow_later && (note.is_some_and(|n| n.error) || s.wp4.clients_installer_long);

    let mut out = col().w_full().gap(14.0);
    if unreadable.is_none() {
        out = out.child(
            text(if ready {
                "Your stores are current.".to_string()
            } else {
                clients_fix_copy(status)
            })
            .font(type_body())
            .color(FG)
            .w_full()
            .wrap(),
        );
    }

    out = out.child(client_tiles(status));

    if status.epic.old_still_there {
        out = out.child(
            text("The old Epic launcher is still installed. Epic’s installer should have removed it; remove it in Windows Settings if you no longer use it.")
                .font(type_detail())
                .color(FG)
                .w_full()
                .wrap(),
        );
    }

    if let Some(prob) = unreadable {
        out = out.child(
            text(prob.to_string())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    } else if let Some(n) = note {
        out = out.child(
            text(n.text.clone())
                .font(type_detail())
                .color(if n.error { bad() } else { FG })
                .w_full()
                .wrap(),
        );
    }

    if installing {
        out = out.child(
            text("Finish Epic’s installer. Exo checks again when it closes.")
                .font(type_detail())
                .color(FG)
                .w_full()
                .wrap(),
        );
    }

    if !ready || unreadable.is_some() {
        let mut actions = row().w_full().justify_end().center_y().gap(10.0);
        if offer_later {
            actions = actions.child(
                Btn::quiet("clients-continue-later", "Continue for now")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4.clients_deferred = true),
            );
        }
        let is_unreadable = unreadable.is_some();
        let fix_btn = Btn::primary(
            "clients-fix-btn",
            if busy {
                "Fixing stores…"
            } else if retry {
                "Try again"
            } else {
                "Fix stores"
            },
        )
        .busy(busy)
        .disabled(installing)
        .on_press(move |s: &mut AppState| {
            if is_unreadable {
                s.wp4_load_clients_status(true);
            } else {
                s.wp4_fix_clients();
            }
        });
        out = out.child(actions.child(fix_btn));
    }

    out
}

pub fn clients_step_view(s: &AppState) -> El {
    if let Some(ref status) = s.pc.clients {
        return clients_card_view(s, status, true);
    }
    if !s.wp4.clients_failed {
        return text("Checking your stores…")
            .font(type_body())
            .color(fg_secondary());
    }
    let checking = s.wp4.clients_checking;
    let msg = if s.wp4.clients_failures > 1 {
        "Exo still couldn’t check your stores. Check that Steam and Epic’s files are readable, then try again."
    } else {
        "Exo couldn’t check your stores. Check that Steam and Epic’s files are readable, then try again."
    };
    col()
        .w_full()
        .gap(14.0)
        .child(text(msg).font(type_body()).color(bad()).w_full().wrap())
        .child(
            row().w_full().justify_end().child(
                Btn::primary(
                    "clients-recheck-btn",
                    if checking { "Checking…" } else { "Try again" },
                )
                .busy(checking)
                .on_press(|s: &mut AppState| s.wp4_load_clients_status(true)),
            ),
        )
}

pub fn clients_start_view(s: &AppState) -> El {
    let Some(ref status) = s.pc.clients else {
        return el();
    };
    let heading = clients_heading(status);
    col()
        .key("clients-start-gate")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(BG)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(
            ScrollFade::strength(PAGE_SCROLL_FADE_TOP)
                .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .center()
                .pt(PAGE_TOP)
                .px(PAGE_X)
                .pb(PAGE_BOTTOM)
                .child(
                    col()
                        .key("clients-start-card")
                        .w_full()
                        .max_w(600.0)
                        .padding(28.0)
                        .gap(16.0)
                        .transition(modal_card_transition())
                        .child(
                            text(heading)
                                .font(type_page_title())
                                .color(FG)
                                .w_full()
                                .wrap(),
                        )
                        .child(divider())
                        .child(clients_card_view(s, status, true)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::{clients_start_view, clients_step_view};
    use crate::state::AppState;
    use exo_rpc::{ClientsEpic, ClientsStatus, ClientsSteam};
    use rune::{Env, Runtime};

    fn needs_fix_status() -> ClientsStatus {
        ClientsStatus {
            ok: true,
            needs_fix: true,
            problem: None,
            steam: ClientsSteam {
                channel: "stable".into(),
            },
            epic: ClientsEpic {
                layout: "old".into(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn clients_start_card_clamps_to_narrow_window() {
        let mut s = AppState::default();
        s.pc.clients = Some(needs_fix_status());
        let mut narrow = Runtime::new(
            s,
            |st: &AppState, _| clients_start_view(st),
            (520.0, 700.0),
            Env::new(true, 1.0),
        );
        narrow.frame(0.0);
        narrow.settle_all();
        narrow.frame(1.0 / 60.0);
        let (card_rect, _) = narrow
            .presented("clients-start-card")
            .expect("clients start card");
        assert!(
            card_rect[2] <= 520.0 - exo_kit::PAGE_X * 2.0 + 1.0,
            "clients-start-card should clamp inside 520px viewport: {card_rect:?}"
        );

        let mut wide_state = AppState::default();
        wide_state.pc.clients = Some(needs_fix_status());
        let mut wide = Runtime::new(
            wide_state,
            |st: &AppState, _| clients_start_view(st),
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        wide.frame(0.0);
        wide.settle_all();
        wide.frame(1.0 / 60.0);
        let (wide_rect, _) = wide
            .presented("clients-start-card")
            .expect("wide clients start card");
        assert!(
            wide_rect[2] <= 601.0,
            "clients-start-card should stay <= 600px on wide screens: {wide_rect:?}"
        );
    }

    #[test]
    fn clients_disabled_buttons_ignore_clicks() {
        let mut s = AppState::default();
        s.pc.clients = Some(needs_fix_status());
        s.wp4.clients_busy = true;
        s.wp4.clients_installer_long = true;
        let mut rt = Runtime::new(
            s,
            |st: &AppState, _| clients_start_view(st),
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (rect, _) = rt
            .presented("clients-continue-later")
            .expect("continue later btn");
        let cx = rect[0] + rect[2] * 0.5;
        let cy = rect[1] + rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(2.0 / 60.0);
        assert!(
            !rt.state.wp4.clients_deferred,
            "disabled clients-continue-later must ignore clicks"
        );

        let mut fail_s = AppState::default();
        fail_s.pc.clients = None;
        fail_s.wp4.clients_failed = true;
        fail_s.wp4.clients_checking = true;
        let mut fail_rt = Runtime::new(
            fail_s,
            |st: &AppState, _| clients_step_view(st),
            (600.0, 400.0),
            Env::new(true, 1.0),
        );
        fail_rt.frame(0.0);
        fail_rt.settle_all();
        fail_rt.frame(1.0 / 60.0);
        assert!(fail_rt.presented("clients-recheck-btn").is_some());
    }
}
