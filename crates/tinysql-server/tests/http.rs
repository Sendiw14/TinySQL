//! M7a gate: the real server over real sockets (ADR-07, ADR-08).
#![allow(clippy::arithmetic_side_effects)]

mod common;

use common::{Mode, Switch};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::{Duration, Instant};
use tinysql_engine::Database;
use tinysql_server::{Log, Server};
use tokio::sync::oneshot;

struct Running {
    port: u16,
    token: String,
    switch: Switch,
    log: Arc<Mutex<Vec<String>>>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Debug)]
struct Reply {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Json {
        serde_json::from_slice(&self.body).unwrap_or(Json::Null)
    }

    fn code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap_or("-").to_owned()
    }
}

/// Reads one response.
fn read_reply(stream: &mut TcpStream) -> Option<Reply> {
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut bytes = Vec::new();
    let mut chunk = [0; 65536];
    let split = loop {
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8(bytes[..split].to_vec()).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let pair = |l: &str| l.split_once(": ").map(|(k, v)| (k.to_lowercase(), v.to_owned()));
    let headers: BTreeMap<_, _> = lines.filter_map(pair).collect();
    let mut body = bytes[split + 4..].to_vec();
    let length = headers.get("content-length").map_or(0, |l| l.parse().unwrap());
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    Some(Reply { status, headers, body })
}

impl Running {
    fn start(seed: &[&str]) -> Self {
        let (files, switch) = common::files();
        let mut db = Database::from_files(files).unwrap();
        for sql in seed {
            db.execute(sql.as_bytes()).unwrap();
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink: Log = {
            let log = Arc::clone(&log);
            Arc::new(move |line: &str| log.lock().unwrap().push(line.to_owned()))
        };
        let (stop, stopped) = oneshot::channel();
        let (ready, bound) = std::sync::mpsc::channel();
        let thread = spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let server = Server::bind(0, Vec::new()).await.unwrap();
                assert!(server.address().ip().is_loopback());
                ready.send((server.address().port(), server.token().to_owned())).unwrap();
                let shutdown = async {
                    let _ = stopped.await;
                };
                server.run(db, sink, shutdown).await.unwrap();
            });
        });
        let (port, token) = bound.recv().unwrap();
        Running { port, token, switch, log, stop: Some(stop), thread: Some(thread) }
    }

    fn connect(&self) -> TcpStream {
        TcpStream::connect(("127.0.0.1", self.port)).unwrap()
    }

    fn raw(&self, request: &[u8]) -> Reply {
        let mut stream = self.connect();
        // A server that refuses early may close before the whole request is written.
        let _ = stream.write_all(request);
        read_reply(&mut stream).expect("no response")
    }

    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        let mut request = format!("{method} {path} HTTP/1.1\r\n");
        for (name, value) in headers {
            let value = value.replace("127.0.0.1:8787", &format!("127.0.0.1:{}", self.port));
            let value = value.replace("evil.example:8787", &format!("evil.example:{}", self.port));
            request += &format!("{name}: {}\r\n", value.replace("<token>", &self.token));
        }
        if method == "POST" {
            request += &format!("Content-Length: {}\r\n", body.len());
        }
        self.raw(&[request.as_bytes(), b"\r\n", body].concat())
    }

    fn query(&self, sql: &str) -> Reply {
        self.request("POST", "/v1/query", &ALL, json!({"sql": sql}).to_string().as_bytes())
    }

    fn count(&self, table: &str) -> String {
        let reply = self.query(&format!("SELECT COUNT(*) FROM {table}")).json();
        reply["result"]["rows"][0][0].as_str().unwrap_or("?").to_owned()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.switch.set(Mode::Normal);
        let _ = self.stop.take().unwrap().send(());
        let result = self.thread.take().unwrap().join();
        if !std::thread::panicking() {
            result.expect("the server must stop cleanly");
        }
    }
}

const HOST: (&str, &str) = ("Host", "127.0.0.1:8787");
const AUTH: (&str, &str) = ("Authorization", "Bearer <token>");
const JSON: (&str, &str) = ("Content-Type", "application/json");
const ALL: [(&str, &str); 3] = [HOST, AUTH, JSON];

