use crate::image_cache::{CacheRoom, bucket_dim};
use crate::media_state::{MusicNav, MusicPanel, MusicRoomState, MusicService};
use crate::shell;
use crate::state::{AppState, Room};
use exo_kit::proof::{Proof, out_dir, settle};
use exo_rpc::{
    LyricsLine, MusicPlayback, PlayerAlbumRef, PlayerArtist, PlayerCard, PlayerDevice,
    PlayerHeader, PlayerLink, PlayerOption, PlayerSection, PlayerTrack, PlayerViewData,
    SpotifyAudio, SpotifyEq, SpotifyEqFilter, remote_art,
};
use rune::{ImageCache, Runtime};

const SIZES: [(u32, u32); 3] = [(1280, 800), (1920, 1080), (2560, 1440)];

const ART: [u32; 14] = [
    275_850, 1_245_620, 292_030, 1_091_500, 2_215_430, 105_600, 1_174_180, 814_380, 252_950,
    1_593_500, 2_358_720, 264_710, 1_284_820, 570,
];

const WHITE_ART: usize = 90;
const BLACK_ART: usize = 91;

pub(crate) fn art_url(i: usize) -> String {
    format!("https://i.scdn.co/image/stage-proof-{i}")
}

fn art_side(seed: usize) -> u32 {
    if seed == 0 { 640 } else { 320 }
}

fn synthetic_square(seed: usize) -> Vec<u8> {
    let side = art_side(seed);
    let base = [
        [150, 66, 40],
        [38, 94, 128],
        [104, 40, 112],
        [40, 112, 72],
        [150, 118, 40],
        [60, 60, 66],
    ][seed % 6];
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        let ty = y as f32 / side as f32;
        for x in 0..side {
            let tx = x as f32 / side as f32;
            let glow = (1.0 - ((tx - 0.62).powi(2) + (ty - 0.3).powi(2)).sqrt() * 1.7).max(0.0);
            let band = ((tx * 7.0 + ty * 4.0 + seed as f32).sin() * 0.5 + 0.5) * 30.0;
            for c in base {
                rgba.push((c as f32 * (1.2 - ty) + glow * 130.0 + band).min(255.0) as u8);
            }
            rgba.push(255);
        }
    }
    rgba
}

fn square_art(seed: usize) -> Vec<u8> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, Vec<u8>>>> =
        std::sync::OnceLock::new();
    let map = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Some(hit) = map.lock().unwrap().get(&seed) {
        return hit.clone();
    }
    let rgba = if seed == WHITE_ART || seed == BLACK_ART {
        let v = if seed == WHITE_ART { 255 } else { 0 };
        let mut rgba = Vec::with_capacity(320 * 320 * 4);
        for _ in 0..320 * 320 {
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
        rgba
    } else {
        let appid = ART[seed % ART.len()];
        std::env::var_os("LOCALAPPDATA")
            .map(|root| {
                std::path::PathBuf::from(root)
                    .join("ExoLauncher")
                    .join("covers")
                    .join(format!("{appid}_2x.jpg"))
            })
            .and_then(|path| image::open(path).ok())
            .map(|art| {
                let side = art.width().min(art.height());
                art.crop_imm(0, (art.height() - side) / 5, side, side)
                    .resize_exact(
                        art_side(seed),
                        art_side(seed),
                        image::imageops::FilterType::Triangle,
                    )
                    .to_rgba8()
                    .into_raw()
            })
            .unwrap_or_else(|| synthetic_square(seed))
    };
    map.lock().unwrap().insert(seed, rgba.clone());
    rgba
}

pub(crate) fn with_art(s: &mut AppState) {
    type SeedImages = (ImageCache, Vec<(usize, rune::Image)>);
    thread_local! {
        static SEED_IMAGES: std::cell::RefCell<Option<SeedImages>> =
            const { std::cell::RefCell::new(None) };
    }
    let seeded: Vec<(usize, rune::Image)> = SEED_IMAGES.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let cache = ImageCache::new(std::sync::Arc::new(|| {}));
            let mut list = Vec::with_capacity(ART.len() + 2);
            for i in (0..ART.len()).chain([WHITE_ART, BLACK_ART]) {
                let image = cache.rgba(art_side(i), art_side(i), square_art(i));
                let _ = image.wait();
                list.push((i, image));
            }
            *slot = Some((cache, list));
        }
        slot.as_ref().unwrap().1.clone()
    });
    for (i, image) in seeded {
        let key = remote_art::canonical_cache_key(&art_url(i));
        for request in [48.0_f32, 100.0, 180.0, 256.0, 360.0, 480.0, 640.0, 1024.0] {
            let dim = bucket_dim(request);
            s.images.borrow_mut().insert(
                format!("rem:{key}@{dim:.0}"),
                Some(image.clone()),
                CacheRoom::Global,
                dim,
                1.0,
            );
        }
        if i == 2 {
            for request in [1920.0_f32, 2560.0, 3840.0] {
                let dim = bucket_dim(request);
                s.images.borrow_mut().insert(
                    format!("rem:{key}@{dim:.0}"),
                    Some(image.clone()),
                    CacheRoom::Global,
                    dim,
                    1.0,
                );
            }
        }
    }
    s.image_cache = Some(ImageCache::new(std::sync::Arc::new(|| {})));
}

fn card(kind: &str, id: &str, title: &str, sub: &str, art: usize) -> PlayerCard {
    PlayerCard {
        uri: format!("spotify:{kind}:{id}"),
        kind: kind.into(),
        title: title.into(),
        subtitle: sub.into(),
        image: art_url(art),
        ..Default::default()
    }
}

