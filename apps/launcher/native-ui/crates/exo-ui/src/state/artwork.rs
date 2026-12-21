use super::*;

pub(super) const ART_SETTLE_POLL_SECS: f64 = 0.12;
pub(super) const ART_UPLOAD_LOOKS: u8 = 50;
const LOGO_LIGHT_MAX: usize = 64;

fn remote_url_fail_key(canonical: &str) -> String {
    format!("rem-url:{canonical}")
}

#[cfg(any(windows, test))]
pub(crate) fn light_logo_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    const LOGO_DARK_LUMA: f32 = 0.22;
    const LOGO_DARK_SHARE: f32 = 0.85;
    const LOGO_LIGHT_WIDTH: u32 = 640;
    let decoded = image::load_from_memory(bytes).ok()?;
    let small = if decoded.width() > LOGO_LIGHT_WIDTH {
        decoded.thumbnail(LOGO_LIGHT_WIDTH, u32::MAX)
    } else {
        decoded
    };
    let mut rgba = small.to_rgba8();
    let (w, h) = rgba.dimensions();
    let total = w.saturating_mul(h);
    let (mut solid, mut dark, mut transparent) = (0u32, 0u32, 0u32);
    for px in rgba.pixels() {
        if px[3] < 128 {
            transparent += 1;
            continue;
        }
        solid += 1;
        let luma = (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32) / 255.0;
        if luma < LOGO_DARK_LUMA {
            dark += 1;
        }
    }
    if solid == 0
        || transparent.saturating_mul(10) < total
        || (dark as f32) < solid as f32 * LOGO_DARK_SHARE
    {
        return None;
    }
    for px in rgba.pixels_mut() {
        px[0] = 255;
        px[1] = 255;
        px[2] = 255;
    }
    Some((w, h, rgba.into_raw()))
}

impl AppState {
    pub fn apply_art_base(&mut self, base: ArtBase) {
        self.art_base = base;
        self.images.borrow_mut().clear();
        self.logo_tone_checked.borrow_mut().clear();
    }

    fn with_art_key<R>(f: impl FnOnce(&mut String) -> R) -> R {
        thread_local! {
            static ART_KEY_BUF: RefCell<String> = RefCell::new(String::with_capacity(128));
        }
        ART_KEY_BUF.with(|buf| {
            let mut key = buf.borrow_mut();
            key.clear();
            f(&mut key)
        })
    }

    fn cached_remote_hit(&self, canonical: &str, dim: f32, scale: f32) -> Option<Option<Image>> {
        let cache = self.image_cache.as_ref()?;
        Self::with_art_key(|key| {
            use std::fmt::Write as _;
            let _ = write!(key, "rem:{canonical}@{dim:.0}");
            self.images
                .borrow_mut()
                .get_at_scale(key.as_str(), Some(cache), dim, scale)
        })
    }

    fn art_uploader_alive(&self) -> bool {
        #[cfg(test)]
        if let Some(alive) = self.art_uploader {
            return alive;
        }
        thread_local! {
            static PROBE: (Image, Waker, usize) = {
                let wake: Waker = std::sync::Arc::new(|| {});
                let image = ImageCache::new(wake.clone()).rgba(1, 1, [0u8; 4].to_vec());
                let idle = std::sync::Arc::strong_count(&wake);
                (image, wake, idle)
            };
        }
        PROBE.with(|(image, wake, idle)| {
            image.warm();
            std::sync::Arc::strong_count(wake) > *idle || image.is_resident()
        })
    }

    pub(crate) fn drawable_art(
        &self,
        image: Image,
        pending: Option<&Cell<bool>>,
    ) -> Option<(Image, [u32; 2])> {
        if image.error().is_some() {
            return None;
        }
        if image.is_ready() {
            let size = image.size()?;
            let resident = image.is_resident();
            #[cfg(test)]
            let resident = resident && self.art_uploader != Some(true);
            if size[0].max(size[1]) <= 256
                || image.is_animated()
                || resident
                || !self.art_uploader_alive()
            {
                self.images.borrow_mut().remember_drawable(&image, size);
                return Some((image, size));
            }
            image.warm();
            self.art_upload_waiting.set(true);
        }
        if let Some(pending) = pending {
            pending.set(true);
        }
        let images = self.images.borrow();
        images
            .previous(&image, || image.is_ready() || self.art_uploader_alive())
            .or_else(|| images.preview(&image, self.image_cache.as_ref()?))
    }

