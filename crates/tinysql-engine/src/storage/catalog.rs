//! Table definitions and their catalog record encoding (ADR-03).

use super::Locator;
use super::page::MAX_RECORD;
use super::row::Reader;
use crate::error::{DbError, ErrorCode, Result};
use crate::sql::lexer::MAX_IDENT_BYTES;
use crate::value::DataType;
use std::collections::HashSet;
use std::sync::Arc;

pub const MAX_COLUMNS: usize = 64;
pub const MAX_TABLES: usize = 128;
/// Index name length byte, 64-byte name, column ordinal and root page.
const INDEX_RESERVE: usize = 71;

const FLAG_PK: u8 = 1;
const FLAG_NOT_NULL: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub data_type: DataType,
    pub primary_key: bool,
    /// Always true for the primary key.
    pub not_null: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    pub name: String,
    pub column: usize,
    pub root: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub id: u32,
    pub name: String,
    pub columns: Vec<Column>,
    /// Position of the primary key in `columns`.
    pub pk: usize,
    pub heap_first: u32,
    pub heap_last: u32,
    pub pk_root: u32,
    pub index: Option<Index>,
    /// Where this record lives in the catalog.
    pub at: Locator,
}

fn put_name(out: &mut Vec<u8>, name: &str) {
    out.push(u8::try_from(name.len()).unwrap_or(u8::MAX));
    out.extend(name.as_bytes());
}

fn read_name(r: &mut Reader<'_>) -> Result<String> {
    let len = r.u8()?;
    let bytes = r.take(len.into())?;
    let valid = !bytes.is_empty()
        && bytes.len() <= MAX_IDENT_BYTES
        && !bytes[0].is_ascii_digit()
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_');
    if !valid {
        return Err(DbError::corrupt("catalog contains an invalid name"));
    }
    Ok(bytes.iter().map(|b| char::from(*b)).collect())
}

impl Table {
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == name)
    }

    /// The statements that recreate this table and its index.
    pub fn to_sql(&self) -> String {
        let columns: Vec<String> = self
            .columns
            .iter()
            .map(|c| {
                let rule = if c.primary_key {
                    " PRIMARY KEY"
                } else if c.not_null {
                    " NOT NULL"
                } else {
                    ""
                };
                format!("{} {}{rule}", c.name, c.data_type.name())
            })
            .collect();
        let mut sql = format!("CREATE TABLE {} ({});", self.name, columns.join(", "));
        if let Some(index) = &self.index {
            let column = self.columns.get(index.column).map_or("?", |c| &c.name);
            sql.push_str(&format!("\nCREATE INDEX {} ON {} ({column});", index.name, self.name));
        }
        sql
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut out = self.id.to_le_bytes().to_vec();
        put_name(&mut out, &self.name);
        out.extend(u16::try_from(self.columns.len()).unwrap_or(u16::MAX).to_le_bytes());
        for c in &self.columns {
            put_name(&mut out, &c.name);
            out.push(match c.data_type {
                DataType::Integer => 1,
                DataType::Real => 2,
                DataType::Text => 3,
                DataType::Boolean => 4,
            });
            let pk = if c.primary_key { FLAG_PK } else { 0 };
            out.push(pk | if c.not_null { FLAG_NOT_NULL } else { 0 });
        }
        for id in [self.heap_first, self.heap_last, self.pk_root] {
            out.extend(id.to_le_bytes());
        }
        out.push(self.index.is_some().into());
        let mut limit = MAX_RECORD.saturating_sub(INDEX_RESERVE);
        if let Some(index) = &self.index {
            put_name(&mut out, &index.name);
            out.extend(u16::try_from(index.column).unwrap_or(u16::MAX).to_le_bytes());
            out.extend(index.root.to_le_bytes());
            limit = MAX_RECORD;
        }
        if out.len() > limit {
            return Err(DbError::new(
                ErrorCode::RowTooLarge,
                "table definition is too large; use fewer columns or shorter names",
            ));
        }
        Ok(out)
    }

    pub fn decode(record: &[u8], at: Locator) -> Result<Self> {
        let mut r = Reader(record);
        let id = r.u32()?;
        let name = read_name(&mut r)?;
        let count = usize::from(r.u16()?);
        if !(1..=MAX_COLUMNS).contains(&count) {
            return Err(DbError::corrupt("catalog column count is invalid"));
        }
        let mut columns = Vec::with_capacity(count);
        for _ in 0..count {
            let name = read_name(&mut r)?;
            let data_type = match r.u8()? {
                1 => DataType::Integer,
                2 => DataType::Real,
                3 => DataType::Text,
                4 => DataType::Boolean,
                _ => return Err(DbError::corrupt("catalog column type is invalid")),
            };
            let (primary_key, not_null) = match r.u8()? {
                0 => (false, false),
                FLAG_NOT_NULL => (false, true),
                3 => (true, true),
                _ => return Err(DbError::corrupt("catalog column flags are invalid")),
            };
            columns.push(Column { name, data_type, primary_key, not_null });
        }
        let (heap_first, heap_last, pk_root) = (r.u32()?, r.u32()?, r.u32()?);
        let index = match r.u8()? {
            0 => None,
            1 => Some(Index { name: read_name(&mut r)?, column: r.u16()?.into(), root: r.u32()? }),
            _ => return Err(DbError::corrupt("catalog index flag is invalid")),
        };
        r.finish()?;

        let names: HashSet<&str> = columns.iter().map(|c| c.name.as_str()).collect();
        let pks: Vec<usize> = (0..count).filter(|i| columns.get(*i).is_some_and(|c| c.primary_key)).collect();
        let integer = |i: usize| columns.get(i).is_some_and(|c| c.data_type == DataType::Integer);
        let [pk] = pks[..] else { return Err(DbError::corrupt("table must have one primary key")) };
        let index_ok = index.as_ref().is_none_or(|x| x.column != pk && integer(x.column));
        if names.len() != count || !integer(pk) || !index_ok {
            return Err(DbError::corrupt("catalog table definition is invalid"));
        }
        Ok(Table { id, name, columns, pk, heap_first, heap_last, pk_root, index, at })
    }
}

/// All tables. Cloning is cheap, so a transaction keeps the committed version for rollback.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub tables: Vec<Arc<Table>>,
}

impl Catalog {
    pub fn position(&self, name: &str) -> Option<usize> {
        self.tables.iter().position(|t| t.name == name)
    }

    pub fn has_index(&self, name: &str) -> bool {
        self.tables.iter().any(|t| t.index.as_ref().is_some_and(|i| i.name == name))
    }
}
