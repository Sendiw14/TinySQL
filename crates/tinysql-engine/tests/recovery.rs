//! M5 gate: WAL bytes, and an error or crash at every file operation of a workload (ADR-05,
//! `docs/wal-failpoint-matrix.csv`).
//!
//! `Disk` models two layers per file: what the program reads back and what is durable. Unsynced writes, lengths
//! and directory entries can be lost, and sectors can tear. This is a model, not a real power cut.
#![allow(clippy::arithmetic_side_effects)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex};
use tinysql_engine::storage::crc32c::crc32c;
use tinysql_engine::storage::files::{Files, MemoryFiles, Target};
use tinysql_engine::storage::page::{PAGE_SIZE, Page, PageType, Superblock};
use tinysql_engine::storage::pager::genesis;
use tinysql_engine::storage::wal;
use tinysql_engine::{Database, ErrorCode, Health, Outcome, Value};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/format/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

// ---------- fault-injecting files ----------

const SECTOR: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    /// The operation fails with an I/O error. It has its full effect or none.
    Error,
    /// Half of a write is stored, then the disk is full.
    Short,
    KillBefore,
    /// Killed after half of a write.
    KillMiddle,
    KillAfter,
}
const FAULTS: [Fault; 5] =
    [Fault::Error, Fault::Short, Fault::KillBefore, Fault::KillMiddle, Fault::KillAfter];

#[derive(Default, Clone)]
struct File {
    cache: Vec<u8>,
    durable: Vec<u8>,
    dirty: BTreeSet<usize>,
}

impl File {
    fn new(bytes: Vec<u8>) -> Self {
        File { cache: bytes.clone(), durable: bytes, dirty: BTreeSet::new() }
    }

    fn write(&mut self, at: usize, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let end = at + bytes.len();
        if self.cache.len() < end {
            self.cache.resize(end, 0);
        }
        self.cache[at..end].copy_from_slice(bytes);
        self.dirty.extend(at / SECTOR..=(end - 1) / SECTOR);
    }

    /// Moves the dirty sectors that `keep` selects to durable storage.
    fn flush(&mut self, mut keep: impl FnMut() -> bool) {
        self.durable.resize(self.cache.len(), 0);
        for sector in std::mem::take(&mut self.dirty) {
            let start = sector * SECTOR;
            let end = (start + SECTOR).min(self.cache.len());
            if start < end && keep() {
                self.durable[start..end].copy_from_slice(&self.cache[start..end]);
            }
        }
    }

    /// Power loss or a failed sync: the new length and each sector are stored completely, in part or not at all.
    fn flush_some(&mut self, mut seed: u64) {
        let mut random = |below: usize| {
            xorshift(&mut seed);
            (seed >> 8) as usize % below
        };
        if random(2) == 0 {
            self.durable.resize(self.cache.len(), 0);
        }
        for sector in std::mem::take(&mut self.dirty) {
            let start = sector * SECTOR;
            let end = (start + SECTOR).min(self.cache.len()).min(self.durable.len());
            if start >= end {
                continue;
            }
            let stored = match random(4) {
                0 => 0,
                1 => end - start,
                2 => random(end - start),
                // Tears inside a header or a small frame are rare otherwise.
                _ => random((end - start).min(64)),
            };
            self.durable[start..start + stored].copy_from_slice(&self.cache[start..start + stored]);
        }
    }
}

fn xorshift(state: &mut u64) {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
}

struct Disk {
    db: File,
    wal: File,
    ops: usize,
    log: Vec<String>,
    /// Faults by operation number.
    plan: BTreeMap<usize, Fault>,
    fired: Vec<String>,
    dead: bool,
    rng: u64,
    /// The directory entry of the WAL is durable.
    wal_linked: bool,
}

impl Disk {
    fn new(db: Vec<u8>, seed: u64) -> Self {
        Disk {
            db: File::new(db),
            wal: File::default(),
            ops: 0,
            log: Vec::new(),
            plan: BTreeMap::new(),
            fired: Vec::new(),
            dead: false,
            rng: seed | 1,
            wal_linked: false,
        }
    }

