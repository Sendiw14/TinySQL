//! M2 gate: execution semantics against the hand-written goldens (ADR-02).
#![allow(clippy::arithmetic_side_effects)]

use serde_json::{Value as Json, json};
use tinysql_engine::{Database, Outcome, Value};

fn cell(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Integer(v) => json!(v.to_string()),
        Value::Real(v) => json!(v),
        Value::Text(v) => json!(v),
        Value::Boolean(v) => json!(v),
    }
}

#[test]
fn semantic_goldens() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sql/semantics_m2.json");
    let doc: Json = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let cases = doc["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for case in cases {
        let mut db = Database::in_memory().unwrap();
        for step in case["steps"].as_array().unwrap() {
            let sql = step["sql"].as_str().unwrap();
            let want = &step["expect"];
            let at = format!("{}: {}", case["name"], sql.get(..120).unwrap_or(sql));
            match db.execute(sql.as_bytes()) {
                Err(e) => assert_eq!(json!(e.code.as_str()), want["error"], "{at}: {e}"),
                Ok(Outcome::Affected(n)) => assert_eq!(json!(n.to_string()), want["affected"], "{at}"),
                Ok(Outcome::Rows { columns, rows }) => {
                    let want = &want["rows"];
                    let columns: Vec<Json> =
                        columns.iter().map(|c| json!([c.name, c.data_type.name()])).collect();
                    assert_eq!(json!(columns), want["columns"], "{at}");
                    let mut got: Vec<Json> =
                        rows.iter().map(|r| Json::Array(r.iter().map(cell).collect())).collect();
                    let mut expected = want["rows"].as_array().unwrap().clone();
                    if want["ordered"] == json!(false) {
                        got.sort_by_key(Json::to_string);
                        expected.sort_by_key(Json::to_string);
                    }
                    assert_eq!(got, expected, "{at}");
                }
                Ok(_) => assert_eq!(want["ok"], json!(true), "{at}"),
            }
        }
    }
}
