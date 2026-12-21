use super::*;
#[cfg(windows)]
use exo_rpc::{METHOD_GAME_UNINSTALL, UninstallResponse};

const CONFIRM: &str = "select-bar-uninstall";

#[derive(Clone, Debug)]
pub(super) struct Outcome {
    batch: std::sync::Arc<str>,
    count: usize,
    failure: Option<Answer>,
}

pub(crate) struct Removal<'a> {
    pub id: &'a str,
    pub local: bool,
    pub bytes: Option<u64>,
    pub approximate: bool,
    pub busy: bool,
    title: &'a str,
}

impl AppState {
    pub(crate) fn removal_target<'a>(&self, card: &'a Game) -> Option<Removal<'a>> {
        let variant = self.selected_variant(card);
        let (id, store, installed) = match variant {
            Some(v) => (
                v.id.as_str(),
                if v.store.is_empty() {
                    &card.store
                } else {
                    &v.store
                },
                v.installed,
            ),
            None => (card.id.as_str(), &card.store, card.installed),
        };
        if id.is_empty()
            || !installed
            || card.can_stop
            || card.is_running
            || card.variants.iter().any(|v| v.can_stop || v.is_running)
        {
            return None;
        }
        let local = store.eq_ignore_ascii_case("local");
        let busy = self.game_page.busy_property(id).is_some()
            || self.pending_primary(card).is_some()
            || is_installing_game(card, self.feedback.installing.as_deref())
            || crate::library::active_transfer_for(self, card).is_some()
            || self.is_game_held(id).is_some()
            || self.game_page.move_in_progress(id);
        Some(Removal {
            id,
            local,
            busy,
            title: &card.title,
            bytes: if local {
                None
            } else {
                variant.map_or(card.size_bytes, |v| v.size_bytes)
            },
            approximate: !local && variant.map_or(card.size_approximate, |v| v.size_approximate),
        })
    }

    pub(crate) fn removal_armed(&self, targets: &[Removal<'_>]) -> bool {
        self.is_confirm_armed(CONFIRM)
            && self
                .lib
                .confirmed_removals
                .iter()
                .map(String::as_str)
                .eq(targets.iter().map(|t| t.id))
    }

    pub(crate) fn removal_answer(&self, cards: &[&Game]) -> Option<&Answer> {
        let results = &self.lib.removal_results;
        if results.is_empty() {
            return None;
        }
        let mut ids = cards
            .iter()
            .map(|card| self.selected_variant(card).map_or(&card.id, |v| &v.id));
        for id in ids.clone() {
            if let Some(result) = results.get(id)
                && let Some(failure) = &result.failure
                && self.answers.get(&result.batch).is_some()
            {
                return Some(failure);
            }
        }
        let first = results.get(ids.clone().next()?)?;
        let answer = self.answers.get(&first.batch)?;
        if first.count != cards.len() || !matches!(answer, Answer::Done(_)) {
            return None;
        }
        let mut seen = HashSet::new();
        ids.all(|id| {
            seen.insert(id)
                && results
                    .get(id)
                    .is_some_and(|result| result.batch == first.batch)
        })
        .then_some(answer)
    }

    pub(crate) fn expire_removal_results(&mut self) {
        self.lib
            .removal_results
            .retain(|_, result| self.answers.get(&result.batch).is_some());
    }

    pub(crate) fn cancel_removal_confirmation(&mut self) {
        self.game_page.picked_games_changed();
        self.lib.confirmed_removals.clear();
        if self.is_confirm_armed(CONFIRM) {
            self.disarm_confirm();
        }
    }

    pub(crate) fn bulk_uninstall_picked(&mut self, tx: &mut Tx) {
        if !self.lib.selecting || !self.library_all_games || tx.key_repeat() {
            return;
        }
        let (games, _) = self.picked_visible_games();
        let Some(targets) = games
            .into_iter()
            .map(|game| self.removal_target(game))
            .collect::<Option<Vec<_>>>()
        else {
            self.disarm_confirm();
            return;
        };
        let mut seen = HashSet::new();
        if targets.is_empty() || targets.iter().any(|t| t.busy || !seen.insert(t.id)) {
            self.disarm_confirm();
            return;
        }
        if !self.removal_armed(&targets) {
            self.lib.confirmed_removals = targets.iter().map(|t| t.id.to_owned()).collect();
            for id in &self.lib.confirmed_removals {
                self.lib.removal_results.remove(id);
            }
            self.arm_confirm_key(CONFIRM, tx);
            return;
        }
        let ids: Vec<_> = targets
            .into_iter()
            .map(|t| (t.id.to_owned(), t.title.to_owned(), t.local))
            .collect();
        self.disarm_confirm();
        self.lib.confirmed_removals.clear();
        #[cfg(windows)]
        self.start_removals(ids);
        #[cfg(not(windows))]
        let _ = ids;
    }

    #[cfg(windows)]
    fn start_removals(&mut self, ids: Vec<(String, String, bool)>) {
        let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) else {
            return;
        };
        let generation = self.rpc_generation;
        #[cfg(test)]
        let updates = self.test_host_updates.clone();
        for (id, _, _) in &ids {
            self.game_page.pending_tasks.insert(id.clone(), "uninstall");
        }
        std::thread::spawn(move || {
            let mut results = HashMap::new();
            let mut handoff = false;
            let mut queued = false;
            for (id, title, local) in &ids {
                let verb = if *local { "remove" } else { "uninstall" };
                let fallback = || format!("Exo couldn’t {verb} {title}. Try again.");
                let result = match rpc.call_blocking::<_, UninstallResponse>(
                    METHOD_GAME_UNINSTALL,
                    &json!({ "id": id }),
                    std::time::Duration::from_secs(120),
                ) {
                    Ok(r) if r.ok || r.handoff_only => {
                        handoff |= r.handoff_only;
                        queued |= r.queued;
                        Ok(())
                    }
                    Ok(r) => Err(Answer::failed(
                        "Couldn't uninstall",
                        r.message
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(fallback),
                    )),
                    Err(_) => Err(Answer::failed("Couldn't uninstall", fallback())),
                };
                results.insert(id.clone(), result);
                if rpc.is_closed() {
                    for (unfinished, _, _) in &ids {
                        results.entry(unfinished.clone()).or_insert_with(|| {
                            Err(Answer::failed(
                                "Couldn't uninstall",
                                "Connection lost. Try again.",
                            ))
                        });
                    }
                    break;
                }
            }
            let finish = move |s: &mut AppState| {
                if s.rpc_generation != generation || s.rpc.is_none() {
                    return;
                }
                for (id, _, _) in &ids {
                    s.game_page.pending_tasks.remove(id);
                }
                let failure = ids
                    .iter()
                    .find_map(|(id, _, _)| results.get(id)?.as_ref().err());
                let answer = if let Some(err) = failure {
                    err.clone()
                } else if handoff {
                    Answer::done("Finish in the store")
                } else if queued {
                    Answer::done("Uninstall queued")
                } else if ids.iter().all(|(_, _, local)| *local) {
                    Answer::done("Removed")
                } else {
                    Answer::done("Uninstalled")
                };
                s.lib.removal_seq = s.lib.removal_seq.wrapping_add(1);
                let key = format!("{CONFIRM}:{}", s.lib.removal_seq);
                let batch = std::sync::Arc::<str>::from(key.as_str());
                for (id, result) in results {
                    s.lib.removal_results.insert(
                        id,
                        Outcome {
                            batch: batch.clone(),
                            count: ids.len(),
                            failure: result.err(),
                        },
                    );
                }
                s.answers.stage(key, answer);
                s.refresh_library();
            };
            #[cfg(test)]
            if let Some(queue) = updates {
                queue
                    .lock()
                    .expect("test_host_updates")
                    .push(Box::new(finish));
                return;
            }
            handle.update(move |s, _| finish(s));
        });
    }
}
