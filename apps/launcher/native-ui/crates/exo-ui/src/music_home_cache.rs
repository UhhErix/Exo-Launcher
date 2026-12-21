//! The Music home as last shown, kept on disk so the room opens with it at once while the
//! player starts and Home refreshes (shown stale, then replaced by the live answer). One small
//! file per PC: the service it came from must match, and it is ignored after a week. Tests and
//! proofs never touch the file: an in-memory slot stands in, off unless a test turns it on, so
//! every other render stays as it was.

use exo_rpc::{PlayerCard, PlayerSection};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
use std::path::Path;

const SCHEMA: u8 = 1;
pub(crate) const FILE: &str = "music-home.json";
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_AGE_SECS: u64 = 7 * 24 * 3600;

#[derive(Debug, Clone, Default)]
pub(crate) struct Home {
    pub sections: Vec<PlayerSection>,
    pub recent: Vec<PlayerCard>,
    /// None for a visit that predates the first successful root library reply.
    pub has_library: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    schema: u8,
    service: String,
    saved_at: u64,
    sections: Vec<PlayerSection>,
    #[serde(default)]
    recent: Vec<PlayerCard>,
    #[serde(default)]
    has_library: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedRef<'a> {
    schema: u8,
    service: &'a str,
    saved_at: u64,
    sections: &'a [PlayerSection],
    recent: &'a [PlayerCard],
    has_library: Option<bool>,
}

/// The saved Home for `service` at `path`, if it is this schema, under a week old at `now`
/// (unix seconds) and has sections.
fn read_saved(path: &Path, service: &str, now: u64) -> Option<Saved> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let saved: Saved = serde_json::from_slice(&bytes).ok()?;
    let fresh = now
        .checked_sub(saved.saved_at)
        .is_some_and(|age| age <= MAX_AGE_SECS);
    (saved.schema == SCHEMA && saved.service == service && fresh && !saved.sections.is_empty())
        .then_some(saved)
}

pub(crate) fn read_at(path: &Path, service: &str, now: u64) -> Option<Home> {
    let saved = read_saved(path, service, now)?;
    Some(Home {
        sections: saved.sections,
        recent: saved.recent,
        has_library: saved.has_library,
    })
}

// A library reply can succeed while the Home refresh fails. Keep the answer without
// extending the original Home's lifetime or overwriting another service's data.
fn update_library_at(path: &Path, service: &str, now: u64, has_library: bool) {
    if let Some(saved) = read_saved(path, service, now) {
        let _ = write_at(
            path,
            service,
            saved.saved_at,
            &saved.sections,
            &saved.recent,
            Some(has_library),
        );
    }
}

/// Writes Home for `service` to `path` through a temporary file, so a reader never sees half.
pub(crate) fn write_at(
    path: &Path,
    service: &str,
    now: u64,
    sections: &[PlayerSection],
    recent: &[PlayerCard],
    has_library: Option<bool>,
) -> io::Result<()> {
    let bytes = serde_json::to_vec(&SavedRef {
        schema: SCHEMA,
        service,
        saved_at: now,
        sections,
        recent,
        has_library,
    })?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "music home too large to keep",
        ));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(not(test))]
mod store {
    use super::Home;
    use exo_rpc::{PlayerCard, PlayerSection};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    static WRITTEN: Mutex<u64> = Mutex::new(0);

    fn path() -> std::path::PathBuf {
        crate::app_data_dir().join(super::FILE)
    }

    fn now() -> u64 {
        crate::state::now_unix_secs().max(0) as u64
    }

    pub(super) fn load(service: &str) -> Option<Home> {
        super::read_at(&path(), service, now())
    }

    /// Runs `job` off the UI thread unless a later save or clear already ran.
    fn later(job: impl FnOnce() + Send + 'static) {
        let generation = NEXT.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = std::thread::Builder::new()
            .name("exo-music-home-cache".into())
            .spawn(move || {
                let Ok(mut written) = WRITTEN.lock() else {
                    return;
                };
                if *written < generation {
                    *written = generation;
                    job();
                }
            });
    }

    pub(super) fn save(
        service: &'static str,
        sections: Vec<PlayerSection>,
        recent: Vec<PlayerCard>,
        has_library: Option<bool>,
    ) {
        later(move || {
            let _ = super::write_at(&path(), service, now(), &sections, &recent, has_library);
        });
    }

    pub(crate) fn update_library(service: &'static str, has_library: bool) {
        later(move || super::update_library_at(&path(), service, now(), has_library));
    }

    pub(super) fn clear() {
        later(|| {
            let _ = std::fs::remove_file(path());
        });
    }
}

#[cfg(test)]
mod store {
    use super::Home;
    use exo_rpc::{PlayerCard, PlayerSection};
    use std::cell::{Cell, RefCell};

    thread_local! {
        pub(super) static ON: Cell<bool> = const { Cell::new(false) };
        pub(super) static SLOT: RefCell<Option<(String, Home)>> = const { RefCell::new(None) };
    }

    pub(super) fn load(service: &str) -> Option<Home> {
        if !ON.get() {
            return None;
        }
        SLOT.with_borrow(|slot| {
            slot.as_ref()
                .filter(|(saved, home)| saved == service && !home.sections.is_empty())
                .map(|(_, home)| home.clone())
        })
    }

    pub(super) fn save(
        service: &'static str,
        sections: Vec<PlayerSection>,
        recent: Vec<PlayerCard>,
        has_library: Option<bool>,
    ) {
        if ON.get() {
            SLOT.with_borrow_mut(|slot| {
                *slot = Some((
                    service.to_owned(),
                    Home {
                        sections,
                        recent,
                        has_library,
                    },
                ))
            });
        }
    }

