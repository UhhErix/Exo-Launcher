use super::*;

impl AppState {
    pub(crate) fn retire_store_requests(&mut self) {
        self.wp4.store_read = self.wp4.store_read.wrapping_add(1);
        self.wp4.account_read = self.wp4.account_read.wrapping_add(1);
        self.wp4.steam_read = self.wp4.steam_read.wrapping_add(1);
        self.wp4.store_check_busy = false;
        self.wp4.pending_store_check = 0;
        self.wp4.store_check_copy = None;
        self.wp4.store_list_loading = false;
        self.wp4.store_list_error = None;
        self.wp4.stores.clear();
        self.wp4.store_accounts = None;
        self.wp4.store_accounts_failed = false;
        self.wp4.steam_account_failed = false;
        self.wp4.store_busy.clear();
        self.wp4.store_notes.clear();
        self.wp4.get_store_menu_open = false;
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.account_busy_store = None;
        self.wp4.account_line.clear();
        self.wp4.account_error.clear();
        self.wp4.epic_removing_key = None;
        self.wp4.epic_confirm_remove = None;
        self.wp4.epic_remove_error = None;
        self.wp4.steam_offline_pending = None;
        self.wp4.steam_offline_line = None;
        self.wp4.steam_offline_error = None;
        self.wp4.steam_account = None;
        self.wp4.steam_panel_open = false;
        self.wp4.steam_user = TextEdit::new("");
        self.clear_steam_challenge();
    }

