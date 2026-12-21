use super::{AppState, HostStatus};
use crate::layouts::LAYOUTS_PREF;
use crate::library_state::{
    FAVORITES_PREF, FOLDERS_PREF, LibraryFolder, folders_to_json, normalize_pins_and_folders,
};
use exo_rpc::LauncherSettings;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Preference {
    Hidden(Vec<String>),
    Organization {
        pins: Option<Value>,
        folders: Option<Value>,
    },
    Layout(Option<Value>),
    Source(String, Option<String>),
    Toggle(String, bool),
    Root(Option<String>),
    TextSize(Option<String>),
    Hours(Option<i32>, Option<i32>),
    Volume(Option<i32>),
}

#[derive(Clone, Debug)]
pub(super) struct Pending {
    confirmed: Preference,
    desired: Preference,
}

impl Preference {
    fn apply(&self, settings: &mut LauncherSettings) -> Self {
        use std::mem::replace;
        let mut pref = |key: &str, value: &Option<Value>| match value {
            Some(value) => settings.ui_prefs.insert(key.to_owned(), value.clone()),
            None => settings.ui_prefs.remove(key),
        };
        match self {
            Self::Hidden(ids) => Self::Hidden(replace(&mut settings.hidden_games, ids.clone())),
            Self::Organization { pins, folders } => Self::Organization {
                pins: pref(FAVORITES_PREF, pins),
                folders: pref(FOLDERS_PREF, folders),
            },
            Self::Layout(value) => Self::Layout(pref(LAYOUTS_PREF, value)),
            Self::Source(key, value) => Self::Source(
                key.clone(),
                match value {
                    Some(id) => settings
                        .preferred_game_sources
                        .insert(key.clone(), id.clone()),
                    None => settings.preferred_game_sources.remove(key),
                },
            ),
            Self::Toggle(key, on) => Self::Toggle(
                key.clone(),
                bool_field(settings, key).map_or(*on, |field| replace(field, *on)),
            ),
            Self::TextSize(size) => Self::TextSize(replace(&mut settings.text_size, size.clone())),
            Self::Root(root) => {
                Self::Root(replace(&mut settings.default_install_root, root.clone()))
            }
            Self::Hours(start, end) => Self::Hours(
                replace(&mut settings.download_hours_start, *start),
                replace(&mut settings.download_hours_end, *end),
            ),
            Self::Volume(level) => Self::Volume(replace(&mut settings.achievement_volume, *level)),
        }
    }

    fn changes_library(&self) -> bool {
        matches!(
            self,
            Self::Hidden(_) | Self::Organization { .. } | Self::Layout(_)
        )
    }

    #[cfg(windows)]
    fn same_field(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Source(a, _), Self::Source(b, _)) | (Self::Toggle(a, _), Self::Toggle(b, _)) => {
                a == b
            }
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    #[cfg(windows)]
    fn patch(&self) -> Value {
        match self {
            Self::Hidden(ids) => json!({"hiddenGames":ids}),
            Self::Organization { pins, folders } => {
                json!({"uiPrefs": {FAVORITES_PREF:pins, FOLDERS_PREF:folders}})
            }
            Self::Layout(value) => json!({"uiPrefs": {LAYOUTS_PREF:value}}),
            Self::Source(key, value) => json!({"preferredGameSources":{(key):value}}),
            Self::Toggle(key, value) => json!({(key):value}),
            Self::Root(value) => json!({"defaultInstallRoot":value}),
            Self::TextSize(value) => json!({"textSize":value}),
            Self::Hours(start, end) => json!({"downloadHoursStart":start,"downloadHoursEnd":end}),
            Self::Volume(value) => json!({"achievementVolume":value}),
        }
    }

