use rune::{Image, ImageCache};
use std::collections::{BTreeMap, HashMap};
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
    Store,
    Discord,
    Music,
    Pc,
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
        0 => (192 << 20, 384),
        1 => (256 << 20, 448),
        _ => (320 << 20, 512),
    }
}

pub fn bucket_dim(max_dim: f32) -> f32 {
    if max_dim <= 72.0 {
        64.0
    } else if max_dim <= 140.0 {
        128.0
    } else if max_dim <= 216.0 {
        192.0
    } else if max_dim <= 288.0 {
        256.0
    } else if max_dim <= 408.0 {
        384.0
    } else if max_dim <= 512.0 {
        480.0
    } else if max_dim <= 800.0 {
        720.0
    } else {
        1920.0
    }
}

fn estimate_pending_bytes(dim_pt: f32, scale: f32) -> usize {
    let side = (dim_pt * scale.clamp(1.0, 2.5)).ceil().clamp(32.0, 2048.0) as usize;
    side.saturating_mul(side).saturating_mul(16) / 3
}

struct CacheEntry {
    image: Option<Image>,
    room: CacheRoom,
    last_used: u64,
    bytes: usize,
    pending_est: usize,
    stage: usize,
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
    evicted_at: Instant,
}

const MAX_PENDING_WATCH: usize = 1024;

