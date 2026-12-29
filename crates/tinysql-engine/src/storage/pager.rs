//! Page access, the transaction overlay, commit and recovery (ADR-05).
//!
//! Writers only ever touch the overlay, so dropping it is a complete rollback.

use super::files::{Files, MemoryFiles, Target, random};
use super::page::{MAX_PAGES, PAGE_SIZE, Page, PageType, Superblock};
use super::wal;
use crate::error::{DbError, ErrorCode, Result};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::sync::Arc;

pub const MAX_DIRTY_PAGES: usize = 1024;
/// 16 MiB of committed pages.
const CACHE_PAGES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Ok,
    /// A commit is durable in the WAL but could not be copied to the database file.
    ReadOnlyDegraded,
    /// The WAL state is unknown. Only closing and reopening helps.
    Quarantined,
}

/// Why the WAL part of a commit failed.
enum LogFailure {
    NotCommitted(io::Error),
    /// Not committed, but the file state can no longer be trusted.
    Broken(io::Error),
    Uncertain,
}

pub struct Pager {
    files: Box<dyn Files>,
    superblock: Superblock,
    /// Committed pages. Always safe to drop.
    cache: RefCell<HashMap<u32, Arc<Page>>>,
    /// Committed pages that the database file may not hold (degraded mode).
    pinned: HashMap<u32, Arc<Page>>,
    /// Pages changed by the current transaction, without page 0.
    overlay: BTreeMap<u32, Arc<Page>>,
    /// Page count including pages allocated by the current transaction.
    next_page_id: u32,
    /// This session has created or emptied the WAL and synced that. Frames of a failed transaction may follow.
    wal_ready: bool,
    health: Health,
}

/// Contents of a new database file: superblock and empty catalog page.
pub fn genesis(uuid: [u8; 16]) -> Vec<u8> {
    let superblock = Superblock { catalog_root: 1, uuid, next_page_id: 2, last_txid: 0 };
    let mut catalog = Page::new(PageType::Catalog, 1, [0; 8]);
    catalog.seal(0);
    [superblock.encode().bytes().as_slice(), catalog.bytes()].concat()
}

fn offset(id: u32) -> u64 {
    u64::from(id).saturating_mul(PAGE_SIZE as u64)
}

fn read_page0(files: &dyn Files) -> Result<Page> {
    let mut page = Page::zeroed();
    if files.len(Target::Db)? < PAGE_SIZE as u64 {
        return Err(DbError::corrupt("the database file is too short"));
    }
    files.read_at(Target::Db, 0, page.bytes_mut())?;
    Ok(page)
}

/// Brings the database file to its last committed state. The WAL is retired later, by `finish_recovery`.
fn recover(files: &mut dyn Files) -> Result<Superblock> {
    let page0 = read_page0(files)?;
    let current = Superblock::decode(&page0);
    // A torn write cannot change the magic or version, so this is not our file.
    if let Err(e) = &current
        && e.code == ErrorCode::FormatVersion
    {
        return Err(e.clone());
    }
    let len = files.len(Target::Wal)?;
    if len > wal::MAX_WAL {
        return Err(DbError::new(ErrorCode::CorruptWal, "the WAL is larger than TINYSQL ever writes"));
    }
    let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
    if len > 0 {
        files.read_at(Target::Wal, 0, &mut bytes)?;
    }
    let scan = wal::scan(&bytes, &page0, current.as_ref().ok())?;
    let wrong_length = || DbError::corrupt("the database file has the wrong length");
    if let Some((_, page0)) = scan.complete.last().and_then(|t| t.images.last()) {
        // Checked before anything is written, so that a wrong WAL cannot damage the database.
        let images = scan.complete.iter().flat_map(|t| &t.images);
        let written = images.map(|(id, _)| offset(id.saturating_add(1))).max().unwrap_or(0);
        if files.len(Target::Db)?.max(written) != offset(Superblock::decode(page0)?.next_page_id) {
            return Err(wrong_length());
        }
        // The bytes may exist only in the OS cache after a failed sync. Make them durable before overwriting
        // the database, or a second crash could lose both the old and the new state.
        files.write_at(Target::Wal, 0, bytes.get(..scan.end).unwrap_or_default())?;
        files.sync(Target::Wal)?;
        for (id, page) in scan.complete.iter().flat_map(|t| &t.images) {
            files.write_at(Target::Db, offset(*id), page.bytes())?;
        }
        files.sync(Target::Db)?;
    }
    let superblock = Superblock::decode(&read_page0(files)?)?;
    if files.len(Target::Db)? != offset(superblock.next_page_id) {
        return Err(wrong_length());
    }
    Ok(superblock)
}

impl Pager {
    /// Opens a database and replays its WAL. Call `finish_recovery` once the catalog is validated.
    pub fn open(mut files: Box<dyn Files>) -> Result<Self> {
        let superblock = recover(files.as_mut())?;
        Ok(Pager {
            files,
            next_page_id: superblock.next_page_id,
            superblock,
            cache: RefCell::default(),
            pinned: HashMap::new(),
            overlay: BTreeMap::new(),
            wal_ready: false,
            health: Health::Ok,
        })
    }

    /// Empties the WAL after a validated recovery.
    pub fn finish_recovery(&mut self) -> Result<()> {
        if self.files.len(Target::Wal)? > 0 {
            self.files.set_len(Target::Wal, 0)?;
            self.files.sync(Target::Wal)?;
        }
        Ok(())
    }

