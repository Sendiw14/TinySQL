//! M6 gate: the real `tinysql` binary on real files.
#![allow(clippy::arithmetic_side_effects)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_tinysql");

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tinysql-cli-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn spawn(args: &[&str]) -> Child {
    let mut command = Command::new(BIN);
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

/// Exit code, standard output and standard error.
fn run(args: &[&str], input: &str) -> (i32, String, String) {
    let mut child = spawn(args);
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let Output { status, stdout, stderr } = child.wait_with_output().unwrap();
    let text = |b| String::from_utf8(b).unwrap();
    (status.code().unwrap_or(-1), text(stdout), text(stderr))
}

/// Journey J1 of the master prompt, Section 1.
#[test]
fn journey_j1() {
    let dir = TempDir::new("j1");
    let db = dir.path("demo.tinydb");
    let (code, out, err) = run(
        &["shell", "--create", &db],
        "CREATE TABLE students (\n  id INTEGER PRIMARY KEY,\n  name TEXT NOT NULL, -- it's a comment;\n  year INTEGER\n);\n\
         INSERT INTO students (id, name, year) VALUES (1, 'Alex', 2026);\n\
         INSERT INTO students (id, name) VALUES (2, 'Sam; O''Neil');\n\
         SELECT * FROM students ORDER BY id;\n\
         SELECT COUNT(*) FROM students;\n\
         BEGIN; UPDATE students SET year = 1 WHERE id = 1; SELECT year FROM students WHERE id = 1; ROLLBACK;\n\
         CREATE INDEX by_year ON students (year);\n\
         EXPLAIN SELECT name FROM students WHERE year = 2026;\n\
         .tables\n.schema students\n.quit\nnever read",
    );
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "table students created\n1 row changed\n1 row changed\n\
         id | name         | year\n---+--------------+-----\n 1 | Alex         | 2026\n 2 | Sam; O'Neil  | NULL\n(2 rows)\n"
            .replace("name         |", "name        |")
            .replace("--------------", "-------------")
            .replace("Alex         |", "Alex        |")
            .replace("O'Neil  |", "O'Neil |")
            + "count\n-----\n    2\n(1 row)\n\
         transaction started\n1 row changed\nyear\n----\n   1\n(1 row)\ntransaction rolled back\n\
         index by_year created\n\
         INDEX LOOKUP students.year = 2026\nPROJECT name\n\
         students\n\
         CREATE TABLE students (id INTEGER PRIMARY KEY, name TEXT NOT NULL, year INTEGER);\n\
         CREATE INDEX by_year ON students (year);\n"
    );
    let (code, out, _) = run(&["shell", &db], ".mode json\nSELECT year FROM students ORDER BY id;\n");
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "{\"kind\":\"rows\",\"columns\":[{\"name\":\"year\",\"nullable\":true,\"type\":\"INTEGER\"}],\"rows\":[[\"2026\"],[null]]}\n"
    );
    assert_eq!(run(&["doctor", &db], "").0, 0);
}

