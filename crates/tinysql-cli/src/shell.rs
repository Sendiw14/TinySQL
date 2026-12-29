//! The SQL shell. Dot commands are handled here and never reach the SQL lexer.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use tinysql_engine::sql::lexer::{Tok, tokenize};
use tinysql_engine::{Database, DbError, ErrorCode, Outcome, TxnState, Value};
use tinysql_server::json::{ApiError, ResultJson};

const HELP: &str = "\
Type one SQL statement and end it with ;  It may span several lines.

  .help               Show this text
  .tables             List tables
  .schema [table]     Show the statements that created the tables
  .mode table|json    Choose the output format. Default: table
  .timer on|off       Show how long the engine took. Default: off
  .quit               Leave. An open transaction is discarded

SQL: CREATE TABLE, CREATE INDEX, INSERT, SELECT, UPDATE, DELETE, EXPLAIN, BEGIN, COMMIT, ROLLBACK
";

/// What the start of the input buffer holds.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Blank,
    Incomplete,
    /// A statement that ends at this byte.
    Ready(usize),
}

fn next_statement(buffer: &[u8]) -> Next {
    let end_of_first = |bytes: &[u8]| {
        let tokens = tokenize(bytes).ok()?;
        tokens.iter().find(|t| t.tok == Tok::Punct(";")).map(|t| t.span.end)
    };
    match tokenize(buffer) {
        Ok(tokens) if tokens.is_empty() => Next::Blank,
        Ok(_) => end_of_first(buffer).map_or(Next::Incomplete, Next::Ready),
        Err(e) => {
            let before = e.span.and_then(|s| buffer.get(..s.start)).and_then(end_of_first);
            let open = matches!(e.code, ErrorCode::UnterminatedString | ErrorCode::UnterminatedComment);
            match before {
                Some(end) => Next::Ready(end),
                None if open => Next::Incomplete,
                // Let the engine report the error.
                None => Next::Ready(buffer.len()),
            }
        }
    }
}

/// Control characters, and the marks that change the order of the text around them.
fn controls_terminal(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Text from the database must not control the terminal.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if controls_terminal(c) { c.escape_default().to_string() } else { c.to_string() })
        .collect()
}

/// The same for JSON, where these characters can only be inside strings.
fn printable_json(json: &str) -> String {
    let escape = |c: char| {
        if controls_terminal(c) { format!("\\u{:04x}", u32::from(c)) } else { c.to_string() }
    };
    json.chars().map(escape).collect()
}

fn cell(value: &Value) -> String {
    match value {
        Value::Text(t) => printable(t),
        other => other.to_string(),
    }
}

fn plural(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

// shortcut: width is counted in characters, so wide glyphs such as CJK misalign; use a width table if that matters.
fn table(header: &[String], rows: &[Vec<String>], right: &[bool]) -> String {
    let width = |i: usize| {
        let cells = rows.iter().filter_map(|r| r.get(i)).chain(header.get(i));
        cells.map(|c| c.chars().count()).max().unwrap_or(0)
    };
    let widths: Vec<usize> = (0..header.len()).map(width).collect();
    let line = |cells: &[String]| {
        let pad = |(i, c): (usize, &String)| {
            let width = widths.get(i).copied().unwrap_or(0);
            if right.get(i) == Some(&true) { format!("{c:>width$}") } else { format!("{c:<width$}") }
        };
        cells.iter().enumerate().map(pad).collect::<Vec<_>>().join(" | ").trim_end().to_owned() + "\n"
    };
    let rule: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    let mut out = line(header) + &rule.join("-+-") + "\n";
    rows.iter().for_each(|r| out.push_str(&line(r)));
    out
}

fn render(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Rows { columns, rows } => {
            let header: Vec<String> = columns.iter().map(|c| c.name.clone()).collect();
            let right: Vec<bool> =
                columns.iter().map(|c| matches!(c.data_type.name(), "INTEGER" | "REAL")).collect();
            let cells: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(cell).collect()).collect();
            format!("{}({})\n", table(&header, &cells, &right), plural(rows.len(), "row"))
        }
        Outcome::Affected(n) => {
            format!("{} changed\n", plural(usize::try_from(*n).unwrap_or(usize::MAX), "row"))
        }
        Outcome::TableCreated(name) => format!("table {name} created\n"),
        Outcome::IndexCreated(name) => format!("index {name} created\n"),
        Outcome::Plan(plan) => plan.text().lines().map(|l| printable(l) + "\n").collect(),
        Outcome::Begun => "transaction started\n".into(),
        Outcome::Committed => "transaction committed\n".into(),
        Outcome::RolledBack => "transaction rolled back\n".into(),
    }
}

