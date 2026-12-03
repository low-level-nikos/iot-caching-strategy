use std::sync::{Arc, Mutex};

#[repr(align(64))]
struct Slot<T>
where
    T: ?Sized,
{
    value: Mutex<Option<Arc<T>>>,
}

impl<T> Slot<T>
where
    T: ?Sized,
{
    fn new() -> Self {
        Slot {
            value: Mutex::new(None),
        }
    }
}

pub struct FixedCache<T>
where
    T: ?Sized,
{
    slots: Vec<Slot<T>>,
}

impl<T> FixedCache<T>
where
    T: ?Sized,
{
    /// The cached produced uses a vector to hold data by index.
    /// This means consumers should have a key to index map at their disposal.
    pub fn new(capacity: usize) -> Self {
        FixedCache {
            slots: Vec::from_fn(capacity, |_| Slot::new()),
        }
    }

    pub fn read(&self, idx: usize) -> Option<Arc<T>> {
        let lock = self.slots[idx]
            .value
            .lock()
            .expect("Could not acquire lock to read slot.");
        lock.as_ref().map(|value| value.clone())
    }

    pub fn write<W>(&self, idx: usize, value: W)
    where
        Arc<T>: From<W>,
    {
        let mut lock = self.slots[idx]
            .value
            .lock()
            .expect("Could not acquire lock to write slot.");
        *lock = Some(Arc::from(value));
    }
}

#[cfg(test)]
mod fixed_tests {
    use super::*;
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };
    use std::thread;

    struct DropCounter<'a> {
        id: u32,
        value: u64,
        drops: &'a AtomicUsize,
    }

    impl<'a> Drop for DropCounter<'a> {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn read_empty_slot_returns_none() {
        let cache = FixedCache::<u64>::new(4);
        assert!(cache.read(0).is_none());
    }

    #[test]
    fn write_and_read_single_value() {
        let cache = FixedCache::new(2);
        cache.write(1, 42_u64);

        let value = cache.read(1).expect("slot 1 should be populated");
        assert_eq!(*value, 42);
    }

    #[test]
    fn overwrite_and_drop_reclaims_old_values() {
        let drops = AtomicUsize::new(0);
        {
            let cache = FixedCache::new(1);
            cache.write(
                0,
                DropCounter {
                    id: 1,
                    value: 100,
                    drops: &drops,
                },
            );
            assert_eq!(drops.load(Ordering::Relaxed), 0);

            // Overwriting slot 0 drops the first value immediately.
            cache.write(
                0,
                DropCounter {
                    id: 2,
                    value: 200,
                    drops: &drops,
                },
            );
            assert_eq!(drops.load(Ordering::Relaxed), 1);
            {
                let current = cache.read(0).expect("slot 0 should contain id 2");
                assert_eq!(current.id, 2);
                assert_eq!(current.value, 200);
            }
        }

        // Dropping FixedCache drops the remaining value in slot 0.
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn held_arc_remains_valid_across_overwrite() {
        let drops = AtomicUsize::new(0);
        let cache = FixedCache::new(1);

        cache.write(
            0,
            DropCounter {
                id: 1,
                value: 10,
                drops: &drops,
            },
        );

        let held = cache.read(0).expect("slot 0 should be populated");
        assert_eq!(held.value, 10);

        // Overwriting replaces the slot's Arc, while `held` keeps id 1 alive.
        cache.write(
            0,
            DropCounter {
                id: 2,
                value: 20,
                drops: &drops,
            },
        );
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        assert_eq!(held.value, 10);

        let latest = cache.read(0).expect("slot 0 should have updated value");
        assert_eq!(latest.value, 20);

        // Dropping `held` now drops id 1; id 2 remains until `latest` and `cache` drop.
        drop(held);
        assert_eq!(drops.load(Ordering::Relaxed), 1);

        drop(latest);
        assert_eq!(drops.load(Ordering::Relaxed), 1);

        drop(cache);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn concurrent_readers_and_writer_on_single_slot() {
        let cache = Arc::new(FixedCache::new(1));
        cache.write(0, 0_u64);

        let barrier = Arc::new(Barrier::new(3));
        let mut handles = Vec::new();

        // Writer thread
        {
            let cache = Arc::clone(&cache);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                for v in 1..=15_u64 {
                    cache.write(0, v);
                }
            }));
        }

        // Two reader threads
        for _ in 0..2 {
            let cache = Arc::clone(&cache);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                for _ in 0..20 {
                    if let Some(value) = cache.read(0) {
                        let _observed = *value;
                        drop(value);
                    }
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let final_value = cache.read(0).expect("slot 0 should hold final value");
        assert_eq!(*final_value, 15);
    }
}