fn artist_ref() -> PlayerArtist {
    PlayerArtist {
        uri: "spotify:artist:ember".into(),
        name: "Ember Foundry".into(),
    }
}

const TITLES: [&str; 18] = [
    "Dawn at the Crossroads",
    "The Unseen Ones",
    "Moonlit Erebus",
    "Silver Path",
    "Oceanus Below",
    "Fields of Mourning",
    "A Lesson from the Witch",
    "Ephyra at Dusk",
    "Tide over Thessaly",
    "The Long Climb",
    "Summit",
    "Night's Promise",
    "Shadow Over the Mountain",
    "Last Light in Tartarus",
    "Our Lady of the Moon",
    "Flame of the Forge",
    "Iron and Ash",
    "Return to the Crossroads",
];

fn tracks(album_art: Option<usize>, count: usize) -> Vec<PlayerTrack> {
    (0..count)
        .map(|i| PlayerTrack {
            uri: format!("spotify:track:{i}"),
            uid: format!("uid-{i}"),
            title: TITLES[i % TITLES.len()].into(),
            artists: if i == 6 {
                vec![
                    artist_ref(),
                    PlayerArtist {
                        uri: "spotify:artist:vale".into(),
                        name: "Rosa Vale".into(),
                    },
                ]
            } else {
                vec![artist_ref()]
            },
            album: Some(PlayerAlbumRef {
                uri: "spotify:album:under".into(),
                name: "Underworld Sessions".into(),
            }),
            image: art_url(album_art.unwrap_or(i % ART.len())),
            duration_ms: 192_000.0 + ((i * 37) % 130) as f64 * 1000.0,
            playable: i != 12,
            explicit: i == 9,
            liked: Some(i == 3),
            date: album_art
                .is_none()
                .then(|| format!("May {}, 2025", 10 + (i % 18))),
            ..Default::default()
        })
        .collect()
}

fn lyrics() -> Vec<LyricsLine> {
    [
        "Walk the silver path with me",
        "Where the river turns to glass",
        "Every lantern that we passed",
        "Kept a little of the night",
        "Hold the line until the morning",
        "Count the stars we could not name",
        "Nothing here will stay the same",
        "But the road still knows our feet",
        "Walk the silver path with me",
        "Home is somewhere past the ridge",
    ]
    .iter()
    .enumerate()
    .map(|(i, t)| LyricsLine {
        start: 76_000.0 + i as f64 * 8_000.0,
        text: (*t).into(),
        words: vec![],
        agent: None,
    })
    .collect()
}

