//! In-memory database files with failures that a test switches on. Shared with `examples/failpoint_server.rs`.

use std::io;
use std::sync::{Arc, Condvar, Mutex};
use tinysql_engine::storage::files::{Files, MemoryFiles, Target, uuid_v4};
use tinysql_engine::storage::pager::genesis;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// The COMMIT record cannot be written: nobody knows whether the commit is saved.
    Uncertain,
    /// The commit is durable, but it cannot be copied to the database file.
    Degraded,
    /// The disk is full before COMMIT.
    #[allow(dead_code)]
    Full,
    /// The log cannot be written to the disk before COMMIT.
    #[allow(dead_code)]
    NoSync,
    /// The engine hits a bug during a commit.
    #[allow(dead_code)]
    Panic,
    /// Commits wait until the mode changes.
    #[allow(dead_code)]
    Blocked,
}

#[derive(Clone)]
pub struct Switch(Arc<(Mutex<Mode>, Condvar)>);

impl Switch {
    pub fn set(&self, mode: Mode) {
        *self.0.0.lock().unwrap() = mode;
        self.0.1.notify_all();
    }

    fn wait(&self) -> Mode {
        let blocked = |m: &mut Mode| *m == Mode::Blocked;
        *self.0.1.wait_while(self.0.0.lock().unwrap(), blocked).unwrap()
    }
}

pub struct SwitchedFiles {
    files: MemoryFiles,
    switch: Switch,
}

/// Size of a COMMIT frame. No other WAL write has this size.
const COMMIT_FRAME: usize = 28;

pub fn files() -> (Box<SwitchedFiles>, Switch) {
    let switch = Switch(Arc::new((Mutex::new(Mode::Normal), Condvar::new())));
    let files = MemoryFiles::new(genesis(uuid_v4().unwrap()), Vec::new());
    (Box::new(SwitchedFiles { files, switch: switch.clone() }), switch)
}

impl Files for SwitchedFiles {
    fn len(&self, target: Target) -> io::Result<u64> {
        self.files.len(target)
    }

    fn read_at(&self, target: Target, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.files.read_at(target, offset, buf)
    }

    fn write_at(&mut self, target: Target, offset: u64, bytes: &[u8]) -> io::Result<()> {
        match (self.switch.wait(), target) {
            (Mode::Uncertain, Target::Wal) if bytes.len() == COMMIT_FRAME => {
                Err(io::Error::other("injected"))
            }
            (Mode::Panic, Target::Wal) => panic!("injected"),
            (Mode::Full, Target::Wal) => Err(io::ErrorKind::StorageFull.into()),
            _ => self.files.write_at(target, offset, bytes),
        }
    }

    fn set_len(&mut self, target: Target, len: u64) -> io::Result<()> {
        self.files.set_len(target, len)
    }

    fn sync(&mut self, target: Target) -> io::Result<()> {
        match (self.switch.wait(), target) {
            (Mode::Degraded, Target::Db) | (Mode::NoSync, Target::Wal) => Err(io::Error::other("injected")),
            _ => self.files.sync(target),
        }
    }

    fn create_wal(&mut self) -> io::Result<()> {
        self.files.create_wal()
    }

    fn sync_dir(&mut self) -> io::Result<()> {
        self.files.sync_dir()
    }
}
