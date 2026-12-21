use crate::handover_window::{HandoverWindow, HeldWindowSpec, WindowOp};
use crate::media_state::{MusicNav, MusicPanel, NowPlayingTab};
use crate::settings_state::SettingsSection;
use crate::state::HostStatus;
use crate::state::{AppState, InputMode, LibrarySort, Room};
use exo_rpc::{
    METHOD_UI_HAND_OVER, METHOD_UI_HANDOVER_ACK, METHOD_UI_HANDOVER_READY,
    METHOD_UI_HANDOVER_VERDICT, METHOD_UI_SNAPSHOT,
};
use rune::WindowPlacement;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::io::Read;

pub(crate) const SNAPSHOT_VERSION: u32 = 2;
pub(crate) const MAX_SNAPSHOT_BYTES: usize = 512 * 1024;
pub(crate) const MAX_SCROLLS: usize = 64;
const MAX_STRING: usize = 1024;
const MAX_ID: usize = 512;
const MAX_HISTORY: usize = 64;
const MAX_PICKED: usize = 512;
const SCROLL_TOLERANCE: f64 = 0.01;
const VIEW_RESTORE_MAX_FRAMES: u32 = 30;
const VIEW_RESTORE_HARD_FRAMES: u32 = 90;
const RELOAD_FAILURE_VISIBLE_SECS: f64 = 10.0;

