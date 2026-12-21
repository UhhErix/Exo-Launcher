use super::*;

impl AppState {
    pub fn load_music_devices(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        self.media.music_devices_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerViewReply>(
                view_method,
                &json!({ "view": "devices" }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service {
                            return;
                        }
                        s.media.music_devices_loaded = true;
                        match res {
                            Ok(reply) if reply.ok => {
                                s.media.music_devices =
                                    reply.data.map(|d| d.devices).unwrap_or_default();
                            }
                            Ok(reply) => {
                                s.media.music_devices_error = Some(non_empty_msg(reply.message, || {
                                    "Couldn’t load devices. Close and reopen Play on to try again."
                                        .into()
                                }));
                            }
                            Err(e) => {
                                eprintln!("music devices load failed: {e}");
                                s.media.music_devices_error = Some(
                                    "Couldn’t load devices. Close and reopen Play on to try again."
                                        .into(),
                                );
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn music_transfer_device(&mut self, device_id: &str) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        self.media.music_devices_error = None;
        let prev_elsewhere = self.media.music_elsewhere_device_id.take();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerActReply>(
                act_method,
                &json!({ "action": "transfer", "context": device_id }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service {
                            return;
                        }
                        match res {
                            Ok(r) if r.ok => {
                                s.load_music_devices();
                                s.load_music_player_state();
                            }
                            other => {
                                let msg = non_empty_msg(other.ok().and_then(|r| r.message), || {
                                    "Couldn’t switch playback device. Try again.".into()
                                });
                                if s.media.music_elsewhere_device_id.is_none() {
                                    s.media.music_elsewhere_device_id = prev_elsewhere;
                                }
                                s.media.music_devices_error = Some(msg.clone());
                                s.media.music_bar_failed = Some((msg, s.media.music_clock_s + 4.5));
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (act_method, device_id, prev_elsewhere);
    }

    pub fn load_music_sound(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let service = self.media.music_service;
        let Some(view_method) = service.view_method() else {
            return;
        };
        self.media.music_sound_loading = true;
        self.media.music_sound_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            if service.has_audio() {
                rpc.call::<_, SpotifyAudioReply>(
                    view_method,
                    &json!({ "view": "audio" }),
                    move |res| {
                        handle.update(move |s, _| {
                            if s.media.music_service != service {
                                return;
                            }
                            s.media.music_sound_loading = false;
                            match res {
                                Ok(reply) if reply.ok => {
                                    s.media.music_sound_spotify = reply.data;
                                }
                                Ok(reply) => {
                                    s.media.music_sound_error = Some(non_empty_msg(
                                        reply.message,
                                        || "Couldn’t load sound settings. Close and reopen Sound to try again.".into(),
                                    ));
                                }
                                Err(e) => {
                                    eprintln!("music sound load failed: {e}");
                                    s.media.music_sound_error = Some(
                                        "Couldn’t load sound settings. Close and reopen Sound to try again."
                                            .into(),
                                    );
                                }
                            }
                        });
                    },
                );
            } else if service.has_quality() {
                rpc.call::<_, PlayerViewReply>(
                    view_method,
                    &json!({ "view": "audio" }),
                    move |res| {
                        handle.update(move |s, _| {
                            if s.media.music_service != service {
                                return;
                            }
                            s.media.music_sound_loading = false;
                            match res {
                                Ok(reply) if reply.ok => {
                                    if let Some(data) = reply.data {
                                        s.media.music_sound_qualities = data.qualities;
                                        s.media.music_sound_quality =
                                            data.quality.unwrap_or_default();
                                    }
                                }
                                Ok(reply) => {
                                    s.media.music_sound_error = Some(non_empty_msg(
                                        reply.message,
                                        || "Couldn’t load sound settings. Close and reopen Sound to try again.".into(),
                                    ));
                                }
                                Err(e) => {
                                    eprintln!("music sound load failed: {e}");
                                    s.media.music_sound_error = Some(
                                        "Couldn’t load sound settings. Close and reopen Sound to try again."
                                            .into(),
                                    );
                                }
                            }
                        });
                    },
                );
            } else {
                self.media.music_sound_loading = false;
            }
        }
        #[cfg(not(windows))]
        {
            let _ = view_method;
            self.media.music_sound_loading = false;
        }
    }

    pub fn music_set_spotify_audio(&mut self, setting: &str, body: Value) {
        self.media.music_sound_failed = None;
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        let mut params = body;
        params["action"] = json!("audio");
        params["context"] = json!(setting);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerActReply>(act_method, &params, move |res| {
                handle.update(move |s, _| {
                    if s.media.music_service != service {
                        return;
                    }
                    if !res.as_ref().ok().is_some_and(|r| r.ok) {
                        let msg = res.ok().and_then(|r| r.message);
                        s.media.music_sound_failed = Some(non_empty_msg(msg, || {
                            "Spotify couldn’t update sound settings. Try again.".into()
                        }));
                    }
                    s.load_music_sound();
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (act_method, params);
    }

    pub fn music_set_service_quality(&mut self, quality_id: String) {
        self.media.music_sound_quality = quality_id.clone();
        self.media.music_sound_failed = None;
        self.media.music_menu = None;
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        let idx: i64 = quality_id.parse().unwrap_or(0);
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerActReply>(
                act_method,
                &json!({ "action": "audio", "index": idx }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service {
                            return;
                        }
                        if !res.as_ref().ok().is_some_and(|r| r.ok) {
                            let msg = res.ok().and_then(|r| r.message);
                            s.media.music_sound_failed = Some(non_empty_msg(msg, || {
                                format!(
                                    "{} couldn’t update audio quality. Try again.",
                                    service.label()
                                )
                            }));
                        }
                        s.load_music_sound();
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (act_method, idx);
    }

    pub fn music_set_speed(&mut self, speed_tenths: i32) {
        self.media.music_speed = speed_tenths as f64 / 10.0;
        self.media.music_sound_failed = None;
        self.media.music_menu = None;
        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, PlayerActReply>(
                act_method,
                &json!({ "action": "speed", "index": speed_tenths }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service {
                            return;
                        }
                        if !res.as_ref().ok().is_some_and(|r| r.ok) {
                            let msg = res.ok().and_then(|r| r.message);
                            s.media.music_sound_failed = Some(non_empty_msg(msg, || {
                                format!(
                                    "{} couldn’t change playback speed. Try again.",
                                    service.label()
                                )
                            }));
                            s.load_music_player_state();
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (act_method, speed_tenths);
    }

    pub fn music_set_sleep_minutes(&mut self, minutes: Option<i64>) {
        self.media.music_menu = None;
        self.media.music_sleep_minutes = minutes;
        self.media.music_sleep_deadline_ms = minutes.map(|m| now_epoch_ms() + m * 60_000);
    }
}
