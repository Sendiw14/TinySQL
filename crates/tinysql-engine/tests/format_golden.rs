//! M3/M4 gate: pages must be byte-identical to the independently generated fixtures (ADR-03, ADR-04).
#![allow(clippy::arithmetic_side_effects)]

use tinysql_engine::ErrorCode;
use tinysql_engine::storage::btree::{self, Entry, Tree};
use tinysql_engine::storage::catalog::{Column, Index, Table};
use tinysql_engine::storage::crc32c::crc32c;
use tinysql_engine::storage::page::{PAGE_SIZE, Page, PageType, Superblock};
use tinysql_engine::storage::pager::Pager;
use tinysql_engine::storage::{Locator, row};
use tinysql_engine::{DataType, Value};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/format/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn page(bytes: &[u8]) -> Page {
    let mut p = Page::zeroed();
    p.bytes_mut().copy_from_slice(bytes);
    p
}

fn students() -> Table {
    let column = |name: &str, data_type, primary_key, not_null| Column {
        name: name.into(),
        data_type,
        primary_key,
        not_null,
    };
    Table {
        id: 1,
        name: "students".into(),
        columns: vec![
            column("id", DataType::Integer, true, true),
            column("name", DataType::Text, false, true),
            column("gpa", DataType::Real, false, false),
            column("active", DataType::Boolean, false, true),
            column("year", DataType::Integer, false, false),
        ],
        pk: 0,
        heap_first: 2,
        heap_last: 2,
        pk_root: 3,
        index: Some(Index { name: "idx_students_year".into(), column: 4, root: 4 }),
        at: Locator { page: 1, slot: 0 },
    }
}

#[test]
fn crc_vectors() {
    assert_eq!(crc32c(&[b"123456789"]), 0xE306_9283);
    assert_eq!(crc32c(&[b"1234", b"", b"56789"]), 0xE306_9283);
    assert_eq!(crc32c(&[&[0; 32]]), 0x8A91_36AA);
    assert_eq!(crc32c(&[&[0xFF; 32]]), 0x62A8_AB43);
    // The word loop and the byte loop agree at every split.
    let bytes: Vec<u8> = (0..100u8).map(|i| i.wrapping_mul(37)).collect();
    let bytewise: Vec<&[u8]> = bytes.chunks(1).collect();
    for at in 0..=bytes.len() {
        assert_eq!(crc32c(&[&bytes[..at], &bytes[at..]]), crc32c(&bytewise));
    }
}

