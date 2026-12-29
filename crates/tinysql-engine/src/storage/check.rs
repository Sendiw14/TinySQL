//! Whole-database integrity check: every page has one owner and every index matches its heap.

use super::btree::{self, Key, Tree};
use super::catalog::{Catalog, Table};
use super::page::PageType;
use super::pager::Pager;
use super::{Locator, heap, row};
use crate::error::{DbError, Result};
use crate::value::Value;
use std::collections::{BTreeMap, HashSet};

type Entries = BTreeMap<Key, Locator>;

pub fn check(p: &Pager, catalog: &Catalog) -> Result<()> {
    let mut owned = HashSet::from([0]);
    let mut own = |id: u32| {
        if owned.insert(id) { Ok(()) } else { Err(DbError::corrupt(format!("page {id}: used twice"))) }
    };
    for page in heap::chain(p, PageType::Catalog, p.catalog_root()) {
        own(page?.id())?;
    }
    for table in &catalog.tables {
        let (primary, secondary) = heap_entries(p, table, &mut own)?;
        check_tree(p, Tree::Primary, table.pk_root, &primary, &mut own)?;
        if let Some(index) = &table.index {
            check_tree(p, Tree::Secondary, index.root, &secondary, &mut own)?;
        }
    }
    match (0..p.page_count()).find(|id| !owned.contains(id)) {
        Some(id) => Err(DbError::corrupt(format!("page {id}: not used by any table"))),
        None => Ok(()),
    }
}

/// The index entries that the live rows of a table require.
fn heap_entries(
    p: &Pager,
    table: &Table,
    own: &mut impl FnMut(u32) -> Result<()>,
) -> Result<(Entries, Entries)> {
    let (mut primary, mut secondary) = (Entries::new(), Entries::new());
    let mut last = 0;
    for page in heap::chain(p, PageType::Heap, table.heap_first) {
        let page = page?;
        last = page.id();
        own(last)?;
        for slot in 0..page.count() {
            let Some(record) = page.record(slot) else { continue };
            let values = row::decode(&table.columns, record)?;
            let at = Locator { page: last, slot };
            let Some(Value::Integer(pk)) = values.get(table.pk) else {
                return Err(DbError::corrupt("row has no primary key"));
            };
            if primary.insert((*pk, 0), at).is_some() {
                return Err(DbError::corrupt("two rows share a primary key"));
            }
            if let Some(Value::Integer(v)) = table.index.as_ref().and_then(|i| values.get(i.column)) {
                secondary.insert((*v, *pk), at);
            }
        }
    }
    if last != table.heap_last {
        return Err(DbError::corrupt("catalog has the wrong last heap page"));
    }
    Ok((primary, secondary))
}

fn check_tree(
    p: &Pager,
    tree: Tree,
    root: u32,
    expected: &Entries,
    own: &mut impl FnMut(u32) -> Result<()>,
) -> Result<()> {
    btree::verify(p, tree, root)?.into_iter().try_for_each(own)?;
    let active = btree::range(p, tree, root, (i64::MIN, i64::MIN), (i64::MAX, i64::MAX))?;
    let active = active.map(|e| e.map(|e| (e.key, e.at))).collect::<Result<Entries>>()?;
    if active == *expected { Ok(()) } else { Err(DbError::corrupt("an index does not match its table")) }
}
