//! Fixed 4096-byte pages: superblock, common header, slotted pages (ADR-03).
//!
//! Getters return zero for out-of-range offsets instead of panicking. `validate` runs on every page read from
//! disk and proves all header-derived offsets are inside the page, so that fallback is never reached.

use super::crc32c::crc32c;
use crate::error::{DbError, ErrorCode, Result};

pub const PAGE_SIZE: usize = 4096;
pub const BODY: usize = 32;
pub const MAX_PAGES: u32 = 262_144;
pub const MAX_RECORD: usize = 3000;
pub const FORMAT_VERSION: u16 = 1;

const MAGIC: &[u8; 8] = b"TINYSQL1";
const SUPERBLOCK_CRC: usize = 44;
const PAGE_CRC: usize = 20;
const SLOT: usize = 4;
const TOMBSTONE: u16 = 0x8000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageType {
    Catalog = 1,
    Heap = 2,
    Internal = 3,
    Leaf = 4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page(Box<[u8; PAGE_SIZE]>);

impl Page {
    pub fn zeroed() -> Self {
        Page(Box::new([0; PAGE_SIZE]))
    }

    pub fn bytes(&self) -> &[u8; PAGE_SIZE] {
        &self.0
    }

    pub fn bytes_mut(&mut self) -> &mut [u8; PAGE_SIZE] {
        &mut self.0
    }

    pub fn slice(&self, from: usize, to: usize) -> &[u8] {
        self.0.get(from..to).unwrap_or_default()
    }

    fn get<const N: usize>(&self, at: usize) -> [u8; N] {
        self.0.get(at..).and_then(|s| s.first_chunk::<N>()).copied().unwrap_or([0; N])
    }

    pub fn put(&mut self, at: usize, bytes: &[u8]) {
        if let Some(target) = self.0.get_mut(at..at.saturating_add(bytes.len())) {
            target.copy_from_slice(bytes);
        }
    }

    pub fn u16_at(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.get(at))
    }

    pub fn u32_at(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.get(at))
    }

    pub fn u64_at(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.get(at))
    }

    fn crc_without(&self, field: usize) -> u32 {
        let end = field.saturating_add(4);
        crc32c(&[self.slice(0, field), &[0; 4], self.slice(end, PAGE_SIZE)])
    }

    /// A new page with an empty body. `extension` is bytes 24..32.
    pub fn new(kind: PageType, id: u32, extension: [u8; 8]) -> Self {
        let mut p = Page::zeroed();
        p.put(0, &[kind as u8]);
        p.put(2, &id.to_le_bytes());
        p.put(24, &extension);
        p.set_bounds(BODY, PAGE_SIZE, 0);
        p
    }

    pub fn page_type(&self) -> Option<PageType> {
        match self.0[0] {
            1 => Some(PageType::Catalog),
            2 => Some(PageType::Heap),
            3 => Some(PageType::Internal),
            4 => Some(PageType::Leaf),
            _ => None,
        }
    }

    pub fn id(&self) -> u32 {
        self.u32_at(2)
    }

    /// Transaction that last wrote this page.
    pub fn lsn(&self) -> u64 {
        self.u64_at(6)
    }

    pub fn free_start(&self) -> usize {
        self.u16_at(14).into()
    }

    pub fn free_end(&self) -> usize {
        self.u16_at(16).into()
    }

    pub fn count(&self) -> u16 {
        self.u16_at(18)
    }

    pub fn set_bounds(&mut self, free_start: usize, free_end: usize, count: usize) {
        for (at, v) in [(14, free_start), (16, free_end), (18, count)] {
            self.put(at, &u16::try_from(v).unwrap_or(u16::MAX).to_le_bytes());
        }
    }

    /// First extension field: next page (slotted), right sibling (leaf) or leftmost child (internal).
    pub fn link(&self) -> u32 {
        self.u32_at(24)
    }

    pub fn set_link(&mut self, id: u32) {
        self.put(24, &id.to_le_bytes());
    }

    /// Internal nodes only. 1 means the children are leaves.
    pub fn level(&self) -> u16 {
        self.u16_at(28)
    }

    /// Stamps the committing transaction and the checksum.
    pub fn seal(&mut self, txid: u64) {
        self.put(6, &txid.to_le_bytes());
        let crc = self.crc_without(PAGE_CRC);
        self.put(PAGE_CRC, &crc.to_le_bytes());
    }

    /// Full structural check of a page read from disk.
    pub fn validate(&self, id: u32, last_txid: u64) -> Result<()> {
        let bad = |what: &str| Err(DbError::corrupt(format!("page {id}: {what}")));
        if self.u32_at(PAGE_CRC) != self.crc_without(PAGE_CRC) {
            return bad("checksum mismatch");
        }
        let Some(kind) = self.page_type() else { return bad("unknown page type") };
        if self.0[1] != 0 {
            return bad("unknown flags");
        }
        if self.id() != id {
            return bad("page ID does not match its position");
        }
        if self.lsn() > last_txid {
            return bad("page is newer than the superblock");
        }
        let (start, end, count) = (self.free_start(), self.free_end(), usize::from(self.count()));
        if !(BODY <= start && start <= end && end <= PAGE_SIZE) {
            return bad("free space bounds are invalid");
        }
        let used = start.saturating_sub(BODY);
        let sized = |size: usize| used == count.saturating_mul(size);
        match kind {
            PageType::Catalog | PageType::Heap => {
                if !sized(SLOT) || self.u32_at(28) != 0 {
                    return bad("slot directory is invalid");
                }
                let mut previous = PAGE_SIZE;
                for slot in 0..self.count() {
                    let (offset, len, _) = self.slot(slot);
                    let record_end = offset.saturating_add(len);
                    if len == 0 || len > MAX_RECORD || offset < end || record_end > previous {
                        return bad("record bounds are invalid");
                    }
                    previous = offset;
                }
            }
            PageType::Leaf => {
                if !(sized(15) || sized(23)) || end != PAGE_SIZE || self.u32_at(28) != 0 {
                    return bad("leaf layout is invalid");
                }
            }
            PageType::Internal => {
                let layout = (sized(12) || sized(20)) && end == PAGE_SIZE;
                if !layout || self.level() == 0 || self.u16_at(30) != 0 {
                    return bad("internal node layout is invalid");
                }
            }
        }
        Ok(())
    }

    /// Offset, length and tombstone flag.
    fn slot(&self, slot: u16) -> (usize, usize, bool) {
        let at = BODY.saturating_add(usize::from(slot).saturating_mul(SLOT));
        let len_flags = self.u16_at(at.saturating_add(2));
        (self.u16_at(at).into(), (len_flags & !TOMBSTONE).into(), len_flags & TOMBSTONE != 0)
    }

    /// Bytes of a live record; `None` for a tombstone or a slot out of range.
    pub fn record(&self, slot: u16) -> Option<&[u8]> {
        if slot >= self.count() {
            return None;
        }
        let (offset, len, dead) = self.slot(slot);
        if dead { None } else { self.0.get(offset..offset.saturating_add(len)) }
    }

    /// Appends a record and returns its slot, or `None` when the page is full.
    pub fn append(&mut self, record: &[u8]) -> Option<u16> {
        let start = self.free_start();
        let new_start = start.checked_add(SLOT)?;
        let new_end = self.free_end().checked_sub(record.len())?;
        if new_start > new_end {
            return None;
        }
        let slot = self.count();
        let (offset, len) = (u16::try_from(new_end).ok()?, u16::try_from(record.len()).ok()?);
        self.put(new_end, record);
        self.put(start, &offset.to_le_bytes());
        self.put(start.saturating_add(2), &len.to_le_bytes());
        self.set_bounds(new_start, new_end, usize::from(slot).saturating_add(1));
        Some(slot)
    }

    pub fn tombstone(&mut self, slot: u16) {
        let at = BODY.saturating_add(usize::from(slot).saturating_mul(SLOT)).saturating_add(2);
        let flags = self.u16_at(at) | TOMBSTONE;
        self.put(at, &flags.to_le_bytes());
    }

    /// Replaces a live record with one of the same length. Returns false if the lengths differ.
    pub fn replace(&mut self, slot: u16, record: &[u8]) -> bool {
        let same = self.record(slot).is_some_and(|r| r.len() == record.len());
        if same {
            let (offset, _, _) = self.slot(slot);
            self.put(offset, record);
        }
        same
    }
}

