use super::*;

fn section_card_fingerprints(sections: &[PlayerSection]) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for sec in sections {
        for c in &sec.items {
            let uri = c.uri.trim();
            let fp = if !uri.is_empty() {
                uri.to_ascii_lowercase()
            } else {
                let title = c.title.trim().to_ascii_lowercase();
                if title.is_empty() {
                    continue;
                }
                let sub = c.subtitle.trim().to_ascii_lowercase();
                format!("{title}|{sub}")
            };
            out.insert(fp);
        }
    }
    out
}

pub fn music_sections_duplicate(a: &[PlayerSection], b: &[PlayerSection]) -> bool {
    let set_a = section_card_fingerprints(a);
    let set_b = section_card_fingerprints(b);
    if set_a.len() < DUPLICATE_MIN_CARDS || set_b.len() < DUPLICATE_MIN_CARDS {
        return false;
    }
    let overlap = set_b.iter().filter(|fp| set_a.contains(*fp)).count();
    overlap * 100 >= set_a.len().max(set_b.len()) * DUPLICATE_OVERLAP_PCT
}

impl AppState {
    /// Records the cards and (when the host sends it) the duplicate verdict for an editorial
    /// tab. Never moves the user: a tab that turns out to repeat Home simply stops being
    /// offered once they leave it, so an answer that lands mid-visit cannot yank them away.
    pub fn record_music_editorial_sections(
        &mut self,
        which: &str,
        sections: Vec<PlayerSection>,
        has_tracks: bool,
        duplicate: Option<bool>,
    ) {
        if which == "radio" {
            self.media.music_radio_sections = Some(sections);
            self.media.music_radio_has_tracks = has_tracks;
            self.media.music_radio_duplicate = duplicate;
        } else {
            self.media.music_browse_sections = Some(sections);
            self.media.music_browse_has_tracks = has_tracks;
            self.media.music_browse_duplicate = duplicate;
        }
    }

    #[cfg(windows)]
    fn probe_music_editorial_tabs(&mut self) {
        if cfg!(test) || self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        let Some(rpc) = self.rpc.clone() else {
            return;
        };
        let Some(handle) = self.music_handle() else {
            return;
        };
        if !self.media.music_browse_probe_sent && self.media.music_browse_sections.is_none() {
            self.media.music_browse_probe_sent = true;
            let h = handle.clone();
            rpc.call::<_, PlayerViewReply>(view_method, &json!({ "view": "browse" }), move |res| {
                if let Ok(reply) = res
                    && reply.ok
                    && let Some(data) = reply.data
                {
                    let has_tracks = !data.tracks.is_empty();
                    h.update(move |s, _| {
                        if s.media.music_service == service {
                            s.record_music_editorial_sections(
                                "browse",
                                data.sections,
                                has_tracks,
                                data.duplicate,
                            );
                        }
                    });
                }
            });
        }
        if service == MusicService::Apple
            && !self.media.music_radio_probe_sent
            && self.media.music_radio_sections.is_none()
        {
            self.media.music_radio_probe_sent = true;
            rpc.call::<_, PlayerViewReply>(view_method, &json!({ "view": "radio" }), move |res| {
                if let Ok(reply) = res
                    && reply.ok
                    && let Some(data) = reply.data
                {
                    let has_tracks = !data.tracks.is_empty();
                    handle.update(move |s, _| {
                        if s.media.music_service == service {
                            s.record_music_editorial_sections(
                                "radio",
                                data.sections,
                                has_tracks,
                                data.duplicate,
                            );
                        }
                    });
                }
            });
        }
    }

    pub fn apply_music_home_sections(&mut self, sections: Vec<PlayerSection>, explicit: bool) {
        if explicit
            || self.media.music_home_cached
            || self.media.music_home_sections.is_empty()
            || !self.media.music_home_frozen
        {
            self.media.music_home_sections = sections;
            self.media.music_home_pending = None;
            self.media.music_home_cached = false;
            if !self.media.music_home_sections.is_empty() {
                self.media.music_home_frozen = true;
            }
        } else {
            for cur in &mut self.media.music_home_sections {
                if cur.items.is_empty()
                    && let Some(inc) = sections
                        .iter()
                        .find(|s| s.title == cur.title && !s.items.is_empty())
                {
                    cur.items = inc.items.clone();
                }
            }
            if !sections.is_empty() {
                self.media.music_home_pending = Some(sections);
            }
        }
        self.media.music_home_loading = false;
        self.media.music_home_error = None;
        self.keep_music_home();
        #[cfg(windows)]
        if !self.media.music_home_sections.is_empty() {
            self.probe_music_editorial_tabs();
        }
    }

    /// Shows Home and Recent as kept from the last visit, while the live ones load.
    pub(super) fn show_kept_music_home(&mut self) {
        let Some(kept) = crate::music_home_cache::load(self.media.music_service.id()) else {
            return;
        };
        self.media.music_home_sections = kept.sections;
        self.media.music_home_cached = true;
        self.media.music_home_has_library = self.media.music_home_has_library.or(kept.has_library);
        if self.media.music_recent.is_empty() && !kept.recent.is_empty() {
            self.media.music_recent = kept.recent;
            self.media.music_recent_cached = true;
        }
    }

