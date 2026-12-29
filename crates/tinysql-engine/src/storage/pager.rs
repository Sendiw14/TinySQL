//! Committed pages plus the overlay of the current transaction (ADR-05).
//!
//! Writers only ever touch the overlay, so dropping it is a complete rollback.

use super::page::{MAX_PAGES, Page, PageType, Superblock};
use crate::error::{DbError, ErrorCode, Result};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub const MAX_DIRTY_PAGES: usize = 1024;

pub struct Pager {
    committed: HashMap<u32, Arc<Page>>,
    superblock: Superblock,
    /// Pages changed by the current transaction, without page 0.
    overlay: BTreeMap<u32, Arc<Page>>,
    /// Page count including pages allocated by the current transaction.
    next_page_id: u32,
}

impl Pager {
    /// A new database held only in memory: superblock plus an empty catalog page.
    pub fn in_memory(uuid: [u8; 16]) -> Self {
        let superblock = Superblock { catalog_root: 1, uuid, next_page_id: 2, last_txid: 0 };
        let mut catalog = Page::new(PageType::Catalog, 1, [0; 8]);
        catalog.seal(0);
        let committed = HashMap::from([(0, Arc::new(superblock.encode())), (1, Arc::new(catalog))]);
        Pager { committed, superblock, overlay: BTreeMap::new(), next_page_id: 2 }
    }

    pub fn page_count(&self) -> u32 {
        self.next_page_id
    }

    pub fn catalog_root(&self) -> u32 {
        self.superblock.catalog_root
    }

    pub fn superblock(&self) -> &Superblock {
        &self.superblock
    }

    pub fn is_dirty(&self) -> bool {
        !self.overlay.is_empty()
    }

    pub fn read(&self, id: u32) -> Result<Arc<Page>> {
        if id == 0 || id >= self.next_page_id {
            return Err(DbError::corrupt(format!("page {id}: reference is out of range")));
        }
        let page = self.overlay.get(&id).or_else(|| self.committed.get(&id));
        page.cloned().ok_or_else(|| DbError::corrupt(format!("page {id}: missing")))
    }

    fn check_dirty_limit(&self) -> Result<()> {
        if self.overlay.len() >= MAX_DIRTY_PAGES {
            let message = "transaction changes more than 1024 pages; split it into smaller ones";
            return Err(DbError::new(ErrorCode::TxnDirtyPages, message));
        }
        Ok(())
    }

    /// The overlay copy of a page, created on first use.
    pub fn page_mut(&mut self, id: u32) -> Result<&mut Page> {
        if !self.overlay.contains_key(&id) {
            let page = self.read(id)?;
            self.check_dirty_limit()?;
            self.overlay.insert(id, page);
        }
        let page = self.overlay.get_mut(&id).map(Arc::make_mut);
        page.ok_or_else(|| DbError::corrupt(format!("page {id}: missing")))
    }

    pub fn allocate(&mut self, kind: PageType, extension: [u8; 8]) -> Result<u32> {
        self.check_dirty_limit()?;
        let id = self.next_page_id;
        if id >= MAX_PAGES {
            return Err(DbError::new(ErrorCode::NoSpace, "the database reached its 1 GiB size limit"));
        }
        self.next_page_id = id.saturating_add(1);
        self.overlay.insert(id, Arc::new(Page::new(kind, id, extension)));
        Ok(id)
    }

    /// Publishes the overlay as the next transaction.
    pub fn commit(&mut self) -> Result<()> {
        if self.overlay.is_empty() {
            return Ok(());
        }
        let txid = self.superblock.last_txid.checked_add(1);
        let txid = txid.ok_or_else(|| DbError::new(ErrorCode::NoSpace, "transaction IDs are exhausted"))?;
        self.superblock.last_txid = txid;
        self.superblock.next_page_id = self.next_page_id;
        for (id, mut page) in std::mem::take(&mut self.overlay) {
            Arc::make_mut(&mut page).seal(txid);
            self.committed.insert(id, page);
        }
        self.committed.insert(0, Arc::new(self.superblock.encode()));
        Ok(())
    }

    pub fn rollback(&mut self) {
        self.overlay.clear();
        self.next_page_id = self.superblock.next_page_id;
    }
}