    pub(crate) fn update_library(service: &'static str, has_library: bool) {
        SLOT.with_borrow_mut(|slot| {
            if let Some((key, home)) = slot
                && key == service
            {
                home.has_library = Some(has_library);
            }
        });
    }

    pub(super) fn clear() {
        SLOT.with_borrow_mut(|slot| *slot = None);
    }
}

pub(crate) use store::update_library;

/// The Home last shown for `service`, if one was kept.
pub(crate) fn load(service: &str) -> Option<Home> {
    store::load(service)
}

/// Keeps Home for `service` (off the UI thread; the latest call wins).
pub(crate) fn save(
    service: &'static str,
    sections: &[PlayerSection],
    recent: &[PlayerCard],
    has_library: Option<bool>,
) {
    if sections.is_empty() {
        return;
    }
    store::save(service, sections.to_vec(), recent.to_vec(), has_library);
}

/// Forgets the kept Home (signed out).
pub(crate) fn clear() {
    store::clear();
}

/// Turns the in-memory stand-in on for this test thread, holding `kept` (as if a visit before
/// had kept it).
#[cfg(test)]
pub(crate) fn keep_for_test(kept: Option<(&str, Home)>) {
    store::ON.set(true);
    store::SLOT
        .with_borrow_mut(|slot| *slot = kept.map(|(service, home)| (service.to_owned(), home)));
}

/// What the stand-in holds now.
#[cfg(test)]
pub(crate) fn kept_for_test() -> Option<(String, Home)> {
    store::SLOT.with_borrow(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str) -> PlayerCard {
        PlayerCard {
            uri: format!("am:playlists:{title}"),
            kind: "playlist".into(),
            title: title.into(),
            image: "https://example.invalid/art.jpg".into(),
            ..Default::default()
        }
    }

    fn sections() -> Vec<PlayerSection> {
        vec![PlayerSection {
            title: "Top picks for you".into(),
            items: vec![card("One"), card("Two")],
            ..Default::default()
        }]
    }

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "exo-music-home-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&d).expect("temp dir");
        d
    }

    #[test]
    fn home_round_trips_for_its_service_and_week() {
        let d = dir();
        let path = d.join(FILE);
        write_at(
            &path,
            "apple",
            1_000,
            &sections(),
            &[card("Recent")],
            Some(false),
        )
        .expect("write");
        let home = read_at(&path, "apple", 1_000 + 3600).expect("read back");
        assert_eq!(home.sections[0].items.len(), 2);
        assert_eq!(home.sections[0].items[1].title, "Two");
        assert_eq!(home.recent[0].title, "Recent");
        assert_eq!(home.has_library, Some(false));
        update_library_at(&path, "apple", 1_000 + 3600, true);
        assert_eq!(
            read_at(&path, "apple", 1_000 + 3600).unwrap().has_library,
            Some(true)
        );
        assert!(
            read_at(&path, "youtube", 1_000).is_none(),
            "another service's Home is not shown"
        );
        assert!(
            read_at(&path, "apple", 1_000 + MAX_AGE_SECS + 1).is_none(),
            "older than a week"
        );
        assert!(
            read_at(&path, "apple", 999).is_none(),
            "saved in the future (clock moved back)"
        );
        assert!(
            !std::fs::read_dir(&d)
                .expect("dir")
                .any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "tmp"))),
            "no temporary file left behind"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn older_home_without_recent_survives_beside_the_retired_music_snapshot() {
        let d = dir();
        let snapshot = d.join("rune-music-snapshot.json");
        let previous = br#"{"version":1,"services":{"apple":{"homeSections":[{"title":"Old"}],"library":[{"title":"Saved"}]}}}"#;
        std::fs::write(&snapshot, previous).unwrap();
        let path = d.join(FILE);
        std::fs::write(
            &path,
            br#"{"schema":1,"service":"apple","savedAt":1000,"sections":[{"title":"Mixes","items":[{"title":"One"}]}]}"#,
        )
        .unwrap();
        let home = read_at(&path, "apple", 1_010).expect("earlier Home");
        assert!(home.recent.is_empty());
        assert_eq!(home.sections[0].items[0].title, "One");
        write_at(&path, "apple", 1_010, &home.sections, &[card("Two")], None).unwrap();
        let next = read_at(&path, "apple", 1_020).unwrap();
        assert_eq!(next.sections[0].title, "Mixes");
        assert_eq!(next.recent[0].title, "Two");
        assert_eq!(std::fs::read(snapshot).unwrap(), previous);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn unreadable_or_foreign_files_are_ignored() {
        let d = dir();
        let path = d.join(FILE);
        assert!(read_at(&path, "apple", 0).is_none(), "missing file");
        std::fs::write(&path, b"{ not json").expect("write");
        assert!(read_at(&path, "apple", 0).is_none(), "corrupt file");
        std::fs::write(
            &path,
            br#"{"schema":9,"service":"apple","savedAt":0,"sections":[{"title":"A","items":[]}]}"#,
        )
        .expect("write");
        assert!(read_at(&path, "apple", 0).is_none(), "another schema");
        std::fs::write(
            &path,
            br#"{"schema":1,"service":"apple","savedAt":0,"sections":[]}"#,
        )
        .expect("write");
        assert!(read_at(&path, "apple", 0).is_none(), "nothing to show");
        let huge = vec![b' '; (MAX_BYTES + 10) as usize];
        std::fs::write(&path, huge).expect("write");
        assert!(read_at(&path, "apple", 0).is_none(), "too large");
        let _ = std::fs::remove_dir_all(&d);
    }
}
