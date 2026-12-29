//! M2–M4 gate: random operations compared with a simple model, plus B+ tree structure at depth.
#![allow(clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;
use tinysql_engine::storage::Locator;
use tinysql_engine::storage::btree::{self, Entry, Tree};
use tinysql_engine::storage::pager::Pager;
use tinysql_engine::{Database, ErrorCode, Outcome, Value};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as i64
    }
}

fn rows(db: &mut Database, sql: &str) -> Vec<Vec<Value>> {
    match db.execute(sql.as_bytes()) {
        Ok(Outcome::Rows { rows, .. }) => rows,
        other => panic!("{sql}: {other:?}"),
    }
}

fn plan(db: &mut Database, sql: &str) -> String {
    match db.execute(format!("EXPLAIN {sql}").as_bytes()) {
        Ok(Outcome::Plan(p)) => p.text(),
        other => panic!("{sql}: {other:?}"),
    }
}

fn affected(db: &mut Database, sql: &str) -> u64 {
    match db.execute(sql.as_bytes()) {
        Ok(Outcome::Affected(n)) => n,
        other => panic!("{sql}: {other:?}"),
    }
}

fn literal(v: Option<i64>) -> String {
    v.map_or("NULL".into(), |v| v.to_string())
}

fn value(v: Option<i64>) -> Value {
    v.map_or(Value::Null, Value::Integer)
}

type Model = BTreeMap<i64, (Option<i64>, String)>;
type Keep = Box<dyn Fn(i64, Option<i64>) -> bool>;

/// Compares the three access paths with the model.
fn compare(db: &mut Database, model: &Model, rng: &mut Rng) {
    db.check().unwrap();
    let (low, high) = (rng.below(400), rng.below(400));
    let (v_low, v_high) = (rng.below(20), rng.below(20));
    let cases: [(String, &str, Keep); 5] = [
        ("SELECT * FROM t ORDER BY id".into(), "HEAP SCAN", Box::new(|_, _| true)),
        (
            format!("SELECT * FROM t WHERE id >= {low} AND id < {high} ORDER BY id"),
            "PK RANGE",
            Box::new(move |id, _| id >= low && id < high),
        ),
        (
            format!("SELECT * FROM t WHERE v = {v_low} ORDER BY id"),
            "INDEX LOOKUP",
            Box::new(move |_, v| v == Some(v_low)),
        ),
        (
            format!("SELECT * FROM t WHERE v > {v_low} AND v <= {v_high} AND id != {low} ORDER BY id"),
            "INDEX RANGE",
            Box::new(move |id, v| v.is_some_and(|v| v > v_low && v <= v_high) && id != low),
        ),
        (
            format!("SELECT * FROM t WHERE v IS NULL OR id = {low} ORDER BY id"),
            "HEAP SCAN",
            Box::new(move |id, v| v.is_none() || id == low),
        ),
    ];
    for (sql, access, keep) in cases {
        assert!(plan(db, &sql).starts_with(access), "{sql}: {}", plan(db, &sql));
        let expected: Vec<Vec<Value>> = model
            .iter()
            .filter(|(id, (v, _))| keep(**id, *v))
            .map(|(id, (v, s))| vec![Value::Integer(*id), value(*v), Value::Text(s.clone())])
            .collect();
        assert_eq!(rows(db, &sql), expected, "{sql}");
    }
}

