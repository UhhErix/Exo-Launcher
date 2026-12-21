use crate::state::{AppState, Room};
use exo_kit::{
    BAR_FOCUS_RING_OFFSET, CAPTION_BUTTON_HEIGHT, ExoScrollBar, FG, Ground, HOVER_MARK_W,
    MOTION_FAST, PRIMARY_FG, RADIUS_PILL, SPACE_2, SPACE_4, SPACE_8, SPACE_12, SPACE_16,
    TRANSPARENT, bar_capsule, fg_secondary, focus_rings_at, hover_mark_anim, hover_mark_in,
    primary_press_fill, type_detail, type_label, type_panel_title, type_tabular,
};
use exo_rpc::{FreeGame, FreeGamesReply, Weather, WeatherPlace, WeatherReply};
use rune::{Cursor, El, TextStyle, Tx, WakeKey, col, el, row, text};
use serde_json::{Value, json};
use std::collections::VecDeque;

pub const TODAY_KEY: &str = "top-today";
pub const BELL_KEY: &str = "today-bell";
pub const BANNER_KEY: &str = "today-banner";
const CLOCK_WAKE: WakeKey = WakeKey::new(0x544F_4441_0001);
const WEATHER_WAKE: WakeKey = WakeKey::new(0x544F_4441_0002);
const BANNER_WAKE: WakeKey = WakeKey::new(0x544F_4441_0003);
const PLACE_WAKE: WakeKey = WakeKey::new(0x544F_4441_0004);
const FREE_WAKE: WakeKey = WakeKey::new(0x544F_4441_0005);
const FREE_RETRY_SECS: f64 = 10.0 * 60.0;
const FREE_STORE_PAGE: &str = "https://store.epicgames.com/free-games";
/// The pause after typing before a city search goes out.
const PLACE_TYPING_SECS: f64 = 0.4;
/// How often the forecast is asked for while Exo is open; the host answers from its cache in between.
const WEATHER_EVERY_SECS: f64 = 15.0 * 60.0;
/// How long a notification stays open in the bar (longer while the pointer rests on it).
pub const BANNER_SECS: f64 = 6.0;
pub const BANNER_MIN_W: f32 = 120.0;
pub(crate) const MIN_WINDOW_W: f32 = 640.0;
const NOTES_MAX: usize = 30;
pub const PANEL_W: f32 = 340.0;
const GLYPH: f32 = 16.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClockSource {
    /// Windows' own time, in the user's own format.
    Live,
    /// A fixed time for tests and proofs.
    #[cfg(any(test, feature = "dev-preview"))]
    Fixed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClockText {
    /// The bar's time, Windows' short format without seconds ("9:41 AM").
    pub time: String,
    /// The panel's date ("Monday, December 14").
    pub date: String,
    /// The user's clock shows AM and PM.
    pub twelve_hour: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherState {
    #[default]
    Unknown,
    Ready,
    NoLocation,
    Off,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Discord,
    Achievement,
    Download,
    FreeGame,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    pub kind: NoteKind,
    pub title: String,
    pub body: String,
    /// An https picture (a Discord avatar), or empty.
    pub icon: String,
    /// The Discord conversation a message came from (its channel id), or empty.
    pub channel: String,
    pub at_ms: i64,
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct TodayState {
    pub source: ClockSource,
    pub clock: Option<ClockText>,
    clock_due: f64,
    pub weather: Option<Weather>,
    pub weather_state: WeatherState,
    pub weather_mode: String,
    pub weather_place: Option<WeatherPlace>,
    /// When the forecast was last asked for (seconds on the UI clock), and whether an answer is due.
    pub weather_asked: Option<f64>,
    pub weather_loading: bool,
    weather_seq: u64,
    saving_place: bool,
    save_failed: bool,
    pub open: bool,
    pub messages_open: bool,
    measure: std::cell::RefCell<Option<Measure>>,
    pub(crate) extra: std::cell::Cell<f64>,
    banner_focus: bool,
    pub notes: VecDeque<Note>,
    arrivals: usize,
    /// The notification open in the bar, and until when.
    pub banner: Option<(String, f64)>,
    pub banner_hover: bool,
    banner_wake: Option<f64>,
    peek_until: Option<f64>,
    preview_hover: bool,
    anchor_left: bool,
    pub(crate) drawn_left: std::cell::Cell<bool>,
    pub(crate) docked: std::cell::Cell<bool>,
    held_unlock: Option<String>,
    /// Forecast hours and days are named in UTC (tests and proofs read the same on every PC).
    pub utc_labels: bool,
    /// The panel's city search: open, its words, the places found, and which answer is current.
    pub place_search: bool,
    pub place_query: rune::TextEdit,
    pub place_results: Vec<WeatherPlace>,
    /// What the last finished search said when it found nothing: `Some(query)` for no match,
    /// `Some("")` when the search itself failed.
    pub place_empty: Option<String>,
    pub place_seq: u64,
    pub place_typed_at: Option<f64>,
    pub free_games: Vec<FreeGame>,
    pub free_notices: bool,
    free_due: Option<f64>,
    free_loading: bool,
    free_told: Vec<String>,
    pub free_saving: bool,
    pub free_save_failed: bool,
}

impl TodayState {
    fn held(&self) -> bool {
        self.banner_hover || self.banner_focus || self.preview_hover
    }
    fn opener(&self) -> &'static str {
        if self.docked.get() { BELL_KEY } else { HEADER }
    }
    fn peeking(&self) -> bool {
        self.extra.get() > 0.0 && (self.held() || self.peek_until.is_some())
    }
    fn present(&mut self, id: String, now: f64) {
        self.preview_hover = false;
        self.extra.set(0.0);
        self.peek_until = Some(now + 3.0);
        self.banner = Some((id, now + BANNER_SECS));
    }
    fn sync_banner_wake(&mut self, tx: &mut Tx) {
        let due = self
            .banner
            .as_ref()
            .filter(|_| !self.held())
            .map(|(_, until)| {
                if self.peeking() {
                    self.peek_until.unwrap_or(*until)
                } else {
                    *until + self.extra.get()
                }
            });
        exo_kit::sync_motion_wake(tx, BANNER_WAKE, &mut self.banner_wake, due);
    }

    #[cfg(test)]
    pub fn unseen(&self) -> usize {
        self.notes.iter().filter(|n| n.unread).count()
    }

    /// Exo's own: Windows' clock, and the forecast once the host answers.
    pub fn live() -> Self {
        Self {
            source: ClockSource::Live,
            clock: None,
            clock_due: 0.0,
            weather: None,
            weather_state: WeatherState::Unknown,
            weather_mode: "auto".into(),
            weather_place: None,
            weather_asked: None,
            weather_loading: false,
            weather_seq: 0,
            saving_place: false,
            save_failed: false,
            open: false,
            messages_open: false,
            measure: Default::default(),
            extra: Default::default(),
            banner_focus: false,
            notes: VecDeque::new(),
            arrivals: 0,
            banner: None,
            banner_hover: false,
            banner_wake: None,
            peek_until: None,
            preview_hover: false,
            anchor_left: false,
            drawn_left: std::cell::Cell::new(false),
            docked: std::cell::Cell::new(false),
            held_unlock: None,
            utc_labels: false,
            place_search: false,
            place_query: rune::TextEdit::default(),
            place_results: Vec::new(),
            place_empty: None,
            place_seq: 0,
            place_typed_at: None,
            free_games: Vec::new(),
            free_notices: true,
            free_due: None,
            free_loading: false,
            free_told: Vec::new(),
            free_saving: false,
            free_save_failed: false,
        }
    }

    /// A fixed morning for tests and proofs, so every render reads the same.
    #[cfg(any(test, feature = "dev-preview"))]
    pub fn demo() -> Self {
        let time = "9:41 AM".to_owned();
        let date = "Monday, December 14".to_owned();
        Self {
            source: ClockSource::Fixed,
            clock: Some(ClockText {
                time,
                date,
                twelve_hour: true,
            }),
            weather: Some(demo_weather()),
            weather_state: WeatherState::Ready,
            utc_labels: true,
            ..Self::live()
        }
    }
}

#[cfg(any(test, feature = "dev-preview"))]
pub fn demo_weather() -> Weather {
    use exo_rpc::{WeatherAttribution, WeatherDay, WeatherHour, WeatherNow};
    let hour = 3_600_000;
    let day = 24 * hour;
    let start = 1_797_241_260_000;
    let conditions = [
        "MostlyClear",
        "PartlyCloudy",
        "PartlyCloudy",
        "MostlyCloudy",
        "Rain",
        "Cloudy",
        "Clear",
    ];
    Weather {
        place: "Cupertino".into(),
        unit: "F".into(),
        fetched_at: start,
        current: WeatherNow {
            temp: 72.0,
            feels_like: 70.0,
            condition: "MostlyClear".into(),
            daylight: true,
            humidity: 41.0,
            wind: 6.0,
        },
        hours: (0..12)
            .map(|i| WeatherHour {
                at: start + i * hour,
                temp: [
                    72.0, 74.0, 75.0, 76.0, 76.0, 75.0, 73.0, 70.0, 67.0, 64.0, 62.0, 61.0,
                ][i as usize],
                condition: conditions[(i as usize / 2) % conditions.len()].into(),
                daylight: i < 8,
                precip_chance: if i == 8 { 30.0 } else { 0.0 },
            })
            .collect(),
        days: (0..7)
            .map(|i| WeatherDay {
                at: start + i * day,
                high: [76.0, 71.0, 68.0, 63.0, 66.0, 70.0, 74.0][i as usize],
                low: [58.0, 55.0, 52.0, 49.0, 50.0, 54.0, 57.0][i as usize],
                condition: conditions[i as usize].into(),
                precip_chance: if i == 4 { 70.0 } else { 0.0 },
            })
            .collect(),
        attribution: WeatherAttribution {
            name: "Apple Weather".into(),
            legal_url: "https://developer.apple.com/weatherkit/data-source-attribution/".into(),
            logo: String::new(),
        },
    }
}

#[cfg(windows)]
pub(crate) fn twelve_hour_pattern(pattern: &[u16]) -> bool {
    let mut literal = false;
    for &ch in pattern {
        if ch == u16::from(b'\'') {
            literal = !literal;
        } else if !literal && (ch == u16::from(b'H') || ch == u16::from(b'h')) {
            return ch == u16::from(b'h');
        }
    }
    false
}

/// Windows' clock in the user's own format, and how long until the minute turns.
#[cfg(windows)]
pub(crate) fn read_clock() -> Option<(ClockText, f64)> {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::Globalization::{
        ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx,
        LOCALE_SMONTHDAY, LOCALE_SSHORTTIME, TIME_NOSECONDS,
    };
    use windows::Win32::System::SystemInformation::GetLocalTime;
    use windows::core::{PCWSTR, w};
    fn words(buf: &[u16], n: i32) -> Option<String> {
        (n > 1).then(|| String::from_utf16_lossy(&buf[..(n - 1) as usize]))
    }
    let now: SYSTEMTIME = unsafe { GetLocalTime() };
    let mut buf = [0u16; 96];
    let n = unsafe {
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(&now),
            PCWSTR::null(),
            Some(&mut buf),
        )
    };
    let time = words(&buf, n)?;
    // A 24-hour clock can still have nonempty AM and PM designators.
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SSHORTTIME, Some(&mut buf)) };
    let twelve_hour = n > 1 && twelve_hour_pattern(&buf[..n as usize - 1]);
    let n = unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            ENUM_DATE_FORMATS_FLAGS(0),
            Some(&now),
            w!("dddd"),
            Some(&mut buf),
            PCWSTR::null(),
        )
    };
    let weekday = words(&buf, n).unwrap_or_default();
    // The month and day in the user's own pattern ("December 14", "14 December", "12月14日").
    // GetDateFormatEx's DATE_MONTHDAY flag answers nothing on some Windows builds, so the
    // pattern is read from the locale and formatted like any other.
    let mut pattern_buf = [0u16; 80];
    let pn = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SMONTHDAY, Some(&mut pattern_buf)) };
    let pattern = if pn > 1 {
        PCWSTR(pattern_buf.as_ptr())
    } else {
        w!("MMMM d")
    };
    let n = unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            ENUM_DATE_FORMATS_FLAGS(0),
            Some(&now),
            pattern,
            Some(&mut buf),
            PCWSTR::null(),
        )
    };
    let month_day = words(&buf, n).unwrap_or_default();
    let date = match (weekday.is_empty(), month_day.is_empty()) {
        (false, false) => format!("{weekday}, {month_day}"),
        (true, false) => month_day,
        _ => weekday,
    };
    let into_minute = f64::from(now.wSecond) + f64::from(now.wMilliseconds) / 1000.0;
    Some((
        ClockText {
            time,
            date,
            twelve_hour,
        },
        (60.0 - into_minute).max(0.25),
    ))
}