const STUDENTS: [&str; 4] = [
    "CREATE TABLE students (id INTEGER PRIMARY KEY, name TEXT NOT NULL, gpa REAL, active BOOLEAN NOT NULL, year INTEGER)",
    "CREATE INDEX idx_students_year ON students (year)",
    "INSERT INTO students (id, name, gpa, active, year) VALUES (1, 'Alex', 3.85, TRUE, 2026)",
    "INSERT INTO students (id, name, active, year) VALUES (2, 'Sam', FALSE, 2025)",
];
const T: &str = "CREATE TABLE t (id INTEGER PRIMARY KEY)";

fn seed_for(fixture: &str) -> Vec<String> {
    let list = |sql: &[&str]| sql.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    match fixture {
        "ddl" => Vec::new(),
        "rows_null_every_type" => list(&[
            "CREATE TABLE n (id INTEGER PRIMARY KEY, i INTEGER, r REAL, t TEXT, b BOOLEAN)",
            "INSERT INTO n (id) VALUES (1)",
        ]),
        "rows_i64_extremes" => {
            let values = ["-9223372036854775808", "-1", "0", "9223372036854775807"];
            let mut sql = list(&["CREATE TABLE e (id INTEGER PRIMARY KEY)"]);
            sql.extend(values.map(|v| format!("INSERT INTO e (id) VALUES ({v})")));
            sql
        }
        "rows_real_edges" => {
            let tiny = format!("0.{}5", "0".repeat(323));
            let big = format!("17976931348623157{}.0", "0".repeat(292));
            let mut sql = list(&["CREATE TABLE f (id INTEGER PRIMARY KEY, r REAL)"]);
            let values = [format!("-{big}"), "0.0".into(), tiny, "0.1".into(), big];
            sql.extend(
                values.iter().enumerate().map(|(i, v)| format!("INSERT INTO f (id, r) VALUES ({i}, {v})")),
            );
            sql
        }
        "rows_unicode_text" => list(&[
            "CREATE TABLE u (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
            "INSERT INTO u (id, name) VALUES (1, 'é漢 <script>''\"')",
            "INSERT INTO u (id, name) VALUES (2, '')",
        ]),
        "error_result_cap" => {
            let mut sql = list(&["CREATE TABLE big (id INTEGER PRIMARY KEY)", "BEGIN"]);
            sql.extend((0..10_001).map(|i| format!("INSERT INTO big (id) VALUES ({i})")));
            sql.push("COMMIT".into());
            sql
        }
        _ => {
            let mut sql = list(&STUDENTS);
            sql.push(T.into());
            sql
        }
    }
}