pub(crate) fn base() -> AppState {
    let mut s = AppState::default();
    with_art(&mut s);
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_can_shuffle = true;
    s.media.music_can_repeat = true;
    s.media.music_shuffle = true;
    s.media.music_liked = true;
    s.media.music_volume = 0.64;
    s.media.music_volume_known = true;
    s.media.music_track_uri = "spotify:track:3".into();
    s.media.music_player_title = Some("Silver Path".into());
    s.media.music_player_image = Some(art_url(0));
    s.media.music_player_artists = vec![artist_ref()];
    s.media.playback = Some(MusicPlayback {
        title: "Silver Path".into(),
        artist: "Ember Foundry".into(),
        album: "Underworld Sessions".into(),
        artwork_url: Some(art_url(0)),
        status: "playing".into(),
        position_ms: Some(102_000),
        duration_ms: Some(238_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        can_prev: true,
        can_next: true,
        ..Default::default()
    });
    s.media.music_recent = vec![
        card("album", "under", "Underworld Sessions", "Ember Foundry", 0),
        card("album", "silk", "Needle and Thread", "Moth Parade", 1),
        card("album", "ring", "The Golden Tree", "North Choir", 2),
        card("album", "neon", "Night City Radio", "Chrome Signal", 3),
        card("album", "ghost", "Autumn Wind", "Sakai Ensemble", 4),
        card("album", "wild", "Open Roads", "Skellige Strings", 5),
        card("album", "stray", "Dead City", "Paper Lantern", 6),
        card("album", "gate", "Camp Songs", "The Moonrise Few", 7),
        card("album", "west", "Dust and Mercy", "Hollow Pines", 8),
        card("album", "ctrl", "Oldest House", "Quiet Bureau", 9),
    ];
    s.media.music_home_sections = vec![
        PlayerSection {
            title: "Made for you".into(),
            more: Some(PlayerLink {
                uri: "spotify:page:mixes".into(),
                kind: "browse".into(),
            }),
            items: [
                ("Boss fights", "Heavy drums and brass"),
                ("Night drive", "Synth and slow tempo"),
                ("Deep focus", "No vocals"),
                ("Quiet hours", "Calm, for late nights"),
                ("Daily mix 1", "From what you play"),
                ("Daily mix 2", "Fantasy and strings"),
                ("New for you", "New every Monday"),
                ("Warm up", "Fast, for ranked"),
                ("Open roads", "Folk and wide skies"),
                ("Rewind", "Your most played"),
            ]
            .iter()
            .enumerate()
            .map(|(i, (t, sub))| card("playlist", &format!("mix{i}"), t, sub, (i + 10) % ART.len()))
            .collect(),
        },
        PlayerSection {
            title: "New releases".into(),
            more: None,
            items: (0..8)
                .map(|i| {
                    card(
                        "album",
                        &format!("new{i}"),
                        TITLES[(i + 5) % TITLES.len()],
                        "Various artists",
                        (i + 6) % ART.len(),
                    )
                })
                .collect(),
        },
    ];
    let mut liked = card("collection", "liked", "Liked songs", "412 songs", 0);
    liked.image.clear();
    let mut grind = card(
        "playlist",
        "grind",
        "Ranked grind",
        "64 songs · 3 hr 10 min",
        11,
    );
    grind.pinned = true;
    grind.owned = true;
    let mut folder = card("folder", "folder1", "Soundtracks", "6 playlists", 0);
    folder.image.clear();
    let mut empty_art = card(
        "playlist",
        "late",
        "Late night",
        "51 songs · 2 hr 44 min",
        0,
    );
    empty_art.image.clear();
    s.media.music_library = vec![
        liked,
        grind,
        folder,
        card("playlist", "coop", "Sunday co-op", "38 songs · shared", 7),
        empty_art,
        card(
            "playlist",
            "boss",
            "Boss themes",
            "27 songs · 1 hr 32 min",
            2,
        ),
        card("album", "under", "Underworld Sessions", "Ember Foundry", 0),
        card("artist", "ember", "Ember Foundry", "", 12),
        card(
            "playlist",
            "explore",
            "Exploration",
            "88 songs · 5 hr 2 min",
            4,
        ),
        card("playlist", "focus", "Study hall", "40 songs", 9),
    ];
    s.media.music_library_loaded = true;
    s.media.music_library_filters = [
        ("playlists", "Playlists"),
        ("albums", "Albums"),
        ("artists", "Artists"),
        ("podcasts", "Podcasts"),
    ]
    .iter()
    .map(|(id, name)| PlayerOption {
        id: (*id).into(),
        name: (*name).into(),
        detail: None,
    })
    .collect();
    s.media.music_library_top_filters = s.media.music_library_filters.clone();
    s.media.music_library_sorts = vec![PlayerOption {
        id: "recent".into(),
        name: "Recents".into(),
        detail: None,
    }];
    s.media.music_library_sort = "recent".into();
    s.media.music_lyrics_synced = true;
    s.media.music_lyrics_lines = lyrics();
    s.media.music_lyrics_uri = "spotify:track:3".into();
    s.media.sync_live_music_progress();
    s
}

pub(crate) fn album_state(art: usize) -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Collection {
        uri: "spotify:album:under".into(),
        kind: "album".into(),
        title: "Underworld Sessions".into(),
        edit: false,
    };
    s.media.music_history = vec![MusicNav::Home];
    s.media.music_player_image = Some(art_url(art));
    if let Some(pb) = s.media.playback.as_mut() {
        pb.artwork_url = Some(art_url(art));
    }
    s.media.music_page_data = Some(PlayerViewData {
        header: Some(PlayerHeader {
            uri: "spotify:album:under".into(),
            title: "Underworld Sessions".into(),
            subtitle: "Ember Foundry · 2025".into(),
            image: art_url(art),
            artists: vec![artist_ref()],
            saved: Some(true),
            date: Some("2025".into()),
            label: Some("Foundry Records".into()),
            duration_ms: Some(4_100_000.0),
            ..Default::default()
        }),
        tracks: tracks(Some(art), 18),
        total: Some(18),
        albums: (0..6)
            .map(|i| {
                card(
                    "album",
                    &format!("more{i}"),
                    TITLES[(i + 8) % TITLES.len()],
                    "2023",
                    i + 1,
                )
            })
            .collect(),
        ..Default::default()
    });
    s
}

#[test]
fn album_without_history_returns_home() {
    let mut state = album_state(0);
    state.media.music_history.clear();
    let mut rt = runtime(state, (1920, 1080), 1.0);
    rt.click("music-back-btn");
    settle(&mut rt);
    assert!(matches!(rt.state.media.music_nav, MusicNav::Home));
}

pub(crate) fn playlist_state() -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Collection {
        uri: "spotify:playlist:grind".into(),
        kind: "playlist".into(),
        title: "Ranked grind".into(),
        edit: false,
    };
    s.media.music_history = vec![MusicNav::Home];
    s.media.music_page_data = Some(PlayerViewData {
        header: Some(PlayerHeader {
            uri: "spotify:playlist:grind".into(),
            title: "Ranked grind".into(),
            subtitle: "64 songs · 3 hr 10 min".into(),
            description: Some("Fast songs for the long sessions, picked by hand.".into()),
            image: art_url(11),
            editable: Some(true),
            owned: Some(true),
            public: Some(false),
            ..Default::default()
        }),
        tracks: tracks(None, 18),
        total: Some(18),
        ..Default::default()
    });
    s
}

