//! File access for one database: the `.tinydb` file and its WAL (ADR-05, ADR-06).
//!
//! `Files` is the seam where tests inject errors, short writes and crashes.

use crate::error::{DbError, ErrorCode, Result};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Db,
    Wal,
}

pub trait Files: Send {
    /// 0 for a WAL that does not exist.
    fn len(&self, target: Target) -> io::Result<u64>;
    fn read_at(&self, target: Target, offset: u64, buf: &mut [u8]) -> io::Result<()>;
    fn write_at(&mut self, target: Target, offset: u64, bytes: &[u8]) -> io::Result<()>;
    fn set_len(&mut self, target: Target, len: u64) -> io::Result<()>;
    /// Makes all earlier writes to the file durable.
    fn sync(&mut self, target: Target) -> io::Result<()>;
    /// Creates an empty WAL file if there is none.
    fn create_wal(&mut self) -> io::Result<()>;
    /// Makes the WAL's directory entry durable.
    fn sync_dir(&mut self) -> io::Result<()>;
}

/// Files held in memory.
#[derive(Default)]
pub struct MemoryFiles {
    db: Vec<u8>,
    wal: Vec<u8>,
}

impl MemoryFiles {
    pub fn new(db: Vec<u8>, wal: Vec<u8>) -> Self {
        MemoryFiles { db, wal }
    }

    fn get(&self, target: Target) -> &Vec<u8> {
        match target {
            Target::Db => &self.db,
            Target::Wal => &self.wal,
        }
    }

    fn get_mut(&mut self, target: Target) -> &mut Vec<u8> {
        match target {
            Target::Db => &mut self.db,
            Target::Wal => &mut self.wal,
        }
    }
}

fn position(offset: u64) -> io::Result<usize> {
    usize::try_from(offset).map_err(|_| io::ErrorKind::InvalidInput.into())
}

impl Files for MemoryFiles {
    fn len(&self, target: Target) -> io::Result<u64> {
        Ok(self.get(target).len() as u64)
    }

    fn read_at(&self, target: Target, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let start = position(offset)?;
        let source = self.get(target).get(start..start.saturating_add(buf.len()));
        buf.copy_from_slice(source.ok_or(io::ErrorKind::UnexpectedEof)?);
        Ok(())
    }

    fn write_at(&mut self, target: Target, offset: u64, bytes: &[u8]) -> io::Result<()> {
        let start = position(offset)?;
        let end = start.saturating_add(bytes.len());
        let file = self.get_mut(target);
        if file.len() < end {
            file.resize(end, 0);
        }
        file.get_mut(start..end).ok_or(io::ErrorKind::InvalidInput)?.copy_from_slice(bytes);
        Ok(())
    }

    fn set_len(&mut self, target: Target, len: u64) -> io::Result<()> {
        self.get_mut(target).resize(position(len)?, 0);
        Ok(())
    }

    fn sync(&mut self, _: Target) -> io::Result<()> {
        Ok(())
    }

