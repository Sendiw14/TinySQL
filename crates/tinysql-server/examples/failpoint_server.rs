//! The real server with an in-memory database whose commits can be made to fail. For Studio's browser tests.
//! Reads one mode per line from standard input: normal, uncertain, degraded, full or blocked.

#[path = "../tests/common/mod.rs"]
mod common;

use common::Mode;
use std::io::{BufRead, Write};
use std::sync::Arc;
use tinysql_engine::Database;
use tinysql_server::Server;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (files, switch) = common::files();
    let mut db = Database::from_files(files)?;
    db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY)")?;
    let origins = std::env::args().skip(1).collect();
    let server = Server::bind(0, origins).await?;
    println!("{} {}", server.address().port(), server.token());
    std::io::stdout().flush()?;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            switch.set(match line.as_str() {
                "uncertain" => Mode::Uncertain,
                "degraded" => Mode::Degraded,
                "full" => Mode::Full,
                "blocked" => Mode::Blocked,
                _ => Mode::Normal,
            });
        }
        switch.set(Mode::Normal);
        drop(stop);
    });
    let log = Arc::new(|_: &str| {});
    server.run(db, log, async { drop(stopped.await) }).await?;
    Ok(())
}
