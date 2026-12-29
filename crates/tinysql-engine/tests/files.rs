//! M3/M5 gate on real files: reopen, locking and path rules (ADR-06).
#![allow(clippy::arithmetic_side_effects)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use tinysql_engine::storage::files::random;
use tinysql_engine::{Database, ErrorCode, Outcome, Value};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let name = format!("tinysql-test-{:016x}", u64::from_le_bytes(random().unwrap()));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open_error(path: &std::path::Path) -> ErrorCode {
    Database::open(path, false).err().expect("open must fail").code
}

#[test]
fn schema_and_rows_survive_reopen() {
    let dir = TempDir::new();
    let path = dir.path("a.tinydb");
    let mut db = Database::create(&path, false).unwrap();
    for sql in [
        "CREATE TABLE t (id INTEGER PRIMARY KEY, n INTEGER, r REAL, b BOOLEAN, s TEXT NOT NULL)",
        "CREATE INDEX t_n ON t (n)",
        "INSERT INTO t (id, n, r, b, s) VALUES (-9223372036854775808, 5, 0.1, TRUE, 'héllo ''w''')",
        "INSERT INTO t (id, r, b, s) VALUES (9223372036854775807, NULL, NULL, '')",
    ] {
        db.execute(sql.as_bytes()).unwrap();
    }
    db.execute(b"BEGIN").unwrap();
    db.execute(b"DELETE FROM t WHERE id > 0").unwrap();
    drop(db); // An open transaction is lost.
    let mut db = Database::open(&path, false).unwrap();
    db.check().unwrap();
    let Outcome::Rows { rows, .. } = db.execute(b"SELECT * FROM t ORDER BY id").unwrap() else { panic!() };
    let text = |s: &str| Value::Text(s.into());
    assert_eq!(
        rows[0],
        [
            Value::Integer(i64::MIN),
            Value::Integer(5),
            Value::Real(0.1),
            Value::Boolean(true),
            text("héllo 'w'")
        ]
    );
    assert_eq!(rows[1], [Value::Integer(i64::MAX), Value::Null, Value::Null, Value::Null, text("")]);
    assert_eq!(fs::metadata(dir.path("a.tinydb.wal")).unwrap().len(), 0);
}

/// FP-36. `flock` treats two handles in one process like two processes.
#[test]
fn second_open_is_locked() {
    let dir = TempDir::new();
    let path = dir.path("a.tinydb");
    let first = Database::create(&path, false).unwrap();
    assert_eq!(open_error(&path), ErrorCode::Locked);
    drop(first);
    Database::open(&path, false).unwrap();
}

/// FP-27 and the path rules.
#[test]
fn unusual_paths_are_refused() {
    let dir = TempDir::new();
    let path = dir.path("a.tinydb");
    assert_eq!(open_error(&path), ErrorCode::NotFound);
    assert!(!path.exists(), "open must not create a file");

    fs::write(dir.path("a.tinydb.wal"), b"orphan").unwrap();
    assert_eq!(open_error(&path), ErrorCode::NotFound);
    assert_eq!(Database::create(&path, false).err().unwrap().code, ErrorCode::AlreadyExists);
    assert_eq!(fs::read(dir.path("a.tinydb.wal")).unwrap(), b"orphan");
    fs::remove_file(dir.path("a.tinydb.wal")).unwrap();

    drop(Database::create(&path, false).unwrap());
    let before = fs::read(&path).unwrap();
    assert_eq!(Database::create(&path, false).err().unwrap().code, ErrorCode::AlreadyExists);
    assert!(fs::read(&path).unwrap() == before);

    symlink(&path, dir.path("link.tinydb")).unwrap();
    assert_eq!(open_error(&dir.path("link.tinydb")), ErrorCode::UnsupportedPath);
    assert_eq!(open_error(&dir.0), ErrorCode::UnsupportedPath);
    fs::hard_link(&path, dir.path("second.tinydb")).unwrap();
    assert_eq!(open_error(&path), ErrorCode::UnsupportedPath);
    fs::remove_file(dir.path("second.tinydb")).unwrap();

    fs::write(dir.path("elsewhere"), b"").unwrap();
    symlink(dir.path("elsewhere"), dir.path("a.tinydb.wal")).unwrap();
    assert_eq!(open_error(&path), ErrorCode::UnsupportedPath);
    fs::remove_file(dir.path("a.tinydb.wal")).unwrap();
    fs::write(dir.path("elsewhere"), b"not a WAL").unwrap();
    fs::hard_link(dir.path("elsewhere"), dir.path("a.tinydb.wal")).unwrap();
    assert_eq!(open_error(&path), ErrorCode::UnsupportedPath);
    assert_eq!(fs::read(dir.path("elsewhere")).unwrap(), b"not a WAL");
    fs::remove_file(dir.path("a.tinydb.wal")).unwrap();
    Database::open(&path, false).unwrap();
}

/// The WAL holds page images, so it must not be easier to read than the database.
#[test]
fn wal_has_the_permissions_of_the_database() {
    let dir = TempDir::new();
    let path = dir.path("a.tinydb");
    let mut db = Database::create(&path, false).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY)").unwrap();
    let mode = fs::metadata(dir.path("a.tinydb.wal")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    drop(db);
    // Made private only after the WAL existed.
    fs::set_permissions(dir.path("a.tinydb.wal"), fs::Permissions::from_mode(0o644)).unwrap();
    drop(Database::open(&path, false).unwrap());
    let mode = fs::metadata(dir.path("a.tinydb.wal")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn other_files_are_not_databases() {
    let dir = TempDir::new();
    let path = dir.path("a.tinydb");
    for (bytes, code) in [
        (vec![0; 8192], ErrorCode::FormatVersion),
        (b"SQLite format 3\0".repeat(512), ErrorCode::FormatVersion),
        (Vec::new(), ErrorCode::CorruptFile),
    ] {
        fs::write(&path, &bytes).unwrap();
        assert_eq!(open_error(&path), code);
        assert!(fs::read(&path).unwrap() == bytes);
    }
}
