use rune::{Image, ImageCache};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

const FAILED_BACKOFF_BASE: Duration = Duration::from_secs(120);
const FAILED_BACKOFF_MAX: Duration = Duration::from_secs(900);
const MAX_FAILED_ENTRIES: usize = 4096;
const HOT_EVICT_COOLDOWN: Duration = Duration::from_secs(10);
const MAX_HOT_EVICT_ENTRIES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheRoom {
    Global,
    Library,
    Music,
    Captures,
}

pub fn scale_bucket(scale: f32) -> u8 {
    if !scale.is_finite() || scale <= 1.1 {
        0
    } else if scale <= 1.6 {
        1
    } else {
        2
    }
}

pub fn budget_for_scale(scale: f32) -> (usize, usize) {
    match scale_bucket(scale) {
        0 => (80 << 20, 192),
        1 => (96 << 20, 224),
        _ => (112 << 20, 256),
    }
}

pub fn bucket_dim(max_dim: f32) -> f32 {
    if !max_dim.is_finite() || max_dim <= 64.0 {
        64.0
    } else if max_dim <= 128.0 {
        128.0
    } else if max_dim <= 192.0 {
        192.0
    } else if max_dim <= 256.0 {
        256.0
    } else if max_dim <= 384.0 {
        384.0
    } else if max_dim <= 480.0 {
        480.0
    } else if max_dim <= 720.0 {
        720.0
    } else if max_dim <= 1280.0 {
        1280.0
    } else if max_dim <= 1920.0 {
        1920.0
    } else if max_dim <= 2048.0 {
        2048.0
    } else if max_dim <= 2560.0 {
        2560.0
    } else {
        3840.0
    }
}

fn estimate_pending_bytes(key: &str, dim_pt: f32, scale: f32) -> usize {
    let d = if dim_pt.is_finite() { dim_pt } else { 64.0 };
    let s = if scale.is_finite() { scale } else { 1.0 };
    let side = (d * s.clamp(1.0, 2.5)).ceil().clamp(32.0, 3840.0) as usize;
    let square = side.saturating_mul(side).saturating_mul(16) / 3;
    if key.starts_with("hero:") {
        square * 9 / 16
    } else {
        square
    }
}

const PREVIEW_SIDE: u32 = 32;
const PREVIEW_BYTES: usize = (PREVIEW_SIDE * PREVIEW_SIDE * 4) as usize;
const MAX_PREVIEWS: usize = 192;
const LAST_COUNT: usize = 16;
const LAST_BYTES: usize = 32 << 20;

#[derive(Clone)]
struct ArtSource {
    key: std::sync::Arc<str>,
    room: CacheRoom,
}

struct LastDrawable {
    source: ArtSource,
    image: Image,
    bytes: usize,
}

struct DrawableHistory(VecDeque<LastDrawable>);

impl DrawableHistory {
    fn remember(&mut self, source: ArtSource, image: &Image, [w, h]: [u32; 2]) {
        if let Some(index) = self.0.iter().position(|d| d.source.key == source.key) {
            self.0.remove(index);
        }
        let bytes = (w as usize * h as usize)
            .saturating_mul(8)
            .max(image.decoded_bytes());
        if image.is_animated() || bytes > LAST_BYTES || source.key.len() > 2048 {
            return;
        }
        let mut total = bytes + self.0.iter().map(|d| d.bytes).sum::<usize>();
        while total > LAST_BYTES || self.0.len() == LAST_COUNT {
            total -= self.0.pop_front().unwrap().bytes;
        }
        self.0.push_back(LastDrawable {
            source,
            image: image.clone(),
            bytes,
        });
    }
}

struct CoverPreview {
    source: std::sync::Arc<str>,
    id: rune::ImageId,
    room: CacheRoom,
    native: [u32; 2],
    width: u32,
    height: u32,
    rgba: std::sync::Arc<[u8]>,
}

struct CoverPreviews {
    items: VecDeque<CoverPreview>,
    evict_gen: u64,
}

impl Default for CoverPreviews {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
            evict_gen: 1,
        }
    }
}

fn art_source(key: &str) -> &str {
    let key = if key.starts_with("cap:") {
        key.rsplit_once("@s").map_or(key, |(key, _)| key)
    } else {
        key
    };
    key.rsplit_once('@')
        .filter(|(_, bucket)| bucket.parse::<u32>().is_ok())
        .map_or(key, |(source, _)| source)
}

impl CoverPreviews {
    fn bump_evict_gen(&mut self) {
        self.evict_gen = self.evict_gen.wrapping_add(1).max(1);
    }

    fn clear(&mut self) {
        if !self.items.is_empty() {
            self.items.clear();
            self.bump_evict_gen();
        }
    }

    fn retain(&mut self, f: impl FnMut(&CoverPreview) -> bool) {
        let before = self.items.len();
        self.items.retain(f);
        if self.items.len() != before {
            self.bump_evict_gen();
        }
    }

    fn remember(&mut self, source: &ArtSource, image: &Image) -> bool {
        if self
            .items
            .iter()
            .rev()
            .any(|p| p.id == image.id() && p.source == source.key)
        {
            return true;
        }
        let Some([w, h]) = image.size() else {
            return image.error().is_some();
        };
        let mut side = w.max(h);
        let mut level = 0;
        while side > PREVIEW_SIDE {
            level += 1;
            side /= 2;
        }
        let Some((width, height, rgba)) = image.mip_to_rgba(level) else {
            return false;
        };
        if rgba.len() > PREVIEW_BYTES {
            return true;
        }
        if self.items.len() == MAX_PREVIEWS {
            self.items.pop_front();
            self.bump_evict_gen();
        }
        self.items.push_back(CoverPreview {
            source: source.key.clone(),
            id: image.id(),
            room: source.room,
            native: [w, h],
            width,
            height,
            rgba: rgba.into(),
        });
        true
    }

    fn room_bytes(&self, room: CacheRoom) -> usize {
        self.items.iter().filter(|p| p.room == room).count() * PREVIEW_BYTES
    }
}

