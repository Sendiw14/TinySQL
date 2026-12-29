//! Authenticated HTTP API on the loopback interface (ADR-07, ADR-08). A thin adapter: all SQL behavior is in
//! `tinysql-engine`.

pub mod json;
mod stream;
mod worker;

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Response, StatusCode, Version, header};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use json::ApiError;
use serde_json::json;
use std::future::Future;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tinysql_engine::Database;
use tinysql_engine::storage::files::{random, uuid_v4};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
use worker::{Queue, Work};

const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_CONNECTIONS: u32 = 32;
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
const BODY_TIMEOUT: Duration = Duration::from_secs(10);
/// Without any progress, because the client does not read.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// For connections that are still open when the server stops. A statement that runs longer still completes.
const STOP_TIMEOUT: Duration = Duration::from_secs(15);

const DEFAULT_ORIGINS: [&str; 2] = ["http://127.0.0.1:3100", "http://localhost:3100"];

/// Receives one log line at a time. Lines never contain the token, SQL, row data or file paths.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

pub(crate) struct Reply {
    status: u16,
    body: Vec<u8>,
    /// The engine thread has written the log line.
    logged: bool,
    busy: bool,
}

impl Reply {
    fn error(request_id: &str, e: &ApiError) -> Self {
        let body = json!({"api_version": "v1", "request_id": request_id, "error": e.to_json()});
        Reply { status: e.status, body: body.to_string().into_bytes(), logged: false, busy: e.status == 429 }
    }
}

pub(crate) fn log_line(
    id: &str,
    route: &str,
    status: u16,
    code: &str,
    outcome: &str,
    since: Instant,
) -> String {
    let elapsed = since.elapsed().as_micros();
    format!(
        "request_id={id} route=\"{route}\" status={status} code={code} commit_outcome={outcome} elapsed_us={elapsed}"
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn new_request_id() -> io::Result<String> {
    let h = hex(&uuid_v4()?);
    let part = |a: usize, b: usize| h.get(a..b).unwrap_or_default();
    Ok([part(0, 8), part(8, 12), part(12, 16), part(16, 20), part(20, 32)].join("-"))
}

/// 32 random bytes as base64url without padding.
fn new_token() -> io::Result<String> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let bytes = random::<32>()?;
    let sextets = |chunk: &[u8]| {
        let at = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let word = at(0) << 16 | at(1) << 8 | at(2);
        let digits =
            [word >> 18, word >> 12, word >> 6, word].map(|v| char::from(ALPHABET[(v & 63) as usize]));
        digits.into_iter().take(chunk.len().saturating_add(1)).collect::<String>()
    };
    Ok(bytes.chunks(3).map(sextets).collect())
}

/// Compares without leaving at the first difference. The length is not secret.
fn same_token(a: &[u8], b: &[u8]) -> bool {
    let difference = a.iter().zip(b).fold(0, |d, (x, y)| std::hint::black_box(d | (x ^ y)));
    a.len() == b.len() && difference == 0
}

fn is_loopback_origin(origin: &str) -> bool {
    let rest = origin.strip_prefix("http://127.0.0.1:").or(origin.strip_prefix("http://localhost:"));
    // Formatting the port again rejects forms such as `+80` and `080`.
    rest.is_some_and(|port| port.parse::<u16>().is_ok_and(|p| p > 0 && p.to_string() == port))
}

pub struct Server {
    listener: TcpListener,
    address: SocketAddr,
    token: String,
    origins: Vec<String>,
}

struct App {
    queue: Queue,
    log: Log,
    hosts: [String; 2],
    origins: Vec<String>,
    token: String,
}

impl Server {
    /// Binds to `127.0.0.1` only. Without `studio_origins`, the default Studio origins are allowed.
    pub async fn bind(port: u16, studio_origins: Vec<String>) -> io::Result<Server> {
        if !studio_origins.iter().all(|o| is_loopback_origin(o)) {
            let message = "a Studio origin must be http://127.0.0.1:<port> or http://localhost:<port>";
            return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
        }
        let origins = if studio_origins.is_empty() {
            DEFAULT_ORIGINS.map(str::to_owned).to_vec()
        } else {
            studio_origins
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let address = listener.local_addr()?;
        Ok(Server { listener, address, token: new_token()?, origins })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The bearer token of this run. Show it to the person who started the server and to nobody else.
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// Serves until `shutdown` completes, then finishes running requests and closes the database.
    pub async fn run(self, db: Database, log: Log, shutdown: impl Future<Output = ()>) -> io::Result<()> {
        let (queue, engine) = Queue::start(db, Arc::clone(&log))?;
        let port = self.address.port();
        let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let app = Arc::new(App { queue, log, hosts, origins: self.origins, token: self.token });
        let router = axum::Router::new().fallback(handle).with_state(app);
        let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS as usize));
        let (stop, stopped) = watch::channel(false);
        let mut shutdown = std::pin::pin!(shutdown);
        loop {
            let next = async {
                let permit = Arc::clone(&connections).acquire_owned().await;
                (permit, self.listener.accept().await)
            };
            let (permit, accepted) = tokio::select! {
                next = next => next,
                () = &mut shutdown => break,
            };
            let Ok((stream, _)) = accepted else {
                // For example out of file descriptors. Do not spin.
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let stream = stream::WriteTimeout::new(stream, WRITE_TIMEOUT);
            let service = TowerToHyperService::new(router.clone());
            let mut stopped = stopped.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let mut http = http1::Builder::new();
                http.timer(TokioTimer::new()).header_read_timeout(HEADER_TIMEOUT);
                let mut connection = std::pin::pin!(http.serve_connection(TokioIo::new(stream), service));
                // Connection errors are the client's: a timeout, a reset or broken HTTP.
                tokio::select! {
                    _ = connection.as_mut() => return,
                    _ = stopped.changed() => connection.as_mut().graceful_shutdown(),
                }
                // Dropping the connection is safe: a waiting statement is cancelled and a running one completes.
                let _ = tokio::time::timeout(STOP_TIMEOUT, connection).await;
            });
        }
        drop(self.listener);
        let _ = stop.send(true);
        // Every connection holds a permit. When all are back, no request is running.
        let _ = connections.acquire_many(MAX_CONNECTIONS).await;
        drop(router);
        let _ = tokio::task::spawn_blocking(move || engine.join()).await;
        Ok(())
    }
}

