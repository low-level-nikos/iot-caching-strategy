use std::{
    hint,
    ops::Deref,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
    time::{Duration, Instant},
};

use thiserror::Error;

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("Could not acquire the lock within the timeout period.")]
    AcquireLockTimeout,
}

#[repr(align(64))]
struct Slot<T> {
    value_ptr: AtomicPtr<T>,
    readers: AtomicU32,
    has_writer: AtomicBool,
}

impl<T> Slot<T> {
    fn new() -> Self {
        Slot {
            value_ptr: AtomicPtr::new(ptr::null_mut()),
            readers: AtomicU32::new(0),
            has_writer: AtomicBool::new(false),
        }
    }
}

impl<T> Drop for Slot<T> {
    fn drop(&mut self) {
        let raw_ptr = self.value_ptr.load(Ordering::Acquire);
        if !raw_ptr.is_null() {
            drop(unsafe { Box::from_raw(raw_ptr) });
        }
    }
}

pub struct FixedCache<T> {
    slots: Vec<Slot<T>>,
}

unsafe impl<T: Sync + Send> Sync for FixedCache<T> {}
unsafe impl<T: Sync + Send> Send for FixedCache<T> {}

pub struct ReadGuard<'a, T> {
    slot: &'a Slot<T>,
    value: *const T,
}

impl<'a, T> Drop for ReadGuard<'a, T> {
    fn drop(&mut self) {
        self.slot.readers.fetch_sub(1, Ordering::Release);
    }
}

impl<'a, T> Deref for ReadGuard<'a, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { self.value.as_ref_unchecked() }
    }
}

impl<T> FixedCache<T> {
    /// The cached produced uses a vector to hold data by index.
    /// This means consumers should have a key to index map at their disposal.
    pub fn new(capacity: usize) -> Self {
        FixedCache {
            slots: Vec::from_fn(capacity, |_| Slot::new()),
        }
    }

