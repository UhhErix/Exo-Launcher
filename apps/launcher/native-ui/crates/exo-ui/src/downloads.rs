use crate::events::{EventRegistry, HostEventKind};
use crate::state::AppState;
use exo_kit::{
    Btn, COVER_RATIO, ConfirmDialog, DOWNLOAD_ART_W, DOWNLOADS_W, EmptyTone, FG, IconBtn, ListRow,
    PAGE_X, PRIMARY_FG, RADIUS_SMALL, SHEET_BODY_PAD_Y, SHEET_HEAD_X, SHEET_SECTION_GAP, Switch,
    TOP_BAR_H, art_image, bad, close_group_focused, controls, empty_state, fg_secondary,
    fg_tertiary, icon_chevron_down, icon_chevron_up, icon_pause, icon_play, modal_host,
    progress_bar_fill, rows_of, scaled, section_head, sheet_header, spinner, type_body,
    type_detail,
};
use exo_rpc::{ActionResult, HostEvent, InstallProgress};
use rune::{El, col, el, row, text};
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
    pub confirm_cancel: Option<String>,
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
        self.downloads.confirm_cancel = None;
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

fn download_art(s: &AppState, line: &DownloadLine, scale: f32) -> El {
    let art = s
        .games
        .iter()
        .find(|g| g.id == line.game_id)
        .and_then(|g| s.cover_image_sized(g, DOWNLOAD_ART_W * COVER_RATIO, scale));
    el().key(format!("dl-art-{}", line.game_id))
        .size(DOWNLOAD_ART_W, DOWNLOAD_ART_W * COVER_RATIO)
        .child(art_image(
            art.as_ref().map(|img| img.pixels()),
            RADIUS_SMALL,
        ))
}

fn download_row(
    s: &AppState,
    scale: f32,
    line: &DownloadLine,
    busy: bool,
    progress: Option<&InstallProgress>,
    actions: Vec<El>,
) -> El {
    let pct = progress.map(|p| p.percent.clamp(0.0, 100.0));
    let mut parts = vec![store_display_name(&line.store).to_string()];
    if let Some(p) = progress {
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
    }
    if busy {
        parts.push("Updating…".into());
    }

    let gid_auto = line.game_id.clone();
    let next_auto = !line.auto_update;
    let auto = row()
        .gap(10.0)
        .center_y()
        .mr(8.0)
        .child(
            text("Update automatically")
                .font(type_detail())
                .color(fg_tertiary())
                .a11y_hidden(),
        )
        .child(
            Switch::new(
                format!("dl-auto-{}", line.game_id),
                format!("Update automatically, {}", line.title),
                line.auto_update,
            )
            .compact()
            .disabled(busy)
            .on_press(move |s: &mut AppState| {
                s.downloads_set_auto_update(gid_auto.clone(), next_auto);
            }),
        );
    let mut items = vec![auto];
    items.extend(actions);

    ListRow::new(line.title.clone())
        .key(format!("dl-row-{}", line.game_id))
        .icon(download_art(s, line, scale))
        .detail(Some(parts.join(" · ")))
        .below(pct.map(|percent| {
            el().w_full().pt(10.0).child(
                progress_bar_fill((percent / 100.0) as f32)
                    .key(format!("dl-progress-{}", line.game_id)),
            )
        }))
        .control(controls(items))
        .build()
}

fn group_section(title: &'static str, rows: Vec<El>) -> El {
    col()
        .w_full()
        .child(section_head(title, None))
        .child(rows_of(rows))
}

fn sheet_bounds(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_X).max(320.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TOP_BAR_H - 2.0 * PAGE_X).max(240.0)
    } else {
        f32::MAX
    };
    (scaled(DOWNLOADS_W).min(w_room), scaled(760.0).min(h_room))
}

