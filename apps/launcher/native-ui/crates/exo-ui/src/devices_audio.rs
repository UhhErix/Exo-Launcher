use crate::notice::{NoticeActionKind, NoticeActionSpec, RichNoticeSpec};
use crate::state::{AppState, HostStatus, NoticeTone};
use exo_kit::{
    BadgeTone, Btn, CARD_PAD_X, CARD_PAD_Y, ExoScrollBar, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
    IconBtn, ListRow, MENU_ROW_MIN_H, MENU_ROW_PAD_X, PAGE_GAP, RADIUS_PANEL, RADIUS_PILL,
    RADIUS_SMALL, ROW_PAD_X, ROW_PAD_Y, ROW_PRESS_SCALE, SPRING_BASE, SPRING_FLIGHT, SPRING_QUICK,
    Switch, TRANSPARENT, amoled_card, bad, card_border, controls, divider, fg_faint, fg_muted,
    focus_ring_color, glass_still_control_fill, hairline, hover_fill, icon_check,
    icon_chevron_down, icon_chevron_left, icon_chevron_up, icon_heart, icon_search, list_card,
    page_frame, pressed_fill, selected_fill, slider_drag_fraction, slider_range, slider_track,
    status_badge, type_body, type_read, type_small,
};
use exo_rpc::{
    ActionResult, AudioFormatOption, AudioFormatsReply, AudioReadReply, DevicesImageReply,
    EqHeadphone, EqHeadphonesReply, EqStateReply, METHOD_AUDIO_FORMATS, METHOD_AUDIO_READ,
    METHOD_AUDIO_SET_FORMAT, METHOD_AUDIO_SET_MUTE, METHOD_AUDIO_SET_VOLUME, METHOD_DEVICES_IMAGE,
    METHOD_EQ, METHOD_EQ_HEADPHONES, PeripheralCard, PeripheralPort,
};
use rune::{
    Cursor, El, Key, Phase, ScrollFade, ScrollSpec, SurfaceFit, TextEdit, col, edit_access, el,
    row, text, text_input,
};
use serde_json::{Map, Value, json};

pub const SYSTEM_EQ_DRM_DISCLOSURE: &str = "Some protected audio playback (DRM streams) may not play while system-wide EQ is on. You can turn it off any time.";
pub const SYSTEM_EQ_REENABLE_NOTICE_KEY: &str = "exo-eq-reenable";

#[derive(Debug, Clone, Default)]
pub struct AudioEqUiState {
    pub eq: Option<EqStateReply>,
    pub eq_load_error: Option<String>,
    pub eq_busy_row: Option<String>,
    pub eq_row_error: Option<(String, String)>,
    pub eq_seq: u64,
    pub system_eq_disclosure_open: bool,
    pub launch_eq_health_checked: bool,
    pub headphone_picker_open: bool,
    pub headphone_query: TextEdit,
    pub headphones_list: Option<Vec<EqHeadphone>>,
    pub headphones_loading: bool,
    pub headphones_failed: bool,
    pub output_formats: Option<AudioFormatsReply>,
    pub mic_formats: Option<AudioFormatsReply>,
    pub open_picker: Option<String>,
    pub output_volume_error: Option<String>,
    pub output_mute_error: Option<String>,
    pub output_format_error: Option<String>,
    pub mic_volume_error: Option<String>,
    pub mic_mute_error: Option<String>,
    pub mic_format_error: Option<String>,
    pub dragging_output_vol: Option<i32>,
    pub dragging_mic_vol: Option<i32>,
    pub audio_change_gen: u64,
    pub last_audio_poll: f64,
    pub last_eq_poll: f64,
}

impl AudioEqUiState {
    pub fn demo() -> Self {
        let hp = EqHeadphone {
            id: "sennheiser-hd-600".into(),
            name: "Sennheiser HD 600".into(),
            source: "oratory1990".into(),
            form: "over-ear".into(),
        };
        Self {
            eq: Some(EqStateReply {
                ok: true,
                message: None,
                apo: exo_rpc::EqApoState {
                    installed: true,
                    installing: false,
                    version: Some("1.4.2".into()),
                    on_output: true,
                    restart: false,
                    effects_off: false,
                    outputs: 1,
                    installer_version: "1.4.2".into(),
                    native_available: true,
                    system_eq_enabled: false,
                    drm_disclosure_accepted: false,
                    needs_reenable: false,
                    reenable_reason: None,
                    protected_audio_dg_disabled: false,
                },
                on: true,
                comparing: false,
                output: Some(exo_rpc::EqOutputInfo {
                    name: Some("Headphones".into()),
                }),
                headphone: Some(hp),
                sound: "flat".into(),
                custom: Vec::new(),
                preamp: -4.2,
                playing: None,
                games: Vec::new(),
                library: Vec::new(),
                night: exo_rpc::EqNightState {
                    on: false,
                    now: false,
                    source: "windows_night_light".into(),
                },
                others: Vec::new(),
                guess: None,
                lucid_plays: false,
            }),
            output_formats: Some(AudioFormatsReply {
                ok: true,
                current: Some("2-48000-24".into()),
                formats: vec![
                    AudioFormatOption {
                        key: "2-48000-24".into(),
                        rate: 48_000,
                        bits: 24,
                        container: 32,
                        channels: 2,
                    },
                    AudioFormatOption {
                        key: "2-96000-24".into(),
                        rate: 96_000,
                        bits: 24,
                        container: 32,
                        channels: 2,
                    },
                ],
                message: None,
            }),
            ..Self::default()
        }
    }
}

pub fn port_words(port: &PeripheralPort) -> String {
    let hubs = if port.hubs == 1 {
        "a hub".to_string()
    } else {
        format!("{} hubs", port.hubs)
    };
    match port.r#where.as_deref() {
        Some("cpu") => {
            if port.hubs > 0 {
                format!("Processor’s own USB, through {hubs}")
            } else {
                "Processor’s own USB".into()
            }
        }
        Some("chipset") => {
            if port.hubs > 0 {
                format!("Through {hubs} and the chipset")
            } else {
                "Through the chipset".into()
            }
        }
        Some("addin") => {
            if port.hubs > 0 {
                format!("Through {hubs} and an extra USB chip")
            } else {
                "On an extra USB chip".into()
            }
        }
        Some("dock") => "Through a dock".into(),
        Some("bluetooth") => "Bluetooth".into(),
        _ => "Unknown".into(),
    }
}

pub fn port_short(port: &PeripheralPort) -> Option<String> {
    let via = if port.hubs > 0 { " via hub" } else { "" };
    match port.r#where.as_deref() {
        Some("cpu") => Some(format!("Processor USB{via}")),
        Some("chipset") => Some(format!("Motherboard chipset USB{via}")),
        Some("addin") => Some(format!("Add-in card USB{via}")),
        Some("dock") => Some("Dock".into()),
        _ => None,
    }
}

pub(crate) fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub(crate) fn format_local_datetime_with_zone(
    iso: &str,
    zone: fn(i64) -> exo_rpc::local_time::LocalDate,
) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if let Some(secs) = exo_rpc::local_time::iso_to_epoch_secs(iso) {
        let local = zone(secs);
        if let Some(mon) = MONTHS.get(local.month.saturating_sub(1) as usize) {
            return format!("{mon} {}, {}, {}", local.day, local.year, local.clock_12h());
        }
    }
    format_local_date_with_zone(iso, zone)
}

pub(crate) fn format_local_date_with_zone(
    iso: &str,
    zone: fn(i64) -> exo_rpc::local_time::LocalDate,
) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if let Some(secs) = exo_rpc::local_time::iso_to_epoch_secs(iso) {
        let local = zone(secs);
        if let Some(mon) = MONTHS.get(local.month.saturating_sub(1) as usize) {
            return format!("{mon} {}, {}", local.day, local.year);
        }
    }
    let bytes = iso.as_bytes();
    if bytes.len() >= 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && let (Ok(y), Ok(m), Ok(d)) = (
            iso[0..4].parse::<i32>(),
            iso[5..7].parse::<usize>(),
            iso[8..10].parse::<u32>(),
        )
        && let Some(mon) = MONTHS.get(m.saturating_sub(1))
    {
        return format!("{mon} {d}, {y}");
    }
    iso.get(..10).unwrap_or(iso).to_string()
}

pub(crate) fn format_local_datetime(iso: &str) -> String {
    format_local_datetime_with_zone(iso, exo_rpc::local_time::to_local_date)
}

pub(crate) fn format_local_date(iso: &str) -> String {
    format_local_date_with_zone(iso, exo_rpc::local_time::to_local_date)
}

pub fn sound_label(sound: &str) -> &'static str {
    match sound {
        "bass" => "Bass",
        "vocal" => "Vocal",
        "footsteps" => "Footsteps",
        "cinematic" => "Immersion",
        "custom" => "Custom",
        _ => "Reference",
    }
}

pub const DEFAULT_NIGHT_START_MIN: u16 = 21 * 60;
pub const DEFAULT_NIGHT_END_MIN: u16 = 7 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NightScheduleSource {
    WindowsNightLight,
    SunsetToSunrise,
    Fixed,
}

impl NightScheduleSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WindowsNightLight => "windows_night_light",
            Self::SunsetToSunrise => "sunset_to_sunrise",
            Self::Fixed => "fixed",
        }
    }
}

fn local_minutes_now() -> u16 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let local = exo_rpc::local_time::to_local_date(secs);
    ((local.hour % 24) * 60 + (local.min % 60)) as u16
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NightSchedule {
    pub source: NightScheduleSource,
    pub active: bool,
}

pub fn in_night_hours(now_min: u16, start_min: u16, end_min: u16) -> bool {
    start_min == end_min
        || if start_min < end_min {
            now_min >= start_min && now_min < end_min
        } else {
            now_min >= start_min || now_min < end_min
        }
}