    /// Read the value at a given index. Ensure to consume the returned values soon
    /// since it will spin-block other writers from accessing this index.
    /// The timeout applies for safety reasons, since spinning locks can block the thread
    /// with large CPU resources when not obtained in reasonable time.
    pub fn read(&self, idx: usize, timeout: Duration) -> Result<Option<ReadGuard<'_, T>>, Error> {
        let slot = &self.slots[idx];
        let start = Instant::now();
        let timeout_check_period = 256_u32; // must be power of 2
        let mut iter_count = 0;
        loop {
            if iter_count > 0
                && iter_count & (timeout_check_period - 1) == 0
                && start.elapsed().ge(&timeout)
            {
                return Err(Error::AcquireLockTimeout);
            }
            iter_count = iter_count.wrapping_add(1);
            if !slot.has_writer.load(Ordering::Acquire) {
                slot.readers.fetch_add(1, Ordering::SeqCst);
                if !slot.has_writer.load(Ordering::Acquire) {
                    break;
                } else {
                    slot.readers.fetch_sub(1, Ordering::Release);
                }
            }
            hint::spin_loop();
        }
        let raw_ptr = slot.value_ptr.load(Ordering::Acquire);
        if let Some(value) = unsafe { raw_ptr.as_ref() } {
            Ok(Some(ReadGuard { slot, value }))
        } else {
            slot.readers.fetch_sub(1, Ordering::Release);
            Ok(None)
        }
    }

    /// Write a given value into the index. This method panics in case the index
    /// is not within 0..capacity.
    /// The timeout applies for safety reasons, since spinning locks can block the thread
    /// with large CPU resources when not obtained in reasonable time.
    pub fn write(&self, idx: usize, value: T, timeout: Duration) -> Result<(), Error> {
        let slot = &self.slots[idx];
        let start = Instant::now();
        let timeout_check_period = 256_u32; // must be power of 2
        let mut iter_count = 0;
        loop {
            if iter_count > 0
                && iter_count & (timeout_check_period - 1) == 0
                && start.elapsed().ge(&timeout)
            {
                return Err(Error::AcquireLockTimeout);
            }
            iter_count = iter_count.wrapping_add(1);
            if slot.readers.load(Ordering::Acquire) == 0
                && slot
                    .has_writer
                    .compare_exchange(
                        false,
                        true,
                        Ordering::SeqCst, //TODO test with Release here
                        Ordering::Relaxed,
                    )
                    .is_ok()
            {
                if slot.readers.load(Ordering::Acquire) == 0 {
                    break;
                } else {
                    slot.has_writer.store(false, Ordering::Release);
                }
            }
            hint::spin_loop();
        }
        let old_value_ptr = slot
            .value_ptr
            .swap(Box::into_raw(Box::new(value)), Ordering::AcqRel);
        if !old_value_ptr.is_null() {
            unsafe {
                drop(Box::from_raw(old_value_ptr));
            }
        }
        slot.has_writer.store(false, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod fixed_lock_free_tests {
    use super::*;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering as StdOrdering},
    };
    use std::thread;

    #[derive(Debug)]
    struct DropCounter<'a> {
        id: u32,
        value: u64,
        drops: &'a AtomicUsize,
    }

    impl<'a> Drop for DropCounter<'a> {
        fn drop(&mut self) {
            self.drops.fetch_add(1, StdOrdering::Relaxed);
        }
    }

    #[test]
    fn read_empty_slot_returns_none() {
        let cache = FixedCache::<u64>::new(4);
        let res = cache.read(0, Duration::from_millis(50)).unwrap();
        assert!(res.is_none());
    }

    #[test]
    fn write_and_read_single_value() {
        let cache = FixedCache::new(2);
        cache.write(1, 42_u64, Duration::from_millis(50)).unwrap();

        let guard = cache.read(1, Duration::from_millis(50)).unwrap().unwrap();
        assert_eq!(*guard, 42);
    }

    #[test]
    fn overwrite_and_drop_reclaims_old_values() {
        let drops = AtomicUsize::new(0);
        {
            let cache = FixedCache::new(1);
            cache
                .write(
                    0,
                    DropCounter {
                        id: 1,
                        value: 100,
                        drops: &drops,
                    },
                    Duration::from_millis(50),
                )
                .unwrap();
            assert_eq!(drops.load(StdOrdering::Relaxed), 0);

            // Overwriting index 0 drops the first value.
            cache
                .write(
                    0,
                    DropCounter {
                        id: 2,
                        value: 200,
                        drops: &drops,
                    },
                    Duration::from_millis(50),
                )
                .unwrap();
            assert_eq!(drops.load(StdOrdering::Relaxed), 1);

            {
                let guard = cache.read(0, Duration::from_millis(50)).unwrap().unwrap();
                assert_eq!(guard.id, 2);
                assert_eq!(guard.deref().value, 200);
            }
        }

        // Dropping FixedCache drops the remaining value in slot 0.
        assert_eq!(drops.load(StdOrdering::Relaxed), 2);
    }

    #[test]
    fn write_times_out_while_read_guard_is_held() {
        let cache = FixedCache::new(1);
        cache.write(0, 10_u64, Duration::from_millis(50)).unwrap();

        let guard = cache.read(0, Duration::from_millis(50)).unwrap().unwrap();
        assert_eq!(*guard, 10);

        // Because `guard` is still alive (`readers == 1`), `write` cannot proceed.
        let err = cache
            .write(0, 20_u64, Duration::from_millis(1))
            .unwrap_err();
        assert_eq!(err, Error::AcquireLockTimeout);

        // Value remains unchanged after failed write.
        assert_eq!(*guard, 10);

        drop(guard);

        // Now that the reader guard is dropped, write succeeds.
        cache.write(0, 20_u64, Duration::from_millis(50)).unwrap();
        let updated = cache.read(0, Duration::from_millis(50)).unwrap().unwrap();
        assert_eq!(*updated, 20);
    }

    #[test]
    fn concurrent_readers_and_writer_on_single_slot() {
        let cache = Arc::new(FixedCache::new(1));
        cache.write(0, 0_u64, Duration::from_millis(100)).unwrap();

        let barrier = Arc::new(Barrier::new(3));
        let mut handles = Vec::new();

        // Writer thread
        {
            let cache = Arc::clone(&cache);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                for v in 1..=15_u64 {
                    let _ = cache.write(0, v, Duration::from_secs(5));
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
                    if let Ok(Some(guard)) = cache.read(0, Duration::from_secs(5)) {
                        let _observed = *guard;
                        drop(guard);
                    }
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let final_guard = cache.read(0, Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(*final_guard, 15);
    }
}
