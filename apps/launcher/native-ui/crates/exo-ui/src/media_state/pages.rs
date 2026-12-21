use super::*;

pub fn page_for_card(card: &PlayerCard) -> Option<MusicNav> {
    match card.kind.as_str() {
        "collection" => Some(MusicNav::Collection {
            uri: card.uri.clone(),
            kind: "collection".into(),
            title: card.title.clone(),
            edit: false,
        }),
        "playlist" | "album" | "artist" | "show" => Some(MusicNav::Collection {
            uri: card.uri.clone(),
            kind: card.kind.clone(),
            title: card.title.clone(),
            edit: false,
        }),
        "episodes" => Some(MusicNav::Collection {
            uri: card.uri.clone(),
            kind: "playlist".into(),
            title: card.title.clone(),
            edit: false,
        }),
        "browse" | "mood" => Some(MusicNav::Browse {
            uri: (!card.uri.is_empty()).then(|| card.uri.clone()),
            title: (!card.title.is_empty()).then(|| card.title.clone()),
        }),
        "discography" => Some(MusicNav::Discography {
            uri: card.uri.clone(),
            title: card.title.clone(),
        }),
        _ => None,
    }
}

impl AppState {
    pub fn music_open_nav(&mut self, nav: MusicNav) {
        self.media.music_menu = None;
        self.media.music_delete_confirm_uri = None;
        if self.media.music_nav != nav {
            let prev = self.media.music_nav.clone();
            if self.media.music_history.len() >= MAX_MUSIC_HISTORY {
                self.media.music_history.remove(0);
            }
            self.media.music_history.push(prev);
            self.chrome.music_y = Default::default();
            self.media.music_home_library_reserved = false;
            self.media.music_nav = nav.clone();
            self.media.music_nav_dir = 1.0;
            self.media.music_page_data = None;
            self.media.music_page_error = None;
            self.media.music_page_removed.clear();
            self.media.music_page_saved = None;
            self.answers.clear("music-page-more-btn");
            self.media.music_page_failed = None;
            self.media.music_track_likes.clear();
            self.media.music_track_less.clear();
            self.media.music_track_in_lib.clear();
        }
        self.load_music_current_nav();
    }

    pub fn music_reset_nav(&mut self, nav: MusicNav) {
        self.media.music_menu = None;
        self.media.music_delete_confirm_uri = None;
        self.media.music_history.clear();
        self.media.music_search_edit = TextEdit::new("");
        self.media.music_search_filter.clear();
        self.media.music_search_only.clear();
        self.chrome.music_y = Default::default();
        self.media.music_home_library_reserved = false;
        self.media.music_nav = nav;
        self.media.music_nav_dir = 0.0;
        self.media.music_page_data = None;
        self.media.music_page_error = None;
        self.media.music_page_removed.clear();
        self.media.music_page_saved = None;
        self.load_music_current_nav();
    }

    pub fn music_go_back(&mut self) {
        self.media.music_menu = None;
        if let Some(prev) = self.media.music_history.pop() {
            self.chrome.music_y = Default::default();
            self.media.music_home_library_reserved = false;
            self.media.music_nav = prev;
            self.media.music_nav_dir = -1.0;
            self.media.music_page_data = None;
            self.media.music_page_error = None;
            self.media.music_page_removed.clear();
            self.media.music_page_saved = None;
            self.load_music_current_nav();
        }
    }

    pub fn music_playlist_deleted(&mut self, uri: &str) {
        let on_deleted = matches!(&self.media.music_nav, MusicNav::Collection { uri: u, .. } if u == uri)
            || self
                .media
                .music_history
                .iter()
                .any(|n| matches!(n, MusicNav::Collection { uri: u, .. } if u == uri));
        if on_deleted {
            self.music_reset_nav(MusicNav::Home);
        }
        self.music_bump_revision();
    }