pub struct ImageLruCache {
    entries: HashMap<String, CacheEntry>,
    non_global_order: BTreeMap<u64, String>,
    global_order: BTreeMap<u64, String>,
    failed: HashMap<String, FailedEntry>,
    failed_order: BTreeMap<u64, String>,
    hot_evicted: HashMap<String, HotEvictEntry>,
    total_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    tick: u64,
    pending: HashMap<String, PendingWatch>,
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
            non_global_order: BTreeMap::new(),
            global_order: BTreeMap::new(),
            failed: HashMap::new(),
            failed_order: BTreeMap::new(),
            hot_evicted: HashMap::new(),
            total_bytes: 0,
            max_bytes: max_bytes.max(1 << 20),
            max_entries: max_entries.max(8),
            tick: 0,
            pending: HashMap::new(),
        }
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

    #[cfg(test)]
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    #[cfg(test)]
    pub fn room_count(&self, room: CacheRoom) -> usize {
        self.entries.values().filter(|e| e.room == room).count()
    }

    #[cfg(test)]
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    #[cfg(test)]
    pub fn wait_pending(&self) {
        let images: Vec<Image> = self.pending.values().map(|w| w.image.clone()).collect();
        for img in images {
            let _ = img.wait();
        }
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

    #[allow(dead_code)]
    pub fn settle_pending(&mut self) -> (bool, bool) {
        let before = self.pending.len();
        self.pending.retain(|_, w| !w.image.is_ready());
        (self.pending.len() < before, !self.pending.is_empty())
    }

    pub fn settle_pending_for_room(&mut self, active: CacheRoom) -> (bool, bool) {
        let mut visible_settled = false;
        let mut visible_waiting = false;
        self.pending.retain(|_, w| {
            let visible = w.room == CacheRoom::Global || w.room == active;
            if w.image.is_ready() {
                if visible {
                    visible_settled = true;
                }
                false
            } else {
                if visible {
                    visible_waiting = true;
                }
                true
            }
        });
        (visible_settled, visible_waiting)
    }

    pub fn is_failed(&self, key: &str) -> bool {
        self.failed
            .get(key)
            .is_some_and(|e| e.failed_at.elapsed() < e.cooldown)
            || matches!(self.entries.get(key), Some(e) if e.image.is_none())
    }

    pub fn is_hot_evicted(&self, key: &str) -> bool {
        (self.entries.len() >= self.max_entries || self.total_bytes >= self.max_bytes)
            && self
                .hot_evicted
                .get(key)
                .is_some_and(|e| e.evicted_at.elapsed() < HOT_EVICT_COOLDOWN)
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

    pub fn get(&mut self, key: &str, cache: Option<&ImageCache>) -> Option<Option<Image>> {
        let tick = self.next_tick();
        if let Some(entry) = self.entries.get_mut(key) {
            let mut needs_evict = false;
            let old_tick = entry.last_used;
            let room = entry.room;
            entry.last_used = tick;
            if let Some(ref img) = entry.image {
                if let Some(ic) = cache {
                    ic.touch(img);
                }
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
                    needs_evict = self.total_bytes > self.max_bytes;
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
            if needs_evict {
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
        let pending_est = estimate_pending_bytes(dim_pt, scale);
        let actual = img.decoded_bytes();
        let bytes = if actual > 0 {
            actual
        } else if img.error().is_some() {
            0
        } else {
            pending_est
        };
        if let Some(old) = self.entries.insert(
            key.clone(),
            CacheEntry {
                image: Some(img),
                room,
                last_used: tick,
                bytes,
                pending_est,
                stage,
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
        self.pending.retain(|_, w| w.room != room);
        self.recompute_bytes();
        before.saturating_sub(self.entries.len())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.non_global_order.clear();
        self.global_order.clear();
        self.failed.clear();
        self.failed_order.clear();
        self.hot_evicted.clear();
        self.pending.clear();
        self.total_bytes = 0;
    }

    fn recompute_bytes(&mut self) {
        self.total_bytes = self.entries.values().map(|e| e.bytes).sum();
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
        while (self.total_bytes > self.max_bytes || self.entries.len() > self.max_entries)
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
        assert_eq!(bucket_dim(1440.0), 1920.0);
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

        lru.insert("s".into(), Some(store_img), CacheRoom::Store, 64.0, 1.0);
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
        assert_eq!(lru.settle_pending_for_room(CacheRoom::Store), (true, false));
        assert_eq!(lru.pending_len(), 0);
    }

    #[test]
    fn insert_staged_watches_already_errored_images() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();
        let bad = ic.load_capped(b"not an image".to_vec(), 64.0, 1.0);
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
    fn evict_room_drops_room_pending_watches() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::default();
        let img = ic.rgba(2, 2, vec![50; 16]);
        lru.insert("st".into(), Some(img), CacheRoom::Store, 64.0, 1.0);
        assert_eq!(lru.pending_len(), 1);
        lru.evict_room(CacheRoom::Store);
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
        lru.insert("st-a".into(), Some(img_a), CacheRoom::Store, 64.0, 1.0);
        lru.insert("st-b".into(), Some(img_b), CacheRoom::Store, 64.0, 1.0);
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
            lru.insert(format!("ok-{i}"), Some(img), CacheRoom::Discord, 64.0, 1.0);
        }
        assert_eq!(lru.len(), 16);

        for i in 0..128 {
            assert!(lru.mark_failed(format!("fail-dc-{i}"), CacheRoom::Discord));
        }
        assert!(lru.mark_failed("fail-store-0".into(), CacheRoom::Store));
        assert_eq!(lru.len(), 16);
        assert_eq!(lru.failed_len(), 129);
        assert!(!lru.mark_failed("fail-dc-0".into(), CacheRoom::Discord));
        assert!(matches!(lru.get("fail-dc-0", Some(&ic)), Some(None)));
        assert!(lru.get("ok-0", Some(&ic)).flatten().is_some());

        lru.remove("fail-dc-0");
        assert!(!lru.is_failed("fail-dc-0"));
        assert!(lru.get("fail-dc-0", Some(&ic)).is_none());

        lru.clear_failed_for_room(CacheRoom::Discord);
        assert!(!lru.is_failed("fail-dc-1"));
        assert!(lru.is_failed("fail-store-0"));

        lru.expire_failures_for_test();
        assert!(!lru.is_failed("fail-store-0"));
        assert!(lru.get("fail-store-0", Some(&ic)).is_none());
    }

    #[test]
    fn evict_to_budget_prunes_pending_and_guards_hot_evictions() {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(64 << 20, 8);
        for i in 0..12 {
            let img = ic.rgba(4, 4, vec![(i * 15) as u8; 64]);
            lru.insert(format!("k-{i}"), Some(img), CacheRoom::Discord, 64.0, 1.0);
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
        lru.insert("dup".into(), Some(a), CacheRoom::Discord, 64.0, 1.0);
        lru.insert("dup".into(), Some(b), CacheRoom::Discord, 64.0, 1.0);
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
}