#[test]
fn errors_are_typed_and_stop_scripts() {
    let dir = TempDir::new("errors");
    let db = dir.path("a.tinydb");
    let (code, _, err) = run(&["shell", &db], "");
    assert_eq!(code, 1);
    assert!(err.contains("error[NOT_FOUND]") && err.contains("--create"), "{err}");
    assert_eq!(run(&["shell", "--create", &db], "CREATE TABLE t (id INTEGER PRIMARY KEY);").0, 0);
    let (code, out, err) = run(&["shell", &db], "SELECT nope FROM t;\nINSERT INTO t (id) VALUES (1);\n");
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(
        err,
        "error[UNKNOWN_COLUMN]: column does not exist in this table\n  | SELECT nope FROM t;\n  |        ^^^^\n"
    );
    let (code, _, err) = run(&["shell", &db], "SELECT * FROM t");
    assert!(code == 1 && err.contains("has no ;"), "{err}");
    let (code, _, err) = run(&["shell", &db], "BEGIN;\nINSERT INTO t (id) VALUES (7);\n");
    assert!(code == 1 && err.contains("discarded"), "{err}");
    assert!(run(&["shell", &db], "SELECT COUNT(*) FROM t;").1.contains("    0\n"));
    let (code, _, err) = run(&["shell", &db], ".mode json\nSELECT * FROM t JOIN u;\n");
    assert!(code == 1 && err.contains(r#""code":"UNSUPPORTED_KEYWORD""#), "{err}");
    for args in [
        &["shell"][..],
        &["shell", &db, "x"],
        &["shell", "--port", "1", &db],
        &["serve", &db, "--host", "0.0.0.0"],
        &["serve", &db, "--port", "99999"],
        &["serve", &db, "--port"],
        &["nope"],
        &[],
    ] {
        assert_eq!(run(args, "").0, 2, "{args:?}");
    }
    assert!(run(&["--help"], "").1.contains("tinysql serve"));
    assert!(run(&["shell", &db], ".help\n.timer on\nSELECT * FROM t;\n").1.contains("engine time:"));
    assert_eq!(run(&["shell", &db], ".nope\n").0, 1);

    fs::write(dir.path("b.tinydb.tmp-0123456789abcdef"), b"x").unwrap();
    let (code, out, _) = run(&["doctor", &dir.path("b.tinydb")], "");
    assert!(code == 1 && out.contains("tmp-0123456789abcdef"), "{out}");
    let mut bytes = fs::read(&db).unwrap();
    bytes[5000] ^= 1;
    fs::write(&db, bytes).unwrap();
    assert!(run(&["doctor", &db], "").2.contains("CORRUPT_FILE"));
}

/// FP-36 and FP-37: a second process is refused; after `kill -9` the lock is free.
#[test]
fn lock_between_processes() {
    let dir = TempDir::new("lock");
    let db = dir.path("a.tinydb");
    let mut first = spawn(&["shell", "--create", &db]);
    first.stdin.as_mut().unwrap().write_all(b"CREATE TABLE t (id INTEGER PRIMARY KEY);\n").unwrap();
    let mut line = String::new();
    BufReader::new(first.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line, "table t created\n");
    assert!(run(&["shell", &db], "").2.contains("error[LOCKED]"));
    first.kill().unwrap();
    first.wait().unwrap();
    assert_eq!(run(&["shell", &db], ".tables").1, "t\n");
}

/// `kill -9` at arbitrary moments of a write load. Every acknowledged row must survive; at most one more may exist.
/// This proves recovery from a killed process, not from a power cut.
#[test]
fn acknowledged_commits_survive_kill() {
    let dir = TempDir::new("kill");
    let db = dir.path("a.tinydb");
    assert_eq!(run(&["shell", "--create", &db], "CREATE TABLE t (id INTEGER PRIMARY KEY, s TEXT); CREATE TABLE u (id INTEGER PRIMARY KEY, n INTEGER); CREATE INDEX n ON u (n);").0, 0);
    let mut rows = 0;
    for round in 0..40u64 {
        let mut child = spawn(&["shell", &db]);
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || {
            for id in rows + 1.. {
                let text = "x".repeat(id * 37 % 2500);
                if writeln!(stdin, "INSERT INTO t (id, s) VALUES ({id}, '{text}');").is_err() {
                    break;
                }
            }
        });
        let stdout = child.stdout.take().unwrap();
        let reader = std::thread::spawn(move || {
            BufReader::new(stdout).lines().map_while(Result::ok).filter(|l| l == "1 row changed").count()
        });
        std::thread::sleep(Duration::from_millis(20 + round * 7 % 60));
        child.kill().unwrap();
        child.wait().unwrap();
        writer.join().unwrap();
        let acknowledged = rows + reader.join().unwrap();
        let (code, out, err) = run(&["doctor", &db], "");
        assert_eq!(code, 0, "round {round}: {out}{err}");
        let out = run(
            &["shell", &db],
            ".mode json\nSELECT COUNT(*) FROM t;\nSELECT id FROM t ORDER BY id DESC LIMIT 1;\n",
        )
        .1;
        let numbers: Vec<usize> = out
            .lines()
            .map(|l| l.rsplit("[[\"").next().unwrap().split('"').next().unwrap().parse().unwrap_or(0))
            .collect();
        rows = numbers[0];
        assert!(
            rows == acknowledged || rows == acknowledged + 1,
            "round {round}: {acknowledged} acknowledged, {rows} found"
        );
        assert_eq!(numbers[1], rows, "round {round}: rows are 1..=n");
    }
    assert!(rows > 40, "only {rows} rows were written; the test proves little");
}

#[test]
fn serve_prints_a_token_and_stops_on_interrupt() {
    let dir = TempDir::new("serve");
    let db = dir.path("a.tinydb");
    run(&["shell", "--create", &db], "CREATE TABLE t (id INTEGER PRIMARY KEY);");
    let mut child = spawn(&["serve", &db, "--port", "0"]);
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let address = lines.next().unwrap().unwrap().rsplit("http://").next().unwrap().to_owned();
    let token = lines.next().unwrap().unwrap().split_whitespace().last().unwrap().to_owned();
    assert!(address.starts_with("127.0.0.1:"), "{address}");
    let mut stream = TcpStream::connect(&address).unwrap();
    write!(stream, "GET /v1/schema HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n").unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 200") && reply.contains(r#""name":"t""#), "{reply}");
    assert!(run(&["shell", &db], "").2.contains("error[LOCKED]"));
    assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    let Output { status, stderr, .. } = child.wait_with_output().unwrap();
    let log = String::from_utf8(stderr).unwrap();
    assert_eq!(status.code(), Some(0), "{log}");
    assert!(log.contains("route=\"GET /v1/schema\" status=200") && !log.contains(&token), "{log}");
    assert_eq!(run(&["doctor", &db], "").0, 0);
}

/// A log reader that is gone must not turn a saved change into a crash.
#[test]
fn serve_survives_a_closed_log() {
    let dir = TempDir::new("log");
    let db = dir.path("a.tinydb");
    run(&["shell", "--create", &db], "CREATE TABLE t (id INTEGER PRIMARY KEY);");
    let mut child = spawn(&["serve", &db, "--port", "0"]);
    drop(child.stderr.take());
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let address = lines.next().unwrap().unwrap().rsplit("http://").next().unwrap().to_owned();
    let token = lines.next().unwrap().unwrap().split_whitespace().last().unwrap().to_owned();
    for id in 1..3 {
        let body = format!(r#"{{"sql": "INSERT INTO t (id) VALUES ({id})"}}"#);
        let mut stream = TcpStream::connect(&address).unwrap();
        write!(stream, "POST /v1/query HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    }
    assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    assert_eq!(child.wait().unwrap().code(), Some(0));
}

#[test]
fn text_cannot_control_the_terminal() {
    let dir = TempDir::new("control");
    let db = dir.path("a.tinydb");
    let evil = "\u{1b}[31m \u{9b}31m \u{7f} \u{202e} \u{200f} \u{61c}";
    let sql = format!(
        "CREATE TABLE t (id INTEGER PRIMARY KEY, s TEXT);\nINSERT INTO t (id, s) VALUES (1, '{evil}');\n\
         SELECT * FROM t;\nEXPLAIN SELECT * FROM t WHERE s = '{evil}';\n.mode json\nSELECT * FROM t;\n\
         EXPLAIN SELECT * FROM t WHERE s = '{evil}';\n"
    );
    let (_, out, _) = run(&["shell", "--create", &db], &sql);
    assert!(out.contains("31m") && out.contains("\\u009b"), "{out}");
    assert!(
        !out.chars().any(|c| (c.is_control() && c != '\n') || "\u{202e}\u{200f}\u{61c}".contains(c)),
        "{out:?}"
    );
}
