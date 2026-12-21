//! The top bar's Today capsule and activity pill: the weather the host reads from Apple WeatherKit (places from
//! Apple Maps), and the live Discord call and notifications from the host's link to Discord's local API.

use serde::Deserialize;

pub const METHOD_WEATHER_GET: &str = "weather.get";
pub const METHOD_WEATHER_PLACES: &str = "weather.places";
pub const METHOD_WEATHER_SET_PLACE: &str = "weather.setPlace";
pub const EVENT_DISCORD_NOTIFICATION: &str = "discord.host.notification";
pub const METHOD_FREE_GAMES_GET: &str = "freeGames.get";
pub const METHOD_FREE_GAMES_SEEN: &str = "freeGames.seen";
pub const METHOD_FREE_GAMES_SET: &str = "freeGames.set";

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherPlace {
    pub name: String,
    pub detail: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherNow {
    pub temp: f64,
    pub feels_like: f64,
    /// WeatherKit's condition code, verbatim ("MostlyCloudy").
    pub condition: String,
    pub daylight: bool,
    pub humidity: f64,
    pub wind: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherHour {
    /// Unix milliseconds.
    pub at: i64,
    pub temp: f64,
    pub condition: String,
    pub daylight: bool,
    pub precip_chance: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherDay {
    /// Unix milliseconds of the day's start.
    pub at: i64,
    pub high: f64,
    pub low: f64,
    pub condition: String,
    pub precip_chance: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherAttribution {
    pub name: String,
    pub legal_url: String,
    /// The provider's logo for dark grounds.
    pub logo: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Weather {
    pub place: String,
    /// "F" or "C", from the PC's region.
    pub unit: String,
    pub fetched_at: i64,
    pub current: WeatherNow,
    /// The next 12 hours.
    pub hours: Vec<WeatherHour>,
    /// Today and the next 6 days.
    pub days: Vec<WeatherDay>,
    pub attribution: WeatherAttribution,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherReply {
    pub ok: bool,
    /// "ready", "noLocation", "off" or "unavailable".
    pub state: String,
    /// "auto", "place" or "off".
    pub mode: String,
    pub place: Option<WeatherPlace>,
    pub weather: Option<Weather>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FreeGame {
    pub id: String,
    pub store: String,
    pub title: String,
    pub url: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub fresh: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FreeGamesReply {
    pub ok: bool,
    pub state: String,
    pub enabled: bool,
    pub now: Vec<FreeGame>,
    pub next_check_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherPlacesReply {
    pub ok: bool,
    pub places: Vec<WeatherPlace>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordCallChannel {
    pub id: String,
    pub name: String,
    /// The server's name; empty for a direct or group call.
    pub guild: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordCallPerson {
    pub id: String,
    pub name: String,
    /// An https://cdn.discordapp.com avatar address.
    pub avatar: String,
    pub speaking: bool,
    pub mute: bool,
    pub deaf: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiscordNotification {
    pub id: String,
    pub title: String,
    pub body: String,
    /// An https://cdn.discordapp.com address, or empty.
    pub icon: String,
    pub channel_id: String,
    /// Unix milliseconds.
    pub at: i64,
}
