//! The one thread that owns the `Database`, and the bounded queue in front of it (ADR-08).

use crate::json::{ApiError, ResultJson, tables};
use crate::{Log, Reply};
use serde_json::{Value as Json, json};
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tinysql_engine::{Database, DbError, ErrorCode, Health, Outcome};
use tokio::sync::{mpsc, oneshot};

/// Requests waiting behind the one that runs.
const QUEUE: usize = 8;
const QUEUE_WAIT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

pub enum Work {
    Query(String),
    Schema,
}

impl Work {
    fn route(&self) -> &'static str {
        match self {
            Work::Query(_) => "POST /v1/query",
            Work::Schema => "GET /v1/schema",
        }
    }
}

struct Job {
    request_id: String,
    work: Work,
    claim: Arc<AtomicBool>,
    reply: oneshot::Sender<Reply>,
}

/// Takes the right to run or cancel a job. Exactly one side gets it, so a cancelled job never runs.
fn take(claim: &AtomicBool) -> bool {
    !claim.swap(true, Ordering::AcqRel)
}

/// The handler's side. Dropping it cancels, which covers a client that disconnects while waiting.
struct Waiting<'a> {
    claim: Arc<AtomicBool>,
    request_id: &'a str,
    route: &'static str,
    since: Instant,
    log: &'a Log,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if take(&self.claim) {
            // Nobody receives an answer, so only the log can tell that the statement did not run.
            let line =
                crate::log_line(self.request_id, self.route, 499, "CANCELLED", "not_committed", self.since);
            (self.log)(&line);
        }
    }
}

/// Engine health for `/v1/health`, readable without waiting for the queue.
pub struct SharedHealth(AtomicU8);

impl SharedHealth {
    fn set(&self, health: Health) {
        let value = match health {
            Health::Ok => 0,
            Health::ReadOnlyDegraded => 1,
            Health::Quarantined => 2,
        };
        self.0.store(value, Ordering::Release);
    }

    pub fn as_str(&self) -> &'static str {
        match self.0.load(Ordering::Acquire) {
            0 => "ok",
            1 => "read_only_degraded",
            _ => "quarantined",
        }
    }
}

pub struct Queue {
    jobs: mpsc::Sender<Job>,
    log: Log,
    pub health: Arc<SharedHealth>,
}

impl Queue {
    /// Moves `db` to its own thread. The thread ends, and closes the database, when the queue is dropped.
    pub fn start(db: Database, log: Log) -> io::Result<(Queue, JoinHandle<()>)> {
        let (jobs, mut incoming) = mpsc::channel::<Job>(QUEUE);
        let health = Arc::new(SharedHealth(AtomicU8::new(0)));
        health.set(db.health());
        let (shared, worker_log) = (Arc::clone(&health), Arc::clone(&log));
        let run = move || {
            /// A panic in the engine leaves an unknown state, so nothing may run after it.
            struct QuarantineOnPanic(Arc<SharedHealth>);
            impl Drop for QuarantineOnPanic {
                fn drop(&mut self) {
                    if std::thread::panicking() {
                        self.0.set(Health::Quarantined);
                    }
                }
            }
            let guard = QuarantineOnPanic(shared);
            let mut db = db;
            while let Some(job) = incoming.blocking_recv() {
                if !take(&job.claim) {
                    continue;
                }
                let reply = run_job(&mut db, &job.request_id, job.work, &worker_log);
                guard.0.set(db.health());
                // The client may be gone. The statement has run and is logged either way.
                let _ = job.reply.send(reply);
            }
        };
        let thread = std::thread::Builder::new().name("engine".into()).spawn(run)?;
        Ok((Queue { jobs, log, health }, thread))
    }

