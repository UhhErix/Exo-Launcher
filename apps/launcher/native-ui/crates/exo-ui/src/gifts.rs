use crate::image_cache::CacheRoom;
use crate::library_state::gift_key;
use crate::state::AppState;
use exo_kit::{
    BG, BadgeTone, Btn, ExoGlass, ExoScrollBar, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
    PRESS_SCALE, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, SPRING_BASE, SPRING_MOVE, SPRING_QUICK,
    TITLEBAR_HEIGHT, apply_glass_over, bad, card_border, fg_muted, focus_ring_color, hover_fill,
    icon_gift, popover_transition_for, pressed_fill, scrim_fill, status_dot, surface_card,
    type_section, type_small,
};
use exo_rpc::StoreGift;
use rune::{Align, Cursor, El, ScrollFade, ScrollSpec, Side, SurfaceFit, Tx, col, el, row, text};

pub fn gifts_pill(s: &AppState) -> Option<El> {
    let shown = s.visible_gifts();
    if shown.is_empty() {
        return None;
    }
    let count = shown.len();
    let noun = if count == 1 { "gift" } else { "gifts" };
    let label = format!("Show {count} {noun}");
    let visible_label = format!("{count} {noun}");
    Some(apply_glass_over(
        row()
            .key("home-gifts-pill")
            .role("button")
            .label(label.clone())
            .expanded(s.lib.gifts_open)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hit()
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(34.0)
            .px(12.0)
            .gap(7.0)
            .center_y()
            .radius(RADIUS_PILL)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(|s: &mut AppState| {
                s.lib.gifts_open = !s.lib.gifts_open;
                s.library_more_open = false;
                s.library_add_open = false;
            })
            .child(status_dot(BadgeTone::Good, 6.0, None))
            .child(icon_gift(14.0, FG))
            .child(text(visible_label).font(type_small()).color(FG)),
        ExoGlass::Control,
        crate::shell::top_bar_backdrop(s),
    ))
}

pub fn gifts_popover_overlay(s: &AppState, scale: f32) -> Vec<El> {
    if !s.lib.gifts_open {
        return Vec::new();
    }
    let shown = s.visible_gifts();
    if shown.is_empty() {
        return Vec::new();
    }

    let rows: Vec<El> = shown
        .into_iter()
        .map(|gift| gift_card_row(gift, s, scale))
        .collect();

    let panel = apply_glass_over(
        col()
            .key("gifts-popover-panel")
            .role("dialog")
            .label("Gifts waiting")
            .w(560.0)
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Popover,
        exo_kit::GlassBackdrop::Black,
    )
    .raise()
    .max_h(520.0)
    .transition(popover_transition_for(Side::Top, Align::End))
    .focus_group()
    .focus_return("home-gifts-pill")
    .anchored_fit("home-gifts-pill", Side::Top, Align::End, 8.0)
    .px(12.0)
    .pt(10.0)
    .pb(12.0)
    .gap(8.0)
    .child(text("Gifts waiting").font(type_small()).color(fg_muted()))
    .child(
        col()
            .w_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(18.0)))
            .gap(8.0)
            .children(rows)
            .amoled_scroll_bar(),
    );

    vec![
        el().key("gifts-popover-root")
            .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
            .modal_tx(true, |s: &mut AppState, _: &mut Tx| {
                s.lib.gifts_open = false
            })
            .modal_live(["top-bar", "home-gifts-pill"])
            .modal_scrim(scrim_fill())
            .child(panel),
    ]
}

fn gift_card_row(gift: &StoreGift, s: &AppState, scale: f32) -> El {
    let key = gift_key(gift);
    let busy = s.lib.gifts_busy.contains(&key);
    let err = s.lib.gifts_errors.get(&key);
    let decline_confirm_key = format!("gift-decline-{key}");
    let decline_armed = s.is_confirm_armed(&decline_confirm_key);

    let art = if let Some(url) = gift.image.as_deref()
        && let Some(img) = s.remote_image_in_room(url, 224.0, scale, CacheRoom::Library)
    {
        el().size(112.0, 63.0)
            .radius(RADIUS_CARD)
            .continuous_corners()
            .clip_rounded(RADIUS_CARD)
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        el().size(112.0, 63.0)
            .radius(RADIUS_CARD)
            .continuous_corners()
            .center()
            .fill(BG)
            .border(1.0, card_border())
            .child(icon_gift(24.0, fg_muted()))
    };

    let mut copy = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(gift.title.clone())
            .font(type_section())
            .color(FG)
            .w_full()
            .truncate(),
    );
    if let Some(sender) = gift.sender.as_deref().filter(|v| !v.trim().is_empty()) {
        copy = copy.child(
            text(format!("From {sender}"))
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .truncate(),
        );
    }
    if let Some(msg) = gift.message.as_deref().filter(|v| !v.trim().is_empty()) {
        copy = copy.child(
            text(msg.to_string())
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap(),
        );
    }
    if let Some(error_text) = err {
        copy = copy.child(
            text(error_text.clone())
                .font(type_small())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let store_dec = gift.store.clone();
    let id_dec = gift.id.clone();
    let store_acc = gift.store.clone();
    let id_acc = gift.id.clone();
    let confirm_key_cb = decline_confirm_key.clone();

    let decline_label = if decline_armed {
        "Decline gift? They get a refund"
    } else {
        "Decline gift"
    };
    let decline_btn = Btn::danger(format!("gift-decline-{key}"), decline_label)
        .armed(decline_armed)
        .disabled(busy)
        .on_press_tx(move |s: &mut AppState, tx| {
            if s.is_confirm_armed(&confirm_key_cb) {
                s.disarm_confirm();
                s.answer_gift(&store_dec, &id_dec, false);
            } else {
                s.arm_confirm_key(&confirm_key_cb, tx);
            }
        });

    let accept_label = if busy {
        "Accepting gift…"
    } else {
        "Accept gift"
    };
    let accept_btn = Btn::primary(format!("gift-accept-{key}"), accept_label)
        .busy(busy)
        .on_press(move |s: &mut AppState| {
            s.answer_gift(&store_acc, &id_acc, true);
        });

    row()
        .key(format!("gift-row-{key}"))
        .w_full()
        .min_h(76.0)
        .px(8.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .radius(RADIUS_CARD)
        .continuous_corners()
        .fill(surface_card())
        .border(1.0, card_border())
        .motion(SPRING_MOVE)
        .child(art)
        .child(copy)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(decline_btn)
                .child(accept_btn),
        )
}
