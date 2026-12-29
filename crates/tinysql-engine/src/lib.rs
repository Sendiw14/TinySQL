//! TINYSQL engine: the only home of SQL semantics (master prompt, Section 4).

pub mod db;
pub mod error;
pub mod query;
pub mod sql;
pub mod storage;
pub mod value;

pub use db::{Database, Outcome, TxnState};
pub use error::{DbError, ErrorCode, Result, Span};
pub use storage::pager::Health;
pub use value::{DataType, Value};
