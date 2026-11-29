use exo_rpc::anticheat::AntiCheatClass;
use exo_stores::downloader::DownloadThrottle;
use exo_stores::security::{StoreGamePolicy, extract_url_host};
use exo_stores::webview_fallback::{StoreExecutionRoute, StoreOperation, route_store_operation};
use std::sync::Arc;

const RUNNING_GAME_THROTTLE_BPS: u64 = 8 * 1024 * 1024;

const ALLOWED_EXTERNAL_BROWSER_HOSTS: &[&str] = &[
    "gg.deals",
    "gog.com",
    "cheapshark.com",
    "ubisoft.com",
    "ubi.com",
    "open.spotify.com",
    "music.apple.com",
    "music.youtube.com",
];

const ALLOWED_OFFER_HANDOFF_HOSTS: &[&str] =
    &["gog.com", "cheapshark.com", "ubisoft.com", "ubi.com"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalUrlDecision {
    OpenBrowser(String),
    OpenWebSurface { title: String, url: String },
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn validate_https_host_in(url: &str, allowed: &[&str]) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err(format!("Disallowed URL scheme: {url}"));
    }
    let host = extract_url_host(url).ok_or_else(|| format!("Invalid URL host: {url}"))?;
    if allowed.iter().any(|d| host_matches(&host, d)) {
        Ok(host)
    } else {
        Err(format!("Host '{host}' is not allowed"))
    }
}

#[derive(Debug, Clone, Default)]
pub struct NativeStoreEngineBridge {
    pub download_throttle: Arc<DownloadThrottle>,
}

impl NativeStoreEngineBridge {
    pub fn route_store_page(
        &self,
        op: StoreOperation,
        store_label: &str,
        url: Option<&str>,
    ) -> Result<StoreExecutionRoute, String> {
        route_store_operation(op, store_label, url)
    }

    pub fn route_offer_url(
        &self,
        store_label: &str,
        url: &str,
    ) -> Result<ExternalUrlDecision, String> {
        match self.route_store_page(StoreOperation::DrmCheckoutPage, store_label, Some(url)) {
            Ok(StoreExecutionRoute::SharedLazyWebView2(req)) => {
                Ok(ExternalUrlDecision::OpenWebSurface {
                    title: req.title().to_string(),
                    url: req.url().to_string(),
                })
            }
            Ok(StoreExecutionRoute::NativeRust) => {
                Ok(ExternalUrlDecision::OpenBrowser(url.to_string()))
            }
            Err(route_err) => {
                if validate_https_host_in(url, ALLOWED_OFFER_HANDOFF_HOSTS).is_ok() {
                    Ok(ExternalUrlDecision::OpenBrowser(url.to_string()))
                } else {
                    Err(route_err)
                }
            }
        }
    }

    pub fn validate_external_url(&self, url: &str) -> Result<String, String> {
        match self.route_store_page(StoreOperation::DrmCheckoutPage, "Store", Some(url)) {
            Ok(StoreExecutionRoute::SharedLazyWebView2(req)) => Ok(req.url().to_string()),
            Ok(StoreExecutionRoute::NativeRust) => Ok(url.to_string()),
            Err(route_err) => {
                if validate_https_host_in(url, ALLOWED_EXTERNAL_BROWSER_HOSTS).is_ok() {
                    Ok(url.to_string())
                } else {
                    Err(route_err)
                }
            }
        }
    }

