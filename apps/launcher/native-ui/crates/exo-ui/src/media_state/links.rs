use super::*;

pub fn spotify_share_url(uri: &str) -> Option<String> {
    let parts: Vec<&str> = uri.split(':').collect();
    let (kind, id) = if parts.get(1) == Some(&"user") && parts.get(3) == Some(&"playlist") {
        ("playlist", *parts.get(4)?)
    } else {
        (*parts.get(1)?, *parts.get(2)?)
    };
    if !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_alphanumeric())
        && matches!(
            kind,
            "track" | "album" | "artist" | "playlist" | "show" | "episode"
        )
    {
        Some(format!("https://open.spotify.com/{kind}/{id}"))
    } else {
        None
    }
}

pub fn youtube_share_url(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("ytm:")?;
    let (kind, id) = rest.split_once(':')?;
    let id = id.split(':').next().unwrap_or(id);
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    match kind {
        "track" => Some(format!("https://music.youtube.com/watch?v={id}")),
        "list" => Some(format!("https://music.youtube.com/playlist?list={id}")),
        "playlist" if id.starts_with("VL") => Some(format!(
            "https://music.youtube.com/playlist?list={}",
            &id[2..]
        )),
        "artist" if id.starts_with("UC") => Some(format!("https://music.youtube.com/channel/{id}")),
        "album" | "show" | "playlist" => Some(format!("https://music.youtube.com/browse/{id}")),
        _ => None,
    }
}

impl AppState {
    fn music_open_raw_external_url(&mut self, url: &str) {
        if self.status == HostStatus::Standalone || url.is_empty() {
            return;
        }
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_SHELL_OPEN_URL, &json!({ "url": url }), |_| {});
        }
        #[cfg(not(windows))]
        let _ = url;
    }

    pub fn music_open_external_url(&mut self, url: &str) {
        if self.media.music_service == MusicService::Spotify
            && (url.starts_with("https://open.spotify.com/")
                || url.starts_with("https://spotify.link/"))
        {
            self.music_open_spotify_link(url);
            return;
        }
        self.music_open_raw_external_url(url);
    }

    pub fn music_open_spotify_link(&mut self, url: &str) {
        if self.status == HostStatus::Standalone || url.is_empty() {
            return;
        }
        if self.media.music_service != MusicService::Spotify {
            self.music_open_raw_external_url(url);
            return;
        }
        let fallback = url.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SpotifyLinkReply>(
                METHOD_SPOTIFY_LINK,
                &json!({ "url": url }),
                move |res| {
                    handle.update(move |s, _| {
                        if let Ok(reply) = res
                            && reply.ok
                            && let Some(uri) = reply.uri.filter(|u| !u.is_empty())
                        {
                            s.music_handle_resolved_spotify_uri(&uri);
                        } else {
                            s.music_open_raw_external_url(&fallback);
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = fallback;
    }

    pub fn music_handle_resolved_spotify_uri(&mut self, uri: &str) {
        let parts: Vec<&str> = uri.split(':').collect();
        let (kind, _id) = match (parts.get(1), parts.get(2)) {
            (Some(&k), Some(&i)) if !i.is_empty() => (k, i),
            _ => return,
        };
        self.request_destination(
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::SpotifyUri {
                    uri: uri.to_string(),
                    kind: kind.to_string(),
                },
            ),
            None,
        );
    }

    pub(crate) fn apply_resolved_spotify_uri(&mut self, uri: &str, kind: &str) {
        match kind {
            "track" | "episode" => {
                self.music_play_uri(uri, None, None);
                self.media.music_panel = Some(MusicPanel::NowPlaying);
            }
            "playlist" | "album" | "artist" | "show" => {
                self.music_open_nav(MusicNav::Collection {
                    uri: uri.to_string(),
                    kind: kind.to_string(),
                    title: String::new(),
                    edit: false,
                });
            }
            _ => {}
        }
    }
}
