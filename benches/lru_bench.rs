use std::hint::black_box;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::Instant;

use iot_caching_strategy::lru::LRU;

fn main() {
    let capacity = 1_024usize;
    let ops_per_thread = 50_000usize;

    for threads in [1usize, 2, 4, 8] {
        let mut lru = LRU::<u64, [u8]>::new(capacity);
        for k in 0..(capacity as u64) {
            let _ = lru.add(k, vec![1u8; 64]);
        }

        let cache = Arc::new(Mutex::new(lru));
        let barrier = Arc::new(Barrier::new(threads + 1));

        let handles: Vec<_> = (0..threads)
            .map(|tid| {
                let cache = Arc::clone(&cache);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    for i in 0..ops_per_thread {
                        let key = ((tid * ops_per_thread + i) % (capacity * 2)) as u64;
                        let mut guard = cache.lock().unwrap();
                        let _ = black_box(guard.get(&key));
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
            "threads={threads} total_time={elapsed:?} throughput={ops_per_sec:.0} ops/s"
        );
    }
}