    // Larger standalone images can finish decoding before their GPU upload.
    // An atlas-sized preview must stay drawable until that handoff completes.
    fn reusable_art(img: &Image, requested_px: f32) -> bool {
        requested_px > 256.0
            || img.is_resident()
            || img.size().is_some_and(|[w, h]| w.max(h) <= 256)
    }

    pub fn cover_image_sized(&self, game: &Game, max_dim: f32, scale: f32) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        let mut waiting_remote = false;
        for cand in self.lib.portrait_sources(game).iter() {
            if cand.url.starts_with(COVER_CACHE_ORIGIN) {
                let hit = Self::with_art_key(|key| {
                    use std::fmt::Write as _;
                    if (dim - 480.0).abs() < 0.5 {
                        let _ = write!(key, "cov-url:{}", cand.url);
                    } else {
                        let _ = write!(key, "cov-url:{}@{dim:.0}", cand.url);
                    }
                    self.local_file_image_lazy(
                        key.as_str(),
                        || {
                            self.art_base
                                .local_cover_path(&cand.url)
                                .into_iter()
                                .collect()
                        },
                        dim,
                        scale,
                        CacheRoom::Library,
                    )
                });
                if let Some(ready) = hit {
                    return Some(ready);
                }
            } else if cand.url.starts_with("https://") && !waiting_remote {
                if !remote_art::is_allowed_https(&cand.url) {
                    continue;
                }
                let canonical = remote_art::canonical_cache_key_cow(&cand.url);
                if dim < 480.0
                    && let Some(Some(existing)) =
                        self.cached_remote_hit(canonical.as_ref(), 480.0, scale)
                    && existing.error().is_none()
                    && Self::reusable_art(&existing, dim * scale)
                {
                    return Some(existing);
                }
                if let Some(Some(existing)) = self.cached_remote_hit(canonical.as_ref(), dim, scale)
                    && existing.error().is_none()
                {
                    return Some(existing);
                }
                let remote_key = format!("rem:{canonical}@{dim:.0}");
                let url_fail_key = remote_url_fail_key(canonical.as_ref());
                if self.images.borrow().is_failed(&remote_key)
                    || self.images.borrow().is_failed(&url_fail_key)
                {
                    continue;
                }
                if let Some(img) =
                    self.remote_image_in_room(&cand.url, dim, scale, CacheRoom::Library)
                    && img.error().is_none()
                {
                    return Some(img);
                }
                if self.images.borrow().is_failed(&remote_key)
                    || self.images.borrow().is_failed(&url_fail_key)
                {
                    continue;
                }
                waiting_remote = true;
            }
        }
        let san_hit = Self::with_art_key(|san_key| {
            use std::fmt::Write as _;
            if (dim - 480.0).abs() < 0.5 {
                let _ = write!(
                    san_key,
                    "cov-san:{}#{}",
                    game.id,
                    game.art_revision.unwrap_or(0)
                );
            } else {
                let _ = write!(
                    san_key,
                    "cov-san:{}#{}@{dim:.0}",
                    game.id,
                    game.art_revision.unwrap_or(0)
                );
            }
            self.local_file_image_lazy(
                san_key.as_str(),
                || self.art_base.sanitized_portrait_paths(game),
                dim,
                scale,
                CacheRoom::Library,
            )
        });
        if let Some(ok_img) = san_hit {
            return Some(ok_img);
        }
        if waiting_remote {
            return None;
        }
        self.hero_image_direct_sized(game, max_dim, scale)
            .filter(|i| i.error().is_none())
    }

    pub fn remote_image_chain(
        &self,
        urls: &[&str],
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        for &url in urls {
            if !url.starts_with("https://")
                || url.contains(".exo-launcher.local")
                || !remote_art::is_allowed_https(url)
            {
                continue;
            }
            let canonical = remote_art::canonical_cache_key(url);
            let key = format!("rem:{canonical}@{dim:.0}");
            let url_fail_key = remote_url_fail_key(&canonical);
            if self.images.borrow().is_failed(&key) || self.images.borrow().is_failed(&url_fail_key)
            {
                continue;
            }
            if let Some(img) = self.remote_image_in_room(url, dim, scale, room)
                && img.error().is_none()
            {
                return Some(img);
            }
            if self.images.borrow().is_failed(&key) || self.images.borrow().is_failed(&url_fail_key)
            {
                continue;
            }
            return None;
        }
        None
    }

    pub(crate) fn local_file_image(
        &self,
        key: String,
        paths: &[PathBuf],
        dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let mut images = self.images.borrow_mut();
        let mut stage = match images.get(&key, Some(cache)) {
            Some(Some(img)) if img.error().is_none() => return Some(img),
            Some(Some(_)) => images.stage(&key) + 1,
            Some(None) => return None,
            None => 0,
        };
        let check_exists = self.startup_disk_art.get() || paths.len() > 1;
        while let Some(path) = paths.get(stage) {
            if !check_exists || path.is_file() {
                let img = cache.file_scaled_with_limits(
                    path,
                    dim,
                    scale,
                    rune::ImageLimits::new().with_first_frame_only(true),
                );
                if img.error().is_none() {
                    images.insert_staged(key, Some(img.clone()), stage, room, dim, scale);
                    return Some(img);
                }
            }
            stage += 1;
        }
        images.insert_staged(key, None, stage, room, dim, scale);
        None
    }

    pub(crate) fn local_file_image_lazy(
        &self,
        key: &str,
        paths_fn: impl FnOnce() -> Vec<PathBuf>,
        dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let stage = {
            let mut images = self.images.borrow_mut();
            match images.get(key, Some(cache)) {
                Some(Some(img)) if img.error().is_none() => return Some(img),
                Some(Some(_)) => images.stage(key) + 1,
                Some(None) => return None,
                None => 0,
            }
        };
        if self.art_lookup_only.get() {
            return None;
        }
        let paths = paths_fn();
        let mut images = self.images.borrow_mut();
        let mut stage = stage;
        let check_exists = self.startup_disk_art.get() || paths.len() > 1;
        while let Some(path) = paths.get(stage) {
            if !check_exists || path.is_file() {
                let img = cache.file_scaled_with_limits(
                    path,
                    dim,
                    scale,
                    rune::ImageLimits::new().with_first_frame_only(true),
                );
                if img.error().is_none() {
                    images.insert_staged(
                        key.to_owned(),
                        Some(img.clone()),
                        stage,
                        room,
                        dim,
                        scale,
                    );
                    return Some(img);
                }
            }
            stage += 1;
        }
        images.insert_staged(key.to_owned(), None, stage, room, dim, scale);
        None
    }

    pub fn hero_physical_dim(drawn_pt: f32, scale: f32) -> f32 {
        let d = if drawn_pt.is_finite() && drawn_pt > 0.0 {
            drawn_pt
        } else {
            HERO_IMAGE_DIM
        };
        let s = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        bucket_dim((d * s).ceil())
    }

    pub(crate) fn hero_image_direct_sized(
        &self,
        game: &Game,
        max_dim: f32,
        scale: f32,
    ) -> Option<Image> {
        #[cfg(test)]
        if self.hold_hero_art {
            return None;
        }
        let cache = self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let phys_dim = Self::hero_physical_dim(max_dim, scale);
        let rev = game.art_revision.unwrap_or(0);
        const HERO_BUCKETS: [f32; 7] = [256.0, 720.0, 1280.0, 1920.0, 2048.0, 2560.0, 3840.0];
        let usable = |b: f32| b == phys_dim || (phys_dim != 256.0 && b > phys_dim);
        for &b in &HERO_BUCKETS {
            if usable(b) {
                let hit = Self::with_art_key(|key| {
                    use std::fmt::Write as _;
                    let _ = write!(key, "hero:{}#{rev}@{b:.0}", game.id);
                    self.images.borrow_mut().get(key.as_str(), Some(cache))
                });
                if let Some(Some(img)) = hit
                    && img.error().is_none()
                    && (b == phys_dim || (img.is_ready() && Self::reusable_art(&img, phys_dim)))
                {
                    return Some(img);
                }
            }
        }
        let local_hero = Self::with_art_key(|key| {
            use std::fmt::Write as _;
            let _ = write!(key, "hero:{}#{rev}@{phys_dim:.0}", game.id);
            self.local_file_image_lazy(
                key.as_str(),
                || self.art_base.hero_paths(game),
                phys_dim,
                1.0,
                CacheRoom::Library,
            )
        });
        if let Some(ready) = local_hero {
            return Some(ready);
        }
        let steam_hero_2x = game.steam_hero_2x_url();
        let steam_hero = game.steam_hero_url();
        let mut urls: Vec<&str> = Vec::with_capacity(3);
        if let Some(url) = game.hero_url.as_deref() {
            urls.push(url);
        }
        for url in [steam_hero_2x.as_deref(), steam_hero.as_deref()]
            .into_iter()
            .flatten()
        {
            urls.push(url);
        }
        for &url in &urls {
            if !url.starts_with("https://")
                || url.contains(".exo-launcher.local")
                || !remote_art::is_allowed_https(url)
            {
                continue;
            }
            let canonical = remote_art::canonical_cache_key_cow(url);
            for &b in &HERO_BUCKETS {
                if usable(b)
                    && let Some(Some(existing)) =
                        self.cached_remote_hit(canonical.as_ref(), b, scale)
                    && existing.error().is_none()
                    && (b == phys_dim || Self::reusable_art(&existing, phys_dim))
                {
                    return Some(existing);
                }
            }
        }
        self.remote_image_chain(&urls, phys_dim, 1.0, CacheRoom::Library)
    }

    pub(crate) fn cached_banner_preview(&self, game: &Game) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let mut images = self.images.borrow_mut();
        let mut lookup = |prefix_kind: &str, a: &str, rev: Option<u64>| {
            Self::with_art_key(|key| {
                use std::fmt::Write as _;
                let _ = write!(key, "{prefix_kind}:{a}");
                if let Some(r) = rev {
                    let _ = write!(key, "#{r}");
                }
                let base_len = key.len();
                [256, 128, 64, 384, 480].into_iter().find_map(|dim| {
                    key.truncate(base_len);
                    let _ = write!(key, "@{dim}");
                    images.get(key.as_str(), Some(cache)).flatten().filter(|i| {
                        i.is_ready() && i.error().is_none() && Self::reusable_art(i, 192.0)
                    })
                })
            })
        };
        let rev = game.art_revision.unwrap_or(0);
        lookup("hero", &game.id, Some(rev)).or_else(|| {
            let steam_2x = game.steam_hero_2x_url();
            let steam = game.steam_hero_url();
            [
                game.hero_url.as_deref(),
                steam_2x.as_deref(),
                steam.as_deref(),
            ]
            .into_iter()
            .flatten()
            .filter(|url| remote_art::is_allowed_https(url))
            .find_map(|url| {
                let canonical = remote_art::canonical_cache_key_cow(url);
                lookup("rem", canonical.as_ref(), None)
            })
        })
    }

    pub fn hero_image_sized(&self, game: &Game, max_dim: f32, scale: f32) -> Option<Image> {
        self.hero_image_direct_sized(game, max_dim, scale)
            .or_else(|| self.cover_image_sized(game, max_dim.min(1280.0), scale))
    }

    /// Whether one of `game`'s own hero or cover pictures is downloading right now: the Stage
    /// keeps the last picture up through it instead of flashing black.
    pub(crate) fn hero_art_downloading(&self, game: &Game) -> bool {
        let inflight = self.remote_inflight.borrow();
        if inflight.is_empty() {
            return false;
        }
        let steam_2x = game.steam_hero_2x_url();
        let steam = game.steam_hero_url();
        let fetching = |url: &str| inflight.contains(&remote_art::canonical_cache_key(url));
        [
            game.hero_url.as_deref(),
            steam_2x.as_deref(),
            steam.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(fetching)
            || self
                .lib
                .portrait_sources(game)
                .iter()
                .any(|cand| cand.url.starts_with("https://") && fetching(&cand.url))
    }

    /// What `hero_image_sized` already has in hand: it reads no file and starts no download.
    pub(crate) fn hero_image_cached(&self, game: &Game, max_dim: f32, scale: f32) -> Option<Image> {
        self.art_lookup_only.set(true);
        let found = self.hero_image_sized(game, max_dim, scale);
        self.art_lookup_only.set(false);
        found
    }

    #[cfg(test)]
    pub fn game_art_urls(game: Option<&Game>, extra: Option<&str>, wide: bool) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        if let Some(g) = game {
            if wide {
                urls.extend(g.hero_url.clone());
                urls.extend(g.steam_hero_url());
            }
            urls.extend(g.cover_url.clone());
            urls.extend(g.steam_portrait_url());
        }
        urls.extend(extra.map(str::to_string));
        urls.dedup();
        urls
    }

    #[cfg(test)]
    pub fn game_art_in(
        &self,
        game: Option<&Game>,
        extra: Option<&str>,
        wide: bool,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> RemoteImageStatus {
        let owned = Self::game_art_urls(game, extra, wide);
        let has_local = game.is_some_and(|g| {
            (wide && !self.art_base.hero_paths(g).is_empty())
                || !self.art_base.sanitized_portrait_paths(g).is_empty()
        });
        if owned.is_empty() && !has_local {
            return RemoteImageStatus::Failed;
        }
        if self.image_cache.is_none() {
            return RemoteImageStatus::Loading;
        }
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        if let Some(g) = game {
            let rev = g.art_revision.unwrap_or(0);
            let local = if wide {
                self.local_file_image(
                    format!("hero:{}#{rev}@{dim:.0}", g.id),
                    &self.art_base.hero_paths(g),
                    dim,
                    scale,
                    room,
                )
            } else {
                None
            };
            if local
                .or_else(|| {
                    self.local_file_image(
                        format!("cov-san:{}#{rev}@{dim:.0}", g.id),
                        &self.art_base.sanitized_portrait_paths(g),
                        dim,
                        scale,
                        room,
                    )
                })
                .is_some()
            {
                return RemoteImageStatus::Loaded;
            }
        }
        let urls: Vec<&str> = owned.iter().map(String::as_str).collect();
        if self
            .remote_image_chain(&urls, max_dim, scale, room)
            .is_some()
        {
            return RemoteImageStatus::Loaded;
        }
        let images = self.images.borrow();
        let settled = urls.iter().all(|url| {
            if !url.starts_with("https://")
                || url.contains(".exo-launcher.local")
                || !remote_art::is_allowed_https(url)
            {
                return true;
            }
            let canonical = remote_art::canonical_cache_key(url);
            images.is_failed(&format!("rem:{canonical}@{dim:.0}"))
                || images.is_failed(&remote_url_fail_key(&canonical))
        });
        if settled {
            RemoteImageStatus::Failed
        } else {
            RemoteImageStatus::Loading
        }
    }

    pub fn logo_image(&self, game: &Game, scale: f32, room: CacheRoom) -> Option<Image> {
        let url = game.steam_logo_url()?;
        self.toned_logo(url, scale, room)
    }

    fn toned_logo(&self, url: String, scale: f32, room: CacheRoom) -> Option<Image> {
        let logo = self.remote_image_in_room(&url, 640.0, scale, room)?;
        let canonical = remote_art::canonical_cache_key(&url);
        let light_key = format!("logo-light:{canonical}");
        if let Some(Some(light)) = self
            .images
            .borrow_mut()
            .get(&light_key, self.image_cache.as_ref())
            && light.is_ready()
            && light.error().is_none()
        {
            return Some(light);
        }
        if !self.logo_tone_checked.borrow().contains(&canonical)
            && logo.is_ready()
            && logo.error().is_none()
        {
            self.check_logo_tone(url, canonical, scale, room);
        }
        Some(logo)
    }

    fn check_logo_tone(&self, url: String, canonical: String, scale: f32, room: CacheRoom) {
        let mut checked = self.logo_tone_checked.borrow_mut();
        if checked.len() >= LOGO_LIGHT_MAX {
            checked.clear();
        }
        checked.insert(canonical.clone());
        drop(checked);
        #[cfg(windows)]
        if let (Some(handle), Some(dir)) = (self.handle.clone(), self.remote_cache_dir.clone()) {
            let light_key = format!("logo-light:{canonical}");
            std::thread::Builder::new()
                .name("exo-logo-tone".into())
                .spawn(move || {
                    let path = remote_art::cache_path_for(&dir, &url);
                    let Some((w, h, rgba)) = std::fs::read(path)
                        .ok()
                        .and_then(|bytes| light_logo_rgba(&bytes))
                    else {
                        return;
                    };
                    handle.update_if(move |s, _| {
                        let Some(cache) = s.image_cache.as_ref() else {
                            return false;
                        };
                        let light = cache.rgba(w, h, rgba);
                        s.images
                            .borrow_mut()
                            .insert(light_key, Some(light), room, 640.0, scale);
                        room == CacheRoom::Global || s.current_cache_room() == room
                    });
                })
                .ok();
        }
        #[cfg(not(windows))]
        let _ = (url, canonical, scale, room);
    }

    #[cfg(test)]
    pub fn remote_image_sized(&self, url: &str, max_dim: f32, scale: f32) -> Option<Image> {
        self.remote_image_in_room(url, max_dim, scale, self.current_cache_room())
    }

    pub fn music_remote_image_sized(&self, url: &str, max_dim: f32, scale: f32) -> Option<Image> {
        self.remote_image_in_room(url, max_dim, scale, CacheRoom::Music)
    }

    pub fn remote_image_status(&self, url: &str, max_dim: f32, scale: f32) -> RemoteImageStatus {
        self.remote_image_status_in_room(url, max_dim, scale, self.current_cache_room())
    }

    pub fn remote_image_status_in_room(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> RemoteImageStatus {
        if self
            .remote_image_in_room(url, max_dim, scale, room)
            .is_some()
        {
            return RemoteImageStatus::Loaded;
        }
        let Some(cache) = self.image_cache.as_ref() else {
            return RemoteImageStatus::Loading;
        };
        if !remote_art::is_allowed_https(url) {
            return RemoteImageStatus::Failed;
        }
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key(url);
        if self.remote_inflight.borrow().contains(&canonical) {
            return RemoteImageStatus::Loading;
        }
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let url_fail_key = remote_url_fail_key(&canonical);
        if self.images.borrow().is_failed(&url_fail_key) {
            return RemoteImageStatus::Failed;
        }
        match self
            .images
            .borrow_mut()
            .get_at_scale(&cache_key, Some(cache), dim, scale)
        {
            Some(Some(img)) if img.error().is_none() => RemoteImageStatus::Loaded,
            Some(_) => RemoteImageStatus::Failed,
            None => RemoteImageStatus::Loading,
        }
    }

    pub fn remote_image_in_room(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
    ) -> Option<Image> {
        let _cache = self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key_cow(url);
        if let Some(existing) = self.cached_remote_hit(canonical.as_ref(), dim, scale) {
            if let Some(ref img) = existing
                && img.error().is_some()
            {
                let cache_key = format!("rem:{canonical}@{dim:.0}");
                let url_fail_key = remote_url_fail_key(canonical.as_ref());
                let mut images = self.images.borrow_mut();
                images.mark_failed(cache_key, room);
                images.mark_failed(url_fail_key, room);
                drop(images);
                self.remote_disk_ready
                    .borrow_mut()
                    .remove(canonical.as_ref());
                if let Some(ref dir) = self.remote_cache_dir {
                    let path = remote_art::cache_path_for(dir, url);
                    if path.is_file() {
                        let _ = std::fs::remove_file(&path);
                    }
                }
                return None;
            }
            return existing;
        }
        if self.art_lookup_only.get() {
            return None;
        }
        let canonical = canonical.into_owned();
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        if self.images.borrow().has_failures() {
            let url_fail_key = remote_url_fail_key(&canonical);
            if self.images.borrow().is_failed(&url_fail_key) {
                return None;
            }
        }
        if self.images.borrow().is_hot_evicted(&cache_key) {
            return None;
        }
        let dir = self.remote_cache_dir.as_ref()?;
        if !remote_art::is_allowed_https(url) {
            return None;
        }
        if self.remote_disk_ready.borrow().contains(&canonical) {
            let path = remote_art::cache_path_for(dir, url);
            if path.is_file() {
                return self.land_remote_image(url, dim, scale, room, path);
            }
            self.remote_disk_ready.borrow_mut().remove(&canonical);
        }
        if self.startup_disk_art.get() {
            let path = remote_art::cache_path_for(dir, url);
            if path.is_file() {
                if remote_art::cached_file_is_valid_image(&path) {
                    self.note_remote_file(canonical);
                    return self.land_remote_image(url, dim, scale, room, path);
                }
                let _ = std::fs::remove_file(&path);
            }
        }
        #[cfg(test)]
        if let Some(fetcher) = self.test_remote_fetcher.as_ref().cloned() {
            self.test_remote_log
                .borrow_mut()
                .push((url.to_string(), dim));
            let mut inflight = self.remote_inflight.borrow_mut();
            if inflight.len() < 16 && inflight.insert(canonical.clone()) {
                let fetched = fetcher(url, dir);
                self.test_remote_completions
                    .borrow_mut()
                    .push_back(TestRemoteCompletion {
                        url: url.to_string(),
                        inflight_key: canonical,
                        key_owned: cache_key,
                        dim,
                        scale,
                        room,
                        fetched,
                    });
            }
            return None;
        }
        #[cfg(windows)]
        if let Some(handle) = self.handle.clone() {
            let mut inflight = self.remote_inflight.borrow_mut();
            if inflight.len() < 16 && inflight.insert(canonical.clone()) {
                let url_owned = url.to_string();
                let inflight_key = canonical.clone();
                let key_owned = cache_key;
                let dir_owned = dir.clone();
                let spawned = std::thread::Builder::new()
                    .name("exo-art-fetch".into())
                    .spawn(move || {
                        let fetched = remote_art::fetch_cached_image(&url_owned, &dir_owned);
                        handle.update_if(move |s, _| {
                            s.finish_remote_image_fetch(
                                &url_owned,
                                &inflight_key,
                                key_owned,
                                dim,
                                scale,
                                room,
                                fetched,
                            )
                        });
                    });
                // No thread, no download: nothing may wait on it (the Stage holds while it runs).
                if spawned.is_err() {
                    inflight.remove(&canonical);
                }
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_remote_image_fetch(
        &mut self,
        url: &str,
        inflight_key: &str,
        key_owned: String,
        dim: f32,
        scale: f32,
        room: CacheRoom,
        fetched: Option<PathBuf>,
    ) -> bool {
        self.remote_inflight.borrow_mut().remove(inflight_key);
        let room_active = room == CacheRoom::Global || self.current_cache_room() == room;
        if let Some(p) = fetched
            && self.image_cache.is_some()
        {
            if (room == CacheRoom::Music && !room_active)
                || self.land_remote_image(url, dim, scale, room, p).is_some()
            {
                self.note_remote_file(inflight_key.to_string());
            }
            return room_active;
        }
        let url_fail_key = remote_url_fail_key(inflight_key);
        let mut images = self.images.borrow_mut();
        let newly_failed = images.mark_failed(key_owned, room);
        let newly_url_failed = images.mark_failed(url_fail_key, room);
        room_active && (newly_failed || newly_url_failed)
    }

    fn note_remote_file(&self, key: String) {
        let mut ready = self.remote_disk_ready.borrow_mut();
        if ready.len() >= 2048 {
            ready.clear();
        }
        ready.insert(key);
    }

    pub(crate) fn land_remote_image(
        &self,
        url: &str,
        max_dim: f32,
        scale: f32,
        room: CacheRoom,
        path: PathBuf,
    ) -> Option<Image> {
        let cache = self.image_cache.as_ref()?;
        let dim = bucket_dim(max_dim);
        let canonical = remote_art::canonical_cache_key(url);
        let cache_key = format!("rem:{canonical}@{dim:.0}");
        let img = cache.file_scaled_with_limits(
            &path,
            dim,
            scale,
            rune::ImageLimits::new().with_first_frame_only(true),
        );
        if img.error().is_some() {
            let mut images = self.images.borrow_mut();
            images.mark_failed(cache_key, room);
            images.mark_failed(remote_url_fail_key(&canonical), room);
            drop(images);
            self.remote_disk_ready.borrow_mut().remove(&canonical);
            if self
                .remote_cache_dir
                .as_ref()
                .is_some_and(|dir| path.starts_with(dir))
            {
                let _ = std::fs::remove_file(&path);
            }
            return None;
        }
        self.images
            .borrow_mut()
            .insert(cache_key, Some(img.clone()), room, dim, scale);
        Some(img)
    }

    pub fn current_playback_art(&self, scale: f32) -> Option<Image> {
        self.playback_art_sized(360.0, scale)
    }

    pub fn playback_art_sized(&self, max_dim: f32, scale: f32) -> Option<Image> {
        if let Some(ref img) = self.media.current_art {
            if let Some(key) = self.media.current_art_key.as_deref() {
                self.images.borrow_mut().inline_art(key, img);
            }
            return Some(img.clone());
        }
        let url = self
            .media
            .playback
            .as_ref()
            .and_then(|p| p.artwork_url.as_deref())
            .filter(|u| !u.is_empty())?;
        self.remote_image_in_room(url, max_dim, scale, CacheRoom::Global)
    }

    /// Every remote image request the renderer made, including repeats of a
    /// URL that is still in flight, in the order it was asked for. A per-frame
    /// renderer leaves a trail here that a fetch log cannot hide.
    #[cfg(test)]
    pub(crate) fn take_test_remote_probes(&self) -> Vec<(String, f32)> {
        self.test_remote_log.borrow_mut().drain(..).collect()
    }

    pub fn tick_art(&mut self, now: f64, tx: &mut Tx) -> bool {
        #[cfg(test)]
        let test_fetch_changed = {
            let completions: Vec<TestRemoteCompletion> = self
                .test_remote_completions
                .borrow_mut()
                .drain(..)
                .collect();
            let mut any_changed = false;
            for c in completions {
                if self.finish_remote_image_fetch(
                    &c.url,
                    &c.inflight_key,
                    c.key_owned,
                    c.dim,
                    c.scale,
                    c.room,
                    c.fetched,
                ) {
                    any_changed = true;
                }
            }
            any_changed
        };
        #[cfg(not(test))]
        let test_fetch_changed = false;
        let (settled, mut waiting) = self
            .images
            .borrow_mut()
            .settle_pending_for_room(self.current_cache_room());
        if settled {
            self.art_settle_dirty = true;
        }
        if !self.art_upload_waiting.replace(false) {
            self.art_upload_looks = 0;
        } else if self.art_upload_looks < ART_UPLOAD_LOOKS {
            self.art_upload_looks += 1;
            self.art_settle_dirty = true;
            waiting = true;
        }
        if self.art_settle_dirty {
            let cadence_ready = !waiting
                || now < self.last_art_commit
                || now - self.last_art_commit >= ART_SETTLE_POLL_SECS;
            if cadence_ready {
                self.art_settle_dirty = false;
                self.last_art_commit = now;
                tx.wake_at_key(WAKE_ART_SETTLE, now + ART_SETTLE_POLL_SECS);
                return true;
            }
            tx.wake_at_key(WAKE_ART_SETTLE, self.last_art_commit + ART_SETTLE_POLL_SECS);
            return test_fetch_changed;
        }
        if waiting {
            tx.wake_at_key(WAKE_ART_SETTLE, now + ART_SETTLE_POLL_SECS);
        } else {
            tx.cancel_wake(WAKE_ART_SETTLE);
        }
        test_fetch_changed
    }
}
