//! Lossless JSON for results and errors (ADR-07, `docs/api/openapi.yaml`).

use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::{Value as Json, json};
use tinysql_engine::query::plan::Plan;
use tinysql_engine::storage::catalog::Catalog;
use tinysql_engine::{DbError, ErrorCode, Outcome, Span, Value};

/// INTEGER is a decimal string, because JavaScript numbers lose precision above 2^53.
struct Cell<'a>(&'a Value);

impl Serialize for Cell<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Null => s.serialize_unit(),
            Value::Integer(v) => s.collect_str(v),
            Value::Real(v) => s.serialize_f64(*v),
            Value::Text(v) => s.serialize_str(v),
            Value::Boolean(v) => s.serialize_bool(*v),
        }
    }
}

struct Row<'a>(&'a [Value]);

impl Serialize for Row<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(Cell))
    }
}

struct Rows<'a>(&'a [Vec<Value>]);

impl Serialize for Rows<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(|r| Row(r)))
    }
}

/// The `result` object of a successful statement.
pub struct ResultJson<'a>(pub &'a Outcome);

impl Serialize for ResultJson<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let simple = match self.0 {
            // Rows are streamed: a large result must not be built as a JSON tree first.
            Outcome::Rows { columns, rows } => {
                let columns: Vec<Json> =
                    columns.iter().map(|c| column(&c.name, c.data_type.name(), c.nullable)).collect();
                let mut map = s.serialize_map(Some(3))?;
                map.serialize_entry("kind", "rows")?;
                map.serialize_entry("columns", &columns)?;
                map.serialize_entry("rows", &Rows(rows))?;
                return map.end();
            }
            Outcome::Affected(n) => json!({"kind": "affected", "rows": n.to_string()}),
            Outcome::TableCreated(name) => json!({"kind": "ddl", "object": "table", "name": name}),
            Outcome::IndexCreated(name) => json!({"kind": "ddl", "object": "index", "name": name}),
            Outcome::Plan(p) => json!({"kind": "plan", "plan": plan(p), "text": p.text()}),
            // CLI only. HTTP has no transactions.
            Outcome::Begun => json!({"kind": "transaction", "state": "active"}),
            Outcome::Committed => json!({"kind": "transaction", "state": "committed"}),
            Outcome::RolledBack => json!({"kind": "transaction", "state": "rolled_back"}),
        };
        simple.serialize(s)
    }
}

fn column(name: &str, data_type: &str, nullable: bool) -> Json {
    json!({"name": name, "type": data_type, "nullable": nullable})
}

fn plan(p: &Plan) -> Json {
    let (kind, column, conditions) = p.access_parts();
    let mut access = json!({"type": kind});
    let condition =
        |(op, v): &(tinysql_engine::sql::ast::CmpOp, i64)| json!({"op": op.symbol(), "value": v.to_string()});
    if let Some(column) = column {
        access["column"] = json!(column);
        match conditions {
            [one] => {
                access["op"] = json!(one.0.symbol());
                access["value"] = json!(one.1.to_string());
            }
            many => access["bounds"] = many.iter().map(condition).collect(),
        }
    }
    json!({
        "table": p.table.name,
        "access": access,
        "residual": p.residual_text(),
        "sort": p.sort_parts().map(|(column, direction)| json!({"column": column, "direction": direction})),
        "projection": p.projection_names(),
        "limit": p.limit.map(|n| n.to_string()),
    })
}

/// The `tables` array of `/v1/schema`.
pub fn tables(catalog: &Catalog) -> Json {
    let table = |t: &std::sync::Arc<tinysql_engine::storage::catalog::Table>| {
        let name = |i: usize| t.columns.get(i).map(|c| c.name.as_str());
        let columns: Vec<Json> =
            t.columns.iter().map(|c| column(&c.name, c.data_type.name(), !c.not_null)).collect();
        json!({
            "name": t.name,
            "columns": columns,
            "primary_key": name(t.pk),
            "index": t.index.as_ref().map(|i| json!({"name": i.name, "column": name(i.column)})),
        })
    };
    catalog.tables.iter().map(table).collect()
}

/// An error as clients see it, with its HTTP status.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    pub category: &'static str,
    pub code: &'static str,
    pub message: String,
    pub span: Option<Span>,
    pub retry: &'static str,
    pub commit_outcome: &'static str,
}

impl ApiError {
    pub fn http(status: u16, code: &'static str, message: &str) -> Self {
        ApiError {
            status,
            category: "http",
            code,
            message: message.to_owned(),
            span: None,
            retry: "never",
            commit_outcome: "not_applicable",
        }
    }

    pub fn busy() -> Self {
        let error = Self::http(429, "HTTP_BUSY", "server busy; the statement did not run");
        ApiError { retry: "after_wait", commit_outcome: "not_committed", ..error }
    }

    /// The `error` object of the envelope.
    pub fn to_json(&self) -> Json {
        json!({
            "category": self.category,
            "code": self.code,
            "message": self.message,
            "span": self.span.map(|s| json!({"start": s.start, "end": s.end})),
            "retry": self.retry,
            "commit_outcome": self.commit_outcome,
        })
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        use ErrorCode as C;
        let category = e.code.category();
        let status = match (e.code, category) {
            (C::NoSpace, _) => 507,
            (C::ReadOnlyDegraded | C::Quarantined, _) => 503,
            (_, "commit_outcome" | "corrupt" | "io" | "format" | "locked") => 500,
            _ => 422,
        };
        let retry = match (e.code, category) {
            (C::ReadOnlyDegraded | C::Quarantined, _) => "after_restart",
            (C::NoSpace | C::CommitOutcomeUncertain, _) => "never",
            (_, "constraint" | "transaction" | "corrupt" | "io" | "format" | "locked") => "never",
            _ => "safe_after_fix",
        };
        let commit_outcome = match (e.code, category) {
            (C::CommitOutcomeUncertain, _) => "uncertain",
            (C::NoSpace | C::ReadOnlyDegraded | C::RowTooLarge | C::TxnDirtyPages | C::Io, _) => {
                "not_committed"
            }
            (_, "constraint") => "not_committed",
            _ => "not_applicable",
        };
        // The engine talks about closing the database. A client of the server can only restart it.
        let message = match e.code {
            C::CommitOutcomeUncertain => {
                "The write may or may not have been committed. Do not retry. Restart the server and check the data."
            }
            C::Quarantined => "an earlier commit failed; restart the server and check the data",
            C::ReadOnlyDegraded => "writes are refused until the server restarts and recovers",
            C::NoSpace => "database reached its size limit or the disk is full",
            _ => &e.message,
        };
        ApiError {
            status,
            category,
            code: e.code.as_str(),
            message: message.to_owned(),
            span: e.span,
            retry,
            commit_outcome,
        }
    }
}
