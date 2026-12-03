use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use iot_caching_strategy::fixed_lock_free::FixedCache as LockFreeCache;
use iot_caching_strategy::fixed::FixedCache as MutexCache;

#[derive(Clone)]
struct TelemetrySample {
    seq: u64,
    payload: [u64; 4],
}

fn bench_single_thread_read(c: &mut Criterion) {
    let mut group = c.benchmark_group("read_uncontended");
    group.throughput(Throughput::Elements(1));

    let lf_cache = LockFreeCache::new(64);
    lf_cache
        .write(
            0,
            TelemetrySample {
                seq: 1,
                payload: [1, 2, 3, 4],
            },
            Duration::from_secs(1),
        )
        .unwrap();

    let mtx_cache = MutexCache::new(64);
    mtx_cache.write(
        0,
        TelemetrySample {
            seq: 1,
            payload: [1, 2, 3, 4],
        },
    );

    group.bench_function("lock_free", |b| {
        b.iter(|| {
            let guard = lf_cache
                .read(black_box(0), Duration::from_millis(50))
                .unwrap()
                .unwrap();
            black_box(guard.seq);
        });
    });

    group.bench_function("mutex_arc", |b| {
        b.iter(|| {
            let val = mtx_cache.read(black_box(0)).unwrap();
            black_box(val.seq);
        });
    });

    group.finish();
}

fn bench_single_thread_write(c: &mut Criterion) {
    let mut group = c.benchmark_group("write_uncontended");
    group.throughput(Throughput::Elements(1));

    let lf_cache = LockFreeCache::new(64);
    let mtx_cache = MutexCache::new(64);
    let mut counter = 0_u64;

    group.bench_function("lock_free", |b| {
        b.iter(|| {
            counter = counter.wrapping_add(1);
            let sample = TelemetrySample {
                seq: counter,
                payload: [counter; 4],
            };
            lf_cache
                .write(black_box(0), black_box(sample), Duration::from_millis(50))
                .unwrap();
        });
    });

    group.bench_function("mutex_arc", |b| {
        b.iter(|| {
            counter = counter.wrapping_add(1);
            let sample = TelemetrySample {
                seq: counter,
                payload: [counter; 4],
            };
            mtx_cache.write(black_box(0), black_box(sample));
        });
    });

    group.finish();
}

fn bench_concurrent_hot_slot(c: &mut Criterion) {
    const WRITES_PER_ITER: u64 = 256;
    const READS_PER_ITER: u64 = 1024;
    const NUM_READERS: usize = 4;

    let mut group = c.benchmark_group("concurrent_hot_slot");
    group.throughput(Throughput::Elements(WRITES_PER_ITER + READS_PER_ITER));

    group.bench_with_input(
        BenchmarkId::new("impl", "lock_free"),
        &(),
        |b, _| {
            let cache = Arc::new(LockFreeCache::new(16));
            cache
                .write(
                    0,
                    TelemetrySample {
                        seq: 0,
                        payload: [0; 4],
                    },
                    Duration::from_secs(1),
                )
                .unwrap();

            b.iter_custom(|iters| {
                let mut total_elapsed = Duration::ZERO;
                for _ in 0..iters {
                    let stop = Arc::new(AtomicBool::new(false));
                    let start_barrier = Arc::new(Barrier::new(NUM_READERS + 2));
                    let mut handles = Vec::with_capacity(NUM_READERS + 1);

                    // Writer thread performs a fixed batch of writes per sample iteration.
                    {
                        let cache = Arc::clone(&cache);
                        let stop = Arc::clone(&stop);
                        let barrier = Arc::clone(&start_barrier);
                        handles.push(thread::spawn(move || {
                            barrier.wait();
                            let t0 = std::time::Instant::now();
                            for seq in 1..=WRITES_PER_ITER {
                                let _ = cache.write(
                                    0,
                                    TelemetrySample {
                                        seq,
                                        payload: [seq; 4],
                                    },
                                    Duration::from_millis(100),
                                );
                            }
                            let elapsed = t0.elapsed();
                            stop.store(true, Ordering::Release);
                            elapsed
                        }));
                    }

                    // Reader threads keep reading while the writer runs its batch.
                    for _ in 0..NUM_READERS {
                        let cache = Arc::clone(&cache);
                        let stop = Arc::clone(&stop);
                        let barrier = Arc::clone(&start_barrier);
                        handles.push(thread::spawn(move || {
                            barrier.wait();
                            let mut local_reads = 0_u64;
                            while !stop.load(Ordering::Acquire) && local_reads < READS_PER_ITER {
                                if let Ok(Some(guard)) =
                                    cache.read(0, Duration::from_millis(100))
                                {
                                    black_box(guard.seq);
                                    local_reads += 1;
                                }
                            }
                            Duration::ZERO
                        }));
                    }

                    start_barrier.wait();
                    let writer_elapsed = handles.remove(0).join().unwrap();
                    for h in handles {
                        h.join().unwrap();
                    }
                    total_elapsed += writer_elapsed;
                }
                total_elapsed
            });
        },
    );

    group.bench_with_input(
        BenchmarkId::new("impl", "mutex_arc"),
        &(),
        |b, _| {
            let cache = Arc::new(MutexCache::new(16));
            cache.write(
                0,
                TelemetrySample {
                    seq: 0,
                    payload: [0; 4],
                },
            );

            b.iter_custom(|iters| {
                let mut total_elapsed = Duration::ZERO;
                for _ in 0..iters {
                    let stop = Arc::new(AtomicBool::new(false));
                    let start_barrier = Arc::new(Barrier::new(NUM_READERS + 2));
                    let mut handles = Vec::with_capacity(NUM_READERS + 1);

                    {
                        let cache = Arc::clone(&cache);
                        let stop = Arc::clone(&stop);
                        let barrier = Arc::clone(&start_barrier);
                        handles.push(thread::spawn(move || {
                            barrier.wait();
                            let t0 = std::time::Instant::now();
                            for seq in 1..=WRITES_PER_ITER {
                                cache.write(
                                    0,
                                    TelemetrySample {
                                        seq,
                                        payload: [seq; 4],
                                    },
                                );
                            }
                            let elapsed = t0.elapsed();
                            stop.store(true, Ordering::Release);
                            elapsed
                        }));
                    }

                    for _ in 0..NUM_READERS {
                        let cache = Arc::clone(&cache);
                        let stop = Arc::clone(&stop);
                        let barrier = Arc::clone(&start_barrier);
                        handles.push(thread::spawn(move || {
                            barrier.wait();
                            let mut local_reads = 0_u64;
                            while !stop.load(Ordering::Acquire) && local_reads < READS_PER_ITER {
                                if let Some(val) = cache.read(0) {
                                    black_box(val.seq);
                                    local_reads += 1;
                                }
                            }
                            Duration::ZERO
                        }));
                    }

                    start_barrier.wait();
                    let writer_elapsed = handles.remove(0).join().unwrap();
                    for h in handles {
                        h.join().unwrap();
                    }
                    total_elapsed += writer_elapsed;
                }
                total_elapsed
            });
        },
    );

    group.finish();
}

criterion_group!(
    benches,
    bench_single_thread_read,
    bench_single_thread_write,
    bench_concurrent_hot_slot
);
criterion_main!(benches);