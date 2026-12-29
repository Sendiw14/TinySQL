//! Runs bound statements against the pager. Callers discard the overlay when anything here fails.

use super::binder::{self, Filter};
use super::plan::{self, Access, Plan};
use crate::error::{DbError, ErrorCode, Result};
use crate::sql::ast::{ColumnDef, Expr, Ident, Literal, Predicate};
use crate::storage::btree::{self, Entry, Tree};
use crate::storage::catalog::{Catalog, Index, Table};
use crate::storage::pager::Pager;
use crate::storage::{Locator, heap, page::PageType, row};
use crate::value::{DataType, Value};
use std::cmp::Ordering;
use std::ops::ControlFlow;
use std::sync::Arc;

pub const MAX_RESULT_ROWS: usize = 10_000;
pub const MAX_ROWS_EXAMINED: u32 = 1_000_000;
pub const MAX_SORT_ROWS: usize = 100_000;
pub const MAX_SORT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnMeta {
    pub name: String,
    pub data_type: DataType,
    pub nullable: bool,
}

pub struct Rows {
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Vec<Value>>,
}

/// Three-valued logic: `None` is UNKNOWN.
fn eval(e: &Filter, row: &[Value]) -> Option<bool> {
    let cell = |i: usize| row.get(i).unwrap_or(&Value::Null);
    match e {
        Expr::Cmp { column, op, literal } => cell(*column).compare(literal).map(|o| op.matches(o)),
        Expr::IsNull { column, negated } => Some((*cell(*column) == Value::Null) != *negated),
        Expr::Not(inner) => eval(inner, row).map(|b| !b),
        Expr::And(list) => fold(list, row, false),
        Expr::Or(list) => fold(list, row, true),
    }
}

/// `decisive` ends the chain; otherwise any UNKNOWN makes the result UNKNOWN.
fn fold(list: &[Filter], row: &[Value], decisive: bool) -> Option<bool> {
    let mut result = Some(!decisive);
    for e in list {
        match eval(e, row) {
            Some(b) if b == decisive => return Some(decisive),
            None => result = None,
            _ => {}
        }
    }
    result
}

/// Calls `visit` for every live row that passes the access path and residual filter.
fn scan(
    p: &Pager,
    table: &Table,
    access: &Access,
    residual: Option<&Filter>,
    mut visit: impl FnMut(Locator, Vec<Value>) -> Result<ControlFlow<()>>,
) -> Result<()> {
    let mut budget = MAX_ROWS_EXAMINED;
    let mut check = |at: Locator, row: Vec<Value>| {
        budget = budget.checked_sub(1).ok_or_else(|| {
            DbError::new(ErrorCode::RowsExamined, "statement examined more than 1000000 rows")
        })?;
        match residual {
            Some(f) if eval(f, &row) != Some(true) => Ok(ControlFlow::Continue(())),
            _ => visit(at, row),
        }
    };
    let (tree, root, key_column, conditions) = match access {
        Access::HeapScan => {
            for page in heap::chain(p, PageType::Heap, table.heap_first) {
                let page = page?;
                for slot in 0..page.count() {
                    let Some(record) = page.record(slot) else { continue };
                    let row = row::decode(&table.columns, record)?;
                    if check(Locator { page: page.id(), slot }, row)?.is_break() {
                        return Ok(());
                    }
                }
            }
            return Ok(());
        }
        Access::Primary(c) => (Tree::Primary, table.pk_root, table.pk, c),
        Access::Secondary(c) => {
            let index = table.index.as_ref().ok_or_else(|| DbError::corrupt("planned index is missing"))?;
            (Tree::Secondary, index.root, index.column, c)
        }
    };
    let Some((low, high)) = Access::bounds(conditions) else { return Ok(()) };
    let (low, high) = match tree {
        Tree::Primary => ((low, 0), (high, 0)),
        Tree::Secondary => ((low, i64::MIN), (high, i64::MAX)),
    };
    for entry in btree::range(p, tree, root, low, high)? {
        let entry = entry?;
        let row = heap::read_row(p, table, entry.at)?;
        let key_matches = row.get(key_column) == Some(&Value::Integer(entry.key.0));
        let pk_matches = tree == Tree::Primary || pk_of(table, &row)? == entry.key.1;
        if !key_matches || !pk_matches {
            return Err(DbError::corrupt("index entry does not match its row"));
        }
        if check(entry.at, row)?.is_break() {
            return Ok(());
        }
    }
    Ok(())
}

fn pk_of(table: &Table, row: &[Value]) -> Result<i64> {
    match row.get(table.pk) {
        Some(Value::Integer(v)) => Ok(*v),
        _ => Err(DbError::corrupt("row has no primary key")),
    }
}

