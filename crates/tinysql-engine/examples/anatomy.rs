//! Prints, as JSON, what the engine really does with one query. The public site draws its diagrams from this.
//! Run through `scripts/site-content.sh`.

#![allow(clippy::arithmetic_side_effects)]

use serde_json::{Value as Json, json};
use tinysql_engine::query::plan;
use tinysql_engine::sql::ast::Statement;
use tinysql_engine::sql::lexer::{Tok, tokenize};
use tinysql_engine::sql::parser::parse;
use tinysql_engine::storage::btree::{self, Tree};
use tinysql_engine::storage::files::MemoryFiles;
use tinysql_engine::storage::page::PageType;
use tinysql_engine::storage::pager::Pager;
use tinysql_engine::storage::{heap, wal};
use tinysql_engine::{Database, Outcome, Value};

const SQL: &str = "SELECT name FROM students WHERE id = 7;";
const NAMES: [&str; 24] = [
    "Amara", "Bjorn", "Chidi", "Dalia", "Emeka", "Freya", "Goran", "Hana", "Ivo", "Jomo", "Kaia", "Lior",
    "Mina", "Nuri", "Oona", "Pavel", "Quinn", "Rafa", "Sana", "Tomas", "Uma", "Viggo", "Wren", "Yara",
];

type Error = Box<dyn std::error::Error>;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

