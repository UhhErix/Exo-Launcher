use crate::state::AppState;
use serde_json::{Value, json};

pub(crate) const LAYOUTS_PREF: &str = "layouts";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LibraryLayout {
    #[default]
    Stage,
    Album,
}

impl LibraryLayout {
    pub(crate) const ALL: [Self; 2] = [Self::Stage, Self::Album];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Stage => "stage",
            Self::Album => "album",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Stage => "Stage",
            Self::Album => "Album",
        }
    }

    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::Stage => "Full-screen art with a dock of covers",
            Self::Album => "The cover beside a list of recent games",
        }
    }
}

fn chosen(s: &AppState, screen: &str) -> Option<String> {
    s.settings
        .ui_prefs
        .get(LAYOUTS_PREF)?
        .get(screen)?
        .as_str()
        .map(str::to_owned)
}

impl AppState {
    pub(crate) fn library_layout(&self) -> LibraryLayout {
        let id = chosen(self, "library");
        LibraryLayout::ALL
            .into_iter()
            .find(|layout| Some(layout.id()) == id.as_deref())
            .unwrap_or_default()
    }

    pub(crate) fn set_library_layout(&mut self, layout: LibraryLayout) {
        self.save_layout("library", layout.id());
    }

    fn save_layout(&mut self, screen: &str, id: &str) {
        let previous = self.settings.ui_prefs.get(LAYOUTS_PREF).cloned();
        let mut next = previous
            .clone()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        next[screen] = json!(id);
        if previous.as_ref() == Some(&next) {
            return;
        }
        self.save_layout_choice(next);
    }
}
