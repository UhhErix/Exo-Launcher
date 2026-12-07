use exo_kit::tokens::placeholder_fill;
use rune::Color;

pub(crate) const COMPACT_W: f32 = 2400.0;
pub(crate) const COMPACT_MAIN_W: f32 = 1600.0;
pub(crate) const HEADER_H: f32 = 49.0;
pub(crate) const MEMBERS_W: f32 = 264.0;
pub(crate) const DM_PROFILE_W: f32 = 320.0;
pub(crate) const ACTIVE_NOW_W: f32 = 420.0;
pub(crate) const VOICE_DOCK_H: f32 = 46.0;
pub(crate) const MEMBER_ROW_H: f32 = 40.0;
pub(crate) const MEMBER_HEAD_H: f32 = 42.0;
pub(crate) const MEMBER_AVATAR: f32 = 32.0;
pub(crate) const FRIEND_ACTION: f32 = 36.0;
pub(crate) const ICON_BTN: f32 = 32.0;
pub(crate) const RADIUS: f32 = 8.0;
pub(crate) const HEADER_SEARCH_H: f32 = 22.0;
pub(crate) const HEADER_TITLE_INSET: f32 = 20.0;
pub(crate) const RAIL_PILL_W: f32 = 4.0;
pub(crate) const RAIL_INDICATOR_SELECTED_H: f32 = 40.0;
pub(crate) const RAIL_INDICATOR_UNREAD_H: f32 = 8.0;
pub(crate) const MENU_W: f32 = 220.0;
pub(crate) const MENU_HEAD_GAP: f32 = 14.0;
pub(crate) const MENU_HEAD_DX: f32 = (302.0 - 2.0 * 8.0 - MENU_W) * 0.5;

pub(crate) fn page() -> Color {
    exo_kit::hex(0x000000, 1.0)
}

pub(crate) fn divider() -> Color {
    exo_kit::hex(0x232325, 1.0)
}

pub(crate) fn sheet_line() -> Color {
    exo_kit::hex(0x1e1e20, 1.0)
}

pub(crate) fn row_selected() -> Color {
    exo_kit::hex(0x29292a, 1.0)
}

pub(crate) fn row_hover() -> Color {
    exo_kit::hex(0x19191a, 1.0)
}

pub(crate) fn field() -> Color {
    exo_kit::hex(0x17171a, 1.0)
}

pub(crate) fn popout() -> Color {
    exo_kit::hex(0x121214, 1.0)
}

pub(crate) fn mention_row() -> Color {
    placeholder_fill()
}
