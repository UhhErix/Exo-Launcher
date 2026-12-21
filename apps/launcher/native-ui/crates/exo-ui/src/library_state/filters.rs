use crate::state::AppState;
use rune::Tx;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryFilters {
    pub installed: bool,
    pub pinned: bool,
    pub store: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryFilter {
    All,
    Installed,
    Favorites,
    Store(String),
}

impl LibraryFilter {
    pub fn id(&self) -> String {
        match self {
            Self::All => "all".into(),
            Self::Installed => "installed".into(),
            Self::Favorites => "favorites".into(),
            Self::Store(store) => format!("store-{}", store.to_lowercase().replace(' ', "-")),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::All => "All",
            Self::Installed => "Installed",
            Self::Favorites => "Pinned",
            Self::Store(store) => store,
        }
    }
}

impl From<LibraryFilter> for LibraryFilters {
    fn from(filter: LibraryFilter) -> Self {
        let mut result = Self::default();
        result.toggle(&filter);
        result
    }
}

impl LibraryFilters {
    pub fn active(&self) -> bool {
        self.installed || self.pinned || self.store.is_some()
    }

    pub fn selected(&self, option: &LibraryFilter) -> bool {
        match option {
            LibraryFilter::All => !self.active(),
            LibraryFilter::Installed => self.installed,
            LibraryFilter::Favorites => self.pinned,
            LibraryFilter::Store(store) => self.store.as_ref() == Some(store),
        }
    }

    pub fn label(&self) -> String {
        if !self.active() {
            return "All".into();
        }
        [
            self.installed.then_some("Installed"),
            self.pinned.then_some("Pinned"),
            self.store.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    pub fn toggle(&mut self, option: &LibraryFilter) {
        match option {
            LibraryFilter::All => *self = Self::default(),
            LibraryFilter::Installed => self.installed = !self.installed,
            LibraryFilter::Favorites => self.pinned = !self.pinned,
            LibraryFilter::Store(store) => {
                self.store = (!self.selected(option)).then(|| store.clone());
            }
        }
    }
}

impl AppState {
    pub fn set_library_filter(&mut self, filter: LibraryFilter) {
        self.lib.filter = filter.into();
    }

    pub(crate) fn toggle_library_filter(&mut self, option: &LibraryFilter, tx: &mut Tx) {
        self.library_show_hidden = false;
        self.lib.filter.toggle(option);
        self.reset_filtered_selection(tx);
    }

    pub(crate) fn change_library_store(&mut self, store: Option<String>, tx: &mut Tx) {
        self.lib.filter.store = store;
        self.reset_filtered_selection(tx);
    }

    pub(crate) fn show_hidden_library(&mut self, hidden: bool, tx: &mut Tx) {
        self.library_show_hidden = hidden;
        self.lib.filter = LibraryFilters::default();
        self.reset_filtered_selection(tx);
    }

    fn reset_filtered_selection(&mut self, tx: &mut Tx) {
        self.clear_picked();
        self.lib.focused_folder_id = None;
        self.lib.drag.clear();
        self.disarm_confirm();
        self.chrome.library_grid_y.set(0.0);
        self.chrome.library_list_y.set(0.0);
        tx.scroll_to_instant("library-all-games-scroll", 0.0, 0.0);
        tx.scroll_to_instant("library-list", 0.0, 0.0);
    }
}