    pub fn load_music_songs(&mut self, append: bool) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        let sort = self.media.music_songs_sort.clone();
        let filter = self.media.music_songs_filter.text.trim().to_string();
        let query = format!("{sort}|{filter}");
        let offset = if append {
            self.media.music_songs_tracks.len()
        } else {
            self.media.music_songs_removed.clear();
            self.media.music_songs_applied_filter = filter;
            0
        };
        if append {
            if self.media.music_songs_loading_more {
                return;
            }
            self.media.music_songs_loading_more = true;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": "songs", "query": query, "offset": offset }),
                move |res| {
                    handle.update(move |s, _| {
                        s.media.music_songs_loading_more = false;
                        if s.media.music_service != service {
                            return;
                        }
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(data) = reply.data {
                                    s.media.music_songs_error = None;
                                    s.media.music_songs_loaded = true;
                                    if append {
                                        let added = data.tracks.len();
                                        s.media.music_songs_tracks.extend(data.tracks);
                                        let len = s.media.music_songs_tracks.len() as u32;
                                        s.media.music_songs_total = if added > 0 {
                                            data.total.unwrap_or(0).max(len)
                                        } else {
                                            len
                                        };
                                    } else {
                                        let len = data.tracks.len() as u32;
                                        s.media.music_songs_tracks = data.tracks;
                                        s.media.music_songs_total =
                                            data.total.unwrap_or(0).max(len);
                                        s.media.music_songs_context_uri =
                                            data.context_uri.unwrap_or_default();
                                        s.media.music_songs_sorts = data.sorts;
                                        if let Some(so) = data.sort {
                                            s.media.music_songs_sort = so;
                                        }
                                        s.media.music_songs_liked = data.liked.unwrap_or(false);
                                    }
                                }
                            }
                            Ok(reply) => {
                                s.media.music_songs_error =
                                    Some(non_empty_msg(reply.message, || {
                                        format!(
                                            "{} couldn’t load your songs. Try again.",
                                            service.label()
                                        )
                                    }));
                            }
                            Err(e) => {
                                eprintln!("music songs load failed: {e}");
                                s.media.music_songs_error = Some(format!(
                                    "{} couldn’t load your songs. Try again.",
                                    service.label()
                                ));
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (query, offset);
    }

    pub fn load_music_current_nav(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        let (params, ratings_uri, auto_edit) = match &self.media.music_nav {
            MusicNav::Home => {
                self.refresh_music_home();
                return;
            }
            MusicNav::Songs => {
                self.load_music_songs(false);
                return;
            }
            MusicNav::Library => {
                self.load_music_library();
                return;
            }
            MusicNav::Browse { uri, title } => {
                let mut p = json!({ "view": "browse" });
                if title.as_deref() == Some("Radio") {
                    p["view"] = json!("radio");
                }
                if let Some(u) = uri {
                    p["uri"] = json!(u);
                }
                (p, uri.clone(), false)
            }
            MusicNav::Search => {
                let q = self.media.music_search_edit.text.trim().to_string();
                if q.is_empty() {
                    return;
                }
                if self.media.music_search_query_loaded != q {
                    self.media.music_search_only.clear();
                    self.media.music_search_query_loaded = q.clone();
                }
                let mut p = json!({ "view": "search", "query": q });
                if !self.media.music_search_filter.is_empty() {
                    p["uri"] = json!(self.media.music_search_filter.clone());
                }
                (p, None, false)
            }
            MusicNav::Discography { uri, .. } => (
                json!({ "view": "discography", "uri": uri, "offset": 0 }),
                None,
                false,
            ),
            MusicNav::Collection {
                uri, kind, edit, ..
            } => {
                let v = match kind.as_str() {
                    "album" => "album",
                    "artist" => "artist",
                    "show" => "show",
                    "collection" => "collection",
                    _ => "playlist",
                };
                (json!({ "view": v, "uri": uri }), Some(uri.clone()), *edit)
            }
        };
        self.media.music_page_loading = true;
        self.media.music_page_error = None;
        #[cfg(windows)]
        {
            if let Some(prev) = self.media.music_nav_req.take()
                && let Some(ref rpc) = self.rpc
            {
                rpc.cancel(&prev);
            }
            if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
                let req_cell =
                    std::sync::Arc::new(std::sync::Mutex::new(None::<exo_rpc::RequestId>));
                let cell_cb = std::sync::Arc::clone(&req_cell);
                let req_id = rpc.call::<_, PlayerViewReply>(view_method, &params, move |res| {
                    let expected = cell_cb.lock().ok().and_then(|g| g.clone());
                    handle.update(move |s, _| {
                        if let Some(ref exp) = expected
                            && s.media.music_nav_req.as_ref() != Some(exp)
                        {
                            return;
                        }
                        s.media.music_nav_req = None;
                        s.media.music_page_loading = false;
                        if s.media.music_service != service {
                            return;
                        }
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(data) = reply.data {
                                    let pending_ratings = data.rating.as_deref() == Some("pending");
                                    s.media.music_page_saved =
                                        data.header.as_ref().and_then(|h| h.saved);
                                    if auto_edit
                                        && let Some(ref hdr) = data.header
                                        && hdr.owned.unwrap_or(false)
                                    {
                                        s.music_open_edit_playlist_sheet(
                                            hdr.uri.clone(),
                                            hdr.title.clone(),
                                            hdr.description.clone().unwrap_or_default(),
                                            hdr.privacy.clone(),
                                            hdr.image.clone(),
                                        );
                                        if let MusicNav::Collection { ref mut edit, .. } =
                                            s.media.music_nav
                                        {
                                            *edit = false;
                                        }
                                    }
                                    let editorial_kind = match &s.media.music_nav {
                                        MusicNav::Browse {
                                            uri: None,
                                            title: Some(t),
                                        } if t == "Radio" => Some("radio"),
                                        MusicNav::Browse { uri: None, .. } => Some("browse"),
                                        _ => None,
                                    };
                                    let editorial_sections =
                                        editorial_kind.map(|_| data.sections.clone());
                                    let editorial_has_tracks = !data.tracks.is_empty();
                                    let editorial_duplicate = data.duplicate;
                                    s.media.music_page_data = Some(data);
                                    if let (Some(which), Some(secs)) =
                                        (editorial_kind, editorial_sections)
                                    {
                                        s.record_music_editorial_sections(
                                            which,
                                            secs,
                                            editorial_has_tracks,
                                            editorial_duplicate,
                                        );
                                    }
                                    if pending_ratings && let Some(uri) = ratings_uri {
                                        s.load_music_page_ratings(&uri);
                                    }
                                }
                            }
                            Ok(reply) => {
                                s.media.music_page_error =
                                    Some(non_empty_msg(reply.message, || {
                                        format!(
                                            "{} couldn’t load this page. Go back and try again.",
                                            service.label()
                                        )
                                    }));
                            }
                            Err(e) => {
                                eprintln!("music page load failed: {e}");
                                s.media.music_page_error = Some(format!(
                                    "{} couldn’t load this page. Go back and try again.",
                                    service.label()
                                ));
                            }
                        }
                    });
                });
                if let Ok(mut g) = req_cell.lock() {
                    *g = Some(req_id.clone());
                }
                self.media.music_nav_req = Some(req_id);
            }
        }
        #[cfg(not(windows))]
        let _ = (params, ratings_uri, auto_edit);
    }

