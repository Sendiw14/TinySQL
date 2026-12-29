//! Reproducible benchmark. Run: cargo run --release -p tinysql-engine --example bench
//! The data is generated from the row number, so every run uses the same rows. Files go to a temporary directory.

#![allow(clippy::arithmetic_side_effects)]

use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};
use tinysql_engine::storage::files::MemoryFiles;
use tinysql_engine::storage::page::PageType;
use tinysql_engine::storage::pager::Pager;
use tinysql_engine::storage::{heap, wal};
use tinysql_engine::{Database, Outcome, Value};

type Error = Box<dyn std::error::Error>;

/// A fixed permutation of `0..n`, so lookups do not follow the insertion order.
fn scatter(i: usize, n: usize) -> usize {
    i * 7919 % n
}

fn count(db: &mut Database, sql: &str) -> Result<i64, Error> {
    match db.execute(sql.as_bytes())? {
        Outcome::Rows { rows, .. } => match rows.first().and_then(|r| r.first()) {
            Some(Value::Integer(n)) => Ok(*n),
            _ => Err("expected a count".into()),
        },
        _ => Err("expected rows".into()),
    }
}

/// Runs `sql(i)` `n` times and prints one table row. `expect` is the number of rows each run must return or change.
fn measure(
    db: &mut Database,
    rows: usize,
    name: &str,
    n: usize,
    expect: usize,
    sql: impl Fn(usize) -> String,
) -> Result<(), Error> {
    let mut times = Vec::with_capacity(n);
    for i in 0..n {
        let statement = sql(i);
        let started = Instant::now();
        let outcome = black_box(db.execute(statement.as_bytes())?);
        times.push(started.elapsed());
        let actual = match outcome {
            Outcome::Rows { rows, .. } => rows.len(),
            Outcome::Affected(n) => usize::try_from(n)?,
            _ => 0,
        };
        if actual != expect {
            return Err(format!("{name}: {actual} rows instead of {expect}").into());
        }
    }
    report(rows, name, times);
    Ok(())
}

fn report(rows: usize, name: &str, mut times: Vec<Duration>) {
    times.sort();
    let ms = |p: usize| times[(times.len() - 1) * p / 100].as_secs_f64() * 1000.0;
    println!("| {rows} | {name} | {} | {:.3} | {:.3} |", times.len(), ms(50), ms(95));
}

/// A log with one committed transaction that rewrites up to 1,000 heap pages of `db`, the most one transaction holds.
fn replay_log(db: &[u8]) -> Result<(Vec<u8>, usize), Error> {
    let mut pager = Pager::open(Box::new(MemoryFiles::new(db.to_vec(), Vec::new())))?;
    pager.finish_recovery()?;
    let mut superblock = *pager.superblock();
    let salt = 1;
    let mut log = wal::header(&superblock.uuid, superblock.last_txid, salt);
    superblock.last_txid += 1;
    let mut writer = wal::Writer::new(superblock.last_txid, salt);
    log.extend(writer.begin());
    let catalog = heap::load_catalog(&pager)?;
    let table = catalog.tables.first().ok_or("no table")?;
    let mut pages = 1;
    for page in heap::chain(&pager, PageType::Heap, table.heap_first).take(1000) {
        let mut page = (*page?).clone();
        page.seal(superblock.last_txid);
        log.extend(writer.image(page.id(), &page));
        pages += 1;
    }
    log.extend(writer.image(0, &superblock.encode()));
    log.extend(writer.commit());
    Ok((log, pages))
}

fn run(path: &Path, rows: usize) -> Result<(), Error> {
    let mut db = Database::create(path, false)?;
    db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY, grp INTEGER, name TEXT NOT NULL, score REAL)")?;
    db.execute(b"CREATE INDEX by_grp ON t (grp)")?;
    let insert = |i: usize| {
        format!("INSERT INTO t (id, grp, name, score) VALUES ({i}, {}, 'name-{i:06}', {}.5)", i / 10, i % 100)
    };
    let started = Instant::now();
    for start in (0..rows).step_by(1000) {
        db.execute(b"BEGIN")?;
        for i in start..start + 1000 {
            db.execute(insert(i).as_bytes())?;
        }
        db.execute(b"COMMIT")?;
    }
    let load = started.elapsed();
    if count(&mut db, "SELECT COUNT(*) FROM t")? != i64::try_from(rows)? {
        return Err("rows are missing after the load".into());
    }

    let groups = rows / 10;
    measure(&mut db, rows, "SELECT by primary key", 2000, 1, |i| {
        format!("SELECT * FROM t WHERE id = {}", scatter(i, rows))
    })?;
    measure(&mut db, rows, "SELECT by secondary index, 10 rows", 1000, 10, |i| {
        format!("SELECT * FROM t WHERE grp = {}", scatter(i, groups))
    })?;
    measure(&mut db, rows, "SELECT range of secondary index, 100 rows", 200, 100, |i| {
        let low = scatter(i, groups - 9);
        format!("SELECT * FROM t WHERE grp >= {low} AND grp < {}", low + 10)
    })?;
    measure(&mut db, rows, "COUNT(*), full scan", 20, 1, |_| {
        "SELECT COUNT(*) FROM t WHERE score >= 50.0".into()
    })?;
    measure(&mut db, rows, "INSERT, own commit", 100, 1, |i| insert(rows + i))?;
    measure(&mut db, rows, "UPDATE by primary key, own commit", 100, 1, |i| {
        format!("UPDATE t SET score = 1.25 WHERE id = {}", scatter(i, rows))
    })?;
    db.check()?;
    drop(db);

    let mut times = Vec::new();
    for _ in 0..10 {
        let started = Instant::now();
        drop(Database::open(path, false)?);
        times.push(started.elapsed());
    }
    report(rows, "Open, empty log", times);

    let bytes = std::fs::read(path)?;
    let (log, pages) = replay_log(&bytes)?;
    let log_path = path.with_extension("tinydb.wal");
    let mut times = Vec::new();
    for _ in 0..10 {
        std::fs::write(path, &bytes)?;
        std::fs::write(&log_path, &log)?;
        let started = Instant::now();
        drop(Database::open(path, false)?);
        times.push(started.elapsed());
    }
    report(rows, &format!("Open, replay {pages} pages"), times);
    let db = Database::open(path, false)?;
    db.check()?;

    eprintln!(
        "{rows} rows: loaded in {:.2} s with 1,000 rows per commit ({:.0} rows/s), file {:.1} MiB",
        load.as_secs_f64(),
        rows as f64 / load.as_secs_f64(),
        bytes.len() as f64 / 1_048_576.0,
    );
    Ok(())
}

fn main() -> Result<(), Error> {
    if cfg!(debug_assertions) {
        return Err("run with --release".into());
    }
    let dir = std::env::temp_dir().join(format!("tinysql-bench-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    println!("| Rows | Operation | Runs | p50 ms | p95 ms |\n|---|---|---|---|---|");
    let result = [1_000, 10_000, 100_000].iter().try_for_each(|n| run(&dir.join(format!("{n}.tinydb")), *n));
    std::fs::remove_dir_all(&dir)?;
    result
}