    pub fn wp4_load_stores_matrix(&mut self) {
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.wp4.store_read = self.wp4.store_read.wrapping_add(1);
            let read = self.wp4.store_read;
            let recovery = self.wp4.pending_store_check;
            self.wp4.store_list_loading = true;
            self.wp4.store_list_error = None;
            self.call_current_host::<Vec<StoreStatus>, _>(
                METHOD_STORES_MATRIX,
                json!({}),
                move |s, result| {
                    if read != s.wp4.store_read {
                        return;
                    }
                    s.wp4.store_list_loading = false;
                    match result {
                        Ok(list) => s.apply_settings_stores(list),
                        Err(_) if recovery == 0 || s.wp4.pending_store_check == recovery => {
                            s.wp4.store_list_error =
                                Some("Couldn’t read the store list. Choose Check again.".into());
                        }
                        Err(_) => {}
                    }
                    s.settle_late_store_check();
                    if s.wp4.pending_store_check != 0 {
                        s.wp4.store_check_copy =
                            Some("Couldn’t finish checking stores. Choose Check again.".into());
                    }
                },
            );
        }
    }

    fn apply_settings_stores(&mut self, list: Vec<StoreStatus>) {
        let prior = self.wp4.stores.first().map_or(0, |row| row.check_sequence);
        if let Some(first) = list.first()
            && first.check_sequence < prior
        {
            return;
        }
        if self.wp4.steam_panel_open
            && !list
                .iter()
                .any(|row| row.store == "steam" && is_present_store(row))
        {
            self.wp4_steam_close_panel();
        }
        self.wp4.stores = list;
    }

    pub(crate) fn settle_late_store_check(&mut self) {
        let pending = self.wp4.pending_store_check;
        if pending == 0 {
            return;
        }
        let visible = self.wp4.stores.first().map_or(0, |row| row.check_sequence);
        if self
            .lib
            .store_status
            .first()
            .is_some_and(|row| row.check_sequence >= pending && row.check_sequence > visible)
        {
            self.apply_settings_stores(self.lib.store_status.clone());
        } else if visible < pending {
            return;
        }
        self.wp4.pending_store_check = 0;
        self.wp4.store_check_copy = None;
        self.wp4.store_list_error = None;
        self.feedback.component = None;
    }

    pub fn wp4_check_stores(&mut self) {
        if self.wp4.store_check_busy {
            return;
        }
        self.wp4.store_check_busy = true;
        let retry = std::mem::take(&mut self.wp4.pending_store_check);
        self.wp4.store_check_copy = None;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.call_current_host::<StoreLocalCheck, _>(
                METHOD_STORES_CHECK,
                json!({"retrySequence":retry}),
                |s, result| {
                    s.wp4.store_check_busy = false;
                    s.wp4_load_store_accounts();
                    s.wp4_load_steam_account();
                    match result {
                        Ok(check) if check.state == "pending" && check.check_sequence > 0 => {
                            s.wp4.pending_store_check = check.check_sequence;
                            s.wp4.store_check_copy = Some(
                                "Still checking your stores. You can choose Check again.".into(),
                            );
                            s.settle_late_store_check();
                            if s.wp4.pending_store_check != 0 && !s.wp4.store_list_loading {
                                s.wp4_load_stores_matrix();
                            }
                        }
                        Ok(check) if check.state == "complete" || check.state == "partial" => {
                            s.feedback.component = None;
                            s.wp4_load_stores_matrix();
                        }
                        _ => {
                            s.wp4.store_check_copy =
                                Some("Could not check the stores. Try again.".into())
                        }
                    }
                },
            );
            return;
        }
        let _ = retry;
        self.wp4.store_check_busy = false;
    }

    pub fn wp4_connect_store(&mut self, store: String, display_name: String) {
        if self.wp4.store_busy.contains_key(&store) {
            return;
        }
        if store == "gog" && self.status == HostStatus::Standalone {
            self.open_web_surface(crate::web_host::WebSurfaceKind::GogSignIn);
            return;
        }
        self.wp4
            .store_busy
            .insert(store.clone(), StoreActionKind::Connect);
        self.wp4.store_notes.remove(&store);
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let st = store.clone();
            self.call_current_host::<StoresAuthReply, _>(
                METHOD_STORES_AUTH,
                json!({ "store": store }),
                move |s, res| {
                    s.wp4.store_busy.remove(&st);
                    match res {
                        Ok(reply) => {
                            if !reply.ok && st == "gog" {
                                s.open_web_surface(crate::web_host::WebSurfaceKind::GogSignIn);
                            }
                            if reply.message.is_some() || !reply.ok {
                                let text = reply.message.unwrap_or_else(|| {
                                    format!("Could not sign in to {display_name}. Try again.")
                                });
                                s.wp4.store_notes.insert(
                                    st.clone(),
                                    StoreNote {
                                        text,
                                        error: !reply.ok,
                                    },
                                );
                            }
                            if reply.ok {
                                s.wp4_load_stores_matrix();
                                s.wp4_load_store_accounts();
                            }
                        }
                        Err(err) => {
                            eprintln!("exo-ui: connect store {st} failed: {err}");
                            s.wp4.store_notes.insert(
                                st,
                                StoreNote {
                                    text: format!(
                                        "Exo couldn’t sign in to {display_name}. Try again."
                                    ),
                                    error: true,
                                },
                            );
                        }
                    }
                },
            );
            return;
        }
        self.wp4.store_busy.remove(&store);
    }

    pub fn wp4_open_store(&mut self, store: String, display_name: String) {
        if self.wp4.store_busy.contains_key(&store) {
            return;
        }
        if store == "microsoft-store" {
            self.wp4_open_url("ms-windows-store://home");
            return;
        }
        self.wp4
            .store_busy
            .insert(store.clone(), StoreActionKind::Open);
        self.wp4.store_notes.remove(&store);
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let st = store.clone();
            self.call_current_host::<ActionResult, _>(
                METHOD_SHELL_SHOW_STORE,
                json!({ "store": store }),
                move |s, res| {
                    s.wp4.store_busy.remove(&st);
                    match res {
                        Ok(reply) if !reply.ok => {
                            s.wp4.store_notes.insert(
                                st,
                                StoreNote {
                                    text: reply.message.unwrap_or_else(|| {
                                        format!("Exo couldn’t open {display_name}. Try again.")
                                    }),
                                    error: true,
                                },
                            );
                        }
                        Err(err) => {
                            eprintln!("exo-ui: open store {st} failed: {err}");
                            s.wp4.store_notes.insert(
                                st,
                                StoreNote {
                                    text: format!("Exo couldn’t open {display_name}. Try again."),
                                    error: true,
                                },
                            );
                        }
                        Ok(_) => {}
                    }
                },
            );
            return;
        }
        self.wp4.store_busy.remove(&store);
    }

    pub fn wp4_load_store_accounts(&mut self) {
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.wp4.account_read = self.wp4.account_read.wrapping_add(1);
            let read = self.wp4.account_read;
            self.call_current_host::<StoreAccounts, _>(
                METHOD_ACCOUNTS_LIST,
                json!({}),
                move |s, result| {
                    if read != s.wp4.account_read {
                        return;
                    }
                    let accounts = result.ok().filter(|reply| reply.ok);
                    if accounts != s.wp4.store_accounts {
                        s.wp4.account_menu_store = None;
                        s.wp4.account_menu_confirm_id = None;
                        s.wp4.epic_confirm_remove = None;
                    }
                    s.wp4.store_accounts_failed = accounts.is_none();
                    s.wp4.store_accounts = accounts;
                },
            );
        }
    }

    pub fn wp4_run_store_account_action(
        &mut self,
        store: String,
        method: &'static str,
        params: Value,
        progress_line: Option<String>,
    ) {
        if self.wp4.account_busy_store.is_some() {
            return;
        }
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.account_busy_store = Some(store.clone());
        self.wp4.account_error.remove(&store);
        if let Some(line) = progress_line {
            self.wp4.account_line.insert(store.clone(), line);
        }
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let st = store.clone();
            self.call_current_host::<ActionResult, _>(method, params, move |s, res| {
                s.wp4.account_busy_store = None;
                match res {
                    Ok(reply) if reply.ok => {
                        if let Some(msg) = reply.message {
                            s.wp4.account_line.insert(st.clone(), msg);
                        } else {
                            s.wp4.account_line.remove(&st);
                        }
                    }
                    Ok(reply) => {
                        s.wp4.account_line.remove(&st);
                        s.wp4.account_error.insert(
                            st.clone(),
                            reply.message.unwrap_or_else(|| {
                                format!("Could not change the {st} account. Try again.")
                            }),
                        );
                    }
                    Err(err) => {
                        eprintln!("exo-ui: store account action {method} on {st} failed: {err}");
                        s.wp4.account_line.remove(&st);
                        s.wp4.account_error.insert(
                            st.clone(),
                            format!("Couldn’t change the {st} account. Try again."),
                        );
                    }
                }
                s.wp4_load_store_accounts();
                s.wp4_load_stores_matrix();
            });
            return;
        }
        let _ = (method, params);
        self.wp4.account_busy_store = None;
    }

    pub fn wp4_epic_remove_added(&mut self, key: String) {
        if self.wp4.epic_removing_key.is_some() {
            return;
        }
        self.wp4.epic_confirm_remove = None;
        self.wp4.epic_removing_key = Some(key.clone());
        self.wp4.epic_remove_error = None;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            let k = key.clone();
            self.call_current_host::<ActionResult, _>(
                METHOD_ACCOUNTS_EPIC_REMOVE,
                json!({ "key": key }),
                move |s, res| {
                    s.wp4.epic_removing_key = None;
                    match res {
                        Ok(r) if !r.ok => {
                            s.wp4.epic_remove_error = Some((
                                k,
                                r.message.unwrap_or_else(|| {
                                    "Could not remove that account. Try again.".into()
                                }),
                            ));
                        }
                        Err(err) => {
                            eprintln!("exo-ui: remove epic account failed: {err}");
                            s.wp4.epic_remove_error =
                                Some((k, "Couldn’t remove that account. Try again.".into()));
                        }
                        Ok(_) => {}
                    }
                    s.wp4_load_store_accounts();
                },
            );
            return;
        }
        self.wp4.epic_removing_key = None;
    }

    pub fn wp4_load_steam_account(&mut self) {
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.wp4.steam_read = self.wp4.steam_read.wrapping_add(1);
            let read = self.wp4.steam_read;
            self.call_current_host::<SteamAccountReply, _>(
                METHOD_STEAM_ACCOUNT,
                json!({}),
                move |s, res| {
                    if read == s.wp4.steam_read {
                        s.wp4.steam_account_failed = res.is_err();
                        let next = res.ok();
                        if next != s.wp4.steam_account
                            && s.wp4.account_menu_store.as_deref() == Some("steam")
                        {
                            s.wp4.account_menu_store = None;
                            s.wp4.account_menu_confirm_id = None;
                        }
                        s.wp4.steam_account = next;
                    }
                },
            );
        }
    }

    fn clear_steam_challenge(&mut self) {
        self.wp4.steam_sign_in_request = self.wp4.steam_sign_in_request.wrapping_add(1);
        self.wp4.steam_step = None;
        self.wp4.steam_poll_at = None;
        self.wp4.steam_busy = false;
        self.wp4.steam_pass = TextEdit::new("").secure();
        self.wp4.steam_guard.clear();
    }

    pub fn wp4_steam_begin_sign_in(&mut self) {
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.steam_panel_open = true;
        self.wp4.steam_mode = SteamSignInMode::Qr;
        self.wp4_steam_start_qr();
    }

    pub fn wp4_steam_close_panel(&mut self) {
        self.wp4.steam_panel_open = false;
        self.wp4.steam_user = TextEdit::new("");
        self.clear_steam_challenge();
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_STEAM_SIGN_IN_CANCEL, &json!({}), |_| {});
        }
    }

    pub fn wp4_steam_switch_mode(&mut self, mode: SteamSignInMode) {
        self.wp4.steam_mode = mode;
        match mode {
            SteamSignInMode::Password => {
                self.clear_steam_challenge();
                #[cfg(windows)]
                if let Some(rpc) = self.rpc.clone() {
                    rpc.call_raw(METHOD_STEAM_SIGN_IN_CANCEL, &json!({}), |_| {});
                }
            }
            SteamSignInMode::Qr => self.wp4_steam_start_qr(),
        }
    }

    fn steam_sign_in_step(&mut self, method: &'static str, params: Value) {
        if !self.wp4.steam_panel_open || self.wp4.steam_busy {
            return;
        }
        self.wp4.steam_poll_at = None;
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.wp4.steam_busy = true;
            self.wp4.steam_sign_in_request = self.wp4.steam_sign_in_request.wrapping_add(1);
            let request = self.wp4.steam_sign_in_request;
            self.call_current_host(method, params, move |s, res| {
                if s.wp4.steam_panel_open && request == s.wp4.steam_sign_in_request {
                    s.wp4_steam_settle(res);
                }
            });
            return;
        }
        let _ = (method, params);
        self.wp4_steam_settle(Err("Disconnected".into()));
    }

    pub fn wp4_steam_start_qr(&mut self) {
        self.clear_steam_challenge();
        self.steam_sign_in_step(METHOD_STEAM_SIGN_IN_QR, json!({}));
    }

    pub fn wp4_steam_poll(&mut self) {
        self.steam_sign_in_step(METHOD_STEAM_SIGN_IN_POLL, json!({}));
    }

    pub fn wp4_steam_submit_password(&mut self) {
        if self.wp4.steam_mode != SteamSignInMode::Password
            || self.wp4.steam_busy
            || !self.wp4.steam_panel_open
        {
            return;
        }
        let account = self.wp4.steam_user.text.trim().to_string();
        let password = std::mem::take(&mut self.wp4.steam_pass.text);
        self.wp4.steam_pass = TextEdit::new("").secure();
        if account.is_empty() || password.is_empty() {
            return;
        }
        self.steam_sign_in_step(
            METHOD_STEAM_SIGN_IN_PASSWORD,
            json!({ "account": account, "password": password }),
        );
    }

    pub fn wp4_steam_submit_guard(&mut self) {
        if self.wp4.steam_busy
            || self
                .wp4
                .steam_step
                .as_ref()
                .is_none_or(|step| step.state != "guard")
        {
            return;
        }
        let code = self.wp4.steam_guard.value();
        self.wp4.steam_guard.clear();
        if !code.is_empty() {
            self.steam_sign_in_step(METHOD_STEAM_SIGN_IN_GUARD, json!({ "code": code }));
        }
    }

    pub fn wp4_steam_sign_out(&mut self) {
        if self.wp4.account_busy_store.is_some() {
            return;
        }
        self.wp4.account_error.remove("steam");
        self.wp4.steam_read = self.wp4.steam_read.wrapping_add(1);
        self.wp4.account_menu_store = None;
        self.wp4.account_menu_confirm_id = None;
        self.wp4.account_busy_store = Some("steam".into());
        self.wp4
            .account_line
            .insert("steam".into(), "Exo signs out of the Steam library".into());
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.call_current_host::<ActionResult, _>(
                METHOD_STEAM_SIGN_OUT,
                json!({}),
                move |s, res| {
                    s.wp4.account_busy_store = None;
                    s.wp4.account_line.remove("steam");
                    if !matches!(res, Ok(reply) if reply.ok) {
                        s.wp4.account_error.insert(
                            "steam".into(),
                            "Couldn’t sign out of the Steam library. Try again.".into(),
                        );
                    }
                    s.wp4_load_steam_account();
                },
            );
            return;
        }
        self.wp4.account_busy_store = None;
    }

    fn wp4_steam_settle(&mut self, res: Result<SteamSignInStep, String>) {
        self.wp4.steam_busy = false;
        match res {
            Ok(step) if step.state == "done" => {
                self.wp4.steam_panel_open = false;
                self.wp4.steam_user = TextEdit::new("");
                self.clear_steam_challenge();
                self.wp4_load_steam_account();
                self.wp4_load_store_accounts();
                self.wp4_load_stores_matrix();
            }
            Ok(mut step) => {
                if step.state == "waiting" && step.challenge_url.is_none() {
                    step.challenge_url = self
                        .wp4
                        .steam_step
                        .as_ref()
                        .and_then(|prev| prev.challenge_url.clone());
                }
                if step.state == "waiting" || step.state == "approve" {
                    let interval = step.interval_seconds.unwrap_or(5).max(1) as f64;
                    self.wp4.steam_poll_at = Some(self.wp4_now_secs() + interval);
                } else {
                    self.wp4.steam_poll_at = None;
                }
                self.wp4.steam_step = Some(step);
            }
            Err(_) => {
                self.wp4.steam_poll_at = None;
                self.wp4.steam_step = Some(SteamSignInStep {
                    state: "failed".into(),
                    message: Some("Could not start the sign-in. Try again.".into()),
                    ..Default::default()
                });
            }
        }
    }

    pub fn wp4_steam_set_offline(&mut self, offline: bool) {
        if self.wp4.steam_offline_pending.is_some() {
            return;
        }
        self.wp4.steam_offline_pending = Some(offline);
        self.wp4.steam_offline_line = None;
        self.wp4.steam_offline_error = None;
        let fallback = if offline {
            "Could not turn on offline mode. Try again."
        } else {
            "Could not turn off offline mode. Try again."
        };
        #[cfg(windows)]
        if self.rpc.is_some() && self.handle.is_some() {
            self.call_current_host::<ActionResult, _>(
                METHOD_STEAM_SET_OFFLINE,
                json!({ "offline": offline }),
                move |s, res| {
                    s.wp4.steam_offline_pending = None;
                    match res {
                        Ok(reply) if reply.ok => {
                            s.wp4.steam_offline_line = reply.message;
                        }
                        Ok(reply) => {
                            s.wp4.steam_offline_line = None;
                            s.wp4.steam_offline_error =
                                Some(reply.message.unwrap_or_else(|| fallback.into()));
                        }
                        Err(err) => {
                            eprintln!("exo-ui: steam offline toggle failed: {err}");
                            s.wp4.steam_offline_line = None;
                            s.wp4.steam_offline_error = Some(fallback.into());
                        }
                    }
                    s.wp4_load_store_accounts();
                    s.wp4_load_stores_matrix();
                },
            );
            return;
        }
        self.wp4.steam_offline_pending = None;
    }
}