/// The error, with the source line and a marker under the exact bytes.
fn render_error(e: &DbError, sql: &[u8]) -> String {
    let mut out = format!("error[{}]: {}\n", e.code.as_str(), e.message);
    let text = std::str::from_utf8(sql).ok();
    if let (Some(span), Some(text)) = (e.span, text) {
        let start = span.start.min(text.len());
        let before = text.get(..start).unwrap_or_default();
        let line_start = before.rfind('\n').map_or(0, |i| i.saturating_add(1));
        let line = text.get(line_start..).unwrap_or_default().lines().next().unwrap_or_default();
        let indent = printable(text.get(line_start..start).unwrap_or_default()).chars().count();
        let marked = text.get(start..span.end).unwrap_or_default().lines().next().unwrap_or_default();
        let marks = printable(marked).chars().count().max(1);
        out.push_str(&format!("  | {}\n  | {}{}\n", printable(line), " ".repeat(indent), "^".repeat(marks)));
    }
    out
}

struct Shell {
    db: Arc<Mutex<Database>>,
    json: bool,
    timer: bool,
}

fn lock(db: &Mutex<Database>) -> MutexGuard<'_, Database> {
    db.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shell {
    /// Returns `false` after an error.
    fn execute(&self, sql: &[u8]) -> io::Result<bool> {
        let mut db = lock(&self.db);
        let started = Instant::now();
        let result = db.execute(sql);
        let elapsed = started.elapsed();
        let mut out = io::stdout().lock();
        let ok = match &result {
            Ok(outcome) if self.json => {
                writeln!(out, "{}", printable_json(&serde_json::to_string(&ResultJson(outcome))?))?;
                true
            }
            Ok(outcome) => {
                out.write_all(render(outcome).as_bytes())?;
                true
            }
            Err(e) if self.json => {
                let error = serde_json::json!({"error": ApiError::from(e.clone()).to_json()});
                eprintln!("{}", printable_json(&error.to_string()));
                false
            }
            Err(e) => {
                eprint!("{}", render_error(e, sql));
                false
            }
        };
        if db.commit_degraded() {
            eprintln!(
                "warning[COMMITTED_CHECKPOINT_DEGRADED]: saved, but the database is read-only until reopened"
            );
        }
        if self.timer {
            writeln!(out, "engine time: {:.3} ms", elapsed.as_secs_f64() * 1000.0)?;
        }
        out.flush()?;
        Ok(ok)
    }

    /// Runs a dot command. Returns `None` to leave the shell, `Some(false)` after an error.
    fn dot(&mut self, line: &str) -> io::Result<Option<bool>> {
        let mut out = io::stdout().lock();
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [".quit" | ".exit"] => return Ok(None),
            [".help"] => out.write_all(HELP.as_bytes())?,
            [".tables"] => {
                for t in &lock(&self.db).schema().tables {
                    writeln!(out, "{}", t.name)?;
                }
            }
            [".schema"] => {
                for t in &lock(&self.db).schema().tables {
                    writeln!(out, "{}", t.to_sql())?;
                }
            }
            [".schema", name] => {
                let db = lock(&self.db);
                match db.schema().position(&name.to_ascii_lowercase()).and_then(|i| db.schema().tables.get(i))
                {
                    Some(t) => writeln!(out, "{}", t.to_sql())?,
                    None => {
                        eprintln!("error: table does not exist; .tables lists all tables");
                        return Ok(Some(false));
                    }
                }
            }
            [".mode", mode @ ("table" | "json")] => self.json = *mode == "json",
            [".timer", state @ ("on" | "off")] => self.timer = *state == "on",
            _ => {
                eprintln!("error: unknown command or wrong arguments; .help lists all commands");
                return Ok(Some(false));
            }
        }
        out.flush()?;
        Ok(Some(true))
    }

    fn prompt(&self, continued: bool) -> io::Result<()> {
        let prompt = match lock(&self.db).state() {
            _ if continued => "    ...> ",
            TxnState::Idle => "tinysql> ",
            TxnState::Active => "tinysql*> ",
            TxnState::Aborted => "tinysql!> ",
        };
        let mut out = io::stdout().lock();
        out.write_all(prompt.as_bytes())?;
        out.flush()
    }
}