/// Every golden in `docs/api/fixtures` is sent to a real server and compared in full.
#[test]
fn api_goldens() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api/fixtures");
    let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).collect();
    names.sort();
    assert!(names.len() >= 35);
    for path in names {
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let golden: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut seed = seed_for(&name);
        if name == "schema_students" {
            seed.pop();
        }
        let server = Running::start(&seed.iter().map(String::as_str).collect::<Vec<_>>());
        let mut waiting = Vec::new();
        match name.as_str() {
            "committed_checkpoint_degraded" => server.switch.set(Mode::Degraded),
            "error_commit_uncertain" => server.switch.set(Mode::Uncertain),
            "error_no_space" => server.switch.set(Mode::Full),
            "error_quarantined" => {
                server.switch.set(Mode::Uncertain);
                assert_eq!(server.query("INSERT INTO t (id) VALUES (1)").status, 500);
            }
            "error_read_only_degraded" => {
                server.switch.set(Mode::Degraded);
                assert_eq!(server.query("INSERT INTO t (id) VALUES (1)").status, 200);
            }
            "error_busy" => {
                server.switch.set(Mode::Blocked);
                waiting = fill_queue(&server);
            }
            _ => {}
        }
        let request = &golden["request"];
        let text = |v: &Json| v.as_str().unwrap().to_owned();
        let headers: Vec<(String, String)> =
            request["headers"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), text(v))).collect();
        let headers: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let body = match request.get("body_bytes") {
            Some(n) => vec![b' '; n.as_u64().unwrap() as usize],
            None => match request.get("raw_body") {
                Some(raw) => text(raw).into_bytes(),
                None => request.get("body").map(Json::to_string).unwrap_or_default().into_bytes(),
            },
        };
        let reply = server.request(&text(&request["method"]), &text(&request["path"]), &headers, &body);
        assert_eq!(reply.status, golden["status"].as_u64().unwrap() as u16, "{name}: {}", reply.json());
        let mut actual = reply.json();
        let mut expected = golden["body"].clone();
        if expected.is_null() {
            assert!(reply.body.is_empty(), "{name}");
        } else {
            let id = actual["request_id"].as_str().unwrap();
            assert!(id.len() == 36 && id.as_bytes()[14] == b'4', "{name}: {id}");
            actual["request_id"] = expected["request_id"].clone();
            if let Some(elapsed) = actual["timing"]["server_elapsed_us"].as_str() {
                elapsed.parse::<u64>().unwrap();
                actual["timing"]["server_elapsed_us"] = expected["timing"]["server_elapsed_us"].clone();
            }
            if actual.get("engine_version").is_some() {
                expected["engine_version"] = json!(env!("CARGO_PKG_VERSION"));
            }
            assert_eq!(actual, expected, "{name}");
        }
        for (header, value) in golden["response_headers"].as_object().into_iter().flatten() {
            assert_eq!(reply.headers.get(&header.to_lowercase()), Some(&text(value)), "{name}: {header}");
        }
        for (header, value) in [
            ("cache-control", "no-store"),
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "no-referrer"),
            ("content-security-policy", "default-src 'none'; frame-ancestors 'none'"),
        ] {
            assert_eq!(reply.headers.get(header).map(String::as_str), Some(value), "{name}: {header}");
        }
        server.switch.set(Mode::Normal);
        waiting.into_iter().for_each(|w| assert_eq!(w.join().unwrap().0, 200, "{name}"));
    }
}

/// One running statement and eight waiting ones. The mode must be `Blocked`.
/// Each gives its status and how long the answer took.
fn fill_queue(server: &Running) -> Vec<JoinHandle<(u16, Duration)>> {
    let send = |i: usize| {
        let (port, token) = (server.port, server.token.clone());
        let handle = spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let body = json!({"sql": format!("INSERT INTO t (id) VALUES ({})", 100 + i)}).to_string();
            let started = Instant::now();
            write!(stream, "POST /v1/query HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            (read_reply(&mut stream).unwrap().status, started.elapsed())
        });
        sleep(Duration::from_millis(30));
        handle
    };
    (0..9).map(send).collect()
}

