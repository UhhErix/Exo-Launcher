use crate::events::EventRegistry;
use crate::state::AppState;
use exo_kit::{Answer, DotTone};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub struct Feedback {
    #[cfg(test)]
    pub invoked: Option<String>,
    pub installing: Option<String>,
    requirements: HashMap<String, Requirements>,
    pub outages: HashMap<String, StoreOutageWire>,
    pub component: Option<String>,
    pub backup_stopped: bool,
    pub download_failed: bool,
    pub capture_failed: bool,
    pub capture_saving: bool,
    pub clip_source: Option<String>,
    pub failed_tiles: std::collections::BTreeMap<String, String>,
    pub held_achievements: Vec<exo_rpc::AchievementUnlockedEvent>,
}

struct Requirements {
    reason: String,
    ids: Vec<String>,
    action: &'static str,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreOutageWire {
    pub id: String,
    pub store: String,
    pub state: String,
    pub title: String,
    pub text: String,
    pub can_play_offline: bool,
}

impl StoreOutageWire {
    pub fn from_json(v: &Value) -> Self {
        Self {
            id: v
                .get("id")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            store: v
                .get("store")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            state: v
                .get("state")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            title: v
                .get("title")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            text: v
                .get("text")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            can_play_offline: v
                .get("canPlayOffline")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
        }
    }
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on_raw("anticheat.missing", |state, data| {
        let game_id = data.get("gameId").and_then(|v| v.as_str()).unwrap_or("");
        let title = data.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let removed = data.get("removed").and_then(|v| v.as_str()).unwrap_or("");
        let dep_id = data
            .get("dependencyId")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if game_id.is_empty() || name.is_empty() || dep_id.is_empty() {
            return false;
        }
        state.feedback.requirements.insert(
            game_id.to_owned(),
            Requirements {
                reason: format!("{name} went with {removed}. {title} needs it to start."),
                ids: vec![dep_id.to_owned()],
                action: "Repair",
            },
        );
        true
    });

    reg.on_raw("stores.outage", |state, data| {
        let outage = StoreOutageWire::from_json(data);
        state.apply_store_outage(outage)
    });

    reg.on_raw("components.failed", |state, data| {
        let feature = data
            .get("feature")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if feature.is_empty() {
            return false;
        }
        state.feedback.component = Some(format!(
            "{feature} couldn’t be set up. Try again, or restart Exo."
        ));
        true
    });

    reg.on_raw("backup.stopped", |state, data| {
        let sentence = data
            .get("sentence")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let since = data
            .get("since")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if sentence.is_empty() || since.is_empty() {
            return false;
        }
        state.feedback.backup_stopped = true;
        state.wp4.backup_note = Some(sentence.to_owned());
        true
    });
}

impl AppState {
    pub fn load_store_outages(&mut self) {
        #[cfg(windows)]
        self.call_host_async(
            "stores.outages",
            json!({}),
            |s, res: Result<Value, String>| {
                if let Ok(val) = res
                    && let Some(arr) = val.get("outages").and_then(|v| v.as_array())
                {
                    s.feedback.outages.clear();
                    for item in arr {
                        s.apply_store_outage(StoreOutageWire::from_json(item));
                    }
                }
            },
        );
    }

    pub fn apply_store_outage(&mut self, outage: StoreOutageWire) -> bool {
        if outage.store.is_empty() {
            return false;
        }
        if outage.state == "back" {
            return self.feedback.outages.remove(&outage.store).is_some();
        }
        if outage.state != "down" || self.feedback.outages.get(&outage.store) == Some(&outage) {
            return false;
        }
        self.feedback.outages.insert(outage.store.clone(), outage);
        true
    }

    pub fn settings_dot(&self) -> Option<DotTone> {
        if self.feedback.component.is_some()
            || self.feedback.backup_stopped
            || !self.feedback.outages.is_empty()
            || self.reconnecting
        {
            Some(DotTone::Bad)
        } else {
            self.update_offered().then_some(DotTone::Accent)
        }
    }

    pub fn update_offered(&self) -> bool {
        self.whats_new.available()
            || self
                .pc
                .update_check
                .as_ref()
                .is_some_and(|u| u.update_available || u.staged == Some(true))
    }

