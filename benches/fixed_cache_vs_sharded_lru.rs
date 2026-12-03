use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use iot_caching_strategy::fixed::FixedCache;
use iot_caching_strategy::lru_sharded::LRUSharded;

#[derive(Clone)]
struct TelemetrySample {
    seq: u64,
    payload: [u64; 4],
}

fn make_sample(seq: u64) -> TelemetrySample {
    TelemetrySample {
        seq,
        payload: [seq; 4],
    }
}

fn bench_single_thread_read(c: &mut Criterion) {
    const SLOTS: usize = 64;
    let mut group = c.benchmark_group("read_uncontended_lru_vs_mutex");
    group.throughput(Throughput::Elements(1));

    let mutex_cache = FixedCache::new(SLOTS);
    let lru_cache: LRUSharded<usize, TelemetrySample> = LRUSharded::new(8, SLOTS);

    for i in 0..SLOTS {
        mutex_cache.write(i, make_sample(i as u64));
        lru_cache.add(i, make_sample(i as u64)).unwrap();
    }

    group.bench_function("mutex_fixed_cache", |b| {
        let mut idx = 0_usize;
        b.iter(|| {
            idx = (idx + 1) % SLOTS;
            let val = mutex_cache.read(black_box(idx)).unwrap();
            black_box(val.seq);
        });
    });

    group.bench_function("lru_sharded", |b| {
        let mut key = 0_usize;
        b.iter(|| {
            key = (key + 1) % SLOTS;
            let val = lru_cache.get(black_box(&key)).unwrap();
            black_box(val.seq);
        });
    });

    group.finish();
}

fn bench_single_thread_write(c: &mut Criterion) {
    const SLOTS: usize = 64;
    let mut group = c.benchmark_group("write_uncontended_lru_vs_mutex");
    group.throughput(Throughput::Elements(1));

    let mutex_cache = FixedCache::new(SLOTS);
    let lru_cache: LRUSharded<usize, TelemetrySample> = LRUSharded::new(8, SLOTS);

    for i in 0..SLOTS {
        mutex_cache.write(i, make_sample(0));
        lru_cache.add(i, make_sample(0)).unwrap();
    }

    let mut seq = 0_u64;

    group.bench_function("mutex_fixed_cache", |b| {
        b.iter(|| {
            seq = seq.wrapping_add(1);
            let idx = (seq as usize) % SLOTS;
            mutex_cache.write(black_box(idx), black_box(make_sample(seq)));
        });
    });

    group.bench_function("lru_sharded", |b| {
        b.iter(|| {
            seq = seq.wrapping_add(1);
            let key = (seq as usize) % SLOTS;
            lru_cache
                .update(black_box(&key), black_box(make_sample(seq)))
                .unwrap();
        });
    });

    group.finish();
}

fn bench_concurrent_hot_key(c: &mut Criterion) {
    const WRITES_PER_ITER: u64 = 256;
    const READS_PER_ITER: u64 = 1024;
    const NUM_READERS: usize = 4;
    const SHARDS: usize = 8;
    const PER_SHARD_CAP: usize = 16;

    let mut group = c.benchmark_group("concurrent_hot_key_lru_vs_mutex");
    group.throughput(Throughput::Elements(WRITES_PER_ITER + READS_PER_ITER));

    group.bench_with_input(
        BenchmarkId::new("impl", "mutex_fixed_cache"),
        &(),
        |b, _| {
            let cache = Arc::new(FixedCache::new(SHARDS * PER_SHARD_CAP));
            cache.write(0, make_sample(0));

            b.iter_custom(|iters| {
                let mut total = Duration::ZERO;
                for _ in 0..iters {
                    let stop = Arc::new(AtomicBool::new(false));
                    let barrier = Arc::new(Barrier::new(NUM_READERS + 2));
                    let mut handles = Vec::with_capacity(NUM_READERS + 1);

                    {
                        let cache = Arc::clone(&cache);
                        let stop = Arc::clone(&stop);
                        let barrier = Arc::clone(&barrier);
                        handles.push(thread::spawn(move || {
                            barrier.wait();
                            let t0 = Instant::now();
                            for s in 1..=WRITES_PER_ITER {
                                cache.write(0, make_sample(s));
                            }
                            let elapsed = t0.elapsed();
                            stop.store(true, Ordering::Release);
                            elapsed
                        }));
                    }

                    for _ in 0..NUM_READERS {
                        let cache = Arc::clone(&cache);
                        let stop = Arc::clone(&stop);
                        let barrier = Arc::clone(&barrier);
                        handles.push(thread::spawn(move || {
                            barrier.wait();
                            let mut reads = 0_u64;
                            while !stop.load(Ordering::Acquire) && reads < READS_PER_ITER {
                                if let Some(val) = cache.read(0) {
                                    black_box(val.seq);
                                    reads += 1;
                                }
                            }
                            Duration::ZERO
                        }));
                    }

                    barrier.wait();
                    let writer_elapsed = handles.remove(0).join().unwrap();
                    for h in handles {
                        h.join().unwrap();
                    }
                    total += writer_elapsed;
                }
                total
            });
        },
    );

    group.bench_with_input(BenchmarkId::new("impl", "lru_sharded"), &(), |b, _| {
        let hot_key = 0_usize;
        let cache: Arc<LRUSharded<usize, TelemetrySample>> =
            Arc::new(LRUSharded::new(SHARDS, PER_SHARD_CAP));
        cache.add(hot_key, make_sample(0)).unwrap();

        b.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let stop = Arc::new(AtomicBool::new(false));
                let barrier = Arc::new(Barrier::new(NUM_READERS + 2));
                let mut handles = Vec::with_capacity(NUM_READERS + 1);

                {
                    let cache = Arc::clone(&cache);
                    let stop = Arc::clone(&stop);
                    let barrier = Arc::clone(&barrier);
                    handles.push(thread::spawn(move || {
                        barrier.wait();
                        let t0 = Instant::now();
                        for s in 1..=WRITES_PER_ITER {
                            cache.update(&hot_key, make_sample(s)).unwrap();
                        }
                        let elapsed = t0.elapsed();
                        stop.store(true, Ordering::Release);
                        elapsed
                    }));
                }

                for _ in 0..NUM_READERS {
                    let cache = Arc::clone(&cache);
                    let stop = Arc::clone(&stop);
                    let barrier = Arc::clone(&barrier);
                    handles.push(thread::spawn(move || {
                        barrier.wait();
                        let mut reads = 0_u64;
                        while !stop.load(Ordering::Acquire) && reads < READS_PER_ITER {
                            if let Some(val) = cache.get(&hot_key) {
                                black_box(val.seq);
                                reads += 1;
                            }
                        }
                        Duration::ZERO
                    }));
                }

                barrier.wait();
                let writer_elapsed = handles.remove(0).join().unwrap();
                for h in handles {
                    h.join().unwrap();
                }
                total += writer_elapsed;
            }
            total
        });
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_single_thread_read,
    bench_single_thread_write,
    bench_concurrent_hot_key
);
criterion_main!(benches);