#[test]
fn hostile_requests_are_refused() {
    let server = Running::start(&[T]);
    let port = server.port;
    let health = |headers: &[(&str, &str)]| {
        let r = server.request("GET", "/v1/health", headers, b"");
        (r.status, r.code())
    };
    let is = |(status, code): (u16, String), expected: u16, name: &str, what: &str| {
        assert_eq!((status, code.as_str()), (expected, name), "{what}");
    };
    // Host. The port must match too.
    for host in
        ["evil.com", "127.0.0.1.evil.com", "127.0.0.1", "127.0.0.1:1", "[::1]:8787", "", "0.0.0.0:8787"]
    {
        is(health(&[("Host", host), AUTH]), 403, "HTTP_FORBIDDEN_HOST", host);
    }
    is(health(&[AUTH]), 403, "HTTP_FORBIDDEN_HOST", "no Host");
    is(health(&[HOST, HOST, AUTH]), 403, "HTTP_FORBIDDEN_HOST", "two Hosts");
    assert_eq!(health(&[("Host", &format!("LOCALHOST:{port}")), AUTH]).0, 200);
    let absolute = format!(
        "GET http://evil.com/v1/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\n\r\n",
        server.token
    );
    assert_eq!(server.raw(absolute.as_bytes()).code(), "HTTP_FORBIDDEN_HOST");
    // Origin.
    for origin in
        ["null", "http://127.0.0.1:3101", "https://127.0.0.1:3100", "http://127.0.0.1:3100.evil.com", ""]
    {
        let r = server.request("GET", "/v1/health", &[HOST, AUTH, ("Origin", origin)], b"");
        assert_eq!((r.status, r.code().as_str()), (403, "HTTP_FORBIDDEN_ORIGIN"), "{origin}");
        assert!(!r.headers.contains_key("access-control-allow-origin"), "{origin}");
    }
    let good = ("Origin", "http://localhost:3100");
    is(health(&[HOST, AUTH, good, good]), 403, "HTTP_FORBIDDEN_ORIGIN", "two Origins");
    assert_eq!(health(&[HOST, AUTH, good]).0, 200);
    // Token.
    let short = format!("Bearer {}", &server.token[1..]);
    let long = format!("Bearer {}x", server.token);
    let prefix = format!("Bearer {}", &server.token[..42]);
    let basic = format!("Basic {}", server.token);
    for value in ["", "Bearer", "Bearer ", "Bearer x", &short, &prefix, &long, &basic, &server.token] {
        is(health(&[HOST, ("Authorization", value)]), 401, "HTTP_UNAUTHORIZED", value);
    }
    is(health(&[HOST, AUTH, AUTH]), 401, "HTTP_UNAUTHORIZED", "two tokens");
    assert_eq!(health(&[HOST, ("authorization", "bearer <token>")]).0, 200);
    assert_eq!(server.token.len(), 43);
    // The order of checks: an unauthenticated caller learns nothing about routes.
    for (method, path) in
        [("GET", "/nothing"), ("DELETE", "/v1/query"), ("GET", "/v1/query"), ("OPTIONS", "/v1/query")]
    {
        assert_eq!(server.request(method, path, &[HOST], b"").status, 401, "{method} {path}");
    }
    let preflight = [HOST, good, ("Access-Control-Request-Method", "GET")];
    assert_eq!(server.request("OPTIONS", "/v1/health", &preflight, b"").status, 204);
    assert_eq!(server.request("OPTIONS", "/nothing", &preflight, b"").status, 401);
    assert_eq!(server.request("GET", "/nothing", &[HOST, AUTH], b"").code(), "HTTP_NOT_FOUND");
    assert_eq!(server.request("GET", "/v1/health/", &[HOST, AUTH], b"").code(), "HTTP_NOT_FOUND");
    let wrong = server.request("GET", "/v1/query", &[HOST, AUTH], b"");
    assert_eq!((wrong.code().as_str(), wrong.headers["allow"].as_str()), ("HTTP_METHOD_NOT_ALLOWED", "POST"));
    // Content type and body.
    let post = |kind: &str, body: &[u8]| {
        server.request("POST", "/v1/query", &[HOST, AUTH, ("Content-Type", kind)], body)
    };
    let select = br#"{"sql": "SELECT * FROM t"}"#;
    for kind in ["text/plain", "", "application/json; charset=latin1", "application/x-www-form-urlencoded"] {
        assert_eq!(post(kind, select).code(), "HTTP_UNSUPPORTED_MEDIA_TYPE", "{kind}");
    }
    assert_eq!(post("application/json; charset=utf-8", select).status, 200);
    for body in [
        &b""[..],
        b"[]",
        b"{}",
        b"null",
        br#"{"sql": 1}"#,
        br#"{"sql": "a", "sql": "b"}"#,
        b"\xff",
        br#"{"sql": "a"} x"#,
    ] {
        assert_eq!(
            post("application/json", body).code(),
            "HTTP_BAD_REQUEST",
            "{}",
            String::from_utf8_lossy(body)
        );
    }
    let deep = [vec![b'['; 100_000], vec![b']'; 100_000]].concat();
    assert_eq!(post("application/json", &deep).code(), "HTTP_BAD_REQUEST");
    let old = format!(
        "GET /v1/health HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\n\r\n",
        server.token
    );
    assert_eq!(server.raw(old.as_bytes()).code(), "HTTP_BAD_REQUEST");
    for sql in ["BEGIN", "COMMIT;", "  ROLLBACK"] {
        assert_eq!(server.query(sql).code(), "TXN_NOT_OVER_HTTP");
    }
    assert_eq!(
        server.query("DELETE FROM t WHERE id = 1; DELETE FROM t WHERE id = 2").code(),
        "SYNTAX_MULTIPLE_STATEMENTS"
    );
}

