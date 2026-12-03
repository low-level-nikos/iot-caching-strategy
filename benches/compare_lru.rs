use iot_caching_strategy::lru::LRU as CustomPtrLru;
use iot_caching_strategy::lru_sharded::LRUSharded;
use iot_caching_strategy::plain_sharded_aligned::PlainSharded as PlainAligned;
use lru::LruCache;
use std::hint::black_box;
use std::num::NonZeroUsize;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn bench_custom_ptr(capacity: usize, ops_per_thread: usize, threads: usize) -> Duration {
    let mut cache = CustomPtrLru::<u64, [u8]>::new(capacity);
    for k in 0..(capacity as u64) {
        let _ = cache.add(k, vec![1u8; 64]);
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
    start.elapsed()
}

fn bench_lru_sharded(
    total_capacity: usize,
    shard_count: usize,
    ops_per_thread: usize,
    threads: usize,
) -> Duration {
    let shard_capacity = (total_capacity / shard_count).max(1);
    let cache = Arc::new(LRUSharded::<u64, [u8]>::new(shard_count, shard_capacity));
    for k in 0..(total_capacity as u64) {
        let _ = cache.add(k, vec![1u8; 64]);
    }

    let barrier = Arc::new(Barrier::new(threads + 1));

    let handles: Vec<_> = (0..threads)
        .map(|tid| {
            let cache = Arc::clone(&cache);
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                for i in 0..ops_per_thread {
                    let key = ((tid * ops_per_thread + i) % (total_capacity * 2)) as u64;
                    let _ = black_box(cache.get(&key));
                }
            })
        })
        .collect();

    barrier.wait();
    let start = Instant::now();
    for h in handles {
        h.join().unwrap();
    }
    start.elapsed()
}

fn bench_plain_aligned(
    total_capacity: usize,
    shard_count: usize,
    size_exceeded_buf: usize,
    ops_per_thread: usize,
    threads: usize,
) -> Duration {
    let shard_capacity = (total_capacity / shard_count).max(1);
    let cache = Arc::new(PlainAligned::<u64, [u8]>::new(
        shard_count,
        shard_capacity,
        size_exceeded_buf,
    ));
    for k in 0..(total_capacity as u64) {
        cache.add(k, vec![1u8; 64]);
    }

    let barrier = Arc::new(Barrier::new(threads + 1));

    let handles: Vec<_> = (0..threads)
        .map(|tid| {
            let cache = Arc::clone(&cache);
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                for i in 0..ops_per_thread {
                    let key = ((tid * ops_per_thread + i) % (total_capacity * 2)) as u64;
                    let _ = black_box(cache.get(&key));
                }
            })
        })
        .collect();

    barrier.wait();
    let start = Instant::now();
    for h in handles {
        h.join().unwrap();
    }
    start.elapsed()
}

fn bench_external_crate(capacity: usize, ops_per_thread: usize, threads: usize) -> Duration {
    let cap = NonZeroUsize::new(capacity).unwrap();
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
    start.elapsed()
}

fn print_row(label: &str, threads: usize, total_ops: f64, elapsed: Duration) {
    let ops_per_sec = total_ops / elapsed.as_secs_f64();
    println!(
        "{label:<16} threads={threads} total_time={elapsed:>11?} throughput={ops_per_sec:>12.0} ops/s"
    );
}

fn main() {
    let capacity = 1_024usize;
    let shard_count = 64usize;
    let size_exceeded_buf = 4usize;
    let ops_per_thread = 50_000usize;

    for threads in [1usize, 2, 4, 8] {
        let total_ops = (threads * ops_per_thread) as f64;

        let t_custom = bench_custom_ptr(capacity, ops_per_thread, threads);
        print_row("custom_ptr", threads, total_ops, t_custom);

        let t_sharded = bench_lru_sharded(capacity, shard_count, ops_per_thread, threads);
        print_row("lru_sharded", threads, total_ops, t_sharded);

        let t_plain = bench_plain_aligned(
            capacity,
            shard_count,
            size_exceeded_buf,
            ops_per_thread,
            threads,
        );
        print_row("plain_aligned", threads, total_ops, t_plain);

        let t_external = bench_external_crate(capacity, ops_per_thread, threads);
        print_row("lru_crate", threads, total_ops, t_external);

        println!("------------------------------------------------------------------------");
    }
}