use super::*;

impl AppState {
    pub fn open_capture_settings(&mut self) {
        self.switch_room(crate::state::Room::Settings);
        self.pc.settings_section = crate::settings_state::SettingsSection::Capture;
    }

    pub fn capture_act_settled(&mut self, reply: Option<ActionResult>) {
        match reply {
            Some(r) if r.ok => {}
            Some(r) => self.apply_capture_failed(r.message.as_deref().unwrap_or_default()),
            None => self.apply_capture_failed("Exo couldn’t reach Exo Capture. Try again."),
        }
    }

    pub fn capture_act(&mut self, action: &str) {
        if action == "saveReplay" {
            self.feedback.capture_saving = true;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_CAPTURE_ACT,
                &json!({ "action": action }),
                move |res| {
                    handle.update(move |s, _| {
                        s.capture_act_settled(res.ok());
                        s.load_capture_status();
                    });
                },
            );
        }
    }

    pub fn load_capture_status(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        {
            let generation = self.media.captures_ui.capture_folder_gen;
            let settings_revision = self.media.captures_ui.settings_revision;
            self.call_current_host(
                METHOD_CAPTURE_STATUS,
                json!({}),
                move |s, res: Result<CaptureStatusReply, String>| {
                    if generation == s.media.captures_ui.capture_folder_gen
                        && s.media.captures_ui.settings_revision == settings_revision
                        && !s.media.captures_ui.saving_settings()
                        && let Ok(st) = res
                    {
                        s.media.capture_status = Some(st);
                    }
                },
            );
        }
    }
}