/// Each limit at N and N+1.
#[test]
fn limits() {
    let server = Running::start(&["CREATE TABLE t (id INTEGER PRIMARY KEY, s TEXT)"]);
    let pad = |n: usize| {
        let sql = "SELECT * FROM t";
        server.query(&format!("{sql}{}", " ".repeat(n - sql.len())))
    };
    assert_eq!(pad(262_144).status, 200);
    assert_eq!(pad(262_145).code(), "LIMIT_STATEMENT_TOO_LONG");
    let body = |n: usize| {
        let head = br#"{"sql": "SELECT * FROM t"}"#;
        server.request("POST", "/v1/query", &ALL, &[&head[..], &vec![b' '; n - head.len()]].concat())
    };
    assert_eq!(body(1024 * 1024).status, 200);
    assert_eq!(body(1024 * 1024 + 1).code(), "HTTP_PAYLOAD_TOO_LARGE");
    // 2,000 rows of 2,900 control characters are about 6 MB of data but 35 MB of JSON.
    let text = "\u{1}".repeat(2900);
    for i in 0..2000 {
        assert_eq!(server.query(&format!("INSERT INTO t (id, s) VALUES ({i}, '{text}')")).status, 200);
    }
    let too_large = server.query("SELECT * FROM t");
    assert_eq!((too_large.status, too_large.code().as_str()), (422, "LIMIT_RESPONSE_BYTES"));
    assert_eq!(server.query("SELECT * FROM t LIMIT 1000").status, 200);
}

/// ADR-08: a request that timed out or whose client left before it started never runs.
#[test]
fn cancelled_requests_never_run() {
    let server = Running::start(&[T]);
    server.switch.set(Mode::Blocked);
    let waiting = fill_queue(&server);
    let busy = server.query("INSERT INTO t (id) VALUES (1)");
    assert_eq!((busy.status, busy.headers["retry-after"].as_str()), (429, "1"));
    // Health does not wait for the queue.
    let before = Instant::now();
    assert_eq!(server.request("GET", "/v1/health", &[HOST, AUTH], b"").status, 200);
    assert!(before.elapsed() < Duration::from_secs(1));
    // The engine stays blocked until all eight have given up, however slow this computer is.
    let deadline = Instant::now() + Duration::from_secs(20);
    while waiting.iter().filter(|w| w.is_finished()).count() < 8 && Instant::now() < deadline {
        sleep(Duration::from_millis(20));
    }
    server.switch.set(Mode::Normal);
    let mut replies: Vec<_> = waiting.into_iter().map(|w| w.join().unwrap()).collect();
    replies.sort();
    let statuses: Vec<u16> = replies.iter().map(|(status, _)| *status).collect();
    assert_eq!(
        statuses,
        [200, 429, 429, 429, 429, 429, 429, 429, 429],
        "only the running statement completes"
    );
    assert!(replies[1..].iter().all(|(_, waited)| *waited >= Duration::from_secs(5)), "{replies:?}");
    assert_eq!(server.count("t"), "1");

    // A client that disconnects while waiting.
    server.switch.set(Mode::Blocked);
    let running = spawn({
        let (port, token) = (server.port, server.token.clone());
        move || insert(port, &token, 500, false)
    });
    sleep(Duration::from_millis(100));
    insert(server.port, &server.token, 501, true);
    sleep(Duration::from_millis(200));
    server.switch.set(Mode::Normal);
    running.join().unwrap();
    assert_eq!(server.count("t"), "2");
    let cancelled = |l: &String| l.contains("status=499 code=CANCELLED commit_outcome=not_committed");
    assert_eq!(server.log.lock().unwrap().iter().filter(|l| cancelled(l)).count(), 1);
    // A client that disconnects after the statement started: it completes and is logged.
    server.switch.set(Mode::Blocked);
    insert(server.port, &server.token, 502, true);
    sleep(Duration::from_millis(100));
    server.switch.set(Mode::Normal);
    assert_eq!(server.count("t"), "3");
    let committed =
        server.log.lock().unwrap().iter().filter(|l| l.contains("commit_outcome=committed")).count();
    assert_eq!(committed, 3);
}

fn insert(port: u16, token: &str, id: u32, leave: bool) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = json!({"sql": format!("INSERT INTO t (id) VALUES ({id})")}).to_string();
    write!(stream, "POST /v1/query HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    if leave {
        sleep(Duration::from_millis(100));
        stream.shutdown(Shutdown::Both).unwrap();
    } else {
        assert_eq!(read_reply(&mut stream).unwrap().status, 200);
    }
}