    /// A new database held only in memory.
    pub fn in_memory(uuid: [u8; 16]) -> Result<Self> {
        Self::open(Box::new(MemoryFiles::new(genesis(uuid), Vec::new())))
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

    pub fn health(&self) -> Health {
        self.health
    }

    pub fn read(&self, id: u32) -> Result<Arc<Page>> {
        if id == 0 || id >= self.next_page_id {
            return Err(DbError::corrupt(format!("page {id}: reference is out of range")));
        }
        if let Some(page) = self.overlay.get(&id).or_else(|| self.pinned.get(&id)) {
            return Ok(Arc::clone(page));
        }
        let mut cache = self.cache.borrow_mut();
        if let Some(page) = cache.get(&id) {
            return Ok(Arc::clone(page));
        }
        let mut page = Page::zeroed();
        self.files.read_at(Target::Db, offset(id), page.bytes_mut())?;
        page.validate(id, self.superblock.last_txid)?;
        let page = Arc::new(page);
        // shortcut: a full cache is dropped whole; use LRU if scans larger than 16 MiB become a bottleneck.
        if cache.len() >= CACHE_PAGES {
            cache.clear();
        }
        cache.insert(id, Arc::clone(&page));
        Ok(page)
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

    pub fn rollback(&mut self) {
        self.overlay.clear();
        self.next_page_id = self.superblock.next_page_id;
    }

    /// Makes the overlay durable. `Ok` means committed, even if `health` turned degraded.
    /// After an error the caller must `rollback`.
    pub fn commit(&mut self) -> Result<()> {
        if self.overlay.is_empty() {
            return Ok(());
        }
        let txid = self.superblock.last_txid.checked_add(1);
        let txid = txid.ok_or_else(|| DbError::new(ErrorCode::NoSpace, "transaction IDs are exhausted"))?;
        let superblock = Superblock { next_page_id: self.next_page_id, last_txid: txid, ..self.superblock };
        let mut images: Vec<(u32, Arc<Page>)> = std::mem::take(&mut self.overlay).into_iter().collect();
        for (_, page) in &mut images {
            Arc::make_mut(page).seal(txid);
        }
        images.push((0, Arc::new(superblock.encode())));

        self.log(txid, &images).map_err(|failure| match failure {
            LogFailure::NotCommitted(e) => e.into(),
            LogFailure::Broken(e) => {
                self.health = Health::Quarantined;
                e.into()
            }
            LogFailure::Uncertain => {
                self.health = Health::Quarantined;
                let message = "the commit may or may not be saved; close, reopen and check the data";
                DbError::new(ErrorCode::CommitOutcomeUncertain, message)
            }
        })?;

        // Durable from here on.
        self.superblock = superblock;
        if self.checkpoint(&images).is_err() {
            self.health = Health::ReadOnlyDegraded;
            self.pinned = images.into_iter().collect();
        } else {
            let mut cache = self.cache.borrow_mut();
            if cache.len().saturating_add(images.len()) > CACHE_PAGES {
                cache.clear();
            }
            cache.extend(images);
        }
        Ok(())
    }

    /// Writes one transaction to an empty WAL and syncs it.
    fn log(&mut self, txid: u64, images: &[(u32, Arc<Page>)]) -> std::result::Result<(), LogFailure> {
        use LogFailure::{Broken, NotCommitted, Uncertain};
        let files = self.files.as_mut();
        files.create_wal().map_err(NotCommitted)?;
        if !self.wal_ready {
            files.sync_dir().map_err(Broken)?;
        }
        // An empty WAL may still have its old length on the disk if an earlier process died before the sync.
        // A new header next to old frames would look like damage.
        if !self.wal_ready || files.len(Target::Wal).map_err(NotCommitted)? > 0 {
            files.set_len(Target::Wal, 0).map_err(Broken)?;
            files.sync(Target::Wal).map_err(Broken)?;
            self.wal_ready = true;
        }
        let salt = u64::from_le_bytes(random().map_err(NotCommitted)?);
        let mut end = 0u64;
        let mut append = |files: &mut dyn Files, bytes: &[u8]| {
            let at = end;
            end = end.saturating_add(bytes.len() as u64);
            files.write_at(Target::Wal, at, bytes)
        };
        let header = wal::header(&self.superblock.uuid, self.superblock.last_txid, salt);
        append(files, &header).map_err(NotCommitted)?;
        files.sync(Target::Wal).map_err(Broken)?;
        let mut writer = wal::Writer::new(txid, salt);
        append(files, &writer.begin()).map_err(NotCommitted)?;
        for (id, page) in images {
            append(files, &writer.image(*id, page)).map_err(NotCommitted)?;
        }
        // The images must be durable before COMMIT exists: a COMMIT after a lost image looks like corruption.
        files.sync(Target::Wal).map_err(Broken)?;
        append(files, &writer.commit()).map_err(|_| Uncertain)?;
        files.sync(Target::Wal).map_err(|_| Uncertain)
    }

    /// Copies committed pages to the database file, page 0 last, then empties the WAL.
    fn checkpoint(&mut self, images: &[(u32, Arc<Page>)]) -> io::Result<()> {
        for (id, page) in images {
            self.files.write_at(Target::Db, offset(*id), page.bytes())?;
        }
        self.files.sync(Target::Db)?;
        self.files.set_len(Target::Wal, 0)?;
        self.files.sync(Target::Wal)
    }
}