pub fn layers(s: &AppState, scale: f32) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let list = s.downloads.list.as_ref();
    let lines = list.map(|l| l.lines.as_slice()).unwrap_or(&[]);
    let busy_all = s.downloads.busy_key.as_deref() == Some("all");
    let paused_by_player = list.is_some_and(|l| l.paused_by_player);

    let head_btn = if lines.is_empty() {
        None
    } else if paused_by_player {
        Some(
            Btn::primary("dl-resume-all", "Resume all downloads")
                .icon(icon_play(16.0, PRIMARY_FG))
                .busy(busy_all)
                .on_press(|s: &mut AppState| s.downloads_resume_all()),
        )
    } else {
        Some(
            IconBtn::quiet("dl-pause-all", "Pause all downloads", icon_pause(16.0, FG))
                .busy(busy_all)
                .on_press(|s: &mut AppState| s.downloads_pause_all()),
        )
    };

    let mut actions: Vec<El> = head_btn.into_iter().collect();
    actions.push(close_group_focused(
        "dl-close",
        "Close downloads",
        |s: &mut AppState| s.close_downloads(),
    ));
    let header = sheet_header("Downloads", None, actions);

    let mut body = Vec::new();

    if let Some(ref err) = s.downloads.error {
        body.push(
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
                    Btn::quiet("dl-retry", "Try again")
                        .on_press(|s: &mut AppState| s.load_downloads()),
                ),
        );
    }

    if let Some(held) =
        list.and_then(|l| (!l.paused_by_player).then_some(l.held.as_deref()).flatten())
        && !held.trim().is_empty()
    {
        body.push(
            text(held.to_string())
                .font(type_body())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    }

    if list.is_none() && (s.downloads.loading || s.downloads.error.is_none()) {
        body.push(
            row()
                .key("dl-loading")
                .w_full()
                .py(48.0)
                .gap(10.0)
                .center()
                .child(spinner("dl-loading-spinner", 16.0, FG))
                .child(
                    text("Loading downloads…")
                        .font(type_body())
                        .color(fg_secondary()),
                ),
        );
    } else if list.is_some() && lines.is_empty() {
        body.push(empty_state(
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
                        IconBtn::quiet(
                            format!("dl-pause-{}", line.game_id),
                            format!("Pause {}", line.title),
                            icon_pause(16.0, FG),
                        )
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| s.downloads_pause(gid.clone())),
                    );
                }
                let gid_stop = line.game_id.clone();
                acts.push(
                    Btn::destructive(format!("dl-stop-{}", line.game_id), "Cancel")
                        .aria_label(format!("Cancel download of {}", line.title))
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| {
                            s.downloads.confirm_cancel = Some(gid_stop.clone());
                        }),
                );
                download_row(s, scale, line, busy, prog, acts)
            })
            .collect();
        body.push(group_section("In progress", rows));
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
                    .disabled(i == 0 || busy)
                    .on_press(move |s: &mut AppState| s.downloads_move(gid_up.clone(), -1)),
                    IconBtn::quiet(
                        format!("dl-dn-{}", line.game_id),
                        format!("Move {} down in the queue", line.title),
                        icon_chevron_down(16.0, FG),
                    )
                    .disabled(i + 1 == total || busy)
                    .on_press(move |s: &mut AppState| s.downloads_move(gid_dn.clone(), 1)),
                    Btn::quiet(format!("dl-rm-{}", line.game_id), "Remove")
                        .aria_label(format!("Remove {} from the queue", line.title))
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| s.downloads_dequeue(gid_rm.clone())),
                ];
                download_row(s, scale, line, busy, None, acts)
            })
            .collect();
        body.push(group_section("Up next", rows));
    }

    if !paused.is_empty() {
        let rows = paused
            .into_iter()
            .map(|line| {
                let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
                let gid_res = line.game_id.clone();
                let gid_rm = line.game_id.clone();
                let acts = vec![
                    IconBtn::quiet(
                        format!("dl-resume-{}", line.game_id),
                        format!("Resume {}", line.title),
                        icon_play(16.0, FG),
                    )
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| s.downloads_resume(gid_res.clone())),
                    Btn::quiet(format!("dl-prm-{}", line.game_id), "Remove")
                        .aria_label(format!("Remove {} from the queue", line.title))
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| s.downloads_dequeue(gid_rm.clone())),
                ];
                download_row(s, scale, line, busy, None, acts)
            })
            .collect();
        body.push(group_section("Paused", rows));
    }

    let (card_w, card_h) = sheet_bounds(s);

    let confirm = s.downloads.confirm_cancel.as_ref().and_then(|id| {
        let line = lines
            .iter()
            .find(|l| l.game_id == *id && l.state == "running")?;
        Some(cancel_dialog(id.clone(), &line.title))
    });
    let mut out = vec![
        modal_host("downloads-sheet", |s: &mut AppState| s.close_downloads())
            .label("Downloads")
            .width(card_w)
            .max_h(card_h)
            .return_focus("top-downloads-btn")
            .header(header)
            .body_padding(SHEET_HEAD_X, SHEET_BODY_PAD_Y)
            .body_gap(SHEET_SECTION_GAP)
            .children(body)
            .build(),
    ];
    out.extend(confirm);
    out
}

fn cancel_dialog(game_id: String, title: &str) -> El {
    ConfirmDialog::new(
        "dl-cancel",
        format!("Cancel the download of {title}?"),
        "Cancel download",
        |s: &mut AppState, _| s.downloads.confirm_cancel = None,
        move |s: &mut AppState, _| {
            s.downloads.confirm_cancel = None;
            s.downloads_cancel(game_id.clone());
        },
    )
    .body("The download stops and what has downloaded so far is thrown away.")
    .cancel_label("Keep downloading")
    .destructive(true)
    .build()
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
        let els = layers(&s, 1.0);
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