    /// Keeps the newest live Home (and Recent) for the next visit.
    pub(super) fn keep_music_home(&self) {
        let media = &self.media;
        let sections = media
            .music_home_pending
            .as_deref()
            .unwrap_or(&media.music_home_sections);
        if sections.is_empty() || (media.music_home_cached && media.music_home_pending.is_none()) {
            return;
        }
        let recent = media
            .music_recent_pending
            .as_deref()
            .unwrap_or(&media.music_recent);
        crate::music_home_cache::save(
            media.music_service.id(),
            sections,
            recent,
            media.music_home_has_library,
        );
    }

    pub fn fail_music_home_load(&mut self, message: Option<String>) {
        self.media.music_home_loading = false;
        if self.media.music_home_sections.is_empty() {
            let msg = message.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| {
                format!("Couldn’t load {} Home.", self.media.music_service.label())
            });
            self.media.music_home_error = Some(msg);
        }
    }

    pub fn apply_music_recent(&mut self, items: Vec<PlayerCard>, explicit: bool) {
        if !items.is_empty() && !self.media.music_home_sections.is_empty() {
            self.media.music_home_error = None;
        }
        if explicit
            || self.media.music_recent_cached
            || self.media.music_recent.is_empty()
            || !self.media.music_home_frozen
        {
            self.media.music_recent = items;
            self.media.music_recent_pending = None;
            self.media.music_recent_cached = false;
        } else if !items.is_empty() {
            self.media.music_recent_pending = Some(items);
        }
        self.keep_music_home();
    }

    pub fn load_music_views(&mut self) {
        self.load_music_views_attempt(self.media.music_start_gen, 0, false);
    }

    pub fn refresh_music_home(&mut self) {
        self.media.music_home_frozen = false;
        self.media.music_home_error = None;
        if self.media.music_home_sections.is_empty() {
            self.media.music_home_loading = true;
            self.media.music_home_loading_since_s = self.media.music_clock_s;
        }
        if self.media.music_room_state != MusicRoomState::Running {
            self.load_music_room();
            return;
        }
        self.load_music_views_attempt(self.media.music_start_gen, 0, true);
    }

    fn load_music_views_attempt(&mut self, generation: u64, retry: u32, explicit: bool) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            self.media.music_home_loading = false;
            return;
        };
        let has_recent = service.has_recent();
        if self.media.music_home_sections.is_empty() {
            self.media.music_home_loading = true;
            if retry == 0 {
                self.media.music_home_loading_since_s = self.media.music_clock_s;
            }
            self.media.music_home_error = None;
        }
        self.load_music_library();
        self.load_music_player_state();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            let h_home = handle.clone();
            rpc.call::<_, PlayerViewReply>(view_method, &json!({ "view": "home" }), move |res| {
                let (sections, duplicate, failed, err_msg) = match res {
                    Ok(reply) if reply.ok => {
                        let duplicate = reply
                            .data
                            .as_ref()
                            .is_some_and(|d| d.duplicate == Some(true));
                        let sections = reply
                            .data
                            .map(|data| data.sections)
                            .filter(|sections| !sections.is_empty());
                        (sections, duplicate, false, None)
                    }
                    Ok(reply) => (None, false, true, reply.message),
                    Err(_) => (None, false, true, None),
                };
                h_home.update(move |s, _| {
                    if s.media.music_start_gen != generation || s.media.music_service != service {
                        return;
                    }
                    if let Some(sections) = sections {
                        if !duplicate {
                            s.media.music_browse_duplicate = None;
                            s.media.music_radio_duplicate = None;
                        }
                        s.apply_music_home_sections(sections, explicit);
                        return;
                    }
                    if retry < 2
                        && s.room == Room::Music
                        && s.media.music_room_state == MusicRoomState::Running
                        && (s.media.music_home_sections.is_empty() || s.media.music_home_cached)
                        && let Some(retry_handle) = s.music_handle()
                    {
                        let next_retry = retry + 1;
                        let _ = std::thread::Builder::new()
                            .name("exo-music-home-retry".into())
                            .spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(
                                    MUSIC_HOME_RETRY_MS,
                                ));
                                retry_handle.update(move |s, _| {
                                    if s.room == Room::Music
                                        && s.media.music_start_gen == generation
                                        && s.media.music_service == service
                                        && s.media.music_room_state == MusicRoomState::Running
                                        && (s.media.music_home_sections.is_empty()
                                            || s.media.music_home_cached)
                                    {
                                        s.load_music_views_attempt(
                                            generation, next_retry, explicit,
                                        );
                                    }
                                });
                            });
                        return;
                    }
                    if failed
                        || (!s.media.music_recent.is_empty()
                            && s.media.music_home_sections.is_empty())
                    {
                        s.fail_music_home_load(err_msg);
                    } else {
                        s.media.music_home_loading = false;
                        s.media.music_home_error = None;
                    }
                });
            });
            if has_recent {
                let h_rec = handle.clone();
                rpc.call::<_, PlayerViewReply>(
                    view_method,
                    &json!({ "view": "recent" }),
                    move |res| {
                        if let Ok(reply) = res
                            && reply.ok
                            && let Some(data) = reply.data
                        {
                            h_rec.update(move |s, _| {
                                if s.media.music_service != service {
                                    return;
                                }
                                s.apply_music_recent(data.items, explicit);
                            });
                        }
                    },
                );
            }
        }
        #[cfg(not(windows))]
        let _ = (generation, retry, explicit, has_recent);
    }
}
