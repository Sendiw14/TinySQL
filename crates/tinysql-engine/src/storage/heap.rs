//! Chains of slotted pages: heap rows and catalog records.

use super::Locator;
use super::catalog::{Catalog, Index, MAX_TABLES, Table};
use super::page::{Page, PageType};
use super::pager::Pager;
use super::{btree, row};
use crate::error::{DbError, Result};
use crate::value::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Pages of a chain in order. Fails on a wrong page type or a cycle.
pub struct Chain<'a> {
    pager: &'a Pager,
    kind: PageType,
    next: u32,
    budget: u32,
}

pub fn chain(pager: &Pager, kind: PageType, first: u32) -> Chain<'_> {
    Chain { pager, kind, next: first, budget: pager.page_count() }
}

impl Iterator for Chain<'_> {
    type Item = Result<Arc<Page>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == 0 {
            return None;
        }
        let id = std::mem::take(&mut self.next);
        let Some(budget) = self.budget.checked_sub(1) else {
            return Some(Err(DbError::corrupt("page chain contains a cycle")));
        };
        self.budget = budget;
        Some(typed(self.pager, self.kind, id).inspect(|page| self.next = page.link()))
    }
}

fn typed(pager: &Pager, kind: PageType, id: u32) -> Result<Arc<Page>> {
    let page = pager.read(id)?;
    if page.page_type() != Some(kind) {
        return Err(DbError::corrupt(format!("page {id}: unexpected page type")));
    }
    Ok(page)
}

/// Appends to the last page of a chain, growing the chain when it is full. Returns the locator.
fn append(p: &mut Pager, kind: PageType, last: u32, record: &[u8]) -> Result<Locator> {
    typed(p, kind, last)?;
    if let Some(slot) = p.page_mut(last)?.append(record) {
        return Ok(Locator { page: last, slot });
    }
    let page = p.allocate(kind, [0; 8])?;
    p.page_mut(last)?.set_link(page);
    let slot = p.page_mut(page)?.append(record);
    slot.map(|slot| Locator { page, slot })
        .ok_or_else(|| DbError::corrupt("record does not fit an empty page"))
}

fn remove(p: &mut Pager, kind: PageType, at: Locator) -> Result<()> {
    if typed(p, kind, at.page)?.record(at.slot).is_none() {
        return Err(DbError::corrupt("record to delete is missing"));
    }
    p.page_mut(at.page)?.tombstone(at.slot);
    Ok(())
}

pub fn insert_row(p: &mut Pager, table: &mut Table, values: &[Value]) -> Result<Locator> {
    let record = row::encode(&table.columns, values)?;
    let at = append(p, PageType::Heap, table.heap_last, &record)?;
    if at.page != table.heap_last {
        table.heap_last = at.page;
        update_record(p, table)?;
    }
    Ok(at)
}

pub fn delete_row(p: &mut Pager, at: Locator) -> Result<()> {
    remove(p, PageType::Heap, at)
}

/// The live row at `at`. A missing row means the index and heap disagree.
pub fn read_row(p: &Pager, table: &Table, at: Locator) -> Result<Vec<Value>> {
    let page = typed(p, PageType::Heap, at.page)?;
    let record = page.record(at.slot).ok_or_else(|| DbError::corrupt("index points to a missing row"))?;
    row::decode(&table.columns, record)
}

/// Rewrites a catalog record in place after a root or heap change; the length never changes.
pub fn update_record(p: &mut Pager, table: &Table) -> Result<()> {
    let record = table.encode()?;
    if p.page_mut(table.at.page)?.replace(table.at.slot, &record) {
        Ok(())
    } else {
        Err(DbError::corrupt("catalog record changed size"))
    }
}

fn append_record(p: &mut Pager, record: &[u8]) -> Result<Locator> {
    let mut last = 0;
    for page in chain(p, PageType::Catalog, p.catalog_root()) {
        last = page?.id();
    }
    append(p, PageType::Catalog, last, record)
}

/// Creates the heap, primary tree and catalog record of a new table. `table` arrives with zero page IDs.
pub fn create_table(p: &mut Pager, mut table: Table) -> Result<Table> {
    table.encode()?; // size check before any allocation
    table.heap_first = p.allocate(PageType::Heap, [0; 8])?;
    table.heap_last = table.heap_first;
    table.pk_root = btree::create(p)?;
    table.at = append_record(p, &table.encode()?)?;
    Ok(table)
}

/// Publishes `index` by replacing the table's catalog record.
pub fn set_index(p: &mut Pager, table: &mut Table, index: Index) -> Result<()> {
    table.index = Some(index);
    let record = table.encode()?;
    remove(p, PageType::Catalog, table.at)?;
    table.at = append_record(p, &record)?;
    Ok(())
}

/// Reads every table definition and checks uniqueness and page references.
pub fn load_catalog(p: &Pager) -> Result<Catalog> {
    let mut tables: Vec<Arc<Table>> = Vec::new();
    for page in chain(p, PageType::Catalog, p.catalog_root()) {
        let page = page?;
        for slot in 0..page.count() {
            if let Some(record) = page.record(slot) {
                // Checked here, because a damaged chain can repeat a page until memory runs out.
                if tables.len() >= MAX_TABLES {
                    return Err(DbError::corrupt("the catalog has too many tables"));
                }
                tables.push(Arc::new(Table::decode(record, Locator { page: page.id(), slot })?));
            }
        }
    }
    let ids: HashSet<u32> = tables.iter().map(|t| t.id).collect();
    let names: HashSet<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    let indexes: Vec<&Index> = tables.iter().filter_map(|t| t.index.as_ref()).collect();
    let index_names: HashSet<&str> = indexes.iter().map(|i| i.name.as_str()).collect();
    let unique =
        ids.len() == tables.len() && names.len() == tables.len() && index_names.len() == indexes.len();
    if !unique {
        return Err(DbError::corrupt("catalog tables are not unique"));
    }
    for t in &tables {
        for id in [t.heap_first, t.heap_last] {
            typed(p, PageType::Heap, id)?;
        }
        for root in [Some(t.pk_root), t.index.as_ref().map(|i| i.root)].into_iter().flatten() {
            if !matches!(p.read(root)?.page_type(), Some(PageType::Leaf | PageType::Internal)) {
                return Err(DbError::corrupt(format!("page {root}: expected an index node")));
            }
        }
    }
    Ok(Catalog { tables })
}
