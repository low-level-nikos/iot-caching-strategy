use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex},
};

pub trait Key: Eq + Hash + Clone {}
impl<T: Eq + Hash + Clone> Key for T {}

#[repr(align(64))]
struct MutextWrapper<T> {
    mutex: Mutex<T>,
}

pub struct PlainSharded<K, V>
where
    K: Key,
    V: ?Sized,
{
    shards: Vec<MutextWrapper<HashMap<K, Arc<V>>>>,
    shard_capacity: usize,
    size_exceeded_buf: usize,
}

impl<K, V> PlainSharded<K, V>
where
    K: Key,
    V: ?Sized,
{
    pub fn new(shard_count: usize, shard_capacity: usize, size_exceeded_buf: usize) -> Self {
        assert!(shard_count > 0, "shard_count must be greater than 0");
        PlainSharded {
            shards: Vec::from_fn(shard_count, |_| MutextWrapper {
                mutex: Mutex::new(HashMap::with_capacity(shard_capacity)),
            }),
            shard_capacity,
            size_exceeded_buf,
        }
    }

    fn shard(&self, key: &K) -> &Mutex<HashMap<K, Arc<V>>> {
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        let shard_idx = (hasher.finish() as usize) % self.shards.len();
        &self.shards[shard_idx].mutex
    }

    pub fn add<W>(&self, key: K, data: W)
    where
        Arc<V>: From<W>,
        K: Clone,
    {
        let shard = &mut *self.shard(&key).lock().unwrap();
        self.add_internal(shard, key, data);
    }

    fn add_internal<W>(&self, shard: &mut HashMap<K, Arc<V>>, key: K, data: W)
    where
        Arc<V>: From<W>,
        K: Clone,
    {
        if shard.len() >= self.shard_capacity.saturating_add(self.size_exceeded_buf) {
            let keys = shard
                .keys()
                .take(self.size_exceeded_buf + 1)
                .cloned()
                .collect::<Vec<K>>();
            for key in keys {
                shard.remove(&key);
            }
        }
        shard.insert(key, Arc::from(data));
    }

    pub fn get(&self, key: &K) -> Option<Arc<V>> {
        self.shard(key).lock().unwrap().get(key).cloned()
    }

    pub fn update<W>(&self, key: &K, data: W)
    where
        Arc<V>: From<W>,
    {
        let shard = &mut *self.shard(key).lock().unwrap();
        self.update_interal(shard, key, data);
    }

    fn update_interal<W>(&self, shard: &mut HashMap<K, Arc<V>>, key: &K, data: W)
    where
        Arc<V>: From<W>,
    {
        if let Some(entry) = shard.get_mut(key) {
            *entry = Arc::from(data);
        } else {
            self.add_internal(shard, key.clone(), data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn add_and_get() {
        let cache = PlainSharded::<u64, String>::new(4, 10, 2);
        assert!(cache.get(&1).is_none());

        cache.add(1, "alpha".to_string());
        let val = cache.get(&1).expect("key should exist");
        assert_eq!(*val, "alpha");
    }

    #[test]
    fn update_existing_and_missing_key() {
        let cache = PlainSharded::<u64, String>::new(4, 10, 2);

        // Missing key should insert via internal add without deadlocking.
        cache.update(&10, "first".to_string());
        assert_eq!(*cache.get(&10).unwrap(), "first");

        // Existing key should replace the value.
        cache.update(&10, "second".to_string());
        assert_eq!(*cache.get(&10).unwrap(), "second");
    }

    #[test]
    fn eviction_triggers_when_capacity_plus_buffer_reached() {
        // 1 shard so all keys land in the same map deterministically.
        // Capacity = 2, buffer = 2 -> eviction triggers once len >= 4 before inserting #5.
        let cache = PlainSharded::<usize, usize>::new(1, 2, 2);

        for i in 0..4 {
            cache.add(i, i * 10);
        }
        assert_eq!(cache.shards[0].mutex.lock().unwrap().len(), 4);

        // 5th insert evicts `size_exceeded_buf` (2) entries, then inserts key 4.
        cache.add(4, 40);
        let len_after = cache.shards[0].mutex.lock().unwrap().len();
        assert_eq!(len_after, 2);
        assert_eq!(*cache.get(&4).unwrap(), 40);
    }

    #[test]
    fn concurrent_add_and_get() {
        let cache = Arc::new(PlainSharded::<usize, usize>::new(8, 128, 16));

        thread::scope(|s| {
            for t in 0..4 {
                let c = Arc::clone(&cache);
                s.spawn(move || {
                    for i in 0..100 {
                        let key = t * 100 + i;
                        c.add(key, key);
                        assert_eq!(*c.get(&key).unwrap(), key);
                    }
                });
            }
        });
    }

    #[test]
    #[should_panic(expected = "shard_count must be greater than 0")]
    fn zero_shards_panics() {
        let _ = PlainSharded::<u64, u64>::new(0, 8, 2);
    }
}