    fn coin(&mut self) -> bool {
        xorshift(&mut self.rng);
        self.rng & 0x100 != 0
    }

    fn seed(&mut self) -> u64 {
        xorshift(&mut self.rng);
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1
    }

    fn file(&mut self, target: Target) -> &mut File {
        match target {
            Target::Db => &mut self.db,
            Target::Wal => &mut self.wal,
        }
    }

    /// Runs one operation. `apply(file, half)` performs it, or half of it.
    fn step(&mut self, name: String, target: Target, apply: impl Fn(&mut File, bool)) -> io::Result<()> {
        let killed = || io::Error::other("the process is dead");
        if self.dead {
            return Err(killed());
        }
        let fault = self.plan.get(&self.ops).copied();
        self.ops += 1;
        if let Some(fault) = fault {
            self.fired.push(format!("{name}:{fault:?}"));
        }
        self.log.push(name);
        let whole = fault == Some(Fault::Error) && self.coin();
        let file = self.file(target);
        match fault {
            None => apply(file, false),
            Some(Fault::Error) => {
                if whole {
                    apply(file, false);
                }
                return Err(io::Error::other("injected"));
            }
            Some(Fault::Short) => {
                apply(file, true);
                return Err(ErrorKind::StorageFull.into());
            }
            Some(Fault::KillBefore) => self.dead = true,
            Some(Fault::KillMiddle) => {
                apply(file, true);
                self.dead = true;
            }
            Some(Fault::KillAfter) => {
                apply(file, false);
                self.dead = true;
            }
        }
        if self.dead { Err(killed()) } else { Ok(()) }
    }

    /// The process is gone. With `lossy`, half of the time the power fails too, and unsynced changes reach the
    /// disk or not at random. Otherwise the OS cache survives, so a later power failure can still lose them.
    fn restart(&mut self, lossy: bool) {
        self.dead = false;
        if !lossy || self.coin() {
            return;
        }
        for target in [Target::Db, Target::Wal] {
            let seed = self.seed();
            let file = self.file(target);
            file.flush_some(seed);
            file.cache = file.durable.clone();
        }
        if !self.wal_linked && self.coin() {
            self.wal = File::default();
        }
    }
}

#[derive(Clone)]
struct Shared(Arc<Mutex<Disk>>);

impl Files for Shared {
    fn len(&self, target: Target) -> io::Result<u64> {
        Ok(self.0.lock().unwrap().file(target).cache.len() as u64)
    }

    fn read_at(&self, target: Target, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut disk = self.0.lock().unwrap();
        let start = offset as usize;
        let source = disk.file(target).cache.get(start..start + buf.len());
        buf.copy_from_slice(source.ok_or(ErrorKind::UnexpectedEof)?);
        Ok(())
    }

    fn write_at(&mut self, target: Target, offset: u64, bytes: &[u8]) -> io::Result<()> {
        self.0.lock().unwrap().step(format!("write {target:?}"), target, |f, half| {
            f.write(offset as usize, if half { &bytes[..bytes.len() / 2] } else { bytes });
        })
    }

    fn set_len(&mut self, target: Target, len: u64) -> io::Result<()> {
        self.0.lock().unwrap().step(format!("set_len {target:?}"), target, |f, half| {
            if !half {
                f.cache.resize(len as usize, 0);
            }
        })
    }

    fn sync(&mut self, target: Target) -> io::Result<()> {
        let mut disk = self.0.lock().unwrap();
        // A failed sync stores some sectors and forgets that the others were dirty.
        let keep: Vec<bool> = (0..disk.file(target).dirty.len()).map(|_| disk.coin()).collect();
        let result = disk.step(format!("sync {target:?}"), target, |f, half| {
            let mut keep = keep.iter();
            f.flush(|| !half || *keep.next().unwrap());
        });
        if result.is_err() && !disk.dead {
            let seed = disk.seed();
            disk.file(target).flush_some(seed);
        }
        result
    }

    fn create_wal(&mut self) -> io::Result<()> {
        self.0.lock().unwrap().step("create_wal".into(), Target::Wal, |_, _| ())
    }