pub(crate) fn artist_state() -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Collection {
        uri: "spotify:artist:ember".into(),
        kind: "artist".into(),
        title: "Ember Foundry".into(),
        edit: false,
    };
    s.media.music_history = vec![MusicNav::Home];
    s.media.music_page_data = Some(PlayerViewData {
        header: Some(PlayerHeader {
            uri: "spotify:artist:ember".into(),
            title: "Ember Foundry".into(),
            subtitle: "1,284,000 monthly listeners".into(),
            image: art_url(12),
            banner: Some(art_url(2)),
            saved: Some(false),
            ..Default::default()
        }),
        tracks: tracks(None, 5),
        total: Some(5),
        more: None,
        albums: (0..6)
            .map(|i| {
                card(
                    "album",
                    &format!("al{i}"),
                    TITLES[(i + 2) % TITLES.len()],
                    "Album",
                    i + 2,
                )
            })
            .collect(),
        singles: (0..6)
            .map(|i| {
                card(
                    "album",
                    &format!("sg{i}"),
                    TITLES[(i + 9) % TITLES.len()],
                    "Single",
                    i + 7,
                )
            })
            .collect(),
        related: (0..6)
            .map(|i| {
                card(
                    "artist",
                    &format!("rel{i}"),
                    [
                        "North Choir",
                        "Moth Parade",
                        "Chrome Signal",
                        "Hollow Pines",
                        "Paper Lantern",
                        "Quiet Bureau",
                    ][i],
                    "",
                    i + 4,
                )
            })
            .collect(),
        ..Default::default()
    });
    s
}

fn search_state() -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Search;
    s.media.music_history = vec![MusicNav::Home];
    s.media.music_search_edit = rune::TextEdit::new("silver");
    s.media.music_page_data = Some(PlayerViewData {
        top: vec![card("artist", "ember", "Ember Foundry", "", 12)],
        tracks: tracks(None, 8),
        albums: (0..6)
            .map(|i| {
                card(
                    "album",
                    &format!("s{i}"),
                    TITLES[i + 1],
                    "Ember Foundry",
                    i + 1,
                )
            })
            .collect(),
        artists: (0..5)
            .map(|i| {
                card(
                    "artist",
                    &format!("sa{i}"),
                    [
                        "North Choir",
                        "Moth Parade",
                        "Chrome Signal",
                        "Hollow Pines",
                        "Paper Lantern",
                    ][i],
                    "",
                    i + 5,
                )
            })
            .collect(),
        playlists: (0..6)
            .map(|i| {
                card(
                    "playlist",
                    &format!("sp{i}"),
                    TITLES[i + 7],
                    "By Exo",
                    i + 3,
                )
            })
            .collect(),
        ..Default::default()
    });
    s
}

pub(crate) fn songs_state() -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Songs;
    s.media.music_songs_loaded = true;
    s.media.music_songs_liked = true;
    s.media.music_songs_tracks = tracks(None, 18);
    s.media.music_songs_total = 412;
    s.media.music_songs_sorts = vec![PlayerOption {
        id: "added".into(),
        name: "Date added".into(),
        detail: None,
    }];
    s.media.music_songs_sort = "added".into();
    s
}

fn library_state() -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Library;
    s.media.music_library_filter.clear();
    s
}

pub(crate) fn library_albums() -> AppState {
    let mut s = base();
    s.media.music_nav = MusicNav::Library;
    s.media.music_library_filter = "albums".into();
    s.media.music_library = (0..23)
        .map(|i| {
            card(
                "album",
                &format!("lib{i}"),
                TITLES[i % TITLES.len()],
                "Ember Foundry",
                i % ART.len(),
            )
        })
        .collect();
    s
}

fn queue_state() -> AppState {
    let mut s = album_state(0);
    s.media.music_panel = Some(MusicPanel::Queue);
    let all = tracks(None, 9);
    s.media.music_queue_data = Some(PlayerViewData {
        current: Some(all[3].clone()),
        queued: all[4..7].to_vec(),
        next: all[7..9].to_vec(),
        ..Default::default()
    });
    s
}

fn panel_state(panel: MusicPanel) -> AppState {
    let mut s = base();
    s.media.music_panel = Some(panel);
    s.media.music_devices_loaded = true;
    s.media.music_devices = vec![
        PlayerDevice {
            id: "this".into(),
            name: "This PC".into(),
            r#type: "computer".into(),
            active: true,
            local: true,
        },
        PlayerDevice {
            id: "kitchen".into(),
            name: "Kitchen speaker".into(),
            r#type: "speaker".into(),
            active: false,
            local: false,
        },
        PlayerDevice {
            id: "tv".into(),
            name: "Living room TV".into(),
            r#type: "cast_video".into(),
            active: false,
            local: false,
        },
    ];
    s.media.music_sound_spotify = Some(SpotifyAudio {
        quality: Some(4),
        lossless: true,
        crossfade: true,
        crossfade_ms: 6000,
        gapless: true,
        auto_mix: false,
        normalize: true,
        mono: false,
        exclusive: Some(false),
        smart_shuffle: Some(true),
        equalizer: SpotifyEq {
            supported: true,
            enabled: Some(true),
            filters: Some(
                [
                    (60.0, 4.0),
                    (150.0, 2.0),
                    (400.0, 0.0),
                    (1000.0, -2.0),
                    (2400.0, 1.0),
                    (15000.0, 5.0),
                ]
                .iter()
                .enumerate()
                .map(|(i, (f, g))| SpotifyEqFilter {
                    key: format!("b{i}"),
                    frequency: *f,
                    gain: *g,
                })
                .collect(),
            ),
        },
    });
    s
}

pub(crate) fn now_playing_state(with_lyrics: bool) -> AppState {
    let mut s = base();
    s.media.music_immersion = true;
    s.media.music_queue_data = queue_state().media.music_queue_data.clone();
    if !with_lyrics {
        s.media.music_lyrics_lines.clear();
    }
    s.media.sync_live_music_progress();
    s
}

fn up_next_state() -> AppState {
    let mut s = now_playing_state(true);
    s.media.music_immersion_drawer = Some(MusicPanel::Queue);
    s
}