    fn create_wal(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn sync_dir(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Real files. The exclusive lock on the database file lasts until this value is dropped.
pub struct DiskFiles {
    db: File,
    wal: Option<File>,
    wal_path: PathBuf,
    dir: PathBuf,
}

fn wal_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".wal");
    name.into()
}

/// The directory that holds `path`.
fn parent(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

fn unsupported(message: impl Into<String>) -> DbError {
    DbError::new(ErrorCode::UnsupportedPath, message)
}

/// Metadata of the path itself, without following a symlink. `None` if nothing is there.
fn entry(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

const TMP_MARK: &str = ".tmp-";

/// Leftover temporary files of interrupted creations of `path`.
pub fn leftovers(path: &Path) -> io::Result<Vec<PathBuf>> {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return Ok(Vec::new()) };
    let prefix = format!("{name}{TMP_MARK}");
    let is_leftover = |name: &str| {
        let suffix = name.strip_prefix(&prefix);
        suffix.is_some_and(|s| s.len() == 16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    };
    let mut found = Vec::new();
    for item in fs::read_dir(parent(path))? {
        let item = item?;
        if item.file_name().to_str().is_some_and(is_leftover) {
            found.push(item.path());
        }
    }
    found.sort();
    Ok(found)
}

/// Explains a second name for the database file; interrupted creation is the usual cause (ADR-06).
fn extra_link(path: &Path, meta: &fs::Metadata) -> DbError {
    let same =
        |p: &PathBuf| entry(p).ok().flatten().is_some_and(|m| (m.dev(), m.ino()) == (meta.dev(), meta.ino()));
    let leftover = leftovers(path).unwrap_or_default().into_iter().find(same);
    let name = leftover.as_deref().and_then(Path::file_name).and_then(|n| n.to_str());
    unsupported(match name {
        Some(name) => {
            format!("creation was interrupted; delete the leftover file {name} next to the database")
        }
        None => "the database file has more than one hard link".to_owned(),
    })
}

fn check_filesystem(file: &File) -> Result<()> {
    let stat = rustix::fs::fstatfs(file).map_err(io::Error::from)?;
    #[cfg(target_os = "macos")]
    let supported = {
        let name = stat.f_fstypename.iter().take_while(|c| **c != 0).map(|c| c.to_ne_bytes()[0]);
        is_supported_filesystem(&name.collect::<Vec<u8>>())
    };
    #[cfg(not(target_os = "macos"))]
    let supported = is_supported_filesystem(if stat.f_type == 0xEF53 { b"ext4" } else { b"other" });
    if supported {
        return Ok(());
    }
    let message = "only APFS (macOS) and ext4 (Linux) are supported; see --allow-unsupported-fs";
    Err(DbError::new(ErrorCode::UnsupportedFilesystem, message))
}

fn is_supported_filesystem(name: &[u8]) -> bool {
    matches!(name, b"apfs" | b"ext4")
}

impl DiskFiles {
    /// Opens and locks an existing database.
    pub fn open(path: &Path, allow_unsupported_fs: bool) -> Result<Self> {
        let Some(found) = entry(path)? else {
            return Err(DbError::new(ErrorCode::NotFound, "database file does not exist"));
        };
        if !found.is_file() {
            return Err(unsupported("the database path is not a regular file (symlinks are refused)"));
        }
        let db = OpenOptions::new().read(true).write(true).open(path)?;
        db.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => {
                DbError::new(ErrorCode::Locked, "database is open in another process")
            }
            TryLockError::Error(e) => e.into(),
        })?;
        // Checked on the locked handle, so the file cannot be swapped in between.
        let meta = db.metadata()?;
        if (meta.dev(), meta.ino()) != (found.dev(), found.ino()) {
            return Err(unsupported("the database path changed while it was opened"));
        }
        if meta.nlink() > 1 {
            return Err(extra_link(path, &meta));
        }
        if !allow_unsupported_fs {
            check_filesystem(&db)?;
        }
        let wal_path = wal_path(path);
        let wal = match entry(&wal_path)? {
            None => None,
            Some(m) if m.is_file() => {
                let wal = OpenOptions::new().read(true).write(true).open(&wal_path)?;
                let wal_meta = wal.metadata()?;
                if wal_meta.nlink() > 1 {
                    return Err(unsupported("the WAL file has more than one hard link"));
                }
                // The database may have become private after the WAL was created.
                let (mode, allowed) = (wal_meta.mode() & 0o777, meta.mode() & 0o777);
                if mode & !allowed != 0 {
                    // Only the owner of the file can do this. Others keep the access they already have.
                    let _ = wal.set_permissions(fs::Permissions::from_mode(mode & allowed));
                }
                Some(wal)
            }
            Some(_) => return Err(unsupported("the WAL path is not a regular file (symlinks are refused)")),
        };
        Ok(DiskFiles { db, wal, wal_path, dir: parent(path).to_owned() })
    }

    fn file(&self, target: Target) -> io::Result<&File> {
        match target {
            Target::Db => Ok(&self.db),
            Target::Wal => self.wal.as_ref().ok_or(io::ErrorKind::NotFound.into()),
        }
    }
}

impl Files for DiskFiles {
    fn len(&self, target: Target) -> io::Result<u64> {
        if target == Target::Wal && self.wal.is_none() {
            return Ok(0);
        }
        Ok(self.file(target)?.metadata()?.len())
    }

    fn read_at(&self, target: Target, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.file(target)?.read_exact_at(buf, offset)
    }

    fn write_at(&mut self, target: Target, offset: u64, bytes: &[u8]) -> io::Result<()> {
        self.file(target)?.write_all_at(bytes, offset)
    }

    fn set_len(&mut self, target: Target, len: u64) -> io::Result<()> {
        self.file(target)?.set_len(len)
    }

    fn sync(&mut self, target: Target) -> io::Result<()> {
        self.file(target)?.sync_all()
    }

    fn create_wal(&mut self) -> io::Result<()> {
        if self.wal.is_none() {
            // The WAL holds the same data, so nobody may read it who cannot read the database.
            let mode = self.db.metadata()?.mode() & 0o777;
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true).mode(mode);
            self.wal = Some(options.open(&self.wal_path)?);
        }
        Ok(())
    }

    fn sync_dir(&mut self) -> io::Result<()> {
        File::open(&self.dir)?.sync_all()
    }
}

/// Bytes from the operating system's secure random source.
pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    static SOURCE: OnceLock<File> = OnceLock::new();
    let source = match SOURCE.get() {
        Some(file) => file,
        None => {
            let file = File::open("/dev/urandom")?;
            SOURCE.get_or_init(|| file)
        }
    };
    let mut bytes = [0; N];
    (&*source).read_exact(&mut bytes)?;
    Ok(bytes)
}

/// A random version 4 UUID.
pub fn uuid_v4() -> io::Result<[u8; 16]> {
    let mut uuid = random::<16>()?;
    uuid[6] = uuid[6] & 0x0F | 0x40;
    uuid[8] = uuid[8] & 0x3F | 0x80;
    Ok(uuid)
}

