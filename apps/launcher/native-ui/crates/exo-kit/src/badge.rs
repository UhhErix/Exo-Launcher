use crate::material::{Ground, Material, material};
use crate::tokens::{
    FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, MOTION_IN, MOTION_OUT, PRESS_SCALE, PRIMARY_FG,
    RADIUS_MENU_ROW, RADIUS_PILL, RADIUS_TAG, TAG_H, focus_ring_color, hairline_strong, hover_fill,
    pressed_fill, type_control, type_count, type_tag,
};
use rune::{Color, Cursor, El, el, row, text};

pub const COUNT_PILL_H: f32 = 19.0;
pub const UNREAD_DOT: f32 = 11.0;
pub const STATUS_DOT: f32 = 12.0;
pub const CUTOUT_W: f32 = 3.0;
pub const QUICK_BAR_H: f32 = 38.0;
pub const QUICK_ACTION_H: f32 = 30.0;

pub fn count_text(count: i64) -> String {
    if count > 99 {
        "99+".into()
    } else {
        count.max(0).to_string()
    }
}

pub fn cutout(node: El, ground: Color) -> El {
    el().padding(CUTOUT_W)
        .radius(RADIUS_PILL)
        .fill(ground)
        .child(node)
}

pub fn count_pill(count: i64) -> El {
    count_pill_words(count_text(count))
}

pub fn count_pill_words(words: impl Into<String>) -> El {
    el().h(COUNT_PILL_H)
        .min_w(COUNT_PILL_H)
        .px(5.0)
        .radius(RADIUS_PILL)
        .fill(FG)
        .center()
        .child(text(words.into()).font(type_count()).color(PRIMARY_FG))
}

pub fn count_pill_on(count: i64, ground: Color) -> El {
    cutout(count_pill(count), ground)
}

pub fn unread_dot(size: f32) -> El {
    el().size(size, size).radius(RADIUS_PILL).fill(FG)
}

pub fn unread_dot_on(ground: Color) -> El {
    cutout(unread_dot(UNREAD_DOT), ground)
}

pub fn status_dot_on(color: Color, ground: Color) -> El {
    cutout(
        el().size(STATUS_DOT, STATUS_DOT)
            .radius(RADIUS_PILL)
            .fill(color),
        ground,
    )
}

pub fn live_tag() -> El {
    el().h(TAG_H)
        .px(7.0)
        .radius(RADIUS_TAG)
        .fill(FG)
        .center()
        .label("Live")
        .child(text("Live").font(type_tag()).color(PRIMARY_FG))
}

pub fn quick_bar(key: impl Into<String>, label: impl Into<String>) -> El {
    material(
        row()
            .key(key)
            .role("toolbar")
            .label(label)
            .focus_group()
            .h(QUICK_BAR_H)
            .px(4.0)
            .gap(2.0)
            .center_y()
            .hit()
            .cursor(Cursor::Default),
        Material::Smoke,
        Ground::Void,
    )
}

pub fn quick_bar_divider() -> El {
    el().w(1.0)
        .h(18.0)
        .mx(4.0)
        .fill(hairline_strong())
        .a11y_hidden()
}

pub fn quick_action(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: El,
    expanded: bool,
) -> El {
    let label = label.into();
    let mut node = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .h(QUICK_ACTION_H)
        .min_w(QUICK_ACTION_H)
        .px(if expanded { 9.0 } else { 7.0 })
        .gap(7.0)
        .justify_center()
        .center_y()
        .radius(RADIUS_MENU_ROW)
        .hit()
        .focusable(true)
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .motion(MOTION_IN)
        .child(icon);
    if expanded {
        node = node
            .fill(hover_fill())
            .pr(11.0)
            .child(text(label).font(type_control()).color(FG));
    } else {
        node = node.help(label);
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::BG;
    use rune::{Cx, Env, Runtime, col};

    #[test]
    fn counts_cap_at_ninety_nine() {
        assert_eq!(count_text(0), "0");
        assert_eq!(count_text(7), "7");
        assert_eq!(count_text(99), "99");
        assert_eq!(count_text(100), "99+");
        assert_eq!(count_text(-3), "0");
    }

    fn probe(expanded: &bool, _: &mut Cx<bool>) -> El {
        col()
            .w_full()
            .h_full()
            .fill(BG)
            .padding(40.0)
            .gap(20.0)
            .child(
                row()
                    .gap(12.0)
                    .center_y()
                    .child(count_pill(3).key("pill"))
                    .child(unread_dot(UNREAD_DOT).key("dot"))
                    .child(unread_dot_on(BG).key("dot-cut"))
                    .child(live_tag().key("live")),
            )
            .child(
                quick_bar("bar", "Message actions")
                    .child(quick_action(
                        "qa-react",
                        "Add reaction",
                        el().size(16.0, 16.0),
                        false,
                    ))
                    .child(quick_bar_divider())
                    .child(quick_action(
                        "qa-reply",
                        "Reply",
                        el().size(16.0, 16.0),
                        *expanded,
                    )),
            )
    }

    #[test]
    fn badges_are_round_and_never_under_twelve_px() {
        let mut rt = Runtime::new(false, probe, (600.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let (pill, _) = rt.presented("pill").expect("count pill");
        assert_eq!(pill[3], COUNT_PILL_H);
        assert!(pill[2] >= COUNT_PILL_H);
        let (dot, _) = rt.presented("dot").expect("unread dot");
        assert_eq!((dot[2], dot[3]), (UNREAD_DOT, UNREAD_DOT));
        let (cut, _) = rt.presented("dot-cut").expect("cut-out dot");
        assert_eq!(
            cut[2],
            UNREAD_DOT + 2.0 * CUTOUT_W,
            "the cutout is a ground-coloured disc, not a border"
        );
        assert!(
            rt.instances
                .iter()
                .all(|i| i.params[1] != rune::render::KIND_RECT
                    || i.params[0] <= 0.0
                    || i.border[3] <= 0.0),
            "badges draw no borders"
        );
        let (live, _) = rt.presented("live").expect("live tag");
        assert_eq!(live[3], TAG_H);
        assert!(type_count().size >= 12.0 && type_tag().size >= 12.0);
    }

    #[test]
    fn the_hovered_quick_action_grows_to_show_its_name() {
        let mut rt = Runtime::new(false, probe, (600.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        let (closed, _) = rt.presented("qa-reply").expect("reply");
        assert_eq!(closed[2], QUICK_ACTION_H, "icon only at rest");
        rt.update(|s, _| *s = true);
        rt.frame(1.0);
        rt.settle_all();
        rt.frame(2.0);
        let (open, _) = rt.presented("qa-reply").expect("reply");
        assert!(
            open[2] > QUICK_ACTION_H + 30.0,
            "expanded shows the word: {open:?}"
        );
        let (bar, _) = rt.presented("bar").expect("bar");
        assert_eq!(bar[3], QUICK_BAR_H);
        let names: Vec<_> = rt
            .elements()
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("qa-")))
            .map(|e| e.label.clone().unwrap_or_default())
            .collect();
        assert_eq!(names, vec!["Add reaction", "Reply"]);
    }
}