#[test]
fn random_operations_match_model() {
    for seed in 1..=6 {
        let mut rng = Rng(0x9E37_79B9 * seed);
        let mut db = Database::in_memory().unwrap();
        db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY, v INTEGER, s TEXT NOT NULL)").unwrap();
        // Half of the runs build the index over existing rows.
        let index_at = if seed % 2 == 0 { 0 } else { 700 };
        let mut committed = Model::new();
        let mut model = Model::new();
        let mut in_txn = false;
        for step in 0..3000 {
            if step == index_at {
                if in_txn {
                    db.execute(b"COMMIT").unwrap();
                    committed = model.clone();
                    in_txn = false;
                }
                db.execute(b"CREATE INDEX i ON t (v)").unwrap();
            }
            let id = rng.below(400);
            let v = Some(rng.below(20)).filter(|v| *v != 7);
            let s = "x".repeat(rng.below(300) as usize);
            match rng.below(12) {
                0..=4 => {
                    let sql = format!("INSERT INTO t (id, v, s) VALUES ({id}, {}, '{s}')", literal(v));
                    match db.execute(sql.as_bytes()) {
                        Ok(_) => assert!(model.insert(id, (v, s)).is_none()),
                        Err(e) => {
                            assert_eq!(e.code, ErrorCode::PrimaryKey);
                            assert!(model.contains_key(&id));
                            if in_txn {
                                db.execute(b"ROLLBACK").unwrap();
                                model = committed.clone();
                                in_txn = false;
                            }
                        }
                    }
                }
                5..=6 => {
                    let n = affected(
                        &mut db,
                        &format!("UPDATE t SET v = {}, s = '{s}' WHERE id = {id}", literal(v)),
                    );
                    assert_eq!(n, u64::from(model.contains_key(&id)));
                    model.entry(id).and_modify(|r| *r = (v, s));
                }
                7 => {
                    // Changes the column that drives the index scan (Halloween case).
                    let from = rng.below(20);
                    let n = affected(&mut db, &format!("UPDATE t SET v = {} WHERE v >= {from}", literal(v)));
                    let hit = model.values_mut().filter(|r| r.0.is_some_and(|x| x >= from));
                    assert_eq!(n as usize, hit.map(|r| r.0 = v).count());
                }
                8 => {
                    let n = affected(&mut db, &format!("DELETE FROM t WHERE id = {id}"));
                    assert_eq!(n, u64::from(model.remove(&id).is_some()));
                }
                9 if rng.below(8) == 0 => {
                    let from = rng.below(20);
                    let before = model.len();
                    model.retain(|_, r| r.0 != Some(from));
                    let n = affected(&mut db, &format!("DELETE FROM t WHERE v = {from}"));
                    assert_eq!(n as usize, before - model.len());
                }
                10 if !in_txn => {
                    db.execute(b"BEGIN").unwrap();
                    in_txn = true;
                }
                11 if in_txn => {
                    in_txn = false;
                    if rng.below(2) == 0 {
                        db.execute(b"COMMIT").unwrap();
                    } else {
                        db.execute(b"ROLLBACK").unwrap();
                        model = committed.clone();
                    }
                }
                _ => {}
            }
            if !in_txn {
                committed = model.clone();
            }
            if step > 700 && step % 60 == 0 {
                compare(&mut db, &model, &mut rng);
            }
        }
        compare(&mut db, &model, &mut rng);
    }
}

#[test]
fn tree_splits_at_every_level() {
    let count: i64 = 60_000;
    // Ascending, descending and scattered insertion orders.
    let orders: [fn(i64, i64) -> i64; 3] = [|i, _| i, |i, n| n - 1 - i, |i, n| i * 7_919 % n];
    for (tree, order) in [Tree::Primary, Tree::Secondary].into_iter().flat_map(|t| orders.map(|o| (t, o))) {
        let mut p = Pager::in_memory([0; 16]).unwrap();
        let mut root = btree::create(&mut p).unwrap();
        let key = |k: i64| if tree == Tree::Primary { (k, 0) } else { (k / 100, k) };
        for i in 0..count {
            let k = order(i, count);
            let at = Locator { page: k as u32, slot: (k % 7) as u16 };
            root = btree::put(&mut p, tree, root, Entry { key: key(k), at, active: true }).unwrap();
            if i % 2_000 == 0 {
                p.commit().unwrap();
            }
        }
        p.commit().unwrap();
        btree::verify(&p, tree, root).unwrap();
        assert!(p.read(root).unwrap().level() >= 2 || tree == Tree::Primary, "tree is not deep enough");
        let all: Vec<_> =
            btree::range(&p, tree, root, key(0), key(count - 1)).unwrap().map(|e| e.unwrap()).collect();
        assert!(all.iter().map(|e| e.key).eq((0..count).map(key)));
        for k in [0, 1, 269, 270, 271, 31_337, count - 1] {
            assert_eq!(btree::find(&p, tree, root, key(k)).unwrap().unwrap().at.page, k as u32);
        }
        assert_eq!(btree::find(&p, tree, root, key(count)).unwrap(), None);
    }
}

