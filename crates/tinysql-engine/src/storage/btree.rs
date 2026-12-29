//! B+ trees with fixed-size integer keys (ADR-04).
//!
//! Both trees use the key `(i64, i64)`: `(pk, 0)` for the primary tree, `(value, pk)` for the secondary tree.
//! Entries are kept as packed bytes, so a node edit is a splice of its body.

use super::Locator;
use super::page::{BODY, PAGE_SIZE, Page, PageType};
use super::pager::Pager;
use crate::error::{DbError, Result};
use std::sync::Arc;

pub type Key = (i64, i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tree {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub key: Key,
    pub at: Locator,
    pub active: bool,
}

const LOCATOR: usize = 7;
const CHILD: usize = 4;

impl Tree {
    fn key_size(self) -> usize {
        match self {
            Tree::Primary => 8,
            Tree::Secondary => 16,
        }
    }

    fn entry_size(self, kind: PageType) -> usize {
        self.key_size().saturating_add(if kind == PageType::Leaf { LOCATOR } else { CHILD })
    }

    fn put_key(self, out: &mut Vec<u8>, key: Key) {
        out.extend(key.0.to_le_bytes());
        if self == Tree::Secondary {
            out.extend(key.1.to_le_bytes());
        }
    }

    fn encode_entry(self, e: Entry) -> Vec<u8> {
        let mut out = Vec::with_capacity(23);
        self.put_key(&mut out, e.key);
        out.extend(e.at.page.to_le_bytes());
        out.extend(e.at.slot.to_le_bytes());
        out.push(u8::from(!e.active));
        out
    }

    fn encode_child(self, key: Key, child: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(20);
        self.put_key(&mut out, key);
        out.extend(child.to_le_bytes());
        out
    }
}

/// A loaded node and its entry geometry.
struct Node {
    page: Arc<Page>,
    tree: Tree,
    kind: PageType,
    count: usize,
}

impl Node {
    fn load(p: &Pager, tree: Tree, id: u32) -> Result<Self> {
        let page = p.read(id)?;
        let kind = match page.page_type() {
            Some(k @ (PageType::Leaf | PageType::Internal)) => k,
            _ => return Err(DbError::corrupt(format!("page {id}: expected an index node"))),
        };
        let count = usize::from(page.count());
        let body = page.free_start().saturating_sub(BODY);
        if body != count.saturating_mul(tree.entry_size(kind)) {
            return Err(DbError::corrupt(format!("page {id}: node belongs to another kind of index")));
        }
        Ok(Node { page, tree, kind, count })
    }

    fn offset(&self, i: usize) -> usize {
        BODY.saturating_add(i.saturating_mul(self.tree.entry_size(self.kind)))
    }

    fn i64_at(&self, at: usize) -> i64 {
        self.page.u64_at(at).cast_signed()
    }

    fn key(&self, i: usize) -> Key {
        let at = self.offset(i);
        let second = if self.tree == Tree::Secondary { self.i64_at(at.saturating_add(8)) } else { 0 };
        (self.i64_at(at), second)
    }

    fn entry(&self, i: usize) -> Entry {
        let at = self.offset(i).saturating_add(self.tree.key_size());
        let flags = self.page.slice(at.saturating_add(6), at.saturating_add(LOCATOR));
        Entry {
            key: self.key(i),
            at: Locator { page: self.page.u32_at(at), slot: self.page.u16_at(at.saturating_add(4)) },
            active: flags == [0],
        }
    }

    /// Child 0 is the leftmost child; child `i` sits right of separator `i - 1`.
    fn child(&self, i: usize) -> u32 {
        match i.checked_sub(1) {
            None => self.page.link(),
            Some(pair) => self.page.u32_at(self.offset(pair).saturating_add(self.tree.key_size())),
        }
    }

    /// Number of entries whose key satisfies `before`; keys are sorted.
    fn partition(&self, before: impl Fn(Key) -> bool) -> usize {
        let (mut lo, mut hi) = (0usize, self.count);
        while lo < hi {
            let mid = lo.midpoint(hi);
            if before(self.key(mid)) { lo = mid.saturating_add(1) } else { hi = mid }
        }
        lo
    }
}

/// Descends to the leaf that covers `key`. Returns the internal page IDs from the root, and the leaf.
fn descend(p: &Pager, tree: Tree, root: u32, key: Key) -> Result<(Vec<u32>, Node)> {
    let mut path = Vec::new();
    let mut node = Node::load(p, tree, root)?;
    while node.kind == PageType::Internal {
        let level = node.page.level();
        path.push(node.page.id());
        let child = Node::load(p, tree, node.child(node.partition(|k| k <= key)))?;
        let child_level = if child.kind == PageType::Leaf { 0 } else { child.page.level() };
        // Levels must fall by one, which also rules out cycles.
        if child_level != level.saturating_sub(1) {
            return Err(DbError::corrupt("index node levels are inconsistent"));
        }
        node = child;
    }
    Ok((path, node))
}

pub fn create(p: &mut Pager) -> Result<u32> {
    p.allocate(PageType::Leaf, [0; 8])
}

/// The entry for `key`, active or not.
pub fn find(p: &Pager, tree: Tree, root: u32, key: Key) -> Result<Option<Entry>> {
    let (_, leaf) = descend(p, tree, root, key)?;
    let i = leaf.partition(|k| k < key);
    Ok((i < leaf.count && leaf.key(i) == key).then(|| leaf.entry(i)))
}

fn write_node(p: &mut Pager, id: u32, body: &[u8], entry_size: usize) -> Result<()> {
    let count = body.len().checked_div(entry_size).unwrap_or(0);
    let page = p.page_mut(id)?;
    let end = BODY.saturating_add(body.len());
    let tail = page.bytes_mut().get_mut(BODY..).unwrap_or_default();
    tail.fill(0);
    page.put(BODY, body);
    page.set_bounds(end, PAGE_SIZE, count);
    Ok(())
}

/// Writes `body` to node `id`, splitting at the midpoint if it does not fit.
/// Returns the separator and new right node after a split.
fn store(p: &mut Pager, tree: Tree, node: &Node, body: &[u8]) -> Result<Option<(Key, u32)>> {
    let (id, size) = (node.page.id(), tree.entry_size(node.kind));
    if body.len() <= PAGE_SIZE.saturating_sub(BODY) {
        write_node(p, id, body, size)?;
        return Ok(None);
    }
    let count = body.len().checked_div(size).unwrap_or(0);
    let (left, right) = body.split_at((count / 2).saturating_mul(size));
    let int = |at: usize| {
        let bytes = right.get(at..).and_then(|s| s.first_chunk::<8>());
        bytes.map_or(0, |b| i64::from_le_bytes(*b))
    };
    let separator = (int(0), if tree == Tree::Secondary { int(8) } else { 0 });
    let new_id;
    if node.kind == PageType::Leaf {
        new_id = p.allocate(PageType::Leaf, [0; 8])?;
        p.page_mut(new_id)?.set_link(node.page.link());
        write_node(p, new_id, right, size)?;
        p.page_mut(id)?.set_link(new_id);
    } else {
        // The middle separator moves up; its child becomes the new node's leftmost child.
        let (middle, rest) = right.split_at(size);
        let mut extension = [0u8; 8];
        extension[..4].copy_from_slice(middle.get(tree.key_size()..).unwrap_or(&[0; 4]));
        extension[4..6].copy_from_slice(&node.page.level().to_le_bytes());
        new_id = p.allocate(PageType::Internal, extension)?;
        write_node(p, new_id, rest, size)?;
    }
    write_node(p, id, left, size)?;
    Ok(Some((separator, new_id)))
}

/// Inserts `entry`, or overwrites the entry with the same key. Returns the root, which changes on a root split.
pub fn put(p: &mut Pager, tree: Tree, root: u32, entry: Entry) -> Result<u32> {
    let (mut path, leaf) = descend(p, tree, root, entry.key)?;
    let i = leaf.partition(|k| k < entry.key);
    let replace = i < leaf.count && leaf.key(i) == entry.key;
    let record = tree.encode_entry(entry);
    if replace {
        let at = leaf.offset(i);
        p.page_mut(leaf.page.id())?.put(at, &record);
        return Ok(root);
    }
    let (mut node, mut at, mut record) = (leaf, i, record);
    loop {
        let size = tree.entry_size(node.kind);
        let mut body = node.page.slice(BODY, node.page.free_start()).to_vec();
        let cut = at.saturating_mul(size);
        body.splice(cut..cut, record);
        let Some((separator, right)) = store(p, tree, &node, &body)? else { return Ok(root) };
        record = tree.encode_child(separator, right);
        let Some(parent) = path.pop() else {
            let level = if node.kind == PageType::Leaf { 1 } else { node.page.level().saturating_add(1) };
            let mut extension = [0u8; 8];
            extension[..4].copy_from_slice(&root.to_le_bytes());
            extension[4..6].copy_from_slice(&level.to_le_bytes());
            let new_root = p.allocate(PageType::Internal, extension)?;
            write_node(p, new_root, &record, tree.entry_size(PageType::Internal))?;
            return Ok(new_root);
        };
        node = Node::load(p, tree, parent)?;
        at = node.partition(|k| k < separator);
    }
}

/// Marks the active entry for `key` inactive. It must exist.
pub fn deactivate(p: &mut Pager, tree: Tree, root: u32, key: Key) -> Result<()> {
    match find(p, tree, root, key)? {
        Some(e) if e.active => put(p, tree, root, Entry { active: false, ..e }).map(|_| ()),
        _ => Err(DbError::corrupt("index entry for a live row is missing")),
    }
}

/// Active entries with `low <= key <= high`, ascending.
pub struct Range<'a> {
    pager: &'a Pager,
    node: Option<Node>,
    next: usize,
    high: Key,
    last: Option<Key>,
}

