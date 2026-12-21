use super::*;

impl AppState {
    pub fn music_start_new_playlist(&mut self, track_uri: Option<String>) {
        let return_focus = match &self.media.music_menu {
            Some(MusicMenu::LibraryCreate) => Some("music-lib-create".to_string()),
            Some(MusicMenu::TrackMore { anchor_key, .. }) => Some(anchor_key.clone()),
            Some(MusicMenu::LibraryRow { anchor_key, .. }) => Some(anchor_key.clone()),
            Some(MusicMenu::PageMore { anchor_key }) => Some(anchor_key.clone()),
            _ => Some("music-lib-create".to_string()),
        };
        self.media.music_menu = None;
        let folder = self.media.music_folder_stack.last().map(|f| f.uri.clone());
        let owned_count = self
            .media
            .music_library
            .iter()
            .filter(|c| c.owned && c.kind == "playlist")
            .count();
        if let Some(auto_name) = self.media.music_service.new_playlist_name(owned_count) {
            let service = self.media.music_service;
            let Some(act_method) = service.act_method() else {
                return;
            };
            let mut body = json!({ "name": auto_name });
            if let Some(ref f) = folder {
                body["context"] = json!(f);
            }
            if let Some(ref t) = track_uri {
                body["uri"] = json!(t);
            }
            let params = encode_act_params(service, "createPlaylist", body);
            let open_after = track_uri.is_none();
            #[cfg(windows)]
            if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
                rpc.call::<_, PlayerActReply>(act_method, &params, move |res| {
                    handle.update(move |s, _| {
                        if s.media.music_service != service {
                            return;
                        }
                        match res {
                            Ok(r) if r.ok => {
                                s.music_bump_revision();
                                if open_after && let Some(uri) = r.uri.filter(|u| !u.is_empty()) {
                                    s.music_open_nav(MusicNav::Collection {
                                        uri,
                                        kind: "playlist".into(),
                                        title: auto_name,
                                        edit: true,
                                    });
                                }
                            }
                            other => {
                                let msg = other.ok().and_then(|r| r.message);
                                s.media.music_library_failed = Some(non_empty_msg(msg, || {
                                    format!(
                                        "{} couldn’t create a playlist. Try again.",
                                        service.label()
                                    )
                                }));
                            }
                        }
                    });
                });
            }
            #[cfg(not(windows))]
            let _ = (act_method, params, open_after);
        } else {
            let privacy =
                (self.media.music_service == MusicService::YouTube).then(|| "PRIVATE".to_string());
            self.media.music_playlist_sheet = Some(PlaylistSheetState {
                uri: None,
                orig_title: String::new(),
                orig_desc: String::new(),
                orig_privacy: privacy.clone(),
                name_edit: TextEdit::new(""),
                desc_edit: TextEdit::new(""),
                privacy,
                image_url: String::new(),
                cover_data_url: None,
                cover_preview: None,
                track_uri,
                folder_uri: folder,
                return_focus,
                busy: false,
                error: None,
            });
        }
    }

    pub fn music_open_edit_playlist_sheet(
        &mut self,
        uri: String,
        title: String,
        description: String,
        privacy: Option<String>,
        image_url: String,
    ) {
        let return_focus = match &self.media.music_menu {
            Some(MusicMenu::PageMore { anchor_key }) => Some(anchor_key.clone()),
            Some(MusicMenu::LibraryRow { anchor_key, .. }) => Some(anchor_key.clone()),
            _ => Some("music-page-more-btn".to_string()),
        };
        self.media.music_menu = None;
        self.media.music_playlist_sheet = Some(PlaylistSheetState {
            uri: Some(uri),
            orig_title: title.clone(),
            orig_desc: description.clone(),
            orig_privacy: privacy.clone(),
            name_edit: TextEdit::new(&title),
            desc_edit: TextEdit::new(&description),
            privacy,
            image_url,
            cover_data_url: None,
            cover_preview: None,
            track_uri: None,
            folder_uri: None,
            return_focus,
            busy: false,
            error: None,
        });
    }

    pub fn music_playlist_sheet_pick_file(&mut self, bytes: Vec<u8>) {
        let Some(ref mut sheet) = self.media.music_playlist_sheet else {
            return;
        };
        sheet.error = None;
        match validate_cover_image(&bytes) {
            Ok(data_url) => {
                sheet.cover_data_url = Some(data_url);
                if let Some(cache) = self.image_cache.as_ref() {
                    sheet.cover_preview = Some(cache.load_scaled(bytes, 176.0, 1.5));
                }
            }
            Err(msg) => {
                sheet.error = Some(msg.into());
            }
        }
    }

    pub fn music_playlist_sheet_save(&mut self) {
        let Some(sheet) = self.media.music_playlist_sheet.as_mut() else {
            return;
        };
        let name = sheet.name_edit.text.trim().to_string();
        if name.is_empty() || sheet.busy {
            return;
        }
        let desc = sheet.desc_edit.text.trim().to_string();
        let privacy = sheet.privacy.clone();
        let cover = sheet.cover_data_url.clone();
        let creating = sheet.uri.is_none();
        let existing_uri = sheet.uri.clone();
        let track_uri = sheet.track_uri.clone();
        let folder_uri = sheet.folder_uri.clone();
        let changed = creating
            || name != sheet.orig_title
            || desc != sheet.orig_desc
            || privacy != sheet.orig_privacy;
        sheet.error = None;

        let service = self.media.music_service;
        let Some(act_method) = service.act_method() else {
            return;
        };

        if !changed && cover.is_none() {
            self.media.music_playlist_sheet = None;
            return;
        }
        if self.status == HostStatus::Standalone {
            self.media.music_playlist_sheet = None;
            return;
        }

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            if let Some(sheet) = self.media.music_playlist_sheet.as_mut() {
                sheet.busy = true;
            }
            let finish_cover = move |rpc_c: std::sync::Arc<exo_rpc::RpcClient>,
                                     handle_c: UiHandle,
                                     target_uri: Option<String>,
                                     cover_opt: Option<String>| {
                if let (Some(u), Some(img)) = (target_uri, cover_opt) {
                    let params = encode_act_params(
                        service,
                        "playlistImage",
                        json!({ "uri": u, "image": img }),
                    );
                    rpc_c.call::<_, PlayerActReply>(act_method, &params, move |res| {
                        handle_c.update(move |s, _| {
                            if let Ok(ref r) = res
                                && r.ok
                            {
                                s.media.music_playlist_sheet = None;
                                s.music_bump_revision();
                            } else if let Some(ref mut sh) = s.media.music_playlist_sheet {
                                sh.busy = false;
                                sh.error =
                                    Some(non_empty_msg(res.ok().and_then(|r| r.message), || {
                                        format!(
                                            "{} couldn’t update the playlist picture. Try again.",
                                            service.label()
                                        )
                                    }));
                            }
                        });
                    });
                } else {
                    handle_c.update(move |s, _| {
                        s.media.music_playlist_sheet = None;
                        s.music_bump_revision();
                    });
                }
            };

            if !changed {
                finish_cover(rpc, handle, existing_uri, cover);
                return;
            }

            let action = if creating {
                "createPlaylist"
            } else {
                "editPlaylist"
            };
            let mut body = json!({ "name": name, "description": desc });
            if let Some(p) = privacy {
                body["privacy"] = json!(p);
            }
            if creating {
                if let Some(t) = track_uri {
                    body["uri"] = json!(t);
                }
                if let Some(f) = folder_uri {
                    body["context"] = json!(f);
                }
            } else if let Some(ref u) = existing_uri {
                body["uri"] = json!(u);
            }
            let params = encode_act_params(service, action, body);
            let rpc2 = rpc.clone();
            rpc.call::<_, PlayerActReply>(act_method, &params, move |res| match res {
                Ok(r) if r.ok => {
                    let target_uri = if creating { r.uri } else { existing_uri };
                    finish_cover(rpc2, handle, target_uri, cover);
                }
                other => {
                    let msg = non_empty_msg(other.ok().and_then(|r| r.message), || {
                        format!(
                            "{} couldn’t save playlist changes. Try again.",
                            service.label()
                        )
                    });
                    handle.update(move |s, _| {
                        if let Some(ref mut sh) = s.media.music_playlist_sheet {
                            sh.busy = false;
                            sh.error = Some(msg);
                        }
                    });
                }
            });
        }
        #[cfg(not(windows))]
        let _ = (act_method, existing_uri, track_uri, folder_uri, cover);
    }
}
