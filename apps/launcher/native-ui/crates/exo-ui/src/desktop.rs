use exo_kit::{
    FG, RADIUS_RAISED, SPACE_8, SPACE_16, SPACE_24, SPACE_32, fg_secondary, scaled, type_body,
    type_page_title,
};
use rune::{El, col, el, row, text};

pub(crate) fn surface(node: El) -> El {
    // A flat quiet fill: chrome carries no gradient.
    node.clip_rounded(scaled(RADIUS_RAISED))
        .fill(FG.alpha(0.059))
}

pub(crate) fn invitation(
    key: impl rune::IntoMemoKey,
    icon: El,
    title: &str,
    detail: &str,
    actions: Vec<El>,
) -> El {
    let mut content = col()
        .key(key)
        .role("group")
        .label(title.to_owned())
        .w_full()
        .max_w(scaled(480.0))
        .items_start()
        .gap(scaled(SPACE_8))
        .child(
            surface(
                el().size(scaled(SPACE_32 + SPACE_24), scaled(SPACE_32 + SPACE_24))
                    .center()
                    .child(icon),
            )
            .mb(scaled(SPACE_16)),
        )
        .child(
            text(title.to_owned())
                .role("heading")
                .font(type_page_title())
                .color(FG)
                .w_full()
                .wrap(),
        );
    if !detail.is_empty() {
        let mut style = type_body();
        style.size = scaled(SPACE_16);
        style.line_height = scaled(SPACE_24);
        content = content.child(
            text(detail.to_owned())
                .font(style)
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    }
    if !actions.is_empty() {
        content = content.child(
            row()
                .mt(scaled(SPACE_16))
                .gap(scaled(SPACE_16))
                .center_y()
                .children(actions),
        );
    }
    content
}
