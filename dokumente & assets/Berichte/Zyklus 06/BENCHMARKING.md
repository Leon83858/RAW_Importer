# Synthetic import benchmarks

Run the release-mode harness from the repository root:

```sh
cargo run --release -p raw-importer-core --example performance
```

By default it creates 1,000 synthetic `.arw` files of 64 bytes each and uses
four workers. The workload can be adjusted without changing source files:

```sh
cargo run --release -p raw-importer-core --example performance -- \
  --files 1000 --bytes-per-file 64 --workers 4
```

`--files` must be positive; `--workers` must be between 1 and 8. Payloads are
repeated `0x5a` bytes, not camera RAW data. The harness writes only beneath a
fresh system temporary directory and removes that directory when it exits.

The output separates:

- fixture generation;
- scan and destination planning;
- import preparation (history/journal startup);
- file transfer, from the first `Importing` snapshot through `Finalizing`;
- finalization, from `Finalizing` to the terminal snapshot;
- a separate transactional history write with one synthetic session and the
  same number of file rows.

The isolated history measurement is not part of the import's finalization
time. Both measurements use temporary SQLite databases. Results depend on
the operating system, filesystem, hardware, cache state, worker count, and
payload shape. They are diagnostic measurements, not performance guarantees;
do not compare runs from different environments as if they were equivalent.

## Initial local measurement

One default run on 2026-12-10 (macOS 27.3, Apple M4, arm64, Rust/Cargo 1.99.1)
reported:

| Phase | Time |
|---|---:|
| Fixture generation | 63 ms |
| Scan and planning | 3 ms |
| Import preparation | 9 ms |
| File transfer | 14,485 ms |
| Finalizing to terminal state | 9 ms |
| Import total | 14,504 ms |
| Separate 1,000-row history write | 4 ms |

This is a single local run, not a statistically sampled baseline. The
fixture consists of repeated bytes on the local temporary filesystem and
does not model camera-card or external-drive behavior. Historical timings in
[CYCLE_5_AUDIT.md](../Zyklus%2005/CYCLE_5_AUDIT.md) used a different, untracked harness and are not directly
comparable.