pub(crate) const RELOAD_NEEDS_NEW_WINDOW_TOOLKIT: &str = "Reload needs a newer window toolkit";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScrollOffset {
    pub key: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FilterView {
    pub kind: String,
    pub store: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LibraryView {
    pub all_games: bool,
    pub search_open: bool,
    pub search: String,
    pub sort: String,
    pub filter: FilterView,
    pub selected_game_id: Option<String>,
    #[serde(default)]
    pub show_hidden: bool,
    #[serde(default)]
    pub selecting: bool,
    #[serde(default)]
    pub picked: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GamePageView {
    pub open: bool,
    pub game_id: Option<String>,
    pub options_open: bool,
    pub props_tab: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SettingsView {
    pub open: bool,
    pub section: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MusicHistoryView {
    pub page: String,
    pub uri: Option<String>,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub edit: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MusicView {
    pub page: String,
    pub uri: Option<String>,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub edit: bool,
    pub immersion: bool,
    pub panel: Option<String>,
    pub now_tab: String,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub library_filter: String,
    #[serde(default)]
    pub library_sort: String,
    #[serde(default)]
    pub history: Vec<MusicHistoryView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CapturesView {
    pub open: bool,
    pub tab: String,
    pub selected_id: Option<String>,
    pub game_filter: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlacementView {
    pub position: (i32, i32),
    pub content_position: (i32, i32),
    pub content_size: (u32, u32),
    pub scale: f64,
    pub maximized: bool,
    pub minimized: bool,
    pub full_screen: bool,
    pub restore: Option<((i32, i32), (u32, u32))>,
    pub display: Option<((i32, i32), (u32, u32))>,
    pub work_area: Option<((i32, i32), (u32, u32))>,
}

impl PlacementView {
    pub(crate) fn from_placement(p: WindowPlacement) -> Self {
        Self {
            position: p.position,
            content_position: p.content_position,
            content_size: p.content_size,
            scale: p.scale,
            maximized: p.maximized,
            minimized: p.minimized,
            full_screen: p.full_screen,
            restore: p.restore,
            display: p.display,
            work_area: p.work_area,
        }
    }

    pub(crate) fn to_placement(&self) -> WindowPlacement {
        WindowPlacement {
            position: self.position,
            content_position: self.content_position,
            content_size: self.content_size,
            scale: self.scale,
            maximized: self.maximized,
            minimized: self.minimized,
            full_screen: self.full_screen,
            restore: self.restore,
            display: self.display,
            work_area: self.work_area,
        }
    }

    fn validate(&self) -> bool {
        let finite = self.scale.is_finite() && (0.1..=16.0).contains(&self.scale);
        let size_ok = self.content_size.0 > 0
            && self.content_size.1 > 0
            && self.content_size.0 <= 100_000
            && self.content_size.1 <= 100_000;
        let pos_ok = self.position.0.abs() <= 1_000_000
            && self.position.1.abs() <= 1_000_000
            && self.content_position.0.abs() <= 1_000_000
            && self.content_position.1.abs() <= 1_000_000;
        let rect_ok = |r: &((i32, i32), (u32, u32))| {
            r.0.0.abs() <= 1_000_000
                && r.0.1.abs() <= 1_000_000
                && r.1.0 > 0
                && r.1.1 > 0
                && r.1.0 <= 100_000
                && r.1.1 <= 100_000
        };
        finite
            && size_ok
            && pos_ok
            && self.restore.as_ref().is_none_or(rect_ok)
            && self.display.as_ref().is_none_or(rect_ok)
            && self.work_area.as_ref().is_none_or(rect_ok)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewSnapshot {
    pub version: u32,
    pub room: String,
    pub library: LibraryView,
    pub game_page: GamePageView,
    pub settings: SettingsView,
    pub music: MusicView,
    pub downloads_open: bool,
    pub captures: CapturesView,
    pub scrolls: Vec<ScrollOffset>,
    pub focused_key: Option<String>,
    pub input_mode: String,
    pub window_focused: bool,
    #[serde(default)]
    pub window_visible: bool,
    #[serde(default)]
    pub hidden_to_tray: bool,
    #[serde(default)]
    pub minimized: bool,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub full_screen: bool,
    #[serde(default)]
    pub window_handle: u64,
    #[serde(default)]
    pub room_history: Vec<String>,
    #[serde(default)]
    pub room_history_index: usize,
    #[serde(default)]
    pub game_history: Vec<String>,
    #[serde(default)]
    pub game_history_index: usize,
    pub placement: Option<PlacementView>,
}

#[derive(Default)]
pub(crate) struct PendingView {
    pub scrolls: Vec<ScrollOffset>,
    pub focus: Option<String>,
    pub focus_ring: bool,
    pub issued: bool,
    pub issue_count: u32,
    pub frames_since_issue: u32,
    pub reissue: bool,
}

pub(crate) struct HandoverState {
    pub take_over: bool,
    pub snapshot_applied: bool,
    pub activated: bool,
    pub take_focus_on_activate: bool,
    pub swapping: bool,
    pub reload_requested: bool,
    pub ask_pending: Cell<bool>,
    pub swap_requested: Cell<bool>,
    pub yield_requested: Cell<bool>,
    pub yield_pid: Cell<u32>,
    pub show_requested: Cell<bool>,
    pub reveal_started: bool,
    pub ready_sent: Cell<bool>,
    pub ready_accepted: bool,
    pub last_snapshot_at: Cell<f64>,
    pub last_snapshot_json: RefCell<Option<String>>,
    pub last_snapshot_fingerprint: Cell<Option<u64>>,
    pub snapshot_known_scrolls: RefCell<Vec<String>>,
    pub snapshot_last_offsets: RefCell<Vec<Option<(f64, f64)>>>,
    pub snapshot_rest_frames: Cell<u32>,
    pub snapshot_tree_passes: Cell<u64>,
    pub snapshot_serializations: Cell<u64>,
    pub pending_view: RefCell<PendingView>,
    pub view_restored: Cell<bool>,
    pub window_placement: Option<WindowPlacement>,
    pub pending_window: Option<HeldWindowSpec>,
    pub window: Box<dyn HandoverWindow>,
    pub window_error: Option<String>,
    pub restored_snapshot: Option<ViewSnapshot>,
    pub pipe_name: Option<String>,
    pub reload_failure: Option<(String, f64)>,
    pub show_failed: Cell<bool>,
    pub tray_events: Vec<&'static str>,
    pub cleanup_events: Vec<&'static str>,
    #[cfg(test)]
    pub sent: RefCell<Vec<(String, Value)>>,
}

impl Default for HandoverState {
    fn default() -> Self {
        Self {
            take_over: false,
            snapshot_applied: false,
            activated: false,
            take_focus_on_activate: false,
            swapping: false,
            reload_requested: false,
            ask_pending: Cell::new(false),
            swap_requested: Cell::new(false),
            yield_requested: Cell::new(false),
            yield_pid: Cell::new(0),
            show_requested: Cell::new(false),
            reveal_started: false,
            ready_sent: Cell::new(false),
            ready_accepted: false,
            last_snapshot_at: Cell::new(f64::NEG_INFINITY),
            last_snapshot_json: RefCell::new(None),
            last_snapshot_fingerprint: Cell::new(None),
            snapshot_known_scrolls: RefCell::new(Vec::new()),
            snapshot_last_offsets: RefCell::new(Vec::new()),
            snapshot_rest_frames: Cell::new(0),
            snapshot_tree_passes: Cell::new(0),
            snapshot_serializations: Cell::new(0),
            pending_view: RefCell::new(PendingView::default()),
            view_restored: Cell::new(true),
            window_placement: None,
            pending_window: None,
            window: Box::new(crate::handover_window::Unopened::default()),
            window_error: None,
            restored_snapshot: None,
            pipe_name: None,
            reload_failure: None,
            show_failed: Cell::new(false),
            tray_events: Vec::new(),
            cleanup_events: Vec::new(),
            #[cfg(test)]
            sent: RefCell::new(Vec::new()),
        }
    }
}

impl HandoverState {
    pub(crate) fn suppress_placement_flush(&self) -> bool {
        self.swapping || (self.take_over && !self.activated)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefusalReason {
    UnsavedCaptureEdits,
    CapturePrompt,
    CaptureRecording,
    SnipInProgress,
    ClipJobsInProgress,
    TextDraftLaunchOptions,
    TextDraftBetaCode,
    TextDraftFolderName,
    TextDraftStartingHours,
    TextDraftReport,
    TextDraftSettingsQuery,
    TextDraftSteam,
    TextDraftPlaceQuery,
    TextDraftMusicFolderName,
    TextDraftMusicSongsFilter,
    TextDraftMusicSearch,
    TextDraftPlaylist,
    TextDraftUiDiscard,
    TextDraftPaletteQuery,
    ContextMenuOpen,
    DropdownOpen,
    LibraryMenuOpen,
    MusicMenuOpen,
    MessageCardOpen,
    KeyModalOpen,
    DialogOpen,
    DragInProgress,
    ConfirmationDialog,
    TourActive,
}

impl RefusalReason {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::UnsavedCaptureEdits => {
                "Unsaved capture edits are open. Save or discard them first."
            }
            Self::CapturePrompt => "A capture prompt is open. Answer it first.",
            Self::CaptureRecording => "A recording is in progress. Stop it before reloading.",
            Self::SnipInProgress => "A snip or capture viewer is open. Close it first.",
            Self::ClipJobsInProgress => "A clip is being prepared. Wait for it to finish first.",
            Self::TextDraftLaunchOptions => {
                "A text draft is open in the launch options. Save or clear it first."
            }
            Self::TextDraftBetaCode => {
                "A text draft is open in the beta code field. Save or clear it first."
            }
            Self::TextDraftFolderName => {
                "A text draft is open in the folder name. Save or clear it first."
            }
            Self::TextDraftStartingHours => {
                "A text draft is open in the starting hours field. Save or clear it first."
            }
            Self::TextDraftReport => {
                "A text draft is open in the report form. Save or clear it first."
            }
            Self::TextDraftSettingsQuery => {
                "A text draft is open in the settings search. Save or clear it first."
            }
            Self::TextDraftSteam => {
                "A text draft is open in the Steam sign-in fields. Save or clear it first."
            }
            Self::TextDraftPlaceQuery => {
                "A text draft is open in the weather search. Save or clear it first."
            }
            Self::TextDraftMusicFolderName => {
                "A text draft is open in the music folder name. Save or clear it first."
            }
            Self::TextDraftMusicSongsFilter => {
                "A text draft is open in the songs filter. Save or clear it first."
            }
            Self::TextDraftMusicSearch => {
                "A text draft is open in the music search. Save or clear it first."
            }
            Self::TextDraftPlaylist => {
                "A text draft is open in the playlist editor. Save or clear it first."
            }
            Self::TextDraftUiDiscard => {
                "A text draft is open in the discard field. Save or clear it first."
            }
            Self::TextDraftPaletteQuery => {
                "A text draft is open in the command palette. Clear it first."
            }
            Self::ContextMenuOpen => "A context menu is open. Close it first.",
            Self::DropdownOpen => "A dropdown is open. Close it first.",
            Self::LibraryMenuOpen => "A library menu is open. Close it first.",
            Self::MusicMenuOpen => "A music menu is open. Close it first.",
            Self::MessageCardOpen => "A message card is open. Close it first.",
            Self::KeyModalOpen => "The activation key window is open. Close it first.",
            Self::DialogOpen => "A dialog is open. Close it first.",
            Self::DragInProgress => "A drag is in progress. Finish it first.",
            Self::ConfirmationDialog => "A confirmation dialog is open. Answer it first.",
            Self::TourActive => "The tour is running. Finish it first.",
        }
    }
}

fn non_empty(text: &str) -> bool {
    !text.trim().is_empty()
}

fn refusal_reason_with(s: &AppState, ignore_palette_query: bool) -> Option<RefusalReason> {
    if s.setup.beat.is_some() {
        return Some(RefusalReason::TourActive);
    }
    if s.media.captures_ui.prompt_open() {
        return Some(RefusalReason::CapturePrompt);
    }
    if s.snip_editor_dirty_or_saving() {
        return Some(RefusalReason::UnsavedCaptureEdits);
    }
    if s.media.captures_ui.recording_since.is_some() {
        return Some(RefusalReason::CaptureRecording);
    }
    if s.media.captures_ui.overlay.is_some() {
        return Some(RefusalReason::SnipInProgress);
    }
    if s.media.captures_ui.clips.jobs_active()
        || !s.media.captures_ui.save_jobs.is_empty()
        || !s.media.captures_ui.save_uploads.is_empty()
        || s.media.captures_ui.save_worker.is_some()
        || s.feedback.capture_saving
    {
        return Some(RefusalReason::ClipJobsInProgress);
    }
    if s.uninstall_confirm
        || s.armed_confirm.is_some()
        || s.downloads.confirm_cancel.is_some()
        || s.wp4.backup_confirm_import
        || s.wp4.epic_confirm_remove.is_some()
        || s.wp4.privacy_confirming
        || s.media.music_delete_confirm_uri.is_some()
    {
        return Some(RefusalReason::ConfirmationDialog);
    }
    if s.context_menu.is_some() {
        return Some(RefusalReason::ContextMenuOpen);
    }
    if s.open_dropdown.is_some() {
        return Some(RefusalReason::DropdownOpen);
    }
    if s.library_more_open || s.library_add_open {
        return Some(RefusalReason::LibraryMenuOpen);
    }
    if non_empty(&s.media.music_folder_name_edit.text) {
        return Some(RefusalReason::TextDraftMusicFolderName);
    }
    if let Some(sheet) = s.media.music_playlist_sheet.as_ref()
        && (non_empty(&sheet.name_edit.text) || non_empty(&sheet.desc_edit.text))
    {
        return Some(RefusalReason::TextDraftPlaylist);
    }
    if s.media.music_menu.is_some()
        || s.media.music_playlist_sheet.is_some()
        || s.media.music_folder_naming.is_some()
    {
        return Some(RefusalReason::MusicMenuOpen);
    }
    if s.today.open || s.today.messages_open {
        return Some(RefusalReason::MessageCardOpen);
    }
    if s.key_modal_open {
        return Some(RefusalReason::KeyModalOpen);
    }
    if non_empty(&s.wp4.report_message.text) || non_empty(&s.wp4.report_contact.text) {
        return Some(RefusalReason::TextDraftReport);
    }
    if non_empty(&s.wp4.steam_user.text) || non_empty(&s.wp4.steam_pass.text) {
        return Some(RefusalReason::TextDraftSteam);
    }
    if s.wp4.report_open
        || s.wp4.steam_panel_open
        || s.whats_new.sheet_open
        || s.chrome.shortcuts_open
        || s.web_host.is_open()
    {
        return Some(RefusalReason::DialogOpen);
    }
    if s.lib.drag.payload.is_some()
        || s.chrome.slider_drag.is_some()
        || s.chrome.mini_dragging_seek
        || s.media.music_seek_dragging
        || s.media.music_volume_dragging
        || s.wp4.achievement_slider_dragging
        || s.downloads.queue_reorder.dragging().is_some()
    {
        return Some(RefusalReason::DragInProgress);
    }
    if non_empty(&s.props_launch_opts.text) {
        return Some(RefusalReason::TextDraftLaunchOptions);
    }
    if non_empty(&s.game_page.beta_code.text) {
        return Some(RefusalReason::TextDraftBetaCode);
    }
    if s.lib.folder_edit.is_some() || non_empty(&s.lib.folder_name_edit.text) {
        return Some(RefusalReason::TextDraftFolderName);
    }
    if non_empty(&s.game_page.starting_hours.text) {
        return Some(RefusalReason::TextDraftStartingHours);
    }
    if non_empty(&s.pc.settings_query.text) {
        return Some(RefusalReason::TextDraftSettingsQuery);
    }
    if non_empty(&s.today.place_query.text) {
        return Some(RefusalReason::TextDraftPlaceQuery);
    }
    if non_empty(&s.media.music_songs_filter.text) {
        return Some(RefusalReason::TextDraftMusicSongsFilter);
    }
    if non_empty(&s.media.music_search_edit.text) {
        return Some(RefusalReason::TextDraftMusicSearch);
    }
    if non_empty(&s.ui_discard_edit.text) {
        return Some(RefusalReason::TextDraftUiDiscard);
    }
    if !ignore_palette_query && s.palette_open && non_empty(&s.palette_query.text) {
        return Some(RefusalReason::TextDraftPaletteQuery);
    }
    if non_empty(&s.key_input.text) {
        return Some(RefusalReason::KeyModalOpen);
    }
    None
}

pub(crate) fn refusal_reason(s: &AppState) -> Option<RefusalReason> {
    refusal_reason_with(s, false)
}

pub(crate) fn refusal_reason_for_reload(s: &AppState) -> Option<RefusalReason> {
    refusal_reason_with(s, true)
}

pub(crate) fn held_window_toolkit_available() -> bool {
    rune::holds_supported()
}

fn room_id(room: Room) -> &'static str {
    match room {
        Room::Library => "library",
        Room::Discord => "discord",
        Room::Music => "music",
        Room::Settings => "settings",
    }
}

fn room_from_id(id: &str) -> Option<Room> {
    match id {
        "library" => Some(Room::Library),
        "discord" => Some(Room::Discord),
        "music" => Some(Room::Music),
        "settings" => Some(Room::Settings),
        _ => None,
    }
}

fn section_id(section: SettingsSection) -> &'static str {
    match section {
        SettingsSection::General => "general",
        SettingsSection::Library => "library",
        SettingsSection::Downloads => "downloads",
        SettingsSection::InGame => "ingame",
        SettingsSection::Capture => "capture",
        SettingsSection::About => "about",
    }
}

fn section_from_id(id: &str) -> Option<SettingsSection> {
    match id {
        "general" => Some(SettingsSection::General),
        "library" => Some(SettingsSection::Library),
        "downloads" => Some(SettingsSection::Downloads),
        "ingame" => Some(SettingsSection::InGame),
        "capture" => Some(SettingsSection::Capture),
        "about" => Some(SettingsSection::About),
        _ => None,
    }
}

fn panel_id(panel: MusicPanel) -> &'static str {
    match panel {
        MusicPanel::NowPlaying => "now-playing",
        MusicPanel::Queue => "queue",
        MusicPanel::Devices => "devices",
        MusicPanel::Sound => "sound",
    }
}

fn panel_from_id(id: &str) -> Option<MusicPanel> {
    match id {
        "now-playing" => Some(MusicPanel::NowPlaying),
        "queue" => Some(MusicPanel::Queue),
        "devices" => Some(MusicPanel::Devices),
        "sound" => Some(MusicPanel::Sound),
        _ => None,
    }
}

fn filter_view(filter: &crate::library_state::LibraryFilters) -> FilterView {
    let kind = match (filter.installed, filter.pinned, filter.store.is_some()) {
        (false, false, false) => "all",
        (true, false, false) => "installed",
        (false, true, false) => "favorites",
        (false, false, true) => "store",
        (true, true, false) => "installed+favorites",
        (true, false, true) => "installed+store",
        (false, true, true) => "favorites+store",
        (true, true, true) => "installed+favorites+store",
    };
    FilterView {
        kind: kind.into(),
        store: filter.store.clone(),
    }
}

fn filter_from_view(view: &FilterView) -> Option<crate::library_state::LibraryFilters> {
    let filter = crate::library_state::LibraryFilters {
        installed: view.kind.starts_with("installed"),
        pinned: view.kind.split('+').any(|part| part == "favorites"),
        store: view.store.clone(),
    };
    if filter
        .store
        .as_ref()
        .is_some_and(|s| !bounded(s, 64) || s.trim().is_empty())
    {
        return None;
    }
    (filter_view(&filter) == *view).then_some(filter)
}

fn music_nav_view(nav: &MusicNav) -> MusicHistoryView {
    match nav {
        MusicNav::Home => MusicHistoryView {
            page: "home".into(),
            uri: None,
            kind: None,
            title: None,
            edit: false,
        },
        MusicNav::Library => MusicHistoryView {
            page: "library".into(),
            uri: None,
            kind: None,
            title: None,
            edit: false,
        },
        MusicNav::Songs => MusicHistoryView {
            page: "songs".into(),
            uri: None,
            kind: None,
            title: None,
            edit: false,
        },
        MusicNav::Browse { uri, title } => MusicHistoryView {
            page: "browse".into(),
            uri: uri.clone(),
            kind: None,
            title: title.clone(),
            edit: false,
        },
        MusicNav::Search => MusicHistoryView {
            page: "search".into(),
            uri: None,
            kind: None,
            title: None,
            edit: false,
        },
        MusicNav::Collection {
            uri,
            kind,
            title,
            edit,
        } => MusicHistoryView {
            page: "collection".into(),
            uri: Some(uri.clone()),
            kind: Some(kind.clone()),
            title: Some(title.clone()),
            edit: *edit,
        },
        MusicNav::Discography { uri, title } => MusicHistoryView {
            page: "discography".into(),
            uri: Some(uri.clone()),
            kind: None,
            title: Some(title.clone()),
            edit: false,
        },
    }
}

fn music_nav_from_view(view: &MusicHistoryView) -> MusicNav {
    match view.page.as_str() {
        "library" => MusicNav::Library,
        "songs" => MusicNav::Songs,
        "search" => MusicNav::Search,
        "browse" => MusicNav::Browse {
            uri: view.uri.clone(),
            title: view.title.clone(),
        },
        "collection" => MusicNav::Collection {
            uri: view.uri.clone().unwrap_or_default(),
            kind: view.kind.clone().unwrap_or_default(),
            title: view.title.clone().unwrap_or_default(),
            edit: view.edit,
        },
        "discography" => MusicNav::Discography {
            uri: view.uri.clone().unwrap_or_default(),
            title: view.title.clone().unwrap_or_default(),
        },
        _ => MusicNav::Home,
    }
}

fn capture_music(s: &AppState) -> MusicView {
    let current = music_nav_view(&s.media.music_nav);
    MusicView {
        page: current.page,
        uri: current.uri,
        kind: current.kind,
        title: current.title,
        edit: current.edit,
        immersion: s.media.music_immersion,
        panel: s.media.music_panel.map(|p| panel_id(p).into()),
        now_tab: match s.media.music_now_tab {
            NowPlayingTab::Lyrics => "lyrics".into(),
            NowPlayingTab::Related => "related".into(),
        },
        fullscreen: s.media.music_fullscreen,
        library_filter: s.media.music_library_filter.clone(),
        library_sort: s.media.music_library_sort.clone(),
        history: s.media.music_history.iter().map(music_nav_view).collect(),
    }
}

struct RuntimeView {
    scrolls: Vec<ScrollOffset>,
    focused_key: Option<String>,
    input_mode: &'static str,
}

fn capture_runtime(rt: &rune::Runtime<AppState>) -> RuntimeView {
    let mut scrolls: Vec<ScrollOffset> = Vec::new();
    let mut focus_visible = false;
    for e in rt.elements() {
        if e.focus_visible {
            focus_visible = true;
        }
        if !e.scroll_axes[0] && !e.scroll_axes[1] {
            continue;
        }
        if e.visible[2] <= 0.0 || e.visible[3] <= 0.0 {
            continue;
        }
        let Some(key) = e.key else { continue };
        if scrolls.iter().any(|o| o.key == key) {
            continue;
        }
        if scrolls.len() >= MAX_SCROLLS {
            break;
        }
        if let Some((x, y)) = rt.scroll_offset_f64(&key) {
            scrolls.push(ScrollOffset { key, x, y });
        }
    }
    let input_mode = if rt.state.input_mode == InputMode::Gamepad {
        "controller"
    } else if focus_visible {
        "keyboard"
    } else {
        "mouse"
    };
    RuntimeView {
        scrolls,
        focused_key: rt.presented_focus_key().map(str::to_string),
        input_mode,
    }
}

pub(crate) fn capture_view(s: &AppState, rt: &rune::Runtime<AppState>) -> ViewSnapshot {
    s.handover
        .snapshot_tree_passes
        .set(s.handover.snapshot_tree_passes.get().saturating_add(1));
    let runtime = capture_runtime(rt);
    let placement = s
        .handover
        .window_placement
        .map(PlacementView::from_placement);
    let minimized = placement.as_ref().is_some_and(|p| p.minimized);
    let maximized = s.chrome.window_maximized || placement.as_ref().is_some_and(|p| p.maximized);
    let full_screen = placement.as_ref().is_some_and(|p| p.full_screen) || s.media.music_fullscreen;
    ViewSnapshot {
        version: SNAPSHOT_VERSION,
        room: room_id(s.room).into(),
        library: LibraryView {
            all_games: s.library_all_games,
            search_open: s.library_search_open,
            search: s.library_search.text.clone(),
            sort: s.sort.id().into(),
            filter: filter_view(&s.lib.filter),
            selected_game_id: s.selected_game_id.clone(),
            show_hidden: s.library_show_hidden,
            selecting: s.lib.selecting,
            picked: s.lib.picked.iter().cloned().collect(),
        },
        game_page: GamePageView {
            open: s.room == Room::Library && !s.library_all_games && s.selected_game_id.is_some(),
            game_id: s.selected_game_id.clone(),
            options_open: s.props_open,
            props_tab: s.game_props_tab,
        },
        settings: SettingsView {
            open: s.settings_open,
            section: section_id(s.pc.settings_section).into(),
        },
        music: capture_music(s),
        downloads_open: s.downloads.open,
        captures: CapturesView {
            open: s.media.captures_ui.open,
            tab: s.media.captures_ui.tab.clone(),
            selected_id: s.media.captures_ui.selected_id.clone(),
            game_filter: s.media.captures_ui.game_filter.clone(),
        },
        scrolls: runtime.scrolls,
        focused_key: runtime.focused_key,
        input_mode: runtime.input_mode.into(),
        window_focused: s.chrome.window_focused,
        window_visible: s.window_visible,
        hidden_to_tray: s.window_hidden_to_tray,
        minimized,
        maximized,
        full_screen,
        window_handle: s.pc.owner_hwnd,
        room_history: s
            .chrome
            .room_history
            .iter()
            .map(|r| room_id(*r).into())
            .collect(),
        room_history_index: s.chrome.room_history_index,
        game_history: s.lib.game_history.clone(),
        game_history_index: s.lib.game_history_index,
        placement,
    }
}

fn bounded(text: &str, max: usize) -> bool {
    text.len() <= max && !text.contains('\0')
}

fn valid_music_page(page: &str) -> bool {
    matches!(
        page,
        "home" | "library" | "songs" | "browse" | "search" | "collection" | "discography"
    )
}

impl ViewSnapshot {
    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text.len() > MAX_SNAPSHOT_BYTES {
            return None;
        }
        let snap: Self = serde_json::from_str(text).ok()?;
        snap.validate().then_some(snap)
    }

    fn validate(&self) -> bool {
        let scrolls_ok = self.scrolls.len() <= MAX_SCROLLS
            && self.scrolls.iter().all(|o| {
                bounded(&o.key, MAX_ID)
                    && !o.key.is_empty()
                    && o.x.is_finite()
                    && o.y.is_finite()
                    && o.x.abs() <= 1e9
                    && o.y.abs() <= 1e9
            })
            && self
                .scrolls
                .iter()
                .enumerate()
                .all(|(i, o)| self.scrolls[..i].iter().all(|p| p.key != o.key));
        let history_ok = self.room_history.len() <= MAX_HISTORY
            && self.room_history.iter().all(|r| room_from_id(r).is_some())
            && (self.room_history.is_empty() || self.room_history_index < self.room_history.len())
            && self.game_history.len() <= MAX_HISTORY
            && self.game_history.iter().all(|g| bounded(g, MAX_ID))
            && (self.game_history.is_empty() || self.game_history_index < self.game_history.len())
            && self.music.history.len() <= MAX_HISTORY
            && self.music.history.iter().all(valid_music_history);
        self.version == SNAPSHOT_VERSION
            && room_from_id(&self.room).is_some()
            && bounded(&self.library.search, MAX_STRING)
            && bounded(&self.library.sort, 64)
            && LibrarySort::ALL
                .iter()
                .any(|sort| sort.id() == self.library.sort.as_str())
            && filter_from_view(&self.library.filter).is_some()
            && self
                .library
                .selected_game_id
                .as_deref()
                .is_none_or(|id| bounded(id, MAX_ID))
            && self.library.picked.len() <= MAX_PICKED
            && self.library.picked.iter().all(|id| bounded(id, MAX_ID))
            && self.game_page.props_tab <= 3
            && self
                .game_page
                .game_id
                .as_deref()
                .is_none_or(|id| bounded(id, MAX_ID))
            && section_from_id(&self.settings.section).is_some()
            && valid_music_page(&self.music.page)
            && self
                .music
                .uri
                .as_deref()
                .is_none_or(|t| bounded(t, MAX_STRING))
            && self.music.kind.as_deref().is_none_or(|t| bounded(t, 64))
            && self
                .music
                .title
                .as_deref()
                .is_none_or(|t| bounded(t, MAX_STRING))
            && self
                .music
                .panel
                .as_deref()
                .is_none_or(|p| panel_from_id(p).is_some())
            && matches!(self.music.now_tab.as_str(), "lyrics" | "related")
            && bounded(&self.music.library_filter, 128)
            && bounded(&self.music.library_sort, 128)
            && matches!(
                self.captures.tab.as_str(),
                "" | "all" | "clips" | "screenshots"
            )
            && self
                .captures
                .selected_id
                .as_deref()
                .is_none_or(|id| bounded(id, MAX_ID))
            && self
                .captures
                .game_filter
                .as_deref()
                .is_none_or(|id| bounded(id, MAX_ID))
            && self
                .focused_key
                .as_deref()
                .is_none_or(|k| bounded(k, MAX_ID))
            && matches!(
                self.input_mode.as_str(),
                "mouse" | "keyboard" | "controller"
            )
            && self.placement.as_ref().is_none_or(PlacementView::validate)
            && scrolls_ok
            && history_ok
    }

    pub(crate) fn apply_to_state(&self, s: &mut AppState) {
        self.restore_into(s, true);
    }

    fn restore_into(&self, s: &mut AppState, arm_pending: bool) {
        let target_room = room_from_id(&self.room).unwrap_or(Room::Library);
        if s.room != target_room || (target_room == Room::Settings && !s.settings_open) {
            s.switch_room_without_history(target_room, None);
        }
        if self.settings.open {
            if !s.settings_open {
                s.open_settings();
            }
        } else if s.settings_open {
            s.hide_settings();
        }
        if let Some(section) = section_from_id(&self.settings.section) {
            s.pc.settings_section = section;
        }
        let mut history: Vec<Room> = self
            .room_history
            .iter()
            .filter_map(|r| room_from_id(r))
            .collect();
        if history.is_empty() {
            history.push(target_room);
        }
        s.chrome.room_history = history;
        s.chrome.room_history_index = self
            .room_history_index
            .min(s.chrome.room_history.len().saturating_sub(1));
        s.library_all_games = self.library.all_games;
        s.library_search_open = self.library.search_open;
        s.library_search.text = self.library.search.clone();
        s.library_search.sync_invariants();
        let caret = s.library_search.text.len();
        s.library_search.set_caret(caret);
        s.sort = LibrarySort::from_id(&self.library.sort);
        if let Some(filter) = filter_from_view(&self.library.filter) {
            s.lib.filter = filter;
        }
        s.library_show_hidden = self.library.show_hidden;
        s.lib.selecting = self.library.selecting;
        s.lib.picked = self.library.picked.iter().cloned().collect();
        let selected = self
            .game_page
            .game_id
            .clone()
            .or_else(|| self.library.selected_game_id.clone());
        if let Some(id) = selected
            && (s.games.is_empty() || s.games.iter().any(|g| g.id == id))
        {
            s.selected_game_id = Some(id);
        }
        s.lib.game_history = self.game_history.clone();
        s.lib.game_history_index = self
            .game_history_index
            .min(s.lib.game_history.len().saturating_sub(1));
        s.props_open = self.game_page.options_open;
        s.game_props_tab = self.game_page.props_tab.min(3);
        s.downloads.open = self.downloads_open;
        s.media.captures_ui.open = self.captures.open;
        s.media.captures_ui.tab = self.captures.tab.clone();
        s.media.captures_ui.selected_id = self.captures.selected_id.clone();
        s.media.captures_ui.game_filter = self.captures.game_filter.clone();
        let current = MusicHistoryView {
            page: self.music.page.clone(),
            uri: self.music.uri.clone(),
            kind: self.music.kind.clone(),
            title: self.music.title.clone(),
            edit: self.music.edit,
        };
        s.media.music_nav = music_nav_from_view(&current);
        s.media.music_immersion = self.music.immersion;
        s.media.music_panel = self.music.panel.as_deref().and_then(panel_from_id);
        s.media.music_now_tab = match self.music.now_tab.as_str() {
            "related" => NowPlayingTab::Related,
            _ => NowPlayingTab::Lyrics,
        };
        s.media.music_history = self.music.history.iter().map(music_nav_from_view).collect();
        s.media.music_library_filter = self.music.library_filter.clone();
        s.media.music_library_sort = self.music.library_sort.clone();
        s.media.music_fullscreen = self.music.fullscreen || self.full_screen;
        s.input_mode = if self.input_mode == "controller" {
            InputMode::Gamepad
        } else {
            InputMode::Pointer
        };
        s.chrome.window_focused = self.window_focused;
        s.chrome.window_maximized = self.maximized;
        s.window_visible = self.window_visible;
        s.window_hidden_to_tray = self.hidden_to_tray;
        s.handover.take_focus_on_activate = self.window_focused;
        s.handover.window_placement = self.placement.as_ref().map(PlacementView::to_placement);
        s.handover.pending_window = Some(HeldWindowSpec {
            placement: s.handover.window_placement,
            window_visible: self.window_visible,
            hidden_to_tray: self.hidden_to_tray,
            minimized: self.minimized,
            maximized: self.maximized,
            full_screen: self.full_screen,
            behind: self.window_handle,
        });
        if arm_pending {
            let has_pending = !self.scrolls.is_empty() || self.focused_key.is_some();
            *s.handover.pending_view.borrow_mut() = if has_pending {
                PendingView {
                    scrolls: self.scrolls.clone(),
                    focus: self.focused_key.clone(),
                    focus_ring: self.input_mode == "keyboard",
                    ..PendingView::default()
                }
            } else {
                PendingView::default()
            };
            s.handover.view_restored.set(!has_pending);
            s.handover.restored_snapshot = Some(self.clone());
            s.handover.snapshot_applied = true;
        }
    }
}

fn valid_music_history(h: &MusicHistoryView) -> bool {
    valid_music_page(&h.page)
        && h.uri.as_deref().is_none_or(|t| bounded(t, MAX_STRING))
        && h.kind.as_deref().is_none_or(|t| bounded(t, 64))
        && h.title.as_deref().is_none_or(|t| bounded(t, MAX_STRING))
}

pub(crate) fn reapply_restored_after_bootstrap(s: &mut AppState) {
    let Some(snap) = s.handover.restored_snapshot.take() else {
        return;
    };
    snap.restore_into(s, false);
}

pub(crate) fn load_snapshot_file(path: &std::path::Path) -> Option<ViewSnapshot> {
    let file = std::fs::File::open(path).ok()?;
    let mut limited = file.take((MAX_SNAPSHOT_BYTES + 1) as u64);
    let mut text = String::new();
    limited.read_to_string(&mut text).ok()?;
    if text.len() > MAX_SNAPSHOT_BYTES {
        return None;
    }
    ViewSnapshot::parse(&text)
}

pub(crate) fn apply_pending_view(s: &mut AppState, tx: &mut rune::Tx) -> bool {
    if s.handover.view_restored.get() {
        return false;
    }
    if s.boot.bootstrapped_frames.is_none() || !s.is_presenting_interactive_shell() {
        return false;
    }
    let mut pending = s.handover.pending_view.borrow_mut();
    if pending.scrolls.is_empty() && pending.focus.is_none() {
        drop(pending);
        s.handover.view_restored.set(true);
        return false;
    }
    if !pending.issued || pending.reissue {
        for offset in &pending.scrolls {
            tx.scroll_to_instant_f64(offset.key.clone(), offset.x, offset.y);
        }
        if let Some(key) = pending.focus.clone() {
            tx.focus_when_shown(key, pending.focus_ring);
        }
        pending.issued = true;
        pending.issue_count = pending.issue_count.saturating_add(1);
        pending.reissue = false;
        return true;
    }
    false
}

fn confirm_pending_view(rt: &rune::Runtime<AppState>) {
    let s = &rt.state;
    if s.handover.view_restored.get() {
        return;
    }
    if s.boot.bootstrapped_frames.is_none() {
        return;
    }
    let mut pending = s.handover.pending_view.borrow_mut();
    if pending.scrolls.is_empty() && pending.focus.is_none() {
        drop(pending);
        s.handover.view_restored.set(true);
        return;
    }
    if !pending.issued {
        return;
    }
    pending.frames_since_issue = pending.frames_since_issue.saturating_add(1);
    let frames = pending.frames_since_issue;
    let mut scroll_waiting = false;
    let mut scroll_mismatch = false;
    for offset in &pending.scrolls {
        match rt.scroll_offset_f64(&offset.key) {
            Some((x, y)) => {
                if (x - offset.x).abs() > SCROLL_TOLERANCE
                    || (y - offset.y).abs() > SCROLL_TOLERANCE
                {
                    scroll_mismatch = true;
                }
            }
            None => {
                if frames < VIEW_RESTORE_MAX_FRAMES {
                    scroll_waiting = true;
                } else if frames < VIEW_RESTORE_HARD_FRAMES {
                    scroll_mismatch = true;
                }
            }
        }
    }
    let (focus_ok, focus_waiting, _focus_mismatch) = match pending.focus.as_deref() {
        None => (true, false, false),
        Some(key) => {
            if rt.presented_focus_key() == Some(key) {
                (true, false, false)
            } else if rt.presented(key).is_none() {
                if frames >= VIEW_RESTORE_MAX_FRAMES {
                    (true, false, false)
                } else {
                    (false, true, false)
                }
            } else {
                (false, false, true)
            }
        }
    };
    let hard_done = frames >= VIEW_RESTORE_HARD_FRAMES;
    let restored = (focus_ok && !scroll_waiting && (!scroll_mismatch || hard_done))
        || (hard_done && !scroll_waiting);
    if restored {
        drop(pending);
        s.handover.view_restored.set(true);
        return;
    }
    if !(scroll_waiting || focus_waiting) || frames.is_multiple_of(2) {
        pending.reissue = pending.issue_count < VIEW_RESTORE_MAX_FRAMES;
    }
}

#[cfg(test)]
pub(crate) fn confirm_pending_view_for_tests(rt: &rune::Runtime<AppState>) {
    confirm_pending_view(rt);
}

pub(crate) fn register_events(reg: &mut crate::events::EventRegistry) {
    reg.on_raw("ui.handoverAsk", |s, _| {
        s.handover.ask_pending.set(true);
        true
    });
    reg.on_raw("ui.handoverSwap", |s, _| {
        s.handover.swap_requested.set(true);
        true
    });
    reg.on_raw("ui.handoverYield", |s, data| {
        let pid = data.get("pid").and_then(Value::as_u64).unwrap_or(0);
        s.handover.yield_pid.set(u32::try_from(pid).unwrap_or(0));
        s.handover.yield_requested.set(true);
        true
    });
    reg.on_raw("ui.handoverShow", |s, _| {
        s.handover.show_requested.set(true);
        true
    });
}

pub(crate) fn take_over_spec(
    snapshot: Option<&ViewSnapshot>,
    saved: Option<WindowPlacement>,
) -> HeldWindowSpec {
    match snapshot {
        Some(snap) => HeldWindowSpec {
            placement: snap
                .placement
                .as_ref()
                .map(PlacementView::to_placement)
                .or(saved),
            window_visible: snap.window_visible,
            hidden_to_tray: snap.hidden_to_tray,
            minimized: snap.minimized,
            maximized: snap.maximized,
            full_screen: snap.full_screen,
            behind: snap.window_handle,
        },
        None => HeldWindowSpec {
            placement: saved,
            window_visible: true,
            maximized: saved.is_some_and(|p| p.maximized),
            ..HeldWindowSpec::default()
        },
    }
}

fn retire_cleanup(s: &mut AppState) {
    #[cfg(windows)]
    s.note_clip_quit();
    s.handover.cleanup_events.push("clip");
    s.close_web_surface();
    s.handover.cleanup_events.push("web");
    s.handover.tray_events.push("remove");
    s.handover.cleanup_events.push("tray");
    crate::remove_tray_for_handover();
}

fn ack(s: &AppState, step: &str) {
    send_to_host(s, METHOD_UI_HANDOVER_ACK, json!({ "step": step }));
}

fn take_over_shown(s: &mut AppState) {
    s.handover.activated = true;
    s.handover.tray_events.push("install");
    crate::install_tray_for_handover(s);
    let spec = s.handover.pending_window.clone();
    let shows = spec.as_ref().is_none_or(|spec| spec.reveals_on_screen());
    s.window_visible = shows;
    s.window_hidden_to_tray = !shows && spec.is_some_and(|spec| spec.hidden_to_tray);
    crate::mark_window_visible(shows);
    ack(s, "show");
}

fn take_over_failed(s: &mut AppState, error: String) {
    s.handover.show_failed.set(true);
    s.handover.window_error = Some(error);
    s.handover.window.start(WindowOp::Retire);
    ack(s, "show-failed");
}

fn window_done(s: &mut AppState, op: WindowOp, result: Result<(), String>) {
    match (op, result) {
        (WindowOp::Allow(_), result) => {
            if let Err(error) = result {
                s.handover.window_error = Some(error);
            }
            ack(s, "yield");
        }
        (WindowOp::Reveal(_), Ok(())) => {
            let paired = s
                .handover
                .pending_window
                .as_ref()
                .is_some_and(HeldWindowSpec::paired);
            if paired {
                let focus = s.handover.take_focus_on_activate;
                s.handover.window.start(WindowOp::Finish(focus));
            } else {
                take_over_shown(s);
            }
        }
        (WindowOp::Finish(_), Ok(())) => take_over_shown(s),
        (WindowOp::Finish(true), Err(error)) => {
            s.handover.window_error = Some(error);
            s.handover.window.start(WindowOp::Finish(false));
        }
        (WindowOp::Reveal(true), Err(error)) => {
            s.handover.window_error = Some(error);
            s.handover.window.start(WindowOp::Reveal(false));
        }
        (WindowOp::Reveal(false) | WindowOp::Finish(false), Err(error)) => {
            take_over_failed(s, error)
        }
        (WindowOp::Retire, result) => {
            if let Err(error) = result {
                s.handover.window_error = Some(error);
            }
            if s.handover.swapping {
                retire_cleanup(s);
                s.window_visible = false;
                crate::mark_window_visible(false);
                #[cfg(all(windows, not(test)))]
                std::process::exit(0);
            }
        }
    }
}

pub(crate) fn poll_handover(s: &mut AppState) -> bool {
    let mut changed = false;
    if s.handover.yield_requested.get() {
        s.handover.yield_requested.set(false);
        changed = true;
        let pid = s.handover.yield_pid.get();
        if let Some(reason) = refusal_reason(s) {
            send_to_host(
                s,
                METHOD_UI_HANDOVER_ACK,
                json!({ "step": "yield-refused", "reason": reason.message() }),
            );
        } else if pid != 0 && s.chrome.window_focused {
            s.handover.window.start(WindowOp::Allow(pid));
        } else {
            ack(s, "yield");
        }
    }
    if s.handover.show_requested.get() {
        s.handover.show_requested.set(false);
        changed = true;
        if s.handover.take_over && !s.handover.reveal_started {
            s.handover.reveal_started = true;
            let alone = s
                .handover
                .pending_window
                .as_ref()
                .is_none_or(|spec| spec.reveals_on_screen() && !spec.paired());
            let focus = alone && s.handover.take_focus_on_activate;
            s.handover.window.start(WindowOp::Reveal(focus));
        }
    }
    if s.handover.swap_requested.get() && !s.handover.swapping {
        s.handover.swap_requested.set(false);
        s.handover.swapping = true;
        changed = true;
        s.handover.window.start(WindowOp::Retire);
    }
    while let Some((op, result)) = s.handover.window.take_done() {
        changed = true;
        window_done(s, op, result);
    }
    changed
}
pub(crate) fn current_app_version(s: &AppState) -> Option<&str> {
    s.settings
        .app_version
        .as_deref()
        .or_else(|| {
            s.pc.update_check
                .as_ref()
                .and_then(|u| u.current.as_deref())
        })
        .filter(|v| !v.is_empty())
}

pub(crate) fn reload_interface_available_in(s: &AppState, debug_build: bool) -> bool {
    debug_build
        || current_app_version(s)
            .is_some_and(|v| crate::whats_new::version_label(v).starts_with("Beta "))
}

pub(crate) fn reload_interface_available(s: &AppState) -> bool {
    reload_interface_available_in(
        s,
        cfg!(any(test, feature = "dev-preview", debug_assertions)),
    )
}

pub(crate) fn reload_row_detail(s: &AppState) -> &str {
    if let Some(reason) = refusal_reason_for_reload(s) {
        return reason.message();
    }
    if !s.handover.window.holds_supported() {
        return RELOAD_NEEDS_NEW_WINDOW_TOOLKIT;
    }
    if let Some((message, at)) = &s.handover.reload_failure
        && s.clock_secs_now() - at <= RELOAD_FAILURE_VISIBLE_SECS
    {
        return message;
    }
    "Swap in a fresh interface and stay where you are"
}

pub(crate) fn record_reload_failure(s: &mut AppState, message: impl Into<String>) {
    s.handover.reload_failure = Some((message.into(), s.clock_secs_now()));
}

pub(crate) fn reload_failure_text(outcome: &str, reason: Option<&str>) -> String {
    if let Some(reason) = reason.filter(|r| !r.trim().is_empty()) {
        return reason.to_string();
    }
    match outcome {
        "refused" => "The interface can't reload right now.".into(),
        "busy" => "Exo is already reloading its interface.".into(),
        "timeout" | "show-ack-timeout" => "The new interface did not start in time.".into(),
        "show-failed" => "The new interface could not show its window.".into(),
        "start-failed" => "The new interface did not start.".into(),
        "schema-mismatch" => "The new interface uses a different wire schema.".into(),
        "no-verdict" => "The interface did not answer.".into(),
        "cancelled" => "The reload was cancelled.".into(),
        _ => "The interface could not be reloaded.".into(),
    }
}

#[derive(serde::Deserialize)]
struct HandOverReply {
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    outcome: String,
    #[serde(default)]
    reason: Option<String>,
}

/// Answer "Reload interface" in place when the window toolkit cannot hold a live cloaked
/// window, or ask the host when it can. Returns true when the host was asked.
pub(crate) fn request_reload_interface(s: &mut AppState) -> bool {
    if refusal_reason_for_reload(s).is_some() {
        return false;
    }
    if !s.handover.window.holds_supported() {
        return false;
    }
    s.handover.reload_requested = true;
    #[cfg(windows)]
    {
        if s.rpc.is_some() && s.handle.is_some() {
            s.call_host_async::<HandOverReply, _>(
                METHOD_UI_HAND_OVER,
                json!({}),
                |s, res| match res {
                    Ok(reply) if reply.ok => {
                        s.handover.reload_failure = None;
                    }
                    Ok(reply) => record_reload_failure(
                        s,
                        reload_failure_text(&reply.outcome, reply.reason.as_deref()),
                    ),
                    Err(err) => {
                        record_reload_failure(s, format!("Could not reload the interface: {err}"))
                    }
                },
            );
        } else if let Some(rpc) = s.rpc.clone() {
            rpc.call_raw(METHOD_UI_HAND_OVER, &json!({}), |_| {});
        }
    }
    true
}

fn send_to_host(s: &AppState, method: &str, params: Value) {
    #[cfg(test)]
    s.handover
        .sent
        .borrow_mut()
        .push((method.to_string(), params.clone()));
    #[cfg(windows)]
    if method == METHOD_UI_HANDOVER_READY {
        s.call_current_host::<HandOverReply, _>(method, params, |s, reply| {
            if reply.is_ok_and(|reply| reply.ok) {
                s.handover.ready_accepted = true;
            }
        });
    } else if let Some(rpc) = s.rpc.as_ref() {
        let _ = rpc.call_quiet(method, &params);
    }
    #[cfg(not(windows))]
    {
        let _ = (s, method, params);
    }
}

fn window_is_minimized(s: &AppState) -> bool {
    s.handover.window_placement.is_some_and(|p| p.minimized)
}

fn mix_u64(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x1000_0000_01b3);
}

fn mix_str(h: &mut u64, s: &str) {
    mix_u64(h, s.len() as u64);
    for b in s.bytes() {
        mix_u64(h, u64::from(b));
    }
}

fn mix_bool(h: &mut u64, b: bool) {
    mix_u64(h, u64::from(b));
}

fn mix_opt_str(h: &mut u64, value: Option<&str>) {
    match value {
        Some(text) => {
            mix_u64(h, 1);
            mix_str(h, text);
        }
        None => mix_u64(h, 0),
    }
}

fn mix_music_nav(h: &mut u64, nav: &MusicNav) {
    match nav {
        MusicNav::Home => {
            mix_u64(h, 1);
        }
        MusicNav::Library => {
            mix_u64(h, 2);
        }
        MusicNav::Songs => {
            mix_u64(h, 3);
        }
        MusicNav::Browse { uri, title } => {
            mix_u64(h, 4);
            mix_opt_str(h, uri.as_deref());
            mix_opt_str(h, title.as_deref());
        }
        MusicNav::Search => {
            mix_u64(h, 5);
        }
        MusicNav::Collection {
            uri,
            kind,
            title,
            edit,
        } => {
            mix_u64(h, 6);
            mix_str(h, uri);
            mix_str(h, kind);
            mix_str(h, title);
            mix_bool(h, *edit);
        }
        MusicNav::Discography { uri, title } => {
            mix_u64(h, 7);
            mix_str(h, uri);
            mix_str(h, title);
        }
    }
}

fn snapshot_fingerprint(s: &AppState, rt: &rune::Runtime<AppState>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    mix_str(&mut h, room_id(s.room));
    mix_bool(&mut h, s.settings_open);
    mix_str(&mut h, section_id(s.pc.settings_section));
    mix_bool(&mut h, s.window_visible);
    mix_bool(&mut h, s.window_hidden_to_tray);
    mix_bool(&mut h, s.chrome.window_focused);
    mix_bool(&mut h, s.chrome.window_maximized);
    if let Some(p) = s.handover.window_placement {
        mix_u64(&mut h, p.position.0 as u64);
        mix_u64(&mut h, p.position.1 as u64);
        mix_u64(&mut h, p.content_size.0 as u64);
        mix_u64(&mut h, p.content_size.1 as u64);
        mix_u64(
            &mut h,
            u64::from(p.maximized)
                | (u64::from(p.minimized) << 1)
                | (u64::from(p.full_screen) << 2),
        );
    }
    mix_bool(&mut h, s.library_all_games);
    mix_bool(&mut h, s.library_search_open);
    mix_str(&mut h, &s.library_search.text);
    mix_str(&mut h, s.sort.id());
    mix_bool(&mut h, s.lib.filter.installed);
    mix_bool(&mut h, s.lib.filter.pinned);
    mix_str(&mut h, s.lib.filter.store.as_deref().unwrap_or(""));
    mix_str(&mut h, s.selected_game_id.as_deref().unwrap_or(""));
    mix_bool(&mut h, s.library_show_hidden);
    mix_bool(&mut h, s.props_open);
    mix_u64(&mut h, s.game_props_tab as u64);
    mix_bool(&mut h, s.downloads.open);
    mix_bool(&mut h, s.media.captures_ui.open);
    mix_str(&mut h, &s.media.captures_ui.tab);
    mix_str(
        &mut h,
        s.media.captures_ui.selected_id.as_deref().unwrap_or(""),
    );
    mix_str(
        &mut h,
        s.media.captures_ui.game_filter.as_deref().unwrap_or(""),
    );
    mix_music_nav(&mut h, &s.media.music_nav);
    mix_bool(&mut h, s.media.music_immersion);
    mix_str(&mut h, s.media.music_panel.map(panel_id).unwrap_or(""));
    mix_u64(
        &mut h,
        match s.media.music_now_tab {
            NowPlayingTab::Lyrics => 1,
            NowPlayingTab::Related => 2,
        },
    );
    mix_bool(&mut h, s.media.music_fullscreen);
    mix_str(&mut h, &s.media.music_library_filter);
    mix_str(&mut h, &s.media.music_library_sort);
    mix_u64(&mut h, s.media.music_history.len() as u64);
    for nav in &s.media.music_history {
        mix_music_nav(&mut h, nav);
    }
    mix_u64(&mut h, s.library_revision);
    mix_u64(&mut h, s.media.music_revision);
    mix_str(&mut h, rt.presented_focus_key().unwrap_or(""));
    mix_bool(&mut h, s.input_mode == InputMode::Gamepad);
    for key in s.handover.snapshot_known_scrolls.borrow().iter() {
        match rt.scroll_offset_f64(key) {
            Some((x, y)) => {
                mix_u64(&mut h, 1);
                mix_u64(&mut h, x.to_bits());
                mix_u64(&mut h, y.to_bits());
            }
            None => mix_u64(&mut h, 0),
        }
    }
    h
}

fn current_known_offsets(rt: &rune::Runtime<AppState>, keys: &[String]) -> Vec<Option<(f64, f64)>> {
    keys.iter().map(|key| rt.scroll_offset_f64(key)).collect()
}

fn record_sent_snapshot(s: &AppState, json: &str) {
    s.handover
        .last_snapshot_json
        .replace(Some(json.to_string()));
}

fn periodic_snapshot(rt: &rune::Runtime<AppState>) {
    let s = &rt.state;
    if !s.window_visible || s.window_hidden_to_tray || window_is_minimized(s) {
        return;
    }
    let now = rt.clock();
    let moved = {
        let keys = s.handover.snapshot_known_scrolls.borrow();
        let mut last = s.handover.snapshot_last_offsets.borrow_mut();
        if keys.len() != last.len() {
            last.clear();
            last.extend(keys.iter().map(|_| None));
            true
        } else {
            let mut moved = false;
            for (i, key) in keys.iter().enumerate() {
                let now_offset = rt.scroll_offset_f64(key);
                if last[i] != now_offset {
                    last[i] = now_offset;
                    moved = true;
                }
            }
            moved
        }
    };
    if moved {
        s.handover.snapshot_rest_frames.set(0);
        s.handover.last_snapshot_fingerprint.set(None);
        return;
    }
    let rest = s.handover.snapshot_rest_frames.get().saturating_add(1);
    s.handover.snapshot_rest_frames.set(rest);
    if rest <= 1 && !s.handover.snapshot_known_scrolls.borrow().is_empty() {
        return;
    }
    let fp = snapshot_fingerprint(s, rt);
    if s.handover.last_snapshot_fingerprint.get() == Some(fp) {
        return;
    }
    if now - s.handover.last_snapshot_at.get() < 1.0 {
        return;
    }
    if let Some(reason) = refusal_reason(s) {
        let mut h = fp;
        mix_str(&mut h, reason.message());
        s.handover.last_snapshot_fingerprint.set(Some(h));
        s.handover.last_snapshot_at.set(now);
        return;
    }
    let snap = capture_view(s, rt);
    let json = snap.to_json();
    s.handover
        .snapshot_serializations
        .set(s.handover.snapshot_serializations.get().saturating_add(1));
    {
        let mut known = s.handover.snapshot_known_scrolls.borrow_mut();
        known.clear();
        known.extend(snap.scrolls.iter().map(|o| o.key.clone()));
    }
    let new_offsets = current_known_offsets(rt, &s.handover.snapshot_known_scrolls.borrow());
    *s.handover.snapshot_last_offsets.borrow_mut() = new_offsets;
    let captured_fp = snapshot_fingerprint(s, rt);
    let were_same = s.handover.last_snapshot_json.borrow().as_deref() == Some(json.as_str());
    s.handover.last_snapshot_fingerprint.set(Some(captured_fp));
    s.handover.last_snapshot_at.set(now);
    if !were_same {
        s.handover.last_snapshot_json.replace(Some(json.clone()));
        send_to_host(s, METHOD_UI_SNAPSHOT, json!({ "snapshot": json }));
    }
}

fn send_ready_if_due(rt: &rune::Runtime<AppState>) {
    let s = &rt.state;
    if !s.handover.take_over
        || s.handover.ready_sent.get()
        || s.handover.ready_accepted
        || s.handover.reveal_started
        || s.handover.activated
        || s.reconnecting
        || !matches!(&s.status, HostStatus::Connected)
        || !s.is_presenting_interactive_shell()
        || !s.handover.window.is_drawing()
        || (s.handover.snapshot_applied && !s.handover.view_restored.get())
    {
        return;
    }
    if !s
        .boot
        .bootstrapped_frames
        .is_some_and(|at| crate::render_progress::last_interactive_frame() > at)
    {
        return;
    }
    s.handover.ready_sent.set(true);
    send_to_host(
        s,
        METHOD_UI_HANDOVER_READY,
        json!({
            "wireVersion": exo_rpc::exo_wire::WIRE_SCHEMA_VERSION,
            "schemaHash": format!("0x{:016x}", exo_rpc::exo_wire::SCHEMA_HASH),
            "pipe": s.handover.pipe_name.clone().unwrap_or_default(),
        }),
    );
}

pub(crate) fn after_frame_drawn(rt: &rune::Runtime<AppState>) {
    let s = &rt.state;
    confirm_pending_view(rt);
    if !matches!(&s.status, HostStatus::Connected) || s.boot.bootstrapped_frames.is_none() {
        return;
    }
    let ask = s.handover.ask_pending.get();
    if ask {
        s.handover.ask_pending.set(false);
        let refusal = refusal_reason(s);
        if let Some(reason) = refusal {
            send_to_host(
                s,
                METHOD_UI_HANDOVER_VERDICT,
                json!({ "ok": false, "reason": reason.message(), "snapshot": null }),
            );
        } else {
            let now = rt.clock();
            let snap = capture_view(s, rt);
            let json = snap.to_json();
            s.handover
                .snapshot_serializations
                .set(s.handover.snapshot_serializations.get().saturating_add(1));
            {
                let mut keys = s.handover.snapshot_known_scrolls.borrow_mut();
                keys.clear();
                keys.extend(snap.scrolls.iter().map(|o| o.key.clone()));
            }
            let offsets = current_known_offsets(rt, &s.handover.snapshot_known_scrolls.borrow());
            *s.handover.snapshot_last_offsets.borrow_mut() = offsets;
            let fp = snapshot_fingerprint(s, rt);
            s.handover.last_snapshot_fingerprint.set(Some(fp));
            s.handover.last_snapshot_at.set(now);
            record_sent_snapshot(s, &json);
            send_to_host(
                s,
                METHOD_UI_HANDOVER_VERDICT,
                json!({ "ok": true, "reason": null, "snapshot": json }),
            );
        }
    } else {
        periodic_snapshot(rt);
    }
    send_ready_if_due(rt);
}