    fn sync_dir(&mut self) -> io::Result<()> {
        let mut disk = self.0.lock().unwrap();
        let result = disk.step("sync_dir".into(), Target::Wal, |_, _| ());
        disk.wal_linked |= result.is_ok();
        result
    }
}

// ---------- workload ----------

/// Each entry is one unit of work that commits once.
const WORK: [&[&str]; 6] = [
    &["CREATE TABLE t (id INTEGER PRIMARY KEY, a INTEGER, s TEXT)"],
    &["INSERT INTO t (id, a, s) VALUES (1, 10, 'one')"],
    &["CREATE INDEX t_a ON t (a)"],
    &[
        "BEGIN",
        "INSERT INTO t (id, a, s) VALUES (2, 20, 'two')",
        "UPDATE t SET a = 11 WHERE id = 1",
        "COMMIT",
    ],
    &["UPDATE t SET a = 30 WHERE id >= 1"],
    &["DELETE FROM t WHERE id = 1"],
];

/// Everything a user can observe.
#[derive(Debug, Clone, PartialEq)]
struct View {
    schema: String,
    rows: Vec<Vec<Value>>,
    by_index: Vec<Vec<Value>>,
}

fn query(db: &mut Database, sql: &str) -> Vec<Vec<Value>> {
    match db.execute(sql.as_bytes()) {
        Ok(Outcome::Rows { rows, .. }) => rows,
        Err(e) if e.code == ErrorCode::UnknownTable => Vec::new(),
        other => panic!("{sql}: {other:?}"),
    }
}

fn view(db: &mut Database) -> View {
    let schema =
        db.schema().tables.iter().map(|t| format!("{} {:?}", t.name, t.index.as_ref().map(|i| &i.name)));
    View {
        schema: schema.collect(),
        rows: query(db, "SELECT * FROM t ORDER BY id"),
        by_index: query(db, "SELECT id FROM t WHERE a = 30 ORDER BY id"),
    }
}

/// `states[n]` is the view after `n` units of work.
fn expected_states() -> Vec<View> {
    let mut db = Database::in_memory().unwrap();
    let mut states = vec![view(&mut db)];
    for unit in WORK {
        for sql in unit {
            db.execute(sql.as_bytes()).unwrap();
        }
        states.push(view(&mut db));
    }
    states
}

fn reopen(disk: &Shared, lossy: bool) -> Result<Database, String> {
    for _ in 0..4 {
        disk.0.lock().unwrap().restart(lossy);
        match Database::from_files(Box::new(disk.clone())) {
            Ok(db) => return Ok(db),
            // An injected fault during recovery. Opening again must work.
            Err(e) if matches!(e.code, ErrorCode::Io | ErrorCode::NoSpace) => {}
            Err(e) => return Err(format!("refused to open: {e:?}")),
        }
    }
    Err("never opens".into())
}

