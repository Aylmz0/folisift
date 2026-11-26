//! Interprocess artifact locks and crash-safe atomic file replacement.
//!
//! Lock files are never removed: unlinking a lock file can let two processes
//! lock different inodes for the same logical artifact. Writers always acquire
//! the guide lock before a source lock.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Result, io as core_io};

const LOCK_DIR: &str = "data/.artifact-locks";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// An exclusive interprocess lock held for the lifetime of this value.
#[derive(Debug)]
pub struct ArtifactLock {
    file: File,
    path: PathBuf,
}

impl ArtifactLock {
    /// Acquire the guide-level lock used by `visual-audit.json` and candidate
    /// index transactions.
    pub fn guide(guide_dir: &Path) -> Result<Self> {
        acquire(&guide_dir.join(LOCK_DIR).join("visual-audit.lock"))
    }

    /// Acquire one source's candidate lock. Callers must hold the guide lock
    /// first; [`ArtifactLocks`] enforces that ordering.
    pub fn source(guide_dir: &Path, source_id: &str) -> Result<Self> {
        let key = safe_lock_key(source_id);
        let hash = fnv1a(source_id.as_bytes());
        acquire(
            &guide_dir
                .join(LOCK_DIR)
                .join(format!("visual-candidates-{key}-{hash:016x}.lock")),
        )
    }

    /// Acquire locks in the canonical guide -> source order.
    pub fn guide_and_source(guide_dir: &Path, source_id: &str) -> Result<ArtifactLocks> {
        let guide = Self::guide(guide_dir)?;
        let source = Self::source(guide_dir, source_id)?;
        Ok(ArtifactLocks { guide, source })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ArtifactLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// Guide and source locks acquired in the only supported order.
#[derive(Debug)]
pub struct ArtifactLocks {
    pub guide: ArtifactLock,
    pub source: ArtifactLock,
}

fn acquire(path: &Path) -> Result<ArtifactLock> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| core_io(parent, error))?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| core_io(path, error))?;
    file.lock().map_err(|error| core_io(path, error))?;
    Ok(ArtifactLock {
        file,
        path: path.to_path_buf(),
    })
}

fn safe_lock_key(source_id: &str) -> String {
    let mut key = source_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .take(48)
        .collect::<String>();
    key.retain(|character| character != '-');
    if key.is_empty() {
        key.push_str("source");
    }
    key
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Write a complete file, fsync it, atomically rename it over the destination,
/// then fsync the parent directory. A failed pre-rename write leaves the
/// original destination untouched.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent).map_err(|error| core_io(parent, error))?;
    }
    let directory = parent.unwrap_or_else(|| Path::new("."));
    let name = path.file_name().ok_or_else(|| {
        core_io(
            path,
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact path has no file name",
            ),
        )
    })?;
    let (temporary, mut file) = create_temporary(directory, name)?;
    let mut cleanup = TemporaryCleanup {
        path: temporary.clone(),
        armed: true,
    };
    file.write_all(bytes)
        .map_err(|error| core_io(&temporary, error))?;
    file.sync_all()
        .map_err(|error| core_io(&temporary, error))?;
    drop(file);
    std::fs::rename(&temporary, path).map_err(|error| core_io(path, error))?;
    cleanup.armed = false;
    fsync_directory(directory).map_err(|error| core_io(directory, error))?;
    Ok(())
}

fn create_temporary(directory: &Path, name: &std::ffi::OsStr) -> Result<(PathBuf, File)> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = name.to_string_lossy();
    for _ in 0..128 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(
            ".{name}.{}.{timestamp}.{counter}.tmp",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(core_io(&temporary, error)),
        }
    }
    Err(core_io(
        directory,
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate a unique artifact temporary file",
        ),
    ))
}

/// Fsync a directory after creating or renaming artifacts inside it.
pub fn sync_directory(path: &Path) -> Result<()> {
    fsync_directory(path).map_err(|error| core_io(path, error))
}