pub fn resolve_night_schedule(
    now_min: u16,
    windows_night_light_on: bool,
    windows_night_light_schedule: Option<(u16, u16)>,
    sun: Option<(u16, u16)>,
) -> NightSchedule {
    if windows_night_light_on {
        return NightSchedule {
            source: NightScheduleSource::WindowsNightLight,
            active: true,
        };
    }
    if let Some((start, end)) = windows_night_light_schedule {
        return NightSchedule {
            source: NightScheduleSource::WindowsNightLight,
            active: in_night_hours(now_min, start, end),
        };
    }
    if let Some((sunset, sunrise)) = sun {
        return NightSchedule {
            source: NightScheduleSource::SunsetToSunrise,
            active: in_night_hours(now_min, sunset, sunrise),
        };
    }
    NightSchedule {
        source: NightScheduleSource::Fixed,
        active: in_night_hours(now_min, DEFAULT_NIGHT_START_MIN, DEFAULT_NIGHT_END_MIN),
    }
}

pub fn night_schedule_detail(night: &exo_rpc::EqNightState) -> String {
    let base = match night.source.as_str() {
        "windows_night_light" => "Follows Windows Night light",
        "sunset_to_sunrise" => "On from sunset to sunrise",
        _ => "On from 9 PM to 7 AM",
    };
    if night.on && night.now {
        format!("{base} · On now")
    } else {
        base.into()
    }
}

pub fn filter_headphones<'a>(list: &'a [EqHeadphone], query: &str) -> Vec<&'a EqHeadphone> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    list.iter()
        .filter(|hp| {
            let lower = hp.name.to_lowercase();
            words.iter().all(|w| lower.contains(w))
        })
        .take(6)
        .collect()
}

#[allow(dead_code)]
pub fn device_switch(
    key: impl Into<String>,
    label: impl Into<String>,
    on: bool,
    disabled: bool,
) -> El {
    Switch::new(key, label, on).disabled(disabled).build()
}

pub(crate) fn device_switch_press(
    key: impl Into<String>,
    label: impl Into<String>,
    on: bool,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Switch::new(key, label, on)
        .disabled(disabled)
        .on_press(on_press)
}

#[allow(dead_code)]
pub fn device_icon_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    icon: Option<El>,
    disabled: bool,
) -> El {
    let lbl = label.into();
    if lbl.is_empty()
        && let Some(ic) = icon
    {
        return IconBtn::secondary(key, "", ic).disabled(disabled).build();
    }
    Btn::secondary(key, lbl)
        .icon_opt(icon)
        .disabled(disabled)
        .build()
}

#[allow(dead_code)]
pub fn device_btn(key: impl Into<String>, label: impl Into<String>, disabled: bool) -> El {
    device_icon_btn(key, label, None, disabled)
}

pub fn device_panel(title: impl Into<String>, rows: Vec<El>) -> El {
    if rows.is_empty() {
        return el();
    }
    let heading = title.into();
    list_card(Some(&heading), None, rows)
}

pub fn device_row(
    label: impl Into<String>,
    detail: Option<String>,
    error: Option<String>,
    control: Option<El>,
) -> El {
    let mut r = ListRow::new(label).detail(detail).error(error);
    if let Some(c) = control {
        r = r.control(c);
    }
    r.build()
}

pub fn device_row_compact(
    label: impl Into<String>,
    detail: Option<String>,
    error: Option<String>,
    control: Option<El>,
) -> El {
    device_row(label, detail, error, control)
}

pub(crate) fn device_hero_media(
    photo: Option<rune::Image>,
    fallback: El,
    flight_id: Option<String>,
) -> El {
    let inner = if let Some(photo) = photo {
        el().w_full()
            .h_full()
            .pixels_fit(photo.pixels(), SurfaceFit::Fit)
    } else {
        fallback
    };
    let mut box_el = el().w_full().max_w(320.0).h(220.0).center().child(inner);
    if let Some(id) = flight_id {
        box_el = box_el.matched(id).motion(SPRING_FLIGHT);
    }
    box_el
}

pub struct DevicePageHeader {
    pub key: &'static str,
    pub name: String,
    pub status: String,
    pub media: El,
    pub stats: Vec<(&'static str, String)>,
    pub credit: Option<&'static str>,
}

pub fn device_page_shell(
    header: DevicePageHeader,
    panels: Vec<El>,
    on_back: impl Fn(&mut AppState) + 'static,
) -> El {
    let cut = panels.len().div_ceil(2);
    let mut iter = panels.into_iter();
    let col_a: Vec<El> = iter.by_ref().take(cut).collect();
    let col_b: Vec<El> = iter.collect();
    device_page_shell_inner(header, col_a, col_b, on_back)
}

pub fn device_page_shell_columns_no_rescan(
    header: DevicePageHeader,
    col_a: Vec<El>,
    col_b: Vec<El>,
    on_back: impl Fn(&mut AppState) + 'static,
) -> El {
    device_page_shell_inner(header, col_a, col_b, on_back)
}

fn device_page_shell_inner(
    header: DevicePageHeader,
    col_a: Vec<El>,
    col_b: Vec<El>,
    on_back: impl Fn(&mut AppState) + 'static,
) -> El {
    let DevicePageHeader {
        key,
        name,
        status,
        media,
        stats,
        credit,
    } = header;
    let mut hero = amoled_card(RADIUS_PANEL)
        .w_frac(0.26)
        .min_w(272.0)
        .max_w(360.0)
        .clip_rounded(RADIUS_PANEL)
        .child(
            col()
                .w_full()
                .h(252.0)
                .px(CARD_PAD_X)
                .py(CARD_PAD_Y)
                .center()
                .child(media),
        );

    if !stats.is_empty() {
        let mut dl = col().w_full();
        for pair in stats.chunks(2) {
            dl = dl.child(divider());
            let mut r = row().w_full();
            for (col_idx, (k, v)) in pair.iter().enumerate() {
                if col_idx > 0 {
                    r = r.child(el().w(1.0).h_full().fill(hairline()));
                }
                r = r.child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .py(14.0)
                        .px(CARD_PAD_X)
                        .gap(4.0)
                        .child(text(*k).font(type_small()).color(fg_muted()))
                        .child(text(v.clone()).font(type_read()).color(FG).w_full().wrap()),
                );
            }
            if pair.len() == 1 {
                r = r
                    .child(el().w(1.0).h_full().fill(hairline()))
                    .child(el().grow(1.0).min_w(0.0));
            }
            dl = dl.child(r);
        }
        hero = hero.child(dl);
    }

    if let Some(cred) = credit {
        hero = hero.child(divider()).child(
            row()
                .w_full()
                .py(10.0)
                .px(CARD_PAD_X)
                .gap(6.0)
                .center_y()
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        text(cred)
                            .font(type_small())
                            .color(fg_faint())
                            .w_full()
                            .wrap(),
                    ),
                )
                .child(icon_heart(12.0, bad())),
        );
    }

    let right = if col_b.is_empty() {
        col().w_full().gap(PAGE_GAP).children(col_a)
    } else {
        row()
            .w_full()
            .gap(PAGE_GAP)
            .items_start()
            .child(col().grow(1.0).min_w(0.0).gap(PAGE_GAP).children(col_a))
            .child(col().grow(1.0).min_w(0.0).gap(PAGE_GAP).children(col_b))
    };

    let mut frame = page_frame(name).key(key).leading(
        Btn::quiet("dev-back", "Devices")
            .icon(icon_chevron_left(14.0, FG))
            .on_press(on_back),
    );
    if !status.is_empty() {
        frame = frame.status(status_badge(status, BadgeTone::Neutral));
    }

    frame
        .child(
            row()
                .w_full()
                .gap(PAGE_GAP)
                .items_start()
                .child(hero)
                .child(col().grow(1.0).min_w(0.0).child(right)),
        )
        .build()
}

impl AppState {
    pub fn open_audio_device_page(&mut self) {
        self.pc.audio_ui.open_picker = None;
        self.pc.audio_ui.headphone_picker_open = false;
        self.pc.audio_ui.output_volume_error = None;
        self.pc.audio_ui.output_mute_error = None;
        self.pc.audio_ui.output_format_error = None;
        self.pc.audio_ui.mic_volume_error = None;
        self.pc.audio_ui.mic_mute_error = None;
        self.pc.audio_ui.mic_format_error = None;
        self.refresh_audio_details();
        self.refresh_audio_formats(true);
        self.refresh_audio_formats(false);
        self.refresh_eq_state();
    }

