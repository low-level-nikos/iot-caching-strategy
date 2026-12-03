# IoT Caching Strategy

Research, benchmarking, and reference caching strategies tailored for IoT data pipelines in Rust.

> **Status: Experimental / Not Production Ready**
> This repository is an active research and experimentation project. APIs, benchmarks, and strategy implementations may change or break without notice and are not intended for production workloads yet.

## Goals

- **Research:** Explore caching patterns suited to high-ingest, time-series, out-of-order, or bursty IoT telemetry streams.
- **Benchmark:** Measure throughput, latency, memory overhead, eviction behavior, and hit rates under realistic IoT workloads.
- **Provide Reusable Strategies:** Package promising strategies so other Rust services and pipelines can experiment with them.

## Highlight: HybridCache (Experimental)

**HybridCache** routes keys based on whether a device is **known at startup** or **discovered/registered at runtime**, combining a pre-indexed fixed-slot cache with a sharded LRU fallback.

### Core Idea

- **Startup-Registered Keys (`FixedCache` + `fixed_map`):** Keys passed at construction are mapped once to an index (`HashMap<K, usize>`). Reads and writes index directly into a `Vec` of cache-line-aligned (`#[repr(align(64))]`) per-slot `Mutex<Option<Arc<V>>>` entries without LRU list pointer updates or eviction.
- **Runtime / Dynamic Keys (`LRUSharded`):** Keys not in `fixed_map` go to a sharded `LRU` (`Mutex<LRU<K, V>>` per shard), providing bounded capacity and LRU eviction when devices appear dynamically during runtime.
- **Unsized-Friendly `Arc<V>` Storage:** Values are converted via `Arc::from(data)` (for example, turning `Vec<T>` into `Arc<[T]>`), keeping data adjacent to the `Arc` metadata and avoiding an extra heap indirection.

### Example

```rust
use std::sync::Arc;
use iot_caching_strategy::hybrid::HybridCache; // adjust module path to match your crate layout

fn main() {
    let startup_devices = ["sensor-01", "sensor-02"];
    let cache = HybridCache::<&str, str>::new(4, 128, &startup_devices);

    // Known at startup -> routed to FixedCache slot
    cache.insert(&"sensor-01", "21.4C");

    // Appears at runtime -> routed to LRUSharded
    cache.insert(&"dynamic-sensor-99", "19.8C");

    assert_eq!(cache.get(&"sensor-01"), Some(Arc::from("21.4C")));
    assert_eq!(cache.get(&"dynamic-sensor-99"), Some(Arc::from("19.8C")));
}
```

## Repository Layout (Planned / In Progress)

- `src/` — Caching strategy implementations and pipeline abstractions.
- `benches/` — Benchmarks comparing strategies across IoT access and ingestion patterns.
- `examples/` — Small runnable examples demonstrating pipeline integration.

## Using in Another Rust Project (Experimental)

Because this library is experimental, you can pin a specific tag, branch, or commit directly via Git in your consuming project's `Cargo.toml`:

```toml
[dependencies]
iot-caching-strategy = { git = "[https://github.com/low-level-nikos/iot-caching-strategy.git](https://github.com/low-level-nikos/iot-caching-strategy.git)", tag = "v0.1.0-experimental" }

```

## Running Tests and Benchmarks

```bash
cargo test
cargo bench

```

## Disclaimer

Treat all implementations and benchmark results in this repository as experimental. Validate thoroughly against your own hardware, telemetry shapes, and reliability requirements before considering anything for production.