/// On Ctrl-C, waits for the running statement and leaves. Nothing of an open transaction is on disk.
fn leave_on_interrupt(db: Arc<Mutex<Database>>) {
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        if runtime.block_on(tokio::signal::ctrl_c()).is_ok() {
            let db = lock(&db);
            let open = db.state() != TxnState::Idle;
            eprintln!("\ninterrupted{}", if open { "; the open transaction was discarded" } else { "" });
            std::process::exit(130);
        }
    });
}

/// Interactive: errors are shown and the shell goes on. Otherwise the first error stops the script with exit code 1.
pub fn run(db: Database, interactive: bool) -> io::Result<ExitCode> {
    let mut shell = Shell { db: Arc::new(Mutex::new(db)), json: false, timer: false };
    leave_on_interrupt(Arc::clone(&shell.db));
    if interactive {
        println!("TINYSQL {}. Type .help for help, .quit to leave.", env!("CARGO_PKG_VERSION"));
    }
    let mut input = io::stdin().lock();
    let mut buffer = Vec::new();
    loop {
        if interactive {
            shell.prompt(!buffer.is_empty())?;
        }
        let from = buffer.len();
        if input.read_until(b'\n', &mut buffer)? == 0 {
            break;
        }
        if from == 0 && buffer.trim_ascii_start().starts_with(b".") {
            let line = String::from_utf8_lossy(&buffer).into_owned();
            buffer.clear();
            match shell.dot(&line)? {
                None => return Ok(ExitCode::SUCCESS),
                Some(false) if !interactive => return Ok(ExitCode::FAILURE),
                Some(_) => continue,
            }
        }
        loop {
            match next_statement(&buffer) {
                Next::Incomplete => break,
                Next::Blank => {
                    buffer.clear();
                    break;
                }
                Next::Ready(end) => {
                    let sql: Vec<u8> = buffer.drain(..end).collect();
                    if !shell.execute(sql.trim_ascii_start())? && !interactive {
                        return Ok(ExitCode::FAILURE);
                    }
                }
            }
        }
    }
    if interactive {
        println!();
    }
    let mut code = ExitCode::SUCCESS;
    if !buffer.trim_ascii().is_empty() {
        eprintln!("error: the last statement has no ; and was not run");
        code = ExitCode::FAILURE;
    }
    if lock(&shell.db).state() != TxnState::Idle {
        eprintln!("warning: input ended inside a transaction; it was discarded");
        code = ExitCode::FAILURE;
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_are_split_by_the_real_lexer() {
        for (input, expected) in [
            ("", Next::Blank),
            (" -- only a comment\n", Next::Blank),
            ("SELECT 1", Next::Incomplete),
            ("SELECT ';", Next::Incomplete),
            ("SELECT /* ; ", Next::Incomplete),
            ("SELECT ';' ; x", Next::Ready(12)),
            ("BEGIN; SELECT 'open", Next::Ready(6)),
            ("BEGIN; SELECT \"q\";", Next::Ready(6)),
            ("SELECT \"q\";", Next::Ready(11)),
            (";", Next::Ready(1)),
        ] {
            assert_eq!(next_statement(input.as_bytes()), expected, "{input}");
        }
    }

    #[test]
    fn output_cannot_control_the_terminal() {
        assert_eq!(printable("a\x1b[2Jé\n\u{9b}"), "a\\u{1b}[2Jé\\n\\u{9b}");
        let text = table(&["id".into(), "s".into()], &[vec!["1".into(), "é".into()]], &[true, false]);
        assert_eq!(text, "id | s\n---+--\n 1 | é\n");
    }

    #[test]
    fn errors_point_at_the_source() {
        let mut db = Database::in_memory().unwrap();
        let sql = "SELECT *\nFROM  é";
        let e = DbError::at(ErrorCode::UnknownTable, tinysql_engine::Span { start: 15, end: 17 }, "no");
        assert_eq!(render_error(&e, sql.as_bytes()), "error[UNKNOWN_TABLE]: no\n  | FROM  é\n  |       ^\n");
        let e = db.execute(b"SELECT").unwrap_err();
        assert!(render_error(&e, b"SELECT").contains("^"));
    }
}
