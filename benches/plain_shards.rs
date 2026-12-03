use iot_caching_strategy::{plain_sharded, plain_sharded_aligned};
use std::{
    hint::black_box,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

trait CacheOps {
    fn add_u64(&self, key: u64, val: u64);
    fn get_u64(&self, key: &u64) -> Option<Arc<u64>>;
    fn update_u64(&self, key: &u64, val: u64);
    fn shard_index_u64(&self, key: &u64, shard_count: usize) -> usize;
}

impl CacheOps for plain_sharded::PlainSharded<u64, u64> {
    fn add_u64(&self, key: u64, val: u64) {
        self.add(key, val);
    }

    fn get_u64(&self, key: &u64) -> Option<Arc<u64>> {
        self.get(key)
    }

    fn update_u64(&self, key: &u64, val: u64) {
        self.update(key, val);
    }

    fn shard_index_u64(&self, key: &u64, shard_count: usize) -> usize {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        (hasher.finish() as usize) % shard_count
    }
}

impl CacheOps for plain_sharded_aligned::PlainSharded<u64, u64> {
    fn add_u64(&self, key: u64, val: u64) {
        self.add(key, val);
    }

    fn get_u64(&self, key: &u64) -> Option<Arc<u64>> {
        self.get(key)
    }

    fn update_u64(&self, key: &u64, val: u64) {
        self.update(key, val);
    }

    fn shard_index_u64(&self, key: &u64, shard_count: usize) -> usize {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        (hasher.finish() as usize) % shard_count
    }
}

fn prepopulate<C: CacheOps>(cache: &C, shard_count: usize, keys_per_shard: usize) {
    for shard_idx in 0..shard_count {
        for i in 0..keys_per_shard {
            let mut k = (shard_idx as u64) * 1_000_003 + (i as u64);
            while cache.shard_index_u64(&k, shard_count) != shard_idx {
                k += 1;
            }
            cache.add_u64(k, i as u64);
        }
    }
}

fn find_key_for_shard<C: CacheOps>(
    cache: &C,
    shard_count: usize,
    shard_idx: usize,
    seed: u64,
) -> u64 {
    let mut k = seed;
    while cache.shard_index_u64(&k, shard_count) != shard_idx {
        k += 1;
    }
    k
}

fn run_workload<C>(
    cache: Arc<C>,
    shard_count: usize,
    threads: usize,
    iters_per_thread: u64,
) -> Duration
where
    C: CacheOps + Send + Sync + 'static,
{
    let target_keys: Vec<u64> = (0..threads)
        .map(|t| {
            find_key_for_shard(
                cache.as_ref(),
                shard_count,
                t % shard_count,
                (t as u64 + 1) * 10_000,
            )
        })
        .collect();

    let start = Instant::now();
    thread::scope(|scope| {
        for &key in &target_keys {
            let c = Arc::clone(&cache);
            scope.spawn(move || {
                for i in 0..iters_per_thread {
                    c.update_u64(black_box(&key), black_box(i));
                    if let Some(v) = c.get_u64(black_box(&key)) {
                        black_box(*v);
                    }
                }
            });
        }
    });
    start.elapsed()
}

fn benchmark_variant<C, F>(label: &str, make_cache: F, thread_counts: &[usize], iters: u64)
where
    C: CacheOps + Send + Sync + 'static,
    F: Fn(usize, usize, usize) -> C,
{
    println!("=== {label} ===");
    let shard_capacity = 256;
    let size_exceeded_buf = 64;

    for &threads in thread_counts {
        let shard_count = threads.max(8);

        {
            let warmup = Arc::new(make_cache(shard_count, shard_capacity, size_exceeded_buf));
            prepopulate(warmup.as_ref(), shard_count, 64);
            let _ = run_workload(warmup, shard_count, threads, iters / 4);
        }

        let mut samples = Vec::with_capacity(3);
        for _ in 0..3 {
            let cache = Arc::new(make_cache(shard_count, shard_capacity, size_exceeded_buf));
            prepopulate(cache.as_ref(), shard_count, 64);
            samples.push(run_workload(cache, shard_count, threads, iters));
        }
        samples.sort();
        let median = samples[1];
        let total_ops = (threads as u64) * iters * 2;
        let ops_per_sec = (total_ops as f64) / median.as_secs_f64();
        println!(
            "threads={threads:2} | shards={shard_count:2} | median={median:>8.3?} | throughput={ops_per_sec}M ops/s"
        );
    }
    println!();
}

fn main() {
    let thread_counts = [1, 2, 4, 8];
    let iters = 2_000_000;

    benchmark_variant(
        "plain_sharded (unaligned)",
        |shards, cap, buf| plain_sharded::PlainSharded::<u64, u64>::new(shards, cap, buf),
        &thread_counts,
        iters,
    );

    benchmark_variant(
        "plain_sharded_aligned (#[repr(align(64))])",
        |shards, cap, buf| plain_sharded_aligned::PlainSharded::<u64, u64>::new(shards, cap, buf),
        &thread_counts,
        iters,
    );
}