    #[cfg(windows)]
    fn load_music_page_ratings(&mut self, uri: &str) {
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": "ratings", "uri": uri }),
                move |res| {
                    if let Ok(reply) = res
                        && reply.ok
                        && let Some(data) = reply.data
                    {
                        handle.update(move |s, _| {
                            if s.media.music_service != service {
                                return;
                            }
                            if let Some(ref mut page) = s.media.music_page_data {
                                page.rating = None;
                                for r in data.ratings {
                                    if let Some(t) = page.tracks.iter_mut().find(|t| t.uri == r.uri)
                                    {
                                        t.liked = r.liked;
                                        t.disliked = r.disliked;
                                        t.in_library = r.in_library;
                                    }
                                }
                            }
                        });
                    }
                },
            );
        }
    }

    pub fn load_music_page_more(&mut self) {
        if self.status == HostStatus::Standalone || self.media.music_page_more_loading {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        let (view_name, uri, offset, is_discog) = match &self.media.music_nav {
            MusicNav::Discography { uri, .. } => {
                let offset = self
                    .media
                    .music_page_data
                    .as_ref()
                    .map(|d| d.items.len())
                    .unwrap_or(0);
                ("discography", uri.clone(), offset, true)
            }
            MusicNav::Collection { uri, kind, .. } => {
                let v = match kind.as_str() {
                    "album" => "album",
                    "show" => "show",
                    "collection" => "collection",
                    _ => "playlist",
                };
                let offset = self
                    .media
                    .music_page_data
                    .as_ref()
                    .map(|d| d.tracks.len())
                    .unwrap_or(0);
                (v, uri.clone(), offset, false)
            }
            _ => return,
        };
        self.media.music_page_more_loading = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": view_name, "uri": uri, "offset": offset }),
                move |res| {
                    handle.update(move |s, _| {
                        s.media.music_page_more_loading = false;
                        if s.media.music_service != service {
                            return;
                        }
                        match res {
                            Ok(reply) if reply.ok && reply.data.is_some() => {
                                if let (Some(more), Some(page)) =
                                    (reply.data, s.media.music_page_data.as_mut())
                                {
                                    if is_discog {
                                        page.items.extend(more.items);
                                    } else {
                                        page.tracks.extend(more.tracks);
                                    }
                                }
                            }
                            other => {
                                let msg = other.ok().and_then(|r| r.message);
                                s.media.music_page_failed = Some(non_empty_msg(msg, || {
                                    "Couldn’t load more items. Try again.".into()
                                }));
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (view_name, uri, offset, is_discog);
    }

    pub fn music_submit_search(&mut self) {
        if !self.media.music_search_edit.text.trim().is_empty() {
            self.music_open_nav(MusicNav::Search);
        }
    }

    pub fn music_set_search_filter(&mut self, filter_id: String) {
        self.media.music_search_filter = filter_id;
        self.load_music_current_nav();
    }
}