/// The indexed value of a row, or `None` when there is no index or the value is NULL.
fn indexed(table: &Table, row: &[Value]) -> Option<(u32, i64)> {
    let index = table.index.as_ref()?;
    match row.get(index.column) {
        Some(Value::Integer(v)) => Some((index.root, *v)),
        _ => None,
    }
}

fn result_cap() -> DbError {
    DbError::new(ErrorCode::ResultRows, "result exceeds 10000 rows; add WHERE or LIMIT")
}

fn sort_cap() -> DbError {
    DbError::new(ErrorCode::SortInput, "ORDER BY input exceeds 100000 rows or 64 MiB; add WHERE")
}

/// NULLs last in both directions; ties by ascending primary key.
fn sort_order(a: &(Value, i64), b: &(Value, i64), desc: bool) -> Ordering {
    let by_value = match (&a.0, &b.0) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Greater,
        (_, Value::Null) => Ordering::Less,
        (x, y) => {
            let o = x.compare(y).unwrap_or(Ordering::Equal);
            if desc { o.reverse() } else { o }
        }
    };
    by_value.then(a.1.cmp(&b.1))
}

pub fn select(p: &Pager, plan: &Plan) -> Result<Rows> {
    let (table, residual) = (&*plan.table, plan.residual.as_ref());
    let Some(projection) = &plan.projection else {
        let mut count: i64 = 0;
        scan(p, table, &plan.access, residual, |_, _| {
            count = count.saturating_add(1);
            Ok(ControlFlow::Continue(()))
        })?;
        let column = ColumnMeta { name: "count".into(), data_type: DataType::Integer, nullable: false };
        return Ok(Rows { columns: vec![column], rows: vec![vec![Value::Integer(count)]] });
    };
    let columns = projection
        .iter()
        .filter_map(|i| table.columns.get(*i))
        .map(|c| ColumnMeta { name: c.name.clone(), data_type: c.data_type, nullable: !c.not_null })
        .collect();
    let project =
        |row: &[Value]| -> Vec<Value> { projection.iter().filter_map(|i| row.get(*i)).cloned().collect() };
    let limit = plan.limit.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));

    let mut rows = Vec::new();
    if limit == 0 {
        return Ok(Rows { columns, rows });
    }
    let Some((sort_column, desc)) = plan.sort else {
        scan(p, table, &plan.access, residual, |_, row| {
            if rows.len() >= MAX_RESULT_ROWS {
                return Err(result_cap());
            }
            rows.push(project(&row));
            Ok(if rows.len() >= limit { ControlFlow::Break(()) } else { ControlFlow::Continue(()) })
        })?;
        return Ok(Rows { columns, rows });
    };

    let mut input: Vec<((Value, i64), Vec<Value>)> = Vec::new();
    let mut bytes: usize = 0;
    let size = |v: &Value| if let Value::Text(t) = v { t.len().saturating_add(32) } else { 32 };
    scan(p, table, &plan.access, residual, |_, row| {
        let key = (row.get(sort_column).cloned().unwrap_or(Value::Null), pk_of(table, &row)?);
        let projected = project(&row);
        let row_bytes = projected.iter().chain([&key.0]).map(size).fold(64, usize::saturating_add);
        bytes = bytes.saturating_add(row_bytes);
        if input.len() >= MAX_SORT_ROWS || bytes > MAX_SORT_BYTES {
            return Err(sort_cap());
        }
        input.push((key, projected));
        Ok(ControlFlow::Continue(()))
    })?;
    input.sort_unstable_by(|a, b| sort_order(&a.0, &b.0, desc));
    input.truncate(limit);
    if input.len() > MAX_RESULT_ROWS {
        return Err(result_cap());
    }
    Ok(Rows { columns, rows: input.into_iter().map(|(_, row)| row).collect() })
}

/// Puts an index entry and records a moved root in the catalog.
fn put_entry(p: &mut Pager, table: &mut Table, tree: Tree, entry: Entry) -> Result<()> {
    let root = match (tree, &mut table.index) {
        (Tree::Primary, _) => &mut table.pk_root,
        (Tree::Secondary, Some(index)) => &mut index.root,
        (Tree::Secondary, None) => return Err(DbError::corrupt("table has no secondary index")),
    };
    let new_root = btree::put(p, tree, *root, entry)?;
    if new_root != *root {
        *root = new_root;
        heap::update_record(p, table)?;
    }
    Ok(())
}

