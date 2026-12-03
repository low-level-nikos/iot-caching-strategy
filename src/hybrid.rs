use std::{collections::HashMap, sync::Arc};

use crate::{fixed::FixedCache, lru::Key, lru_sharded::LRUSharded};

pub struct HybridCache<K, V>
where
    V: ?Sized,
    K: Key,
{
    fixed: FixedCache<V>,
    fixed_map: HashMap<K, usize>,
    lru_sharded: LRUSharded<K, V>,
}

impl<K, V> HybridCache<K, V>
where
    V: ?Sized,
    K: Key,
{
    pub fn new(lru_chard_count: usize, lru_chard_capacity: usize, keys: &[K]) -> Self {
        HybridCache {
            fixed: FixedCache::new(keys.len()),
            fixed_map: keys
                .iter()
                .enumerate()
                .map(|(i, k)| (k.clone(), i))
                .collect(),
            lru_sharded: LRUSharded::new(lru_chard_count, lru_chard_capacity),
        }
    }

    pub fn get(&self, key: &K) -> Option<Arc<V>> {
        match self.fixed_map.get(key) {
            Some(idx) => self.fixed.read(*idx),
            None => self.lru_sharded.get(key),
        }
    }

    pub fn insert<W>(&self, key: &K, data: W)
    where
        Arc<V>: From<W>,
    {
        if let Some(idx) = self.fixed_map.get(key) {
            self.fixed.write(*idx, data);
        } else {
            if self.lru_sharded.has(key) {
                self.lru_sharded.update(key, data).unwrap();
            } else {
                self.lru_sharded.add(key.clone(), data).unwrap();
            }
        }
    }
}

#[cfg(all(test, feature = "hybrid"))]
mod tests {
    use super::*;

    #[test]
    fn hybrid_cache_routes_fixed_and_lru_keys() {
        let fixed_keys = ["pinned_a", "pinned_b"];
        let cache = HybridCache::<&str, str>::new(2, 4, &fixed_keys);

        // Missing keys initially return None
        assert!(cache.get(&"pinned_a").is_none());
        assert!(cache.get(&"dynamic_1").is_none());

        // Insert into fixed slot and LRU shard
        cache.insert(&"pinned_a", "fixed_val_1");
        cache.insert(&"dynamic_1", "lru_val_1");

        assert_eq!(cache.get(&"pinned_a"), Some(Arc::from("fixed_val_1")));
        assert_eq!(cache.get(&"dynamic_1"), Some(Arc::from("lru_val_1")));

        // Overwrite existing fixed key and update existing LRU key
        cache.insert(&"pinned_a", "fixed_val_2");
        cache.insert(&"dynamic_1", "lru_val_2");

        assert_eq!(cache.get(&"pinned_a"), Some(Arc::from("fixed_val_2")));
        assert_eq!(cache.get(&"dynamic_1"), Some(Arc::from("lru_val_2")));
    }
}