#[cfg(not(windows))]
pub(crate) fn read_clock() -> Option<(ClockText, f64)> {
    let secs = crate::state::now_unix_ms() / 1000;
    let d = exo_rpc::local_time::to_local_date(secs);
    Some((
        ClockText {
            time: d.clock_24h(),
            date: d.iso_day(),
            twelve_hour: false,
        },
        (60 - secs.rem_euclid(60)) as f64,
    ))
}

fn date_of(at_ms: i64, utc: bool) -> exo_rpc::local_time::LocalDate {
    let secs = at_ms.div_euclid(1000);
    if utc {
        exo_rpc::local_time::to_utc_date(secs)
    } else {
        exo_rpc::local_time::to_local_date(secs)
    }
}

/// An hour of the forecast as the user's clock writes it ("10 AM" or "10").
pub fn hour_label(at_ms: i64, twelve_hour: bool, utc: bool) -> String {
    let d = date_of(at_ms, utc);
    if twelve_hour {
        let h = match d.hour % 12 {
            0 => 12,
            n => n,
        };
        format!("{h} {}", if d.hour >= 12 { "PM" } else { "AM" })
    } else {
        format!("{:02}", d.hour)
    }
}

/// When a giveaway ends, as the user's clock writes it: "10 AM today", "Thu 10 AM", "Thu 21:30".
pub fn until_label(at_ms: i64, now_ms: i64, twelve_hour: bool, utc: bool) -> String {
    let (end, now) = (date_of(at_ms, utc), date_of(now_ms, utc));
    let time = if twelve_hour {
        let h = match end.hour % 12 {
            0 => 12,
            n => n,
        };
        let half = if end.hour >= 12 { "PM" } else { "AM" };
        if end.min == 0 {
            format!("{h} {half}")
        } else {
            format!("{h}:{:02} {half}", end.min)
        }
    } else {
        end.clock_24h()
    };
    if end.day_index == now.day_index {
        format!("{time} today")
    } else {
        format!("{} {time}", day_label(at_ms, false, utc))
    }
}

/// A forecast day's short name ("Tue"); the first is "Today".
pub fn day_label(at_ms: i64, first: bool, utc: bool) -> String {
    if first {
        return "Today".into();
    }
    let d = date_of(at_ms, utc);
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d.wday as usize % 7].into()
}

/// WeatherKit's condition code in words: "MostlyCloudy" -> "Mostly cloudy".
pub fn condition_words(code: &str) -> String {
    let mut out = String::with_capacity(code.len() + 4);
    for (i, ch) in code.chars().enumerate() {
        if ch.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Sun,
    Moon,
    CloudSun,
    CloudMoon,
    Cloud,
    Rain,
    Snow,
    Storm,
    Fog,
}

/// WeatherKit's condition code as one of Exo's weather glyphs.
pub fn glyph_for(code: &str, daylight: bool) -> Glyph {
    match code {
        "Clear" | "MostlyClear" | "Hot" => {
            if daylight {
                Glyph::Sun
            } else {
                Glyph::Moon
            }
        }
        "PartlyCloudy" => {
            if daylight {
                Glyph::CloudSun
            } else {
                Glyph::CloudMoon
            }
        }
        "Drizzle" | "Rain" | "HeavyRain" | "SunShowers" | "Showers" | "FreezingDrizzle"
        | "FreezingRain" => Glyph::Rain,
        "Flurries" | "SunFlurries" | "Snow" | "HeavySnow" | "Blizzard" | "BlowingSnow"
        | "Sleet" | "WintryMix" | "Hail" | "Frigid" => Glyph::Snow,
        "Thunderstorms"
        | "IsolatedThunderstorms"
        | "ScatteredThunderstorms"
        | "StrongStorms"
        | "Hurricane"
        | "TropicalStorm" => Glyph::Storm,
        "Foggy" | "Haze" | "Smoky" | "BlowingDust" => Glyph::Fog,
        _ => Glyph::Cloud,
    }
}

pub fn glyph_el(glyph: Glyph, size: f32, ink: rune::Color) -> El {
    match glyph {
        Glyph::Sun => exo_kit::icon_weather_sun(size, ink),
        Glyph::Moon => exo_kit::icon_weather_moon(size, ink),
        Glyph::CloudSun => exo_kit::icon_weather_cloud_sun(size, ink),
        Glyph::CloudMoon => exo_kit::icon_weather_cloud_moon(size, ink),
        Glyph::Cloud => exo_kit::icon_cloud(size, ink),
        Glyph::Rain => exo_kit::icon_weather_rain(size, ink),
        Glyph::Snow => exo_kit::icon_weather_snow(size, ink),
        Glyph::Storm => exo_kit::icon_weather_storm(size, ink),
        Glyph::Fog => exo_kit::icon_weather_fog(size, ink),
    }
}

pub fn degrees(t: f64) -> String {
    format!("{}°", t.round() as i64)
}

/// How much of the Today capsule the bar has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Full,
    TimeOnly,
    Hidden,
}

fn time_font() -> TextStyle {
    exo_kit::glass_label_style(type_tabular(type_label()))
}

/// The capsule's width at each fit, for the bar to budget.
pub fn capsule_width(s: &AppState, fit: Fit) -> f32 {
    let Some(clock) = s.today.clock.as_ref() else {
        return 0.0;
    };
    let pad = 2.0 * exo_kit::CAPTION_CAPSULE_PAD + 2.0 * SPACE_12;
    let time = rune::text::advance(&clock.time, time_font()).ceil();
    match fit {
        Fit::Hidden => 0.0,
        Fit::TimeOnly => pad + time,
        Fit::Full => match s.today.weather.as_ref() {
            Some(w) if s.today.weather_state == WeatherState::Ready => {
                let temp = rune::text::advance(&degrees(w.current.temp), time_font()).ceil();
                pad + GLYPH + SPACE_4 + temp + SPACE_12 + time
            }
            _ => pad + time,
        },
    }
}

/// The capsule: the weather and the time; it opens the Today panel.
pub fn capsule(s: &AppState, ground: Ground, fit: Fit, bell: Option<Messages<'_>>) -> Option<El> {
    let clock = s.today.clock.as_ref()?;
    if fit == Fit::Hidden {
        return None;
    }
    let open = s.today.open;
    let ink = if open {
        PRIMARY_FG
    } else {
        crate::shell::tools_ink(ground)
    };
    let weather = (fit == Fit::Full && s.today.weather_state == WeatherState::Ready)
        .then_some(s.today.weather.as_ref())
        .flatten();
    let mut label = clock.time.clone();
    if let Some(w) = weather {
        label = format!(
            "{label}, {}, {}",
            degrees(w.current.temp),
            condition_words(&w.current.condition)
        );
    }

    let (enter, exit) = hover_mark_anim();
    let mut content = row()
        .key(TODAY_KEY)
        .role("button")
        .label(format!(
            "{label}. {} Today",
            if open { "Close" } else { "Open" }
        ))
        .help(clock.date.clone())
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .h(CAPTION_BUTTON_HEIGHT)
        .px(SPACE_12)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(if open { FG } else { TRANSPARENT })
        .hover(TRANSPARENT)
        .press(if open {
            primary_press_fill()
        } else {
            TRANSPARENT
        })
        .hover_motion(enter, exit)
        .press_motion(enter, exit)
        .motion(MOTION_FAST)
        .on_press(|s: &mut AppState| s.today_toggle());
    if let Some(w) = weather {
        content = content
            .child(
                row()
                    .key("top-today-weather")
                    .gap(SPACE_4)
                    .center_y()
                    .child(glyph_el(
                        glyph_for(&w.current.condition, w.current.daylight),
                        GLYPH,
                        ink,
                    ))
                    .child(
                        text(degrees(w.current.temp))
                            .key("top-today-temp")
                            .font(time_font())
                            .color(ink),
                    ),
            )
            .child(el().w(SPACE_12 - SPACE_4).h(1.0));
    }
    content = content
        .child(
            text(clock.time.clone())
                .key("top-today-time")
                .font(time_font())
                .color(ink),
        )
        .child(hover_mark_in(HOVER_MARK_W, 2.0, ink));
    Some(
        bar_capsule("titlebar-today", ground)
            .w(capsule_width(s, fit)
                + bell.map_or(0.0, |m| m.bell_width() + exo_kit::CAPTION_BUTTON_GAP))
            .gap(exo_kit::CAPTION_BUTTON_GAP)
            .instant_changes()
            .transition(rune::Transition::none())
            .children(bell.map(|m| m.bell(s, ground)))
            .child(focus_rings_at(
                crate::bar_modules::Id::Today.menu(content),
                RADIUS_PILL,
                BAR_FOCUS_RING_OFFSET,
            )),
    )
}

