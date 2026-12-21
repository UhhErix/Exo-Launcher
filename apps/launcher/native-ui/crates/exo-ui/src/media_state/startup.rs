use super::*;

impl AppState {
    #[cfg(windows)]
    pub(super) fn poll_music_start(
        &mut self,
        service: MusicService,
        generation: u64,
        attempt: u32,
    ) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let Some(start_method) = service.start_method() else {
            return;
        };
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            let h = handle.clone();
            rpc.call::<_, PlayerStartReply>(start_method, &json!({}), move |res| {
                let mapped = res.map_err(|e| e.to_string());
                h.update(move |s, tx| {
                    if s.media.music_start_gen != generation || s.media.music_service != service {
                        return;
                    }
                    let in_music_room = s.room == Room::Music;
                    let idx = MediaState::service_idx(service);
                    let mapped = match mapped {
                        Ok(mut reply)
                            if reply.state == "signedOut"
                                && s.media.music_signed_in_services[idx]
                                && (s.media.music_clock_s - s.media.music_start_time_s) < 15.0 =>
                        {
                            reply.state = "loading".into();
                            Ok(reply)
                        }
                        other => other,
                    };
                    match apply_music_start_reply(&mut s.media, in_music_room, mapped, attempt) {
                        MusicStartAction::LoadViews => {
                            s.media.music_signed_in_services[idx] = true;
                            s.load_music_views();
                            if !matches!(s.media.music_nav, MusicNav::Home | MusicNav::Library) {
                                s.load_music_current_nav();
                            }
                        }
                        MusicStartAction::RetryAfter {
                            delay_ms,
                            next_attempt,
                        } => {
                            if s.media.music_room_state == MusicRoomState::SignedOut {
                                s.media.music_signed_in_services[idx] = false;
                            }
                            s.schedule_music_start_retry(
                                service,
                                generation,
                                next_attempt,
                                delay_ms,
                            );
                        }
                        MusicStartAction::Stop => {
                            if matches!(
                                s.media.music_room_state,
                                MusicRoomState::SignedOut | MusicRoomState::NotPremium
                            ) {
                                s.media.music_signed_in_services[idx] = false;
                            }
                        }
                    }
                    s.reconcile_music_fullscreen(tx);
                });
            });
        }
    }

    #[cfg(windows)]
    fn schedule_music_start_retry(
        &self,
        service: MusicService,
        generation: u64,
        next_attempt: u32,
        delay_ms: u64,
    ) {
        if let Some(handle) = self.music_handle() {
            let _ = std::thread::Builder::new()
                .name("exo-music-retry".into())
                .spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                    handle.update(move |s, _| {
                        if s.room == Room::Music
                            && s.media.music_start_gen == generation
                            && s.media.music_service == service
                        {
                            s.poll_music_start(service, generation, next_attempt);
                        }
                    });
                });
        }
    }

    pub fn music_sign_in(&mut self) {
        let service = self.media.music_service;
        let svc = service.id();
        self.media.music_sign_in_pending = true;
        self.media.music_sign_in_busy = true;
        self.media.music_sign_in_message = None;
        self.media.music_sign_in_status = None;
        self.media.music_start_gen = self.media.music_start_gen.wrapping_add(1);
        let generation = self.media.music_start_gen;
        match service {
            MusicService::Spotify => {
                self.open_web_surface(crate::web_host::WebSurfaceKind::SpotifyPlayer);
            }
            MusicService::Apple | MusicService::YouTube => {}
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            if let Some(pid) = rpc.server_pid() {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid);
                }
            }
            rpc.call::<_, ActionResult>(
                METHOD_MUSIC_SIGN_IN,
                &json!({ "service": svc }),
                move |res| {
                    handle.update(move |s, _| {
                        s.media.music_sign_in_busy = false;
                        match res {
                            Ok(r) if r.ok => {
                                s.media.music_sign_in_status =
                                    Some(non_empty_msg(r.message, || {
                                        if service == MusicService::Apple {
                                            "Finish signing in in the Apple window".to_string()
                                        } else {
                                            format!(
                                                "Finish signing in to {} in the window that opened.",
                                                service.label()
                                            )
                                        }
                                    }));
                                if s.room == Room::Music
                                    && s.media.music_start_gen == generation
                                    && s.media.music_service == service
                                {
                                    s.schedule_music_start_retry(
                                        service,
                                        generation,
                                        0,
                                        MUSIC_SIGN_IN_POLL_MS,
                                    );
                                }
                            }
                            Ok(r) => {
                                s.media.music_sign_in_pending = false;
                                s.media.music_sign_in_message =
                                    Some(non_empty_msg(r.message, || {
                                        format!(
                                            "{} could not start sign-in. Try again.",
                                            service.label()
                                        )
                                    }));
                            }
                            Err(_) => {
                                s.media.music_sign_in_pending = false;
                                s.media.music_sign_in_message = Some(format!(
                                    "{} could not start sign-in. Try again.",
                                    service.label()
                                ));
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (svc, generation);
    }
}