struct CacheEntry {
    image: Option<Image>,
    room: CacheRoom,
    last_used: u64,
    source: Option<ArtSource>,
    bytes: usize,
    pending_est: usize,
    stage: usize,
    /// The view build that last asked for this picture; 0 when none has.
    view: u64,
    /// The physical pixels the decode was asked to fill. On a denser monitor
    /// the same point bucket needs more pixels, so a smaller decode cannot
    /// answer a larger request: its pixel width is not the source's.
    decoded_px: f32,
    preview_gen: u64,
}

struct PendingWatch {
    image: Image,
    room: CacheRoom,
}

struct FailedEntry {
    room: CacheRoom,
    failed_at: Instant,
    cooldown: Duration,
    attempts: u32,
    last_used: u64,
    stage: usize,
}

struct HotEvictEntry {
    room: CacheRoom,
    bytes: usize,
    evicted_at: Instant,
}

const MAX_PENDING_WATCH: usize = 1024;

pub struct ImageLruCache {
    entries: HashMap<String, CacheEntry>,
    previews: CoverPreviews,
    lookup: Option<(rune::ImageId, ArtSource)>,
    history: DrawableHistory,
    inline: Option<ArtSource>,
    non_global_order: BTreeMap<u64, String>,
    global_order: BTreeMap<u64, String>,
    failed: HashMap<String, FailedEntry>,
    failed_order: BTreeMap<u64, String>,
    hot_evicted: HashMap<String, HotEvictEntry>,
    total_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    tick: u64,
    view: u64,
    in_view: bool,
    pending: HashMap<String, PendingWatch>,
}

/// Marks one view build on the cache it reads from.
pub struct ViewBuild<'a> {
    cache: &'a std::cell::RefCell<ImageLruCache>,
    previous: bool,
}

impl<'a> ViewBuild<'a> {
    pub fn begin(cache: &'a std::cell::RefCell<ImageLruCache>) -> Self {
        let scope = Self::resume(cache);
        let mut images = cache.borrow_mut();
        images.view = images.view.wrapping_add(1).max(1);
        scope
    }

    /// Virtual rows render after the shell returns. Their images belong to that same view.
    pub(crate) fn resume(cache: &'a std::cell::RefCell<ImageLruCache>) -> Self {
        let previous = std::mem::replace(&mut cache.borrow_mut().in_view, true);
        Self { cache, previous }
    }
}

impl Drop for ViewBuild<'_> {
    fn drop(&mut self) {
        self.cache.borrow_mut().in_view = self.previous;
    }
}

impl Default for ImageLruCache {
    fn default() -> Self {
        let (max_bytes, max_entries) = budget_for_scale(1.0);
        Self::new(max_bytes, max_entries)
    }
}