fn index_row(p: &mut Pager, table: &mut Table, row: &[Value], at: Locator) -> Result<()> {
    let pk = pk_of(table, row)?;
    put_entry(p, table, Tree::Primary, Entry { key: (pk, 0), at, active: true })?;
    if let Some((_, v)) = indexed(table, row) {
        put_entry(p, table, Tree::Secondary, Entry { key: (v, pk), at, active: true })?;
    }
    Ok(())
}

pub fn insert(
    p: &mut Pager,
    catalog: &mut Catalog,
    name: &Ident,
    columns: &[Ident],
    values: Vec<Literal>,
) -> Result<u64> {
    let i = binder::table(catalog, name)?;
    let table = Arc::make_mut(&mut catalog.tables[i]);
    let row = binder::insert(table, columns, values)?;
    let key = (pk_of(table, &row)?, 0);
    if btree::find(p, Tree::Primary, table.pk_root, key)?.is_some_and(|e| e.active) {
        return Err(DbError::new(ErrorCode::PrimaryKey, "a row with this primary key already exists"));
    }
    let at = heap::insert_row(p, table, &row)?;
    index_row(p, table, &row, at)?;
    Ok(1)
}

/// Finds all targets before changing anything, so a statement never sees its own writes.
fn targets(p: &Pager, table: &Table, predicate: Predicate) -> Result<Vec<Locator>> {
    let (access, residual) = plan::access(table, Some(binder::filter(table, predicate)?));
    let mut found = Vec::new();
    scan(p, table, &access, residual.as_ref(), |at, _| {
        found.push(at);
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(found)
}

pub fn update(
    p: &mut Pager,
    catalog: &mut Catalog,
    name: &Ident,
    assignments: Vec<(Ident, Literal)>,
    predicate: Predicate,
) -> Result<u64> {
    let i = binder::table(catalog, name)?;
    let table = Arc::make_mut(&mut catalog.tables[i]);
    let changes = binder::assignments(table, assignments)?;
    let found = targets(p, table, predicate)?;
    for at in &found {
        let old = heap::read_row(p, table, *at)?;
        let mut new = old.clone();
        for (column, value) in &changes {
            if let Some(cell) = new.get_mut(*column) {
                *cell = value.clone();
            }
        }
        let new_at = heap::insert_row(p, table, &new)?;
        heap::delete_row(p, *at)?;
        if let Some((root, v)) = indexed(table, &old)
            && indexed(table, &new).map(|(_, v)| v) != Some(v)
        {
            btree::deactivate(p, Tree::Secondary, root, (v, pk_of(table, &old)?))?;
        }
        index_row(p, table, &new, new_at)?;
    }
    Ok(found.len() as u64)
}

pub fn delete(p: &mut Pager, catalog: &Catalog, name: &Ident, predicate: Predicate) -> Result<u64> {
    let table = &catalog.tables[binder::table(catalog, name)?];
    let found = targets(p, table, predicate)?;
    for at in &found {
        let row = heap::read_row(p, table, *at)?;
        let pk = pk_of(table, &row)?;
        heap::delete_row(p, *at)?;
        btree::deactivate(p, Tree::Primary, table.pk_root, (pk, 0))?;
        if let Some((root, v)) = indexed(table, &row) {
            btree::deactivate(p, Tree::Secondary, root, (v, pk))?;
        }
    }
    Ok(found.len() as u64)
}

pub fn create_table(
    p: &mut Pager,
    catalog: &mut Catalog,
    name: &Ident,
    columns: Vec<ColumnDef>,
) -> Result<()> {
    let table = binder::create_table(catalog, name, columns)?;
    catalog.tables.push(Arc::new(heap::create_table(p, table)?));
    Ok(())
}

pub fn create_index(
    p: &mut Pager,
    catalog: &mut Catalog,
    name: &Ident,
    on: &Ident,
    column: &Ident,
) -> Result<()> {
    let i = binder::table(catalog, on)?;
    let column = binder::create_index(catalog, &catalog.tables[i], name, column)?;
    let table = Arc::make_mut(&mut catalog.tables[i]);
    let mut entries = Vec::new();
    scan(p, table, &Access::HeapScan, None, |at, row| {
        if let Some(Value::Integer(v)) = row.get(column) {
            entries.push(Entry { key: (*v, pk_of(table, &row)?), at, active: true });
        }
        Ok(ControlFlow::Continue(()))
    })?;
    entries.sort_unstable_by_key(|e| e.key);
    let mut root = btree::create(p)?;
    for e in entries {
        root = btree::put(p, Tree::Secondary, root, e)?;
    }
    heap::set_index(p, table, Index { name: name.name.clone(), column, root })
}