/// A Discord id (a channel, a message): 15 to 20 decimal digits.
pub(crate) fn is_discord_id(id: &str) -> bool {
    (15..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The notification open in the bar right now, if any.
pub fn banner_note(s: &AppState) -> Option<&Note> {
    let (id, _) = s.today.banner.as_ref()?;
    s.today.notes.iter().find(|n| &n.id == id)
}

fn note_icon(s: &AppState, note: &Note, size: f32, ink: rune::Color) -> El {
    let picture = (!note.icon.is_empty())
        .then(|| s.remote_image_in_room(&note.icon, size, s.window_scale(), s.current_cache_room()))
        .flatten();
    // People are round, as Discord draws them; achievement art keeps its square.
    let corner = if note.kind == NoteKind::Discord {
        size * 0.5
    } else {
        exo_kit::RADIUS_SMALL
    };
    match (picture, note.kind) {
        (Some(img), _) => el()
            .size(size, size)
            .radius(corner)
            .clip_rounded(corner)
            .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
        (None, NoteKind::Discord) => el()
            .size(size, size)
            .radius(corner)
            .clip_rounded(corner)
            .fill(exo_kit::track_fill())
            .center()
            .child(
                text(
                    note.title
                        .chars()
                        .next()
                        .map(String::from)
                        .unwrap_or_default(),
                )
                .font(type_detail())
                .color(ink),
            ),
        (None, NoteKind::Achievement) => el()
            .size(size, size)
            .center()
            .child(exo_kit::icon_trophy(size.min(16.0), ink)),
        (None, NoteKind::Download) => el()
            .size(size, size)
            .center()
            .child(exo_kit::icon_download(size.min(16.0), ink)),
        (None, NoteKind::FreeGame) => el()
            .size(size, size)
            .center()
            .child(exo_kit::icon_gift(size.min(16.0), ink)),
    }
}

pub(crate) const CARD_W: f32 = 360.0;
const HEADER: &str = "today-banner-open";
const PREVIEW_TEXT: &str = "message-preview-text";
const MESSAGE_AVATAR: f32 = 20.0;

#[derive(Clone, Debug)]
struct Measure {
    id: String,
    sender: TextStyle,
    detail: TextStyle,
    title: f32,
    body: f32,
}

fn reading_extra(chars: usize, total: f32, room: f32) -> f64 {
    if total <= room || total <= 0.0 {
        return 0.0;
    }
    let hidden = chars as f64 * f64::from(1.0 - (room / total).clamp(0.0, 1.0));
    (hidden / 15.0).ceil().min(15.0 - BANNER_SECS)
}

fn sender_font() -> TextStyle {
    TextStyle {
        weight: 600.0,
        ..type_label()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Messages<'a> {
    newest: &'a Note,
    count: usize,
    pub preview: bool,
    docked: bool,
    count_w: f32,
}

fn toggle_messages(s: &mut AppState, tx: &mut Tx) {
    if s.today.messages_open {
        s.close_messages(tx);
        return;
    }
    s.close_context_menu();
    s.today.open = false;
    s.today.messages_open = true;
    s.today.preview_hover = false;
    s.today.arrivals = 0;
    s.today.banner = None;
    s.today.banner_hover = false;
    s.today.sync_banner_wake(tx);
    if tx.by_keys()
        && let Some(first) = card_notes(s).next()
    {
        tx.focus_when_shown(format!("message-row-{}", first.id), true);
    }
}

pub(crate) fn discord_waiting(s: &AppState) -> bool {
    s.today
        .notes
        .iter()
        .any(|n| n.kind == NoteKind::Discord && n.unread)
}

fn card_notes(s: &AppState) -> impl Iterator<Item = &Note> {
    let notes = &s.today.notes;
    notes
        .iter()
        .skip(s.today.arrivals)
        .chain(notes.iter().take(s.today.arrivals).rev())
}
pub(crate) fn swap_content(node: El) -> El {
    if exo_kit::motion_reduced() {
        node.instant_changes().transition(rune::Transition::none())
    } else {
        node.transition(rune::Transition::opacity())
            .transition_motion(MOTION_FAST, MOTION_FAST)
    }
}

impl<'a> Messages<'a> {
    pub fn from_state(s: &'a AppState) -> Option<Self> {
        let live = banner_note(s);
        let count = s.today.notes.iter().filter(|n| n.unread).count();
        let newest = if s.today.messages_open {
            card_notes(s).next()?
        } else {
            live.or_else(|| s.today.notes.iter().find(|n| n.unread))?
        };
        Some(Self {
            newest,
            count,
            preview: live.is_some() && !s.today.messages_open,
            docked: false,
            count_w: rune::text::advance(&count.to_string(), type_tabular(type_detail())).ceil(),
        })
    }

    pub fn docked(mut self) -> Self {
        self.docked = true;
        self
    }

    pub fn bell_width(self) -> f32 {
        2.0 * SPACE_8 + GLYPH + SPACE_4 + self.count_text_width()
    }

    pub fn bell(self, s: &AppState, ground: Ground) -> El {
        let count = self.count;
        let open = s.today.messages_open;
        let ink = if open {
            PRIMARY_FG
        } else {
            crate::shell::tools_ink(ground)
        };
        let (enter, exit) = hover_mark_anim();
        let button = row()
            .key(BELL_KEY)
            .press_on_return()
            .role("button")
            .expanded(open)
            .label(format!(
                "{count} unread notifications. {} notifications",
                if open { "Close" } else { "Open" }
            ))
            .live_region(rune::LiveRegion::Polite)
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .size(self.bell_width(), CAPTION_BUTTON_HEIGHT)
            .center()
            .gap(SPACE_4)
            .radius(RADIUS_PILL)
            .fill(if open { FG } else { TRANSPARENT })
            .hover(TRANSPARENT)
            .press(if open {
                primary_press_fill()
            } else {
                TRANSPARENT
            })
            .hover_motion(enter, exit)
            .press_motion(enter, exit)
            .motion(MOTION_FAST)
            .on_press(toggle_messages)
            .child(exo_kit::icon_bell(GLYPH, ink))
            .child(
                text(count.to_string())
                    .key("message-count")
                    .font(exo_kit::glass_label_style(type_tabular(type_detail())))
                    .color(ink),
            )
            .child(hover_mark_in(exo_kit::HOVER_MARK_W_ICON, 2.0, ink));
        focus_rings_at(
            crate::bar_modules::Id::Today.menu(button),
            RADIUS_PILL,
            BAR_FOCUS_RING_OFFSET,
        )
    }

    fn measure(self, s: &AppState) -> (f32, f32) {
        let sender = sender_font();
        let detail = exo_kit::glass_label_style(type_label());
        let mut cache = s.today.measure.borrow_mut();
        if let Some(m) = cache.as_ref()
            && m.id == self.newest.id
            && m.sender == sender
            && m.detail == detail
        {
            return (m.title, m.body);
        }
        let advance =
            |words: &str, font| rune::text::advance(&words.replace(['\r', '\n'], " "), font).ceil();
        let title = advance(&self.newest.title, sender);
        let body = advance(&self.newest.body, detail);
        *cache = Some(Measure {
            id: self.newest.id.clone(),
            sender,
            detail,
            title,
            body,
        });
        (title, body)
    }
    pub fn compact(self) -> f32 {
        2.0 * (SPACE_8 + exo_kit::CAPTION_CAPSULE_PAD) + GLYPH + SPACE_4 + self.count_text_width()
    }
    pub fn width(self, s: &AppState) -> f32 {
        if !self.preview {
            return self.compact();
        }
        let (title, body) = self.measure(s);
        (2.0 * (exo_kit::CAPTION_CAPSULE_PAD + SPACE_8)
            + MESSAGE_AVATAR
            + SPACE_8
            + title
            + if body > 0.0 { SPACE_8 + body } else { 0.0 })
        .max(BANNER_MIN_W)
    }
    fn count_text_width(self) -> f32 {
        self.count_w
    }

    pub(crate) fn unread_button_width(self) -> f32 {
        MESSAGE_AVATAR + 3.0 * SPACE_4 + self.count_text_width()
    }

    pub(crate) fn count_button_width(self) -> f32 {
        2.0 * SPACE_2 + MESSAGE_AVATAR
    }

    pub fn button(
        self,
        s: &AppState,
        ground: Ground,
        width: f32,
        in_call: bool,
        count_only: bool,
    ) -> El {
        let note = self.newest;
        let count = self.count;
        let pad = if count_only && in_call {
            SPACE_2
        } else if in_call {
            0.0
        } else {
            SPACE_8
        };
        let single = s.today.messages_open && s.today.notes.len() == 1;
        let gap = if count_only && in_call {
            0.0
        } else if width < 160.0 || (!in_call && !self.preview && !s.today.messages_open) {
            SPACE_4
        } else {
            SPACE_8
        };
        let available = (width - 2.0 * pad - MESSAGE_AVATAR - gap).max(0.0);
        let has_body = !count_only && self.preview && !note.body.is_empty();
        if self.preview {
            let (title, body) = self.measure(s);
            let room = if count_only {
                0.0
            } else {
                available - if has_body { gap } else { 0.0 }
            };
            s.today.extra.set(reading_extra(
                note.title.chars().count() + note.body.chars().count(),
                title + body,
                room,
            ));
        }
        // While the whole message is open below, the bar names its sender only.
        let show_body = has_body && !s.today.peeking();
        let suffix = (!count_only && !self.preview && count > 1).then(|| format!("· {count}"));
        let time = single.then(|| relative(note.at_ms, crate::state::now_unix_ms()));
        let name_max = if show_body {
            (available - gap - self.measure(s).1).max(available * 0.48)
        } else {
            available
                - suffix.as_ref().or(time.as_ref()).map_or(0.0, |t| {
                    rune::text::advance(t, type_tabular(type_detail())).ceil() + gap
                })
        };
        let summary = s.today.messages_open && !single;
        let content = if summary {
            row()
                .key("notification-summary")
                .w_full()
                .center_y()
                .inert()
                .child(
                    text(format!("Notifications · {count} unread"))
                        .font(sender_font())
                        .color(FG)
                        .truncate()
                        .min_w(0.0),
                )
        } else if count_only && !in_call {
            row()
                .key(format!("message-{}-count-{count}", note.id))
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap(SPACE_4)
                .inert()
                .child(exo_kit::icon_bell(GLYPH, FG))
                .child(
                    text(count.to_string())
                        .key("message-count")
                        .font(type_tabular(type_detail()))
                        .color(FG),
                )
        } else if count_only {
            let badge = if in_call && count > 9 {
                "9+".to_string()
            } else {
                count.to_string()
            };
            row()
                .key(format!("message-{}-count-{count}", note.id))
                .w_full()
                .min_w(0.0)
                .center_y()
                .inert()
                .child(
                    el().key("message-avatar")
                        .size(MESSAGE_AVATAR, MESSAGE_AVATAR)
                        .radius(MESSAGE_AVATAR * 0.5)
                        .fill(exo_kit::track_fill())
                        .center()
                        .child(
                            text(badge)
                                .key("message-count")
                                .font(type_detail())
                                .color(FG),
                        ),
                )
        } else {
            row()
                .key(format!("message-{}-{}-{count}", note.id, self.preview))
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap(gap)
                .inert()
                .child(note_icon(s, note, MESSAGE_AVATAR, FG).key("message-avatar"))
                .child(
                    text(note.title.replace(['\r', '\n'], " "))
                        .key("today-banner-title")
                        .font(sender_font())
                        .color(FG)
                        .truncate()
                        .max_w(name_max.max(0.0)),
                )
                .children(show_body.then(|| {
                    text(note.body.replace(['\r', '\n'], " "))
                        .key("today-banner-body")
                        .font(exo_kit::glass_label_style(type_label()))
                        .color(if ground != Ground::Void && exo_kit::glass::liquid() {
                            exo_kit::inactive_ink_on_glass()
                        } else {
                            ground.detail_ink()
                        })
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0)
                }))
                .children(time.map(|t| {
                    text(t)
                        .key("message-time")
                        .font(exo_kit::glass_label_style(type_tabular(type_detail())))
                        .color(if ground != Ground::Void && exo_kit::glass::liquid() {
                            exo_kit::inactive_ink_on_glass()
                        } else {
                            fg_secondary()
                        })
                }))
                .children(suffix.map(|t| {
                    text(t)
                        .key("message-count")
                        .font(type_tabular(type_detail()))
                        .color(FG)
                }))
        };
        if self.docked && s.today.messages_open {
            return row()
                .key("notification-title")
                .size(width, CAPTION_BUTTON_HEIGHT)
                .px(pad)
                .center_y()
                .child(content);
        }
        let button = row()
            .key(HEADER)
            .focus_return(HEADER)
            .press_on_return()
            .role("button")
            .expanded(s.today.messages_open || (self.preview && s.today.peeking()))
            .label(if summary {
                format!("Notifications · {count} unread. Close")
            } else if count_only {
                if note.kind == NoteKind::Discord
                    && s.today
                        .notes
                        .iter()
                        .all(|n| !n.unread || n.kind == NoteKind::Discord)
                {
                    format!("{count} unread messages. Open notifications")
                } else {
                    format!("{count} unread notifications. Open notifications")
                }
            } else {
                format!(
                    "{}: {}. {count} unread notifications. {}",
                    note.title,
                    note.body,
                    if s.today.messages_open {
                        "Close"
                    } else {
                        "Open"
                    }
                )
            })
            .live_region(rune::LiveRegion::Polite)
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .size(width, CAPTION_BUTTON_HEIGHT)
            .px(pad)
            .center_y()
            .radius(RADIUS_PILL)
            .clip_rounded(RADIUS_PILL)
            .hover(exo_kit::hover_fill())
            .press(exo_kit::pressed_fill())
            .hover_motion(hover_mark_anim().0, hover_mark_anim().1)
            .press_motion(hover_mark_anim().0, hover_mark_anim().1)
            .motion(MOTION_FAST)
            .on_hover_change(|s: &mut AppState, inside, tx| s.today_banner_hover(inside, tx))
            .on_focus_change(|s: &mut AppState, focused, tx| {
                s.today.banner_focus = focused && tx.focus_visible();
                s.today.sync_banner_wake(tx);
            })
            .on_press(toggle_messages)
            .child(swap_content(content).transition_motion(MOTION_FAST, rune::Anim::INSTANT));
        let button = if in_call && self.preview && s.today.extra.get() > 0.0 {
            button.hover_delays(
                std::time::Duration::ZERO,
                std::time::Duration::from_millis(120),
            )
        } else {
            button
        };
        focus_rings_at(button, RADIUS_PILL, BAR_FOCUS_RING_OFFSET)
    }

    pub fn pill(self, s: &AppState, width: f32, ground: Ground) -> Option<El> {
        if width < self.compact() {
            return None;
        }
        let count_only = !s.today.messages_open && (!self.preview || width < BANNER_MIN_W);
        let width = if s.today.messages_open {
            width
        } else if count_only {
            self.compact()
        } else {
            width.min(self.width(s))
        };
        let header = row().w_full().center_y().child(self.button(
            s,
            ground,
            width - 2.0 * exo_kit::CAPTION_CAPSULE_PAD,
            false,
            count_only,
        ));
        Some(activity_capsule(
            s,
            BANNER_KEY,
            width,
            ground,
            crate::bar_modules::Id::Notifications.menu(header),
            true,
        ))
    }
}

pub(crate) fn activity_capsule(
    s: &AppState,
    key: &'static str,
    width: f32,
    ground: Ground,
    header: El,
    notifications: bool,
) -> El {
    let shell = exo_kit::material(
        col()
            .key(key)
            .w(width)
            .px(exo_kit::CAPTION_CAPSULE_PAD)
            .py(exo_kit::CAPTION_CAPSULE_PAD)
            .hit()
            .child(header.h(CAPTION_BUTTON_HEIGHT)),
        exo_kit::Material::Bar.shaped(exo_kit::Shape::Radius(16.0)),
        ground,
    );
    let shell = crate::shell::capsule_motion(shell).clip_rounded(16.0);
    if !notifications {
        return shell;
    }
    if !s.today.messages_open {
        let Some(note) = banner_note(s).filter(|_| s.today.peeking()) else {
            return shell;
        };
        let id = note.id.clone();
        let kind = note.kind;
        let compact = s.room == Room::Library && s.browsing_games() && !s.today.held();
        let full = if note.body.trim().is_empty() {
            &note.title
        } else {
            &note.body
        };
        let full = if compact {
            full.trim_start()
        } else {
            full.as_str()
        }
        .to_owned();
        let font = type_label();
        let preview_height = if compact {
            font.line_px().ceil()
        } else {
            6.0 * font.line_px() + SPACE_16
        };
        return shell
            .on_key_preview(|s: &mut AppState, ev, tx| {
                if ev.key != rune::Key::Escape {
                    return false;
                }
                s.today.banner = None;
                s.today.banner_hover = false;
                s.today.sync_banner_wake(tx);
                s.today.preview_hover = false;
                tx.focus_when_shown(s.today.opener(), true);
                true
            })
            .child(
                col()
                    .key("message-preview")
                    .on_hover_change(|s: &mut AppState, inside, tx| {
                        if inside {
                            s.today.anchor_left = s.today.drawn_left.get();
                        }
                        s.today.preview_hover = inside;
                        s.today.sync_banner_wake(tx);
                    })
                    .on_mount(|s: &mut AppState, tx| s.today.sync_banner_wake(tx))
                    .w_full()
                    .max_h(preview_height)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        text(full)
                            .key(PREVIEW_TEXT)
                            .focus_return(PREVIEW_TEXT)
                            .w_full()
                            .px(SPACE_8)
                            .py(if compact { 0.0 } else { SPACE_8 })
                            .font(font)
                            .color(FG)
                            .wrap_anywhere()
                            .role("button")
                            .label("Open notification")
                            .focusable(true)
                            .hit()
                            .cursor(Cursor::Pointer)
                            .on_focus_change(|s: &mut AppState, focused, tx| {
                                s.today.banner_focus = focused;
                                s.today.sync_banner_wake(tx);
                            })
                            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                                s.today_open_note(&id, kind, tx)
                            }),
                    ),
            );
    }
    let now = crate::state::now_unix_ms();
    let single = card_notes(s).nth(1).is_none();
    let (enter, exit) = hover_mark_anim();
    let rows = col()
        .w_full()
        .pl(SPACE_8)
        .pr(SPACE_12)
        .py(SPACE_8)
        .gap(SPACE_4)
        .children(card_notes(s).map(|n| {
            let id = n.id.clone();
            let kind = n.kind;
            let heading = (!single).then(|| {
                row()
                    .key(format!("message-heading-{id}"))
                    .w_full()
                    .center_y()
                    .gap(SPACE_8)
                    .child(note_icon(s, n, MESSAGE_AVATAR, FG))
                    .child(
                        text(n.title.clone())
                            .font(sender_font())
                            .truncate()
                            .min_w(0.0)
                            .grow(1.0)
                            .color(FG),
                    )
                    .child(
                        text(relative(n.at_ms, now))
                            .font(type_tabular(type_detail()))
                            .color(fg_secondary()),
                    )
            });
            exo_kit::focus_rings(
                col()
                    .key(format!("message-row-{id}"))
                    .press_on_return()
                    .role("button")
                    .label(format!(
                        "{}: {}. {}. Open notification",
                        n.title,
                        n.body,
                        relative(n.at_ms, now)
                    ))
                    .focusable(true)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .padding(SPACE_8)
                    .gap(SPACE_4)
                    .radius(exo_kit::RADIUS_SMALL)
                    .hover(exo_kit::hover_fill())
                    .press(exo_kit::pressed_fill())
                    .hover_motion(enter, exit)
                    .press_motion(enter, exit)
                    .motion(MOTION_FAST)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.today_open_note(&id, kind, tx))
                    .children(heading)
                    .child(
                        text(n.body.clone())
                            .key(format!("message-text-{}", n.id))
                            .font(type_label())
                            .color(FG)
                            .w_full()
                            .wrap_anywhere(),
                    ),
                exo_kit::RADIUS_SMALL,
            )
        }));
    let body = col()
        .key("message-card")
        .w_full()
        .child(
            col()
                .key("message-scroll")
                .w_full()
                .max_h(if single {
                    6.0 * type_label().line_height.max(type_label().size) + SPACE_16
                } else {
                    252.0
                })
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(rune::ScrollFade::feather(exo_kit::SPACE_24))
                .child(rows)
                .exo_scroll_bar(),
        )
        .child(
            row()
                .w_full()
                .px(SPACE_8)
                .pb(SPACE_8)
                .center_y()
                .justify_between()
                .child(
                    exo_kit::Btn::plain("today-notes-clear", "Clear")
                        .compact()
                        .pad_x(SPACE_12)
                        .icon(exo_kit::icon_trash(16.0, FG))
                        .aria_label("Clear notifications")
                        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                            s.today_close();
                            s.today.notes.clear();
                            s.today.held_unlock = None;
                            s.today.banner = None;
                            s.today.sync_banner_wake(tx);
                            tx.focus("nav-library", tx.by_keys());
                        })
                        .press_on_return(),
                )
                .children(s.today.notes.iter().any(|n| n.unread).then(|| {
                    exo_kit::Btn::plain("message-read", "Mark as read")
                        .compact()
                        .pad_x(SPACE_12)
                        .icon(exo_kit::icon_check(16.0, FG))
                        .on_press(|s: &mut AppState| {
                            s.read_discord_messages();
                            let live = s.today.banner.as_ref().map(|(id, _)| id.clone());
                            for n in &mut s.today.notes {
                                n.unread &= live.as_ref() == Some(&n.id);
                            }
                        })
                        .press_on_return()
                })),
        );
    shell
        .role("dialog")
        .label("Notifications")
        .focus_return(s.today.opener())
        .modal_tx(true, AppState::close_messages)
        .on_key_preview(|s: &mut AppState, ev, tx| {
            if !matches!(ev.key, rune::Key::Down | rune::Key::Up) {
                return false;
            }
            let keys: Vec<_> = card_notes(s)
                .map(|n| format!("message-row-{}", n.id))
                .collect();
            if keys.is_empty() {
                return false;
            }
            let index = keys.iter().position(|k| Some(k.as_str()) == tx.focused());
            let next = if ev.key == rune::Key::Down {
                index.map_or(0, |i| (i + 1).min(keys.len() - 1))
            } else {
                index.map_or(keys.len() - 1, |i| i.saturating_sub(1))
            };
            tx.focus(keys[next].clone(), true);
            true
        })
        .child(swap_content(body))
}