/// Steps of `create`, in order. Tests fail or stop at each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateStep {
    CreateTmp,
    Write,
    SyncTmp,
    Link,
    RemoveTmp,
    SyncDir,
}

/// Creates a new database file holding `genesis`. The file appears at `path` complete or not at all.
pub fn create(path: &Path, genesis: &[u8]) -> Result<()> {
    create_with(path, genesis, |_| Ok(()))
}

fn create_with(
    path: &Path,
    genesis: &[u8],
    mut before: impl FnMut(CreateStep) -> io::Result<()>,
) -> Result<()> {
    let exists = |what| DbError::new(ErrorCode::AlreadyExists, format!("{what} already exists"));
    if entry(path)?.is_some() {
        return Err(exists("the database path"));
    }
    if entry(&wal_path(path))?.is_some() {
        return Err(exists("a WAL file for this database path"));
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!("{TMP_MARK}{:016x}", u64::from_le_bytes(random()?)));
    let tmp = PathBuf::from(tmp);

    before(CreateStep::CreateTmp)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let mut publish = || -> io::Result<()> {
        before(CreateStep::Write)?;
        file.write_all(genesis)?;
        before(CreateStep::SyncTmp)?;
        file.sync_all()?;
        before(CreateStep::Link)?;
        fs::hard_link(&tmp, path)
    };
    if let Err(e) = publish() {
        // Best effort: the original error matters more than a leftover file.
        let _ = fs::remove_file(&tmp);
        return Err(if e.kind() == io::ErrorKind::AlreadyExists {
            exists("the database path")
        } else {
            e.into()
        });
    }
    before(CreateStep::RemoveTmp)?;
    fs::remove_file(&tmp)?;
    before(CreateStep::SyncDir)?;
    File::open(parent(path))?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    const STEPS: [CreateStep; 6] = [
        CreateStep::CreateTmp,
        CreateStep::Write,
        CreateStep::SyncTmp,
        CreateStep::Link,
        CreateStep::RemoveTmp,
        CreateStep::SyncDir,
    ];

    fn temp_dir() -> PathBuf {
        let name = format!("tinysql-files-{:016x}", u64::from_le_bytes(random().unwrap()));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        dir
    }

    /// FP-01 to FP-05: an error or crash before any step never leaves a partial file at the path.
    #[test]
    fn interrupted_creation_is_all_or_nothing() {
        let genesis = vec![7u8; 8192];
        let stops = STEPS.iter().flat_map(|s| [(*s, false), (*s, true)]);
        for (stop, crash) in stops {
            let dir = temp_dir();
            let path = dir.join("a.tinydb");
            let before = |step| {
                if step != stop {
                    return Ok(());
                }
                // A panic skips all cleanup code, like a kill would.
                assert!(!crash, "simulated crash");
                Err(io::ErrorKind::StorageFull.into())
            };
            let result = catch_unwind(AssertUnwindSafe(|| create_with(&path, &genesis, before)));
            match result {
                Ok(r) => assert_eq!(r.unwrap_err().code, ErrorCode::NoSpace),
                Err(_) => assert!(crash),
            }
            let published = matches!(stop, CreateStep::RemoveTmp | CreateStep::SyncDir);
            assert_eq!(path.exists(), published, "{stop:?}");
            if published {
                assert_eq!(fs::read(&path).unwrap(), genesis);
            }
            let left = leftovers(&path).unwrap();
            if stop == CreateStep::RemoveTmp {
                let e = DiskFiles::open(&path, false).err().unwrap();
                assert_eq!(e.code, ErrorCode::UnsupportedPath);
                assert!(e.message.contains(left[0].file_name().unwrap().to_str().unwrap()), "{e}");
                fs::remove_file(&left[0]).unwrap();
            } else {
                let kept =
                    crash && matches!(stop, CreateStep::Write | CreateStep::SyncTmp | CreateStep::Link);
                assert_eq!(left.len(), usize::from(kept), "{stop:?}");
            }
            if published {
                DiskFiles::open(&path, false).unwrap();
            } else {
                create(&path, &genesis).unwrap();
            }
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// FP-06: another process creates the path at the last moment.
    #[test]
    fn creation_never_overwrites() {
        let dir = temp_dir();
        let path = dir.join("a.tinydb");
        let race = |step| if step == CreateStep::Link { fs::write(&path, b"theirs") } else { Ok(()) };
        let e = create_with(&path, b"ours", race).unwrap_err();
        assert_eq!(e.code, ErrorCode::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
        assert_eq!(leftovers(&path).unwrap().len(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn filesystem_names() {
        assert!(is_supported_filesystem(b"apfs") && is_supported_filesystem(b"ext4"));
        for name in [&b"nfs"[..], b"smbfs", b"afpfs", b"webdav", b"macfuse", b"hfs", b"other", b""] {
            assert!(!is_supported_filesystem(name));
        }
    }
}
