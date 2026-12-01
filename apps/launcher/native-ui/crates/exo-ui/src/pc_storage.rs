use crate::pc_ai::short_drive_model;
use crate::pc_state::{compress_words, format_bytes};
use crate::state::AppState;
use exo_kit::{
    Btn, CONTROL_GAP, FG, ListRow, MOTION_IN, Metric, PROGRESS_H, PROGRESS_RADIUS, ROW_GAP,
    ROW_PAD_Y_OPEN, SECTION_GAP, Switch, Tone, back_pill, bad, columns, divider, fg_secondary,
    fg_tertiary, icon_refresh, page_frame, progress_bar, row_note, section_head, status_text,
    track_fill, type_detail, type_row_title, warn,
};
use exo_rpc::{CompressListGame, DriveInfo, DrivesReply};
use rune::{El, Key, col, el, row, text};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const TIB: f64 = GIB * 1024.0;

pub(crate) fn format_gb_short(gb: f64) -> String {
    if gb >= 1000.0 {
        format!("{:.1} TB", gb / 1024.0)
    } else {
        format!("{:.0} GB", gb.round().max(1.0))
    }
}

fn format_capacity_bytes(bytes: u64) -> String {
    let n = bytes as f64;
    if n >= 1000.0 * GIB {
        format!("{:.1} TB", n / TIB)
    } else {
        format!("{} GB", (n / GIB).round().max(1.0) as u64)
    }
}

fn drive_totals(d: &DriveInfo) -> (u64, u64) {
    if let Some(ref sp) = d.space
        && sp.total > 0
    {
        return (sp.total, sp.free);
    }
    let total: f64 = d.volumes.iter().map(|v| v.total_gb).sum::<f64>() * GIB;
    let free: f64 = d.volumes.iter().map(|v| v.free_gb).sum::<f64>() * GIB;
    (total.max(0.0) as u64, free.max(0.0) as u64)
}

fn summary_line(drives: Option<&DrivesReply>, saved: u64) -> Option<String> {
    let drives = drives?;
    if drives.drives.is_empty() {
        return None;
    }
    let mut total = 0u64;
    let mut free = 0u64;
    for d in &drives.drives {
        let (t, f) = drive_totals(d);
        total = total.saturating_add(t);
        free = free.saturating_add(f);
    }
    let mut parts = Vec::new();
    if total > 0 {
        parts.push(format!(
            "{} free of {}",
            format_capacity_bytes(free),
            format_capacity_bytes(total)
        ));
    }
    let count = drives.drives.len();
    parts.push(format!(
        "{count} {}",
        if count == 1 { "drive" } else { "drives" }
    ));
    if saved > 0 {
        parts.push(format!("{} saved", format_bytes(saved)));
    }
    Some(parts.join(" · "))
}

