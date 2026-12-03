use std::{collections::HashMap, hash::Hash, sync::Arc};
use thiserror::Error;

pub trait Key: Eq + Hash {}
impl<T: Eq + Hash + Clone> Key for T {}

#[derive(Debug)]
struct Node<K, V>
where
    V: ?Sized,
{
    key: K,
    left: Option<usize>,
    right: Option<usize>,
    data: Arc<V>,
}

impl<K, V> Node<K, V>
where
    K: Key,
    V: ?Sized,
{
    // The intention of using Arc<V> instead of Arc<W> is as follows:
    // - the data stored in the DS are produced be Arc::from(data: W)
    // - in particular for W = Vec<T>, Arc::from return Arc<[T]> instead of Arc<Vec<T>>
    // - Arc<[T]> is more memory efficient since the (unsized) data are store next to the Arc counter
    // - in contrast, Arc<Vec<T>> stores the actual data in a seperate heap allocation
    fn new<W>(key: K, data: W) -> Self
    where
        Arc<V>: From<W>,
    {
        Node {
            key,
            left: None,
            right: None,
            data: Arc::from(data),
        }
    }
}

/// This represents a LRU cache which size is fixed.
#[derive(Debug)]
pub struct LRU<K, V>
where
    K: Key,
    V: ?Sized,
{
    start: Option<usize>,
    end: Option<usize>,
    next_init_idx: usize,
    key_map: HashMap<K, usize>,
    cache: Vec<Option<Node<K, V>>>,
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum LRUError {
    #[error("The key already exists.")]
    KeyAlreadyExists,
    #[error("The key does not exist.")]
    KeyDoesNotExist,
}

impl<K, V> LRU<K, V>
where
    K: Key,
    V: ?Sized,
{
    pub fn new(capacity: usize) -> Self {
        LRU {
            start: None,
            end: None,
            next_init_idx: 0,
            key_map: HashMap::new(),
            cache: Vec::from_fn(capacity, |_| None),
        }
    }

    // Returns the current end_idx and sets its left has new end if exists.
    fn free_end_idx(&mut self) -> usize {
        let end_idx = self.end.unwrap();
        let end_ref = self.cache[end_idx].as_ref().unwrap();
        self.key_map.remove(&end_ref.key);
        if let Some(end_left) = end_ref.left {
            self.cache[end_left].as_mut().unwrap().right = None;
            self.end = Some(end_left);
        }
        end_idx
    }

    pub fn add<W>(&mut self, key: K, data: W) -> Result<(), LRUError>
    where
        Arc<V>: From<W>,
        K: Clone,
    {
        if self.cache.is_empty() {
            return Ok(());
        }
        if self.key_map.contains_key(&key) {
            return Err(LRUError::KeyAlreadyExists);
        }
        let node_idx = if self.next_init_idx < self.cache.len() {
            // cache still fills up
            let idx = self.next_init_idx;
            self.next_init_idx += 1;
            idx
        } else {
            // cache is full and slot of current end will be used
            self.free_end_idx()
        };
        let mut node = Node::new(key.clone(), data);
        // make the node the new start
        node.right = if self.cache.len() > 1 {
            self.start
        } else {
            None
        };
        // treats capacity = 1 case
        if let Some(start_idx) = self.start
            && start_idx != node_idx
        {
            let start_mut = self.cache[start_idx].as_mut().unwrap();
            start_mut.left = Some(node_idx);
        } else {
            self.end = Some(node_idx); // then node_idx = 0 and no entries yet
        }
        self.start = Some(node_idx);
        self.key_map.insert(key, node_idx);
        self.cache[node_idx] = Some(node);
        Ok(())
    }

    pub fn get(&mut self, key: &K) -> Option<Arc<V>> {
        self.key_map.get(key).copied().map(|node_idx| {
            self.move_to_start(node_idx);
            let node_ref = self.cache[node_idx].as_ref().unwrap();
            node_ref.data.clone()
        })
    }

    pub fn update<W>(&mut self, key: &K, data: W) -> Result<(), LRUError>
    where
        Arc<V>: From<W>,
    {
        if let Some(node_idx) = self.key_map.get(key) {
            let node_mut = self.cache[*node_idx].as_mut().unwrap();
            node_mut.data = Arc::from(data);
            self.move_to_start(*node_idx);
            Ok(())
        } else {
            Err(LRUError::KeyDoesNotExist)
        }
    }

    fn move_to_start(&mut self, node_idx: usize) {
        let node_ref = self.cache[node_idx].as_ref().unwrap();
        if node_ref.left.is_none() {
            return;
        }
        let (node_left_idx, node_right) = (node_ref.left.unwrap(), node_ref.right);
        let node_left_mut = self.cache[node_left_idx].as_mut().unwrap();
        node_left_mut.right = node_right;
        if let Some(node_right_id) = node_right {
            let node_right_mut = self.cache[node_right_id].as_mut().unwrap();
            node_right_mut.left = Some(node_left_idx);
        } else {
            self.end = Some(node_left_idx);
        }
        let start_mut = self.cache[self.start.unwrap()].as_mut().unwrap();
        start_mut.left = Some(node_idx);
        let node_mut = self.cache[node_idx].as_mut().unwrap();
        node_mut.right = self.start;
        node_mut.left = None;
        self.start = Some(node_idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_get_basic() {
        let mut lru = LRU::new(3);
        assert!(lru.add("a", vec![1, 2]).is_ok());
        assert!(lru.add("b", vec![3, 4]).is_ok());

        assert_eq!(lru.get(&"a").as_deref(), Some(vec![1, 2].as_slice()));
        assert_eq!(lru.get(&"b").as_deref(), Some(vec![3, 4].as_slice()));
        assert!(lru.get(&"missing").is_none());
    }

    #[test]
    fn duplicate_add_returns_error() {
        let mut lru = LRU::new(2);
        assert!(lru.add(1_u32, vec![10]).is_ok());
        assert!(matches!(
            lru.add(1_u32, vec![20]),
            Err(LRUError::KeyAlreadyExists)
        ));
        assert_eq!(lru.get(&1_u32).as_deref(), Some(vec![10].as_slice()));
    }

    #[test]
    fn evicts_least_recently_used_on_capacity() {
        let mut lru = LRU::new(2);
        lru.add("k1", vec![1]).unwrap();
        lru.add("k2", vec![2]).unwrap();

        // Touch k1 so k2 becomes the least recently used
        assert!(lru.get(&"k1").is_some());

        // Adding k3 should evict k2, keeping k1 and k3
        lru.add("k3", vec![3]).unwrap();
        assert!(lru.get(&"k2").is_none());
        assert_eq!(lru.get(&"k1").as_deref(), Some(vec![1].as_slice()));
        assert_eq!(lru.get(&"k3").as_deref(), Some(vec![3].as_slice()));
    }

    #[test]
    fn update_existing_and_missing_key() {
        let mut lru = LRU::new(2);
        assert!(matches!(
            lru.update(&"nope", vec![9]),
            Err(LRUError::KeyDoesNotExist)
        ));

        lru.add("k1", vec![1]).unwrap();
        lru.update(&"k1", vec![42]).unwrap();
        assert_eq!(lru.get(&"k1").as_deref(), Some(vec![42].as_slice()));
    }

    #[test]
    fn capacity_one_eviction_and_promotion() {
        let mut lru = LRU::new(1);
        lru.add("a", vec![1]).unwrap();
        assert!(lru.get(&"a").is_some());

        lru.add("b", vec![2]).unwrap();
        assert!(lru.get(&"a").is_none());
        assert_eq!(lru.get(&"b").as_deref(), Some(vec![2].as_slice()));
    }

    #[test]
    fn move_tail_node_to_front_then_evict_new_tail() {
        let mut lru = LRU::new(3);
        lru.add(1, vec![1]).unwrap();
        lru.add(2, vec![2]).unwrap();
        lru.add(3, vec![3]).unwrap();
        // Order from start to end is currently: 3 -> 2 -> 1

        // Promote tail (1) to start -> becomes 1 -> 3 -> 2
        assert!(lru.get(&1).is_some());

        // Adding 4 should evict 2 (the new end), not 1
        lru.add(4, vec![4]).unwrap();
        assert!(lru.get(&2).is_none());
        assert_eq!(lru.get(&1).as_deref(), Some(vec![1].as_slice()));
        assert_eq!(lru.get(&3).as_deref(), Some(vec![3].as_slice()));
        assert_eq!(lru.get(&4).as_deref(), Some(vec![4].as_slice()));
    }
}