pub fn range(p: &Pager, tree: Tree, root: u32, low: Key, high: Key) -> Result<Range<'_>> {
    let (_, leaf) = descend(p, tree, root, low)?;
    let next = leaf.partition(|k| k < low);
    Ok(Range { pager: p, node: Some(leaf), next, high, last: None })
}

impl Range<'_> {
    fn step(&mut self) -> Result<Option<Entry>> {
        while let Some(node) = &self.node {
            if self.next >= node.count {
                let (tree, sibling) = (node.tree, node.page.link());
                self.next = 0;
                self.node = None;
                if sibling != 0 {
                    let next = Node::load(self.pager, tree, sibling)?;
                    // An empty non-root leaf never exists; accepting one could loop forever.
                    if next.kind != PageType::Leaf || next.count == 0 {
                        return Err(DbError::corrupt("index leaf chain is broken"));
                    }
                    self.node = Some(next);
                }
                continue;
            }
            let entry = node.entry(self.next);
            // Strictly rising keys also rule out sibling cycles.
            if self.last.is_some_and(|last| last >= entry.key) {
                return Err(DbError::corrupt("index keys are out of order"));
            }
            if entry.key > self.high {
                self.node = None;
                break;
            }
            self.last = Some(entry.key);
            self.next = self.next.saturating_add(1);
            if entry.active {
                return Ok(Some(entry));
            }
        }
        Ok(None)
    }
}