#[test]
fn limits_are_typed_errors() {
    let mut db = Database::in_memory().unwrap();
    db.execute(b"CREATE TABLE t (id INTEGER PRIMARY KEY, s TEXT)").unwrap();
    let code = |r: tinysql_engine::Result<Outcome>| r.unwrap_err().code;

    // Each row fills most of a page, so about 1000 rows reach the dirty page limit.
    let big = "x".repeat(2900);
    db.execute(b"BEGIN").unwrap();
    let failed = (0..1100).find_map(|i| {
        db.execute(format!("INSERT INTO t (id, s) VALUES ({i}, '{big}')").as_bytes())
            .err()
            .map(|e| (i, e.code))
    });
    let (at, limit) = failed.unwrap();
    assert_eq!(limit, ErrorCode::TxnDirtyPages);
    assert!(at > 1000);
    assert_eq!(code(db.execute(b"COMMIT")), ErrorCode::TxnAborted);
    db.execute(b"ROLLBACK").unwrap();
    assert_eq!(rows(&mut db, "SELECT COUNT(*) FROM t"), [[Value::Integer(0)]]);
    db.check().unwrap();

    for batch in 0..11 {
        db.execute(b"BEGIN").unwrap();
        for i in 0..1000 {
            db.execute(format!("INSERT INTO t (id) VALUES ({})", batch * 1000 + i).as_bytes()).unwrap();
        }
        db.execute(b"COMMIT").unwrap();
    }
    assert_eq!(code(db.execute(b"SELECT * FROM t")), ErrorCode::ResultRows);
    assert_eq!(code(db.execute(b"SELECT * FROM t ORDER BY id")), ErrorCode::ResultRows);
    assert_eq!(rows(&mut db, "SELECT id FROM t LIMIT 10000").len(), 10_000);
    assert_eq!(rows(&mut db, "SELECT id FROM t ORDER BY id DESC LIMIT 3")[0], [Value::Integer(10_999)]);

    // The widest legal definition still leaves room for an index name.
    let columns = |len: usize, n: usize| -> String {
        (1..n).map(|i| format!(", {}{i:02} INTEGER", "c".repeat(len - 2))).collect()
    };
    let sql = format!("CREATE TABLE wide (id INTEGER PRIMARY KEY{})", columns(64, 64));
    assert_eq!(code(db.execute(sql.as_bytes())), ErrorCode::RowTooLarge);
    let sql = format!("CREATE TABLE wide (id INTEGER PRIMARY KEY{})", columns(40, 64));
    db.execute(sql.as_bytes()).unwrap();
    let sql = format!("CREATE INDEX {} ON wide ({}01)", "i".repeat(64), "c".repeat(38));
    db.execute(sql.as_bytes()).unwrap();
    let sql = format!("CREATE TABLE wider (id INTEGER PRIMARY KEY{})", columns(10, 65));
    assert_eq!(code(db.execute(sql.as_bytes())), ErrorCode::TooManyColumns);
    let mut create = |i| db.execute(format!("CREATE TABLE more{i} (id INTEGER PRIMARY KEY)").as_bytes());
    (2..128).for_each(|i| assert!(create(i).is_ok(), "table {i}"));
    assert_eq!(code(create(128)), ErrorCode::TooManyTables);
    db.check().unwrap();
}