fn mini_state(art: usize) -> AppState {
    let mut s = base();
    let demo = AppState::with_demo_games();
    s.games = demo.games.clone();
    s.room = Room::Library;
    s.library_all_games = true;
    s.media.music_player_image = Some(art_url(art));
    if let Some(pb) = s.media.playback.as_mut() {
        pb.artwork_url = Some(art_url(art));
    }
    s
}

fn toggles_on() -> AppState {
    let mut s = queue_state();
    s.media.music_repeat = 1;
    s.media.music_can_repeat = true;
    s.media.music_muted = true;
    s
}

fn mini_muted() -> AppState {
    let mut s = mini_state(0);
    s.media.music_muted = true;
    s
}

fn signed_out() -> AppState {
    let mut s = base();
    s.media.music_room_state = MusicRoomState::SignedOut;
    s.media.playback = None;
    s.media.music_track_uri.clear();
    s
}

fn blank() -> AppState {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.playback = None;
    s.media.music_track_uri.clear();
    s.media.music_player_title = None;
    s.media.music_recent.clear();
    s.media.music_home_sections.clear();
    s.media.music_library.clear();
    s.media.music_songs_tracks.clear();
    s.media.music_queue_history.clear();
    s
}

fn loading() -> AppState {
    let mut s = blank();
    s.media.music_room_state = MusicRoomState::Loading;
    s
}

fn empty() -> AppState {
    let mut s = blank();
    s.media.music_service = MusicService::YouTube;
    s.media.music_room_state = MusicRoomState::Running;
    s
}

fn error() -> AppState {
    let mut s = blank();
    s.room = Room::Music;
    s.media.music_service = MusicService::Apple;
    s.media.music_room_state = MusicRoomState::Error("Apple Music stopped. Open it again.".into());
    s
}

fn apple_home() -> AppState {
    let mut s = base();
    s.media.music_service = MusicService::Apple;
    s
}

fn kept_apple_home() -> AppState {
    let mut s = apple_home();
    s.media.music_home_cached = true;
    s.media.music_room_state = MusicRoomState::Loading;
    s.media.music_library_loaded = false;
    s.media.music_library.clear();
    s.media.playback = None;
    s
}

#[test]
fn an_empty_first_library_replaces_loading_without_moving_visible_recommendations() {
    for reduced in [false, true] {
        let mut s = kept_apple_home();
        s.room = Room::Library;
        s.settings.reduce_motion = reduced;
        s.media.music_home_cached = false;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_library_inflight = Some("library".into());
        let mut rt = runtime(s, (1280, 720), 1.0);
        rt.try_click("nav-music").unwrap();
        settle(&mut rt);
        let waiting = "music-home-library-wait-shelf-1";
        let y = rt.presented(waiting).unwrap().0[1];
        rt.update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0.0, y - 80.0));
        settle(&mut rt);
        let before = rt.presented("music-card-0-0").unwrap().0;
        assert!(
            (0.0..650.0).contains(&before[1]),
            "recommendation in view: {before:?}"
        );
        rt.update(|s, _| {
            s.media.music_library_loaded = true;
            s.media.music_library_inflight = None;
        });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.presented("music-card-0-0").unwrap().0, before);
        }
        assert!(rt.presented(waiting).is_none());
        assert!(rt.a11y_json().contains("Nothing in your library yet"));
        rt.try_click("music-home-find-music").unwrap();
        settle(&mut rt);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("music-search-input") && e.focused)
        );
        rt.try_click("nav-library").unwrap();
        settle(&mut rt);
        rt.try_click("nav-music").unwrap();
        settle(&mut rt);
        assert!(rt.presented(waiting).is_none());
        assert!(rt.presented("music-home-library-empty").is_none());
    }
}

#[test]
fn motion_kept_home_holds_the_next_shelf_until_playlists_arrive() {
    for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let mut state = kept_apple_home();
        state.room = Room::Library;
        let mut rt = runtime(state, size, 1.0);
        rt.try_click("nav-music").expect("open Music");
        settle(&mut rt);
        let shelf = |rt: &Runtime<AppState>| rt.presented("music-card-0-0").unwrap().0;
        let first = shelf(&rt);
        let waiting = "music-home-library-wait-shelf-1";
        let placeholder = rt.presented(waiting).unwrap().0;
        rt.update(|s, _| {
            s.media.music_home_cached = false;
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_library_inflight = Some("library".into());
        });
        settle(&mut rt);
        assert_eq!(shelf(&rt), first);
        rt.update(|s, _| {
            s.media.music_library_inflight = None;
            s.media.music_library_loaded = true;
            s.media.music_library = vec![card("playlist", "mix", "My mix", "12 songs", 0)];
        });
        settle(&mut rt);
        assert!(rt.a11y_json().contains("Your playlists"));
        assert_eq!(shelf(&rt), first, "{size:?}: playlist arrival moved Home");
        assert_eq!(rt.presented("music-home-library").unwrap().0, placeholder);
        assert!(rt.presented(waiting).is_none());
        assert!(rt.presented("music-home-list-0").is_some());
        rt.update(|s, _| {
            s.media.music_library.clear();
            s.media.music_library_loaded = false;
            s.media.music_library_inflight = Some("library".into());
        });
        settle(&mut rt);
        assert!(rt.presented(waiting).is_some());
        rt.update(|s, _| {
            s.media.music_library_loaded = true;
            s.media.music_library_inflight = None;
        });
        settle(&mut rt);
        assert!(rt.presented(waiting).is_none());
    }
}