/// The height of the weather provider's mark in the panel's foot.
const CREDIT_MARK_H: f32 = 14.0;

/// The width left for a forecast day's temperature bar: the panel's inner width less the day's
/// name, its glyph, both temperatures and the gaps between them.
const RANGE_W: f32 = PANEL_W - 2.0 * SPACE_16 - (56.0 + GLYPH + 2.0 * 36.0 + 4.0 * SPACE_12);

/// A day's low-to-high span on the week's scale, as Apple Weather draws it; today's also marks
/// the temperature now.
fn range_bar(
    i: usize,
    (low, high): (f64, f64),
    (week_lo, week_hi): (f64, f64),
    now: Option<f64>,
) -> El {
    const H: f32 = 4.0;
    let span = (week_hi - week_lo).max(1.0);
    let at = |t: f64| (((t - week_lo) / span).clamp(0.0, 1.0) as f32) * RANGE_W;
    let x = at(low).min(RANGE_W - H);
    let seg_w = (at(high) - x).max(H);
    let mut bar = el()
        .key(format!("today-day-range-{i}"))
        .size(RANGE_W, H)
        .radius(H * 0.5)
        .fill(exo_kit::track_fill())
        .child(
            el().absolute(x, 0.0)
                .size(seg_w, H)
                .radius(H * 0.5)
                .fill(fg_secondary()),
        );
    if let Some(now) = now {
        const DOT: f32 = 6.0;
        let cx = at(now).clamp(DOT * 0.5, RANGE_W - DOT * 0.5);
        bar = bar.child(
            el().key("today-day-range-now")
                .absolute(cx - DOT * 0.5, (H - DOT) * 0.5)
                .size(DOT, DOT)
                .radius(DOT * 0.5)
                .fill(FG),
        );
    }
    bar
}