/// The value of a header that must appear at most once. `Err` if it is repeated or not text.
fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Result<Option<&'a str>, ()> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(());
    }
    first.map(|v| v.to_str().map_err(|_| ())).transpose()
}

fn is_json(headers: &HeaderMap) -> bool {
    let Ok(Some(value)) = single(headers, &header::CONTENT_TYPE) else { return false };
    let mut parts = value.split(';').map(str::trim);
    parts.next().is_some_and(|t| t.eq_ignore_ascii_case("application/json"))
        && parts.all(|p| p.eq_ignore_ascii_case("charset=utf-8"))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryRequest {
    sql: String,
}

enum Answer {
    Preflight,
    Json(Reply),
}

impl App {
    fn allowed_origin(&self, headers: &HeaderMap) -> Result<Option<String>, ApiError> {
        let denied = || ApiError::http(403, "HTTP_FORBIDDEN_ORIGIN", "Origin not allowed");
        match single(headers, &header::ORIGIN) {
            Ok(None) => Ok(None),
            Ok(Some(o)) if self.origins.iter().any(|a| a == o) => Ok(Some(o.to_owned())),
            _ => Err(denied()),
        }
    }

    fn check_host(&self, request: &Request) -> Result<(), ApiError> {
        let denied = || ApiError::http(403, "HTTP_FORBIDDEN_HOST", "Host header not allowed");
        let allowed = |h: &str| self.hosts.iter().any(|a| a.eq_ignore_ascii_case(h));
        let host = single(request.headers(), &header::HOST).ok().flatten().ok_or_else(denied)?;
        // An absolute-form target names a host too.
        let target = request.uri().authority().map(|a| a.as_str());
        if allowed(host) && target.is_none_or(allowed) { Ok(()) } else { Err(denied()) }
    }

    fn check_token(&self, headers: &HeaderMap) -> Result<(), ApiError> {
        let value = single(headers, &header::AUTHORIZATION).ok().flatten();
        let token = value.and_then(|v| v.split_once(' ')).filter(|(s, _)| s.eq_ignore_ascii_case("bearer"));
        if token.is_some_and(|(_, t)| same_token(t.as_bytes(), self.token.as_bytes())) {
            return Ok(());
        }
        Err(ApiError::http(401, "HTTP_UNAUTHORIZED", "missing or invalid bearer token"))
    }

    /// Checks in the order fixed by ADR-08. Nothing after a failed check runs.
    async fn answer(
        &self,
        request_id: &str,
        origin: Option<&str>,
        request: Request,
    ) -> Result<Answer, ApiError> {
        let (path, method) = (request.uri().path().to_owned(), request.method().clone());
        let allowed = match path.as_str() {
            "/v1/health" | "/v1/schema" => Some(Method::GET),
            "/v1/query" => Some(Method::POST),
            _ => None,
        };
        let asks = request.headers().contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
        if method == Method::OPTIONS && origin.is_some() && asks && allowed.is_some() {
            return Ok(Answer::Preflight);
        }
        self.check_token(request.headers())?;
        if request.version() != Version::HTTP_11 {
            return Err(ApiError::http(400, "HTTP_BAD_REQUEST", "only HTTP/1.1 is supported"));
        }
        let allowed = allowed.ok_or_else(|| ApiError::http(404, "HTTP_NOT_FOUND", "unknown route"))?;
        if method != allowed {
            return Err(ApiError::http(405, "HTTP_METHOD_NOT_ALLOWED", "method not allowed on this route"));
        }
        let work = match path.as_str() {
            "/v1/health" => {
                let body = json!({
                    "api_version": "v1",
                    "request_id": request_id,
                    "status": self.queue.health.as_str(),
                    "engine_version": env!("CARGO_PKG_VERSION"),
                    "format_version": tinysql_engine::storage::page::FORMAT_VERSION,
                });
                let body = body.to_string().into_bytes();
                return Ok(Answer::Json(Reply { status: 200, body, logged: false, busy: false }));
            }
            "/v1/schema" => Work::Schema,
            _ => Work::Query(read_sql(request).await?),
        };
        self.queue.submit(request_id, work).await.map(Answer::Json)
    }
}

async fn read_sql(request: Request) -> Result<String, ApiError> {
    if !is_json(request.headers()) {
        let message = "Content-Type must be application/json";
        return Err(ApiError::http(415, "HTTP_UNSUPPORTED_MEDIA_TYPE", message));
    }
    let bad = |message| ApiError::http(400, "HTTP_BAD_REQUEST", message);
    let body = tokio::time::timeout(BODY_TIMEOUT, to_bytes(request.into_body(), MAX_BODY_BYTES)).await;
    let body = body.map_err(|_| bad("the request body did not arrive within 10 s"))?;
    // The only other cause of this error is a broken connection, which cannot receive an answer.
    let body = body.map_err(|_| ApiError::http(413, "HTTP_PAYLOAD_TOO_LARGE", "request body over 1 MiB"))?;
    let request: QueryRequest = serde_json::from_slice(&body).map_err(|e| match e.classify() {
        serde_json::error::Category::Data => {
            bad("the request body must be an object with one string field: sql")
        }
        _ => bad("the request body is not valid JSON"),
    })?;
    Ok(request.sql)
}

async fn handle(State(app): State<Arc<App>>, request: Request) -> Response<Body> {
    let started = Instant::now();
    let Ok(request_id) = new_request_id() else {
        return respond(500, Vec::new(), FIXED_HEADERS.to_vec());
    };
    let route = match (request.method().as_str(), request.uri().path()) {
        ("GET", "/v1/health") => "GET /v1/health",
        ("GET", "/v1/schema") => "GET /v1/schema",
        ("POST", "/v1/query") => "POST /v1/query",
        ("OPTIONS", _) => "OPTIONS",
        _ => "other",
    };
    let allow = if request.uri().path() == "/v1/query" { "POST" } else { "GET" };
    let origin = app.check_host(&request).and_then(|()| app.allowed_origin(request.headers()));
    let (origin, result) = match origin {
        Ok(origin) => {
            let result = app.answer(&request_id, origin.as_deref(), request).await;
            (origin, result)
        }
        Err(e) => (None, Err(e)),
    };

    let mut headers = FIXED_HEADERS.to_vec();
    if let Some(origin) = &origin {
        headers.push((header::ACCESS_CONTROL_ALLOW_ORIGIN, origin));
        headers.push((header::VARY, "Origin"));
        headers.push((header::ACCESS_CONTROL_EXPOSE_HEADERS, "Retry-After"));
    }
    let (code, outcome) = match &result {
        Ok(_) => ("-", "not_applicable"),
        Err(e) => (e.code, e.commit_outcome),
    };
    let reply = match result {
        Ok(Answer::Preflight) => {
            headers.push((header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST"));
            headers.push((header::ACCESS_CONTROL_ALLOW_HEADERS, "Authorization, Content-Type"));
            headers.push((header::ACCESS_CONTROL_MAX_AGE, "600"));
            Reply { status: 204, body: Vec::new(), logged: false, busy: false }
        }
        Ok(Answer::Json(reply)) => reply,
        Err(e) => Reply::error(&request_id, &e),
    };
    // Without a valid token nobody may keep one of the few connections.
    if matches!(reply.status, 204 | 401 | 403) {
        headers.push((header::CONNECTION, "close"));
    }
    match reply.status {
        204 => {}
        401 => headers.push((header::WWW_AUTHENTICATE, "Bearer")),
        405 => headers.push((header::ALLOW, allow)),
        _ if reply.busy => headers.push((header::RETRY_AFTER, "1")),
        _ => {}
    }
    if reply.status != 204 {
        headers.push((header::CONTENT_TYPE, "application/json; charset=utf-8"));
    }
    if !reply.logged {
        (app.log)(&log_line(&request_id, route, reply.status, code, outcome, started));
    }
    respond(reply.status, reply.body, headers)
}

/// On every response, whatever its status.
const FIXED_HEADERS: [(HeaderName, &str); 4] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::CONTENT_SECURITY_POLICY, "default-src 'none'; frame-ancestors 'none'"),
    (header::REFERRER_POLICY, "no-referrer"),
];

fn respond(status: u16, body: Vec<u8>, headers: Vec<(HeaderName, &str)>) -> Response<Body> {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    for (name, value) in headers {
        if let Ok(value) = HeaderValue::from_str(value) {
            response.headers_mut().insert(name, value);
        }
    }
    response
}
