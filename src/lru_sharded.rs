use std::{
    hash::{DefaultHasher, Hasher},
    sync::{Arc, Mutex},
};

use crate::lru::{Key, LRU, LRUError};

pub struct LRUSharded<K, V>
where
    K: Key,
    V: ?Sized,
{
    shards: Vec<Mutex<LRU<K, V>>>,
}

impl<K, V> LRUSharded<K, V>
where
    K: Key,
    V: ?Sized,
{
    pub fn new(chard_count: usize, chard_capacity: usize) -> Self {
        LRUSharded {
            shards: Vec::from_fn(chard_count, |_| Mutex::new(LRU::new(chard_capacity))),
        }
    }

    fn shard(&self, key: &K) -> &Mutex<LRU<K, V>> {
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        let shard_idx = (hasher.finish() as usize) % self.shards.len();
        &self.shards[shard_idx]
    }

    pub fn add<W>(&self, key: K, data: W) -> Result<(), LRUError>
    where
        Arc<V>: From<W>,
    {
        self.shard(&key).lock().unwrap().add(key, data)
    }

    pub fn get(&self, key: &K) -> Option<Arc<V>> {
        self.shard(key).lock().unwrap().get(key)
    }

    pub fn has(&self, key: &K) -> bool {
        self.shard(key).lock().unwrap().has(key)
    }

    pub fn update<W>(&self, key: &K, data: W) -> Result<(), LRUError>
    where
        Arc<V>: From<W>,
    {
        self.shard(key).lock().unwrap().update(key, data)
    }
}