fn home_partial_error() -> AppState {
    let mut s = apple_home();
    s.media.music_home_sections.clear();
    s.media.music_home_loading = false;
    s.media.music_home_error = Some("Couldn’t load Apple Music Home.".into());
    s
}

fn dock_more_open() -> AppState {
    let mut s = apple_home();
    s.media.music_menu = Some(crate::media_state::MusicMenu::MorePanels);
    s
}

fn lyrics_apple() -> AppState {
    let mut s = now_playing_state(true);
    s.media.music_service = MusicService::Apple;
    s
}

fn apple_lyrics_missing(panel: bool) -> AppState {
    let mut s = if panel {
        panel_state(MusicPanel::NowPlaying)
    } else {
        now_playing_state(false)
    };
    s.media.music_service = MusicService::Apple;
    s.media.music_track_uri = "am:songs:123".into();
    s.media.music_lyrics_uri = s.media.music_track_uri.clone();
    s.media.music_lyrics_loading = false;
    s.media.music_lyrics_lines.clear();
    s
}

fn idle_player() -> AppState {
    let mut s = blank();
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_service = MusicService::Apple;
    s.media.music_immersion = true;
    s
}

fn fullscreen_idle() -> AppState {
    let mut s = idle_player();
    s.media.music_fullscreen = true;
    s
}

#[test]
fn idle_player_distinguishes_no_track_from_unavailable_lyrics() {
    for state in [idle_player(), fullscreen_idle()] {
        let rt = runtime(state, (1280, 720), 1.0);
        let words: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(words.iter().any(|w| w == "Nothing playing"));
        assert!(words.iter().any(|w| w == "Play a song to see lyrics."));
        assert!(!words.iter().any(|w| w.contains("for this song")));
    }
    let missing = runtime(apple_lyrics_missing(false), (1280, 720), 1.0);
    assert!(
        missing
            .elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some("Lyrics aren’t available for this song."))
    );
}

#[test]
fn compact_player_keeps_lyrics_and_queue_clear_of_transport() {
    for size in [(640, 400), (900, 400), (1024, 460), (860, 540)] {
        for state in [
            idle_player(),
            fullscreen_idle(),
            apple_lyrics_missing(false),
            now_playing_state(true),
            up_next_state(),
        ] {
            let rt = runtime(state, size, 1.0);
            let rect = |key| {
                rt.presented(key)
                    .unwrap_or_else(|| panic!("missing {key} at {size:?}"))
                    .0
            };
            let dock = rect("music-immersion-dock");
            if rt.state.media.music_immersion_drawer == Some(MusicPanel::Queue) {
                let list = rect("music-immersion-drawer-scroll");
                let track = rect("music-q-item-0");
                assert!(
                    track[1] >= list[1] && track[1] + track[3] <= list[1] + list[3] + 0.5,
                    "first queued track needs scrolling at {size:?}: {track:?} in {list:?}"
                );
                assert!(
                    rt.presented("music-q-cur").is_none(),
                    "current track already visible"
                );
                assert!(rt.presented("music-q-clear").is_some());
            }
            for key in [
                "music-immersion-meta",
                "music-immersion-side",
                "music-lyrics-empty",
            ] {
                if key == "music-lyrics-empty" && !rt.state.media.music_lyrics_lines.is_empty() {
                    continue;
                }
                let r = rect(key);
                assert!(
                    r[3] > 0.0 && r[1] + r[3] <= dock[1],
                    "{key} overlaps transport at {size:?}: {r:?}, dock {dock:?}"
                );
            }
        }
    }
}

fn immersion_devices() -> AppState {
    let mut s = panel_state(MusicPanel::Devices);
    s.media.music_panel = None;
    s.media.music_immersion = true;
    s.media.music_immersion_drawer = Some(MusicPanel::Devices);
    s
}

#[test]
fn device_picker_stays_above_transport_with_header_and_a_full_row_visible() {
    for size in [(640, 400), (860, 540), (1280, 720)] {
        let mut rt = runtime(immersion_devices(), size, 1.0);
        let rect = |key| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("missing {key} at {size:?}"))
                .0
        };
        let drawer = rect("music-immersion-drawer");
        let scroller = rect("music-immersion-drawer-scroll");
        let dock = rect("music-immersion-dock");
        assert!(
            drawer[1] >= exo_kit::TOP_BAR_ROOM_INSET && drawer[1] + drawer[3] <= dock[1],
            "cropped device picker at {size:?}: {drawer:?}, dock {dock:?}"
        );
        assert!(
            scroller[3] >= crate::music::ROW_H,
            "cropped outputs: {scroller:?}"
        );
        let first = rect("music-device-0");
        assert!(
            first[0] >= scroller[0] && first[0] + first[2] <= scroller[0] + scroller[2] + 0.5,
            "output row clipped at the scroll edges: {first:?} inside {scroller:?}"
        );
        rt.try_click("music-immersion-drawer-close").unwrap();
        settle(&mut rt);
        assert!(rt.presented("music-immersion-drawer").is_none());
    }
}

