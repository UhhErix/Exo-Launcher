use super::*;

impl AppState {
    pub fn music_open_card(&mut self, uri: String, kind: String, title: String) {
        let card = PlayerCard {
            uri: uri.clone(),
            kind: kind.clone(),
            title: title.clone(),
            ..Default::default()
        };
        if kind == "folder" {
            self.music_open_folder(card);
        } else if let Some(nav) = page_for_card(&card) {
            self.music_open_nav(nav);
        } else {
            self.music_play_card(&card);
        }
    }

    pub fn music_play_card(&mut self, card: &PlayerCard) {
        if card.uri.is_empty() {
            return;
        }
        if card.kind == "track" {
            self.music_play_uri(&card.uri, None, None);
        } else {
            self.music_play_context(&card.uri);
        }
    }

    pub fn music_retry_play(&mut self) {
        let Some(retry) = self.media.music_last_play_retry.clone() else {
            return;
        };
        match retry {
            MusicPlayRetry::Context(ctx) => self.music_play_context(&ctx),
            MusicPlayRetry::Uri {
                uri,
                context,
                index,
                query,
            } => self.music_play_uri_ordered(&uri, context.as_deref(), index, query.as_deref()),
        }
    }

    pub fn music_play_context(&mut self, context: &str) {
        if context.is_empty() {
            return;
        }
        self.media.music_last_play_request = Some(context.to_string());
        self.media.music_last_play_retry = Some(MusicPlayRetry::Context(context.to_string()));
        self.music_send_play(context, json!({ "action": "play", "context": context }));
    }

