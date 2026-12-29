//! Write-ahead log encoding and scanning (ADR-05). Pure functions over bytes.

use super::crc32c::crc32c;
use super::page::{PAGE_SIZE, Page, Superblock};
use crate::error::{DbError, ErrorCode, Result};

pub const HEADER_SIZE: usize = 64;
/// This version writes at most one transaction, about 4.3 MB.
pub const MAX_WAL: u64 = 64 * 1024 * 1024;

const MAGIC: &[u8; 8] = b"TSQLWAL1";
const VERSION: u16 = 1;
const HEADER_CRC: usize = 60;
const FRAME_HEADER: usize = 16;
const BEGIN: u8 = 1;
const PAGE_IMAGE: u8 = 2;
const COMMIT: u8 = 3;

fn corrupt(message: &str) -> DbError {
    DbError::new(ErrorCode::CorruptWal, message)
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    array(bytes, at).map(u64::from_le_bytes)
}

pub fn header(uuid: &[u8; 16], base_txid: u64, salt: u64) -> Vec<u8> {
    let mut h = MAGIC.to_vec();
    h.extend(VERSION.to_le_bytes());
    h.extend((PAGE_SIZE as u16).to_le_bytes());
    h.extend([0; 4]);
    h.extend(uuid);
    h.extend(base_txid.to_le_bytes());
    h.extend(salt.to_le_bytes());
    h.resize(HEADER_CRC, 0);
    h.extend(crc32c(&[&h]).to_le_bytes());
    h
}

fn frame(kind: u8, txid: u64, payload: &[&[u8]], salt: u64) -> Vec<u8> {
    let len = payload.iter().map(|p| p.len()).fold(0, usize::saturating_add);
    let mut f = vec![kind, 0, 0, 0];
    f.extend(u32::try_from(len).unwrap_or(u32::MAX).to_le_bytes());
    f.extend(txid.to_le_bytes());
    payload.iter().for_each(|p| f.extend(*p));
    f.extend(crc32c(&[&salt.to_le_bytes(), &f]).to_le_bytes());
    f
}

/// Builds the frames of one transaction in order.
pub struct Writer {
    txid: u64,
    salt: u64,
    /// Checksums of the image frames so far.
    crcs: Vec<u8>,
}

impl Writer {
    pub fn new(txid: u64, salt: u64) -> Self {
        Writer { txid, salt, crcs: Vec::new() }
    }

    pub fn begin(&self) -> Vec<u8> {
        frame(BEGIN, self.txid, &[], self.salt)
    }

    pub fn image(&mut self, id: u32, page: &Page) -> Vec<u8> {
        let f = frame(PAGE_IMAGE, self.txid, &[&id.to_le_bytes(), page.bytes()], self.salt);
        self.crcs.extend(f.last_chunk::<4>().into_iter().flatten());
        f
    }

    pub fn commit(&self) -> Vec<u8> {
        let count = u32::try_from(self.crcs.len() / 4).unwrap_or(u32::MAX);
        let rolling = crc32c(&[&self.crcs]);
        frame(COMMIT, self.txid, &[&count.to_le_bytes(), &rolling.to_le_bytes()], self.salt)
    }
}

struct Frame<'a> {
    kind: u8,
    txid: u64,
    payload: &'a [u8],
    crc: [u8; 4],
    end: usize,
}

/// The frame at `at`, if its layout and checksum are valid.
fn parse(wal: &[u8], at: usize, salt: u64) -> Option<Frame<'_>> {
    let bytes = wal.get(at..)?;
    let len = match array::<4>(bytes, 0)? {
        [BEGIN, 0, 0, 0] => 0,
        [PAGE_IMAGE, 0, 0, 0] => PAGE_SIZE.saturating_add(4),
        [COMMIT, 0, 0, 0] => 8,
        _ => return None,
    };
    if usize::try_from(u32_at(bytes, 4)?).ok()? != len {
        return None;
    }
    let (body, rest) = bytes.split_at_checked(FRAME_HEADER.checked_add(len)?)?;
    let crc: [u8; 4] = array(rest, 0)?;
    if crc32c(&[&salt.to_le_bytes(), body]).to_le_bytes() != crc {
        return None;
    }
    let end = at.checked_add(body.len())?.checked_add(4)?;
    Some(Frame { kind: *body.first()?, txid: u64_at(body, 8)?, payload: body.get(FRAME_HEADER..)?, crc, end })
}

pub struct Txn {
    pub txid: u64,
    /// Page 0 is last.
    pub images: Vec<(u32, Page)>,
}

