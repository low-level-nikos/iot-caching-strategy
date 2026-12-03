# IoT Caching Strategy

Research, benchmarking, and reference caching strategies tailored for IoT data pipelines in Rust.

> **Status: Experimental / Not Production Ready**
> This repository is an active research and experimentation project. APIs, benchmarks, and strategy implementations may change or break without notice and are not intended for production workloads yet.

## Goals

- **Research:** Explore caching patterns suited to high-ingest, time-series, out-of-order, or bursty IoT telemetry streams.
- **Benchmark:** Measure throughput, latency, memory overhead, eviction behavior, and hit rates under realistic IoT workloads.
- **Provide Reusable Strategies:** Package promising strategies so other Rust services and pipelines can experiment with them.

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