    pub fn update_action(&self) -> &'static str {
        if self.whats_new.phase() == crate::whats_new::UpdatePhase::Failed {
            "Try again"
        } else if self
            .pc
            .update_check
            .as_ref()
            .is_some_and(|u| u.staged == Some(true))
            || self.whats_new.phase() == crate::whats_new::UpdatePhase::Waiting
        {
            "Restart"
        } else {
            "Install"
        }
    }

    pub fn game_failed(&mut self, id: &str, words: &str, reason: impl Into<String>) {
        self.answers
            .stage(format!("game:{id}"), Answer::failed(words, reason));
    }

    pub fn game_answer(&self, id: &str) -> Option<&Answer> {
        self.answers.get_scoped("game", id)
    }

    pub fn capture_error(&mut self, key: &str, words: &str, reason: impl Into<String>) {
        self.answers.stage(key, Answer::failed(words, reason));
        self.feedback.capture_failed = true;
        self.feedback.capture_saving = false;
    }

    pub fn clip_error(&mut self, reason: impl Into<String>) {
        let reason = reason.into();
        if let Some(id) = self.feedback.clip_source.take() {
            self.feedback.failed_tiles.insert(id, reason.clone());
        }
        self.capture_error("top-capture-btn", "Couldn't save clip", reason);
    }
    pub fn clip_saved(&mut self, words: &str) {
        self.feedback.capture_saving = false;
        self.feedback.clip_source = None;
        self.answers.stage("top-capture-btn", Answer::done(words));
    }

    pub fn capture_dot(&self) -> Option<DotTone> {
        if self.feedback.capture_saving {
            Some(DotTone::Saving)
        } else {
            self.feedback.capture_failed.then_some(DotTone::Bad)
        }
    }

    pub fn clear_requirements(&mut self, id: &str) {
        self.feedback.requirements.remove(id);
    }

    pub(crate) fn offer_requirements(
        &mut self,
        id: String,
        missing: Vec<exo_rpc::MissingRequirement>,
    ) {
        let names = missing
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let install = !missing.is_empty()
            && missing
                .iter()
                .all(|m| m.can_offer_install && !m.id.is_empty() && !m.name.is_empty());
        let reason = if install {
            format!("Required to play: {names}.")
        } else {
            format!("Missing: {names}. Verify the game files in your store.")
        };
        self.feedback.requirements.insert(
            id,
            Requirements {
                reason,
                ids: if install {
                    missing.into_iter().map(|m| m.id).collect()
                } else {
                    vec![]
                },
                action: "Install requirements",
            },
        );
    }

    pub fn launch_problem(&self, id: &str, store: &str) -> Option<(&'static str, &str)> {
        if let Some(req) = self.feedback.requirements.get(id) {
            let label = if self.feedback.installing.as_deref() == Some(id) {
                "Installing requirements"
            } else if req.ids.is_empty() {
                "Play"
            } else {
                req.action
            };
            return Some((label, &req.reason));
        }
        self.feedback.outages.get(store).map(|o| {
            (
                if o.can_play_offline && store == "steam" {
                    "Play offline"
                } else {
                    "Play"
                },
                o.text.as_str(),
            )
        })
    }

    pub fn address_launch_problem(&mut self, id: &str, store: &str, tx: &mut rune::Tx) -> bool {
        match self.launch_problem(id, store).map(|p| p.0) {
            Some("Installing requirements") => return true,
            Some("Repair" | "Install requirements") => self.install_requirements(id),
            Some("Play offline") => {
                if self.arm_game_confirm("gp-play-offline", tx) {
                    self.play_offline(store);
                }
            }
            _ => return false,
        }
        true
    }

    fn install_requirements(&mut self, id: &str) {
        if self.feedback.installing.is_some() {
            self.game_failed(
                id,
                "Setup in progress",
                "Requirements are already installing.",
            );
            return;
        }
        #[cfg(windows)]
        if self.rpc.is_none() || self.handle.is_none() {
            self.game_failed(id, "Couldn't install", "Reconnect to Exo and try again.");
            return;
        }
        let Some(req) = self.feedback.requirements.get(id) else {
            return;
        };
        let id = id.to_owned();
        self.feedback.installing = Some(id.clone());
        self.answers.clear(&format!("game:{id}"));
        #[cfg(windows)]
        self.call_current_host(
            exo_rpc::METHOD_RUNTIMES_INSTALL,
            json!({"gameId":id,"ids":req.ids}),
            move |s, res: Result<Value, String>| {
                s.feedback.installing = None;
                let r = res.unwrap_or_default();
                let msg = r["message"]
                    .as_str()
                    .unwrap_or("Couldn’t verify installation. Press Play to check again.");
                if r["ok"] == true {
                    s.feedback.requirements.remove(&id);
                    if r["restart"] == true {
                        s.feedback.requirements.insert(
                            id,
                            Requirements {
                                reason: msg.into(),
                                ids: vec![],
                                action: "Play",
                            },
                        );
                    }
                } else {
                    s.game_failed(&id, "Couldn't install", msg);
                }
            },
        );
    }

    pub fn play_offline(&mut self, store: &str) {
        let store = store.to_owned();
        #[cfg(windows)]
        self.call_host_async(
            exo_rpc::METHOD_STORES_PLAY_OFFLINE,
            json!({"store":store}),
            move |s, res: Result<Value, String>| {
                let reply = res.unwrap_or_default();
                let answer = if reply["ok"] == true {
                    s.feedback.outages.remove(&store);
                    Answer::done("Offline mode is on")
                } else {
                    Answer::failed(
                        "Couldn't go offline",
                        reply["message"]
                            .as_str()
                            .unwrap_or("Couldn’t switch to offline mode. Try again."),
                    )
                };
                s.answers.stage(format!("offline:{store}"), answer);
            },
        );
    }
}