#[cfg(unix)]
fn fsync_directory(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn fsync_directory(_path: &Path) -> io::Result<()> {
    Ok(())
}

struct TemporaryCleanup {
    path: PathBuf,
    armed: bool,
}

impl Drop for TemporaryCleanup {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::TryLockError;
    use std::process::Command;
    use std::thread;

    #[test]
    fn atomic_write_replaces_the_destination_and_cleans_temporaries() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("artifact.json");
        atomic_write(&path, b"old").expect("first write");
        atomic_write(&path, b"new").expect("replacement");
        assert_eq!(std::fs::read(&path).expect("read"), b"new");
        assert!(
            std::fs::read_dir(directory.path())
                .expect("read dir")
                .all(|entry| !entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".tmp"))
        );
    }

    #[test]
    fn failed_rename_leaves_the_original_destination_intact() {
        let directory = tempfile::tempdir().expect("tempdir");
        let original = directory.path().join("artifact");
        std::fs::create_dir(&original).expect("directory");
        std::fs::write(original.join("keep"), b"original").expect("original");
        assert!(atomic_write(&original, b"replacement").is_err());
        assert_eq!(
            std::fs::read(original.join("keep")).expect("read original"),
            b"original"
        );
        assert!(
            std::fs::read_dir(directory.path())
                .expect("read dir")
                .all(|entry| !entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".tmp"))
        );
    }

    #[test]
    fn guide_and_source_locks_exclude_other_handles() {
        let directory = tempfile::tempdir().expect("tempdir");
        let locks = ArtifactLock::guide_and_source(directory.path(), "PD0").expect("locks");
        for path in [locks.guide.path(), locks.source.path()] {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
                .expect("open lock");
            assert!(matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
        }
        let source_path = locks.source.path().to_path_buf();
        drop(locks.source);
        let source = OpenOptions::new()
            .read(true)
            .write(true)
            .open(source_path)
            .expect("reopen source lock");
        assert!(source.try_lock().is_ok());
    }

    #[test]
    fn concurrent_writers_never_observe_a_partial_file() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("artifact.json");
        let mut threads = Vec::new();
        for index in 0..12 {
            let path = path.clone();
            threads.push(thread::spawn(move || {
                let bytes = format!(r#"{{"writer":{index},"payload":"{}"}}"#, "x".repeat(8192));
                atomic_write(&path, bytes.as_bytes()).expect("atomic write");
            }));
        }
        for thread in threads {
            thread.join().expect("writer");
        }
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("valid JSON");
        assert!(
            value["payload"]
                .as_str()
                .is_some_and(|value| value.len() == 8192)
        );
    }

    #[test]
    fn multiprocess_counter_serializes_read_modify_write() {
        const CHILD_ENV: &str = "FOLISIFT_ARTIFACT_LOCK_TEST_DIR";
        if let Some(directory) = std::env::var_os(CHILD_ENV) {
            let directory = PathBuf::from(directory);
            let _lock = ArtifactLock::guide(&directory).expect("guide lock");
            let path = directory.join("counter");
            let current = std::fs::read_to_string(&path)
                .ok()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            atomic_write(&path, (current + 1).to_string().as_bytes()).expect("counter write");
            return;
        }

        let directory = tempfile::tempdir().expect("tempdir");
        let mut children = Vec::new();
        for _ in 0..6 {
            children.push(
                Command::new(std::env::current_exe().expect("test executable"))
                    .arg("--exact")
                    .arg("artifact_lock::tests::multiprocess_counter_serializes_read_modify_write")
                    .arg("--nocapture")
                    .env(CHILD_ENV, directory.path())
                    .spawn()
                    .expect("spawn child"),
            );
        }
        for mut child in children {
            assert!(child.wait().expect("child").success());
        }
        assert_eq!(
            std::fs::read_to_string(directory.path().join("counter")).expect("counter"),
            "6"
        );
    }
}