    fn music_send_play(&mut self, target: &str, body: Value) {
        self.media.music_bar_failed = None;
        self.media.music_page_failed = None;
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        self.media.music_play_pending = Some((target.to_string(), self.media.music_clock_s + 12.0));
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            self.media.music_play_gen = self.media.music_play_gen.wrapping_add(1);
            let generation = self.media.music_play_gen;
            let session = self.media.music_session;
            rpc.call::<_, PlayerActReply>(act_method, &body, move |res| {
                handle.update(move |s, _| {
                    if s.media.music_service != service
                        || s.media.music_session != session
                        || s.media.music_play_gen != generation
                    {
                        return;
                    }
                    match res {
                        Ok(r) if r.ok => {
                            s.media.music_bar_failed = None;
                            s.media.music_page_failed = None;
                            s.load_music_player_state();
                            s.load_music_playback();
                        }
                        other => {
                            s.media.music_play_pending = None;
                            let msg = non_empty_msg(other.ok().and_then(|r| r.message), || {
                                format!("{} couldn’t start playback. Try again.", service.label())
                            });
                            s.media.music_bar_failed =
                                Some((msg.clone(), s.media.music_clock_s + 8.0));
                            s.media.music_page_failed = Some(msg);
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (service, act_method, body);
    }

    pub fn music_play_uri(&mut self, uri: &str, context: Option<&str>, index: Option<usize>) {
        self.music_play_uri_ordered(uri, context, index, None);
    }

    pub fn music_play_uri_ordered(
        &mut self,
        uri: &str,
        context: Option<&str>,
        index: Option<usize>,
        query: Option<&str>,
    ) {
        if uri.is_empty() {
            return;
        }
        if !self.media.music_home_sections.is_empty() {
            self.media.music_home_frozen = true;
        }
        self.media.music_last_play_request = Some(uri.to_string());
        self.media.music_last_play_retry = Some(MusicPlayRetry::Uri {
            uri: uri.to_string(),
            context: context.map(str::to_string),
            index,
            query: query.map(str::to_string),
        });
        let mut body = json!({ "action": "play", "uri": uri });
        if let Some(ctx) = context
            && !ctx.is_empty()
        {
            body["context"] = json!(ctx);
        }
        if let Some(idx) = index {
            body["index"] = json!(idx);
        }
        if let Some(q) = query
            && !q.is_empty()
        {
            body["query"] = json!(q);
        }
        self.music_send_play(uri, body);
    }

    pub fn music_act_simple(&mut self, action: &str, body: Value) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        let params = encode_act_params(service, action, body);
        let refreshes_lib = matches!(
            action,
            "like"
                | "dislike"
                | "addToPlaylist"
                | "removeFromPlaylist"
                | "library"
                | "suggestLess"
                | "privacy"
                | "collaborative"
                | "download"
                | "played"
                | "pin"
                | "deletePlaylist"
        );
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerActReply>(act_method, &params, move |res| {
                handle.update(move |s, _| {
                    if s.media.music_service != service {
                        return;
                    }
                    match res {
                        Ok(r) if r.ok => {
                            if refreshes_lib {
                                s.music_bump_revision();
                            } else {
                                s.load_music_player_state();
                            }
                        }
                        other => {
                            let msg = non_empty_msg(other.ok().and_then(|r| r.message), || {
                                format!(
                                    "{} couldn’t complete that action. Try again.",
                                    service.label()
                                )
                            });
                            s.media.music_bar_failed = Some((msg, s.media.music_clock_s + 4.5));
                            s.load_music_player_state();
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (act_method, params, refreshes_lib);
    }

    pub fn music_open_radio(&mut self, uri: &str, title: String) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": "radio", "uri": uri }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service {
                            return;
                        }
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(radio_uri) =
                                    reply.data.and_then(|d| d.uri).filter(|u| !u.is_empty())
                                {
                                    s.music_open_nav(MusicNav::Collection {
                                        uri: radio_uri,
                                        kind: "playlist".into(),
                                        title,
                                        edit: false,
                                    });
                                } else {
                                    s.media.music_page_failed =
                                        Some("Couldn’t start radio. Try again.".into());
                                }
                            }
                            other => {
                                let msg = other.ok().and_then(|r| r.message);
                                s.media.music_page_failed = Some(non_empty_msg(msg, || {
                                    "Couldn’t start radio. Try again.".into()
                                }));
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (view_method, uri, title);
    }

    pub fn music_move_playlist_track(&mut self, playlist_uri: &str, from: usize, by: isize) {
        let Some(ref mut page) = self.media.music_page_data else {
            return;
        };
        let to_isize = from as isize + by;
        if to_isize < 0 || (to_isize as usize) >= page.tracks.len() || from >= page.tracks.len() {
            return;
        }
        let to = to_isize as usize;
        let track = page.tracks[from].clone();
        let other = page.tracks[to].clone();
        let before_idx = if by < 0 { to } else { to + 1 };
        let before_uid = page
            .tracks
            .get(before_idx)
            .map(|t| t.uid.clone())
            .unwrap_or_default();
        let dir = if by < 0 { "before" } else { "after" };
        let name = format!("{dir}|{}|{}", other.uri, other.uid);
        let text = json!({ "from": from, "to": to, "before": before_uid }).to_string();

        let item = page.tracks.remove(from);
        page.tracks.insert(to, item);

        self.music_act_simple(
            "movePlaylistTrack",
            json!({
                "uri": track.uri,
                "uid": track.uid,
                "context": playlist_uri,
                "name": name,
                "text": text
            }),
        );
    }

    pub fn music_toggle_shuffle(&mut self) {
        if !self.media.music_can_shuffle && self.media.playback.is_none() {
            return;
        }
        let next = !self.media.music_shuffle;
        self.media.music_shuffle = next;
        self.music_act_simple("shuffle", json!({ "on": next }));
    }

    pub fn music_cycle_repeat(&mut self) {
        if !self.media.music_can_repeat && self.media.playback.is_none() {
            return;
        }
        let next = (self.media.music_repeat + 1) % 3;
        self.media.music_repeat = next;
        self.music_act_simple("repeat", json!({ "index": next }));
    }

    pub fn music_shuffle_page(&mut self, context: &str, uri: &str) {
        let radio = self
            .media
            .music_page_data
            .as_ref()
            .and_then(|d| d.header.as_ref())
            .and_then(|h| h.radio)
            .unwrap_or(false);
        let artist = matches!(
            self.media.music_nav,
            MusicNav::Collection { ref kind, .. } if kind == "artist"
        );
        if self.media.music_service.has_mix() && (radio || artist) && !uri.is_empty() {
            self.music_act_simple("shufflePlay", json!({ "uri": uri }));
            return;
        }
        self.media.music_shuffle = true;
        self.music_act_simple("shuffle", json!({ "on": true }));
        self.music_play_context(context);
    }

    pub fn music_toggle_like(&mut self) {
        if self.media.music_track_uri.is_empty() {
            return;
        }
        let uri = self.media.music_track_uri.clone();
        let next = !self.media.music_liked;
        self.media.music_liked = next;
        if next {
            self.media.music_disliked = false;
        }
        self.music_act_simple("like", json!({ "uri": uri, "on": next }));
    }

    pub fn music_toggle_dislike(&mut self) {
        if self.media.music_track_uri.is_empty() || !self.media.music_service.has_dislike() {
            return;
        }
        let uri = self.media.music_track_uri.clone();
        let next = !self.media.music_disliked;
        self.media.music_disliked = next;
        if next {
            self.media.music_liked = false;
        }
        self.music_act_simple("dislike", json!({ "uri": uri, "on": next }));
    }

    pub fn music_toggle_video(&mut self) {
        if !self.media.music_can_video || !self.media.music_service.has_video() {
            return;
        }
        let next = !self.media.music_video;
        self.media.music_video = next;
        self.music_act_simple("video", json!({ "on": next }));
    }
}