/// Runs the workload with the planned faults, reopening after each failure, until one unit after the last fault.
fn run(plan: &[(usize, Fault)], lossy: bool, seed: u64, states: &[View]) -> Result<Shared, String> {
    let disk = Shared(Arc::new(Mutex::new(Disk::new(genesis([7; 16]), seed))));
    disk.0.lock().unwrap().plan = plan.iter().copied().collect();
    let mut db = reopen(&disk, false)?;
    let mut done = 0;
    let mut attempts = 0;
    let last_fault = plan.iter().map(|(at, _)| *at).max().unwrap_or(usize::MAX);
    while done < WORK.len() {
        attempts += 1;
        let (faults_over, fired) = {
            let disk = disk.0.lock().unwrap();
            (disk.ops > last_fault, disk.fired.len())
        };
        if attempts > WORK.len() + 4 {
            return Err("no progress".into());
        }
        let result = WORK[done].iter().try_for_each(|sql| db.execute(sql.as_bytes()).map(|_| ()));
        let warned = db.commit_degraded();
        let dead = disk.0.lock().unwrap().dead;
        let mut reopen_needed = dead;
        let allowed = match (&result, dead) {
            (_, true) => done..=done + 1,
            (Ok(()), _) => {
                if view(&mut db) != states[done + 1] {
                    return Err("wrong live state after a commit".into());
                }
                if warned != (db.health() == Health::ReadOnlyDegraded) {
                    return Err("degraded commit without a warning".into());
                }
                if db.health() == Health::ReadOnlyDegraded {
                    let write = db.execute(b"DELETE FROM t WHERE id = 99").unwrap_err().code;
                    if write != ErrorCode::ReadOnlyDegraded {
                        return Err(format!("write while degraded: {write:?}"));
                    }
                    reopen_needed = true;
                }
                done + 1..=done + 1
            }
            (Err(e), _) => {
                reopen_needed = db.health() != Health::Ok;
                match e.code {
                    ErrorCode::CommitOutcomeUncertain if reopen_needed => {}
                    ErrorCode::Io | ErrorCode::NoSpace => {}
                    code => return Err(format!("unexpected error {code:?}")),
                }
                // After a failed sync or a failed emptying of the WAL, its content on the disk is unknown.
                let must_stop = |f: &String| f.starts_with("sync") || f.starts_with("set_len");
                if !reopen_needed && disk.0.lock().unwrap().fired[fired..].iter().any(must_stop) {
                    return Err("still usable after a failed sync".into());
                }
                if reopen_needed {
                    let next = db.execute(b"SELECT * FROM t").unwrap_err().code;
                    if next != ErrorCode::Quarantined {
                        return Err(format!("statement while quarantined: {next:?}"));
                    }
                } else {
                    // ADR-02: a failed COMMIT leaves the transaction aborted.
                    if WORK[done].len() > 1 {
                        db.execute(b"ROLLBACK").map_err(|e| format!("rollback: {e:?}"))?;
                    }
                    if view(&mut db) != states[done] {
                        return Err("wrong live state after an error".into());
                    }
                }
                if e.code == ErrorCode::CommitOutcomeUncertain { done..=done + 1 } else { done..=done }
            }
        };
        if reopen_needed {
            drop(db);
            db = reopen(&disk, lossy)?;
        }
        let now = view(&mut db);
        done =
            allowed.clone().find(|n| states[*n] == now).ok_or(format!("state is not one of {allowed:?}"))?;
        if reopen_needed {
            db.check().map_err(|e| format!("integrity: {e:?}"))?;
        }
        // One more unit of work has succeeded after the last fault. The rest is a run without faults.
        if faults_over {
            break;
        }
    }
    drop(db);
    let mut db = reopen(&disk, lossy)?;
    if view(&mut db) != states[done] {
        return Err("final state differs".into());
    }
    db.check().map_err(|e| format!("integrity: {e:?}"))?;
    Ok(disk)
}

