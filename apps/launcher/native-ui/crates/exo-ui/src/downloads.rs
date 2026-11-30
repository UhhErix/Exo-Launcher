use crate::events::{EventRegistry, HostEventKind};
use crate::state::AppState;
use exo_kit::{
    Btn, DISABLED_ALPHA, EmptyTone, ExoGlass, ExoScrollBar, FG, GlassBackdrop, IconBtn,
    PAGE_GUTTER, PAGE_SCROLL_FADE_BOTTOM, PAGE_SCROLL_FADE_TOP, PRIMARY_FG, RADIUS_SHEET,
    ROW_CONTROL_GAP, SPRING_BASE, SPRING_QUICK, TITLEBAR_HEIGHT, apply_glass_over, bad, card_of,
    divider, empty_state, fg_muted, icon_chevron_down, icon_chevron_up, icon_close, icon_pause,
    icon_play, modal_card_transition, progress_bar_fill, scaled, scrim_fill, section_head, spinner,
    switch_pill_keyed, type_body, type_section, type_small, type_title,
};
use exo_rpc::{ActionResult, HostEvent, InstallProgress};
use rune::{Cursor, El, ScrollFade, ScrollSpec, Transition, col, row, text};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadLine {
    pub game_id: String,
    pub title: String,
    pub store: String,
    pub state: String,
    pub can_pause: bool,
    pub auto_update: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadsList {
    pub lines: Vec<DownloadLine>,
    pub paused_by_player: bool,
    pub held: Option<String>,
}

impl DownloadsList {
    pub fn from_json(v: &Value) -> Self {
        let lines = v
            .get("lines")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|item| DownloadLine {
                        game_id: item
                            .get("gameId")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        title: item
                            .get("title")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        store: item
                            .get("store")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        state: item
                            .get("state")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        can_pause: item
                            .get("canPause")
                            .and_then(|b| b.as_bool())
                            .unwrap_or(false),
                        auto_update: item
                            .get("autoUpdate")
                            .and_then(|b| b.as_bool())
                            .unwrap_or(false),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            lines,
            paused_by_player: v
                .get("pausedByPlayer")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            held: v
                .get("held")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProgressDisplaySig {
    game_id: String,
    percent: i32,
    phase: String,
    status: Option<String>,
    speed: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DownloadsState {
    pub open: bool,
    pub loading: bool,
    pub list: Option<DownloadsList>,
    pub busy_key: Option<String>,
    pub error: Option<String>,
    last_progress_sig: Option<ProgressDisplaySig>,
}

pub fn format_speed(bytes_per_second: Option<f64>) -> Option<String> {
    let bps = bytes_per_second?;
    if !bps.is_finite() || bps <= 0.0 {
        return None;
    }
    if bps >= 1_048_576.0 {
        Some(format!("{:.1} MB/s", bps / 1_048_576.0))
    } else {
        Some(format!("{} KB/s", (bps / 1024.0).round() as u64))
    }
}

pub fn store_display_name(store: &str) -> &str {
    match store {
        "steam" => "Steam",
        "epic" => "Epic",
        "gog" => "GOG",
        "amazon" => "Amazon",
        "riot" => "Riot",
        "xbox" => "Xbox",
        "ea" => "EA",
        "ubisoft" => "Ubisoft",
        "battlenet" => "Battle.net",
        other => other,
    }
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on(HostEventKind::InstallQueue, |state, _| {
        if state.downloads.open {
            state.load_downloads();
        }
        state.downloads.open
    });
    reg.on(HostEventKind::InstallProgress, |state, ev| {
        let HostEvent::InstallProgress(p) = ev else {
            return false;
        };
        let noticed = state.apply_transfer_notice(&p);
        if !state.downloads.open {
            return noticed;
        }
        if !p.is_active {
            state.downloads.last_progress_sig = None;
            state.load_downloads();
            return true;
        }
        let sig = ProgressDisplaySig {
            game_id: p.game_id.clone().unwrap_or_default(),
            percent: p.percent.clamp(0.0, 100.0).round() as i32,
            phase: p.phase.clone(),
            status: p.status.clone(),
            speed: format_speed(Some(p.bytes_per_second as f64)),
        };
        let changed = state.downloads.last_progress_sig.as_ref() != Some(&sig);
        state.downloads.last_progress_sig = Some(sig);
        changed || noticed
    });
}

impl AppState {
    fn apply_transfer_notice(&mut self, p: &InstallProgress) -> bool {
        let Some(game_id) = p.game_id.as_deref().filter(|id| !id.is_empty()) else {
            return false;
        };
        let key = format!("transfer:{game_id}");
        if p.phase != "failed" {
            return (p.is_active || p.phase == "completed" || p.phase == "cancelled")
                && self.dismiss_notice_by_key(&key);
        }
        let title = self
            .games
            .iter()
            .find(|g| g.id == game_id)
            .map(|g| g.title.clone());
        let text = p
            .status
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                "The install or update didn’t finish. Try again from Downloads.".into()
            });
        let action = game_id
            .starts_with("steam:")
            .then(|| crate::notice::NoticeActionSpec {
                label: "Open Steam downloads".into(),
                primary: false,
                danger: false,
                busy: false,
                confirm: None,
                kind: crate::notice::NoticeActionKind::OpenSteamDownloads,
            });
        self.push_rich_notice(crate::notice::RichNoticeSpec {
            key_id: Some(key),
            title,
            text,
            tone: crate::state::NoticeTone::Bad,
            action,
            ..Default::default()
        }) != 0
    }

    pub fn open_downloads(&mut self) {
        self.close_context_menu();
        self.close_dropdown();
        self.library_more_open = false;
        self.library_add_open = false;
        self.library_filter_open = false;
        self.downloads.open = true;
        self.downloads.error = None;
        self.downloads.last_progress_sig = None;
        self.load_downloads();
        self.load_install_progress();
    }

    pub fn close_downloads(&mut self) {
        self.downloads.open = false;
        self.downloads.last_progress_sig = None;
    }

    pub fn load_downloads(&mut self) {
        self.downloads.loading = true;
        #[cfg(windows)]
        self.call_host_async(
            "downloads.list",
            json!({}),
            |s, res: Result<Value, String>| {
                s.downloads.loading = false;
                match res {
                    Ok(val) => {
                        s.downloads.list = Some(DownloadsList::from_json(&val));
                        s.downloads.error = None;
                    }
                    Err(_) => {
                        s.downloads.error = Some("Unable to load downloads. Try again.".into());
                    }
                }
            },
        );
    }

    fn load_install_progress(&mut self) {
        #[cfg(windows)]
        self.call_host_async(
            "game.progress",
            json!({}),
            |s, res: Result<InstallProgress, String>| {
                if let Ok(progress) = res {
                    s.install_progress = progress.is_active.then_some(progress);
                }
            },
        );
    }

    fn run_download_action(&mut self, key: String, method: &'static str, params: Value) {
        self.downloads.busy_key = Some(key);
        self.downloads.error = None;
        #[cfg(windows)]
        self.call_host_async(method, params, |s, res: Result<ActionResult, String>| {
            s.downloads.busy_key = None;
            match res {
                Ok(reply) => {
                    if !reply.ok {
                        s.downloads.error = Some(
                            reply
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| {
                                    "Unable to change the download. Try again.".into()
                                }),
                        );
                    }
                }
                Err(_) => {
                    s.downloads.error = Some("Unable to change the download. Try again.".into());
                }
            }
            s.load_downloads();
        });
        #[cfg(not(windows))]
        let _ = (method, params);
    }

    pub fn downloads_pause_all(&mut self) {
        self.run_download_action("all".into(), "downloads.pauseAll", json!({}));
    }

    pub fn downloads_resume_all(&mut self) {
        self.run_download_action("all".into(), "downloads.resumeAll", json!({}));
    }

    pub fn downloads_move(&mut self, game_id: String, by: i32) {
        let key = game_id.clone();
        self.run_download_action(key, "downloads.move", json!({ "id": game_id, "by": by }));
    }

    pub fn downloads_dequeue(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.dequeue", json!({ "id": game_id }));
    }

    pub fn downloads_resume(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.resumeDownload", json!({ "id": game_id }));
    }

    pub fn downloads_pause(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.pauseInstall", json!({ "id": game_id }));
    }

    pub fn downloads_cancel(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.cancelInstall", json!({ "id": game_id }));
    }

    pub fn downloads_set_auto_update(&mut self, game_id: String, on: bool) {
        let key = game_id.clone();
        self.run_download_action(key, "game.autoUpdate", json!({ "id": game_id, "on": on }));
    }
}

fn download_row(
    line: &DownloadLine,
    busy: bool,
    progress: Option<&InstallProgress>,
    actions: Vec<El>,
) -> El {
    let pct = progress.map(|p| p.percent.clamp(0.0, 100.0));
    let detail = if let Some(p) = progress {
        let mut parts: Vec<String> = Vec::new();
        if let Some(ref st) = p.status
            && !st.trim().is_empty()
        {
            parts.push(st.clone());
        }
        if p.bytes_per_second > 0
            && let Some(spd) = format_speed(Some(p.bytes_per_second as f64))
        {
            parts.push(spd);
        }
        if parts.is_empty() {
            store_display_name(&line.store).to_string()
        } else {
            parts.join(" · ")
        }
    } else {
        store_display_name(&line.store).to_string()
    };

    let mut info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            text(line.title.clone())
                .font(type_section())
                .color(FG)
                .w_full()
                .truncate(),
        )
        .child(
            text(detail)
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .truncate(),
        );

    if let Some(percent) = pct {
        info = info.child(
            progress_bar_fill((percent / 100.0) as f32)
                .key(format!("dl-progress-{}", line.game_id))
                .mt(4.0),
        );
    }

    let gid_auto = line.game_id.clone();
    let next_auto = !line.auto_update;
    let mut toggle = switch_pill_keyed(
        format!("dl-auto-{}", line.game_id),
        format!("Update {} automatically", line.title),
        line.auto_update,
    )
    .disabled(busy)
    .focusable(!busy)
    .cursor(if busy {
        Cursor::NotAllowed
    } else {
        Cursor::Pointer
    })
    .opacity(if busy { DISABLED_ALPHA } else { 1.0 });
    if !busy {
        toggle = toggle.on_press(move |s: &mut AppState| {
            s.downloads_set_auto_update(gid_auto.clone(), next_auto);
        });
    }

    let auto_col = row()
        .gap(10.0)
        .center_y()
        .child(
            text("Update automatically")
                .font(type_small())
                .color(fg_muted()),
        )
        .child(toggle);

    let act_col = row()
        .justify_end()
        .center_y()
        .gap(ROW_CONTROL_GAP)
        .children(actions);

    row()
        .key(format!("dl-row-{}", line.game_id))
        .w_full()
        .min_h(scaled(56.0))
        .px(18.0)
        .py(10.0)
        .gap(16.0)
        .center_y()
        .flex_wrap()
        .motion(SPRING_QUICK)
        .child(info)
        .child(auto_col)
        .child(act_col)
}

fn group_section(title: &'static str, rows: Vec<El>) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(section_head(title, None))
        .child(card_of(rows))
}

fn sheet_bounds(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_GUTTER).max(320.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER).max(240.0)
    } else {
        f32::MAX
    };
    (scaled(880.0).min(w_room), scaled(760.0).min(h_room))
}