#[test]
fn switching_player_tabs_commits_the_new_content_on_the_input_frame() {
    for size in [(640, 400), (1280, 720)] {
        for keyboard in [true, false] {
            let mut rt = runtime(now_playing_state(true), size, 1.0);
            rt.on_key = Some(crate::on_key);
            rt.check_live_only(false);
            for (key, tab, target) in [
                ('q', "music-immersion-tab-queue", "music-q-item-0"),
                ('l', "music-immersion-tab-lyrics", "music-immersion-lyrics"),
            ] {
                if keyboard {
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Text(key.to_string()),
                        mods: Default::default(),
                    });
                } else {
                    rt.try_click(tab).unwrap();
                }
                rt.frame(1.0 / 60.0);
                let first = rt
                    .presented(target)
                    .unwrap_or_else(|| panic!("stale {tab} at {size:?}, keyboard={keyboard}"))
                    .0;
                settle(&mut rt);
                let last = rt.presented(target).unwrap().0;
                assert!(
                    first.iter().zip(last).all(|(a, b)| (a - b).abs() < 1.0),
                    "{target} slid across the old view at {size:?}, keyboard={keyboard}: {first:?} -> {last:?}"
                );
            }
        }
    }
}

#[test]
fn dock_lyrics_opens_the_player_and_returns_focus_to_its_trigger() {
    let mut rt = runtime(base(), (1920, 1080), 1.0);
    rt.on_key = Some(crate::on_key);
    rt.try_click("music-dock-lyrics").unwrap();
    settle(&mut rt);
    assert!(rt.presented("music-immersion-lyrics").is_some());
    assert_eq!(rt.presented_focus_key(), Some("music-immersion-close"));
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    settle(&mut rt);
    assert!(!rt.state.media.music_immersion);
    assert_eq!(rt.presented_focus_key(), Some("music-dock-lyrics"));
}

#[test]
fn focused_player_tabs_keep_shortcuts_and_arrow_navigation() {
    for (size, state) in [
        ((640, 400), idle_player()),
        ((1280, 720), now_playing_state(true)),
    ] {
        let mut rt = runtime(state, size, 1.0);
        rt.on_key = Some(crate::on_key);
        rt.try_click("music-immersion-tab-queue").unwrap();
        settle(&mut rt);
        assert_eq!(
            rt.state.media.music_immersion_drawer,
            Some(MusicPanel::Queue)
        );
        for (key, queue) in [
            (rune::Key::Text("q".into()), false),
            (rune::Key::Text("q".into()), true),
            (rune::Key::Left, false),
            (rune::Key::Right, true),
        ] {
            rt.key(rune::KeyEvent {
                key,
                mods: Default::default(),
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.presented("music-immersion-drawer").is_some(),
                queue,
                "wrong column after switching from a focused tab at {size:?}"
            );
            let tab = if queue { "queue" } else { "lyrics" };
            let expected = format!("music-immersion-tab-{tab}");
            assert_eq!(rt.presented_focus_key(), Some(expected.as_str()));
        }
        let mods = rune::Mods::default();
        rt.physical_key_input(
            rune::PhysicalInput::Key {
                key: rune::PhysicalKeyCode::KeyQ,
                mods,
                pressed: true,
                repeat: true,
                text: None,
                consumed_mods: Default::default(),
            },
            rune::KeyEvent {
                key: rune::Key::Text("q".into()),
                mods,
            },
            Some('q'),
        );
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("music-immersion-drawer").is_some());
    }
}

fn fullscreen_lyrics() -> AppState {
    let mut s = now_playing_state(true);
    s.media.music_service = MusicService::Apple;
    s.media.music_fullscreen = true;
    s
}

fn youtube_home() -> AppState {
    let mut s = base();
    s.media.music_service = MusicService::YouTube;
    s.media.music_recent.clear();
    s.media.music_can_video = true;
    s
}