    pub fn refresh_audio_details(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let out_id = self.pc.audio_output_id.clone();
        let mic_id = self.pc.audio_mic_id.clone();
        let began = self.pc.audio_ui.audio_change_gen;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, AudioReadReply>(
                METHOD_AUDIO_READ,
                &json!({ "output": out_id, "mic": mic_id }),
                move |res| {
                    if let Ok(aud) = res
                        && aud.ok
                    {
                        handle.update(move |s, _| {
                            if s.pc.audio_ui.audio_change_gen == began {
                                s.pc.audio = Some(aud);
                            }
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (out_id, mic_id, began);
    }

    pub fn refresh_audio_formats(&mut self, is_output: bool) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let target_id = if is_output {
            self.pc.audio_output_id.clone()
        } else {
            self.pc.audio_mic_id.clone()
        };
        let Some(id) = target_id else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, AudioFormatsReply>(
                METHOD_AUDIO_FORMATS,
                &json!({ "id": id }),
                move |res| {
                    if let Ok(reply) = res {
                        handle.update(move |s, _| {
                            if is_output {
                                s.pc.audio_ui.output_formats = Some(reply);
                            } else {
                                s.pc.audio_ui.mic_formats = Some(reply);
                            }
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn set_audio_format(&mut self, is_output: bool, key: String) {
        self.pc.audio_ui.open_picker = None;
        self.pc.audio_ui.audio_change_gen = self.pc.audio_ui.audio_change_gen.wrapping_add(1);
        if is_output {
            self.pc.audio_ui.output_format_error = None;
        } else {
            self.pc.audio_ui.mic_format_error = None;
        }
        let picked_info = {
            let list = if is_output {
                self.pc.audio_ui.output_formats.as_ref()
            } else {
                self.pc.audio_ui.mic_formats.as_ref()
            };
            list.and_then(|l| l.formats.iter().find(|f| f.key == key).map(|f| f.as_info()))
        };
        if self.status == HostStatus::Standalone {
            if is_output {
                if let Some(ref mut f) = self.pc.audio_ui.output_formats {
                    f.current = Some(key);
                }
                if let (Some(info), Some(aud)) = (picked_info, &mut self.pc.audio)
                    && let Some(ref mut ep) = aud.output
                {
                    ep.format = Some(info);
                }
            } else {
                if let Some(ref mut f) = self.pc.audio_ui.mic_formats {
                    f.current = Some(key);
                }
                if let (Some(info), Some(aud)) = (picked_info, &mut self.pc.audio)
                    && let Some(ref mut ep) = aud.mic
                {
                    ep.format = Some(info);
                }
            }
            return;
        }
        let target_id = if is_output {
            self.pc.audio_output_id.clone()
        } else {
            self.pc.audio_mic_id.clone()
        };
        let Some(id) = target_id else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let key_send = key.clone();
            rpc.call::<_, ActionResult>(
                METHOD_AUDIO_SET_FORMAT,
                &json!({ "id": id, "format": key_send }),
                move |res| {
                    handle.update(move |s, _| {
                        match res {
                            Ok(r) if r.ok => {
                                if let Some(info) = picked_info
                                    && let Some(ref mut aud) = s.pc.audio
                                {
                                    let ep = if is_output {
                                        &mut aud.output
                                    } else {
                                        &mut aud.mic
                                    };
                                    if let Some(ep) = ep {
                                        ep.format = Some(info);
                                    }
                                }
                            }
                            Ok(r) => {
                                let msg = r.message.unwrap_or_else(|| {
                                    "Windows didn’t apply that format. Try again.".into()
                                });
                                if is_output {
                                    s.pc.audio_ui.output_format_error = Some(msg);
                                } else {
                                    s.pc.audio_ui.mic_format_error = Some(msg);
                                }
                            }
                            Err(_) => {
                                let msg =
                                    "Windows didn’t apply that format. Try again.".to_string();
                                if is_output {
                                    s.pc.audio_ui.output_format_error = Some(msg);
                                } else {
                                    s.pc.audio_ui.mic_format_error = Some(msg);
                                }
                            }
                        }
                        s.refresh_audio_formats(is_output);
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, picked_info);
    }

    pub fn commit_audio_volume(&mut self, is_output: bool, volume: i32) {
        let vol = volume.clamp(0, 100);
        self.pc.audio_ui.audio_change_gen = self.pc.audio_ui.audio_change_gen.wrapping_add(1);
        let prev = self.pc.audio.as_ref().and_then(|a| {
            if is_output {
                a.output.as_ref().and_then(|o| o.volume)
            } else {
                a.mic.as_ref().and_then(|m| m.volume)
            }
        });
        if is_output {
            self.pc.audio_ui.output_volume_error = None;
            self.pc.audio_ui.dragging_output_vol = None;
        } else {
            self.pc.audio_ui.mic_volume_error = None;
            self.pc.audio_ui.dragging_mic_vol = None;
        }
        if let Some(ref mut aud) = self.pc.audio {
            if is_output {
                if let Some(ref mut o) = aud.output {
                    o.volume = Some(vol);
                }
            } else if let Some(ref mut m) = aud.mic {
                m.volume = Some(vol);
            }
        }
        if self.status == HostStatus::Standalone {
            return;
        }
        let target_id = if is_output {
            self.pc.audio_output_id.clone()
        } else {
            self.pc.audio_mic_id.clone()
        };
        let Some(id) = target_id else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_AUDIO_SET_VOLUME,
                &json!({ "id": id, "volume": vol }),
                move |res| {
                    let fail = match res {
                        Ok(r) if r.ok => None,
                        Ok(r) => Some(
                            r.message
                                .unwrap_or_else(|| "Windows didn’t take it. Try again.".into()),
                        ),
                        Err(_) => Some("Windows didn’t take it. Try again.".into()),
                    };
                    if let Some(msg) = fail {
                        handle.update(move |s, _| {
                            if let Some(ref mut aud) = s.pc.audio {
                                if is_output {
                                    if let Some(ref mut o) = aud.output {
                                        o.volume = prev;
                                    }
                                    s.pc.audio_ui.output_volume_error = Some(msg);
                                } else {
                                    if let Some(ref mut m) = aud.mic {
                                        m.volume = prev;
                                    }
                                    s.pc.audio_ui.mic_volume_error = Some(msg);
                                }
                            }
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, prev);
    }

    pub fn commit_audio_mute(&mut self, is_output: bool, muted: bool) {
        self.pc.audio_ui.audio_change_gen = self.pc.audio_ui.audio_change_gen.wrapping_add(1);
        let prev = self.pc.audio.as_ref().and_then(|a| {
            if is_output {
                a.output.as_ref().and_then(|o| o.muted)
            } else {
                a.mic.as_ref().and_then(|m| m.muted)
            }
        });
        if is_output {
            self.pc.audio_ui.output_mute_error = None;
        } else {
            self.pc.audio_ui.mic_mute_error = None;
        }
        if let Some(ref mut aud) = self.pc.audio {
            if is_output {
                if let Some(ref mut o) = aud.output {
                    o.muted = Some(muted);
                }
            } else if let Some(ref mut m) = aud.mic {
                m.muted = Some(muted);
            }
        }
        if self.status == HostStatus::Standalone {
            return;
        }
        let target_id = if is_output {
            self.pc.audio_output_id.clone()
        } else {
            self.pc.audio_mic_id.clone()
        };
        let Some(id) = target_id else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_AUDIO_SET_MUTE,
                &json!({ "id": id, "muted": muted }),
                move |res| {
                    let fail = match res {
                        Ok(r) if r.ok => None,
                        Ok(r) => Some(
                            r.message
                                .unwrap_or_else(|| "Windows didn’t take it. Try again.".into()),
                        ),
                        Err(_) => Some("Windows didn’t take it. Try again.".into()),
                    };
                    if let Some(msg) = fail {
                        handle.update(move |s, _| {
                            if let Some(ref mut aud) = s.pc.audio {
                                if is_output {
                                    if let Some(ref mut o) = aud.output {
                                        o.muted = prev;
                                    }
                                    s.pc.audio_ui.output_mute_error = Some(msg);
                                } else {
                                    if let Some(ref mut m) = aud.mic {
                                        m.muted = prev;
                                    }
                                    s.pc.audio_ui.mic_mute_error = Some(msg);
                                }
                            }
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id, prev);
    }

    pub fn refresh_eq_state(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let out_id = self.pc.audio_output_id.clone();
        self.pc.audio_ui.eq_load_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let mut body = Map::new();
            body.insert("action".into(), Value::String("state".into()));
            if let Some(o) = out_id {
                body.insert("output".into(), Value::String(o));
            }
            let rpc_img = rpc.clone();
            rpc.call::<_, EqStateReply>(METHOD_EQ, &Value::Object(body), move |res| match res {
                Ok(eq) => {
                    let hp = eq.headphone.clone();
                    let h_img = handle.clone();
                    handle.update(move |s, _| {
                        s.apply_eq_state(eq);
                    });
                    if let Some(hp) = hp {
                        let look = if hp.form == "over-ear" {
                            "headphones"
                        } else {
                            "iem"
                        };
                        rpc_img.call::<_, DevicesImageReply>(
                            METHOD_DEVICES_IMAGE,
                            &json!({ "kind": "audio", "model": look, "name": hp.name }),
                            move |img_res| {
                                if let Ok(reply) = img_res
                                    && let Some(url) = reply.url
                                {
                                    h_img.update(move |s, _| {
                                        if let Some(oid) = s.pc.audio_output_id.clone() {
                                            s.pc.device_images.insert(oid, url.clone());
                                        }
                                        s.pc.device_images.insert("audio:worn".into(), url);
                                    });
                                }
                            },
                        );
                    }
                }
                Err(_) => {
                    handle.update(|s, _| {
                        s.pc.audio_ui.eq_load_error = Some("Exo EQ didn’t load. Try again.".into());
                    });
                }
            });
        }
        #[cfg(not(windows))]
        let _ = out_id;
    }

    pub fn check_system_eq_health_on_launch(&mut self) {
        if self.pc.audio_ui.launch_eq_health_checked {
            return;
        }
        self.pc.audio_ui.launch_eq_health_checked = true;
        self.refresh_eq_state();
    }

    pub fn open_system_eq_disclosure(&mut self) {
        self.pc.audio_ui.system_eq_disclosure_open = true;
    }

    pub fn cancel_system_eq_disclosure(&mut self) {
        self.pc.audio_ui.system_eq_disclosure_open = false;
    }

    pub fn confirm_enable_system_eq(&mut self) {
        self.pc.audio_ui.system_eq_disclosure_open = false;
        self.eq_act(
            "system-eq",
            "enable-system-eq",
            json!({ "drmDisclosureAccepted": true }),
        );
    }

    pub fn apply_eq_state(&mut self, eq: EqStateReply) {
        if let Some(ref hp) = eq.headphone {
            self.pc.eq_headphone = Some(hp.clone());
        } else {
            self.pc.eq_headphone = None;
        }
        let needs_reenable = eq.apo.system_eq_enabled && eq.apo.needs_reenable;
        let reason_text = reenable_reason_detail(eq.apo.reenable_reason.as_deref());
        self.pc.audio_ui.eq_load_error = None;
        self.pc.audio_ui.eq = Some(eq);
        if needs_reenable {
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some(SYSTEM_EQ_REENABLE_NOTICE_KEY.into()),
                title: Some("System-wide EQ paused".into()),
                where_label: Some("Audio".into()),
                text: reason_text.into(),
                tone: NoticeTone::Neutral,
                sticky: Some(true),
                lasting: true,
                action: Some(NoticeActionSpec {
                    label: "Re-enable system EQ".into(),
                    primary: true,
                    danger: false,
                    busy: false,
                    confirm: None,
                    kind: NoticeActionKind::ReenableSystemEq {
                        notice_key: SYSTEM_EQ_REENABLE_NOTICE_KEY.into(),
                    },
                }),
                ..RichNoticeSpec::default()
            });
        } else {
            self.dismiss_notice_by_key(SYSTEM_EQ_REENABLE_NOTICE_KEY);
        }
    }

    pub fn eq_act(&mut self, row: &'static str, action: &'static str, extra: Value) {
        self.pc.audio_ui.eq_seq = self.pc.audio_ui.eq_seq.wrapping_add(1);
        let mine = self.pc.audio_ui.eq_seq;
        self.pc.audio_ui.eq_busy_row = Some(row.into());
        self.pc.audio_ui.eq_row_error = None;

        if self.status == HostStatus::Standalone {
            if let Some(ref mut eq) = self.pc.audio_ui.eq {
                match action {
                    "compare" => {
                        eq.comparing = extra
                            .get("on")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(!eq.comparing);
                    }
                    "night" => {
                        if let Some(on) = extra.get("on").and_then(|v| v.as_bool()) {
                            eq.night.on = on;
                            let schedule =
                                resolve_night_schedule(local_minutes_now(), false, None, None);
                            eq.night.now = on && schedule.active;
                            if eq.night.source.is_empty() {
                                eq.night.source = schedule.source.as_str().into();
                            }
                        }
                    }
                    "headphone" => {
                        if extra.get("id").is_none_or(|v| v.is_null()) {
                            eq.headphone = None;
                            self.pc.eq_headphone = None;
                        }
                    }
                    "lucid-off" => eq.lucid_plays = false,
                    "enable-system-eq" => {
                        if extra
                            .get("drmDisclosureAccepted")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false)
                        {
                            eq.apo.system_eq_enabled = true;
                            eq.apo.drm_disclosure_accepted = true;
                            eq.apo.needs_reenable = false;
                            eq.apo.reenable_reason = None;
                            eq.apo.protected_audio_dg_disabled = true;
                            eq.apo.installed = true;
                            eq.apo.on_output = true;
                        }
                    }
                    "reenable-system-eq" => {
                        eq.apo.system_eq_enabled = true;
                        eq.apo.needs_reenable = false;
                        eq.apo.reenable_reason = None;
                        eq.apo.protected_audio_dg_disabled = true;
                        eq.apo.on_output = true;
                    }
                    "disable-system-eq" => {
                        eq.apo.system_eq_enabled = false;
                        eq.apo.needs_reenable = false;
                        eq.apo.reenable_reason = None;
                        eq.apo.protected_audio_dg_disabled = false;
                    }
                    _ => {}
                }
            }
            self.pc.audio_ui.eq_busy_row = None;
            return;
        }

        let mut payload = match extra {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        payload.insert("action".into(), Value::String(action.into()));
        if let Some(ref out_id) = self.pc.audio_output_id {
            payload.insert("output".into(), Value::String(out_id.clone()));
        }

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let rpc_img = rpc.clone();
            rpc.call::<_, EqStateReply>(METHOD_EQ, &Value::Object(payload), move |res| {
                let hp_for_img = res.as_ref().ok().and_then(|e| e.headphone.clone());
                let h_img = handle.clone();
                handle.update(move |s, _| {
                    match res {
                        Ok(next) => {
                            let err = if !next.ok {
                                next.message
                                    .clone()
                                    .or_else(|| Some("Exo EQ didn’t answer. Try again.".into()))
                            } else {
                                None
                            };
                            if mine == s.pc.audio_ui.eq_seq {
                                s.apply_eq_state(next);
                            }
                            if let Some(msg) = err {
                                s.pc.audio_ui.eq_row_error = Some((row.into(), msg));
                            }
                        }
                        Err(_) => {
                            s.pc.audio_ui.eq_row_error =
                                Some((row.into(), "Exo EQ didn’t answer. Try again.".into()));
                        }
                    }
                    if mine == s.pc.audio_ui.eq_seq {
                        s.pc.audio_ui.eq_busy_row = None;
                    }
                });
                if action == "headphone"
                    && let Some(hp) = hp_for_img
                {
                    let look = if hp.form == "over-ear" {
                        "headphones"
                    } else {
                        "iem"
                    };
                    rpc_img.call::<_, DevicesImageReply>(
                        METHOD_DEVICES_IMAGE,
                        &json!({ "kind": "audio", "model": look, "name": hp.name }),
                        move |img_res| {
                            if let Ok(reply) = img_res
                                && let Some(url) = reply.url
                            {
                                h_img.update(move |s, _| {
                                    if let Some(oid) = s.pc.audio_output_id.clone() {
                                        s.pc.device_images.insert(oid, url.clone());
                                    }
                                    s.pc.device_images.insert("audio:worn".into(), url);
                                });
                            }
                        },
                    );
                }
            });
        }
        #[cfg(not(windows))]
        let _ = (mine, payload);
    }

    pub fn open_headphone_picker(&mut self) {
        self.pc.audio_ui.headphone_picker_open = true;
        self.pc.audio_ui.headphone_query = TextEdit::default();
        if self.pc.audio_ui.headphones_failed {
            self.pc.audio_ui.headphones_list = None;
            self.pc.audio_ui.headphones_failed = false;
        }
        if self.pc.audio_ui.headphones_list.is_some() || self.pc.audio_ui.headphones_loading {
            return;
        }
        if self.status == HostStatus::Standalone {
            self.pc.audio_ui.headphones_list = Some(vec![
                EqHeadphone {
                    id: "sennheiser-hd-600".into(),
                    name: "Sennheiser HD 600".into(),
                    source: "oratory1990".into(),
                    form: "over-ear".into(),
                },
                EqHeadphone {
                    id: "moondrop-blessing-3".into(),
                    name: "Moondrop Blessing 3".into(),
                    source: "crinacle".into(),
                    form: "in-ear".into(),
                },
            ]);
            return;
        }
        self.pc.audio_ui.headphones_loading = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, EqHeadphonesReply>(METHOD_EQ_HEADPHONES, &json!({}), move |res| {
                handle.update(move |s, _| {
                    s.pc.audio_ui.headphones_loading = false;
                    match res {
                        Ok(reply) if reply.ok => {
                            s.pc.audio_ui.headphones_list = Some(reply.headphones);
                            s.pc.audio_ui.headphones_failed = false;
                        }
                        _ => {
                            s.pc.audio_ui.headphones_list = Some(Vec::new());
                            s.pc.audio_ui.headphones_failed = true;
                        }
                    }
                });
            });
        }
    }

    pub fn pick_eq_headphone(&mut self, hp: Option<EqHeadphone>) {
        self.pc.audio_ui.headphone_picker_open = false;
        self.pc.audio_ui.headphone_query = TextEdit::default();
        if let Some(ref h) = hp {
            self.pc.eq_headphone = Some(h.clone());
        }
        let id_val = hp
            .as_ref()
            .map(|h| Value::String(h.id.clone()))
            .unwrap_or(Value::Null);
        self.eq_act("headphone", "headphone", json!({ "id": id_val }));
    }

    pub fn tick_audio_eq_polling_with_tx(&mut self, now: f64, tx: Option<&mut rune::Tx>) {
        if self.room != crate::state::Room::Devices || self.status == HostStatus::Standalone {
            return;
        }
        let is_audio_open = self
            .pc
            .selected_device_id
            .as_deref()
            .and_then(|id| {
                self.pc
                    .devices
                    .as_ref()
                    .and_then(|d| d.devices.iter().find(|x| x.id == id))
            })
            .is_some_and(|d| d.kind == "audio");
        if !is_audio_open {
            return;
        }
        let mut next_wake: Option<f64> = None;
        let mut schedule = |due: f64| {
            if due > now && next_wake.is_none_or(|cur| due < cur) {
                next_wake = Some(due);
            }
        };
        if self.pc.audio_ui.dragging_output_vol.is_none()
            && self.pc.audio_ui.dragging_mic_vol.is_none()
        {
            if now - self.pc.audio_ui.last_audio_poll >= 3.0 {
                self.pc.audio_ui.last_audio_poll = now;
                self.refresh_audio_details();
            }
            schedule(self.pc.audio_ui.last_audio_poll + 3.0);
        }
        let eq_waiting = self
            .pc
            .audio_ui
            .eq
            .as_ref()
            .is_some_and(|e| e.apo.installing || (e.apo.installed && !e.apo.on_output));
        if eq_waiting {
            if now - self.pc.audio_ui.last_eq_poll >= 4.0 {
                self.pc.audio_ui.last_eq_poll = now;
                self.refresh_eq_state();
            }
            schedule(self.pc.audio_ui.last_eq_poll + 4.0);
        }
        if let (Some(due), Some(t)) = (next_wake, tx) {
            t.wake_at(due);
        }
    }
}

fn eq_error_for(s: &AppState, row_name: &str) -> Option<String> {
    s.pc.audio_ui
        .eq_row_error
        .as_ref()
        .filter(|(r, _)| r == row_name)
        .map(|(_, msg)| msg.clone())
}

fn reenable_reason_detail(reason: Option<&str>) -> &'static str {
    match reason {
        Some("protected-audiodg-reset") => {
            "Windows reset Exo’s audio effect after an update. Re-enable system-wide EQ to restore it."
        }
        Some("audiodg-rejected") => {
            "Windows Audio rejected Exo’s equalizer. Re-enable it to reapply the settings and restart Audio."
        }
        Some("endpoint-reset") => {
            "Windows reset this output’s audio settings. Re-enable system-wide EQ to reconnect it."
        }
        Some("effects-off") => {
            "Windows turned audio enhancements off for this output. Re-enable system-wide EQ when ready."
        }
        _ => "System-wide EQ needs to be re-enabled after a Windows audio change.",
    }
}

fn apo_rows(s: &AppState) -> Option<Vec<El>> {
    let Some(eq) = s.pc.audio_ui.eq.as_ref() else {
        let err = s.pc.audio_ui.eq_load_error.clone()?;
        return Some(vec![device_row(
            "Exo EQ couldn’t load",
            None,
            Some(err),
            Some(
                Btn::secondary("eq-retry", "Try again")
                    .on_press(|s: &mut AppState| s.refresh_eq_state()),
            ),
        )]);
    };

    let busy = s.pc.audio_ui.eq_busy_row.is_some();
    let apo = &eq.apo;
    let out_name = eq
        .output
        .as_ref()
        .and_then(|o| o.name.as_deref())
        .unwrap_or("this output");

    let mut rows = Vec::new();
    if apo.native_available {
        if apo.system_eq_enabled && apo.needs_reenable {
            rows.push(device_row(
                "System-wide EQ needs re-enabling",
                Some(reenable_reason_detail(apo.reenable_reason.as_deref()).into()),
                eq_error_for(s, "system-eq"),
                Some(controls(vec![
                    Btn::primary("eq-reenable", "Re-enable system EQ")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| {
                            s.eq_act("system-eq", "reenable-system-eq", json!({}))
                        }),
                    Btn::secondary("eq-disable", "Turn off system EQ")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| {
                            s.eq_act("system-eq", "disable-system-eq", json!({}))
                        }),
                ])),
            ));
        } else if apo.system_eq_enabled {
            rows.push(device_row(
                "System-wide EQ",
                Some(format!(
                    "Exo’s equalizer is active on {out_name}. Turning it off restores Windows’ previous audio settings and restarts Audio."
                )),
                eq_error_for(s, "system-eq"),
                Some(controls(vec![
                    status_badge("On".into(), BadgeTone::Good),
                    Btn::secondary("eq-disable", "Turn off system EQ")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| {
                            s.eq_act("system-eq", "disable-system-eq", json!({}))
                        }),
                ])),
            ));
        } else if s.pc.audio_ui.system_eq_disclosure_open {
            rows.push(device_row(
                "Before turning on system-wide EQ",
                Some(SYSTEM_EQ_DRM_DISCLOSURE.into()),
                eq_error_for(s, "system-eq"),
                Some(controls(vec![
                    Btn::secondary("eq-disclosure-cancel", "Cancel")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| s.cancel_system_eq_disclosure()),
                    Btn::primary("eq-disclosure-confirm", "Confirm and enable")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| s.confirm_enable_system_eq()),
                ])),
            ));
        } else {
            rows.push(device_row(
                "System-wide EQ",
                Some(format!(
                    "Uses Exo’s built-in equalizer on {out_name}, with one-click undo."
                )),
                eq_error_for(s, "system-eq"),
                Some(
                    Btn::primary("eq-enable-native", "Enable system EQ")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| s.open_system_eq_disclosure()),
                ),
            ));
        }
    }

    if !apo.installed && !apo.native_available {
        let label = if apo.installing {
            "Installing Equalizer APO"
        } else {
            "Install Equalizer APO"
        };
        let detail = if apo.installing {
            "Say yes when Windows asks, then check your headphones and speakers in its Device Selector."
        } else {
            "Exo EQ plays through Equalizer APO, a free audio tool. Exo downloads it from SourceForge (12 MB), Windows asks once for permission, then you pick your outputs and restart the PC."
        };
        let disabled = busy || apo.installing;
        let btn = if apo.installing {
            Btn::secondary("eq-install", "Installing…")
                .busy(true)
                .build()
        } else {
            Btn::primary(
                "eq-install",
                if disabled { "Installing…" } else { "Install" },
            )
            .disabled(disabled)
            .on_press(|s: &mut AppState| s.eq_act("install", "install", json!({})))
        };
        return Some(vec![device_row(
            label,
            Some(detail.into()),
            eq_error_for(s, "install"),
            Some(btn),
        )]);
    }

    if apo.installed && !apo.system_eq_enabled {
        if !apo.on_output {
            rows.push(device_row(
                format!("Equalizer APO isn’t on {out_name}"),
                Some(
                    "Check it in Equalizer APO’s Device Selector, then restart the PC once.".into(),
                ),
                eq_error_for(s, "devices"),
                Some(
                    Btn::secondary("eq-devices", "Choose outputs")
                        .disabled(busy)
                        .on_press(|s: &mut AppState| s.eq_act("devices", "devices", json!({}))),
                ),
            ));
        } else if apo.restart {
            rows.push(device_row(
                "Restart to hear Exo EQ",
                Some(format!(
                    "Equalizer APO was just turned on for {out_name}. It plays after the PC restarts."
                )),
                None,
                Some(status_badge("Restart".into(), BadgeTone::Warn)),
            ));
        }
    }
    if apo.effects_off {
        rows.push(device_row(
            "Audio enhancements are off",
            Some(format!(
                "Windows keeps Equalizer APO out of {out_name} while they’re off. Turn them on in its Properties, under Advanced."
            )),
            eq_error_for(s, "sound-settings"),
            Some(
                Btn::secondary("eq-sound-settings", "Sound settings")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| {
                        s.eq_act("sound-settings", "sound-settings", json!({}))
                    }),
            ),
        ));
    }
    if eq.lucid_plays {
        rows.push(device_row(
            "Lucid’s EQ plays too",
            Some(
                "Its section in Equalizer APO’s settings corrects the sound a second time.".into(),
            ),
            eq_error_for(s, "lucid-off"),
            Some(
                Btn::secondary("eq-lucid-off", "Turn Lucid’s off")
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.eq_act("lucid-off", "lucid-off", json!({}))),
            ),
        ));
    }
    if rows.is_empty() { None } else { Some(rows) }
}

fn headphone_rows(s: &AppState) -> Option<Vec<El>> {
    let eq = s.pc.audio_ui.eq.as_ref()?;
    let busy_all = s.pc.audio_ui.eq_busy_row.is_some();
    let busy_hp = s.pc.audio_ui.eq_busy_row.as_deref() == Some("headphone");
    let picked = eq.headphone.as_ref();

    let mut rows = Vec::new();
    if let Some(guess) = eq.guess.clone() {
        let g = guess.clone();
        rows.push(device_row(
            format!("Looks like {}", guess.name),
            None,
            None,
            Some(
                Btn::secondary("eq-use-guess", "Use it")
                    .disabled(busy_all)
                    .on_press(move |s: &mut AppState| s.pick_eq_headphone(Some(g.clone()))),
            ),
        ));
    }

    let detail = if busy_hp {
        "Downloading its correction".to_string()
    } else if let Some(hp) = picked {
        let target = if hp.form == "over-ear" {
            "Harman OE"
        } else {
            "JM-1 / IEF 2025"
        };
        format!("{} · {} · {target}", hp.name, hp.source)
    } else {
        "No headphone chosen yet — pick yours to correct it.".to_string()
    };

    let err = if s.pc.audio_ui.headphones_failed && s.pc.audio_ui.headphone_picker_open {
        Some("AutoEq’s list didn’t load. Check your connection, then try again.".into())
    } else {
        eq_error_for(s, "headphone")
    };

    let control = if s.pc.audio_ui.headphone_picker_open {
        row()
            .h(32.0)
            .w(210.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(glass_still_control_fill())
            .border(1.0, card_border())
            .child(icon_search(13.0, fg_muted()))
            .child(
                text_input(&s.pc.audio_ui.headphone_query, type_body())
                    .key("eq-hp-search")
                    .label("Search headphones")
                    .autofocus()
                    .single_line()
                    .grow(1.0)
                    .min_w(0.0)
                    .color(FG)
                    .placeholder("Search models", fg_faint())
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.pc.audio_ui.headphone_query
                    }))
                    .on_input_key(|s: &mut AppState, ev, tx| {
                        if ev.key == Key::Escape {
                            s.pc.audio_ui.headphone_picker_open = false;
                            tx.focus("eq-hp-pick", true);
                            return true;
                        }
                        false
                    }),
            )
    } else {
        let mut btns = Vec::new();
        if picked.is_some() {
            btns.push(
                Btn::secondary("eq-hp-none", "None")
                    .aria_label("Clear headphone profile")
                    .disabled(busy_hp)
                    .on_press(|s: &mut AppState| s.pick_eq_headphone(None)),
            );
        }
        btns.push(
            Btn::secondary(
                "eq-hp-pick",
                if picked.is_some() { "Change" } else { "Pick" },
            )
            .disabled(busy_hp)
            .expanded(false)
            .on_press_tx(|s: &mut AppState, tx| {
                s.open_headphone_picker();
                tx.focus("eq-hp-search", true);
            }),
        );
        controls(btns)
    };

    rows.push(device_row("Correction", Some(detail), err, Some(control)));

    if s.pc.audio_ui.headphone_picker_open {
        let query = s.pc.audio_ui.headphone_query.text.as_str();
        let mut results = col()
            .key("eq-hp-results")
            .w_full()
            .px(ROW_PAD_X)
            .py(ROW_PAD_Y)
            .gap(4.0)
            .on_key(|s: &mut AppState, ev, tx| {
                if ev.key == Key::Escape {
                    s.pc.audio_ui.headphone_picker_open = false;
                    tx.focus("eq-hp-pick", true);
                    true
                } else {
                    false
                }
            });
        if s.pc.audio_ui.headphones_loading || s.pc.audio_ui.headphones_list.is_none() {
            results = results.child(
                text("Reading AutoEq’s list…")
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
        } else if let Some(list) = s.pc.audio_ui.headphones_list.as_ref() {
            if query.trim().is_empty() {
                let msg = if s.pc.audio_ui.headphones_failed {
                    "Couldn’t load the headphone list. Try again.".to_string()
                } else if list.is_empty() {
                    "No headphones available".to_string()
                } else {
                    format!(
                        "Type a model to search {} headphones",
                        format_thousands(list.len())
                    )
                };
                results = results.child(
                    text(msg)
                        .font(type_small())
                        .color(fg_muted())
                        .w_full()
                        .wrap(),
                );
            } else {
                let hits = filter_headphones(list, query);
                if hits.is_empty() {
                    results = results.child(
                        text("No match")
                            .font(type_small())
                            .color(fg_muted())
                            .w_full()
                            .wrap(),
                    );
                } else {
                    for hp in hits {
                        let hp_clone = hp.clone();
                        let aria = format!("{} ({})", hp.name, hp.source);
                        results = results.child(
                            row()
                                .key(format!("eq-hp-opt-{}", hp.id))
                                .role("button")
                                .label(aria)
                                .focusable(true)
                                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                                .hit()
                                .press_on_down()
                                .press_scale(ROW_PRESS_SCALE)
                                .cursor(Cursor::Pointer)
                                .w_full()
                                .min_h(MENU_ROW_MIN_H)
                                .px(MENU_ROW_PAD_X)
                                .py(6.0)
                                .gap(12.0)
                                .radius(RADIUS_SMALL)
                                .justify_between()
                                .center_y()
                                .fill(TRANSPARENT)
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .hover_motion(SPRING_QUICK, SPRING_BASE)
                                .motion(SPRING_QUICK)
                                .on_press_tx(move |s: &mut AppState, tx| {
                                    s.pick_eq_headphone(Some(hp_clone.clone()));
                                    tx.focus("eq-hp-pick", true);
                                })
                                .child(
                                    col().grow(1.0).min_w(0.0).child(
                                        text(hp.name.clone())
                                            .font(type_body())
                                            .color(FG)
                                            .w_full()
                                            .wrap(),
                                    ),
                                )
                                .child(
                                    text(hp.source.clone()).font(type_small()).color(fg_muted()),
                                ),
                        );
                    }
                }
            }
        }
        rows.push(results);
    }

    Some(rows)
}

fn sound_rows(s: &AppState) -> Option<Vec<El>> {
    let eq = s.pc.audio_ui.eq.as_ref()?;
    if !eq.apo.installed && !eq.apo.system_eq_enabled {
        return None;
    }
    let active_sound = eq
        .playing
        .as_ref()
        .and_then(|p| p.sound.as_deref())
        .unwrap_or(eq.sound.as_str());
    let active_label = eq
        .playing
        .as_ref()
        .and_then(|p| p.label.as_deref())
        .unwrap_or_else(|| sound_label(active_sound));
    let detail = if eq.comparing {
        "Bypassed while you compare without EQ".to_string()
    } else if let Some(ref playing) = eq.playing
        && !playing.title.is_empty()
    {
        if let Some(ref reason) = playing.reason
            && !reason.is_empty()
        {
            format!("{active_label} for {} — {reason}", playing.title)
        } else {
            format!("{active_label} for {}", playing.title)
        }
    } else {
        "Studio reference on the desktop; per-game profiles switch live.".to_string()
    };

    let comparing = eq.comparing;
    let busy_compare = s.pc.audio_ui.eq_busy_row.as_deref() == Some("compare");
    let mut rows = vec![device_row(
        "Game profiles",
        Some(detail),
        eq_error_for(s, "compare"),
        Some(controls(vec![
            status_badge(
                if comparing {
                    "Bypassed".into()
                } else {
                    active_label.into()
                },
                if comparing {
                    BadgeTone::Neutral
                } else {
                    BadgeTone::Good
                },
            ),
            Btn::secondary(
                "eq-compare",
                if comparing { "Back to EQ" } else { "Compare" },
            )
            .disabled(busy_compare)
            .on_press(move |s: &mut AppState| {
                s.eq_act("compare", "compare", json!({ "on": !comparing }));
            }),
        ])),
    )];

    if eq.preamp < 0.0 {
        rows.push(device_row(
            "Headroom",
            Some("Exo lowers the level this much, so the boosts never clip.".into()),
            None,
            Some(status_badge(
                format!("{:.1} dB", eq.preamp),
                BadgeTone::Neutral,
            )),
        ));
    }

    if !eq.others.is_empty() {
        let summary = eq
            .others
            .iter()
            .map(|o| {
                let mut parts = Vec::new();
                if let Some(ref hp) = o.headphone
                    && !hp.is_empty()
                {
                    parts.push(hp.as_str());
                }
                if o.sound != "flat" {
                    parts.push(sound_label(&o.sound));
                }
                format!("{}: {}", o.name, parts.join(", "))
            })
            .collect::<Vec<_>>()
            .join("; ");
        rows.push(device_row(
            "Other outputs",
            Some(summary),
            None,
            Some(status_badge("Saved".into(), BadgeTone::Neutral)),
        ));
    }

    Some(rows)
}

fn night_rows(s: &AppState) -> Option<Vec<El>> {
    let eq = s.pc.audio_ui.eq.as_ref()?;
    if !eq.apo.installed && !eq.apo.system_eq_enabled {
        return None;
    }
    let night = &eq.night;
    let on = night.on;
    let busy_night = s.pc.audio_ui.eq_busy_row.as_deref() == Some("night");
    Some(vec![device_row(
        "Softer highs at night",
        Some(night_schedule_detail(night)),
        eq_error_for(s, "night"),
        Some(device_switch_press(
            "eq-night-toggle",
            "Softer highs at night",
            on,
            busy_night,
            move |s: &mut AppState| s.eq_act("night", "night", json!({ "on": !on })),
        )),
    )])
}

fn endpoint_panel(
    s: &AppState,
    title: &'static str,
    is_output: bool,
    ep: &exo_rpc::AudioEndpoint,
) -> El {
    let prefix = if is_output { "out" } else { "mic" };
    let formats = if is_output {
        s.pc.audio_ui.output_formats.as_ref()
    } else {
        s.pc.audio_ui.mic_formats.as_ref()
    };
    let vol_err = if is_output {
        s.pc.audio_ui.output_volume_error.clone()
    } else {
        s.pc.audio_ui.mic_volume_error.clone()
    };
    let mute_err = if is_output {
        s.pc.audio_ui.output_mute_error.clone()
    } else {
        s.pc.audio_ui.mic_mute_error.clone()
    };
    let fmt_err = if is_output {
        s.pc.audio_ui.output_format_error.clone()
    } else {
        s.pc.audio_ui.mic_format_error.clone()
    };

    let mut rows = Vec::new();
    let picker_key = format!("audio-fmt-{prefix}");
    let picker_open = s.pc.audio_ui.open_picker.as_deref() == Some(picker_key.as_str());

    if let Some(offered) = formats
        && offered.current.is_some()
        && offered.formats.len() > 1
    {
        let current_key = offered.current.as_deref().unwrap_or("");
        let current_label = offered
            .formats
            .iter()
            .find(|f| f.key == current_key)
            .map(|f| f.display_words())
            .or_else(|| ep.format.as_ref().map(|f| f.display_words()))
            .unwrap_or_else(|| current_key.to_string());
        let trigger_key = format!("aud-fmt-btn-{prefix}");
        let focus_opt = offered
            .formats
            .iter()
            .find(|f| f.key == current_key)
            .or_else(|| offered.formats.first())
            .map(|f| format!("aud-fmt-opt-{prefix}-{}", f.key));
        let pk = picker_key.clone();
        let chevron = if picker_open {
            icon_chevron_up(12.0, fg_muted())
        } else {
            icon_chevron_down(12.0, fg_muted())
        };
        let mut fmt_btn = Btn::secondary(trigger_key.clone(), current_label)
            .icon(chevron)
            .expanded(picker_open)
            .on_press_tx(move |s: &mut AppState, tx| {
                if picker_open {
                    s.pc.audio_ui.open_picker = None;
                } else {
                    s.pc.audio_ui.open_picker = Some(pk.clone());
                    if let Some(ref target) = focus_opt {
                        tx.focus(target.clone(), true);
                    }
                }
            });
        if picker_open {
            fmt_btn = fmt_btn.on_key(|s: &mut AppState, ev, _| {
                if ev.key == Key::Escape {
                    s.pc.audio_ui.open_picker = None;
                    true
                } else {
                    false
                }
            });
        }
        rows.push(device_row("Format", None, fmt_err, Some(fmt_btn)));
        if picker_open {
            let mut list = col()
                .key(format!("aud-fmt-picker-{prefix}"))
                .w_full()
                .max_h(180.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(10.0).with_end(ScrollFade::strength(16.0)))
                .gap(2.0);
            for opt in &offered.formats {
                let selected = opt.key == current_key;
                let k = opt.key.clone();
                let words = opt.display_words();
                let trig = trigger_key.clone();
                let mut item = row()
                    .key(format!("aud-fmt-opt-{prefix}-{}", opt.key))
                    .role("button")
                    .label(words.clone())
                    .checked(selected)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .min_h(MENU_ROW_MIN_H)
                    .px(MENU_ROW_PAD_X)
                    .gap(8.0)
                    .justify_between()
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(if selected {
                        selected_fill()
                    } else {
                        TRANSPARENT
                    })
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .on_press_tx(move |s: &mut AppState, tx| {
                        s.set_audio_format(is_output, k.clone());
                        tx.focus(trig.clone(), true);
                    })
                    .child(text(words).font(type_small()).color(FG));
                if selected {
                    item = item.child(icon_check(13.0, FG));
                }
                list = list.child(item);
            }
            let trig_esc = trigger_key.clone();
            rows.push(
                col()
                    .w_full()
                    .px(ROW_PAD_X)
                    .py(ROW_PAD_Y)
                    .on_key(move |s: &mut AppState, ev, tx| {
                        if ev.key == Key::Escape {
                            s.pc.audio_ui.open_picker = None;
                            tx.focus(trig_esc.clone(), true);
                            true
                        } else {
                            false
                        }
                    })
                    .child(list.amoled_scroll_bar()),
            );
        }
    } else if let Some(ref fmt) = ep.format {
        rows.push(device_row(
            "Format",
            None,
            fmt_err,
            Some(status_badge(fmt.display_words(), BadgeTone::Neutral)),
        ));
    }

    if let Some(ep_vol) = ep.volume {
        let dragging = if is_output {
            s.pc.audio_ui.dragging_output_vol
        } else {
            s.pc.audio_ui.dragging_mic_vol
        };
        let shown = dragging.unwrap_or(ep_vol).clamp(0, 100);
        let shown_frac = shown as f32 / 100.0;
        let slider = slider_track(
            format!("aud-vol-slider-{prefix}"),
            format!("{title} volume"),
            150.0,
            shown_frac,
            dragging.is_some(),
            false,
        )
        .on_drag(move |s: &mut AppState, d, _| {
            let ratio = slider_drag_fraction(d, shown_frac);
            let next = (ratio * 100.0).round() as i32;
            match d.phase {
                Phase::Down | Phase::Move => {
                    if is_output {
                        s.pc.audio_ui.dragging_output_vol = Some(next);
                    } else {
                        s.pc.audio_ui.dragging_mic_vol = Some(next);
                    }
                }
                Phase::Up => {
                    if d.cancelled() {
                        if is_output {
                            s.pc.audio_ui.dragging_output_vol = None;
                        } else {
                            s.pc.audio_ui.dragging_mic_vol = None;
                        }
                    } else {
                        s.commit_audio_volume(is_output, next);
                    }
                }
            }
        });
        let slider = slider_range(
            slider,
            f64::from(shown),
            0.0,
            100.0,
            1.0,
            true,
            move |s: &mut AppState, v| s.commit_audio_volume(is_output, v.round() as i32),
        );
        rows.push(device_row(
            "Volume",
            None,
            vol_err,
            Some(
                row().gap(10.0).center_y().child(slider).child(
                    text(format!("{shown}%"))
                        .font(type_small())
                        .color(fg_muted()),
                ),
            ),
        ));
    }

    if let Some(muted) = ep.muted {
        rows.push(device_row(
            "Mute",
            None,
            mute_err,
            Some(device_switch_press(
                format!("aud-mute-{prefix}"),
                format!("Mute {title}"),
                muted,
                false,
                move |s: &mut AppState| s.commit_audio_mute(is_output, !muted),
            )),
        ));
    }

    device_panel(title, rows)
}

fn voice_panel(s: &AppState) -> Option<El> {
    let voice = &s.pc.audio.as_ref()?.voice;
    let rows = vec![
        device_row(
            "Exo cleans your microphone automatically.",
            None,
            None,
            None,
        ),
        device_row(
            "Talks by",
            None,
            None,
            Some(status_badge(
                if voice.push_to_talk {
                    "Push to talk".into()
                } else {
                    "Voice activity".into()
                },
                BadgeTone::Neutral,
            )),
        ),
    ];
    Some(device_panel("Exo Voice", rows))
}

pub fn audio_page(
    s: &AppState,
    output: Option<&PeripheralCard>,
    mic: Option<&PeripheralCard>,
    display_name: String,
    status: String,
    scale: f32,
) -> El {
    let img_url =
        s.pc.device_images
            .get("audio:worn")
            .or_else(|| output.and_then(|d| s.pc.device_images.get(&d.id)));
    let flight_id = output.or(mic).map(|d| format!("device-media-{}", d.id));
    let media = device_hero_media(
        img_url.and_then(|u| s.device_image(u, scale)),
        exo_kit::icon_volume(64.0, fg_muted()),
        flight_id,
    );

    let out_ep = s.pc.audio.as_ref().and_then(|a| a.output.as_ref());
    let mut stats = Vec::new();
    if let Some(o) = output {
        stats.push(("Playing on", o.name.clone()));
    }
    if let Some(m) = mic {
        stats.push(("Microphone", m.name.clone()));
    }
    if let Some(fmt) = out_ep.and_then(|e| e.format.as_ref()) {
        stats.push(("Format", fmt.rate_khz()));
    }
    if let Some(vol) = out_ep.and_then(|e| e.volume) {
        let val = if out_ep.and_then(|e| e.muted).unwrap_or(false) {
            "Muted".to_string()
        } else {
            format!("{vol}%")
        };
        stats.push(("Volume", val));
    }

    let worn = output.is_some_and(|o| {
        o.model.as_deref() != Some("speakers") && o.model.as_deref() != Some("monitor")
    });

    let mut col_a = Vec::new();
    let mut col_b = Vec::new();
    let mut sound = Vec::new();
    if let Some(rows) = apo_rows(s) {
        sound.extend(rows);
    }
    if worn && let Some(rows) = headphone_rows(s) {
        sound.extend(rows);
    }
    if let Some(rows) = sound_rows(s) {
        sound.extend(rows);
    }
    if let Some(rows) = night_rows(s) {
        sound.extend(rows);
    }
    if !sound.is_empty() {
        col_a.push(device_panel("Sound", sound));
    }
    if let (Some(_), Some(ep)) = (output, s.pc.audio.as_ref().and_then(|a| a.output.as_ref())) {
        col_a.push(endpoint_panel(s, "Output", true, ep));
    }
    if let (Some(_), Some(ep)) = (mic, s.pc.audio.as_ref().and_then(|a| a.mic.as_ref())) {
        col_b.push(endpoint_panel(s, "Microphone", false, ep));
    }
    if let Some(p) = voice_panel(s) {
        col_b.push(p);
    }

    device_page_shell_columns_no_rescan(
        DevicePageHeader {
            key: "room-devices-audio",
            name: display_name,
            status,
            media,
            stats,
            credit: Some("Corrections by AutoEq, sound by Equalizer APO"),
        },
        col_a,
        col_b,
        |s| {
            s.pc.selected_device_id = None;
            s.pc.audio_ui.open_picker = None;
            s.pc.audio_ui.headphone_picker_open = false;
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_words_and_short_match_react() {
        let cpu = PeripheralPort {
            r#where: Some("cpu".into()),
            hubs: 0,
            ..Default::default()
        };
        assert_eq!(port_words(&cpu), "Processor’s own USB");
        assert_eq!(port_short(&cpu).as_deref(), Some("Processor USB"));

        let hub = PeripheralPort {
            r#where: Some("chipset".into()),
            hubs: 2,
            ..Default::default()
        };
        assert_eq!(port_words(&hub), "Through 2 hubs and the chipset");
        assert_eq!(
            port_short(&hub).as_deref(),
            Some("Motherboard chipset USB via hub")
        );
    }

    #[test]
    fn filter_headphones_matches_multi_word_and_caps_at_six() {
        let list: Vec<EqHeadphone> = (0..10)
            .map(|i| EqHeadphone {
                id: format!("id-{i}"),
                name: format!("Sennheiser HD 6{i}0"),
                source: "oratory1990".into(),
                form: "over-ear".into(),
            })
            .collect();
        assert!(filter_headphones(&list, "   ").is_empty());
        let hits = filter_headphones(&list, "hd senn");
        assert_eq!(hits.len(), 6);
        assert_eq!(filter_headphones(&list, "hd 600").len(), 1);
    }

    #[test]
    fn night_schedule_resolution_and_legacy_settings_compatibility() {
        let nl_on_day = resolve_night_schedule(14 * 60, true, None, Some((19 * 60, 6 * 60)));
        assert_eq!(nl_on_day.source, NightScheduleSource::WindowsNightLight);
        assert!(nl_on_day.active);

        let nl_sched_in =
            resolve_night_schedule(22 * 60, false, Some((21 * 60 + 30, 6 * 60 + 30)), None);
        assert_eq!(nl_sched_in.source, NightScheduleSource::WindowsNightLight);
        assert!(nl_sched_in.active);

        let nl_sched_out =
            resolve_night_schedule(13 * 60, false, Some((21 * 60 + 30, 6 * 60 + 30)), None);
        assert_eq!(nl_sched_out.source, NightScheduleSource::WindowsNightLight);
        assert!(!nl_sched_out.active);

        let sun_in =
            resolve_night_schedule(20 * 60, false, None, Some((18 * 60 + 45, 6 * 60 + 15)));
        assert_eq!(sun_in.source, NightScheduleSource::SunsetToSunrise);
        assert!(sun_in.active);

        let sun_out =
            resolve_night_schedule(10 * 60, false, None, Some((18 * 60 + 45, 6 * 60 + 15)));
        assert_eq!(sun_out.source, NightScheduleSource::SunsetToSunrise);
        assert!(!sun_out.active);

        assert_eq!(
            resolve_night_schedule(20 * 60 + 59, false, None, None),
            NightSchedule {
                source: NightScheduleSource::Fixed,
                active: false,
            }
        );
        assert_eq!(
            resolve_night_schedule(21 * 60, false, None, None),
            NightSchedule {
                source: NightScheduleSource::Fixed,
                active: true,
            }
        );
        assert_eq!(
            resolve_night_schedule(2 * 60, false, None, None),
            NightSchedule {
                source: NightScheduleSource::Fixed,
                active: true,
            }
        );
        assert_eq!(
            resolve_night_schedule(6 * 60 + 59, false, None, None),
            NightSchedule {
                source: NightScheduleSource::Fixed,
                active: true,
            }
        );
        assert_eq!(
            resolve_night_schedule(7 * 60, false, None, None),
            NightSchedule {
                source: NightScheduleSource::Fixed,
                active: false,
            }
        );

        let legacy: exo_rpc::EqNightState = serde_json::from_str(
            r#"{"on":true,"start":"23:30","end":"05:00","sync":false,"now":false}"#,
        )
        .expect("legacy custom night hours deserialize cleanly");
        assert!(legacy.on);
        assert!(!legacy.now);
        assert!(legacy.source.is_empty());

        assert_eq!(
            night_schedule_detail(&exo_rpc::EqNightState {
                on: false,
                now: false,
                source: "windows_night_light".into(),
            }),
            "Follows Windows Night light"
        );
        assert_eq!(
            night_schedule_detail(&exo_rpc::EqNightState {
                on: true,
                now: true,
                source: "windows_night_light".into(),
            }),
            "Follows Windows Night light · On now"
        );
        assert_eq!(
            night_schedule_detail(&exo_rpc::EqNightState {
                on: true,
                now: false,
                source: "sunset_to_sunrise".into(),
            }),
            "On from sunset to sunrise"
        );
        assert_eq!(
            night_schedule_detail(&exo_rpc::EqNightState {
                on: true,
                now: false,
                source: "fixed".into(),
            }),
            "On from 9 PM to 7 AM"
        );
    }

    #[test]
    fn night_shift_keeps_only_on_off_switch_and_plain_detail_line() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:out".into());
        s.pc.audio_ui = AudioEqUiState::demo();
        if let Some(ref mut eq) = s.pc.audio_ui.eq {
            eq.night.on = true;
            eq.night.now = false;
            eq.night.source = "windows_night_light".into();
        }
        let mut rt = Runtime::new(s, shell::view, (1280.0, 1800.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("eq-night-toggle").is_some());
        assert!(rt.presented("set-sub-Softer highs at night").is_some());
        assert_eq!(
            night_schedule_detail(&rt.state.pc.audio_ui.eq.as_ref().unwrap().night),
            "Follows Windows Night light"
        );
        assert!(rt.find("eq-night-sync").is_none());
        assert!(rt.find("eq-night-start").is_none());
        assert!(rt.find("eq-night-end").is_none());
        assert!(rt.presented("eq-time-picker").is_none());

        rt.update(|s, _| {
            if let Some(ref mut eq) = s.pc.audio_ui.eq {
                eq.night.source = "sunset_to_sunrise".into();
            }
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("set-sub-Softer highs at night").is_some());
        assert_eq!(
            night_schedule_detail(&rt.state.pc.audio_ui.eq.as_ref().unwrap().night),
            "On from sunset to sunrise"
        );
        assert!(rt.find("eq-night-sync").is_none());
        assert!(rt.find("eq-night-start").is_none());
        assert!(rt.find("eq-night-end").is_none());
    }

    #[test]
    fn system_eq_disclosure_requires_explicit_confirm_and_matches_required_copy() {
        assert_eq!(
            SYSTEM_EQ_DRM_DISCLOSURE,
            "Some protected audio playback (DRM streams) may not play while system-wide EQ is on. You can turn it off any time."
        );
        let mut s = AppState::default();
        s.pc.audio_ui = AudioEqUiState::demo();
        assert!(!s.pc.audio_ui.eq.as_ref().unwrap().apo.system_eq_enabled);
        assert!(!s.pc.audio_ui.system_eq_disclosure_open);

        s.open_system_eq_disclosure();
        assert!(s.pc.audio_ui.system_eq_disclosure_open);
        assert!(!s.pc.audio_ui.eq.as_ref().unwrap().apo.system_eq_enabled);
        assert!(apo_rows(&s).is_some());

        s.cancel_system_eq_disclosure();
        assert!(!s.pc.audio_ui.system_eq_disclosure_open);
        assert!(!s.pc.audio_ui.eq.as_ref().unwrap().apo.system_eq_enabled);

        s.open_system_eq_disclosure();
        s.confirm_enable_system_eq();
        assert!(!s.pc.audio_ui.system_eq_disclosure_open);
        let apo = &s.pc.audio_ui.eq.as_ref().unwrap().apo;
        assert!(apo.system_eq_enabled);
        assert!(apo.drm_disclosure_accepted);
    }

    #[test]
    fn launch_health_check_prompts_reenable_without_auto_elevating() {
        let mut s = AppState::default();
        let mut eq = AudioEqUiState::demo().eq.unwrap();
        eq.apo.system_eq_enabled = true;
        eq.apo.needs_reenable = true;
        eq.apo.reenable_reason = Some("protected-audiodg-reset".into());

        s.apply_eq_state(eq);
        assert!(s.pc.audio_ui.eq_busy_row.is_none());
        let notice = s
            .notices
            .iter()
            .find(|n| n.key_id.as_deref() == Some(SYSTEM_EQ_REENABLE_NOTICE_KEY))
            .expect("reenable prompt notice pushed");
        let action = notice.action.as_ref().expect("reenable action present");
        assert_eq!(action.label, "Re-enable system EQ");
        assert!(matches!(
            action.kind,
            NoticeActionKind::ReenableSystemEq { .. }
        ));
        assert!(apo_rows(&s).is_some());

        let mut healthy = s.pc.audio_ui.eq.clone().unwrap();
        healthy.apo.needs_reenable = false;
        healthy.apo.reenable_reason = None;
        s.apply_eq_state(healthy);
        assert!(
            !s.notices
                .iter()
                .any(|n| n.key_id.as_deref() == Some(SYSTEM_EQ_REENABLE_NOTICE_KEY))
        );
    }

    #[test]
    fn format_thousands_and_local_datetime_helpers_work() {
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(9_412), "9,412");
        assert_eq!(format_thousands(1_234_567), "1,234,567");
        assert_eq!(
            format_local_date_with_zone("2026-06-10T18:30:00Z", exo_rpc::local_time::to_utc_date),
            "Jun 10, 2026"
        );
        assert_eq!(
            format_local_datetime_with_zone(
                "2026-06-10T18:30:00Z",
                exo_rpc::local_time::to_utc_date
            ),
            "Jun 10, 2026, 6:30 PM"
        );
        assert_eq!(
            format_local_date_with_zone("2026-06-10", exo_rpc::local_time::to_utc_date),
            "Jun 10, 2026"
        );
    }

    #[test]
    fn disabled_audio_switch_and_buttons_drop_handlers() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:out".into());
        s.pc.audio_ui = AudioEqUiState::demo();
        s.pc.audio_ui.eq_busy_row = Some("night".into());
        let mut rt = Runtime::new(s, shell::view, (1280.0, 1600.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let before_night = rt.state.pc.audio_ui.eq.as_ref().unwrap().night.on;
        let (sx, sy) = rt.find("eq-night-toggle").expect("eq-night-toggle switch");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.pc.audio_ui.eq.as_ref().unwrap().night.on,
            before_night,
            "busy switch must not fire handler"
        );

        rt.update(|s, _| s.pc.audio_ui.eq_busy_row = Some("compare".into()));
        rt.frame(2.0 / 60.0);
        let before_cmp = rt.state.pc.audio_ui.eq.as_ref().unwrap().comparing;
        let (bx, by) = rt.find("eq-compare").expect("eq-compare button");
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(3.0 / 60.0);
        assert_eq!(
            rt.state.pc.audio_ui.eq.as_ref().unwrap().comparing,
            before_cmp,
            "busy compare button must not fire handler"
        );
    }

    #[test]
    fn audio_pickers_close_on_escape_before_closing_page() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Key, KeyEvent, Mods, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:out".into());
        s.pc.audio_ui = AudioEqUiState::demo();
        if let Some(ref mut eq) = s.pc.audio_ui.eq {
            eq.night.on = true;
        }
        s.pc.audio_ui.headphones_list = Some(vec![EqHeadphone {
            id: "long-iem".into(),
            name: "Sennheiser HD 600 Reference Studio Audiophile Open-Back Monitoring Headphones"
                .into(),
            source: "oratory1990".into(),
            form: "over-ear".into(),
        }]);
        let mut rt = Runtime::new(s, shell::view, (1280.0, 1800.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let (hx, hy) = rt.find("eq-hp-pick").expect("headphone picker trigger");
        rt.pointer_down(hx, hy);
        rt.pointer_up(hx, hy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pc.audio_ui.headphone_picker_open);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        assert!(
            !rt.state.pc.audio_ui.headphone_picker_open,
            "Escape closes headphone picker"
        );
        assert_eq!(
            rt.state.pc.selected_device_id.as_deref(),
            Some("dev:out"),
            "Escape on picker must keep Audio page open"
        );

        let (fx, fy) = rt.find("aud-fmt-btn-out").expect("format picker trigger");
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        rt.frame(3.0 / 60.0);
        assert_eq!(
            rt.state.pc.audio_ui.open_picker.as_deref(),
            Some("audio-fmt-out")
        );
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(
            rt.state.pc.audio_ui.open_picker.is_none(),
            "Escape closes format picker"
        );
        assert_eq!(rt.state.pc.selected_device_id.as_deref(), Some("dev:out"));
        assert!(rt.find("eq-night-sync").is_none());
        assert!(rt.find("eq-night-start").is_none());
        assert!(rt.find("eq-night-end").is_none());
    }

    #[test]
    fn audio_long_description_does_not_overlap_controls() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:out".into());
        s.pc.audio_ui = AudioEqUiState::demo();
        s.pc.audio_ui.system_eq_disclosure_open = true;
        let mut rt = Runtime::new(s, shell::view, (1280.0, 1400.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let (sub_rect, _) = rt
            .presented("set-sub-Before turning on system-wide EQ")
            .expect("long DRM disclosure text");
        let (btn_rect, _) = rt
            .presented("eq-disclosure-cancel")
            .expect("disclosure cancel button");
        assert!(
            sub_rect[0] + sub_rect[2] <= btn_rect[0] + 1.0,
            "long row detail ({sub_rect:?}) must not run under control ({btn_rect:?})"
        );
    }

    #[test]
    fn exo_voice_panel_shows_plain_status_and_only_real_choices() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:out".into());
        s.pc.audio_ui = AudioEqUiState::demo();
        s.pc.audio = Some(exo_rpc::AudioReadReply {
            ok: true,
            output: Some(exo_rpc::AudioEndpoint {
                volume: Some(80),
                muted: Some(false),
                format: Some(exo_rpc::AudioFormatInfo {
                    rate: 48000,
                    bits: 24,
                    channels: 2,
                }),
            }),
            mic: Some(exo_rpc::AudioEndpoint {
                volume: Some(90),
                muted: Some(false),
                format: None,
            }),
            voice: exo_rpc::AudioVoiceInfo {
                custom: true,
                noise: "off".into(),
                push_to_talk: false,
                sensitivity: Some(-42.0),
                focus: true,
            },
        });
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        assert!(a11y.contains("Exo cleans your microphone automatically."));
        assert!(a11y.contains("Talks by"));
        assert!(a11y.contains("Voice activity"));
        for removed in ["Noise suppression", "Input sensitivity", "Voice Focus"] {
            assert!(
                !a11y.contains(removed),
                "{removed:?} must not appear in Exo Voice card"
            );
        }
        assert!(rt.find("aud-mute-out").is_some());
        assert!(rt.find("aud-vol-slider-out").is_some());
    }

    #[test]
    fn softer_highs_switch_a11y_label_matches_row_title() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:out".into());
        s.pc.audio_ui = AudioEqUiState::demo();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                n.role() == rune::accesskit::Role::Switch
                    && n.label() == Some("Softer highs at night")
            }),
            "Softer highs at night switch must use matching accessible label"
        );
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Night Shift")),
            "Switch must not expose old 'Night Shift' label"
        );
    }
}