impl Iterator for Range<'_> {
    type Item = Result<Entry>;

    fn next(&mut self) -> Option<Self::Item> {
        let step = self.step();
        if step.is_err() {
            self.node = None;
        }
        step.transpose()
    }
}

/// Page, expected level, and key bounds `[low, high)` of a node still to check.
type Visit = (u32, Option<u16>, Option<Key>, Option<Key>);

/// Checks order, separator bounds, uniform depth and the sibling chain. Returns every page of the tree.
pub fn verify(p: &Pager, tree: Tree, root: u32) -> Result<Vec<u32>> {
    let bad = |what: &str| Err(DbError::corrupt(format!("index check failed: {what}")));
    let mut pages = Vec::new();
    let mut leaves: Vec<(u32, u32)> = Vec::new();
    // Children are pushed in reverse so leaves are visited left to right.
    let mut stack: Vec<Visit> = vec![(root, None, None, None)];
    while let Some((id, level, low, high)) = stack.pop() {
        if pages.len() > usize::try_from(p.page_count()).unwrap_or(usize::MAX) {
            return bad("a page is used twice");
        }
        pages.push(id);
        let node = Node::load(p, tree, id)?;
        let own = if node.kind == PageType::Leaf { 0 } else { node.page.level() };
        if level.is_some_and(|l| l != own) {
            return bad("leaf depth is not uniform");
        }
        let keys: Vec<Key> = (0..node.count).map(|i| node.key(i)).collect();
        if !keys.is_sorted_by(|a, b| a < b) {
            return bad("keys are out of order");
        }
        let above = keys.first().zip(low).is_none_or(|(k, low)| *k >= low);
        let below = keys.last().zip(high).is_none_or(|(k, high)| *k < high);
        if !above || !below {
            return bad("a key is outside its separator bounds");
        }
        if node.kind == PageType::Leaf {
            if node.count == 0 && level.is_some() {
                return bad("a non-root leaf is empty");
            }
            leaves.push((id, node.page.link()));
            continue;
        }
        for i in (0..=node.count).rev() {
            let low = i.checked_sub(1).and_then(|s| keys.get(s)).copied().or(low);
            let high = keys.get(i).copied().or(high);
            stack.push((node.child(i), Some(own.saturating_sub(1)), low, high));
        }
    }
    let next = leaves.iter().skip(1).map(|(id, _)| *id).chain([0]);
    if leaves.iter().map(|(_, sibling)| *sibling).ne(next) {
        return bad("the sibling chain does not match the leaves");
    }
    Ok(pages)
}