#[test]
fn slow_clients_are_dropped() {
    let server = Running::start(&[T]);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // Headers that never finish.
            let started = Instant::now();
            let mut stream = server.connect();
            stream.write_all(b"GET /v1/health HTTP/1.1\r\nHost: x\r\n").unwrap();
            let reply = read_reply(&mut stream);
            assert!(reply.is_none_or(|r| r.status == 408));
            let waited = started.elapsed().as_secs_f32();
            assert!((4.0..8.0).contains(&waited), "header timeout after {waited} s");
        });
        scope.spawn(|| {
            // A body that never finishes.
            let started = Instant::now();
            let mut stream = server.connect();
            write!(stream, "POST /v1/query HTTP/1.1\r\nHost: localhost:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{{", server.port, server.token).unwrap();
            assert_eq!(read_reply(&mut stream).unwrap().status, 400);
            let waited = started.elapsed().as_secs_f32();
            assert!((9.0..13.0).contains(&waited), "body timeout after {waited} s");
        });
    });
}

/// A client that never reads must not keep its place, and must not keep the server from stopping.
#[test]
fn clients_that_do_not_read_are_dropped() {
    let stall = |server: &Running| {
        let mut stream = server.connect();
        stream.set_write_timeout(Some(Duration::from_secs(1))).unwrap();
        let request = format!("GET /v1/health HTTP/1.1\r\nHost: localhost:{}\r\n\r\n", server.port);
        // Until the server stops reading, because it cannot write.
        while stream.write_all(request.repeat(100).as_bytes()).is_ok() {}
        stream
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let server = Running::start(&[T]);
            let clients: Vec<_> = std::thread::scope(|s| {
                let all: Vec<_> = (0..32).map(|_| s.spawn(|| stall(&server))).collect();
                all.into_iter().map(|c| c.join().unwrap()).collect()
            });
            let started = Instant::now();
            assert_eq!(server.request("GET", "/v1/health", &[HOST, AUTH], b"").status, 200);
            assert!(started.elapsed() < Duration::from_secs(14), "{:?}", started.elapsed());
            drop(clients);
        });
        scope.spawn(|| {
            let server = Running::start(&[T]);
            let client = stall(&server);
            let started = Instant::now();
            drop(server);
            assert!(started.elapsed() < Duration::from_secs(17), "{:?}", started.elapsed());
            drop(client);
        });
    });
}

#[test]
fn failures_during_a_commit_are_reported_as_what_they_are() {
    let health = |s: &Running| s.request("GET", "/v1/health", &[HOST, AUTH], b"").json()["status"].clone();
    // The engine thread dies. Whether the commit is saved is unknown, and nothing runs after it.
    let server = Running::start(&[T]);
    server.switch.set(Mode::Panic);
    let reply = server.query("INSERT INTO t (id) VALUES (1)").json();
    assert_eq!(reply["error"]["code"], "COMMIT_OUTCOME_UNCERTAIN");
    assert_eq!(reply["error"]["commit_outcome"], "uncertain");
    assert_eq!(health(&server), "quarantined");
    let next = server.query("SELECT * FROM t");
    assert_eq!((next.status, next.code().as_str()), (503, "QUARANTINED"));
    // The disk refuses the log before COMMIT is written: certainly not saved.
    let server = Running::start(&[T]);
    server.switch.set(Mode::NoSync);
    let reply = server.query("INSERT INTO t (id) VALUES (1)").json();
    assert_eq!(reply["error"]["code"], "IO_ERROR");
    assert_eq!(reply["error"]["commit_outcome"], "not_committed");
    assert_eq!(health(&server), "quarantined");
}

#[test]
fn connections_are_limited_but_not_blocked_for_long() {
    let server = Running::start(&[T]);
    let idle: Vec<_> = (0..32).map(|_| server.connect()).collect();
    sleep(Duration::from_millis(100));
    let started = Instant::now();
    // The 33rd waits until the header timeout frees a place.
    assert_eq!(server.request("GET", "/v1/health", &[HOST, AUTH], b"").status, 200);
    let waited = started.elapsed().as_secs_f32();
    assert!((3.0..8.0).contains(&waited), "waited {waited} s");
    drop(idle);
}

