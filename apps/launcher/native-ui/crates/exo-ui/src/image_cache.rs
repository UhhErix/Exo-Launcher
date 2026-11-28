use rune::{Image, ImageCache};
use std::collections::HashMap;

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

const MAX_PENDING_WATCH: usize = 1024;

pub struct ImageLruCache {
    entries: HashMap<String, CacheEntry>,
    total_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    tick: u64,
    pending: Vec<PendingWatch>,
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
            total_bytes: 0,
            max_bytes: max_bytes.max(1 << 20),
            max_entries: max_entries.max(8),
            tick: 0,
            pending: Vec::new(),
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

    #[allow(dead_code)]
    pub fn settle_pending(&mut self) -> (bool, bool) {
        let before = self.pending.len();
        self.pending.retain(|w| !w.image.is_ready());
        (self.pending.len() < before, !self.pending.is_empty())
    }

    pub fn settle_pending_for_room(&mut self, active: CacheRoom) -> (bool, bool) {
        let mut visible_settled = false;
        let mut visible_waiting = false;
        self.pending.retain(|w| {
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
        matches!(self.entries.get(key), Some(e) if e.image.is_none())
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    pub fn get(&mut self, key: &str, cache: Option<&ImageCache>) -> Option<Option<Image>> {
        let tick = self.next_tick();
        let mut needs_evict = false;
        let out = {
            let entry = self.entries.get_mut(key)?;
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
            entry.image.clone()
        };
        if needs_evict {
            self.evict_to_budget(Some(key));
        }
        Some(out)
    }

    pub fn stage(&self, key: &str) -> usize {
        self.entries.get(key).map_or(0, |e| e.stage)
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
        if let Some(img) = image.as_ref()
            && self.pending.len() < MAX_PENDING_WATCH
        {
            self.pending.push(PendingWatch {
                image: img.clone(),
                room,
            });
        }
        let pending_est = if image.is_some() {
            estimate_pending_bytes(dim_pt, scale)
        } else {
            0
        };
        let bytes = match image.as_ref() {
            Some(img) => {
                let actual = img.decoded_bytes();
                if actual > 0 {
                    actual
                } else if img.error().is_some() {
                    0
                } else {
                    pending_est
                }
            }
            None => 0,
        };
        if let Some(old) = self.entries.insert(
            key.clone(),
            CacheEntry {
                image,
                room,
                last_used: tick,
                bytes,
                pending_est,
                stage,
            },
        ) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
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

    pub fn evict_room(&mut self, room: CacheRoom) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, e| e.room != room);
        self.pending.retain(|w| w.room != room);
        self.recompute_bytes();
        before.saturating_sub(self.entries.len())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.pending.clear();
        self.total_bytes = 0;
    }

    fn recompute_bytes(&mut self) {
        self.total_bytes = self.entries.values().map(|e| e.bytes).sum();
    }

    fn evict_to_budget(&mut self, protect: Option<&str>) {
        while (self.total_bytes > self.max_bytes || self.entries.len() > self.max_entries)
            && !self.entries.is_empty()
        {
            let victim = self
                .entries
                .iter()
                .filter(|(k, e)| {
                    (protect.is_none_or(|p| k.as_str() != p) || self.entries.len() == 1)
                        && (e.room != CacheRoom::Global || self.entries.len() <= 2)
                })
                .min_by_key(|(_, e)| e.last_used)
                .or_else(|| {
                    self.entries
                        .iter()
                        .filter(|(k, _)| {
                            protect.is_none_or(|p| k.as_str() != p) || self.entries.len() == 1
                        })
                        .min_by_key(|(_, e)| e.last_used)
                })
                .map(|(k, _)| k.clone());
            let Some(k) = victim else {
                break;
            };
            if let Some(old) = self.entries.remove(&k) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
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
}