    pub fn sync_running_game_throttle(
        &self,
        running_classes: impl IntoIterator<Item = AntiCheatClass>,
    ) {
        let mut any_running = false;
        let mut pause = false;
        let mut min_cap: Option<u64> = None;

        for cls in running_classes {
            any_running = true;
            let pol = StoreGamePolicy::for_class(cls);
            if pol.pause_downloads_while_running {
                pause = true;
            } else {
                min_cap = Some(match min_cap {
                    Some(cur) => cur.min(RUNNING_GAME_THROTTLE_BPS),
                    None => RUNNING_GAME_THROTTLE_BPS,
                });
            }
        }

        if !any_running {
            self.download_throttle.set_game_running(false, 0);
        } else if pause {
            self.download_throttle.set_game_running(true, 0);
        } else {
            self.download_throttle
                .set_game_running(true, min_cap.unwrap_or(RUNNING_GAME_THROTTLE_BPS));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;

    #[test]
    fn native_store_engine_routes_drm_and_rejects_disallowed_urls() {
        let bridge = NativeStoreEngineBridge::default();
        assert_eq!(
            bridge
                .route_store_page(StoreOperation::LibraryScan, "Steam", None)
                .unwrap(),
            StoreExecutionRoute::NativeRust
        );

        let route = bridge
            .route_store_page(
                StoreOperation::DrmCheckoutPage,
                "Steam Store",
                Some("https://store.steampowered.com/app/730/"),
            )
            .unwrap();
        assert!(matches!(route, StoreExecutionRoute::SharedLazyWebView2(_)));

        assert_eq!(
            bridge
                .route_offer_url("Steam", "https://store.steampowered.com/app/730/")
                .unwrap(),
            ExternalUrlDecision::OpenWebSurface {
                title: "Steam".into(),
                url: "https://store.steampowered.com/app/730/".into(),
            }
        );
        assert_eq!(
            bridge
                .route_offer_url("GOG", "https://www.gog.com/en/game/cyberpunk_2077")
                .unwrap(),
            ExternalUrlDecision::OpenBrowser("https://www.gog.com/en/game/cyberpunk_2077".into())
        );
        assert!(
            bridge
                .route_offer_url("Evil", "https://evil.example/checkout")
                .is_err()
        );
        assert!(
            bridge
                .route_offer_url("Bad", "javascript:alert(1)")
                .is_err()
        );

        assert_eq!(
            bridge
                .validate_external_url("https://gg.deals/game/cyberpunk-2077/")
                .unwrap(),
            "https://gg.deals/game/cyberpunk-2077/"
        );
        assert!(
            bridge
                .validate_external_url("http://gg.deals/game/cyberpunk-2077/")
                .is_err()
        );
        assert!(
            bridge
                .validate_external_url("https://evil.example/phish")
                .is_err()
        );
    }

    #[test]
    fn running_game_throttle_uses_strictest_policy_across_all_running_games() {
        let bridge = NativeStoreEngineBridge::default();

        bridge.sync_running_game_throttle([AntiCheatClass::OfflineAntiCheat]);
        assert!(
            !bridge
                .download_throttle
                .paused_for_game
                .load(Ordering::SeqCst)
        );
        assert_eq!(
            bridge
                .download_throttle
                .max_bytes_per_sec
                .load(Ordering::SeqCst),
            RUNNING_GAME_THROTTLE_BPS
        );

        bridge.sync_running_game_throttle([
            AntiCheatClass::OfflineAntiCheat,
            AntiCheatClass::Unknown,
        ]);
        assert!(
            bridge
                .download_throttle
                .paused_for_game
                .load(Ordering::SeqCst)
        );
        assert_eq!(
            bridge
                .download_throttle
                .max_bytes_per_sec
                .load(Ordering::SeqCst),
            0
        );

        bridge.sync_running_game_throttle([
            AntiCheatClass::OfflineAntiCheat,
            AntiCheatClass::CompetitivePvpOnline,
        ]);
        assert!(
            bridge
                .download_throttle
                .paused_for_game
                .load(Ordering::SeqCst)
        );

        bridge.sync_running_game_throttle([
            AntiCheatClass::OfflineAntiCheat,
            AntiCheatClass::OnlineNonCompetitivePve,
        ]);
        assert!(
            bridge
                .download_throttle
                .paused_for_game
                .load(Ordering::SeqCst)
        );

        bridge.sync_running_game_throttle(None);
        assert!(
            !bridge
                .download_throttle
                .paused_for_game
                .load(Ordering::SeqCst)
        );
        assert_eq!(
            bridge
                .download_throttle
                .max_bytes_per_sec
                .load(Ordering::SeqCst),
            0
        );
    }
}
