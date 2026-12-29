//! TINYSQL engine: the only home of SQL semantics (master prompt, Section 4).

pub mod error;
pub mod sql;
pub mod value;

pub use error::{DbError, ErrorCode, Result, Span};
pub use value::{DataType, Value};
