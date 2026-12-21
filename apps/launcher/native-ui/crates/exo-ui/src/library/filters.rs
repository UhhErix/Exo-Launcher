use super::*;
use exo_kit::{CONTROL_GAP, Chip, store_logo_mono};

fn checkable(chip: Chip, press: impl Fn(&mut AppState, &mut Tx) + Clone + 'static) -> El {
    chip.role("checkbox").on_press_tx(press.clone()).on_key(
        move |s: &mut AppState, ev: &rune::KeyEvent, tx| {
            if ev.key == Key::Enter && ev.mods == rune::Mods::default() {
                press(s, tx);
                return true;
            }
            false
        },
    )
}

fn filter_chip(s: &AppState, option: LibraryFilter) -> El {
    let selected = !s.library_show_hidden && s.lib.filter.selected(&option);
    let icon = match &option {
        LibraryFilter::Store(name) => {
            store_logo_mono(name, 16.0, if selected { PRIMARY_FG } else { FG })
        }
        _ => None,
    };
    let help = match option {
        LibraryFilter::All => "Show all games".to_owned(),
        _ => format!("Filter by {}", option.label()),
    };
    let chip = Chip::new(
        format!("library-filter-{}", option.id()),
        option.label(),
        selected,
    )
    .aria_label(help)
    .icon_opt(icon);
    checkable(chip, move |s, tx| s.toggle_library_filter(&option, tx))
}

fn store_menu(s: &AppState) -> El {
    let store = s.lib.filter.store.as_deref();
    let ink = if store.is_some() { PRIMARY_FG } else { FG };
    let label = store.unwrap_or("Store");
    let button = if store.is_some() {
        Btn::primary("library-store-filter", label)
    } else {
        Btn::plain("library-store-filter", label)
    };
    button
        .aria_label(format!(
            "Filter by store, {}",
            store.unwrap_or("all stores")
        ))
        .icon_opt(store.and_then(|name| store_logo_mono(name, 16.0, ink)))
        .trailing(icon_chevron_down(14.0, ink))
        .expanded(s.open_dropdown == Some(OpenDropdown::LibraryStore))
        .on_press(|s: &mut AppState| s.toggle_dropdown(OpenDropdown::LibraryStore))
}

pub(super) fn filter_row(s: &AppState, snap: &crate::state::LibrarySnapshot, width: f32) -> El {
    let mut chips = row()
        .key("library-filters")
        .role("group")
        .label("Filter games")
        .w_full()
        .gap(CONTROL_GAP)
        .center_y()
        .flex_wrap()
        .child(filter_chip(s, LibraryFilter::All));
    if s.library_show_hidden {
        chips = chips.child(checkable(
            Chip::new("library-filter-hidden", "Hidden", true),
            |s, tx| s.show_hidden_library(false, tx),
        ));
        return chips.children(s.lib.filter.active().then(|| {
            let chip = Chip::new("library-hidden-filter", s.lib.filter.label(), true)
                .aria_label(format!("Clear filters: {}", s.lib.filter.label()))
                .icon(icon_close(14.0, PRIMARY_FG));
            checkable(chip, |s, tx| s.show_hidden_library(true, tx))
        }));
    }
    chips = chips
        .child(filter_chip(s, LibraryFilter::Installed))
        .child(filter_chip(s, LibraryFilter::Favorites));
    let stores = &snap.stores;
    let open = s.open_dropdown == Some(OpenDropdown::LibraryStore);
    if stores.len() < 2 && s.lib.filter.store.is_none() && !open {
        return chips;
    }
    let selected_absent = s
        .lib
        .filter
        .store
        .as_deref()
        .is_some_and(|name| !stores.contains(&name));
    let show_menu = open
        || selected_absent
        || stores.len() > 4
        || width < scaled(312.0 + 152.0 * stores.len() as f32);
    if show_menu {
        chips.child(store_menu(s))
    } else {
        chips.children(
            stores
                .iter()
                .map(|&name| filter_chip(s, LibraryFilter::Store(name.into()))),
        )
    }
}