    fn failed(&self, s: &mut AppState) {
        let reason = if s.reconnecting || matches!(s.status, HostStatus::Error(_)) {
            "Reconnect to Exo to save changes."
        } else {
            "Couldn’t save this setting. Try again."
        };
        let control = match self {
            Self::Toggle(key, _) => key.as_str(),
            Self::TextSize(_) => "set-text-size-select",
            Self::Root(value) => {
                s.wp4.folder_error = Some(reason.into());
                if value.is_some() {
                    "set-install-root-change"
                } else {
                    "set-install-root-reset"
                }
            }
            Self::Hours(..) => "set-download-hours-select",
            Self::Volume(_) => {
                s.wp4.achievement_volume_error = Some(reason.into());
                "set-ach-volume-slider"
            }
            Self::Source(_, id) => {
                if s.current_open_game_id().as_ref() == id.as_ref() {
                    s.game_page.set_note(
                        "source",
                        "Couldn’t save this choice. Choose the copy again.",
                        true,
                    );
                }
                return;
            }
            _ => {
                if let Some(id) = s.selected_game_id.clone() {
                    s.game_failed(
                        &id,
                        "Couldn't save",
                        "Exo couldn’t save the library change. Try again.",
                    );
                }
                return;
            }
        };
        s.answers
            .stage(control, exo_kit::Answer::failed("Couldn't save", reason));
    }
}

fn bool_field<'a>(settings: &'a mut LauncherSettings, key: &str) -> Option<&'a mut bool> {
    Some(match key {
        "startWithWindows" => &mut settings.start_with_windows,
        "closeToTray" => settings.close_to_tray.get_or_insert(true),
        "showLibraryTools" => &mut settings.show_library_tools,
        "pauseDownloadsWhilePlaying" => &mut settings.pause_downloads_while_playing,
        "keepAwakeDownloads" => &mut settings.keep_awake_downloads,
        "autoUpdateGames" => &mut settings.auto_update_games,
        "achievementBanners" => &mut settings.achievement_banners,
        "achievementInClips" => &mut settings.achievement_in_clips,
        "sendUsageData" => &mut settings.send_usage_data,
        "sendCrashReports" => &mut settings.send_crash_reports,
        "sendDiagnosticLogs" => &mut settings.send_diagnostic_logs,
        "privacyChoiceMade" => &mut settings.privacy_choice_made,
        _ => return None,
    })
}

impl AppState {
    pub fn set_bool_setting(&mut self, key: &str, value: bool) {
        if bool_field(&mut self.settings, key).is_some() {
            self.answers.clear(key);
            self.edit_preference(Preference::Toggle(key.to_owned(), value));
        }
    }

    pub fn set_text_size(&mut self, size: &str) {
        let normalized = match size {
            "small" | "large" => size,
            _ => "normal",
        };
        self.answers.clear("set-text-size-select");
        self.edit_preference(Preference::TextSize(Some(normalized.into())));
    }

    pub(super) fn save_install_root(&mut self, path: Option<String>) {
        self.wp4.folder_error = None;
        self.edit_preference(Preference::Root(path));
    }

    pub fn wp4_reset_install_folder(&mut self) {
        self.save_install_root(None);
    }

    pub fn wp4_set_download_hours(&mut self, start: Option<i32>, end: Option<i32>) {
        self.wp4.download_hours_open = false;
        self.edit_preference(Preference::Hours(start, end));
    }

    pub fn wp4_set_achievement_volume(&mut self, volume: i32, commit: bool) {
        let level = (volume.clamp(0, 100) / 5) * 5;
        if !commit {
            let previous = self
                .settings
                .achievement_volume
                .replace(level)
                .unwrap_or(60);
            self.wp4.achievement_drag_start.get_or_insert(previous);
            return;
        }
        if let Some(previous) = self.wp4.achievement_drag_start.take() {
            self.settings.achievement_volume = Some(previous);
        }
        self.wp4.achievement_volume_error = None;
        self.edit_preference(Preference::Volume(Some(level)));
    }

    pub(crate) fn reserved_folder_ids(&self) -> impl Iterator<Item = &str> {
        self.wp4
            .writes
            .iter()
            .filter_map(|write| {
                if let Preference::Organization {
                    folders: Some(folders),
                    ..
                } = &write.confirmed
                {
                    folders.as_array()
                } else {
                    None
                }
            })
            .flatten()
            .filter_map(|item| item.get("id")?.as_str())
            .chain(
                self.lib
                    .last_deleted_folder
                    .iter()
                    .map(|undo| undo.folder.id.as_str()),
            )
    }

