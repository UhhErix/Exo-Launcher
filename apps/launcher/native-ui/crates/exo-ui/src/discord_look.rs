#![allow(dead_code)]

use exo_kit::tokens::hex;
use rune::Color;

pub(crate) const RAIL_W: f32 = 72.0;
pub(crate) const RAIL_ICON: f32 = 40.0;
pub(crate) const RAIL_PITCH: f32 = 48.0;
pub(crate) const RAIL_PILL_W: f32 = 4.0;
pub(crate) const RAIL_INDICATOR_SELECTED_H: f32 = 40.0;
pub(crate) const RAIL_INDICATOR_UNREAD_H: f32 = 8.0;
pub(crate) const VOICE_DOCK_H: f32 = 46.0;
pub(crate) const COMPACT_W: f32 = 2400.0;
pub(crate) const COMPACT_MAIN_W: f32 = 1600.0;
pub(crate) const SIDEBAR_W: f32 = 302.0;
pub(crate) const SIDE_INSET: f32 = 8.0;
pub(crate) const HEADER_H: f32 = 49.0;
pub(crate) const MEMBERS_W: f32 = 264.0;
pub(crate) const DM_PROFILE_W: f32 = 320.0;
pub(crate) const ACTIVE_NOW_W: f32 = 420.0;
pub(crate) const CHANNEL_ROW_H: f32 = 32.0;
pub(crate) const CHANNEL_ROW_GAP: f32 = 2.0;
pub(crate) const CHANNEL_ICON: f32 = 20.0;
pub(crate) const CATEGORY_ROW_H: f32 = 40.0;
pub(crate) const NAV_ROW_H: f32 = 40.0;
pub(crate) const DM_ROW_H: f32 = 44.0;
pub(crate) const DM_AVATAR: f32 = 32.0;
pub(crate) const MEMBER_ROW_H: f32 = 40.0;
pub(crate) const MEMBER_HEAD_H: f32 = 42.0;
pub(crate) const MEMBER_AVATAR: f32 = 32.0;
pub(crate) const FRIEND_ROW_H: f32 = 62.0;
pub(crate) const FRIEND_ACTION: f32 = 36.0;
pub(crate) const USER_PANEL_H: f32 = 58.0;
pub(crate) const USER_PANEL_INSET: f32 = 8.0;
pub(crate) const MESSAGE_AVATAR: f32 = 40.0;
pub(crate) const MESSAGE_GUTTER: f32 = 72.0;
pub(crate) const ICON_BTN: f32 = 32.0;
pub(crate) const ICON_BTN_PITCH: f32 = 40.0;
pub(crate) const SEARCH_W: f32 = 218.0;
pub(crate) const MENU_ITEM_H: f32 = 36.0;
pub(crate) const MENU_W: f32 = 220.0;
pub(crate) const MENU_HEAD_GAP: f32 = 12.0;
pub(crate) const MENU_HEAD_DX: f32 = (SIDEBAR_W - 2.0 * SIDE_INSET - MENU_W) * 0.5;
pub(crate) const POPOUT_W: f32 = 300.0;
pub(crate) const RADIUS: f32 = 8.0;
pub(crate) const HEADER_SEARCH_H: f32 = 22.0;
pub(crate) const HEADER_TITLE_INSET: f32 = 20.0;

pub(crate) fn page() -> Color {
    hex(0x000000, 1.0)
}
pub(crate) fn divider() -> Color {
    hex(0x232325, 1.0)
}
pub(crate) fn sheet_line() -> Color {
    hex(0x1e1e20, 1.0)
}
pub(crate) fn row_selected() -> Color {
    hex(0x29292a, 1.0)
}
pub(crate) fn row_hover() -> Color {
    hex(0x19191a, 1.0)
}
pub(crate) fn field() -> Color {
    hex(0x17171a, 1.0)
}
pub(crate) fn popout() -> Color {
    hex(0x121214, 1.0)
}
pub(crate) fn menu() -> Color {
    hex(0x19191b, 1.0)
}
pub(crate) fn button_quiet() -> Color {
    hex(0x19191a, 1.0)
}
pub(crate) fn accent() -> Color {
    hex(0x5865f2, 1.0)
}
pub(crate) fn mention_row() -> Color {
    hex(0x1a1500, 1.0)
}
