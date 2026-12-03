use lru::LruCache;
use std::hint::black_box;
use std::num::NonZeroUsize;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::Instant;

fn main() {
    let capacity = 1_024usize;
    let ops_per_thread = 50_000usize;
    let cap = NonZeroUsize::new(capacity).unwrap();

    for threads in [1usize, 2, 4, 8] {
        let mut cache = LruCache::<u64, Arc<[u8]>>::new(cap);
        for k in 0..(capacity as u64) {
            cache.put(k, Arc::from(vec![1u8; 64]));
        }

        let shared = Arc::new(Mutex::new(cache));
        let barrier = Arc::new(Barrier::new(threads + 1));

        let handles: Vec<_> = (0..threads)
            .map(|tid| {
                let shared = Arc::clone(&shared);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    for i in 0..ops_per_thread {
                        let key = ((tid * ops_per_thread + i) % (capacity * 2)) as u64;
                        let mut guard = shared.lock().unwrap();
                        let hit = guard.get(&key).cloned();
                        let _ = black_box(hit);
                    }
                })
            })
            .collect();

        barrier.wait();
        let start = Instant::now();
        for h in handles {
            h.join().unwrap();
        }
        let elapsed = start.elapsed();

        let total_ops = (threads * ops_per_thread) as f64;
        let ops_per_sec = total_ops / elapsed.as_secs_f64();
        println!(
            "lru_crate threads={threads} total_time={elapsed:?} throughput={ops_per_sec:.0} ops/s"
        );
    }
}