    /// Runs `work` in turn. Returns a busy error, and never runs it, if the queue is full or the wait too long.
    pub async fn submit(&self, request_id: &str, work: Work) -> Result<Reply, ApiError> {
        let stopped = || ApiError::from(DbError::new(ErrorCode::Quarantined, ""));
        let claim = Arc::new(AtomicBool::new(false));
        let (reply, mut answer) = oneshot::channel();
        let route = work.route();
        let job = Job { request_id: request_id.to_owned(), work, claim: Arc::clone(&claim), reply };
        self.jobs.try_send(job).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => ApiError::busy(),
            mpsc::error::TrySendError::Closed(_) => stopped(),
        })?;
        let waiting = Waiting { claim, request_id, route, since: Instant::now(), log: &self.log };
        let answer = match tokio::time::timeout(QUEUE_WAIT, &mut answer).await {
            Ok(answer) => answer,
            Err(_) if take(&waiting.claim) => return Err(ApiError::busy()),
            Err(_) => answer.await, // Already running. It cannot be cancelled.
        };
        answer.map_err(|_| {
            // The worker panicked. If this job had started, its outcome is unknown.
            if take(&waiting.claim) {
                stopped()
            } else {
                DbError::new(ErrorCode::CommitOutcomeUncertain, "").into()
            }
        })
    }
}

/// Stops serialization once the response is too large.
struct Capped(Vec<u8>);

impl Write for Capped {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_RESPONSE_BYTES {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(serde::Serialize)]
struct Success<'a> {
    api_version: &'static str,
    request_id: &'a str,
    result: ResultJson<'a>,
    timing: Json,
    warnings: Vec<Json>,
}

fn run_job(db: &mut Database, request_id: &str, work: Work, log: &Log) -> Reply {
    let started = Instant::now();
    let route = work.route();
    let result = match work {
        Work::Schema => schema(db, request_id),
        Work::Query(sql) => query(db, request_id, &sql, started),
    };
    let (reply, code, outcome) = match result {
        Ok((body, outcome)) => (Reply { status: 200, body, logged: true, busy: false }, "-", outcome),
        Err(e) => (Reply { logged: true, ..Reply::error(request_id, &e) }, e.code, e.commit_outcome),
    };
    log(&crate::log_line(request_id, route, reply.status, code, outcome, started));
    reply
}

fn schema(db: &Database, request_id: &str) -> Result<(Vec<u8>, &'static str), ApiError> {
    if db.health() == Health::Quarantined {
        return Err(DbError::new(ErrorCode::Quarantined, "").into());
    }
    let body = json!({"api_version": "v1", "request_id": request_id, "tables": tables(db.schema())});
    Ok((body.to_string().into_bytes(), "not_applicable"))
}

fn query(
    db: &mut Database,
    request_id: &str,
    sql: &str,
    started: Instant,
) -> Result<(Vec<u8>, &'static str), ApiError> {
    let outcome = db.execute_autocommit(sql.as_bytes())?;
    let elapsed = started.elapsed().as_micros().to_string();
    let warnings = if db.commit_degraded() {
        vec![json!({
            "code": "COMMITTED_CHECKPOINT_DEGRADED",
            "message": "Committed durably. Checkpoint failed; writes are refused until the server restarts.",
        })]
    } else {
        Vec::new()
    };
    let success = Success {
        api_version: "v1",
        request_id,
        result: ResultJson(&outcome),
        timing: json!({"server_elapsed_us": elapsed, "measured": "engine execute, server clock"}),
        warnings,
    };
    let mut body = Capped(Vec::new());
    // Only a large row set can exceed the cap, so this never hides a committed write.
    serde_json::to_writer(&mut body, &success).map_err(|_| {
        DbError::new(ErrorCode::ResponseBytes, "the response exceeds 32 MiB; add WHERE or LIMIT")
    })?;
    let written =
        matches!(outcome, Outcome::Affected(_) | Outcome::TableCreated(_) | Outcome::IndexCreated(_));
    Ok((body.0, if written { "committed" } else { "not_applicable" }))
}
