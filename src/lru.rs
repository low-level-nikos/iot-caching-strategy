use std::{collections::HashMap, hash::Hash, ptr, sync::Arc};
use thiserror::Error;

pub trait Key: Eq + Hash + Clone {}
impl<T: Eq + Hash + Clone> Key for T {}

struct Node<K, V>
where
    V: ?Sized,
{
    key: K,
    left: *mut Node<K, V>,
    right: *mut Node<K, V>,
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
            left: ptr::null_mut(),
            right: ptr::null_mut(),
            data: Arc::from(data),
        }
    }
}

#[derive(Debug)]
pub struct LRU<K, V>
where
    K: Key,
    V: ?Sized,
{
    start: *mut Node<K, V>,
    end: *mut Node<K, V>,
    size: usize,
    capacity: usize,
    key_map: HashMap<K, *mut Node<K, V>>,
}

unsafe impl<K, V> Send for LRU<K, V>
where
    K: Send + Key,
    V: Send + ?Sized,
{
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum LRUError {
    #[error("The key already exists.")]
    KeyAlreadyExists,
    #[error("The key does not exist.")]
    KeyDoesNotExist,
}

impl<K, V> Drop for LRU<K, V>
where
    K: Key,
    V: ?Sized,
{
    fn drop(&mut self) {
        for node_ptr in self.key_map.values() {
            unsafe { drop(Box::from_raw(*node_ptr)) };
        }
    }
}

impl<K, V> LRU<K, V>
where
    K: Key,
    V: ?Sized,
{
    pub fn new(capacity: usize) -> Self {
        LRU {
            start: ptr::null_mut(),
            end: ptr::null_mut(),
            size: 0,
            capacity,
            key_map: HashMap::new(),
        }
    }

    pub fn add<W>(&mut self, key: K, data: W) -> Result<(), LRUError>
    where
        Arc<V>: From<W>,
    {
        if self.capacity == 0 {
            return Ok(());
        }
        if self.key_map.contains_key(&key) {
            return Err(LRUError::KeyAlreadyExists);
        }
        // important to run first to cover the case capacity=1 for fitting with node.right=self.start
        if self.size >= self.capacity {
            self.remove_end();
        }
        let mut node = Box::new(Node::new(key.clone(), data));
        node.right = self.start;
        let node_ptr = Box::into_raw(node);
        if self.start.is_null() {
            self.end = node_ptr;
        } else {
            let start_mut = unsafe { self.start.as_mut_unchecked() };
            start_mut.left = node_ptr;
        }
        self.start = node_ptr;
        self.key_map.insert(key, node_ptr);
        self.size += 1;
        Ok(())
    }

    pub fn get(&mut self, key: &K) -> Option<Arc<V>> {
        self.key_map.get(key).copied().map(|node_ptr| {
            self.move_to_start(node_ptr);
            unsafe { node_ptr.as_ref_unchecked().data.clone() }
        })
    }

    pub fn has(&self, key: &K) -> bool {
        self.key_map.contains_key(key)
    }

    pub fn update<W>(&mut self, key: &K, data: W) -> Result<(), LRUError>
    where
        Arc<V>: From<W>,
    {
        if let Some(node_ptr) = self.key_map.get(key) {
            unsafe {
                node_ptr.as_mut_unchecked().data = Arc::from(data);
            }
            self.move_to_start(*node_ptr);
            Ok(())
        } else {
            Err(LRUError::KeyDoesNotExist)
        }
    }

    fn move_to_start(&mut self, node_ptr: *mut Node<K, V>) {
        let node_mut = unsafe { node_ptr.as_mut_unchecked() };
        if self.size < 2 || node_mut.left.is_null() {
            return;
        }
        let node_left_mut = unsafe { node_mut.left.as_mut_unchecked() };
        node_left_mut.right = node_mut.right;
        if let Some(node_right_mut) = unsafe { node_mut.right.as_mut() } {
            node_right_mut.left = node_mut.left;
        } else {
            self.end = node_mut.left;
        }
        let start_mut = unsafe { self.start.as_mut_unchecked() };
        start_mut.left = node_ptr;
        node_mut.right = self.start;
        node_mut.left = ptr::null_mut();
        self.start = node_ptr;
    }

    fn remove_end(&mut self) {
        if self.size == 0 {
            return;
        }
        let end_node = unsafe { Box::from_raw(self.end) };
        self.key_map.remove(&end_node.key);
        if end_node.left.is_null() {
            self.start = ptr::null_mut();
            self.end = ptr::null_mut();
        } else {
            self.end = end_node.left;
            unsafe {
                end_node.left.as_mut_unchecked().right = ptr::null_mut();
            }
        }
        self.size -= 1;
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
