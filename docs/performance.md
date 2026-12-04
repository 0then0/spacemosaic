# Performance measurement

Use release builds and disposable synthetic data to measure scanner time,
comparison time, and process memory.

## Filesystem scan

```sh
cargo build --release --locked --example scan_benchmark
./target/release/examples/scan_benchmark 100000
```

The benchmark creates a tree with 100 directories and the requested number of
sparse files. It reports scanner time separately from fixture creation and
cleanup. A second argument sets the manual scan budget in MiB:

```sh
./target/release/examples/scan_benchmark 550000 1024
```

To track peak resident set size, use `/usr/bin/time -l` on macOS (bytes) or
`/usr/bin/time -v` on Linux (KiB). The full invocation includes fixture creation
and cleanup. The process peak and scanner estimate measure different things.
See the [scan memory policy](memory.md).

## Snapshot import and comparison

```sh
cargo build --release --locked --example compare_benchmark
./target/release/examples/compare_benchmark 500000
```

The benchmark creates and exports two trees with additions, removals, size and
type changes, and unreadable folders. It reports JSON sizes, import time,
comparison time, and event-list time. To measure import and comparison
separately from generation, use a fresh disposable directory:

```sh
fixture_dir=$(mktemp -d)
./target/release/examples/compare_benchmark 500000 --write "$fixture_dir"
./target/release/examples/compare_benchmark --read "$fixture_dir"
```

## UI and cancellation

Run the ignored host benchmarks explicitly:

```sh
cargo test --release --locked --lib search_responsiveness_measurement -- --ignored --nocapture
cargo test --release --locked --lib scan_memory_responsiveness_measurement -- --ignored --nocapture
```

These headless tests measure work performed by the Rust UI on synthetic data.
For display or input latency, use the app on the target device.

Record the commit, OS, CPU architecture, Rust version, filesystem and cache
state along with object count, memory mode, errors, and stop reason. Fixture
creation warms the filesystem cache, so describe the setup when sharing results.
