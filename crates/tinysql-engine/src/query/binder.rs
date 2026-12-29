//! Resolves names and checks types before anything runs (ADR-02).

use crate::error::{DbError, ErrorCode, Result};
use crate::sql::ast::{ColumnDef, Expr, Ident, Literal, Predicate};
use crate::storage::Locator;
use crate::storage::catalog::{Catalog, Column, MAX_COLUMNS, MAX_TABLES, Table};
use crate::value::{DataType, Value};

/// Columns are positions in the table; literals have the column's type or are NULL.
pub type Filter = Expr<usize, Value>;

pub fn table(catalog: &Catalog, name: &Ident) -> Result<usize> {
    let found = catalog.position(&name.name);
    found.ok_or_else(|| DbError::at(ErrorCode::UnknownTable, name.span, "table does not exist"))
}

pub fn column(table: &Table, name: &Ident) -> Result<usize> {
    let found = table.column(&name.name);
    found.ok_or_else(|| {
        DbError::at(ErrorCode::UnknownColumn, name.span, "column does not exist in this table")
    })
}

/// Messages name types only; they never repeat the literal (ADR-07).
fn typed(column: &Column, literal: Literal) -> Result<Value> {
    match literal.value.data_type() {
        Some(t) if t != column.data_type => {
            let hint = if (column.data_type, t) == (DataType::Real, DataType::Integer) {
                "write the literal with a decimal point".to_owned()
            } else {
                format!("the literal is {}", t.name())
            };
            let message = format!("column {} is {}; {hint}", column.name, column.data_type.name());
            Err(DbError::at(ErrorCode::TypeMismatch, literal.span, message))
        }
        _ => Ok(literal.value),
    }
}

fn stored(column: &Column, literal: Literal) -> Result<Value> {
    if literal.value == Value::Null && column.not_null {
        let message = format!("column {} does not accept NULL", column.name);
        return Err(DbError::at(ErrorCode::NotNull, literal.span, message));
    }
    typed(column, literal)
}

fn column_def(table: &Table, i: usize) -> Result<&Column> {
    table.columns.get(i).ok_or_else(|| DbError::corrupt("column position is out of range"))
}

pub fn filter(table: &Table, predicate: Predicate) -> Result<Filter> {
    let all = |list: Vec<Predicate>| list.into_iter().map(|p| filter(table, p)).collect::<Result<_>>();
    Ok(match predicate {
        Expr::Or(list) => Expr::Or(all(list)?),
        Expr::And(list) => Expr::And(all(list)?),
        Expr::Not(inner) => Expr::Not(Box::new(filter(table, *inner)?)),
        Expr::IsNull { column: c, negated } => Expr::IsNull { column: column(table, &c)?, negated },
        Expr::Cmp { column: c, op, literal } => {
            let column = column(table, &c)?;
            Expr::Cmp { column, op, literal: typed(column_def(table, column)?, literal)? }
        }
    })
}

/// A complete row in table order. The primary key uniqueness check happens at execution.
pub fn insert(table: &Table, columns: &[Ident], values: Vec<Literal>) -> Result<Vec<Value>> {
    let mut positions = Vec::with_capacity(columns.len());
    for name in columns {
        let i = column(table, name)?;
        if positions.contains(&i) {
            return Err(DbError::at(ErrorCode::InsertDuplicateColumn, name.span, "column is listed twice"));
        }
        positions.push(i);
    }
    if values.len() != columns.len() {
        let message = format!("{} columns but {} values", columns.len(), values.len());
        return Err(DbError::new(ErrorCode::InsertColumnCount, message));
    }
    let mut row = vec![Value::Null; table.columns.len()];
    for (i, literal) in positions.iter().zip(values) {
        if let Some(cell) = row.get_mut(*i) {
            *cell = stored(column_def(table, *i)?, literal)?;
        }
    }
    for (i, c) in table.columns.iter().enumerate() {
        if c.not_null && !positions.contains(&i) {
            let message = format!("column {} is required", c.name);
            return Err(DbError::new(ErrorCode::InsertMissingRequired, message));
        }
    }
    Ok(row)
}

