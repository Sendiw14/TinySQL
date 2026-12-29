<div align="center">

# TINYSQL

**A small SQL database that shows its work.**

Written from scratch in Rust: its own parser, planner, B+ trees, page format and crash recovery.
Every `SELECT` can show the plan that really runs.

[![CI](https://github.com/Sendiw14/TinySQL/actions/workflows/ci.yml/badge.svg)](https://github.com/Sendiw14/TinySQL/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/rust-1.100.0-B7410E)
![TypeScript](https://img.shields.io/badge/TypeScript-7-3178C6)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[Quick start](#quick-start) · [Features](#features) · [SQL](#sql) · [CLI](#cli) · [Studio](#studio) · [How it works](#how-it-works) · [Docs](#documentation)

<img src="apps/site/public/preview.png" alt="TINYSQL website: a SELECT statement cut into tokens, with the byte position of each token and the steps from text to row" width="900">

</div>

---

## Why TINYSQL

Most databases are too big to read. The same questions stay open: _What happens to my SQL text? Why is one query fast and another slow? What is really in the file? What is left after a crash?_

TINYSQL is small enough to answer them from its own source:

- **Nothing hidden underneath.** No SQLite and no database library. Parser, planner, indexes, pages and log are all in [one crate](crates/tinysql-engine).
- **Plans you can trust.** `EXPLAIN` prints the plan that the executor uses, not a guess.
- **A file format you can check.** Every byte is specified. Separate Python programs write [golden files](crates/tinysql-engine/tests/fixtures/format/), and the engine must produce the same bytes.
- **Crash recovery that is tested.** Tests break every write and sync of a workload, crash, reopen, and accept only the results that the [failure table](docs/wal-failpoint-matrix.csv) allows.
- **Honest errors.** If a commit might or might not be saved, TINYSQL says so and stops writing.

## Quick start

```bash
git clone https://github.com/Sendiw14/TinySQL.git && cd TinySQL
cargo run --release -p tinysql-cli -- shell --create demo.tinydb < examples/demo.sql
```

Requires [**Rust**](https://rustup.rs); the right version installs itself. Runs on **macOS** (APFS) and **Linux** (ext4). Nothing is uploaded.

This runs [`examples/demo.sql`](examples/demo.sql) and keeps the data in `demo.tinydb`. Open the file again and type your own statements:

```text
$ cargo run --release -p tinysql-cli -- shell demo.tinydb

tinysql> SELECT name, gpa FROM students WHERE active = TRUE ORDER BY gpa DESC;
name  |  gpa
------+-----
Amara | 3.85
Bjorn |  3.1
(2 rows)

tinysql> EXPLAIN SELECT name FROM students WHERE year = 2026 AND active = TRUE;
INDEX LOOKUP students.year = 2026
FILTER active = TRUE
PROJECT name
```

## Features

<table>
<tr>
<td width="50%">

**Exact results**
Studio is a workbench in your browser. It shows each column with its type, keeps `NULL` apart from empty text, and never rounds a large `INTEGER`. Server time and round trip are measured separately.

</td>
<td width="50%">

<img src="apps/site/public/studio-result.png" alt="Studio with a SELECT statement and its three rows, with the type under each column name">

</td>
</tr>
<tr>
<td>

<img src="apps/site/public/studio-plan.png" alt="Studio showing the plan of a query in three steps: find rows through the index, keep rows that match, return the name">

</td>
<td>

**Query plans in plain words**
Primary key, second index or full scan: see how a query finds its rows, step by step, without running it.

</td>
</tr>
<tr>
<td>

**Local by design**
The server listens on `127.0.0.1` only and makes a new token at every start. Studio keeps the token in memory. Your data never leaves your computer.

</td>
<td>

<img src="apps/site/public/studio-connect.png" alt="Studio connection page with fields for the port and the token">

</td>
</tr>
</table>

Studio and the website work with the keyboard. Both are tested with axe, and the website has no sideways scrolling from 320 px up.

## SQL

| Included | Left out on purpose |
| --- | --- |
| `INTEGER`, `REAL`, `TEXT`, `BOOLEAN`, and `NULL` with three-valued logic | `JOIN`, `GROUP BY`, aggregates other than `COUNT(*)` |
| `CREATE TABLE`, `CREATE INDEX`, `INSERT`, `SELECT`, `UPDATE`, `DELETE` | `ALTER`, `DROP`, foreign keys |
| One `INTEGER PRIMARY KEY` and one more `INTEGER` index per table | Several writers at once |
| `WHERE` with `AND`, `OR`, `NOT`, `IS NULL`; `ORDER BY`; `LIMIT` | `OFFSET` |
| `BEGIN`, `COMMIT`, `ROLLBACK` in the shell | Transactions over HTTP |
| `EXPLAIN` | Statistics and a cost model |

**Good to know**

- Types are strict: on a `REAL` column, `gpa >= 3` is an error and `gpa >= 3.0` works.
- An error inside a transaction stops it until `ROLLBACK`.
- Deleted rows leave their space unused. A file grows to at most 1 GiB.
- This is a project for learning, and it is not tested with real power loss. Keep a copy of data that matters.

## CLI

```text
tinysql shell [--create] <file.tinydb>   run SQL, typed or from standard input
tinysql serve <file.tinydb> [options]    serve the file to Studio on this computer
      --port <port>                      default 8787; 0 picks a free port
      --studio-origin <url>              browser origin that may connect (repeatable)
tinysql doctor <file.tinydb>             recover the file if needed and check every page
      --allow-unsupported-fs             open files outside APFS and ext4; commits may not be durable
```

In this repository, `cargo run --release -p tinysql-cli --` stands for `tinysql`. In the shell, `.help` lists the commands, `.tables` and `.schema` show the tables, and `.quit` leaves.

Exit codes: `0` success, `1` error, `2` wrong usage.

## Studio

Needs **Node.js 26** and **pnpm 9**.

```bash
pnpm install
pnpm --filter @tinysql/studio build
pnpm --filter @tinysql/studio start                      # http://127.0.0.1:3100
```

In a second terminal:

```bash
cargo run --release -p tinysql-cli -- serve demo.tinydb  # prints the token
```

Open <http://127.0.0.1:3100> and paste the token. A database can be open in one program at a time, so leave the shell first.

## How it works

```mermaid
flowchart LR
  subgraph Tools
    CLI[tinysql shell]
    ST[Studio<br/>Next.js] -->|/v1 + token| API[local server<br/>Axum]
  end
  subgraph Engine
    LX[lexer · parser] --> PL[binder · planner<br/>primary key, index or scan]
    PL --> EX[executor]
    EX --> PG[pager<br/>4 KB pages · B+ trees]
  end
  CLI --> LX
  API --> LX
  PG --> WAL[(.wal<br/>redo log)]
  PG --> DB[(.tinydb)]
```

A commit goes to the log first and is synced there. Only then do the pages go to the database file. After a crash, opening the file replays the log.

| Path | What it is |
| --- | --- |
| `crates/tinysql-engine` | All SQL behavior, storage and recovery |
| `crates/tinysql-cli` | The `tinysql` command |
| `crates/tinysql-server` | The local HTTP server |
| `apps/studio` | Studio, the browser workbench |
| `apps/site` | The public website and user documentation, static files only |
| `packages/ui` | Styles and parts that both apps share |
| `scripts` | Golden file programs and project checks |

## Privacy and security

- **Local only:** no account and no cloud, and TINYSQL sends no telemetry. Next.js, which builds Studio, collects anonymous usage statistics unless you set `NEXT_TELEMETRY_DISABLED=1`. The server refuses every address except `127.0.0.1`.
- **Protected from other websites:** each request needs the token, and the server checks `Host` and `Origin`.
- **Damaged files are refused:** each page has a checksum, and TINYSQL does not guess. Checksums find accidents, not forgeries.
- **The website never touches a database.** Each build is scanned for local API code.

Details: [threat model](docs/security.md) · [SECURITY.md](SECURITY.md) (report vulnerabilities privately).

## Quality

| Check | Result |
| --- | --- |
| Rust unit, golden file, recovery, HTTP and command tests | 59 passing |
| Studio in Chromium against the real server, with axe | 20 passing |
| Website in Chromium, with axe | 20 passing |
| API examples against the OpenAPI file | 35 of 35 valid |
| Review of the recovery code and the server | by separate AI model sessions, not by people; [findings and fixes](docs/reviews/) |
| CI | Linux and macOS |

Benchmarks (Apple M4, 100,000 rows): lookup by primary key about 0.002 ms, full scan 7 to 8 ms, commit 10 to 20 ms because it waits for the disk. See [`docs/benchmarks.md`](docs/benchmarks.md).

[Status](docs/status.md) says what was tested and what was not.

## Documentation

- [Index](docs/README.md): where each subject lives
- [Decision records](docs/decisions/README.md) and [specification](docs/implementation/master-prompt.md)
- [API (OpenAPI)](docs/api/openapi.yaml) · [Error codes](docs/error-codes.md) · [How to run every check](docs/testing.md)
- [Requirements](docs/requirements-matrix.csv) · [Changelog](CHANGELOG.md)

## Contributing

```bash
cargo test --workspace
pnpm lint && pnpm typecheck && pnpm build
pnpm test:studio && pnpm test:site
```

Golden files come from the programs in `scripts/fixtures`, never from the engine. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
