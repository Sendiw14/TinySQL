//! The `tinysql` command: an interactive shell, a file check and the local API server.

mod shell;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use tinysql_engine::storage::files::leftovers;
use tinysql_engine::{Database, DbError, Health};

const USAGE: &str = "\
TINYSQL: a small SQL database written from scratch, for learning.

Usage:
  tinysql shell [--create] <file.tinydb>   Run SQL. Reads statements from standard input.
  tinysql serve <file.tinydb> [options]    Serve the file to a local Studio over HTTP.
  tinysql doctor <file.tinydb>             Recover the file if needed and check every page.
  tinysql --help | --version

Options for shell, serve and doctor:
  --allow-unsupported-fs   Open files outside APFS (macOS) and ext4 (Linux). Commits may not be durable.

Options for shell:
  --create                 Create the file first. Fails if it exists.

Options for serve:
  --host 127.0.0.1         The only accepted address.
  --port <port>            Default 8787. 0 picks a free port.
  --studio-origin <url>    Browser origin that may connect, for example http://127.0.0.1:3100. Repeatable.
";

/// A message for the user and the exit code.
struct Failure(String, u8);

impl From<DbError> for Failure {
    fn from(e: DbError) -> Self {
        Failure(format!("error[{}]: {}", e.code.as_str(), e.message), 1)
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        // The reader of our output has gone away, for example `head`.
        let quiet = e.kind() == std::io::ErrorKind::BrokenPipe;
        Failure(if quiet { String::new() } else { format!("error: {e}") }, 1)
    }
}

fn usage(message: &str) -> Failure {
    Failure(format!("error: {message}\nRun `tinysql --help` for usage."), 2)
}

#[derive(Default)]
struct Args {
    path: Option<PathBuf>,
    create: bool,
    allow_unsupported_fs: bool,
    port: Option<u16>,
    origins: Vec<String>,
}

impl Args {
    fn parse(command: &str, mut args: impl Iterator<Item = String>) -> Result<Self, Failure> {
        let mut parsed = Args::default();
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| usage(&format!("{arg} needs a value")));
            match (command, arg.as_str()) {
                (_, "--allow-unsupported-fs") => parsed.allow_unsupported_fs = true,
                ("shell", "--create") => parsed.create = true,
                ("serve", "--host") => {
                    if value()? != "127.0.0.1" {
                        return Err(usage("--host accepts only 127.0.0.1"));
                    }
                }
                ("serve", "--port") => {
                    let port =
                        value()?.parse().map_err(|_| usage("--port needs a number from 0 to 65535"))?;
                    parsed.port = Some(port);
                }
                ("serve", "--studio-origin") => parsed.origins.push(value()?),
                (_, flag) if flag.starts_with('-') => {
                    return Err(usage(&format!("unknown option {flag} for {command}")));
                }
                _ if parsed.path.is_none() => parsed.path = Some(arg.into()),
                _ => return Err(usage("only one database file can be given")),
            }
        }
        Ok(parsed)
    }

    fn path(&self) -> Result<&Path, Failure> {
        self.path.as_deref().ok_or_else(|| usage("a database file is required"))
    }

    fn open(&self) -> Result<Database, Failure> {
        let path = self.path()?;
        if self.allow_unsupported_fs {
            eprintln!("warning: filesystem check is off; commits may not survive a crash on this filesystem");
        }
        if self.create {
            return Ok(Database::create(path, self.allow_unsupported_fs)?);
        }
        Database::open(path, self.allow_unsupported_fs).map_err(|e| {
            let missing = e.code == tinysql_engine::ErrorCode::NotFound;
            let Failure(message, code) = e.into();
            let hint = if missing { "\nUse `tinysql shell --create <file>` to create it." } else { "" };
            Failure(message + hint, code)
        })
    }
}

fn doctor(args: &Args) -> Result<(), Failure> {
    let path = args.path()?;
    for file in leftovers(path)? {
        println!("leftover file of an interrupted creation, safe to delete: {}", file.display());
    }
    let db = args.open()?;
    db.check()?;
    println!("ok: {} table(s), every page and index checked", db.schema().tables.len());
    Ok(())
}

/// Completes at the first Ctrl-C.
async fn interrupted() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

fn serve(args: Args) -> Result<(), Failure> {
    let db = args.open()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let server = tinysql_server::Server::bind(args.port.unwrap_or(8787), args.origins).await?;
        // The token goes to standard output and logs go to standard error, so a saved log never holds it.
        println!("TINYSQL API: http://{}", server.address());
        println!("Token:       {}", server.token());
        println!("Studio:      {}/studio/connect", server.origins().join(" or "));
        println!("Paste the token into Studio. It changes at every start. Press Ctrl-C to stop.");
        std::io::stdout().flush()?;
        if db.health() != Health::Ok {
            eprintln!("warning: the database is not writable");
        }
        // A log that cannot be written must not stop the server or hide the result of a commit.
        let write = |line: &str| {
            let _ = writeln!(std::io::stderr(), "{line}");
        };
        let shutdown = async {
            interrupted().await;
            write("stopping: finishing running requests");
        };
        server.run(db, Arc::new(write), shutdown).await?;
        Ok(())
    })
}

fn run() -> Result<ExitCode, Failure> {
    let mut args = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().map_err(|_| usage("arguments must be valid UTF-8")));
    let command = args.next().transpose()?.unwrap_or_default();
    let rest = args.collect::<Result<Vec<_>, _>>()?;
    if matches!(command.as_str(), "--help" | "-h" | "help") || rest.iter().any(|a| a == "--help" || a == "-h")
    {
        print!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    match command.as_str() {
        "--version" | "-V" => println!("tinysql {}", env!("CARGO_PKG_VERSION")),
        "shell" => {
            let db = Args::parse("shell", rest.into_iter())?.open()?;
            let interactive = std::io::stdin().is_terminal();
            return Ok(shell::run(db, interactive)?);
        }
        "doctor" => doctor(&Args::parse("doctor", rest.into_iter())?)?,
        "serve" => serve(Args::parse("serve", rest.into_iter())?)?,
        "" => return Err(Failure(USAGE.to_owned(), 2)),
        other => return Err(usage(&format!("unknown command {other}"))),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    run().unwrap_or_else(|Failure(message, code)| {
        if !message.is_empty() {
            eprintln!("{}", message.trim_end());
        }
        ExitCode::from(code)
    })
}