pub fn assignments(table: &Table, list: Vec<(Ident, Literal)>) -> Result<Vec<(usize, Value)>> {
    let mut out: Vec<(usize, Value)> = Vec::with_capacity(list.len());
    for (name, literal) in list {
        let i = column(table, &name)?;
        if i == table.pk {
            return Err(DbError::at(ErrorCode::PkUpdate, name.span, "the primary key cannot be updated"));
        }
        if out.iter().any(|(seen, _)| *seen == i) {
            return Err(DbError::at(ErrorCode::UpdateDuplicateColumn, name.span, "column is assigned twice"));
        }
        out.push((i, stored(column_def(table, i)?, literal)?));
    }
    Ok(out)
}

pub fn create_table(catalog: &Catalog, name: &Ident, defs: Vec<ColumnDef>) -> Result<Table> {
    if catalog.position(&name.name).is_some() {
        return Err(DbError::at(ErrorCode::DuplicateTable, name.span, "table already exists"));
    }
    if catalog.tables.len() >= MAX_TABLES {
        return Err(DbError::new(ErrorCode::TooManyTables, "a database holds at most 128 tables"));
    }
    if defs.len() > MAX_COLUMNS {
        return Err(DbError::new(ErrorCode::TooManyColumns, "a table holds at most 64 columns"));
    }
    let mut columns: Vec<Column> = Vec::with_capacity(defs.len());
    let mut pk = None;
    for d in defs {
        if columns.iter().any(|c| c.name == d.name.name) {
            return Err(DbError::at(ErrorCode::DuplicateColumn, d.name.span, "column is defined twice"));
        }
        if d.primary_key {
            if d.data_type != DataType::Integer {
                let message = "the primary key must be INTEGER";
                return Err(DbError::at(ErrorCode::PkNotInteger, d.name.span, message));
            }
            if pk.replace(columns.len()).is_some() {
                let message = "a table has exactly one primary key";
                return Err(DbError::at(ErrorCode::PkRequired, d.name.span, message));
            }
        }
        columns.push(Column {
            name: d.name.name,
            data_type: d.data_type,
            primary_key: d.primary_key,
            not_null: d.not_null || d.primary_key,
        });
    }
    let Some(pk) = pk else {
        return Err(DbError::new(ErrorCode::PkRequired, "a table needs one INTEGER PRIMARY KEY column"));
    };
    let id = catalog.tables.iter().map(|t| t.id).max().unwrap_or(0).checked_add(1);
    Ok(Table {
        id: id.ok_or_else(|| DbError::new(ErrorCode::TooManyTables, "table IDs are exhausted"))?,
        name: name.name.clone(),
        columns,
        pk,
        heap_first: 0,
        heap_last: 0,
        pk_root: 0,
        index: None,
        at: Locator { page: 0, slot: 0 },
    })
}

/// Returns the position of the column to index.
pub fn create_index(catalog: &Catalog, table: &Table, name: &Ident, on: &Ident) -> Result<usize> {
    if catalog.has_index(&name.name) {
        return Err(DbError::at(ErrorCode::DuplicateIndex, name.span, "index name already exists"));
    }
    if table.index.is_some() {
        return Err(DbError::at(
            ErrorCode::DuplicateIndex,
            name.span,
            "table already has its one secondary index",
        ));
    }
    let i = column(table, on)?;
    if i == table.pk {
        return Err(DbError::at(ErrorCode::IndexOnPk, on.span, "the primary key is already indexed"));
    }
    if column_def(table, i)?.data_type != DataType::Integer {
        return Err(DbError::at(ErrorCode::IndexColumnType, on.span, "only INTEGER columns can be indexed"));
    }
    Ok(i)
}