fn drive_entry(d: &DriveInfo) -> El {
    let letters: String = d
        .volumes
        .iter()
        .map(|v| {
            if v.letter.ends_with(':') {
                v.letter.clone()
            } else {
                format!("{}:", v.letter)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let name = if d.model.is_empty() {
        d.kind.clone()
    } else {
        short_drive_model(&d.model)
    };
    let title = if letters.is_empty() {
        name
    } else {
        format!("{letters} · {name}")
    };
    let (total, free) = drive_totals(d);
    let share = (total > 0).then(|| (1.0 - (free as f64 / total as f64)).clamp(0.0, 1.0) as f32);
    let verdicts: Vec<_> = d
        .verdicts
        .iter()
        .filter(|v| !v.key.starts_with("bypass:"))
        .collect();
    let is_bad = verdicts.iter().any(|v| v.bad);

    let mut spec_parts: Vec<String> = Vec::new();
    if !d.kind.is_empty() {
        spec_parts.push(d.kind.clone());
    }
    if let Some(ref t) = d.temperature {
        spec_parts.push(format!("{} °C", t.now));
    }
    if let Some(ref link) = d.link {
        spec_parts.push(format!("PCIe {}.0 ×{}", link.pcie_gen, link.width));
    }
    if let Some(ref h) = d.health {
        if let Some(used) = h.life_used {
            spec_parts.push(format!("{}% health", (100 - used).max(0)));
        }
        if let Some(tb) = h.written_tb {
            spec_parts.push(format!("{} TB written", tb.round() as i64));
        }
    }
    if let Some(ref b) = d.build
        && !b.is_empty()
    {
        spec_parts.push(b.clone());
    }
    let specs = spec_parts.join(" · ");

    let breakdown = d.space.as_ref().and_then(|sp| {
        let caches = sp.caches.saturating_add(sp.old_caches);
        let other = sp.other.saturating_add(sp.exo);
        let mut p = Vec::new();
        if sp.games > 0 {
            p.push(format!("Games {}", format_bytes(sp.games)));
        }
        if caches > 0 {
            p.push(format!("Caches {}", format_bytes(caches)));
        }
        if sp.leftovers > 0 {
            p.push(format!("Leftovers {}", format_bytes(sp.leftovers)));
        }
        if other > 0 {
            p.push(format!("Other {}", format_bytes(other)));
        }
        (!p.is_empty()).then(|| p.join(" · "))
    });

    let top_games: String = d
        .games
        .iter()
        .take(3)
        .map(|g| format!("{} {}", g.title, format_bytes(g.bytes)))
        .collect::<Vec<_>>()
        .join(" · ");

    let mut entry = col()
        .key(format!("storage-drive-{}", d.id))
        .w_full()
        .pt(ROW_PAD_Y_OPEN)
        .gap(CONTROL_GAP)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(ROW_GAP)
                .child(
                    text(title)
                        .font(type_row_title())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(status_text(
                    if is_bad {
                        "Check".into()
                    } else {
                        "Healthy".into()
                    },
                    if is_bad { Tone::Bad } else { Tone::Good },
                )),
        );
    if total > 0 {
        let free_words = format_capacity_bytes(free);
        let (value, unit) = free_words
            .rsplit_once(' ')
            .unwrap_or((free_words.as_str(), ""));
        entry = entry.child(
            Metric::new("", value)
                .key(format!("storage-drive-free-{}", d.id))
                .unit(unit)
                .detail(format!("free of {}", format_capacity_bytes(total)))
                .build(),
        );
    }
    if let Some(sh) = share {
        let bar_color = if sh >= 0.95 {
            bad()
        } else if sh >= 0.85 {
            warn()
        } else {
            FG
        };
        entry = entry.child(
            el().key(format!("storage-drive-bar-{}", d.id))
                .w_full()
                .h(PROGRESS_H)
                .radius(PROGRESS_RADIUS)
                .clip_rounded(PROGRESS_RADIUS)
                .role("progressbar")
                .range_value(f64::from(sh), 0.0, 1.0)
                .fill(track_fill())
                .child(
                    el().w_frac(sh)
                        .h_full()
                        .radius(PROGRESS_RADIUS)
                        .fill(bar_color)
                        .motion(MOTION_IN),
                ),
        );
    }
    let lines = [
        (!specs.is_empty()).then_some(specs),
        breakdown,
        (!top_games.is_empty()).then(|| format!("Largest: {top_games}")),
    ];
    for line in lines.into_iter().flatten() {
        entry = entry.child(
            text(line)
                .font(type_detail())
                .color(fg_tertiary())
                .w_full()
                .wrap(),
        );
    }
    if !verdicts.is_empty() {
        let mut vc = col().w_full().gap(CONTROL_GAP);
        for v in verdicts {
            vc = vc.child(
                text(v.text.clone())
                    .font(type_detail())
                    .color(if v.bad { bad() } else { warn() })
                    .w_full()
                    .wrap(),
            );
        }
        if let Some(ref vendor) = d.vendor
            && !vendor.tool.is_empty()
            && !vendor.url.is_empty()
        {
            let url = vendor.url.clone();
            let tool = vendor.tool.clone();
            vc = vc.child(
                row().w_full().child(
                    Btn::quiet(format!("storage-vendor-{}", d.id), format!("Open {tool}"))
                        .on_press(move |s: &mut AppState| s.open_external_url(&url)),
                ),
            );
        }
        entry = entry.child(vc);
    }
    entry.child(
        el().w_full()
            .pt(ROW_PAD_Y_OPEN - CONTROL_GAP)
            .child(divider()),
    )
}
fn compress_game_row(game: &CompressListGame, armed: Option<&str>) -> El {
    let c = &game.compress;
    let working = matches!(c.state.as_str(), "compressing" | "uncompressing") && c.held.is_none();
    let detail = compress_words(c);
    let stopped_err = c
        .message
        .as_deref()
        .filter(|_| !matches!(c.state.as_str(), "refused" | "needsConsent"));

    let mut actions = row().gap(CONTROL_GAP).center_y();
    if working && let Some(pct) = c.percent {
        actions = actions.child(progress_bar(96.0, pct as f32));
    }

    let id = game.id.clone();
    let uncompress_btn = |s_id: String, saved: u64, armed: Option<&str>| -> El {
        let confirm_key = format!("uncompress:{s_id}");
        let is_armed = armed == Some(confirm_key.as_str());
        let label = if is_armed {
            if saved > 0 {
                format!("Use {} again?", format_bytes(saved))
            } else {
                "Put it back?".into()
            }
        } else {
            "Uncompress".into()
        };
        let s_id2 = s_id.clone();
        let ck = confirm_key.clone();
        let btn = if is_armed {
            Btn::primary(format!("comp-uncomp-{s_id}"), label)
        } else {
            Btn::quiet(format!("comp-uncomp-{s_id}"), label)
        };
        btn.on_press(move |s: &mut AppState| {
            if s.pc.armed_confirm.as_deref() == Some(ck.as_str()) {
                s.run_compress_act(&s_id2, "uncompress", None);
            } else {
                s.pc.armed_confirm = Some(ck.clone());
            }
        })
    };

    match c.state.as_str() {
        "compressing" => {
            let id_p = id.clone();
            let id_c = id.clone();
            actions = actions
                .child(
                    Btn::quiet(format!("comp-pause-{id}"), "Pause")
                        .on_press(move |s: &mut AppState| s.run_compress_act(&id_p, "pause", None)),
                )
                .child(
                    Btn::quiet(format!("comp-stop-{id}"), "Stop").on_press(
                        move |s: &mut AppState| s.run_compress_act(&id_c, "cancel", None),
                    ),
                );
        }
        "uncompressing" => {
            let id_c = id.clone();
            actions = actions.child(
                Btn::quiet(format!("comp-stop-{id}"), "Stop")
                    .on_press(move |s: &mut AppState| s.run_compress_act(&id_c, "cancel", None)),
            );
        }
        "queued" => {
            let id_c = id.clone();
            actions = actions.child(
                Btn::quiet(format!("comp-cancel-{id}"), "Cancel")
                    .on_press(move |s: &mut AppState| s.run_compress_act(&id_c, "cancel", None)),
            );
        }
        "paused" => {
            let id_r = id.clone();
            actions =
                actions
                    .child(Btn::quiet(format!("comp-resume-{id}"), "Resume").on_press(
                        move |s: &mut AppState| s.run_compress_act(&id_r, "resume", None),
                    ))
                    .child(uncompress_btn(id, c.saved, armed));
        }
        "compressed" => {
            actions = actions.child(uncompress_btn(id, c.saved, armed));
        }
        "changed" => {
            let id_a = id.clone();
            actions = actions
                .child(
                    Btn::quiet(format!("comp-again-{id}"), "Compress again").on_press(
                        move |s: &mut AppState| s.run_compress_act(&id_a, "compress", None),
                    ),
                )
                .child(uncompress_btn(id, c.saved, armed));
        }
        "needsConsent" => {
            if let Some(ref ac) = c.anti_cheat {
                let confirm_key = format!("allow:{id}");
                let is_armed = armed == Some(confirm_key.as_str());
                let lbl = if is_armed {
                    "Allow? Its programs stay as they are."
                } else {
                    "Allow"
                };
                let ac_c = ac.clone();
                let id_a = id.clone();
                let btn = if is_armed {
                    Btn::primary(format!("comp-allow-{id}"), lbl)
                } else {
                    Btn::quiet(format!("comp-allow-{id}"), lbl)
                };
                actions = actions.child(btn.on_press(move |s: &mut AppState| {
                    if s.pc.armed_confirm.as_deref() == Some(confirm_key.as_str()) {
                        s.run_compress_act(&id_a, "allow", Some(ac_c.clone()));
                    } else {
                        s.pc.armed_confirm = Some(confirm_key.clone());
                    }
                }));
            }
        }
        _ => {
            let confirm_key = format!("compress:{id}");
            let is_armed = armed == Some(confirm_key.as_str());
            let lbl = if is_armed {
                match c.size {
                    Some(sz) if sz > 0 => format!("Compress {}?", format_bytes(sz)),
                    _ => "Compress it?".into(),
                }
            } else {
                "Compress".into()
            };
            let id_a = id.clone();
            let btn = if is_armed {
                Btn::primary(format!("comp-go-{id}"), lbl)
            } else {
                Btn::quiet(format!("comp-go-{id}"), lbl)
            };
            actions = actions.child(btn.on_press(move |s: &mut AppState| {
                if s.pc.armed_confirm.as_deref() == Some(confirm_key.as_str()) {
                    s.run_compress_act(&id_a, "compress", None);
                } else {
                    s.pc.armed_confirm = Some(confirm_key.clone());
                }
            }));
        }
    }

    ListRow::new(game.title.clone())
        .open()
        .detail(Some(detail))
        .error(stopped_err)
        .control(actions)
        .build()
}

pub(crate) fn exo_ai_storage_view(s: &AppState) -> El {
    let drives_reply = s.pc.drives.as_ref();
    let drives = drives_reply.map(|d| d.drives.as_slice()).unwrap_or(&[]);
    let fixes = drives_reply.map(|d| d.fixes.as_slice()).unwrap_or(&[]);
    let compress = s.pc.compress_list.as_ref();
    let saved = compress
        .map(|c| c.saved)
        .unwrap_or(s.pc.compress_saved_bytes);
    let sub = summary_line(drives_reply, saved);
    let armed = s.pc.armed_confirm.as_deref();

    let mut drives_panel = col()
        .key("storage-drives-panel")
        .min_w(0.0)
        .child(section_head("Drives", None));

    if drives.is_empty() {
        drives_panel = drives_panel.child(row_note("Reading drives…", fg_secondary()));
    } else {
        for d in drives {
            drives_panel = drives_panel.child(drive_entry(d));
        }
    }

    if !fixes.is_empty() {
        let fix_rows: Vec<El> = fixes
            .iter()
            .map(|fix| {
                let key_s = fix.key.clone();
                let busy = s.pc.drive_fix_busy.as_deref() == Some(fix.key.as_str());
                let ctrl = if fix.applied {
                    status_text(
                        if fix.restart {
                            "After restart".into()
                        } else {
                            "Optimal".into()
                        },
                        Tone::Good,
                    )
                } else {
                    Btn::quiet(
                        format!("storage-fix-{}", fix.key),
                        if busy { "Applying…" } else { "Apply" },
                    )
                    .busy(busy)
                    .on_press(move |s: &mut AppState| s.apply_drive_fix(&key_s))
                };
                ListRow::new(fix.label.clone())
                    .open()
                    .detail((!fix.detail.is_empty()).then(|| fix.detail.clone()))
                    .control(ctrl)
                    .build()
            })
            .collect();
        drives_panel = drives_panel.child(
            col()
                .w_full()
                .pt(SECTION_GAP)
                .child(section_head("Drive settings", None))
                .children(fix_rows),
        );
    }

    let mut compress_panel = col()
        .key("storage-compress-panel")
        .min_w(0.0)
        .child(section_head("Compress games", None));

    if let Some(list) = compress {
        let eligible_count = list.games.iter().filter(|g| g.eligible).count();
        let all_armed = armed == Some("compress-all");
        let mut saved_right = row().gap(CONTROL_GAP).center_y().child(status_text(
            format_bytes(list.saved),
            if list.saved > 0 {
                Tone::Good
            } else {
                Tone::Neutral
            },
        ));
        if list.potential > 0 {
            let lbl = if all_armed {
                format!(
                    "Compress {eligible_count} game{}?",
                    if eligible_count == 1 { "" } else { "s" }
                )
            } else {
                "Compress all".into()
            };
            let btn = if all_armed {
                Btn::primary("storage-compress-all", lbl)
            } else {
                Btn::quiet("storage-compress-all", lbl)
            };
            saved_right = saved_right.child(btn.on_press(|s: &mut AppState| {
                if s.pc.armed_confirm.as_deref() == Some("compress-all") {
                    s.run_compress_all();
                } else {
                    s.pc.armed_confirm = Some("compress-all".into());
                }
            }));
        }

        let while_idle = list.settings.while_idle;
        let after_updates = list.settings.after_updates;

        let mut compress_rows = vec![
            ListRow::new("Saved")
                .open()
                .detail(
                    (list.potential > 0)
                        .then(|| format!("{} more to save", format_bytes(list.potential))),
                )
                .error(s.pc.compress_error.clone())
                .control(saved_right)
                .build(),
            ListRow::new("Compress while idle")
                .open()
                .control(
                    Switch::new("compress-idle", "Compress while idle", while_idle).on_press(
                        move |s: &mut AppState| {
                            s.set_compress_settings(Some(!while_idle), None);
                        },
                    ),
                )
                .build(),
            ListRow::new("Compress again after updates")
                .open()
                .control(
                    Switch::new(
                        "compress-again",
                        "Compress again after updates",
                        after_updates,
                    )
                    .on_press(move |s: &mut AppState| {
                        s.set_compress_settings(None, Some(!after_updates));
                    }),
                )
                .build(),
        ];

        for game in list.games.iter().filter(|g| g.compress.state != "refused") {
            compress_rows.push(compress_game_row(game, armed));
        }

        compress_panel = compress_panel.children(compress_rows);
    } else {
        compress_panel = compress_panel.child(row_note("Reading your games…", fg_secondary()));
    }

    let mut frame = page_frame("Storage")
        .key("storage-room")
        .leading(
            row().child(back_pill("storage-back", "Exo AI", |s: &mut AppState| {
                s.pc.exo_ai_storage_open = false;
                s.pc.armed_confirm = None;
            })),
        )
        .action(
            Btn::quiet(
                "storage-scan",
                if s.pc.storage_scanning {
                    "Scanning…"
                } else {
                    "Scan space"
                },
            )
            .icon(icon_refresh(14.0, FG))
            .aria_label(if s.pc.storage_scanning {
                "Scanning…, storage"
            } else {
                "Scan space, storage"
            })
            .busy(s.pc.storage_scanning)
            .on_press(|s: &mut AppState| s.scan_storage_space()),
        )
        .child(columns(drives_panel, compress_panel));

    if let Some(line) = sub {
        frame = frame.status(
            text(line)
                .font(type_detail())
                .color(fg_secondary())
                .truncate(),
        );
    }

    frame.build().on_key(|s: &mut AppState, ev, _| {
        if ev.key == Key::Escape {
            if s.pc.armed_confirm.is_some() {
                s.pc.armed_confirm = None;
            } else {
                s.pc.exo_ai_storage_open = false;
            }
            true
        } else {
            false
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::shell;
    use crate::state::{AppState, Room};
    use exo_rpc::{
        DriveFix, DriveHealth, DriveInfo, DriveSpaceBreakdown, DriveTemp, DriveVolume, DrivesReply,
    };
    use rune::{Env, Runtime};

    fn storage_state() -> AppState {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::ExoAi);
        s.pc.exo_ai_storage_open = true;
        s.pc.drives = Some(DrivesReply {
            ok: true,
            message: None,
            drives: vec![DriveInfo {
                id: "disk0".into(),
                model: "Samsung SSD 990 PRO 2TB".into(),
                kind: "NVMe SSD".into(),
                temperature: Some(DriveTemp {
                    now: 41,
                    warn: None,
                }),
                health: Some(DriveHealth {
                    life_used: Some(3),
                    ..Default::default()
                }),
                volumes: vec![DriveVolume {
                    letter: "C".into(),
                    total_gb: 1863.0,
                    free_gb: 620.0,
                }],
                space: Some(DriveSpaceBreakdown {
                    total: 2_000_000_000_000,
                    free: 660_000_000_000,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            fixes: vec![DriveFix {
                key: "trim".into(),
                label: "Automatic TRIM".into(),
                detail: "Keeps SSD write speeds steady".into(),
                applied: false,
                restart: false,
            }],
        });
        s
    }

    #[test]
    fn storage_drive_bar_scales_with_viewport_and_fits_inside_card() {
        let mut wide = Runtime::new(
            storage_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        wide.frame(0.0);
        wide.settle_all();
        wide.frame(1.0 / 60.0);
        let (wide_panel, _) = wide
            .presented("storage-drives-panel")
            .expect("wide drives panel");

        let mut narrow = Runtime::new(
            storage_state(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        narrow.frame(0.0);
        narrow.settle_all();
        narrow.frame(1.0 / 60.0);
        let (narrow_panel, _) = narrow
            .presented("storage-drives-panel")
            .expect("narrow drives panel");

        assert!(
            narrow_panel[2] < wide_panel[2],
            "drives panel should flex narrower at 1280x800 ({narrow_panel:?}) than 1920x1080 ({wide_panel:?})"
        );
        assert!(
            narrow_panel[0] + narrow_panel[2] <= 1280.0,
            "drives panel must stay inside 1280px viewport: {narrow_panel:?}"
        );
    }

    #[test]
    fn storage_back_is_the_kit_back_pill_centred_on_the_title() {
        let mut rt = Runtime::new(
            storage_state(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (back, _) = rt.presented("storage-back").expect("back pill");
        let elements = rt.elements();
        let title = elements
            .iter()
            .find(|e| e.text.as_deref() == Some("Storage"))
            .expect("title")
            .rect;
        assert_eq!(back[3], exo_kit::NAV_PILL_H);
        assert!(back[0] + back[2] < title[0], "{back:?} {title:?}");
        assert!(
            (back[1] + back[3] * 0.5 - title[1] - title[3] * 0.5).abs() < 1.0,
            "{back:?} {title:?}"
        );
        let pill = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("storage-back"))
            .expect("pill");
        assert_eq!(pill.label.as_deref(), Some("Exo AI"));

        rt.pointer_down(back[0] + back[2] * 0.5, back[1] + back[3] * 0.5);
        rt.pointer_up(back[0] + back[2] * 0.5, back[1] + back[3] * 0.5);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.pc.exo_ai_storage_open);
    }

    #[test]
    fn storage_disabled_fix_button_ignores_click() {
        let mut s = storage_state();
        s.pc.drive_fix_busy = Some("trim".into());
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (rect, _) = rt
            .presented("storage-fix-trim")
            .expect("storage fix button");
        let cx = rect[0] + rect[2] * 0.5;
        let cy = rect[1] + rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.pc.drive_fix_busy.as_deref(), Some("trim"));
        assert!(rt.state.notice.is_none());
    }
}
