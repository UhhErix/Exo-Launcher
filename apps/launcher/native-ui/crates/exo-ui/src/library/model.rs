use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum GroupKind {
    Pinned,
    Folders,
    Continue,
    Installed,
    NotInstalled,
    Hidden,
    Results,
}

impl GroupKind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Folders => "Folders",
            Self::Continue => "Continue",
            Self::Installed => "Installed",
            Self::NotInstalled => "Not installed",
            Self::Hidden => "Hidden games",
            Self::Results => "Results",
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::Folders => "folders",
            Self::Continue => "continue",
            Self::Installed => "installed",
            Self::NotInstalled => "not-installed",
            Self::Hidden => "hidden",
            Self::Results => "results",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FolderSection {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
    pub is_new_draft: bool,
    pub game_indices: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ListModel {
    pub pinned: Vec<usize>,
    pub folders: Vec<FolderSection>,
    pub flat_groups: Vec<(GroupKind, Vec<usize>)>,
}

impl ListModel {
    pub fn total_visible_rows(&self) -> usize {
        self.pinned.len()
            + self.folders.len()
            + self
                .folders
                .iter()
                .filter(|f| !f.collapsed)
                .map(|f| f.game_indices.len())
                .sum::<usize>()
            + self
                .flat_groups
                .iter()
                .map(|(_, tiles)| tiles.len())
                .sum::<usize>()
    }

    pub fn has_any_content(&self) -> bool {
        !self.pinned.is_empty()
            || !self.folders.is_empty()
            || self.flat_groups.iter().any(|(_, t)| !t.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NavRow {
    Game(usize),
    Folder(String),
}

pub(crate) fn build_list_model(s: &AppState, snap: &crate::state::LibrarySnapshot) -> ListModel {
    if s.library_show_hidden {
        return ListModel {
            pinned: Vec::new(),
            folders: Vec::new(),
            flat_groups: if snap.visible_tiles().is_empty() {
                Vec::new()
            } else {
                vec![(GroupKind::Hidden, snap.visible_tiles().to_vec())]
            },
        };
    }

    let search_active = !s.library_search.text.trim().is_empty();
    let filtered_tiles = snap.visible_tiles();
    if search_active {
        return ListModel {
            pinned: Vec::new(),
            folders: Vec::new(),
            flat_groups: if filtered_tiles.is_empty() {
                Vec::new()
            } else {
                vec![(GroupKind::Results, filtered_tiles.to_vec())]
            },
        };
    }

    let (pins, saved_folders) = s.library_organization();
    let mut idx_by_low = HashMap::new();
    let mut sort_pos = Vec::new();
    if !pins.is_empty() || !saved_folders.is_empty() {
        idx_by_low.reserve(filtered_tiles.len());
        if !saved_folders.is_empty() {
            sort_pos.resize(s.games.len(), usize::MAX);
        }
        for (pos, &idx) in filtered_tiles.iter().enumerate() {
            let id = s.games[idx].id.as_str();
            let key = if id.bytes().any(|b| b.is_ascii_uppercase()) {
                Cow::Owned(id.to_ascii_lowercase())
            } else {
                Cow::Borrowed(id)
            };
            idx_by_low.insert(key, idx);
            if !sort_pos.is_empty() {
                sort_pos[idx] = pos;
            }
        }
    }

    let mut claimed = vec![false; s.games.len()];
    let mut pinned = Vec::with_capacity(pins.len());
    for pin_id in pins {
        if let Some(&idx) = idx_by_low.get(pin_id.to_ascii_lowercase().as_str())
            && !claimed[idx]
        {
            claimed[idx] = true;
            pinned.push(idx);
        }
    }

    if s.lib.filter.pinned {
        return ListModel {
            pinned,
            folders: Vec::new(),
            flat_groups: Vec::new(),
        };
    }

    let mut folders: Vec<FolderSection> = Vec::new();
    for f in saved_folders {
        let mut game_indices: Vec<usize> = Vec::new();
        for gid in &f.game_ids {
            if let Some(&idx) = idx_by_low.get(gid.to_ascii_lowercase().as_str())
                && !claimed[idx]
            {
                claimed[idx] = true;
                game_indices.push(idx);
            }
        }
        game_indices.sort_unstable_by_key(|&idx| sort_pos[idx]);
        folders.push(FolderSection {
            id: f.id,
            name: f.name,
            collapsed: f.collapsed,
            is_new_draft: false,
            game_indices,
        });
    }
    if let Some(ref edit) = s.lib.folder_edit
        && edit.is_new
        && !folders
            .iter()
            .any(|f| f.id.eq_ignore_ascii_case(&edit.folder_id))
    {
        folders.push(FolderSection {
            id: edit.folder_id.clone(),
            name: String::new(),
            collapsed: false,
            is_new_draft: true,
            game_indices: Vec::new(),
        });
    }

    let mut recent: Vec<usize> = filtered_tiles
        .iter()
        .copied()
        .filter(|&i| {
            let game = &s.games[i];
            !claimed[i]
                && (game.is_running
                    || active_transfer_for(s, game).is_some()
                    || (snap.installed(i)
                        && (game.last_played_utc.is_some() || snap.recent_rank[i] != usize::MAX)))
        })
        .collect();
    recent.sort_by_key(|&i| {
        let game = &s.games[i];
        (
            if game.is_running {
                0
            } else if active_transfer_for(s, game).is_some() {
                1
            } else {
                2
            },
            std::cmp::Reverse(snap.played_ms[i]),
            snap.recent_rank[i],
            std::cmp::Reverse(game.playtime_minutes),
        )
    });
    recent.truncate(CONTINUE_SHOWN);
    for &idx in &recent {
        claimed[idx] = true;
    }

    let mut installed: Vec<usize> = Vec::new();
    let mut missing: Vec<usize> = Vec::new();
    for &idx in filtered_tiles {
        if claimed[idx] {
            continue;
        }
        if snap.installed(idx) {
            installed.push(idx);
        } else {
            missing.push(idx);
        }
    }

    let mut flat_groups = Vec::with_capacity(3);
    if !recent.is_empty() {
        flat_groups.push((GroupKind::Continue, recent));
    }
    if !installed.is_empty() {
        flat_groups.push((GroupKind::Installed, installed));
    }
    if !missing.is_empty() {
        flat_groups.push((GroupKind::NotInstalled, missing));
    }

    ListModel {
        pinned,
        folders,
        flat_groups,
    }
}

pub(crate) fn visible_nav_rows(s: &AppState) -> Vec<NavRow> {
    let snap = s.library_snapshot();
    let model = build_list_model(s, &snap);
    let mut out = Vec::with_capacity(model.total_visible_rows());
    for idx in model.pinned {
        out.push(NavRow::Game(idx));
    }
    for f in model.folders {
        out.push(NavRow::Folder(f.id));
        if !f.collapsed {
            out.extend(f.game_indices.into_iter().map(NavRow::Game));
        }
    }
    for (_, tiles) in model.flat_groups {
        out.extend(tiles.into_iter().map(NavRow::Game));
    }
    out
}

#[cfg(test)]
pub(crate) fn list_ids(s: &AppState) -> Vec<String> {
    visible_nav_rows(s)
        .into_iter()
        .filter_map(|r| match r {
            NavRow::Game(i) => Some(s.games[i].id.clone()),
            NavRow::Folder(_) => None,
        })
        .collect()
}

fn active_index_in_model(s: &AppState, model: &ListModel) -> Option<usize> {
    if let Some(sel) = s.selected_game_id.as_deref()
        && let Some(idx) = s.games.iter().position(|g| g.id == sel)
    {
        return Some(idx);
    }
    if let Some((_, tiles)) = model
        .flat_groups
        .iter()
        .find(|(k, _)| *k == GroupKind::Continue)
        && let Some(&idx) = tiles.first()
    {
        return Some(idx);
    }
    if let Some(&idx) = model.pinned.first() {
        return Some(idx);
    }
    for f in &model.folders {
        if let Some(&idx) = f.game_indices.first() {
            return Some(idx);
        }
    }
    model
        .flat_groups
        .iter()
        .find_map(|(_, tiles)| tiles.first().copied())
}

pub(crate) fn default_selection_id(s: &AppState) -> Option<String> {
    let snap = s.library_snapshot();
    let model = build_list_model(s, &snap);
    active_index_in_model(s, &model).map(|i| s.games[i].id.clone())
}
