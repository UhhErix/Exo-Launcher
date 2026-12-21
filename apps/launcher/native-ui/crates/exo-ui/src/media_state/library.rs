use super::*;

impl AppState {
    pub fn load_music_library(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        let folder_uri = self.media.music_folder_stack.last().map(|f| f.uri.clone());
        let filter = self.media.music_library_filter.clone();
        let sort = self.media.music_library_sort.clone();
        let query = format!("{filter}|{sort}");
        let mut params = json!({ "view": "library", "query": query });
        if let Some(ref u) = folder_uri {
            params["uri"] = json!(u);
        }
        let unfiltered = filter.is_empty() && folder_uri.is_none();
        let home_library = unfiltered
            || (service == MusicService::Apple && filter == "playlists" && folder_uri.is_none());
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            let inflight_key = params.to_string();
            if self.media.music_library_inflight.as_deref() == Some(inflight_key.as_str()) {
                return;
            }
            self.media.music_library_inflight = Some(inflight_key.clone());
            let session = self.media.music_session;
            self.media.music_library_revision = self.media.music_library_revision.wrapping_add(1);
            let revision = self.media.music_library_revision;
            rpc.call::<_, PlayerViewReply>(view_method, &params, move |res| {
                handle.update(move |s, _| {
                    if s.media.music_session != session
                        || s.media.music_library_revision != revision
                        || s.media.music_service != service
                    {
                        return;
                    }
                    s.media.music_library_inflight = None;
                    match res {
                        Ok(reply) if reply.ok => {
                            if let Some(data) = reply.data {
                                s.media.music_library = data.items;
                                s.media.music_library_loaded = true;
                                if home_library {
                                    let has_items = !s.media.music_library.is_empty();
                                    if s.media.music_home_has_library != Some(has_items) {
                                        s.media.music_home_has_library = Some(has_items);
                                        if s.media.music_home_cached {
                                            crate::music_home_cache::update_library(
                                                service.id(),
                                                has_items,
                                            );
                                        } else {
                                            s.keep_music_home();
                                        }
                                    }
                                }
                                s.media.music_library_loaded_query = Some(inflight_key.clone());
                                s.media.music_library_error = None;
                                if unfiltered && !data.filters.is_empty() {
                                    s.media.music_library_top_filters = data.filters.clone();
                                }
                                if !data.filters.is_empty() {
                                    s.media.music_library_filters = data.filters;
                                }
                                if !data.sorts.is_empty() {
                                    s.media.music_library_sorts = data.sorts;
                                }
                                if let Some(f) = data.filter
                                    && s.media.music_library_filter.is_empty()
                                {
                                    s.media.music_library_filter = f;
                                }
                                if let Some(so) = data.sort
                                    && s.media.music_library_sort.is_empty()
                                {
                                    s.media.music_library_sort = so;
                                }
                                s.media.music_folder_ref = data.folder;
                            }
                        }
                        Ok(reply) => {
                            s.apply_music_library_failure(service, &inflight_key, reply.message);
                        }
                        Err(e) => {
                            eprintln!("music library load failed: {e}");
                            s.apply_music_library_failure(service, &inflight_key, None);
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (params, unfiltered, home_library);
    }

    pub fn apply_music_library_failure(
        &mut self,
        service: MusicService,
        query_key: &str,
        message: Option<String>,
    ) {
        if !self.media.music_library.is_empty()
            && self.media.music_library_loaded_query.as_deref() == Some(query_key)
        {
            return;
        }
        let cleaned = message.filter(|m| {
            let t = m.trim();
            !t.is_empty() && !t.to_ascii_lowercase().contains("could not load this page")
        });
        self.media.music_library_error = Some(non_empty_msg(cleaned, || {
            format!("{} couldn’t load your library. Try again.", service.label())
        }));
    }

    pub fn load_music_player_state(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            if self.media.music_player_inflight {
                return;
            }
            self.media.music_player_inflight = true;
            let session = self.media.music_session;
            rpc.call::<_, PlayerStateReply>(
                view_method,
                &json!({ "view": "player" }),
                move |res| {
                    handle.update_if(move |s, _| {
                        if session != s.media.music_session {
                            return false;
                        }
                        s.media.music_player_inflight = false;
                        let Ok(reply) = res else {
                            return false;
                        };
                        if !reply.ok {
                            return false;
                        }
                        let Some(data) = reply.data else {
                            return false;
                        };
                        if s.media.music_service != service {
                            return false;
                        }
                        let prev_uri = s.media.music_track_uri.clone();
                        s.media.apply_player_state_data(&data);
                        if s.media.music_track_uri != prev_uri {
                            s.invalidate_lyrics();
                        }
                        if s.media.music_track_uri != prev_uri
                            && !s.media.music_track_uri.is_empty()
                            && (s.media.music_immersion
                                || s.media.music_panel == Some(MusicPanel::NowPlaying))
                        {
                            let uri = s.media.music_track_uri.clone();
                            s.refresh_visible_lyrics();
                            if s.media.music_now_tab == NowPlayingTab::Related
                                && s.media.music_service.has_related()
                            {
                                s.load_music_related(&uri);
                            }
                        }
                        true
                    });
                },
            );
        }
    }

    pub fn load_music_user_playlists(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        if !self.media.music_user_playlists.is_empty()
            && self.media.music_user_playlists_rev == self.media.music_revision
        {
            return;
        }
        let service = self.media.music_service;
        let rev = self.media.music_revision;
        let Some(view_method) = service.view_method() else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": "playlists" }),
                move |res| {
                    if let Ok(reply) = res
                        && reply.ok
                        && let Some(data) = reply.data
                    {
                        handle.update(move |s, _| {
                            if s.media.music_service == service {
                                s.media.music_user_playlists = data.items;
                                s.media.music_user_playlists_rev = rev;
                            }
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = rev;
    }

    pub fn music_bump_revision(&mut self) {
        self.media.music_revision = self.media.music_revision.wrapping_add(1);
        self.load_music_library();
        self.load_music_player_state();
        if !matches!(
            self.media.music_nav,
            MusicNav::Home | MusicNav::Library | MusicNav::Songs
        ) {
            self.load_music_current_nav();
        }
    }

    pub fn music_set_library_filter(&mut self, filter_id: String) {
        self.media.music_folder_stack.clear();
        self.media.music_folder_ref = None;
        self.media.music_library_filter = filter_id;
        self.media.music_library_sort.clear();
        self.media.music_menu = None;
        self.load_music_library();
    }

    pub fn music_set_library_sort(&mut self, sort_id: String) {
        self.media.music_library_sort = sort_id;
        self.media.music_menu = None;
        self.load_music_library();
    }

    pub fn music_open_folder(&mut self, card: PlayerCard) {
        self.media.music_folder_stack.push(card);
        self.media.music_folder_naming = None;
        self.load_music_library();
    }

    pub fn music_folder_back(&mut self) {
        if self.media.music_folder_stack.pop().is_some() {
            self.media.music_folder_naming = None;
            self.load_music_library();
        }
    }

    pub fn music_show_library(&mut self, filter: Option<String>) {
        if let Some(filter) = filter
            && (filter != self.media.music_library_filter
                || !self.media.music_folder_stack.is_empty())
        {
            self.media.music_folder_stack.clear();
            self.media.music_folder_ref = None;
            self.media.music_folder_naming = None;
            self.media.music_library_filter = filter;
            self.media.music_library_sort.clear();
        }
        self.music_reset_nav(MusicNav::Library);
    }

    pub fn music_start_create_folder(&mut self) {
        if self.media.music_nav != MusicNav::Library {
            self.music_open_nav(MusicNav::Library);
        }
        self.media.music_menu = None;
        self.media.music_folder_naming = Some("new".into());
        self.media.music_folder_name_edit = TextEdit::new("New folder");
    }

    pub fn music_start_rename_folder(&mut self, uri: String, current_name: String) {
        self.media.music_menu = None;
        self.media.music_folder_naming = Some(uri);
        self.media.music_folder_name_edit = TextEdit::new(&current_name);
    }

    pub fn music_commit_folder_name(&mut self) {
        let Some(target) = self.media.music_folder_naming.take() else {
            return;
        };
        let name = self.media.music_folder_name_edit.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        if target == "new" {
            let folder = self.media.music_folder_stack.last().map(|f| f.uri.clone());
            let mut body = json!({ "name": name });
            if let Some(ctx) = folder {
                body["context"] = json!(ctx);
            }
            self.music_run_library_action("createFolder", body);
        } else {
            self.music_run_library_action("renameFolder", json!({ "uri": target, "name": name }));
        }
    }

    pub fn music_run_library_action(&mut self, action: &str, body: Value) {
        self.media.music_library_failed = None;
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
                    match res {
                        Ok(r) if r.ok => s.music_bump_revision(),
                        other => {
                            let msg = other.ok().and_then(|r| r.message);
                            s.media.music_library_failed = Some(non_empty_msg(msg, || {
                                format!(
                                    "{} couldn’t update your library. Try again.",
                                    service.label()
                                )
                            }));
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (act_method, params);
    }
}