impl ImageLruCache {
    pub fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            previews: CoverPreviews::default(),
            lookup: None,
            inline: None,
            history: DrawableHistory(VecDeque::with_capacity(LAST_COUNT)),
            non_global_order: BTreeMap::new(),
            global_order: BTreeMap::new(),
            failed: HashMap::new(),
            failed_order: BTreeMap::new(),
            hot_evicted: HashMap::new(),
            total_bytes: 0,
            max_bytes: max_bytes.max(1 << 20),
            max_entries: max_entries.max(8),
            tick: 0,
            view: 0,
            in_view: false,
            pending: HashMap::new(),
        }
    }

    /// Keeps the pictures the last view build asked for and drops the rest: what a window that
    /// is on screen needs to draw its next frame without decoding anything again.
    pub fn retain_last_view(&mut self) -> usize {
        let view = self.view;
        if view == 0 {
            let dropped = self.entries.len();
            self.clear();
            return dropped;
        }
        let before = self.entries.len();
        let global_order = &mut self.global_order;
        let non_global_order = &mut self.non_global_order;
        self.entries.retain(|_, e| {
            if e.view == view {
                return true;
            }
            if e.room == CacheRoom::Global {
                global_order.remove(&e.last_used);
            } else {
                non_global_order.remove(&e.last_used);
            }
            false
        });
        let entries = &self.entries;
        self.pending.retain(|key, _| entries.contains_key(key));
        self.hot_evicted.clear();
        self.recompute_bytes();
        before.saturating_sub(self.entries.len())
    }

    pub fn set_budget(&mut self, max_bytes: usize, max_entries: usize) {
        self.max_bytes = max_bytes.max(1 << 20);
        self.max_entries = max_entries.max(8);
        self.evict_to_budget(None);
    }

    pub fn set_budget_for_scale(&mut self, scale: f32) -> usize {
        let (max_bytes, max_entries) = budget_for_scale(scale);
        self.set_budget(max_bytes, max_entries);
        max_bytes
    }

    #[cfg(test)]
    pub fn view_builds(&self) -> (u64, bool) {
        (self.view, self.in_view)
    }

    #[cfg(test)]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    #[cfg(test)]
    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes + self.previews.items.len() * PREVIEW_BYTES
    }

    #[cfg(test)]
    pub(crate) fn history_only_bytes(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        for entry in self.entries.values() {
            if let Some(image) = &entry.image {
                seen.insert(image.id());
            }
        }
        self.history
            .0
            .iter()
            .filter(|d| seen.insert(d.image.id()))
            .map(|d| d.image.decoded_bytes())
            .sum()
    }

    #[cfg(test)]
    pub(crate) fn finish_library_art(&mut self) -> usize {
        let count = self.pending.len();
        for watch in self.pending.values() {
            let _ = watch.image.wait();
        }
        self.settle_pending_for_room(CacheRoom::Library);
        count
    }

    #[cfg(test)]
    pub fn forget_previews(&mut self) {
        self.previews.clear();
    }

    fn source(&self, image: &Image) -> Option<&ArtSource> {
        if let Some((id, source)) = &self.lookup
            && *id == image.id()
        {
            return Some(source);
        }
        self.entries
            .values()
            .filter(|e| e.image.as_ref().is_some_and(|i| i.id() == image.id()))
            .max_by_key(|e| e.last_used)?
            .source
            .as_ref()
    }

    pub fn inline_art(&mut self, key: &str, image: &Image) {
        if self.inline.as_ref().is_some_and(|s| s.key.as_ref() != key) {
            self.clear_inline_art();
        }
        let source = self
            .inline
            .get_or_insert_with(|| ArtSource {
                key: key.into(),
                room: CacheRoom::Music,
            })
            .clone();
        if image.is_ready() {
            let _ = self.previews.remember(&source, image);
        }
        self.lookup = Some((image.id(), source));
    }

    pub fn clear_inline_art(&mut self) {
        if let Some(source) = self.inline.take() {
            self.history.0.retain(|d| d.source.key != source.key);
            self.previews.retain(|p| p.source != source.key);
            self.lookup = None;
        }
    }

    pub fn remember_drawable(&mut self, image: &Image, size: [u32; 2]) {
        if let Some(source) = self.source(image).cloned() {
            self.history.remember(source, image, size);
        }
    }

    fn remembered_preview(&self, image: &Image) -> Option<&CoverPreview> {
        let source = self.source(image)?;
        let mut matches = self
            .previews
            .items
            .iter()
            .rev()
            .filter(|p| p.source == source.key);
        matches
            .clone()
            .find(|p| p.id == image.id())
            .or_else(|| matches.next())
    }

    pub fn preview(&self, image: &Image, cache: &ImageCache) -> Option<(Image, [u32; 2])> {
        let p = self.remembered_preview(image)?;
        Some((cache.rgba(p.width, p.height, p.rgba.clone()), p.native))
    }

    pub fn previous(
        &self,
        image: &Image,
        uploading: impl FnOnce() -> bool,
    ) -> Option<(Image, [u32; 2])> {
        let source = self.source(image)?;
        let old = &self
            .history
            .0
            .iter()
            .find(|d| d.source.key == source.key)?
            .image;
        let [w, h] = old.size()?;
        if old.id() == image.id()
            || (w.max(h) > 256 && !old.is_resident() && uploading())
            || self
                .remembered_preview(image)
                .is_some_and(|p| w < p.width || h < p.height)
        {
            return None;
        }
        Some((old.clone(), [w, h]))
    }

    #[cfg(test)]
    pub fn room_count(&self, room: CacheRoom) -> usize {
        self.entries.values().filter(|e| e.room == room).count()
    }

    #[cfg(test)]
    pub fn room_bytes(&self, room: CacheRoom) -> usize {
        self.previews.room_bytes(room)
            + self
                .entries
                .values()
                .filter(|e| e.room == room)
                .fold(0usize, |acc, e| acc.saturating_add(e.bytes))
    }

    #[cfg(test)]
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    #[cfg(test)]
    pub fn failed_len(&self) -> usize {
        self.failed
            .values()
            .filter(|e| e.failed_at.elapsed() < e.cooldown)
            .count()
    }

    #[cfg(test)]
    pub fn expire_failures_for_test(&mut self) {
        for entry in self.failed.values_mut() {
            entry.cooldown = Duration::ZERO;
        }
    }

    #[cfg(test)]
    pub fn expire_hot_evictions_for_test(&mut self) {
        self.hot_evicted.clear();
    }

    #[cfg(test)]
    pub fn settle_pending(&mut self) -> (bool, bool) {
        let before = self.pending.len();
        self.pending.retain(|_, w| !w.image.is_ready());
        (self.pending.len() < before, !self.pending.is_empty())
    }

    /// Waits for every decode this cache is watching, then settles them, so a
    /// headless proof reads geometry only after the page's own request landed.
    /// Tests use this instead of sleeping and hoping a worker finished.
    #[cfg(test)]
    pub fn wait_pending(&mut self) {
        let pending: Vec<Image> = self.pending.values().map(|w| w.image.clone()).collect();
        for img in pending {
            let _ = img.wait();
        }
        let _ = self.settle_pending();
    }

    pub fn has_failures(&self) -> bool {
        !self.failed.is_empty()
    }

    pub fn settle_pending_for_room(&mut self, active: CacheRoom) -> (bool, bool) {
        let mut visible_settled = false;
        let mut visible_waiting = false;
        let mut needs_evict = false;
        let entries = &mut self.entries;
        let total_bytes = &mut self.total_bytes;
        let max_bytes = self
            .max_bytes
            .saturating_sub(self.previews.items.len() * PREVIEW_BYTES);
        self.pending.retain(|k, w| {
            let visible = w.room == CacheRoom::Global || w.room == active;
            if w.image.is_ready() {
                if visible {
                    visible_settled = true;
                }
                if let Some(entry) = entries.get_mut(k) {
                    let actual = w.image.decoded_bytes();
                    let next_bytes = if actual > 0 {
                        actual
                    } else if w.image.error().is_some() {
                        0
                    } else {
                        entry.pending_est
                    };
                    if next_bytes != entry.bytes {
                        *total_bytes = total_bytes
                            .saturating_sub(entry.bytes)
                            .saturating_add(next_bytes);
                        entry.bytes = next_bytes;
                        if *total_bytes > max_bytes {
                            needs_evict = true;
                        }
                    }
                }
                false
            } else {
                if visible {
                    visible_waiting = true;
                }
                true
            }
        });
        if needs_evict {
            self.evict_to_budget(None);
        }
        #[cfg(debug_assertions)]
        self.assert_invariants();
        (visible_settled, visible_waiting)
    }

    pub fn is_failed(&self, key: &str) -> bool {
        self.failed
            .get(key)
            .is_some_and(|e| e.failed_at.elapsed() < e.cooldown)
            || matches!(self.entries.get(key), Some(e) if e.image.is_none())
    }

    pub fn is_hot_evicted(&self, key: &str) -> bool {
        self.hot_evicted.get(key).is_some_and(|e| {
            e.evicted_at.elapsed() < HOT_EVICT_COOLDOWN
                && (self.entries.len() >= self.max_entries
                    || self.total_bytes().saturating_add(e.bytes) > self.max_bytes)
        })
    }

    pub fn mark_failed(&mut self, key: String, room: CacheRoom) -> bool {
        let was_failed = self.is_failed(&key);
        self.insert_staged(key, None, 0, room, 0.0, 1.0);
        !was_failed
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn remove_from_entry_order(&mut self, room: CacheRoom, tick: u64) {
        if room == CacheRoom::Global {
            self.global_order.remove(&tick);
        } else {
            self.non_global_order.remove(&tick);
        }
    }

    /// [`Self::get`], but only for a decode at least as sharp as this
    /// request needs.
    ///
    /// A remote image key names its point bucket, not the physical pixels the
    /// bucket was decoded at. On a denser monitor the same bucket needs more
    /// pixels, so a smaller decode is a miss rather than a ready image whose
    /// width would be read back as the source's native size. A decode smaller
    /// than its own target means the source itself is smaller, and that native
    /// image answers every scale.
    pub fn get_at_scale(
        &mut self,
        key: &str,
        cache: Option<&ImageCache>,
        dim_pt: f32,
        scale: f32,
    ) -> Option<Option<Image>> {
        let target = dim_pt * scale.max(1.0);
        if let Some(entry) = self.entries.get(key) {
            let ready_px = entry
                .image
                .as_ref()
                .filter(|img| img.is_ready())
                .and_then(Image::size)
                .map(|[w, h]| w.max(h) as f32);
            let sharp_enough = match ready_px {
                Some(px) => px + 0.5 >= target || px + 0.5 < entry.decoded_px,
                None => entry.decoded_px + 0.5 >= target,
            };
            if !sharp_enough {
                return None;
            }
        }
        self.get(key, cache)
    }

    pub fn has_room_to_warm(&self, key_kind: &str, dim_pt: f32, scale: f32) -> bool {
        self.pending.is_empty()
            && self
                .total_bytes()
                .saturating_add(estimate_pending_bytes(key_kind, dim_pt, scale))
                <= self.max_bytes
    }

    pub fn get(&mut self, key: &str, _cache: Option<&ImageCache>) -> Option<Option<Image>> {
        let tick = self.next_tick();
        let (in_view, view) = (self.in_view, self.view);
        if let Some(entry) = self.entries.get_mut(key) {
            let old_tick = entry.last_used;
            let room = entry.room;
            entry.last_used = tick;
            if in_view {
                entry.view = view;
            }
            if let Some(ref img) = entry.image {
                let actual = img.decoded_bytes();
                let next_bytes = if actual > 0 {
                    actual
                } else if img.error().is_some() {
                    0
                } else {
                    entry.pending_est
                };
                if next_bytes != entry.bytes {
                    self.total_bytes = self
                        .total_bytes
                        .saturating_sub(entry.bytes)
                        .saturating_add(next_bytes);
                    entry.bytes = next_bytes;
                }
                if let Some(source) = &entry.source {
                    self.lookup = Some((img.id(), source.clone()));
                    if entry.preview_gen != self.previews.evict_gen
                        && img.is_ready()
                        && self.previews.remember(source, img)
                    {
                        entry.preview_gen = self.previews.evict_gen;
                    }
                }
            }
            let out = entry.image.clone();
            let order = if room == CacheRoom::Global {
                &mut self.global_order
            } else {
                &mut self.non_global_order
            };
            if let Some(owned_key) = order.remove(&old_tick) {
                order.insert(tick, owned_key);
            }
            if self.total_bytes() > self.max_bytes {
                self.evict_to_budget(Some(key));
            }
            return Some(out);
        }
        if let Some(entry) = self.failed.get_mut(key)
            && entry.failed_at.elapsed() < entry.cooldown
        {
            let old_tick = entry.last_used;
            entry.last_used = tick;
            if let Some(owned_key) = self.failed_order.remove(&old_tick) {
                self.failed_order.insert(tick, owned_key);
            }
            return Some(None);
        }
        None
    }

    pub fn stage(&self, key: &str) -> usize {
        self.entries
            .get(key)
            .map(|e| e.stage)
            .or_else(|| self.failed.get(key).map(|e| e.stage))
            .unwrap_or(0)
    }

    pub fn insert(
        &mut self,
        key: String,
        image: Option<Image>,
        room: CacheRoom,
        dim_pt: f32,
        scale: f32,
    ) {
        self.insert_staged(key, image, 0, room, dim_pt, scale);
    }

    pub fn insert_staged(
        &mut self,
        key: String,
        image: Option<Image>,
        stage: usize,
        room: CacheRoom,
        dim_pt: f32,
        scale: f32,
    ) {
        let tick = self.next_tick();
        let Some(img) = image else {
            if let Some(old) = self.entries.remove(&key) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
                self.remove_from_entry_order(old.room, old.last_used);
            }
            self.pending.remove(&key);
            self.hot_evicted.remove(&key);
            let prev_attempts = self.failed.get(&key).map_or(0, |e| e.attempts);
            let attempts = prev_attempts.saturating_add(1).min(4);
            let shift = attempts.saturating_sub(1).min(3);
            let cooldown = FAILED_BACKOFF_BASE
                .checked_mul(1u32 << shift)
                .unwrap_or(FAILED_BACKOFF_MAX)
                .min(FAILED_BACKOFF_MAX);
            if let Some(old_f) = self.failed.insert(
                key.clone(),
                FailedEntry {
                    room,
                    failed_at: Instant::now(),
                    cooldown,
                    attempts,
                    last_used: tick,
                    stage,
                },
            ) {
                self.failed_order.remove(&old_f.last_used);
            }
            self.failed_order.insert(tick, key);
            self.evict_failed_to_budget();
            return;
        };
        if let Some(old_f) = self.failed.remove(&key) {
            self.failed_order.remove(&old_f.last_used);
        }
        self.hot_evicted.remove(&key);
        if self.pending.contains_key(&key) || self.pending.len() < MAX_PENDING_WATCH {
            self.pending.insert(
                key.clone(),
                PendingWatch {
                    image: img.clone(),
                    room,
                },
            );
        }
        let asked = self.entries.get(&key).map_or(0, |e| e.view);
        let view = if self.in_view { self.view } else { asked };
        let pending_est = estimate_pending_bytes(&key, dim_pt, scale);
        let actual = img.decoded_bytes();
        let bytes = if actual > 0 {
            actual
        } else if img.error().is_some() {
            0
        } else {
            pending_est
        };
        let source = ["rem:", "cov-", "hero:", "cap:"]
            .iter()
            .any(|prefix| key.starts_with(prefix))
            .then(|| ArtSource {
                key: art_source(&key).into(),
                room,
            });
        self.lookup = source.clone().map(|source| (img.id(), source));
        if let Some(old) = self.entries.insert(
            key.clone(),
            CacheEntry {
                image: Some(img),
                room,
                last_used: tick,
                source,
                bytes,
                pending_est,
                stage,
                view,
                decoded_px: dim_pt * scale.max(1.0),
                preview_gen: 0,
            },
        ) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            self.remove_from_entry_order(old.room, old.last_used);
        }
        if room == CacheRoom::Global {
            self.global_order.insert(tick, key.clone());
        } else {
            self.non_global_order.insert(tick, key.clone());
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.evict_to_budget(Some(&key));
    }

    pub fn refresh_sizes_and_evict(&mut self) {
        let mut total = 0usize;
        for entry in self.entries.values_mut() {
            if let Some(ref img) = entry.image {
                let actual = img.decoded_bytes();
                entry.bytes = if actual > 0 {
                    actual
                } else if img.error().is_some() {
                    0
                } else {
                    entry.pending_est
                };
            } else {
                entry.bytes = 0;
            }
            total = total.saturating_add(entry.bytes);
        }
        self.total_bytes = total;
        self.evict_to_budget(None);
    }

    pub fn clear_failed_for_room(&mut self, room: CacheRoom) {
        self.failed.retain(|_, e| {
            if e.room == room {
                self.failed_order.remove(&e.last_used);
                false
            } else {
                true
            }
        });
        self.hot_evicted.retain(|_, e| e.room != room);
    }

    #[cfg(test)]
    pub fn remove(&mut self, key: &str) {
        if let Some(old) = self.entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            self.remove_from_entry_order(old.room, old.last_used);
        }
        if let Some(old_f) = self.failed.remove(key) {
            self.failed_order.remove(&old_f.last_used);
        }
        self.hot_evicted.remove(key);
        self.pending.remove(key);
    }

    pub fn evict_room_to_budget(
        &mut self,
        room: CacheRoom,
        max_bytes: usize,
        max_entries: usize,
    ) -> usize {
        let mut count = 0usize;
        let mut bytes = 0usize;
        for e in self.entries.values() {
            if e.room == room {
                count += 1;
                bytes = bytes.saturating_add(e.bytes);
            }
        }
        if max_entries == 0 || max_bytes == 0 {
            self.history.0.retain(|d| d.source.room != room);
            self.lookup = None;
        }
        let mut preview_bytes = self.previews.room_bytes(room);
        if preview_bytes > max_bytes {
            self.previews.retain(|p| p.room != room);
            preview_bytes = 0;
        }
        if count <= max_entries && bytes + preview_bytes <= max_bytes {
            return 0;
        }
        let mut evicted = 0usize;
        let order = if room == CacheRoom::Global {
            &mut self.global_order
        } else {
            &mut self.non_global_order
        };
        order.retain(|_, key| {
            if count <= max_entries && bytes + preview_bytes <= max_bytes {
                return true;
            }
            if self.entries.get(key).is_none_or(|entry| entry.room != room) {
                return true;
            }
            if let Some(old) = self.entries.remove(key) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
                self.pending.remove(key);
                count -= 1;
                bytes = bytes.saturating_sub(old.bytes);
                evicted += 1;
            }
            false
        });
        evicted
    }

    pub fn evict_room(&mut self, room: CacheRoom) -> usize {
        let before = self.entries.len();
        let non_global_order = &mut self.non_global_order;
        let global_order = &mut self.global_order;
        self.entries.retain(|_, e| {
            if e.room == room {
                if e.room == CacheRoom::Global {
                    global_order.remove(&e.last_used);
                } else {
                    non_global_order.remove(&e.last_used);
                }
                false
            } else {
                true
            }
        });
        let failed_order = &mut self.failed_order;
        self.failed.retain(|_, e| {
            if e.room == room {
                failed_order.remove(&e.last_used);
                false
            } else {
                true
            }
        });
        self.hot_evicted.retain(|_, e| e.room != room);
        self.previews.retain(|p| p.room != room);
        self.history.0.retain(|d| d.source.room != room);
        self.lookup = None;
        self.pending.retain(|_, w| w.room != room);
        self.recompute_bytes();
        before.saturating_sub(self.entries.len())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.history.0.clear();
        self.inline = None;
        self.lookup = None;
        self.previews.clear();
        self.non_global_order.clear();
        self.global_order.clear();
        self.failed.clear();
        self.failed_order.clear();
        self.hot_evicted.clear();
        self.pending.clear();
        self.total_bytes = 0;
    }

    pub fn shrink_to_fit(&mut self) {
        self.entries.shrink_to_fit();
        self.failed.shrink_to_fit();
        self.hot_evicted.shrink_to_fit();
        self.pending.shrink_to_fit();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn assert_invariants(&self) {
        debug_assert_eq!(
            self.entries.len(),
            self.global_order.len() + self.non_global_order.len()
        );
        debug_assert_eq!(self.failed.len(), self.failed_order.len());
        let expected_bytes = self
            .entries
            .values()
            .fold(0usize, |acc, e| acc.saturating_add(e.bytes));
        debug_assert_eq!(self.total_bytes, expected_bytes);
    }

    fn recompute_bytes(&mut self) {
        self.total_bytes = self
            .entries
            .values()
            .fold(0usize, |acc, e| acc.saturating_add(e.bytes));
    }

    fn evict_failed_to_budget(&mut self) {
        while self.failed.len() > MAX_FAILED_ENTRIES {
            let Some((_, k)) = self.failed_order.pop_first() else {
                break;
            };
            self.failed.remove(&k);
        }
    }

    fn pick_oldest_from(
        order: &BTreeMap<u64, String>,
        protect: Option<&str>,
        allow_protected: bool,
    ) -> Option<u64> {
        order
            .iter()
            .find(|(_, k)| allow_protected || protect.is_none_or(|p| k.as_str() != p))
            .map(|(&t, _)| t)
    }

    fn evict_to_budget(&mut self, protect: Option<&str>) {
        while (self.total_bytes() > self.max_bytes || self.entries.len() > self.max_entries)
            && !self.entries.is_empty()
        {
            let allow_protected = self.entries.len() == 1;
            let ng_tick = Self::pick_oldest_from(&self.non_global_order, protect, allow_protected);
            let victim = if self.entries.len() > 2 {
                if let Some(t) = ng_tick {
                    self.non_global_order.remove(&t)
                } else if let Some(t) =
                    Self::pick_oldest_from(&self.global_order, protect, allow_protected)
                {
                    self.global_order.remove(&t)
                } else {
                    None
                }
            } else {
                let g_tick = Self::pick_oldest_from(&self.global_order, protect, allow_protected);
                match (ng_tick, g_tick) {
                    (Some(nt), Some(gt)) if nt <= gt => self.non_global_order.remove(&nt),
                    (Some(_), Some(gt)) => self.global_order.remove(&gt),
                    (Some(nt), None) => self.non_global_order.remove(&nt),
                    (None, Some(gt)) => self.global_order.remove(&gt),
                    (None, None) => None,
                }
            };
            let Some(k) = victim else {
                break;
            };
            if let Some(old) = self.entries.remove(&k) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
                self.pending.remove(&k);
                if old.room != CacheRoom::Global
                    && self.tick.saturating_sub(old.last_used)
                        <= (self.max_entries as u64).saturating_add(64)
                {
                    if self.hot_evicted.len() >= MAX_HOT_EVICT_ENTRIES {
                        self.hot_evicted
                            .retain(|_, e| e.evicted_at.elapsed() < HOT_EVICT_COOLDOWN);
                    }
                    if self.hot_evicted.len() < MAX_HOT_EVICT_ENTRIES {
                        self.hot_evicted.insert(
                            k,
                            HotEvictEntry {
                                room: old.room,
                                bytes: old.bytes,
                                evicted_at: Instant::now(),
                            },
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn bucket_dim_has_intermediate_steps() {
        assert_eq!(bucket_dim(48.0), 64.0);
        assert_eq!(bucket_dim(128.0), 128.0);
        assert_eq!(bucket_dim(180.0), 192.0);
        assert_eq!(bucket_dim(250.0), 256.0);
        assert_eq!(bucket_dim(360.0), 384.0);
        assert_eq!(bucket_dim(480.0), 480.0);
        assert_eq!(bucket_dim(720.0), 720.0);
        assert_eq!(bucket_dim(1280.0), 1280.0);
        assert_eq!(bucket_dim(1350.0), 1920.0);
        assert_eq!(bucket_dim(1440.0), 1920.0);
        assert_eq!(bucket_dim(1830.0), 1920.0);
        assert_eq!(bucket_dim(2012.0), 2048.0);
        assert_eq!(bucket_dim(2400.0), 2560.0);
        assert_eq!(bucket_dim(4316.0), 3840.0);
    }

    #[test]
    fn preview_refills_after_eviction_on_a_surviving_entry() {
        let cache = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(80 << 20, MAX_PREVIEWS + 1);
        let mut first = None;
        for n in 0..=MAX_PREVIEWS {
            let image = cache.rgba(16, 16, [n as u8, 0, 0, 255].repeat(256));
            first.get_or_insert_with(|| image.clone());
            let key = format!("rem:{n}@16");
            lru.insert(key.clone(), Some(image), CacheRoom::Music, 16., 1.);
            lru.get(&key, Some(&cache)).unwrap().unwrap();
        }
        let first = first.unwrap();
        assert!(lru.preview(&first, &cache).is_none());
        lru.get("rem:0@16", Some(&cache)).unwrap().unwrap();
        assert!(lru.preview(&first, &cache).is_some());
    }

    #[test]
    fn settle_pending_for_room_filters_by_active_room_and_batches() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();

        let store_img = ic.rgba(2, 2, vec![10; 16]);
        let lib_a = ic.rgba(2, 2, vec![20; 16]);
        let lib_b = ic.rgba(2, 2, vec![30; 16]);
        let global_img = ic.rgba(2, 2, vec![40; 16]);
        let _ = store_img.wait();
        let _ = lib_a.wait();
        let _ = lib_b.wait();
        let _ = global_img.wait();

        lru.insert("s".into(), Some(store_img), CacheRoom::Music, 64.0, 1.0);
        assert_eq!(
            lru.settle_pending_for_room(CacheRoom::Library),
            (false, false)
        );
        assert_eq!(lru.pending_len(), 0);

        lru.insert("la".into(), Some(lib_a), CacheRoom::Library, 64.0, 1.0);
        lru.insert("lb".into(), Some(lib_b), CacheRoom::Library, 64.0, 1.0);
        assert_eq!(lru.pending_len(), 2);
        assert_eq!(
            lru.settle_pending_for_room(CacheRoom::Library),
            (true, false)
        );
        assert_eq!(lru.pending_len(), 0);

        lru.insert("g".into(), Some(global_img), CacheRoom::Global, 64.0, 1.0);
        assert_eq!(lru.settle_pending_for_room(CacheRoom::Music), (true, false));
        assert_eq!(lru.pending_len(), 0);
    }

    #[test]
    fn insert_staged_watches_already_errored_images() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();
        let bad = ic.load_scaled(b"not an image".to_vec(), 64.0, 1.0);
        let _ = bad.wait();
        assert!(bad.is_ready());
        assert!(bad.error().is_some());

        lru.insert_staged("bad".into(), Some(bad), 0, CacheRoom::Library, 64.0, 1.0);
        assert_eq!(lru.pending_len(), 1);
        assert_eq!(
            lru.settle_pending_for_room(CacheRoom::Library),
            (true, false)
        );
        assert_eq!(lru.pending_len(), 0);
    }

    #[test]
    fn a_warm_up_waits_for_pending_art_and_for_room_in_the_budget() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(80 << 20, 64);
        assert!(lru.has_room_to_warm("hero:", 3840.0, 1.0));
        assert!(
            estimate_pending_bytes("hero:a#0@3840", 3840.0, 1.0) * 2 > 80 << 20,
            "two undecoded banners do not fit, so they are decoded one at a time"
        );
        assert!(
            estimate_pending_bytes("hero:a#0@3840", 3840.0, 1.0)
                < estimate_pending_bytes("cov-url:a", 3840.0, 1.0)
        );
        let img = ic.rgba(2, 2, vec![50; 16]);
        lru.insert(
            "hero:a#0@3840".into(),
            Some(img.clone()),
            CacheRoom::Library,
            3840.0,
            1.0,
        );
        assert!(!lru.has_room_to_warm("hero:", 3840.0, 1.0));
        let _ = img.wait();
        let _ = lru.settle_pending();
        assert!(lru.has_room_to_warm("hero:", 3840.0, 1.0));
        lru.set_budget(8 << 20, 64);
        assert!(!lru.has_room_to_warm("hero:", 3840.0, 1.0));
    }

    #[test]
    fn a_rest_on_screen_keeps_only_what_the_last_view_asked_for() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let cache = std::cell::RefCell::new(ImageLruCache::default());
        for (key, shade) in [("hero:a", 10u8), ("hero:b", 20), ("cov-1", 30)] {
            let img = ic.rgba(2, 2, vec![shade; 16]);
            let _ = img.wait();
            cache
                .borrow_mut()
                .insert(key.into(), Some(img), CacheRoom::Library, 64.0, 1.0);
        }
        {
            let _view = ViewBuild::begin(&cache);
            assert!(cache.borrow_mut().get("hero:a", Some(&ic)).is_some());
            assert!(cache.borrow_mut().get("cov-1", Some(&ic)).is_some());
        }
        assert!(cache.borrow_mut().get("hero:b", Some(&ic)).is_some());
        {
            let _view = ViewBuild::begin(&cache);
            assert!(cache.borrow_mut().get("hero:a", Some(&ic)).is_some());
        }
        let sharper = ic.rgba(4, 4, vec![11; 64]);
        let _ = sharper.wait();
        cache.borrow_mut().insert(
            "hero:a".into(),
            Some(sharper),
            CacheRoom::Library,
            64.0,
            1.0,
        );

        let mut lru = cache.into_inner();
        assert_eq!(lru.retain_last_view(), 2);
        assert_eq!(lru.len(), 1);
        assert_eq!(lru.pending_len(), 1);
        lru.assert_invariants();
        assert!(lru.get("hero:a", Some(&ic)).is_some());
        assert!(lru.get("hero:b", Some(&ic)).is_none());
        assert!(lru.get("cov-1", Some(&ic)).is_none());

        let mut unseen = ImageLruCache::default();
        let img = ic.rgba(2, 2, vec![40; 16]);
        unseen.insert("hero:c".into(), Some(img), CacheRoom::Library, 64.0, 1.0);
        assert_eq!(unseen.retain_last_view(), 1);
        assert_eq!((unseen.len(), unseen.pending_len()), (0, 0));
    }
    #[test]
    fn evict_room_drops_room_pending_watches() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();
        let img = ic.rgba(2, 2, vec![50; 16]);
        lru.insert("st".into(), Some(img), CacheRoom::Music, 64.0, 1.0);
        assert_eq!(lru.pending_len(), 1);
        lru.evict_room(CacheRoom::Music);
        assert_eq!(lru.pending_len(), 0);
    }

    #[test]
    fn remove_evicts_single_key_and_preserves_siblings() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();
        let img_a = ic.rgba(2, 2, vec![10; 16]);
        let img_b = ic.rgba(2, 2, vec![20; 16]);
        let _ = img_a.wait();
        let _ = img_b.wait();
        lru.insert("st-a".into(), Some(img_a), CacheRoom::Music, 64.0, 1.0);
        lru.insert("st-b".into(), Some(img_b), CacheRoom::Music, 64.0, 1.0);
        assert_eq!(lru.len(), 2);
        assert_eq!(lru.pending_len(), 2);
        let bytes_before = lru.total_bytes();

        lru.remove("st-a");
        assert_eq!(lru.len(), 1);
        assert_eq!(lru.pending_len(), 1);
        assert!(lru.total_bytes() < bytes_before);
        assert!(lru.get("st-a", Some(&ic)).is_none());
        assert!(lru.get("st-b", Some(&ic)).is_some());
    }

    #[test]
    fn failed_entries_stay_out_of_lru_budget_and_support_retry_paths() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(64 << 20, 16);
        for i in 0..16 {
            let img = ic.rgba(4, 4, vec![(i * 10) as u8; 64]);
            let _ = img.wait();
            lru.insert(format!("ok-{i}"), Some(img), CacheRoom::Music, 64.0, 1.0);
        }
        assert_eq!(lru.len(), 16);

        for i in 0..128 {
            assert!(lru.mark_failed(format!("fail-music-{i}"), CacheRoom::Music));
        }
        assert!(lru.mark_failed("fail-library-0".into(), CacheRoom::Library));
        assert_eq!(lru.len(), 16);
        assert_eq!(lru.failed_len(), 129);
        assert!(!lru.mark_failed("fail-music-0".into(), CacheRoom::Music));
        assert!(matches!(lru.get("fail-music-0", Some(&ic)), Some(None)));
        assert!(lru.get("ok-0", Some(&ic)).flatten().is_some());

        lru.remove("fail-music-0");
        assert!(!lru.is_failed("fail-music-0"));
        assert!(lru.get("fail-music-0", Some(&ic)).is_none());

        lru.clear_failed_for_room(CacheRoom::Music);
        assert!(!lru.is_failed("fail-music-1"));
        assert!(lru.is_failed("fail-library-0"));

        lru.expire_failures_for_test();
        assert!(!lru.is_failed("fail-library-0"));
        assert!(lru.get("fail-library-0", Some(&ic)).is_none());
    }

    #[test]
    fn evict_to_budget_prunes_pending_and_guards_hot_evictions() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(64 << 20, 8);
        for i in 0..12 {
            let img = ic.rgba(4, 4, vec![(i * 15) as u8; 64]);
            lru.insert(format!("k-{i}"), Some(img), CacheRoom::Music, 64.0, 1.0);
        }
        assert_eq!(lru.len(), 8);
        assert_eq!(lru.pending_len(), 8);
        assert!(lru.is_hot_evicted("k-0"));
        lru.expire_hot_evictions_for_test();
        assert!(!lru.is_hot_evicted("k-0"));
    }

    #[test]
    fn insert_staged_deduplicates_pending_watches_by_key() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();
        let a = ic.rgba(2, 2, vec![10; 16]);
        let b = ic.rgba(2, 2, vec![20; 16]);
        lru.insert("dup".into(), Some(a), CacheRoom::Music, 64.0, 1.0);
        lru.insert("dup".into(), Some(b), CacheRoom::Music, 64.0, 1.0);
        assert_eq!(lru.pending_len(), 1);
    }

    #[test]
    fn global_entries_survive_room_evictions_and_budget_pressure() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(64 << 20, 16);
        let g = ic.rgba(2, 2, vec![10; 16]);
        let _ = g.wait();
        lru.insert(
            "global:avatar".into(),
            Some(g),
            CacheRoom::Global,
            64.0,
            1.0,
        );
        for i in 0..20 {
            let img = ic.rgba(2, 2, vec![(i % 250) as u8; 16]);
            let _ = img.wait();
            lru.insert(format!("lib:{i}"), Some(img), CacheRoom::Library, 64.0, 1.0);
        }
        assert!(lru.get("global:avatar", None).is_some());
        assert!(lru.len() <= 16);
    }

    #[test]
    fn scale_budget_scales_up_on_hidpi() {
        let mut lru = ImageLruCache::default();
        let b1 = lru.set_budget_for_scale(1.0);
        let b2 = lru.set_budget_for_scale(1.5);
        let b3 = lru.set_budget_for_scale(2.0);
        assert!(b1 < b2 && b2 < b3);
        assert_eq!(lru.max_bytes(), b3);
    }

    mod prop_invariants {
        use super::*;
        use proptest::prelude::*;

        #[derive(Debug, Clone)]
        enum Op {
            Insert { key_id: u8, room: u8, dim_idx: u8 },
            Get { key_id: u8 },
            MarkFailed { key_id: u8, room: u8 },
            Remove { key_id: u8 },
            EvictRoom { room: u8 },
            EvictRoomBudget { room: u8, max_entries: u8 },
            ClearFailed { room: u8 },
            Settle { room: u8 },
            SetBudget { max_entries: u8 },
            RetainLastView,
            BeginViewGet { key_id: u8 },
        }

        fn room_of(v: u8) -> CacheRoom {
            match v % 4 {
                0 => CacheRoom::Global,
                1 => CacheRoom::Library,
                2 => CacheRoom::Music,
                _ => CacheRoom::Captures,
            }
        }

        fn op_strategy() -> impl Strategy<Value = Op> {
            prop_oneof![
                (0u8..18, 0u8..4, 0u8..4).prop_map(|(key_id, room, dim_idx)| Op::Insert {
                    key_id,
                    room,
                    dim_idx,
                }),
                (0u8..18).prop_map(|key_id| Op::Get { key_id }),
                (0u8..18, 0u8..4).prop_map(|(key_id, room)| Op::MarkFailed { key_id, room }),
                (0u8..18).prop_map(|key_id| Op::Remove { key_id }),
                (0u8..4).prop_map(|room| Op::EvictRoom { room }),
                (0u8..4, 0u8..12)
                    .prop_map(|(room, max_entries)| Op::EvictRoomBudget { room, max_entries }),
                (0u8..4).prop_map(|room| Op::ClearFailed { room }),
                (0u8..4).prop_map(|room| Op::Settle { room }),
                (8u8..24).prop_map(|max_entries| Op::SetBudget { max_entries }),
                Just(Op::RetainLastView),
                (0u8..18).prop_map(|key_id| Op::BeginViewGet { key_id }),
            ]
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(96))]

            #[test]
            fn prop_image_lru_cache_preserves_accounting_order_and_global_protection(
                ops in prop::collection::vec(op_strategy(), 1..80)
            ) {
                let ic = ImageCache::new(Arc::new(|| {}));
                let cache = std::cell::RefCell::new(ImageLruCache::new(2 << 20, 10));
                let dims = [64.0f32, 128.0, 256.0, 480.0];
                for op in ops {
                    match op {
                        Op::Insert { key_id, room, dim_idx } => {
                            let key = format!("rem:k{key_id}@64");
                            let img = ic.rgba(4, 4, vec![key_id.wrapping_mul(13); 64]);
                            let _ = img.wait();
                            cache.borrow_mut().insert(
                                key,
                                Some(img),
                                room_of(room),
                                dims[(dim_idx as usize) % dims.len()],
                                1.0,
                            );
                        }
                        Op::Get { key_id } => {
                            let key = format!("rem:k{key_id}@64");
                            let _ = cache.borrow_mut().get(&key, Some(&ic));
                        }
                        Op::MarkFailed { key_id, room } => {
                            let key = format!("rem:k{key_id}@64");
                            let _ = cache.borrow_mut().mark_failed(key, room_of(room));
                        }
                        Op::Remove { key_id } => {
                            let key = format!("rem:k{key_id}@64");
                            cache.borrow_mut().remove(&key);
                        }
                        Op::EvictRoom { room } => {
                            let _ = cache.borrow_mut().evict_room(room_of(room));
                        }
                        Op::EvictRoomBudget { room, max_entries } => {
                            let _ = cache.borrow_mut().evict_room_to_budget(
                                room_of(room),
                                1 << 20,
                                max_entries as usize,
                            );
                        }
                        Op::ClearFailed { room } => {
                            cache.borrow_mut().clear_failed_for_room(room_of(room));
                        }
                        Op::Settle { room } => {
                            let _ = cache.borrow_mut().settle_pending_for_room(room_of(room));
                        }
                        Op::SetBudget { max_entries } => {
                            cache.borrow_mut().set_budget(2 << 20, max_entries as usize);
                        }
                        Op::RetainLastView => {
                            let _ = cache.borrow_mut().retain_last_view();
                        }
                        Op::BeginViewGet { key_id } => {
                            let _view = ViewBuild::begin(&cache);
                            let key = format!("rem:k{key_id}@64");
                            let _ = cache.borrow_mut().get(&key, Some(&ic));
                        }
                    }
                    let lru = cache.borrow();
                    lru.assert_invariants();
                    prop_assert!(lru.len() <= lru.max_entries());
                    prop_assert!(lru.pending_len() <= MAX_PENDING_WATCH);
                    prop_assert!(lru.total_bytes() <= lru.max_bytes() || lru.len() <= 1);
                }
            }
        }
    }
}