/// Page 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Superblock {
    pub catalog_root: u32,
    pub uuid: [u8; 16],
    /// Equal to the page count.
    pub next_page_id: u32,
    pub last_txid: u64,
}

impl Superblock {
    pub fn encode(&self) -> Page {
        let mut p = Page::zeroed();
        p.put(0, MAGIC);
        p.put(8, &FORMAT_VERSION.to_le_bytes());
        p.put(10, &(PAGE_SIZE as u16).to_le_bytes());
        p.put(12, &self.catalog_root.to_le_bytes());
        p.put(16, &self.uuid);
        p.put(32, &self.next_page_id.to_le_bytes());
        p.put(36, &self.last_txid.to_le_bytes());
        let crc = p.crc_without(SUPERBLOCK_CRC);
        p.put(SUPERBLOCK_CRC, &crc.to_le_bytes());
        p
    }

    pub fn decode(p: &Page) -> Result<Self> {
        let format = |m: &str| Err(DbError::new(ErrorCode::FormatVersion, m));
        if p.slice(0, 8) != MAGIC {
            return format("not a TINYSQL database file");
        }
        // Before the checksum: another version may keep its checksum elsewhere.
        if p.u16_at(8) != FORMAT_VERSION || usize::from(p.u16_at(10)) != PAGE_SIZE {
            return format("unsupported database format version or page size");
        }
        if p.u32_at(SUPERBLOCK_CRC) != p.crc_without(SUPERBLOCK_CRC) {
            return Err(DbError::corrupt("superblock checksum mismatch"));
        }
        if p.slice(48, PAGE_SIZE).iter().any(|b| *b != 0) {
            return format("the file needs a feature this version does not know");
        }
        let sb = Superblock {
            catalog_root: p.u32_at(12),
            uuid: p.get(16),
            next_page_id: p.u32_at(32),
            last_txid: p.u64_at(36),
        };
        let pages = 2..=MAX_PAGES;
        if !pages.contains(&sb.next_page_id) || !(1..sb.next_page_id).contains(&sb.catalog_root) {
            return Err(DbError::corrupt("superblock references are invalid"));
        }
        Ok(sb)
    }
}