pub fn layers(s: &AppState) -> Vec<El> {
    let list = s.downloads.list.as_ref();
    let lines = list.map(|l| l.lines.as_slice()).unwrap_or(&[]);
    let busy_all = s.downloads.busy_key.as_deref() == Some("all");
    let paused_by_player = list.is_some_and(|l| l.paused_by_player);

    let head_btn = if lines.is_empty() {
        None
    } else if paused_by_player {
        Some(
            Btn::primary("dl-resume-all", "Resume all downloads")
                .icon(icon_play(14.0, PRIMARY_FG))
                .busy(busy_all)
                .on_press(|s: &mut AppState| s.downloads_resume_all()),
        )
    } else {
        Some(
            Btn::secondary("dl-pause-all", "Pause all downloads")
                .icon(icon_pause(14.0, FG))
                .disabled(busy_all)
                .busy(busy_all)
                .on_press(|s: &mut AppState| s.downloads_pause_all()),
        )
    };

    let close_btn = IconBtn::quiet("dl-close", "Close downloads", icon_close(16.0, FG))
        .on_press(|s: &mut AppState| s.close_downloads())
        .autofocus();

    let header = row()
        .w_full()
        .px(24.0)
        .py(18.0)
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(text("Downloads").font(type_title()).color(FG))
        .child(
            row()
                .gap(ROW_CONTROL_GAP)
                .center_y()
                .children(head_btn)
                .child(close_btn),
        );

    let mut body = col().w_full().px(24.0).py(20.0).gap(16.0);

    if let Some(ref err) = s.downloads.error {
        body = body.child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    text(err.clone())
                        .font(type_body())
                        .color(bad())
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::secondary("dl-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_downloads()),
                ),
        );
    }

    if let Some(held) =
        list.and_then(|l| (!l.paused_by_player).then_some(l.held.as_deref()).flatten())
        && !held.trim().is_empty()
    {
        body = body.child(
            text(held.to_string())
                .font(type_body())
                .color(fg_muted())
                .w_full()
                .wrap(),
        );
    }

    if list.is_none() && (s.downloads.loading || s.downloads.error.is_none()) {
        body = body.child(
            row()
                .key("dl-loading")
                .w_full()
                .py(28.0)
                .gap(10.0)
                .center()
                .child(spinner("dl-loading-spinner", 18.0, FG))
                .child(
                    text("Loading downloads…")
                        .font(type_body())
                        .color(fg_muted()),
                ),
        );
    } else if list.is_some() && lines.is_empty() {
        body = body.child(empty_state(
            "No downloads yet",
            Some("Install or update a game to see it here."),
            None,
            EmptyTone::Neutral,
            Vec::new(),
        ));
    }

    let running: Vec<&DownloadLine> = lines.iter().filter(|l| l.state == "running").collect();
    let queued: Vec<&DownloadLine> = lines.iter().filter(|l| l.state == "queued").collect();
    let paused: Vec<&DownloadLine> = lines.iter().filter(|l| l.state == "paused").collect();

    if !running.is_empty() {
        let rows = running
            .into_iter()
            .map(|line| {
                let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
                let prog = s
                    .install_progress
                    .as_ref()
                    .filter(|p| p.game_id.as_deref() == Some(line.game_id.as_str()));
                let mut acts = Vec::new();
                if line.can_pause {
                    let gid = line.game_id.clone();
                    acts.push(
                        Btn::secondary(format!("dl-pause-{}", line.game_id), "Pause download")
                            .aria_label(format!("Pause {}", line.title))
                            .icon(icon_pause(14.0, FG))
                            .compact()
                            .disabled(busy)
                            .on_press(move |s: &mut AppState| s.downloads_pause(gid.clone())),
                    );
                }
                let gid_stop = line.game_id.clone();
                acts.push(
                    Btn::secondary(format!("dl-stop-{}", line.game_id), "Cancel download")
                        .aria_label(format!("Cancel {}", line.title))
                        .compact()
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| s.downloads_cancel(gid_stop.clone())),
                );
                download_row(line, busy, prog, acts)
            })
            .collect();
        body = body.child(group_section("In progress", rows));
    }

    if !queued.is_empty() {
        let total = queued.len();
        let rows = queued
            .into_iter()
            .enumerate()
            .map(|(i, line)| {
                let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
                let gid_up = line.game_id.clone();
                let gid_dn = line.game_id.clone();
                let gid_rm = line.game_id.clone();
                let acts = vec![
                    IconBtn::quiet(
                        format!("dl-up-{}", line.game_id),
                        format!("Move {} up in the queue", line.title),
                        icon_chevron_up(16.0, FG),
                    )
                    .compact()
                    .disabled(i == 0 || busy)
                    .on_press(move |s: &mut AppState| s.downloads_move(gid_up.clone(), -1)),
                    IconBtn::quiet(
                        format!("dl-dn-{}", line.game_id),
                        format!("Move {} down in the queue", line.title),
                        icon_chevron_down(16.0, FG),
                    )
                    .compact()
                    .disabled(i + 1 == total || busy)
                    .on_press(move |s: &mut AppState| s.downloads_move(gid_dn.clone(), 1)),
                    IconBtn::quiet(
                        format!("dl-rm-{}", line.game_id),
                        format!("Remove {} from the queue", line.title),
                        icon_close(15.0, FG),
                    )
                    .compact()
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| s.downloads_dequeue(gid_rm.clone())),
                ];
                download_row(line, busy, None, acts)
            })
            .collect();
        body = body.child(group_section("Up next", rows));
    }

    if !paused.is_empty() {
        let rows = paused
            .into_iter()
            .map(|line| {
                let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
                let gid_res = line.game_id.clone();
                let gid_rm = line.game_id.clone();
                let acts = vec![
                    Btn::secondary(format!("dl-resume-{}", line.game_id), "Resume download")
                        .aria_label(format!("Resume {}", line.title))
                        .icon(icon_play(14.0, FG))
                        .compact()
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| s.downloads_resume(gid_res.clone())),
                    IconBtn::quiet(
                        format!("dl-prm-{}", line.game_id),
                        format!("Remove {} from the queue", line.title),
                        icon_close(15.0, FG),
                    )
                    .compact()
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| s.downloads_dequeue(gid_rm.clone())),
                ];
                download_row(line, busy, None, acts)
            })
            .collect();
        body = body.child(group_section("Paused", rows));
    }

    let (card_w, card_h) = sheet_bounds(s);

    let card = apply_glass_over(
        col()
            .key("downloads-sheet")
            .w(card_w)
            .role("dialog")
            .label("Downloads")
            .max_h(card_h)
            .radius(RADIUS_SHEET)
            .continuous_corners()
            .clip_rounded(RADIUS_SHEET)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Sheet,
        GlassBackdrop::Black,
    )
    .motion(SPRING_BASE)
    .transition(modal_card_transition())
    .modal(true, |s: &mut AppState| s.close_downloads())
    .modal_live(["top-bar"])
    .modal_scrim(scrim_fill())
    .focus_return("top-downloads-btn")
    .child(header)
    .child(divider())
    .child(
        col()
            .key("downloads-scroll")
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(
                ScrollFade::strength(PAGE_SCROLL_FADE_TOP)
                    .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
            )
            .child(body)
            .amoled_scroll_bar(),
    );

    let host = col()
        .key("downloads-host")
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .padding(PAGE_GUTTER)
        .center()
        .transition(Transition::none())
        .child(card);

    vec![host]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_steam_download_offers_steam_and_clears_when_it_resumes() {
        let mut s = AppState::default();
        let failed = |id: &str, status: &str| {
            HostEvent::InstallProgress(InstallProgress {
                game_id: Some(id.into()),
                phase: "failed".into(),
                status: Some(status.into()),
                ..Default::default()
            })
        };
        assert!(s.apply_host_event(failed("steam:730", "Steam stopped the download.")));
        let n = s.notices.back().expect("failure notice");
        assert_eq!(n.text, "Steam stopped the download.");
        assert_eq!(
            n.action.as_ref().map(|a| a.label.as_str()),
            Some("Open Steam downloads")
        );

        assert!(s.apply_host_event(failed("epic:abc", "The install didn’t finish.")));
        assert!(s.notices.back().expect("epic notice").action.is_none());

        s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
            game_id: Some("steam:730".into()),
            phase: "downloading".into(),
            is_active: true,
            ..Default::default()
        }));
        assert!(
            s.notices
                .iter()
                .all(|n| n.key_id.as_deref() != Some("transfer:steam:730"))
        );
    }

    #[test]
    fn speed_formatting_matches_react_thresholds() {
        assert_eq!(format_speed(None), None);
        assert_eq!(format_speed(Some(0.0)), None);
        assert_eq!(format_speed(Some(-5.0)), None);
        assert_eq!(format_speed(Some(757_760.0)).as_deref(), Some("740 KB/s"));
        assert_eq!(
            format_speed(Some(19_293_798.4)).as_deref(),
            Some("18.4 MB/s")
        );
    }

    #[test]
    fn downloads_sheet_opens_renders_groups_and_closes() {
        let mut s = AppState::default();
        s.downloads.open = true;
        s.downloads.list = Some(DownloadsList {
            lines: vec![
                DownloadLine {
                    game_id: "steam:10".into(),
                    title: "Half-Life".into(),
                    store: "steam".into(),
                    state: "running".into(),
                    can_pause: true,
                    auto_update: true,
                },
                DownloadLine {
                    game_id: "epic:abc".into(),
                    title: "Alan Wake 2".into(),
                    store: "epic".into(),
                    state: "queued".into(),
                    can_pause: false,
                    auto_update: false,
                },
                DownloadLine {
                    game_id: "gog:99".into(),
                    title: "Witcher 3".into(),
                    store: "gog".into(),
                    state: "paused".into(),
                    can_pause: false,
                    auto_update: true,
                },
            ],
            paused_by_player: false,
            held: None,
        });
        let els = layers(&s);
        assert_eq!(els.len(), 1);
        s.close_downloads();
        assert!(!s.downloads.open);
    }

    #[test]
    fn downloads_loading_empty_and_stale_error_states_are_reachable() {
        let mut s = AppState::default();
        s.downloads.open = true;
        s.downloads.loading = true;
        s.downloads.list = None;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("dl-loading").is_some());
        assert!(rt.presented("dl-close").is_some());

        rt.update(|st, _| {
            st.downloads.loading = false;
            st.downloads.list = Some(DownloadsList::default());
            st.downloads.error = Some("That download action failed. Try again.".into());
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(
            rt.presented("dl-retry").is_some(),
            "retry must show even when a list exists"
        );
        let tree = rt.accessibility_tree();
        assert!(
            !tree.nodes.iter().any(|(_, n)| matches!(
                n.label(),
                Some("Pause all downloads" | "Resume all downloads")
            )),
            "Pause all / Resume all must be hidden when empty"
        );
        assert!(rt.presented("dl-pause-all").is_none());
        assert!(rt.presented("dl-resume-all").is_none());

        rt.update(|st, _| {
            st.downloads.list = Some(DownloadsList {
                paused_by_player: false,
                held: None,
                lines: vec![DownloadLine {
                    game_id: "steam:10".into(),
                    title: "Half-Life 2".into(),
                    store: "steam".into(),
                    state: "downloading".into(),
                    ..Default::default()
                }],
            });
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.presented("dl-pause-all").is_some());
    }
}
