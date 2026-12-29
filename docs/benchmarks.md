# Benchmarks

Run it yourself. It takes about 15 seconds, uses about 25 MB of temporary files and removes them.

```bash
cargo run --release -p tinysql-engine --example bench
```

## Results of 2026-12-30

Apple M4 (10 cores), 16 GiB of memory, macOS 27.3, APFS on the internal disk, Rust 1.100.0. Commit `0a076cc`.

**The machine was not quiet:** iOS simulators of other projects used one to two cores. Both runs are shown, so that you can see how much the numbers move. Differences between 1 and 5 microseconds are noise. No other database was measured, so these numbers do not say that TINYSQL is fast or slow compared to one.

| Rows in the table | Operation | Runs | Median ms, run 1 | Median ms, run 2 | 95th percentile ms, run 1 | 95th percentile ms, run 2 |
|---:|---|---:|---:|---:|---:|---:|
| 1,000 | SELECT by primary key | 2,000 | 0.003 | 0.001 | 0.005 | 0.002 |
| 1,000 | SELECT by secondary index, 10 rows | 1,000 | 0.005 | 0.002 | 0.005 | 0.002 |
| 1,000 | SELECT range of secondary index, 100 rows | 200 | 0.029 | 0.012 | 0.030 | 0.014 |
| 1,000 | COUNT(*), full scan | 20 | 0.075 | 0.074 | 0.132 | 0.075 |
| 1,000 | INSERT, own commit | 100 | 18.996 | 19.828 | 20.090 | 23.258 |
| 1,000 | UPDATE by primary key, own commit | 100 | 18.971 | 19.003 | 20.063 | 20.073 |
| 1,000 | Open, empty log | 10 | 0.329 | 0.134 | 0.345 | 0.143 |
| 1,000 | Open, replay 15 pages | 10 | 10.928 | 10.613 | 12.290 | 13.013 |
| 10,000 | SELECT by primary key | 2,000 | 0.002 | 0.002 | 0.003 | 0.002 |
| 10,000 | SELECT by secondary index, 10 rows | 1,000 | 0.006 | 0.005 | 0.006 | 0.005 |
| 10,000 | SELECT range of secondary index, 100 rows | 200 | 0.027 | 0.028 | 0.032 | 0.030 |
| 10,000 | COUNT(*), full scan | 20 | 0.756 | 0.740 | 0.865 | 0.837 |
| 10,000 | INSERT, own commit | 100 | 18.978 | 19.259 | 20.161 | 21.413 |
| 10,000 | UPDATE by primary key, own commit | 100 | 19.050 | 18.955 | 20.071 | 20.056 |
| 10,000 | Open, empty log | 10 | 0.143 | 0.186 | 0.178 | 0.242 |
| 10,000 | Open, replay 115 pages | 10 | 14.999 | 14.789 | 16.863 | 16.566 |
| 100,000 | SELECT by primary key | 2,000 | 0.001 | 0.002 | 0.003 | 0.004 |
| 100,000 | SELECT by secondary index, 10 rows | 1,000 | 0.003 | 0.004 | 0.003 | 0.009 |
| 100,000 | SELECT range of secondary index, 100 rows | 200 | 0.013 | 0.030 | 0.014 | 0.059 |
| 100,000 | COUNT(*), full scan | 20 | 7.246 | 8.446 | 7.472 | 9.942 |
| 100,000 | INSERT, own commit | 100 | 19.012 | 9.933 | 21.056 | 18.024 |
| 100,000 | UPDATE by primary key, own commit | 100 | 19.042 | 11.823 | 20.161 | 19.965 |
| 100,000 | Open, empty log | 10 | 0.074 | 0.209 | 0.080 | 0.421 |
| 100,000 | Open, replay 1001 pages | 10 | 24.384 | 27.274 | 25.131 | 47.557 |

Loading with 1,000 rows per commit reached 36,000 to 64,000 rows per second. 100,000 rows make a file of 11.8 MiB.

## What the numbers show

- A lookup by primary key or index does not get slower with more rows. A full scan does, in step with the row count.
- A commit costs 10 to 20 ms, however large the table is. It waits for the disk five times; Rust uses `F_FULLFSYNC` on macOS, which waits for the disk itself and not only for its cache. Many changes in one transaction share that cost.
- Opening after a crash took under 50 ms, also with the largest transaction that is allowed.

## How it measures

Rows are generated from their number, so every run has the same data. Lookups follow a fixed scattered order. Each statement is measured from its text to its result, inside one process, without the shell or HTTP. All pages fit into the page cache, so reads from the disk are not measured. Each result is checked for its row count, and each file is checked in full at the end.