/// Runs all plans on all cores and reports distinct violations.
fn sweep(plans: Vec<Vec<(usize, Fault)>>, seeds: std::ops::Range<u64>) {
    let states = expected_states();
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let failures = Mutex::new(BTreeMap::<String, usize>::new());
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let (plans, states, failures, seeds) = (&plans, &states, &failures, seeds.clone());
            scope.spawn(move || {
                for (i, plan) in plans.iter().enumerate().skip(worker).step_by(workers) {
                    for lossy in [false, true] {
                        for seed in seeds.clone() {
                            let seed = (seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ i as u64;
                            if let Err(e) = run(plan, lossy, seed, states) {
                                let key = format!("lossy={lossy} {plan:?}: {e}");
                                *failures.lock().unwrap().entry(key).or_default() += 1;
                            }
                        }
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    let shown: Vec<_> = failures.iter().take(10).collect();
    assert!(failures.is_empty(), "{} failing plans, first: {shown:#?}", failures.len());
}

fn operations() -> Vec<String> {
    let disk = run(&[], false, 1, &expected_states()).unwrap();
    std::mem::take(&mut disk.0.lock().unwrap().log)
}

/// FP-07 to FP-23, FP-33 to FP-35 and FP-40 to FP-43.
#[test]
fn one_fault_at_every_operation() {
    let operations = operations();
    for kind in ["create_wal", "sync_dir", "write Wal", "sync Wal", "set_len Wal", "write Db", "sync Db"] {
        assert!(operations.iter().any(|o| o == kind), "the workload never does {kind}");
    }
    let plans = (0..operations.len()).flat_map(|at| FAULTS.map(|f| vec![(at, f)])).collect();
    sweep(plans, 0..16);
}

/// FP-30 to FP-32 and FP-44 to FP-46: a second fault while recovering from, or continuing after, the first.
#[test]
fn a_second_fault_during_recovery() {
    let mut plans = Vec::new();
    for at in 0..operations().len() {
        for first in FAULTS {
            for gap in 1..16 {
                plans.extend(FAULTS.map(|second| vec![(at, first), (at + gap, second)]));
            }
        }
    }
    sweep(plans, 0..2);
}

/// Two crashes in a row around emptying the WAL. Rare enough to need more seeds than the test above.
#[test]
fn two_crashes_around_emptying_the_wal() {
    let kills = [Fault::KillBefore, Fault::KillAfter];
    let mut plans = Vec::new();
    for at in 16..24 {
        for gap in 1..8 {
            plans.extend(kills.iter().flat_map(|a| kills.map(|b| vec![(at, *a), (at + gap, b)])));
        }
    }
    sweep(plans, 0..64);
}

// ---------- WAL bytes ----------

fn superblock(db: &[u8]) -> (Page, Option<Superblock>) {
    let mut page = Page::zeroed();
    page.bytes_mut().copy_from_slice(&db[..PAGE_SIZE]);
    let decoded = Superblock::decode(&page).ok();
    (page, decoded)
}

fn read_all(disk: &Shared, target: Target) -> Vec<u8> {
    disk.0.lock().unwrap().file(target).cache.clone()
}

fn open_files(db: Vec<u8>, wal: Vec<u8>) -> (Shared, Result<Database, ErrorCode>) {
    let disk = Shared(Arc::new(Mutex::new(Disk::new(db, 1))));
    disk.0.lock().unwrap().wal = File::new(wal);
    let opened = Database::from_files(Box::new(disk.clone())).map_err(|e| e.code);
    (disk, opened)
}

#[test]
fn wal_encoding_is_byte_identical() {
    let golden = fixture("wal_one_txn.wal");
    let uuid = golden[16..32].try_into().unwrap();
    let salt = u64::from_le_bytes(golden[40..48].try_into().unwrap());
    let replayed = fixture("wal_one_txn_replayed.tinydb");
    let mut bytes = wal::header(&uuid, 2, salt);
    let mut writer = wal::Writer::new(3, salt);
    bytes.extend(writer.begin());
    for id in [2usize, 0] {
        let mut page = Page::zeroed();
        page.bytes_mut().copy_from_slice(&replayed[id * PAGE_SIZE..][..PAGE_SIZE]);
        bytes.extend(writer.image(id as u32, &page));
    }
    bytes.extend(writer.commit());
    assert!(bytes == golden);
}

/// FP-24, FP-25, FP-28 and FP-31.
#[test]
fn recovery_goldens() {
    let cases: serde_json::Value = serde_json::from_slice(&fixture("wal_negative_cases.json")).unwrap();
    for case in cases["cases"].as_array().unwrap() {
        let name = |key: &str| case[key].as_str().unwrap();
        let (db, wal) = (fixture(name("db")), fixture(name("file")));
        let (disk, opened) = open_files(db.clone(), wal.clone());
        match case["expect"]["db"].as_str() {
            Some(expected) => {
                let opened = opened.unwrap_or_else(|e| panic!("{case}: {e:?}"));
                // The approved transaction 3 rewrites only the heap page, so only the state after it is consistent.
                assert_eq!(opened.check().is_ok(), expected == "wal_one_txn_replayed.tinydb", "{case}");
                assert!(read_all(&disk, Target::Db) == fixture(expected), "{case}");
                assert!(read_all(&disk, Target::Wal).is_empty(), "{case}");
                // Replaying the same WAL again changes nothing, unless it was discarded as incomplete.
                let (again, opened) = open_files(fixture(expected), wal);
                opened.unwrap();
                assert!(read_all(&again, Target::Db) == fixture(expected), "{case}");
            }
            None => {
                assert_eq!(opened.err().unwrap().as_str(), case["expect"]["error"], "{case}");
                assert!(read_all(&disk, Target::Db) == db && read_all(&disk, Target::Wal) == wal, "{case}");
            }
        }
    }
}

/// FP-26, FP-29, FP-47 and header rules.
#[test]
fn foreign_old_and_damaged_files_are_refused() {
    let (base, wal) = (fixture("wal_base_txid2.tinydb"), fixture("wal_one_txn.wal"));
    let refuse = |db: &[u8], wal: &[u8], code: ErrorCode, why: &str| {
        let (disk, opened) = open_files(db.to_vec(), wal.to_vec());
        assert_eq!(opened.err(), Some(code), "{why}");
        assert!(
            read_all(&disk, Target::Db) == db && read_all(&disk, Target::Wal) == wal,
            "{why}: files changed"
        );
    };
    let rebuilt = |edit: &dyn Fn(&mut Superblock)| {
        let mut sb = superblock(&base).1.unwrap();
        edit(&mut sb);
        [sb.encode().bytes(), &base[PAGE_SIZE..]].concat()
    };
    refuse(&rebuilt(&|s| s.uuid[0] ^= 1), &wal, ErrorCode::CorruptWal, "WAL of another database");
    refuse(&rebuilt(&|s| s.last_txid = 9), &wal, ErrorCode::CorruptWal, "older WAL of the same database");
    let mut torn = base.clone();
    torn[1000] ^= 1;
    refuse(&torn, &[], ErrorCode::CorruptFile, "torn superblock without a WAL");
    refuse(&torn, &wal[..wal.len() - 1], ErrorCode::CorruptFile, "torn superblock and an incomplete WAL");
    let mut foreign = torn.clone();
    foreign[20] ^= 1;
    refuse(&foreign, &wal, ErrorCode::CorruptWal, "torn superblock and a foreign WAL");
    // A torn superblock with a complete WAL is repaired from the WAL.
    let (disk, opened) = open_files(torn, wal.clone());
    opened.unwrap();
    assert!(read_all(&disk, Target::Db) == fixture("wal_one_txn_replayed.tinydb"));

    let mut header = wal[..wal::HEADER_SIZE].to_vec();
    header[50] ^= 1;
    open_files(base.clone(), header.clone()).1.unwrap();
    header.push(0);
    refuse(&base, &header, ErrorCode::CorruptWal, "damaged header with data after it");
    refuse(&base[..base.len() - PAGE_SIZE], &[], ErrorCode::CorruptFile, "truncated database");
    refuse(&[&base[..], &[0; 10]].concat(), &[], ErrorCode::CorruptFile, "database with extra bytes");
    refuse(&base[..100], &[], ErrorCode::CorruptFile, "tiny database");
    refuse(&[], &[], ErrorCode::CorruptFile, "empty database");

    let mut newer = base.clone();
    newer[8] = 9;
    refuse(&newer, &wal, ErrorCode::FormatVersion, "database of a newer version");
    let huge = [wal.clone(), vec![0; 64 << 20]].concat();
    refuse(&base, &huge, ErrorCode::CorruptWal, "WAL larger than the limit");
    for (at, code) in [
        (8, ErrorCode::FormatVersion),
        (10, ErrorCode::CorruptWal),
        (12, ErrorCode::CorruptWal),
        (59, ErrorCode::CorruptWal),
    ] {
        let mut header = wal[..60].to_vec();
        header[at] ^= 4;
        let crc = crc32c(&[&header]).to_le_bytes();
        refuse(&base, &[&header, &crc[..], &wal[64..]].concat(), code, "WAL header field");
    }
}

/// Transactions with valid checksums but wrong content.
#[test]
fn wrong_wal_content_never_reaches_the_database() {
    let (base, replayed) = (fixture("wal_base_txid2.tinydb"), fixture("wal_one_txn_replayed.tinydb"));
    let after = superblock(&replayed).1.unwrap();
    let mut heap = Page::zeroed();
    heap.bytes_mut().copy_from_slice(&replayed[2 * PAGE_SIZE..][..PAGE_SIZE]);
    let open = |images: &[(u32, Page)]| {
        let mut writer = wal::Writer::new(3, 5);
        let mut bytes = [wal::header(&after.uuid, 2, 5), writer.begin()].concat();
        images.iter().for_each(|(id, page)| bytes.extend(writer.image(*id, page)));
        bytes.extend(writer.commit());
        let (disk, opened) = open_files(base.clone(), bytes.clone());
        assert!(opened.is_ok() || read_all(&disk, Target::Wal) == bytes, "a refused WAL must be kept");
        (opened.map(|_| ()), read_all(&disk, Target::Db) == base)
    };
    let page0 = |edit: &dyn Fn(&mut Superblock)| {
        let mut sb = after;
        edit(&mut sb);
        (0, sb.encode())
    };
    let same = page0(&|_| ());
    let mut old = heap.clone();
    old.seal(2);
    assert_eq!(open(&[(2, heap.clone()), same.clone()]), (Ok(()), false));
    for (images, why) in [
        (vec![(2, heap.clone())], "no page 0"),
        (vec![same.clone(), (2, heap.clone())], "page 0 is not last"),
        (vec![(2, old), same.clone()], "page of another transaction"),
        (vec![(3, heap.clone()), same.clone()], "page ID differs from the page"),
        (vec![(2, heap.clone()), page0(&|s| s.next_page_id = 2)], "page beyond the end"),
        (vec![(2, heap.clone()), page0(&|s| s.last_txid = 4)], "wrong transaction in page 0"),
        (vec![(2, heap.clone()), page0(&|s| s.uuid[0] ^= 1)], "another database in page 0"),
    ] {
        assert_eq!(open(&images), (Err(ErrorCode::CorruptWal), true), "{why}");
    }
    let longer = [(2, heap), page0(&|s| s.next_page_id += 1)];
    assert_eq!(open(&longer), (Err(ErrorCode::CorruptFile), true), "wrong page count");
    // This damage shows only after the replay. The WAL is kept until the catalog is validated.
    let mut catalog = Page::new(PageType::Heap, 1, [0; 8]);
    catalog.seal(3);
    assert_eq!(open(&[(1, catalog), same]), (Err(ErrorCode::CorruptFile), false));
}

/// A catalog page that links to itself must not be read until memory runs out.
#[test]
fn a_catalog_loop_is_refused_early() {
    let disk = Shared(Arc::new(Mutex::new(Disk::new(genesis([1; 16]), 1))));
    let mut db = Database::from_files(Box::new(disk.clone())).unwrap();
    db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY)").unwrap();
    let mut bytes = read_all(&disk, Target::Db);
    let mut sb = superblock(&bytes).1.unwrap();
    sb.next_page_id = 262_144;
    bytes[..PAGE_SIZE].copy_from_slice(sb.encode().bytes());
    let mut catalog = Page::zeroed();
    catalog.bytes_mut().copy_from_slice(&bytes[PAGE_SIZE..2 * PAGE_SIZE]);
    catalog.bytes_mut()[24..28].copy_from_slice(&1u32.to_le_bytes());
    catalog.seal(1);
    bytes[PAGE_SIZE..2 * PAGE_SIZE].copy_from_slice(catalog.bytes());
    let e = Database::from_files(Box::new(FullDisk(MemoryFiles::new(bytes, Vec::new())))).err().unwrap();
    assert_eq!((e.code, e.message.contains("too many tables")), (ErrorCode::CorruptFile, true), "{e:?}");
}

/// Every damaged or truncated WAL gives an error, the old state or the new state. Never anything else.
#[test]
fn damaged_wal_bytes_never_give_a_third_state() {
    let (base, wal) = (fixture("wal_base_txid2.tinydb"), fixture("wal_one_txn.wal"));
    let replayed = fixture("wal_one_txn_replayed.tinydb");
    let open = |bytes: Vec<u8>, what: String| {
        let mut files = MemoryFiles::new(base.clone(), bytes);
        let (page0, sb) = superblock(&base);
        let mut wal = vec![0; files.len(Target::Wal).unwrap() as usize];
        files.read_at(Target::Wal, 0, &mut wal).unwrap();
        match wal::scan(&wal, &page0, sb.as_ref()) {
            Err(e) => {
                assert!(matches!(e.code, ErrorCode::CorruptWal | ErrorCode::FormatVersion), "{what}: {e:?}")
            }
            Ok(scan) => {
                for (id, page) in scan.complete.iter().flat_map(|t| &t.images) {
                    files.write_at(Target::Db, u64::from(*id) * PAGE_SIZE as u64, page.bytes()).unwrap();
                }
                let mut db = vec![0; base.len()];
                files.read_at(Target::Db, 0, &mut db).unwrap();
                assert!(db == if scan.complete.is_empty() { &base[..] } else { &replayed[..] }, "{what}");
            }
        }
    };
    for at in 0..wal.len() {
        let mut flipped = wal.clone();
        flipped[at] ^= 1 << (at % 8);
        open(flipped, format!("bit flip at {at}"));
        open(wal[..at].to_vec(), format!("truncated to {at}"));
    }
}

/// FP-38: a transaction over the page limit fails as a whole and leaves nothing behind.
#[test]
fn oversized_transaction_is_rejected() {
    let disk = Shared(Arc::new(Mutex::new(Disk::new(genesis([1; 16]), 1))));
    let mut db = Database::from_files(Box::new(disk.clone())).unwrap();
    db.execute(b"CREATE TABLE big (id INTEGER PRIMARY KEY, s TEXT)").unwrap();
    let before = read_all(&disk, Target::Db);
    db.execute(b"BEGIN").unwrap();
    let text = "x".repeat(2900);
    let failed = (0..2000).find_map(|i| {
        let sql = format!("INSERT INTO big (id, s) VALUES ({i}, '{text}')");
        db.execute(sql.as_bytes()).err()
    });
    assert_eq!(failed.unwrap().code, ErrorCode::TxnDirtyPages);
    assert_eq!(db.execute(b"COMMIT").unwrap_err().code, ErrorCode::TxnAborted);
    db.execute(b"ROLLBACK").unwrap();
    assert!(read_all(&disk, Target::Db) == before && read_all(&disk, Target::Wal).is_empty());
    db.execute(b"INSERT INTO big (id, s) VALUES (1, 'ok')").unwrap();
    db.check().unwrap();
}

/// A database file that claims to be at the 1 GiB limit. Only the first pages have content.
struct FullDisk(MemoryFiles);

impl Files for FullDisk {
    fn len(&self, target: Target) -> io::Result<u64> {
        if target == Target::Db { Ok(1 << 30) } else { self.0.len(target) }
    }
    fn read_at(&self, target: Target, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.0.read_at(target, offset, buf)
    }
    fn write_at(&mut self, target: Target, offset: u64, bytes: &[u8]) -> io::Result<()> {
        self.0.write_at(target, offset, bytes)
    }
    fn set_len(&mut self, target: Target, len: u64) -> io::Result<()> {
        self.0.set_len(target, len)
    }
    fn sync(&mut self, target: Target) -> io::Result<()> {
        self.0.sync(target)
    }
    fn create_wal(&mut self) -> io::Result<()> {
        self.0.create_wal()
    }
    fn sync_dir(&mut self) -> io::Result<()> {
        self.0.sync_dir()
    }
}

/// FP-39: the page limit gives a typed error and commits nothing.
#[test]
fn page_limit_is_no_space() {
    let mut db = genesis([1; 16]);
    let mut sb = superblock(&db).1.unwrap();
    sb.next_page_id = 262_144;
    db[..PAGE_SIZE].copy_from_slice(sb.encode().bytes());
    let mut db = Database::from_files(Box::new(FullDisk(MemoryFiles::new(db, Vec::new())))).unwrap();
    let e = db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY)").unwrap_err();
    assert_eq!(e.code, ErrorCode::NoSpace);
    assert!(db.schema().tables.is_empty());
    assert_eq!(db.health(), Health::Ok);
}
