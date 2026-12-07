use crate::focus::focus_rings;
use crate::tokens::{
    CONTROL_H, FG, MOTION_IN, MOTION_OUT, RADIUS_SMALL, TRANSPARENT, fg_secondary, fg_tertiary,
    hover_fill, pressed_fill, selected_fill, type_control, type_label,
};
use rune::{Cursor, El, col, el, text};

pub const NAV_ROW_H: f32 = CONTROL_H;
pub const NAV_ICON: f32 = 16.0;

pub struct NavRow {
    key: String,
    label: String,
    icon: Option<El>,
    icon_selected: Option<El>,
    trailing: Option<El>,
    selected: bool,
    compact: bool,
}

impl NavRow {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon: None,
            icon_selected: None,
            trailing: None,
            selected: false,
            compact: false,
        }
    }

    pub fn icon(mut self, resting: El, selected: El) -> Self {
        self.icon = Some(resting);
        self.icon_selected = Some(selected);
        self
    }

    pub fn art(mut self, leaf: El) -> Self {
        self.icon = Some(leaf);
        self
    }

    pub fn trailing(mut self, node: El) -> Self {
        self.trailing = Some(node);
        self
    }

    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }

    pub fn compact(mut self, on: bool) -> Self {
        self.compact = on;
        self
    }
}

pub fn nav_row<S: 'static>(row: NavRow, on_press: impl Fn(&mut S) + 'static) -> El {
    let selected = row.selected;
    let ink = if selected { FG } else { fg_secondary() };
    let icon = if selected {
        row.icon_selected.or(row.icon)
    } else {
        row.icon
    };
    let label = row.label.clone();
    let mut node = focus_rings(el(), RADIUS_SMALL)
        .key(row.key)
        .role("button")
        .label(label.clone())
        .checked(selected)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .w_full()
        .min_h(NAV_ROW_H)
        .radius(RADIUS_SMALL)
        .fill(if selected {
            selected_fill()
        } else {
            TRANSPARENT
        })
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .press_on_down()
        .press_scale(crate::tokens::PRESS_SCALE)
        .on_press(on_press);
    node = if row.compact {
        node.justify_center().help(label)
    } else {
        node.px(10.0).gap(10.0).center_y()
    };
    if let Some(icon) = icon {
        node = node.child(icon);
    }
    if !row.compact {
        node = node.child(
            text(row.label)
                .font(type_control())
                .color(ink)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }
    node.children(row.trailing)
}

pub fn nav_label(words: impl Into<String>) -> El {
    text(words.into())
        .font(type_label())
        .color(fg_tertiary())
        .px(10.0)
        .pb(4.0)
        .pt(14.0)
}

pub fn nav_column(key: impl Into<String>, width: f32, pad: f32, children: Vec<El>) -> El {
    col()
        .key(key)
        .w(width)
        .h_full()
        .min_h(0.0)
        .px(pad)
        .py(10.0)
        .gap(2.0)
        .children(children)
}

pub fn nav_bone(key: impl Into<String>, width: f32) -> El {
    el().key(key)
        .w_full()
        .min_h(NAV_ROW_H)
        .px(10.0)
        .center_y()
        .child(
            el().w(width)
                .h(11.0)
                .radius(RADIUS_SMALL)
                .fill(crate::tokens::placeholder_fill()),
        )
}