fn weather_block(s: &AppState, clock: &ClockText) -> Option<El> {
    let w = s.today.weather.as_ref()?;
    if s.today.weather_state != WeatherState::Ready {
        return None;
    }
    let now = &w.current;
    let utc = s.today.utc_labels;
    let at = if utc {
        w.fetched_at
    } else {
        crate::state::now_unix_ms()
    };
    let day = date_of(at, utc).day_index;
    let days = &w.days[w
        .days
        .partition_point(|d| date_of(d.at, utc).day_index < day)..];
    let today = days.first().filter(|d| date_of(d.at, utc).day_index == day);
    let big = TextStyle {
        size: 40.0,
        weight: 600.0,
        ..exo_kit::type_title()
    };
    let head = row()
        .key("today-now")
        .gap(SPACE_12)
        .center_y()
        .child(glyph_el(glyph_for(&now.condition, now.daylight), 40.0, FG))
        .child(
            text(degrees(now.temp))
                .key("today-now-temp")
                .font(type_tabular(big))
                .color(FG),
        )
        .child(
            col()
                .gap(exo_kit::SPACE_2)
                .min_w(0.0)
                .child(
                    text(condition_words(&now.condition))
                        .key("today-now-words")
                        .font(type_label())
                        .color(FG)
                        .truncate(),
                )
                .children(today.map(|d| {
                    text(format!("H {}  L {}", degrees(d.high), degrees(d.low)))
                        .key("today-now-range")
                        .font(type_tabular(type_detail()))
                        .color(exo_kit::glass::floating_ink(fg_secondary()))
                })),
        );
    // "Now" is the weather right now, as in the heading; the forecast's coming hours follow.
    let hour = |i: usize, label: String, glyph: Glyph, temp: f64| {
        col()
            .key(format!("today-hour-{i}"))
            .gap(SPACE_4)
            .items_center()
            .child(
                text(label)
                    .key(format!("today-hour-label-{i}"))
                    .font(type_detail())
                    .color(exo_kit::glass::floating_ink(fg_secondary())),
            )
            .child(glyph_el(glyph, GLYPH, FG))
            .child(
                text(degrees(temp))
                    .key(format!("today-hour-temp-{i}"))
                    .font(type_tabular(type_label()))
                    .color(FG),
            )
    };
    let hours = row()
        .key("today-hours")
        .w_full()
        .justify_between()
        .child(hour(
            0,
            "Now".to_owned(),
            glyph_for(&now.condition, now.daylight),
            now.temp,
        ))
        .children(
            w.hours
                .iter()
                .filter(|h| h.at > at)
                .take(5)
                .enumerate()
                .map(|(i, h)| {
                    hour(
                        i + 1,
                        hour_label(h.at, clock.twelve_hour, utc),
                        glyph_for(&h.condition, h.daylight),
                        h.temp,
                    )
                }),
        );
    let shown_days = &days[..days.len().min(5)];
    let week = shown_days
        .iter()
        .fold(None, |span: Option<(f64, f64)>, d| match span {
            Some((lo, hi)) => Some((lo.min(d.low), hi.max(d.high))),
            None => Some((d.low, d.high)),
        });
    let days =
        col()
            .key("today-days")
            .w_full()
            .gap(SPACE_4)
            .children(shown_days.iter().enumerate().map(|(i, d)| {
                row()
                    .key(format!("today-day-{i}"))
                    .w_full()
                    .h(24.0)
                    .center_y()
                    .gap(SPACE_12)
                    .child(
                        text(day_label(d.at, i == 0 && today.is_some(), utc))
                            .font(type_label())
                            .color(FG)
                            .w(56.0),
                    )
                    .child(glyph_el(glyph_for(&d.condition, true), GLYPH, FG))
                    .child(
                        row().w(36.0).justify_end().child(
                            text(degrees(d.low))
                                .font(type_tabular(type_label()))
                                .color(exo_kit::glass::floating_ink(fg_secondary())),
                        ),
                    )
                    .child(range_bar(
                        i,
                        (d.low, d.high),
                        week.unwrap_or((d.low, d.high)),
                        (i == 0 && today.is_some()).then_some(w.current.temp),
                    ))
                    .child(
                        row().w(36.0).justify_end().child(
                            text(degrees(d.high))
                                .font(type_tabular(type_label()))
                                .color(FG),
                        ),
                    )
            }));
    let credit_name = if w.attribution.name.is_empty() {
        "Weather".to_owned()
    } else {
        w.attribution.name.clone()
    };
    let legal = w.attribution.legal_url.clone();
    let foot = row()
        .key("today-weather-foot")
        .w_full()
        .center_y()
        .gap(SPACE_8)
        .child(
            text(if w.place.is_empty() {
                "Your location".to_owned()
            } else {
                w.place.clone()
            })
            .key("today-place")
            .font(type_detail())
            .color(exo_kit::glass::floating_ink(fg_secondary()))
            .truncate()
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            quiet_link("today-place-change", "Change", "Change the weather's city")
                .on_press(|s: &mut AppState| s.today_place_search(true)),
        )
        .children((!legal.is_empty()).then(|| {
            // Apple asks for its Weather mark beside the data, linked to its sources; the name
            // stands in until the mark has loaded.
            let mark = (!w.attribution.logo.is_empty())
                .then(|| {
                    s.remote_image_in_room(
                        &w.attribution.logo,
                        CREDIT_MARK_H * 8.0,
                        s.window_scale(),
                        s.current_cache_room(),
                    )
                })
                .flatten()
                .and_then(|img| {
                    let [iw, ih] = img.size()?;
                    (iw > 0 && ih > 0).then(|| (img, iw as f32 / ih as f32))
                });
            let open = move |s: &mut AppState| s.open_external_url(&legal);
            match mark {
                Some((img, aspect)) => exo_kit::focus_rings(
                    el().key("today-weather-credit")
                        .role("link")
                        .label(format!("{credit_name}, data sources"))
                        .focusable(true)
                        .hit()
                        .cursor(Cursor::Pointer)
                        .press_on_down()
                        .size(CREDIT_MARK_H * aspect, 24.0)
                        .center()
                        .child(
                            el().size(CREDIT_MARK_H * aspect, CREDIT_MARK_H)
                                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit),
                        )
                        .on_press(open),
                    exo_kit::RADIUS_SMALL,
                ),
                None => exo_kit::media_link(
                    "today-weather-credit",
                    credit_name.clone(),
                    format!("{credit_name}, data sources"),
                    type_detail(),
                    exo_kit::glass::floating_ink(fg_secondary()),
                )
                .on_press(open),
            }
        }));
    Some(
        col()
            .key("today-weather")
            .w_full()
            .gap(SPACE_16)
            .child(head)
            .child(hours)
            .child(days)
            .child(foot),
    )
}