/// Callers without a token must not keep the connections that the owner needs.
#[test]
fn refused_clients_lose_their_connection() {
    let server = Running::start(&[T]);
    let port = server.port;
    let origin = "Origin: http://127.0.0.1:3100\r\n";
    let refused = [
        (401, format!("GET /v1/health HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n")),
        (403, "GET /v1/health HTTP/1.1\r\nHost: evil.example\r\n\r\n".to_owned()),
        (403, format!("GET /v1/health HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: null\r\n\r\n")),
        (
            204,
            format!(
                "OPTIONS /v1/health HTTP/1.1\r\nHost: localhost:{port}\r\n{origin}Access-Control-Request-Method: GET\r\n\r\n"
            ),
        ),
    ];
    let mut clients: Vec<_> = (0..32).map(|i| (server.connect(), &refused[i % refused.len()])).collect();
    let started = Instant::now();
    for (stream, (status, request)) in &mut clients {
        stream.write_all(request.as_bytes()).unwrap();
        assert_eq!(read_reply(stream).unwrap().status, *status);
        assert_eq!(stream.read(&mut [0; 1]).unwrap(), 0, "{status} must close the connection");
    }
    assert_eq!(server.request("GET", "/v1/health", &[HOST, AUTH], b"").status, 200);
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}

#[test]
fn one_connection_serves_many_requests() {
    let server = Running::start(&[T]);
    let mut stream = server.connect();
    for _ in 0..3 {
        write!(
            stream,
            "GET /v1/schema HTTP/1.1\r\nHost: localhost:{}\r\nAuthorization: Bearer {}\r\n\r\n",
            server.port, server.token
        )
        .unwrap();
        assert_eq!(read_reply(&mut stream).unwrap().status, 200);
    }
}

#[test]
fn health_reports_failures_and_logs_hold_no_secrets() {
    let server = Running::start(&[T]);
    let status = || server.request("GET", "/v1/health", &[HOST, AUTH], b"").json()["status"].clone();
    assert_eq!(status(), "ok");
    server.query("SELECT * FROM t WHERE id = 987654321");
    server.query("INSERT INTO secret_table (secret_column) VALUES ('secret-value')");
    server.request("GET", "/secret-path?token=secret-value", &[HOST, AUTH, ("X-Note", "secret-header")], b"");
    server.switch.set(Mode::Degraded);
    assert_eq!(server.query("INSERT INTO t (id) VALUES (1)").status, 200);
    assert_eq!(status(), "read_only_degraded");
    assert_eq!(server.count("t"), "1");
    let second = Running::start(&[T]);
    second.switch.set(Mode::Uncertain);
    let uncertain = second.query("INSERT INTO t (id) VALUES (1)");
    assert_eq!(uncertain.json()["error"]["commit_outcome"], "uncertain");
    assert_eq!(second.request("GET", "/v1/health", &[HOST, AUTH], b"").json()["status"], "quarantined");
    assert_eq!(second.request("GET", "/v1/schema", &[HOST, AUTH], b"").code(), "QUARANTINED");

    let log = [server.log.lock().unwrap().join("\n"), second.log.lock().unwrap().join("\n")].join("\n");
    assert!(log.contains("commit_outcome=uncertain") && log.contains("commit_outcome=committed"), "{log}");
    for secret in ["secret", "987654321", "SELECT", &server.token, &second.token] {
        assert!(!log.contains(secret), "{log}");
    }
    assert!(log.lines().all(|l| l.starts_with("request_id=")), "{log}");
}

#[tokio::test]
async fn studio_origins_must_be_loopback() {
    for origin in [
        "*",
        "https://evil.example",
        "http://127.0.0.1",
        "http://127.0.0.1:0",
        "http://127.0.0.1:080",
        "http://127.0.0.1:+80",
        "http://127.0.0.1:80/",
        "http://0.0.0.0:80",
    ] {
        assert!(Server::bind(0, vec![origin.into()]).await.is_err(), "{origin}");
    }
    let server = Server::bind(0, vec!["http://localhost:4000".into()]).await.unwrap();
    assert_eq!(server.origins(), ["http://localhost:4000"]);
}