    pub(crate) fn save_organization(&mut self, pins: Vec<String>, folders: Vec<LibraryFolder>) {
        let (pins, folders) = normalize_pins_and_folders(pins, folders);
        self.edit_preference(Preference::Organization {
            pins: Some(json!(pins)),
            folders: Some(folders_to_json(&folders)),
        });
    }

    pub(crate) fn save_hidden_games(&mut self, next: Vec<String>) {
        self.edit_preference(Preference::Hidden(self.resolved_game_ids(next)));
    }

    pub(crate) fn save_layout_choice(&mut self, next: Value) {
        self.edit_preference(Preference::Layout(Some(next)));
    }

    pub(crate) fn save_game_source(&mut self, key: String, id: String) {
        self.edit_preference(Preference::Source(key, Some(id)));
    }

    fn edit_preference(&mut self, next: Preference) {
        if self.reconnecting || matches!(self.status, HostStatus::Error(_)) {
            next.failed(self);
            return;
        }
        self.next_settings_write_seq();
        let previous = next.apply(&mut self.settings);
        if previous == next {
            return;
        }
        if next.changes_library() {
            self.bump_library_revision();
        }
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            if let Some(pending) = self
                .wp4
                .writes
                .iter_mut()
                .find(|p| p.desired.same_field(&next))
            {
                pending.desired = next;
            } else {
                self.send_preference(previous, next);
            }
        }
    }

    #[cfg(windows)]
    fn send_preference(&mut self, confirmed: Preference, requested: Preference) {
        self.wp4.writes.push(Pending {
            confirmed,
            desired: requested.clone(),
        });
        self.call_current_host::<LauncherSettings, _>(
            super::METHOD_SETTINGS_SET,
            requested.patch(),
            move |s, result| {
                let Some(index) = s
                    .wp4
                    .writes
                    .iter()
                    .position(|p| p.desired.same_field(&requested))
                else {
                    return;
                };
                let Pending { confirmed, desired } = s.wp4.writes.swap_remove(index);
                let reply = result
                    .ok()
                    .map(|mut settings| requested.apply(&mut settings));
                let saved = reply.as_ref() == Some(&requested)
                    || matches!(
                        (&requested, &reply),
                        (Preference::Root(Some(_)), Some(Preference::Root(Some(_))))
                    );
                let actual = if saved {
                    reply.unwrap_or(confirmed)
                } else {
                    confirmed
                };
                s.next_settings_write_seq();
                if requested != desired {
                    if desired != actual {
                        s.send_preference(actual, desired);
                    }
                } else if actual != desired {
                    if let Preference::Volume(level) = &actual
                        && s.wp4.achievement_drag_start.is_some()
                    {
                        s.wp4.achievement_drag_start = Some(level.unwrap_or(60));
                    } else {
                        let before = s.current_open_game_id();
                        actual.apply(&mut s.settings);
                        s.discard_restored_folder_undo();
                        if actual.changes_library() {
                            s.bump_library_revision();
                        }
                        s.reload_changed_copy(before);
                    }
                    if !saved {
                        requested.failed(s);
                    }
                }
            },
        );
    }

    fn discard_restored_folder_undo(&mut self) {
        if let Some(deleted) = &self.lib.last_deleted_folder
            && self
                .library_folders()
                .iter()
                .any(|f| f.id.eq_ignore_ascii_case(&deleted.folder.id))
        {
            self.lib.last_deleted_folder = None;
        }
    }

    pub(crate) fn apply_settings_snapshot(&mut self, mut set: LauncherSettings) {
        for pending in &self.wp4.writes {
            pending.desired.apply(&mut set);
        }
        if self.wp4.achievement_drag_start.is_some() {
            set.achievement_volume = self.settings.achievement_volume;
        }
        if self.lib.saving_sort {
            set.sort_mode = Some(self.sort.id().to_owned());
        }
        self.settings = set;
        self.discard_restored_folder_undo();
    }

    #[cfg(windows)]
    pub(crate) fn retire_settings_writes(&mut self) {
        self.lib.saving_sort = false;
        self.cancel_achievement_volume_drag();
        if self.wp4.writes.is_empty() {
            return;
        }
        for pending in self.wp4.writes.drain(..) {
            pending.confirmed.apply(&mut self.settings);
        }
        self.discard_restored_folder_undo();
        self.bump_library_revision();
    }
}
