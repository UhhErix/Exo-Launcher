use super::*;

impl AppState {
    pub fn music_toggle_panel(&mut self, panel: MusicPanel) {
        self.media.music_menu = None;
        if self.media.music_panel == Some(panel) {
            self.media.music_panel = None;
            return;
        }
        self.music_open_panel(panel);
    }

    pub fn music_open_panel(&mut self, panel: MusicPanel) {
        self.media.music_menu = None;
        self.media.music_panel = Some(panel);
        match panel {
            MusicPanel::Queue => {
                self.load_music_queue();
            }
            MusicPanel::NowPlaying => {
                let uri = self.media.music_track_uri.clone();
                if !uri.is_empty() {
                    self.refresh_visible_lyrics();
                    if self.media.music_now_tab == NowPlayingTab::Related
                        && self.media.music_service.has_related()
                    {
                        self.load_music_related(&uri);
                    }
                }
            }
            MusicPanel::Devices => {
                self.load_music_devices();
            }
            MusicPanel::Sound => {
                self.load_music_sound();
            }
        }
    }

    pub fn load_music_queue(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        self.media.music_queue_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            let session = self.media.music_session;
            self.media.music_queue_revision = self.media.music_queue_revision.wrapping_add(1);
            let revision = self.media.music_queue_revision;
            let h1 = handle.clone();
            rpc.call::<_, PlayerViewReply>(view_method, &json!({ "view": "queue" }), move |res| {
                h1.update(move |s, _| {
                    if s.media.music_session != session
                        || s.media.music_queue_revision != revision
                        || s.media.music_service != service
                    {
                        return;
                    }
                    match res {
                        Ok(reply) if reply.ok => {
                            s.media.music_queue_data = reply.data;
                            s.media.music_queue_error = None;
                        }
                        Ok(reply) => {
                            s.media.music_queue_error = Some(non_empty_msg(reply.message, || {
                                format!(
                                    "{} couldn’t load the queue. Close and reopen it to try again.",
                                    service.label()
                                )
                            }));
                        }
                        Err(e) => {
                            eprintln!("music queue load failed: {e}");
                            s.media.music_queue_error = Some(format!(
                                "{} couldn’t load the queue. Close and reopen it to try again.",
                                service.label()
                            ));
                        }
                    }
                });
            });
            if service.has_history() {
                let h2 = handle;
                rpc.call::<_, PlayerViewReply>(
                    view_method,
                    &json!({ "view": "history" }),
                    move |res| {
                        if let Ok(reply) = res
                            && reply.ok
                            && let Some(data) = reply.data
                        {
                            h2.update(move |s, _| {
                                if s.media.music_session == session
                                    && s.media.music_queue_revision == revision
                                    && s.media.music_service == service
                                {
                                    s.media.music_queue_history = data.tracks;
                                }
                            });
                        }
                    },
                );
            }
        }
    }

    pub fn music_queue_edit(&mut self, action: &str, body: Value) {
        if self.status == HostStatus::Standalone {
            return;
        }
        self.media.music_queue_failed = false;
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        let params = encode_act_params(service, action, body);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerActReply>(act_method, &params, move |res| {
                handle.update(move |s, _| {
                    if s.media.music_service != service {
                        return;
                    }
                    let ok = res.ok().is_some_and(|r| r.ok);
                    s.media.music_queue_failed = !ok;
                    s.load_music_queue();
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (act_method, params);
    }

    pub(crate) fn apple_lyrics_allowed(&self) -> bool {
        self.pc
            .web_preferences
            .as_ref()
            .is_none_or(|prefs| prefs.apple_lyrics != "block")
    }

    pub(crate) fn music_lyrics_visible(&self) -> bool {
        self.room == Room::Music
            && if self.media.music_immersion {
                self.media.music_immersion_drawer != Some(MusicPanel::Queue)
            } else {
                self.media.music_panel == Some(MusicPanel::NowPlaying)
                    && (self.media.music_now_tab == NowPlayingTab::Lyrics
                        || !self.media.music_service.has_related())
            }
    }

    pub(crate) fn invalidate_lyrics(&mut self) {
        self.media.music_lyrics_revision = self.media.music_lyrics_revision.wrapping_add(1);
        self.media.music_lyrics_uri.clear();
        self.media.music_lyrics_lines.clear();
        self.media.music_lyrics_synced = false;
        self.media.music_lyrics_loading = false;
        self.media.music_lyrics_error = None;
        self.media.music_lyrics_active_idx = None;
        self.media.music_lyrics_scrolled_idx = None;
    }

    pub(crate) fn refresh_visible_lyrics(&mut self) {
        if self.music_lyrics_visible() {
            let uri = self.media.music_track_uri.clone();
            self.load_music_lyrics(&uri);
        }
    }

    pub fn load_music_lyrics(&mut self, uri: &str) {
        if self.status == HostStatus::Standalone || uri.is_empty() {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        if self.media.music_lyrics_uri == uri && self.media.music_lyrics_error.is_none() {
            return;
        }
        self.invalidate_lyrics();
        self.media.music_lyrics_uri = uri.to_string();
        #[cfg(windows)]
        {
            let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) else {
                self.media.music_lyrics_error = Some("Reconnect to Exo to load lyrics.".into());
                return;
            };
            self.media.music_lyrics_loading = true;
            let revision = self.media.music_lyrics_revision;
            let generation = self.rpc_generation;
            let mut params = json!({ "view": "lyrics", "uri": uri });
            if service == MusicService::Apple && self.apple_lyrics_allowed() {
                params["query"] = json!("lrclib");
            }
            rpc.call::<_, PlayerViewReply>(view_method, &params, move |res| {
                handle.update(move |s, _| {
                    if s.rpc_generation != generation
                        || s.media.music_service != service
                        || s.media.music_lyrics_revision != revision
                    {
                        return;
                    }
                    s.media.music_lyrics_loading = false;
                    match res {
                        Ok(reply) if reply.ok => {
                            if let Some(data) = reply.data {
                                let synced = data.synced.unwrap_or(false);
                                s.media.music_lyrics_lines =
                                    sanitize_lyrics_lines(data.lines, synced);
                                s.media.music_lyrics_synced = synced;
                            }
                        }
                        Ok(reply) => {
                            s.media.music_lyrics_error = Some(non_empty_msg(reply.message, || {
                                "Couldn’t load lyrics. Try again.".into()
                            }));
                        }
                        Err(e) => {
                            eprintln!("music lyrics load failed: {e}");
                            s.media.music_lyrics_error =
                                Some("Couldn’t load lyrics. Try again.".into());
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = view_method;
    }

    pub fn load_music_related(&mut self, uri: &str) {
        if self.status == HostStatus::Standalone || uri.is_empty() {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        self.media.music_related_uri = uri.to_string();
        self.media.music_related_loading = true;
        self.media.music_related_error = None;
        let target_uri = uri.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": "related", "uri": target_uri }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service
                            || s.media.music_related_uri != target_uri
                        {
                            return;
                        }
                        s.media.music_related_loading = false;
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(data) = reply.data {
                                    s.media.music_related_sections = data
                                        .sections
                                        .into_iter()
                                        .filter(|sec| !sec.items.is_empty())
                                        .collect();
                                }
                            }
                            Ok(reply) => {
                                s.media.music_related_error =
                                    Some(non_empty_msg(reply.message, || {
                                        "Couldn’t load related music. Try again.".into()
                                    }));
                            }
                            Err(e) => {
                                eprintln!("music related load failed: {e}");
                                s.media.music_related_error =
                                    Some("Couldn’t load related music. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (view_method, target_uri);
    }
}