fn quiet_link(key: &'static str, words: &'static str, name: &'static str) -> El {
    exo_kit::media_link(
        key,
        words,
        name,
        type_detail(),
        exo_kit::glass::floating_ink(fg_secondary()),
    )
}

fn weather_missing(s: &AppState) -> Option<El> {
    if (s.rpc.is_none() && s.today.source == ClockSource::Live)
        || s.today.weather_state == WeatherState::Unknown
        || (s.today.weather_state == WeatherState::Unavailable && s.today.weather_loading)
    {
        return Some(
            text(if s.today.weather_loading {
                "Checking weather…"
            } else {
                "Weather isn't available right now."
            })
            .font(type_detail())
            .color(exo_kit::glass::floating_ink(fg_secondary())),
        );
    }
    let (words, link) = match s.today.weather_state {
        WeatherState::NoLocation => (
            "Choose a city for the weather, or let Windows share this PC's location.",
            quiet_link(
                "today-place-choose",
                "Choose a city",
                "Choose a city for the weather",
            )
            .on_press(|s: &mut AppState| s.today_place_search(true)),
        ),
        WeatherState::Unavailable if s.today.weather.is_none() && !s.today.weather_loading => (
            "Weather isn't available right now.",
            quiet_link("today-weather-retry", "Try again", "Try the weather again")
                .on_press(|s: &mut AppState| s.today_refresh_weather(true)),
        ),
        WeatherState::Off => (
            "Weather is off.",
            quiet_link("today-weather-on", "Turn on", "Turn weather on")
                .on_press(|s: &mut AppState| s.today_set_place("auto", None)),
        ),
        _ => return None,
    };
    Some(
        col()
            .key("today-weather-missing")
            .w_full()
            .gap(SPACE_4)
            .child(
                text(words)
                    .font(type_detail())
                    .color(exo_kit::glass::floating_ink(fg_secondary()))
                    .wrap(),
            )
            .child(row().gap(SPACE_12).child(link).children(
                (s.today.weather_state == WeatherState::Unavailable).then(|| {
                    quiet_link("today-place-change", "Change", "Change the weather's city")
                        .on_press(|s: &mut AppState| s.today_place_search(true))
                }),
            )),
    )
}

fn place_search(s: &AppState) -> El {
    let field = exo_kit::search_field(
        "today-place-search",
        &s.today.place_query,
        "Search for a city",
    )
    .ground(if exo_kit::glass::liquid() {
        exo_kit::Ground::Glass
    } else {
        exo_kit::Ground::current()
    })
    .placeholder("Search for a city")
    .autofocus()
    .clear_key("today-place-search-clear")
    .clear_label("Clear the city search")
    .on_submit_tx(|s: &mut AppState, tx| {
        tx.cancel_wake(PLACE_WAKE);
        s.today_find_places();
    })
    .on_edit_with_change(
        |s: &mut AppState| &mut s.today.place_query,
        |s: &mut AppState, tx: &mut Tx| {
            s.today_supersede_places();
            if s.today.place_query.text.trim().chars().nth(1).is_some() {
                let at = tx.clock();
                s.today.place_typed_at = Some(at);
                tx.wake_at_key(PLACE_WAKE, at + PLACE_TYPING_SECS);
            } else {
                tx.cancel_wake(PLACE_WAKE);
            }
        },
    );
    let results = col()
        .key("today-places")
        .w_full()
        .gap(exo_kit::SPACE_2)
        .children(
            s.today
                .place_results
                .iter()
                .take(6)
                .enumerate()
                .map(|(i, place)| {
                    let chosen = place.clone();
                    let words = if place.detail.is_empty() {
                        place.name.clone()
                    } else {
                        format!("{}, {}", place.name, place.detail)
                    };
                    let (enter, exit) = hover_mark_anim();
                    exo_kit::focus_rings(
                        row()
                            .key(format!("today-place-{i}"))
                            .role("button")
                            .label(format!("Weather for {words}"))
                            .focusable(true)
                            .hit()
                            .cursor(Cursor::Pointer)
                            .press_on_down()
                            .w_full()
                            .min_h(36.0)
                            .px(SPACE_8)
                            .mx(-SPACE_8)
                            .gap(SPACE_8)
                            .center_y()
                            .radius(exo_kit::RADIUS_SMALL)
                            .hover(exo_kit::hover_fill())
                            .press(exo_kit::pressed_fill())
                            .hover_motion(enter, exit)
                            .press_motion(enter, exit)
                            .motion(MOTION_FAST)
                            .on_press(move |s: &mut AppState| {
                                s.today_set_place("place", Some(chosen.clone()))
                            })
                            .child(
                                text(place.name.clone())
                                    .font(type_label())
                                    .color(FG)
                                    .truncate(),
                            )
                            .child(
                                text(place.detail.clone())
                                    .font(type_detail())
                                    .color(exo_kit::glass::floating_ink(fg_secondary()))
                                    .truncate()
                                    .grow(1.0)
                                    .min_w(0.0),
                            ),
                        exo_kit::RADIUS_SMALL,
                    )
                }),
        );
    col()
        .key("today-place-search-block")
        .w_full()
        .gap(SPACE_8)
        .child(field)
        .child(results)
        .children(s.today.place_empty.as_ref().map(|query| {
            let words = if query.is_empty() {
                "City search isn't available right now.".to_owned()
            } else {
                format!("No places match \u{201C}{query}\u{201D}.")
            };
            text(words)
                .key("today-places-empty")
                .font(type_detail())
                .color(exo_kit::glass::floating_ink(fg_secondary()))
                .wrap()
        }))
        .child(
            row()
                .w_full()
                .gap(SPACE_12)
                .center_y()
                .child(
                    quiet_link(
                        "today-place-auto",
                        "Use this PC's location",
                        "Use this PC's location for the weather",
                    )
                    .on_press(|s: &mut AppState| s.today_set_place("auto", None)),
                )
                .child(
                    quiet_link("today-place-off", "Turn off", "Turn weather off")
                        .on_press(|s: &mut AppState| s.today_set_place("off", None)),
                )
                .child(el().grow(1.0))
                .child(
                    quiet_link("today-place-cancel", "Done", "Close the city search")
                        .on_press(|s: &mut AppState| s.today_place_search(false)),
                ),
        )
}

pub(crate) fn can_allow_discord(s: &AppState) -> bool {
    use crate::discord_voice::VoiceLink;
    let voice = &s.discord_voice;
    let offer = match voice.link {
        VoiceLink::Ready => !voice.notifications,
        VoiceLink::Unlinked => true,
        VoiceLink::Linking | VoiceLink::Off => false,
    };
    offer && s.discord_host.hosting() && s.rpc.is_some()
}

fn relative(at_ms: i64, now_ms: i64) -> String {
    let mins = (now_ms - at_ms).max(0) / 60_000;
    match mins {
        0 => "now".into(),
        1..=59 => format!("{mins}m"),
        _ if mins < 24 * 60 => format!("{}h", mins / 60),
        _ => format!("{}d", mins / (24 * 60)),
    }
}

pub fn panel_layers(s: &AppState, cx: &rune::Cx<AppState>) -> Option<El> {
    if !s.today.open {
        return None;
    }
    let clock = s.today.clock.as_ref()?;
    if cx.layout(TODAY_KEY).is_none() {
        return Some(
            el().key("today-dismiss")
                .size(0.0, 0.0)
                .on_mount(|s: &mut AppState, _| s.today_close()),
        );
    }
    let body = col()
        .w_full()
        .padding(SPACE_16)
        .gap(SPACE_16)
        .child(
            text(clock.date.clone())
                .key("today-date")
                .font(type_panel_title())
                .color(FG),
        )
        .children(s.today.save_failed.then(|| {
            text("Couldn't save the weather setting. Try again.")
                .key("today-place-error")
                .font(type_detail())
                .color(exo_kit::glass::floating_ink(fg_secondary()))
                .wrap()
        }))
        .children(if s.today.saving_place {
            Some(
                text("Saving weather setting…")
                    .font(type_detail())
                    .color(exo_kit::glass::floating_ink(fg_secondary())),
            )
        } else if s.today.place_search {
            Some(place_search(s))
        } else {
            weather_block(s, clock).or_else(|| weather_missing(s))
        });
    Some(
        exo_kit::floating_panel("today-panel", PANEL_W)
            .anchored(TODAY_KEY, rune::Side::Bottom, rune::Align::End, SPACE_8)
            .role("dialog")
            .label("Today")
            .focus_return(TODAY_KEY)
            .modal(true, AppState::today_close)
            .child(
                col()
                    .key("today-scroll")
                    .w_full()
                    .max_h((cx.window_size().1 - exo_kit::TOP_BAR_ROOM_INSET).max(1.0))
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(body)
                    .exo_scroll_bar(),
            ),
    )
}

impl AppState {
    pub fn close_messages(&mut self, tx: &mut Tx) {
        self.today_close();
        tx.focus(self.today.opener(), tx.by_keys() || tx.focus_visible());
    }

    pub fn read_discord_messages(&mut self) {
        if self.today.messages_open {
            self.today_close();
        }
        if banner_note(self).is_some_and(|note| note.kind == NoteKind::Discord) {
            self.today.banner = None;
            self.today.banner_hover = false;
        }
        self.today.banner_focus = false;
        for n in &mut self.today.notes {
            if n.kind == NoteKind::Discord {
                n.unread = false;
            }
        }
        self.release_held_unlock();
    }

    pub fn today_close(&mut self) {
        self.today.messages_open = false;
        self.today.open = false;
        self.today.arrivals = 0;
        self.today.notes.truncate(NOTES_MAX);
        self.today.save_failed = false;
        self.today_place_search(false);
    }

    pub fn today_toggle(&mut self) {
        if self.today.open {
            self.today_close();
            return;
        }
        self.today.open = true;
        self.today_place_search(false);
        self.close_context_menu();
        self.today.banner = None;
        self.today.banner_hover = false;
        self.today_refresh_weather(false);
    }