#[test]
fn genesis_bytes() {
    let golden = fixture("genesis.tinydb");
    let uuid = [0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x46, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
    let sb = Superblock { catalog_root: 1, uuid, next_page_id: 2, last_txid: 0 };
    assert!(sb.encode().bytes()[..] == golden[..PAGE_SIZE]);
    assert_eq!(Superblock::decode(&page(&golden[..PAGE_SIZE])).unwrap(), sb);
    let pager = Pager::in_memory(uuid).unwrap();
    assert!(pager.read(1).unwrap().bytes()[..] == golden[PAGE_SIZE..]);
}

#[test]
fn catalog_page_bytes() {
    let golden = page(&fixture("catalog_page.bin"));
    let mut p = Page::new(PageType::Catalog, 1, [0; 8]);
    p.append(&students().encode().unwrap()).unwrap();
    p.seal(3);
    assert!(p == golden);
    golden.validate(1, 3).unwrap();
    let at = Locator { page: 1, slot: 0 };
    assert_eq!(Table::decode(golden.record(0).unwrap(), at).unwrap(), students());
}

#[test]
fn heap_page_bytes() {
    let golden = page(&fixture("heap_page.bin"));
    let columns = students().columns;
    let rows = [
        (1, "Alex", Value::Real(3.85), true, 2026),
        (2, "Sam", Value::Null, false, 2025),
        (3, "Kim", Value::Real(3.1), true, 2026),
    ]
    .map(|(id, name, gpa, active, year)| {
        vec![Value::Integer(id), Value::Text(name.into()), gpa, Value::Boolean(active), Value::Integer(year)]
    });
    let mut p = Page::new(PageType::Heap, 2, [0; 8]);
    for r in &rows {
        p.append(&row::encode(&columns, r).unwrap()).unwrap();
    }
    assert_eq!(row::decode(&columns, p.record(2).unwrap()).unwrap(), rows[2]);
    p.tombstone(2);
    p.seal(3);
    assert!(p == golden);
    assert_eq!(row::decode(&columns, golden.record(1).unwrap()).unwrap(), rows[1]);
    assert_eq!(golden.record(2), None);
}

/// Pages 2, 3 and 4 written by transaction 3, as in the fixtures.
#[test]
fn leaf_bytes_from_tree_operations() {
    let mut p = Pager::in_memory([0; 16]).unwrap();
    p.allocate(PageType::Heap, [0; 8]).unwrap();
    let primary = btree::create(&mut p).unwrap();
    let secondary = btree::create(&mut p).unwrap();
    p.commit().unwrap();
    p.page_mut(2).unwrap();
    p.commit().unwrap();
    // Inserted out of order on purpose.
    for (pk, year, slot) in [(3, 2026, 2), (1, 2026, 0), (2, 2025, 1)] {
        let at = Locator { page: 2, slot };
        btree::put(&mut p, Tree::Primary, primary, Entry { key: (pk, 0), at, active: true }).unwrap();
        btree::put(&mut p, Tree::Secondary, secondary, Entry { key: (year, pk), at, active: true }).unwrap();
    }
    btree::deactivate(&mut p, Tree::Primary, primary, (3, 0)).unwrap();
    btree::deactivate(&mut p, Tree::Secondary, secondary, (2026, 3)).unwrap();
    p.commit().unwrap();
    assert_eq!(p.read(primary).unwrap().bytes()[..], fixture("btree_leaf_pk.bin")[..]);
    assert_eq!(p.read(secondary).unwrap().bytes()[..], fixture("btree_leaf_secondary.bin")[..]);
}

#[test]
fn internal_node_and_extreme_keys() {
    let golden = page(&fixture("btree_internal_pk.bin"));
    golden.validate(5, 9).unwrap();
    assert_eq!((golden.link(), golden.level(), golden.count()), (10, 1, 2));
    let mut p = Page::new(PageType::Internal, 5, [10, 0, 0, 0, 1, 0, 0, 0]);
    for (at, key, child) in [(32, 100i64, 11u32), (44, 200, 12)] {
        p.put(at, &key.to_le_bytes());
        p.put(at + 8, &child.to_le_bytes());
    }
    p.set_bounds(56, PAGE_SIZE, 2);
    p.seal(9);
    assert!(p == golden);

    let extremes = page(&fixture("btree_leaf_pk_extremes.bin"));
    extremes.validate(extremes.id(), u64::MAX).unwrap();
    assert_eq!(extremes.link(), 8);
    let keys: Vec<i64> = (0..5).map(|i| extremes.u64_at(32 + i * 15) as i64).collect();
    assert_eq!(keys, [i64::MIN, -1, 0, 1, i64::MAX]);
}

#[test]
fn every_single_byte_change_is_detected() {
    for name in ["catalog_page.bin", "heap_page.bin", "btree_leaf_pk.bin", "btree_internal_pk.bin"] {
        let golden = page(&fixture(name));
        for at in 0..PAGE_SIZE {
            let mut p = golden.clone();
            p.bytes_mut()[at] ^= 0x01;
            let e = p.validate(golden.id(), u64::MAX).unwrap_err();
            assert_eq!(e.code, ErrorCode::CorruptFile, "{name} byte {at}");
        }
    }
    let superblock = page(&fixture("genesis.tinydb")[..PAGE_SIZE]);
    for at in 0..PAGE_SIZE {
        let mut p = superblock.clone();
        p.bytes_mut()[at] ^= 0x01;
        Superblock::decode(&p).unwrap_err();
    }
}

/// Damage hidden behind a correct checksum must give an error or a harmless page, never a panic.
#[test]
fn crafted_pages_never_panic() {
    let columns = students().columns;
    for name in ["catalog_page.bin", "heap_page.bin", "btree_leaf_pk.bin", "btree_internal_pk.bin"] {
        let golden = page(&fixture(name));
        for at in (0..64).chain(3990..PAGE_SIZE) {
            for value in [0u8, 1, 3, 0x7F, 0x80, 0xFF] {
                let mut p = golden.clone();
                p.bytes_mut()[at] = value;
                p.seal(3);
                if p.validate(golden.id(), 3).is_ok() {
                    for slot in 0..p.count().min(2000) {
                        if let Some(record) = p.record(slot) {
                            let _ = row::decode(&columns, record);
                            let _ = Table::decode(record, Locator { page: 1, slot });
                        }
                    }
                }
            }
        }
    }
}
