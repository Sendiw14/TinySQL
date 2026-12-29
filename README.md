<div align="center">

# TINYSQL

**A small relational database, written from scratch in Rust, that shows its work.**

[![CI](https://github.com/Sendiw14/TinySQL/actions/workflows/ci.yml/badge.svg)](https://github.com/Sendiw14/TinySQL/actions/workflows/ci.yml)
![Status](https://img.shields.io/badge/status-pre--release-orange)
![Rust](https://img.shields.io/badge/rust-1.100.0-informational)
![License](https://img.shields.io/badge/license-MIT-green)

</div>

TINYSQL has its own SQL parser, planner, B+ tree indexes, page format, write-ahead log and crash recovery. No SQLite and no database library underneath. It is small enough to read from end to end.

> [!WARNING]
> **Pre-release, for learning.** Recovery is tested with killed programs and injected disk errors, not with real power loss. The file format can still change. Do not keep your only copy of anything in it.

![TINYSQL Studio with a query and its result](apps/site/public/studio-result.png)

## Try it in one minute

You need Git and [Rust](https://rustup.rs). The right Rust version installs itself.

```bash
git clone https://github.com/Sendiw14/TinySQL.git && cd TinySQL
```

```bash
cargo run --release -p tinysql-cli -- shell --create demo.tinydb < examples/demo.sql
```

This runs [`examples/demo.sql`](examples/demo.sql) and leaves the data in `demo.tinydb`. Open it again to type your own statements:

```bash
cargo run --release -p tinysql-cli -- shell demo.tinydb
```

```text
tinysql> EXPLAIN SELECT name FROM students WHERE year = 2026 AND active = TRUE;
INDEX LOOKUP students.year = 2026
FILTER active = TRUE
PROJECT name
```

`.help` lists the shell commands and `.quit` leaves.

## Use it in the browser

Studio is a workbench that runs on your own computer: an editor, exact results, query plans and the schema. It needs Node.js 26 and pnpm 9.

```bash
pnpm install && pnpm --filter @tinysql/studio build && pnpm --filter @tinysql/studio start
```

In a second terminal:

```bash
cargo run --release -p tinysql-cli -- serve demo.tinydb
```

The server prints a token. Open <http://127.0.0.1:3100>, and paste the token. It changes at every start and Studio keeps it in memory only.

![Studio showing the plan of a query](apps/site/public/studio-plan.png)

## How a query runs

```mermaid
flowchart LR
    A["SQL text"] --> B["Lexer<br/>tokens and byte positions"]
    B --> C["Parser<br/>syntax tree"]
    C --> D["Binder<br/>names and types"]
    D --> E["Planner<br/>primary key, index or full scan"]
    E --> F["Executor"]
    F --> G["Pager<br/>pages and write-ahead log"]
    G --> H[(".tinydb and .wal")]
```

The command, the local server and Studio all use the same engine. Studio talks only to the server on your computer. The public website is a set of static files and never touches a database.

## What it supports

| Included | Left out on purpose |
|---|---|
| `INTEGER`, `REAL`, `TEXT`, `BOOLEAN`, and `NULL` with three-valued logic | `JOIN`, `GROUP BY`, aggregates other than `COUNT(*)` |
| One `INTEGER PRIMARY KEY` per table | `ALTER TABLE`, `DROP TABLE`, foreign keys |
| One more `INTEGER` index per table | Several writers at once |
| `WHERE` with `AND`, `OR`, `NOT`, `IS NULL`; `ORDER BY`; `LIMIT` | `OFFSET` |
| `BEGIN`, `COMMIT`, `ROLLBACK` in the shell | Transactions over HTTP |
| `EXPLAIN` with the plan that really runs | Statistics and a cost model |

Limits to know: types are strict, so `gpa >= 3` on a `REAL` column is an error and `gpa >= 3.0` works. An error inside a transaction stops it until `ROLLBACK`. Deleted rows leave their space unused, and a file grows to at most 1 GiB. It runs on macOS with APFS and Linux with ext4.

## Why you can check it

- **The bytes are specified.** Pages, tree nodes and log frames are compared with [golden files](crates/tinysql-engine/tests/fixtures/format/) that separate Python programs write.
- **Every disk operation fails once.** The [recovery tests](crates/tinysql-engine/tests/recovery.rs) break each write and sync in a workload, crash, reopen, and accept only the states that the [failure table](docs/wal-failpoint-matrix.csv) allows.
- **Unknown is not "rolled back".** If a commit might or might not be saved, TINYSQL says so and stops writing.
- **Someone else looked.** Separate reviewers tried to break the [recovery code](docs/reviews/ADR-05-code-review.md) and the [HTTP server](docs/reviews/ADR-08-code-review.md). Their findings are published with the fixes. The reviewers were AI model sessions, not people.

What was tested, and what was not, is in the [status](docs/status.md) and the [requirements table](docs/requirements-matrix.csv). Measured times are in the [benchmarks](docs/benchmarks.md).

## Find your way around

```text
crates/tinysql-engine   all SQL behavior and storage
crates/tinysql-cli      the tinysql command
crates/tinysql-server   the local HTTP server
apps/studio             the browser workbench
apps/site               the public website and user documentation
packages/ui             styles and parts that both apps share
docs                    decisions, formats, API, reviews and evidence
scripts                 golden file programs and project checks
```

Start with the [documentation index](docs/README.md) or the [decision records](docs/decisions/README.md). To change something, read [CONTRIBUTING.md](CONTRIBUTING.md). For a security problem, read [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE)