    /// Once a poll: the clock (woken when the minute turns), the forecast (every 15 minutes) and the
    /// banner's time in the bar. Returns true when something on screen changed.
    pub fn tick_today(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        self.place_banner(tx);
        if !self.window_visible {
            self.today.sync_banner_wake(tx);
            if self.today.clock_due != 0.0 {
                self.today.clock_due = 0.0;
                tx.cancel_wake(CLOCK_WAKE);
                tx.cancel_wake(WEATHER_WAKE);
                tx.cancel_wake(PLACE_WAKE);
                tx.cancel_wake(FREE_WAKE);
            }
            return false;
        }
        if self.today.source == ClockSource::Live && now >= self.today.clock_due {
            self.today.clock_due = now + 60.0;
            if let Some((clock, until)) = read_clock() {
                self.today.clock_due = now + until;
                if self.today.clock.as_ref() != Some(&clock) {
                    self.today.clock = Some(clock);
                    changed = true;
                }
            }
            tx.wake_at_key(CLOCK_WAKE, self.today.clock_due);
        }
        if self.rpc.is_some()
            && (self.today.weather_state != WeatherState::Off || self.today.weather_asked.is_none())
            && !self.today.weather_loading
            && !self.today.saving_place
        {
            let due = self
                .today
                .weather_asked
                .map_or(0.0, |t| t + WEATHER_EVERY_SECS);
            if now >= due {
                self.today_refresh_weather(false);
            } else {
                tx.wake_at_key(WEATHER_WAKE, due);
            }
        }
        if self.rpc.is_some() && self.today.free_notices && !self.today.free_loading {
            let due = self.today.free_due.unwrap_or(0.0);
            if now >= due {
                self.today_refresh_free_games();
            } else {
                tx.wake_at_key(FREE_WAKE, due);
            }
        }
        if let Some(at) = self.today.place_typed_at {
            if now >= at + PLACE_TYPING_SECS {
                self.today.place_typed_at = None;
                self.today_find_places();
                changed = true;
            } else {
                tx.wake_at_key(PLACE_WAKE, at + PLACE_TYPING_SECS);
            }
        }
        if let Some((_, until)) = self.today.banner {
            if self.today.peek_until.is_some_and(|due| now >= due) {
                self.today.peek_until = None;
                changed |= self.today.extra.get() > 0.0 && !self.today.held();
            }
            let discord = banner_note(self).is_some_and(|n| n.kind == NoteKind::Discord);
            if self.top_bar_hidden()
                || (!discord && !self.chrome.banner_fits.get())
                || (!self.today.held() && now >= until + self.today.extra.get())
            {
                self.today.banner = None;
                self.today.banner_hover = false;
                if discord && !self.effective_reduce_motion() {
                    tx.animated();
                }
                changed = true;
            }
        }
        if self.release_held_unlock_at(now) {
            changed = true;
        }
        self.today.sync_banner_wake(tx);
        changed
    }

    pub fn today_refresh_weather(&mut self, force: bool) {
        #[cfg(windows)]
        {
            if self.rpc.is_none() || self.today.weather_loading || self.today.saving_place {
                return;
            }
            self.today.weather_asked = Some(self.clock_secs());
            self.today.weather_loading = true;
            let seq = self.today.weather_seq;
            self.call_current_host(
                exo_rpc::METHOD_WEATHER_GET,
                json!({ "force": force }),
                move |s: &mut AppState, reply: Result<WeatherReply, String>| {
                    if s.today.weather_seq != seq {
                        return;
                    }
                    s.today.weather_loading = false;
                    s.apply_weather_reply(reply.ok());
                },
            );
        }
        #[cfg(not(windows))]
        let _ = force;
    }

    /// The host handles cache freshness. Preserve a forecast on transport failure, but
    /// respect an explicit "unavailable" or "noLocation" even though both carry ok: false.
    pub fn apply_weather_reply(&mut self, reply: Option<WeatherReply>) {
        let Some(reply) = reply else {
            if self.today.weather.is_none() {
                self.today.weather_state = WeatherState::Unavailable;
            }
            return;
        };
        self.today.weather_mode = reply.mode;
        self.today.weather_place = reply.place;
        match reply.state.as_str() {
            "ready" if reply.weather.is_some() => {
                self.today.weather_state = WeatherState::Ready;
                self.today.weather = reply.weather;
            }
            _ => {
                self.today.weather_state = match reply.state.as_str() {
                    "off" => WeatherState::Off,
                    "noLocation" => WeatherState::NoLocation,
                    _ => WeatherState::Unavailable,
                };
                self.today.weather = None;
            }
        }
    }

    pub fn today_refresh_free_games(&mut self) {
        #[cfg(windows)]
        {
            if self.rpc.is_none() || self.today.free_loading {
                return;
            }
            self.today.free_loading = true;
            self.today.free_due = Some(self.clock_secs() + FREE_RETRY_SECS);
            self.call_current_host(
                exo_rpc::METHOD_FREE_GAMES_GET,
                json!({ "force": false }),
                |s: &mut AppState, reply: Result<FreeGamesReply, String>| {
                    s.today.free_loading = false;
                    s.apply_free_games_reply(reply.ok());
                },
            );
        }
    }

    /// What Epic gives away right now. A game the host has not announced yet becomes one
    /// notification, once; the host is told so the next start does not repeat it.
    pub fn apply_free_games_reply(&mut self, reply: Option<FreeGamesReply>) {
        let now = self.clock_secs();
        let Some(reply) = reply else {
            self.today.free_due = Some(now + FREE_RETRY_SECS);
            return;
        };
        self.today.free_notices = reply.enabled;
        if reply.state != "ready" {
            self.today.free_games.clear();
            self.today.free_due = Some(now + FREE_RETRY_SECS);
            return;
        }
        let now_ms = crate::state::now_unix_ms();
        let wait = (reply.next_check_at - now_ms) as f64 / 1000.0;
        self.today.free_due = Some(now + wait.max(60.0));
        self.today.free_games = reply.now;
        let twelve_hour = self.today.clock.as_ref().is_none_or(|c| c.twelve_hour);
        let mut told = Vec::new();
        for game in self.today.free_games.clone() {
            if !game.fresh || self.today.free_told.contains(&game.id) {
                continue;
            }
            self.today_post(Note {
                id: format!("free-{}-{}", game.store, game.id),
                kind: NoteKind::FreeGame,
                unread: false,
                title: game.title.clone(),
                body: format!(
                    "Free on Epic until {}",
                    until_label(game.ends_at, now_ms, twelve_hour, self.today.utc_labels)
                ),
                icon: String::new(),
                channel: String::new(),
                at_ms: now_ms,
            });
            told.push(game.id);
        }
        if told.is_empty() {
            return;
        }
        self.today.free_told.extend(told.iter().cloned());
        #[cfg(windows)]
        self.call_current_host(
            exo_rpc::METHOD_FREE_GAMES_SEEN,
            json!({ "ids": told }),
            |_: &mut AppState, _: Result<Value, String>| {},
        );
    }

    pub fn today_set_free_notices(&mut self, on: bool) {
        if self.today.free_saving || self.today.free_notices == on {
            return;
        }
        self.today.free_save_failed = false;
        #[cfg(windows)]
        if self.rpc.is_some() {
            self.today.free_saving = true;
            self.call_current_host(
                exo_rpc::METHOD_FREE_GAMES_SET,
                json!({ "enabled": on }),
                move |s: &mut AppState, reply: Result<Value, String>| {
                    s.today.free_saving = false;
                    let saved =
                        reply.is_ok_and(|v| v.get("ok").and_then(Value::as_bool) == Some(true));
                    s.today.free_save_failed = !saved;
                    if saved {
                        s.today.free_notices = on;
                        s.today.free_games.clear();
                        s.today.free_due = None;
                    }
                },
            );
            return;
        }
        self.today.free_save_failed = true;
    }

    /// A notification arrives: it joins the list and opens in the bar while Exo is on screen.
    pub fn today_post(&mut self, note: Note) -> bool {
        let kind = note.kind;
        let id = note.id.clone();
        if !self.today_keep(note) {
            return false;
        }
        let island_busy = self.window_visible
            && self.chrome.window_focused
            && (self.discord_host.can_draw_call() || discord_waiting(self));
        if kind == NoteKind::Achievement && island_busy {
            self.today.held_unlock = Some(id);
            return true;
        }
        if self.today.messages_open {
            return true;
        }
        if self.window_visible && !self.top_bar_hidden() {
            if kind == NoteKind::Achievement {
                self.today.held_unlock = None;
            }
            if self.today.banner.is_none() {
                self.today.preview_hover = false;
                self.today.banner_hover = false;
            }
            self.today.present(id, self.clock_secs());
        }
        true
    }

    pub(crate) fn release_held_unlock(&mut self) -> bool {
        self.release_held_unlock_at(self.clock_secs())
    }

