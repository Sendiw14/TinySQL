//! M1 gate: lexer and parser against the hand-written goldens (ADR-02).
#![allow(clippy::arithmetic_side_effects)]

use serde_json::{Value as Json, json};
use tinysql_engine::sql::ast::Statement;
use tinysql_engine::sql::lexer::{Tok, tokenize};
use tinysql_engine::sql::parser::parse;
use tinysql_engine::{DbError, ErrorCode};

fn fixture(name: &str) -> Vec<Json> {
    let path = format!("{}/tests/fixtures/sql/{name}", env!("CARGO_MANIFEST_DIR"));
    let doc: Json = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    doc["cases"].as_array().unwrap().clone()
}

fn error_json(e: &DbError) -> Json {
    json!({"code": e.code.as_str(), "span": e.span.map(|s| [s.start, s.end])})
}

fn kind(s: &Statement) -> &'static str {
    use tinysql_engine::sql::ast::Projection;
    match s {
        Statement::CreateTable { .. } => "create_table",
        Statement::CreateIndex { .. } => "create_index",
        Statement::Insert { .. } => "insert",
        Statement::Select(s) if s.projection == Projection::Count => "select_count",
        Statement::Select(_) => "select",
        Statement::Update { .. } => "update",
        Statement::Delete { .. } => "delete",
        Statement::Begin => "begin",
        Statement::Commit => "commit",
        Statement::Rollback => "rollback",
        Statement::Explain(_) => "explain",
    }
}

#[test]
fn lexer_goldens() {
    let cases = fixture("lexer.json");
    assert_eq!(cases.len(), 39);
    for c in cases {
        let input = match c["sql"].as_str() {
            Some(s) => s.as_bytes().to_vec(),
            None => {
                let hex = c["sql_hex"].as_str().unwrap();
                hex.split(' ').map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
            }
        };
        match tokenize(&input) {
            Err(e) => assert_eq!(error_json(&e), c["error"], "{}", c["name"]),
            Ok(tokens) => {
                let expected = c["tokens"].as_array().unwrap_or_else(|| panic!("{} should fail", c["name"]));
                assert_eq!(tokens.len(), expected.len(), "{}", c["name"]);
                for (t, want) in tokens.iter().zip(expected) {
                    let got = match &t.tok {
                        Tok::Keyword(k) | Tok::UnsupportedKeyword(k) => json!(["kw", k]),
                        Tok::Ident(n) => json!(["ident", n]),
                        Tok::Integer(v) => json!(["int", v.to_string()]),
                        Tok::Real(v) => json!(["real", want[1], format!("0x{:016X}", v.to_bits())]),
                        Tok::Text(v) => json!(["text", v]),
                        Tok::Punct(p) => json!(["punct", p]),
                    };
                    assert_eq!(&got, want, "{}", c["name"]);
                }
            }
        }
    }
}

#[test]
fn parser_goldens() {
    let cases = fixture("parse_m1.json");
    assert_eq!(cases.len(), 44);
    for c in cases {
        let sql = c["sql"].as_str().unwrap();
        match parse(sql.as_bytes()) {
            Ok(s) => assert_eq!(json!(kind(&s)), c["kind"], "{sql}"),
            Err(e) => assert_eq!(error_json(&e), c["error"], "{sql}"),
        }
    }
}

#[test]
fn generated_limits() {
    for c in fixture("limits_generated.json") {
        let b = &c["build"];
        let part = |k: &str| b[k].as_str().unwrap();
        let sql = part("prefix").to_owned()
            + &part("repeat").repeat(b["times"].as_u64().unwrap() as usize)
            + part("suffix");
        if let Some(n) = c["check_len"].as_u64() {
            assert_eq!(sql.len() as u64, n);
        }
        if let Some(n) = c["expect"]["token_count"].as_u64() {
            assert_eq!(tokenize(sql.as_bytes()).unwrap().len() as u64, n);
        }
        match parse(sql.as_bytes()) {
            Ok(s) => assert_eq!(json!(kind(&s)), c["expect"]["kind"], "{}", c["name"]),
            Err(e) => assert_eq!(error_json(&e), c["expect"]["error"], "{}", c["name"]),
        }
    }
}

#[test]
fn every_reserved_word_is_rejected_as_identifier() {
    let words = "AND ASC BEGIN BOOLEAN BY COMMIT COUNT CREATE DELETE DESC EXPLAIN FALSE FROM INDEX INSERT \
        INTEGER INTO IS KEY LIMIT NOT NULL ON OR ORDER PRIMARY REAL ROLLBACK SELECT SET TABLE TEXT TRUE UPDATE \
        VALUES WHERE";
    for w in words.split_whitespace() {
        let e = parse(format!("CREATE TABLE {w} (id INTEGER PRIMARY KEY)").as_bytes()).unwrap_err();
        assert_eq!(e.code, ErrorCode::ReservedIdent, "{w}");
    }
    for w in "JOIN GROUP HAVING OFFSET DROP ALTER UNION DISTINCT LIKE IN BETWEEN".split_whitespace() {
        let e = parse(format!("CREATE TABLE {w} (id INTEGER PRIMARY KEY)").as_bytes()).unwrap_err();
        assert_eq!(e.code, ErrorCode::UnsupportedKeyword, "{w}");
    }
}

/// `docs/error-codes.md` is the registry: every engine code must be listed with the same category.
#[test]
fn error_codes_match_registry() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/error-codes.md");
    let registry = std::fs::read_to_string(path).unwrap();
    for code in ErrorCode::ALL {
        let row = format!("| {} | {} |", code.category(), code.as_str());
        assert!(registry.contains(&row), "missing: {row}");
    }
}

/// Seeded mutation fuzz: random bytes, random token soup and mutated valid SQL never panic, and spans stay
/// inside the input.
#[test]
fn parser_never_panics_on_malformed_input() {
    let mut seed: u64 = 0x5EED_0001;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let vocabulary = [
        "SELECT", "FROM", "WHERE", "NOT", "(", ")", ",", "*", "=", "<=", "a", "t", "1", "-1", "1.5", "'x'",
        "NULL", "IS", "AND", "OR", "ORDER", "BY", "LIMIT", ";", "COUNT", "INSERT", "INTO", "VALUES",
        "CREATE", "TABLE", "INTEGER", "PRIMARY", "KEY", "'", "/*", "--", "é", "\"", ".", "UPDATE", "SET",
        "EXPLAIN", "JOIN",
    ];
    let valid: Vec<Vec<u8>> =
        fixture("parse_m1.json").iter().map(|c| c["sql"].as_str().unwrap().as_bytes().to_vec()).collect();
    for i in 0..60_000 {
        let input: Vec<u8> = match i % 3 {
            0 => (0..next(40)).map(|_| next(256) as u8).collect(),
            1 => {
                let words: Vec<&str> = (0..next(20)).map(|_| vocabulary[next(vocabulary.len())]).collect();
                words.join(" ").into_bytes()
            }
            _ => {
                let mut v = valid[next(valid.len())].clone();
                for _ in 0..=next(3) {
                    if !v.is_empty() {
                        let at = next(v.len());
                        v[at] = next(256) as u8;
                    }
                }
                v
            }
        };
        if let Err(e) = parse(&input)
            && let Some(s) = e.span
        {
            assert!(s.start <= s.end && s.end <= input.len(), "{input:?} {s:?}");
        }
    }
}
