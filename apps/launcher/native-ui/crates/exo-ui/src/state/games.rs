use super::*;

impl AppState {
    pub fn launch_game(&mut self, id: &str) {
        #[cfg(test)]
        {
            self.feedback.invoked = Some(format!("launch:{id}"));
        }
        self.media.request_exit_music_fullscreen();
        self.launch_game_held(id);
    }

    pub fn install_game(&mut self, id: &str) {
        self.game_action(METHOD_GAME_INSTALL, id, "Install started");
    }

    pub fn update_game(&mut self, id: &str) {
        self.game_action(METHOD_GAME_UPDATE, id, "Update started");
    }

    pub fn open_game_folder(&mut self, id: &str) {
        self.game_action(METHOD_GAME_OPEN_FOLDER, id, "Opened folder");
    }

    #[cfg(test)]
    pub fn uninstall_game(&mut self, id: &str) {
        self.disarm_confirm();
        self.game_action(exo_rpc::METHOD_GAME_UNINSTALL, id, "Uninstall started");
    }

    pub fn cancel_install(&mut self, id: &str) {
        self.game_action(METHOD_GAME_CANCEL_INSTALL, id, "Canceled install");
    }

    pub fn pause_install(&mut self, id: &str) {
        self.game_action(METHOD_GAME_PAUSE_INSTALL, id, "Paused download");
    }

    fn game_action(&mut self, method: &'static str, id: &str, done_verb: &'static str) {
        use crate::game_actions::PrimaryActionKind;
        let primary = match method {
            METHOD_GAME_INSTALL => Some(PrimaryActionKind::Install),
            METHOD_GAME_UPDATE => Some(PrimaryActionKind::Update),
            _ => None,
        };
        if primary.is_some() && self.primary_blocked(id) {
            return;
        }
        #[cfg(test)]
        {
            self.feedback.invoked = Some(format!("{method}:{id}"));
        }
        let title = self
            .games
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.title.clone())
            .unwrap_or_else(|| id.to_string());

        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let game_id = id.to_string();
            if let Some(action) = primary {
                self.game_page
                    .pending_actions
                    .insert(game_id.clone(), action);
                self.answers.clear(&format!("game:{id}"));
            }
            self.call_current_host(
                method,
                json!({ "id": game_id }),
                move |s, res: Result<ActionResult, String>| {
                    if primary.is_some() {
                        s.game_page.pending_actions.remove(&game_id);
                    }
                    let mut r = match res {
                        Ok(r) => r,
                        Err(e) => return s.game_failed(&game_id, "Action failed", e),
                    };
                    s.apply_action_queue(&game_id, &mut r);
                    if r.needs_dependencies && !r.missing_dependencies.is_empty() {
                        s.offer_requirements(game_id, r.missing_dependencies);
                    } else if r.ok {
                        if primary.is_some() {
                            s.clear_requirements(&game_id);
                        }
                        if !r.queued {
                            s.answers
                                .stage(format!("game:{game_id}"), exo_kit::Answer::done(done_verb));
                        }
                    } else {
                        s.game_failed(
                            &game_id,
                            "Action failed",
                            r.message
                                .unwrap_or_else(|| format!("Action failed for {title}")),
                        );
                    }
                },
            );
        }
    }

    pub fn refresh_library(&mut self) {
        if self.lib.refresh_all_active {
            return;
        }
        self.refreshing = true;

        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.lib.refresh_request = self.lib.refresh_request.wrapping_add(1);
            let request = self.lib.refresh_request;
            self.call_current_host(
                METHOD_LIBRARY_REFRESH,
                json!({ "force": true }),
                move |s, res: Result<LibraryPayload, String>| {
                    if request != s.lib.refresh_request || s.lib.refresh_all_active {
                        s.apply_late_library(res);
                        return;
                    }
                    s.refreshing = false;
                    match res {
                        Ok(lib) => {
                            s.lib.library_error = None;
                            s.lib.refresh_error = None;
                            s.answers.clear("library-refresh");
                            if !s.apply_library(lib) {
                                s.answer_store_sync();
                            }
                        }
                        Err(msg) => {
                            if s.games.is_empty() {
                                s.lib.library_error = Some(msg.clone());
                            } else {
                                s.lib.refresh_error = Some(msg.clone());
                            }
                            s.answers.stage(
                                "library-refresh",
                                exo_kit::Answer::failed("Couldn't refresh", msg),
                            );
                        }
                    }
                },
            );
            return;
        }
        self.refreshing = false;
    }
}