type Scene = (&'static str, fn() -> AppState);

const SCENES: [Scene; 35] = [
    ("library-albums", library_albums),
    ("home", base),
    ("home-apple", apple_home),
    ("home-partial-error", home_partial_error),
    ("dock-more", dock_more_open),
    ("home-youtube", youtube_home),
    ("album", || album_state(0)),
    ("album-white-art", || album_state(WHITE_ART)),
    ("album-black-art", || album_state(BLACK_ART)),
    ("playlist", playlist_state),
    ("artist", artist_state),
    ("search", search_state),
    ("library", library_state),
    ("songs", songs_state),
    ("now-playing", || now_playing_state(false)),
    ("lyrics", || now_playing_state(true)),
    ("lyrics-apple", lyrics_apple),
    ("lyrics-missing", || apple_lyrics_missing(false)),
    ("lyrics-missing-panel", || apple_lyrics_missing(true)),
    ("lyrics-missing-busy", || {
        let mut s = apple_lyrics_missing(false);
        s.media.music_lyrics_loading = true;
        s
    }),
    ("idle-player", idle_player),
    ("fullscreen-idle-player", fullscreen_idle),
    ("fullscreen-lyrics", fullscreen_lyrics),
    ("player-devices", immersion_devices),
    ("up-next", up_next_state),
    ("panel-now-playing", || panel_state(MusicPanel::NowPlaying)),
    ("queue", queue_state),
    ("toggles-on", toggles_on),
    ("mini-player-muted", mini_muted),
    ("sound", || panel_state(MusicPanel::Sound)),
    ("devices", || panel_state(MusicPanel::Devices)),
    ("signed-out", signed_out),
    ("loading", loading),
    ("empty", empty),
    ("error", error),
];

fn runtime(state: AppState, size: (u32, u32), scale: f32) -> Runtime<AppState> {
    let full = state.media.music_fullscreen;
    let mut rt = Proof::runtime(state, shell::view, (size.0 as f32, size.1 as f32), scale);
    if full {
        rt.set_full_screen(true);
    }
    settle(&mut rt);
    rt
}

fn sizes() -> Vec<(u32, u32)> {
    match std::env::var("EXO_PROOF_SIZES") {
        Ok(raw) if !raw.trim().is_empty() => raw
            .split(',')
            .filter_map(|part| {
                let (w, h) = part.trim().split_once('x')?;
                Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
            })
            .collect(),
        _ => SIZES.to_vec(),
    }
}

fn render_all() {
    let sizes = sizes();
    let dir = out_dir("exo-music-stage-proofs");
    let only = std::env::var("EXO_PROOF_ONLY").unwrap_or_default();
    let want = |name: &str| only.is_empty() || only.split(',').any(|p| name.contains(p));
    let mut proof = Proof::new();
    for (name, build) in SCENES {
        for &size in &sizes {
            let file = format!("{name}-{}x{}.png", size.0, size.1);
            if !want(&file) {
                continue;
            }
            let mut rt = runtime(build(), size, 1.0);
            proof.save(&mut rt, size, &dir.join(&file));
        }
    }
    for &size in &sizes {
        let file = format!("kept-home-{}x{}.png", size.0, size.1);
        if want(&file) {
            let mut rt = runtime(kept_apple_home(), size, 1.0);
            let y = rt.presented("music-recent-0").unwrap().0[1];
            rt.update(|_, tx| tx.scroll_to("music-main-scroll", 0.0, y));
            settle(&mut rt);
            proof.save(&mut rt, size, &dir.join(file));
        }
    }
    for (name, art) in [("mini-player-white-art", WHITE_ART), ("mini-player", 0)] {
        for &size in &sizes {
            let file = format!("{name}-{}x{}.png", size.0, size.1);
            if !want(&file) {
                continue;
            }
            let mut rt = runtime(mini_state(art), size, 1.0);
            proof.save(&mut rt, size, &dir.join(&file));
        }
    }
    for &size in &sizes {
        let file = format!("home-scrolled-{}x{}.png", size.0, size.1);
        if !want(&file) {
            continue;
        }
        let mut rt = runtime(base(), size, 1.0);
        rt.update(|_, tx| tx.scroll_to("music-main-scroll", 0.0, size.1 as f32 * 0.42));
        settle(&mut rt);
        proof.save(&mut rt, size, &dir.join(&file));
    }
    let main_pages: [Scene; 3] = [
        ("home", base),
        ("album", || album_state(0)),
        ("playlist", playlist_state),
    ];
    for (name, build) in main_pages {
        for &size in &sizes {
            let file = format!("{name}-large-text-{}x{}.png", size.0, size.1);
            if want(&file) {
                let mut state = build();
                state.set_text_size("large");
                let mut rt = runtime(state, size, 1.0);
                proof.save(&mut rt, size, &dir.join(&file));
            }
            let file = format!("{name}-scale125-{}x{}.png", size.0, size.1);
            if want(&file) {
                let logical = (size.0 * 4 / 5, size.1 * 4 / 5);
                let mut rt = runtime(build(), logical, 1.25);
                proof.save(&mut rt, size, &dir.join(&file));
            }
            let file = format!("{name}-scale150-{}x{}.png", size.0, size.1);
            if want(&file) {
                let logical = (size.0 * 2 / 3, size.1 * 2 / 3);
                let mut rt = runtime(build(), logical, 1.5);
                proof.save(&mut rt, size, &dir.join(&file));
            }
        }
    }
    exo_kit::set_text_scale(1.0);
    type Interaction = (&'static str, fn() -> AppState, &'static str, bool);
    for &size in &sizes {
        let file = format!("player-to-queue-{}x{}.png", size.0, size.1);
        if want(&file) {
            let mut rt = runtime(now_playing_state(true), size, 1.0);
            rt.try_click("music-immersion-tab-queue").unwrap();
            rt.frame(1.0 / 60.0);
            proof.save(&mut rt, size, &dir.join(&file));
        }
    }
    let interactions: [Interaction; 7] = [
        ("up-next-hover", up_next_state, "music-q-item-0", false),
        ("home-hover", base, "music-card-0-2", false),
        ("home-focus", base, "music-card-0-2", true),
        (
            "album-hover",
            || album_state(0),
            "music-page-track-5",
            false,
        ),
        ("album-focus", || album_state(0), "music-page-track-5", true),
        (
            "playlist-hover",
            playlist_state,
            "music-page-track-1",
            false,
        ),
        ("playlist-focus", playlist_state, "music-page-play", true),
    ];
    for (name, build, key, focus) in interactions {
        for &size in &sizes {
            let file = format!("{name}-{}x{}.png", size.0, size.1);
            if !want(&file) {
                continue;
            }
            let mut rt = runtime(build(), size, 1.0);
            if focus {
                rt.update(|_, tx| tx.focus(key, true));
            } else if let Some((r, _)) = rt.presented(key) {
                rt.pointer_move(r[0] + r[2] * 0.4, r[1] + r[3] * 0.4);
            } else {
                eprintln!("{file}: no element {key}");
            }
            settle(&mut rt);
            proof.save(&mut rt, size, &dir.join(&file));
        }
    }
}

#[test]
#[ignore = "writes Stage Music GPU proof PNGs to EXO_PROOF_DIR"]
fn render_stage_music_proofs() {
    std::thread::Builder::new()
        .name("music-stage-proof".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(render_all)
        .expect("spawn proof thread")
        .join()
        .expect("proof thread panicked");
}
