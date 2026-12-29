//! Pages, rows, catalog records, B+ trees and the pager (ADR-03, ADR-04).

pub mod btree;
pub mod catalog;
pub mod check;
pub mod crc32c;
pub mod files;
pub mod heap;
pub mod page;
pub mod pager;
pub mod row;
pub mod wal;

/// Address of a row or catalog record. Slots are never reused, so a locator never changes meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Locator {
    pub page: u32,
    pub slot: u16,
}