pub struct Scan {
    pub complete: Vec<Txn>,
    /// End of the last complete transaction.
    pub end: usize,
}

/// Reads one transaction. `None` if it is not complete.
fn transaction(wal: &[u8], at: usize, txid: u64, salt: u64) -> Option<(Txn, usize)> {
    let begin = parse(wal, at, salt).filter(|f| f.kind == BEGIN && f.txid == txid)?;
    let (mut at, mut images, mut crcs) = (begin.end, Vec::new(), Vec::new());
    loop {
        let f = parse(wal, at, salt).filter(|f| f.txid == txid)?;
        match f.kind {
            PAGE_IMAGE => {
                let (id, bytes) = f.payload.split_first_chunk::<4>()?;
                let mut page = Page::zeroed();
                page.put(0, bytes);
                images.push((u32::from_le_bytes(*id), page));
                crcs.extend(f.crc);
                at = f.end;
            }
            COMMIT => {
                let count = usize::try_from(u32_at(f.payload, 0)?).ok()?;
                let valid = count == images.len() && u32_at(f.payload, 4)? == crc32c(&[&crcs]);
                return valid.then_some((Txn { txid, images }, f.end));
            }
            _ => return None,
        }
    }
}

fn check_content(txn: &Txn, uuid: &[u8]) -> Result<()> {
    let bad = || corrupt("the WAL contains an invalid transaction");
    let Some(((0, page0), data)) = txn.images.split_last() else { return Err(bad()) };
    let sb = Superblock::decode(page0).map_err(|_| bad())?;
    if sb.last_txid != txn.txid || sb.uuid[..] != *uuid {
        return Err(bad());
    }
    for (id, page) in data {
        let in_range = (1..sb.next_page_id).contains(id);
        if !in_range || page.lsn() != txn.txid || page.validate(*id, txn.txid).is_err() {
            return Err(bad());
        }
    }
    Ok(())
}

/// Decides what recovery must do. `page0` is the raw start of the database file, `superblock` its decoded form
/// or `None` if its checksum fails.
pub fn scan(wal: &[u8], page0: &Page, superblock: Option<&Superblock>) -> Result<Scan> {
    let nothing = Scan { complete: Vec::new(), end: 0 };
    let Some(head) = wal.get(..HEADER_SIZE) else { return Ok(nothing) };
    let crc_ok = u32_at(head, HEADER_CRC) == head.get(..HEADER_CRC).map(|h| crc32c(&[h]));
    if !crc_ok && wal.len() == HEADER_SIZE {
        return Ok(nothing); // Torn header; frames only follow a synced header.
    }
    if !crc_ok || !head.starts_with(MAGIC) {
        return Err(corrupt("the WAL header is damaged"));
    }
    if array(head, 8) != Some(VERSION.to_le_bytes()) {
        return Err(DbError::new(ErrorCode::FormatVersion, "unsupported WAL version"));
    }
    let reserved_is_zero = array(head, 12) == Some([0; 4]) && array(head, 48) == Some([0; 12]);
    if array(head, 10) != Some((PAGE_SIZE as u16).to_le_bytes()) || !reserved_is_zero {
        return Err(corrupt("the WAL header has invalid fields"));
    }
    let uuid = head.get(16..32).unwrap_or_default();
    if uuid != page0.slice(16, 32) {
        return Err(corrupt("the WAL belongs to another database"));
    }
    let base = u64_at(head, 32).unwrap_or_default();
    let salt = u64_at(head, 40).unwrap_or_default();
    if superblock.is_some_and(|s| s.last_txid < base) {
        return Err(corrupt("transactions between the database and its WAL are missing"));
    }

    let mut scan = Scan { complete: Vec::new(), end: HEADER_SIZE };
    let mut txid = base;
    while let Some(next) = txid.checked_add(1) {
        let Some((txn, end)) = transaction(wal, scan.end, next, salt) else { break };
        check_content(&txn, uuid)?;
        scan.complete.push(txn);
        scan.end = end;
        txid = next;
    }
    let is_commit = |at: usize| wal.get(at) == Some(&COMMIT) && parse(wal, at, salt).is_some();
    if (scan.end..wal.len()).any(is_commit) {
        return Err(corrupt("the WAL is damaged in the middle: a commit follows an invalid frame"));
    }
    if !scan.complete.is_empty() && superblock.is_some_and(|s| txid < s.last_txid) {
        return Err(corrupt("the WAL is older than the database"));
    }
    Ok(scan)
}