/// Runs statements on a new database file and returns its bytes.
fn build(statements: &[String]) -> Result<Vec<u8>, Error> {
    let path = std::env::temp_dir().join(format!("tinysql-anatomy-{}.tinydb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut db = Database::create(&path, true)?;
    for sql in statements {
        db.execute(sql.as_bytes())?;
    }
    drop(db);
    let bytes = std::fs::read(&path)?;
    std::fs::remove_file(&path)?;
    let _ = std::fs::remove_file(path.with_extension("tinydb.wal"));
    Ok(bytes)
}

fn open(bytes: Vec<u8>) -> Result<Pager, Error> {
    let mut pager = Pager::open(Box::new(MemoryFiles::new(bytes, Vec::new())))?;
    pager.finish_recovery()?;
    Ok(pager)
}

/// Every page of the primary key tree of table `t` with `rows` rows.
fn tree(rows: i64) -> Result<Json, Error> {
    let mut sql = vec!["CREATE TABLE t (id INTEGER PRIMARY KEY)".to_owned(), "BEGIN".into()];
    sql.extend((1..=rows).map(|i| format!("INSERT INTO t (id) VALUES ({i})")));
    sql.push("COMMIT".into());
    let pager = open(build(&sql)?)?;
    let catalog = heap::load_catalog(&pager)?;
    let table = catalog.tables.first().ok_or("no table")?;
    btree::verify(&pager, Tree::Primary, table.pk_root)?;
    let root = pager.read(table.pk_root)?;
    let mut leaves = Vec::new();
    let mut leaf = if root.page_type() == Some(PageType::Leaf) { table.pk_root } else { root.link() };
    while leaf != 0 {
        let page = pager.read(leaf)?;
        let last = 32 + (usize::from(page.count()) - 1) * 15;
        leaves.push(json!({"entries": page.count(), "first": page.u64_at(32), "last": page.u64_at(last)}));
        leaf = page.link();
    }
    let separators: Vec<u64> = match root.page_type() {
        Some(PageType::Leaf) => Vec::new(),
        _ => (0..usize::from(root.count())).map(|i| root.u64_at(32 + i * 12)).collect(),
    };
    Ok(json!({"rows": rows, "separators": separators, "leaves": leaves}))
}

fn main() -> Result<(), Error> {
    let mut statements = vec![
        "CREATE TABLE students (id INTEGER PRIMARY KEY, name TEXT NOT NULL, year INTEGER)".to_owned(),
        "CREATE INDEX by_year ON students (year)".into(),
    ];
    let insert = |(i, name): (usize, &&str)| {
        format!("INSERT INTO students (id, name, year) VALUES ({}, '{name}', {})", i + 1, 2024 + i % 4)
    };
    statements.extend(NAMES.iter().enumerate().map(insert));
    let last = statements.len() - 1;
    let before = build(&statements[..last])?;
    let after = build(&statements)?;

    let tokens: Vec<Json> = tokenize(SQL.as_bytes())?
        .iter()
        .map(|t| {
            let kind = match t.tok {
                Tok::Keyword(_) | Tok::UnsupportedKeyword(_) => "keyword",
                Tok::Ident(_) => "name",
                Tok::Integer(_) | Tok::Real(_) => "number",
                Tok::Text(_) => "text",
                Tok::Punct(_) => "symbol",
            };
            json!({"text": &SQL[t.span.start..t.span.end], "kind": kind, "start": t.span.start, "end": t.span.end})
        })
        .collect();

    let pager = open(after.clone())?;
    let catalog = heap::load_catalog(&pager)?;
    let table = catalog.tables.first().ok_or("no table")?;
    let Statement::Select(select) = parse(SQL.as_bytes())? else { return Err("not a SELECT".into()) };
    let plan = plan::select(&catalog, select)?;
    let entry = btree::find(&pager, Tree::Primary, table.pk_root, (7, 0))?.ok_or("row 7 is missing")?;
    let index = pager.read(table.pk_root)?;
    let page = pager.read(entry.at.page)?;
    let record = page.record(entry.at.slot).ok_or("no record")?;
    let slots: Vec<Json> = (0..usize::from(page.count()))
        .map(|i| json!({"offset": page.u16_at(32 + i * 4), "length": page.u16_at(34 + i * 4)}))
        .collect();
    let values = heap::read_row(&pager, table, entry.at)?;
    let name = match values.get(1) {
        Some(Value::Text(name)) => name.clone(),
        _ => return Err("unexpected row".into()),
    };
    let mut db = Database::from_files(Box::new(MemoryFiles::new(after.clone(), Vec::new())))?;
    let Outcome::Rows { rows, .. } = db.execute(SQL.as_bytes())? else { return Err("no rows".into()) };
    if rows != [vec![Value::Text(name.clone())]] {
        return Err("the query and the page disagree".into());
    }

    // One more INSERT: the pages it changed are the pages its commit writes to the log.
    let kind = |id: usize| match after[id * 4096] {
        _ if id == 0 => "superblock",
        1 => "catalog",
        2 => "heap",
        3 | 4 if id == table.pk_root as usize => "primary key index",
        _ => "secondary index",
    };
    // Pages also differ in their commit number, database ID and checksum. The first two belong to a real change.
    let changed: Vec<usize> = (0..after.len() / 4096)
        .filter(|id| {
            *id == 0 || before.get(id * 4096..(id + 1) * 4096) != Some(&after[id * 4096..(id + 1) * 4096])
        })
        .collect();
    let mut writer = wal::Writer::new(1, 1);
    let sizes = json!({
        "header": wal::HEADER_SIZE,
        "begin": writer.begin().len(),
        "image": writer.image(1, &page).len(),
        "commit": writer.commit().len(),
    });
    // The superblock is written last.
    let images: Vec<Json> = changed
        .iter()
        .skip(1)
        .chain(changed.first())
        .map(|id| json!({"page": id, "kind": kind(*id)}))
        .collect();

    let output = json!({
        "sql": SQL,
        "tokens": tokens,
        "plan": plan.text(),
        "table": {"sql": table.to_sql(), "rows": NAMES.len()},
        "index": {"page": table.pk_root, "entries": index.count()},
        "heap": {
            "page": entry.at.page,
            "freeStart": page.free_start(),
            "freeEnd": page.free_end(),
            "slots": slots,
            "slot": entry.at.slot,
        },
        "record": {
            "version": hex(&record[..1]),
            "columns": hex(&record[1..3]),
            "nulls": hex(&record[3..4]),
            "id": hex(&record[4..12]),
            "nameLength": hex(&record[12..14]),
            "name": hex(&record[14..14 + name.len()]),
            "year": hex(&record[14 + name.len()..]),
        },
        "result": name,
        "trees": [tree(270)?, tree(271)?],
        "commit": {"sql": statements[last], "images": images, "bytes": sizes},
    });
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}