    fn release_held_unlock_at(&mut self, now: f64) -> bool {
        let Some(id) = self.today.held_unlock.clone() else {
            return false;
        };
        let Some(at_ms) = self
            .today
            .notes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.at_ms)
        else {
            self.today.held_unlock = None;
            return false;
        };
        if crate::state::now_unix_ms().saturating_sub(at_ms) > 10 * 60 * 1000 {
            self.today.held_unlock = None;
            return false;
        }
        if self.today.messages_open || self.discord_host.can_draw_call() || discord_waiting(self) {
            return false;
        }
        if !self.window_visible || self.top_bar_hidden() || !self.chrome.banner_fits.get() {
            return false;
        }
        self.today.held_unlock = None;
        if self.today.banner.is_none() {
            self.today.banner_hover = false;
        }
        self.today.present(id, now);
        true
    }

    fn today_keep(&mut self, mut note: Note) -> bool {
        if note.title.trim().is_empty() || self.today.notes.iter().any(|n| n.id == note.id) {
            return false;
        }
        note.unread = true;
        self.today.measure.get_mut().take();
        self.today.notes.push_front(note);
        if self.today.messages_open {
            // Keep every row reachable in the open scroll view. The history limit applies on
            // close, when evicting the oldest row can't move a target.
            self.today.arrivals += 1;
        } else {
            self.today.notes.truncate(NOTES_MAX);
        }
        true
    }

    pub fn today_ready_note(&mut self, game_id: &str, title: &str) -> bool {
        let id = format!("download-{game_id}");
        let at_ms = crate::state::now_unix_ms();
        if let Some(i) = self.today.notes.iter().position(|n| n.id == id) {
            if at_ms - self.today.notes[i].at_ms < 60_000 {
                return false;
            }
            self.today.notes.remove(i);
            if i < self.today.arrivals {
                self.today.arrivals -= 1;
            }
        }
        self.today_post(Note {
            id,
            kind: NoteKind::Download,
            unread: false,
            title: crate::library::display_title(title).into_owned(),
            body: "Ready to play".into(),
            icon: String::new(),
            channel: String::new(),
            at_ms,
        })
    }

    /// Discord's word of a message (`discord.host.notification`).
    pub fn today_discord_note(&mut self, data: &Value) -> bool {
        let Ok(n) = serde_json::from_value::<exo_rpc::DiscordNotification>(data.clone()) else {
            return false;
        };
        let icon = if exo_rpc::remote_art::is_discord_avatar(&n.icon) {
            n.icon
        } else {
            String::new()
        };
        self.today_post(Note {
            id: if n.id.is_empty() {
                format!("discord-{}", n.at)
            } else {
                format!("discord-{}", n.id)
            },
            kind: NoteKind::Discord,
            unread: false,
            title: n.title,
            body: n.body,
            icon,
            // Discord ids are decimal digits; anything else is dropped, never sent back to it.
            channel: if is_discord_id(&n.channel_id) {
                n.channel_id
            } else {
                String::new()
            },
            at_ms: if n.at > 0 {
                n.at
            } else {
                crate::state::now_unix_ms()
            },
        })
    }

    pub fn today_achievement_note(&mut self, ev: &exo_rpc::AchievementUnlockedEvent) -> bool {
        let name = ev.name.trim();
        if name.is_empty() || ev.held {
            return false;
        }
        let game = ev.game.trim();
        self.today_post(Note {
            id: format!("achievement-{game}-{name}"),
            kind: NoteKind::Achievement,
            unread: false,
            title: name.to_owned(),
            body: game.to_owned(),
            icon: ev
                .icon
                .as_deref()
                .filter(|url| exo_rpc::remote_art::is_allowed_https(url))
                .unwrap_or_default()
                .to_owned(),
            channel: String::new(),
            at_ms: crate::state::now_unix_ms(),
        })
    }

    pub fn today_shows_unlock(&self, ev: &exo_rpc::AchievementUnlockedEvent) -> bool {
        self.window_visible
            && self.chrome.window_focused
            && self.chrome.banner_fits.get()
            && !self.top_bar_hidden()
            && !self.discord_host.can_draw_call()
            && banner_note(self).is_some_and(|note| {
                note.kind == NoteKind::Achievement
                    && note.title == ev.name.trim()
                    && note.body == ev.game.trim()
            })
    }

    #[cfg(windows)]
    fn today_show_discord_channel(&mut self, channel: String) {
        if self.rpc.is_none() {
            return;
        }
        self.call_host_async::<Value, _>(
            "discord.host.channel",
            serde_json::json!({ "channelId": channel }),
            |_: &mut AppState, _: Result<Value, String>| {},
        );
    }

    #[cfg(not(windows))]
    fn today_show_discord_channel(&mut self, _channel: String) {}

    fn place_banner(&mut self, tx: &mut Tx) {
        let left = self.today.drawn_left.get();
        if self.today.anchor_left != left {
            self.today.anchor_left = left;
            if self.today.banner_hover || self.today.preview_hover {
                self.today.preview_hover = false;
                self.release_banner_hover(tx);
            }
        }
    }

    pub fn today_banner_hover(&mut self, inside: bool, tx: &mut Tx) {
        if inside {
            self.today.anchor_left = self.today.drawn_left.get();
            self.today.banner_hover = true;
            self.today.sync_banner_wake(tx);
        } else if self.today.banner_hover {
            self.release_banner_hover(tx);
        }
    }

    fn release_banner_hover(&mut self, tx: &mut Tx) {
        self.today.banner_hover = false;
        let floor = self.clock_secs().max(tx.clock()) + 2.0;
        if let Some((_, until)) = self.today.banner.as_mut() {
            *until = until.max(floor - self.today.extra.get());
        }
        self.today.sync_banner_wake(tx);
    }

    fn today_finish_note(&mut self, id: &str) {
        self.today.banner = None;
        self.today.banner_hover = false;
        if self.today.held_unlock.as_deref() == Some(id) {
            self.today.held_unlock = None;
        }
        if let Some(note) = self.today.notes.iter_mut().find(|n| n.id == id) {
            note.unread = false;
        }
        self.today_close();
    }

    pub(crate) fn today_finish_conversation(&mut self, id: &str, channel: String) {
        if self.room != Room::Discord {
            return;
        }
        self.today_finish_note(id);
        if !channel.is_empty() {
            self.today_show_discord_channel(channel);
        }
        self.release_held_unlock();
    }

    pub fn today_open_note(&mut self, id: &str, kind: NoteKind, tx: &mut Tx) {
        use crate::captures_viewer::{Destination, PendingNav};
        if kind == NoteKind::Discord {
            let channel = self
                .today
                .notes
                .iter()
                .find(|n| n.id == id)
                .map(|n| n.channel.clone())
                .unwrap_or_default();
            self.request_destination(
                Destination::Nav(PendingNav::DiscordMessage {
                    id: id.to_owned(),
                    channel,
                }),
                Some(tx),
            );
            return;
        }
        if kind == NoteKind::FreeGame {
            let page = self
                .today
                .free_games
                .iter()
                .find(|game| id == format!("free-{}-{}", game.store, game.id))
                .map_or_else(|| FREE_STORE_PAGE.to_owned(), |game| game.url.clone());
            self.today_finish_note(id);
            self.open_external_url(&page);
            return;
        }
        self.today_finish_note(id);
        self.switch_room_guarded(Room::Library, false, Some(tx));
        if kind == NoteKind::Download
            && let Some(game) = id.strip_prefix("download-")
        {
            self.select_game_in_library(game, Some(tx));
        }
    }
    pub fn today_place_search(&mut self, open: bool) {
        self.today.place_search = open;
        if !open {
            self.today.place_query = rune::TextEdit::default();
            self.today_reset_places();
        }
    }

    fn today_reset_places(&mut self) {
        self.today.place_seq = self.today.place_seq.wrapping_add(1);
        self.today.place_results.clear();
        self.today.place_empty = None;
        self.today.place_typed_at = None;
    }

    /// A newer search is on its way: answers to older ones are dropped, but the list on screen
    /// stays until the new answer replaces it, so it doesn't collapse at every keystroke.
    fn today_supersede_places(&mut self) {
        self.today.place_seq = self.today.place_seq.wrapping_add(1);
        self.today.place_empty = None;
        self.today.place_typed_at = None;
        if self.today.place_query.text.trim().chars().nth(1).is_none() {
            self.today.place_results.clear();
        }
    }

    pub fn today_find_places(&mut self) {
        self.today_supersede_places();
        if !self.today.open || !self.today.place_search {
            return;
        }
        let query = self.today.place_query.text.trim().to_owned();
        let seq = self.today.place_seq;
        if query.chars().nth(1).is_none() {
            return;
        }
        if self.rpc.is_none() {
            self.today.place_empty = Some(String::new());
            return;
        }
        #[cfg(windows)]
        self.call_current_host(
            exo_rpc::METHOD_WEATHER_PLACES,
            json!({ "query": query }),
            move |s: &mut AppState, reply: Result<exo_rpc::WeatherPlacesReply, String>| {
                if s.today.place_seq != seq {
                    return;
                }
                match reply.ok().filter(|r| r.ok) {
                    Some(r) => {
                        s.today.place_empty = r.places.is_empty().then(|| query.clone());
                        s.today.place_results = r.places;
                    }
                    None => {
                        s.today.place_results.clear();
                        s.today.place_empty = Some(String::new());
                    }
                }
            },
        );
    }

    /// Where the weather comes from: "auto" (this PC's location), "place" (a chosen city) or "off".
    pub fn today_set_place(&mut self, mode: &str, place: Option<WeatherPlace>) {
        if self.today.saving_place {
            return;
        }
        if self.rpc.is_none() {
            self.today.save_failed = true;
            return;
        }
        #[cfg(windows)]
        {
            self.today.save_failed = false;
            self.today.saving_place = true;
            self.today.place_typed_at = None;
            self.today.weather_seq = self.today.weather_seq.wrapping_add(1);
            self.today.weather_loading = false;
            let mode = mode.to_owned();
            let mut params = json!({ "mode": mode });
            if let Some(p) = &place {
                params["place"] =
                    json!({ "name": p.name, "detail": p.detail, "lat": p.lat, "lon": p.lon });
            }
            self.call_current_host(
                exo_rpc::METHOD_WEATHER_SET_PLACE,
                params,
                move |s: &mut AppState, reply: Result<Value, String>| {
                    s.today.saving_place = false;
                    if !reply.is_ok_and(|r| r["ok"] == true) {
                        s.today.save_failed = true;
                        return;
                    }
                    s.today_place_search(false);
                    s.today.weather = None;
                    s.today.weather_mode = mode;
                    s.today.weather_place = place;
                    s.today.weather_asked = Some(s.clock_secs());
                    if s.today.weather_mode == "off" {
                        s.today.weather_state = WeatherState::Off;
                    } else {
                        s.today.weather_state = WeatherState::Unknown;
                        s.today_refresh_weather(true);
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (mode, place);
    }

    pub fn today_disconnected(&mut self) {
        self.today.free_loading = false;
        self.today.free_due = None;
        self.today.free_save_failed |= self.today.free_saving;
        self.today.free_saving = false;
        self.today.weather_loading = false;
        self.today.weather_asked = None;
        self.today.save_failed |= self.today.saving_place;
        self.today.saving_place = false;
        if self.today.place_search && !self.today.place_query.text.is_empty() {
            self.today_reset_places();
            self.today.place_empty = Some(String::new());
        }
    }

    /// Asks Discord (in its own window, in the Discord room) to let its messages reach Exo.
    pub fn today_allow_discord(&mut self, tx: &mut Tx) {
        if !can_allow_discord(self) {
            return;
        }
        self.today_close();
        self.close_context_menu();
        if !self.switch_room_guarded(Room::Discord, false, Some(tx)) {
            return;
        }
        #[cfg(windows)]
        {
            let prior = self.discord_voice.link;
            self.discord_voice.link = crate::discord_voice::VoiceLink::Linking;
            self.call_current_host::<Value, _>(
                "discord.host.voice.link",
                json!({}),
                move |s: &mut AppState, reply: Result<Value, String>| {
                    if !reply.is_ok_and(|r| r["ok"] == true)
                        && s.discord_voice.link == crate::discord_voice::VoiceLink::Linking
                    {
                        s.discord_voice.link = prior;
                        s.discord_voice.pending = None;
                    }
                },
            );
        }
    }
}
