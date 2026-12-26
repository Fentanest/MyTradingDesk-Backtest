use std::fs;
use std::io::ErrorKind;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Per-process random token so a fixture path cannot collide with a stale
/// directory from a recycled PID or be matched by another job's broad `/tmp`
/// label cleanup. The leading dot also keeps `/tmp/*` shell globs away.
fn process_token() -> u64 {
    static TOKEN: OnceLock<u64> = OnceLock::new();
    *TOKEN.get_or_init(|| {
        let mut bytes = [0u8; 8];
        let read = unsafe { libc::getrandom(bytes.as_mut_ptr().cast(), bytes.len(), 0) };
        if read == bytes.len() as isize {
            u64::from_ne_bytes(bytes)
        } else {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos() as u64);
            (u64::from(std::process::id()) << 32) ^ nanos
        }
    })
}

/// Shared isolated path for test data roots created outside `TestTempDir`.
pub(crate) fn unique_path(label: &str) -> PathBuf {
    assert_eq!(
        Path::new(label).file_name(),
        Some(std::ffi::OsStr::new(label))
    );
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        ".mtd-{:016x}-{label}-{}-{id}",
        process_token(),
        std::process::id()
    ))
}

pub(crate) struct TestTempDir(PathBuf);

impl TestTempDir {
    pub(crate) fn new(label: &str) -> Self {
        assert_eq!(
            Path::new(label).file_name(),
            Some(std::ffi::OsStr::new(label))
        );
        loop {
            let path = unique_path(label);
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create test directory {}: {error}", path.display()),
            }
        }
    }

    #[allow(dead_code)] // Included by standalone tools/n13_f4_harness.rs target too.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn as_str(&self) -> &str {
        self.to_str().expect("test fixture path must be UTF-8")
    }
}

/// Ordered relative path -> bytes snapshot of every regular file under `root`.
#[allow(dead_code)] // Included by standalone tools/n13_f4_harness.rs target too.
pub(crate) fn dir_tree_bytes(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(entries) = fs::read_dir(at) else {
            return;
        };
        let mut entries = entries
            .filter_map(std::result::Result::ok)
            .collect::<Vec<_>>();
        entries.sort_by_key(fs::DirEntry::path);
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.is_file() {
                out.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}

impl Deref for TestTempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestTempDir {
    fn as_ref(&self) -> &Path {
        self
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        // A period reset/retirement bundle is stored next to the data root, not
        // under it (candle_store/period_reset.rs bundle_root, matching the
        // kis_reimport sibling rule). The fixture name carries its PID and
        // atomic sequence, so this sibling belongs only to this root.
        let root = fs::canonicalize(&self.0).unwrap_or_else(|_| self.0.clone());
        if let Some(name) = root.file_name().and_then(|name| name.to_str()) {
            let sibling = root.with_file_name(format!("{name}-kis-reimport"));
            if let Err(error) = fs::remove_dir_all(&sibling) {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("cannot remove test sibling {}: {error}", sibling.display());
                }
            }
        }
        if let Err(error) = fs::remove_dir_all(&self.0) {
            if error.kind() != ErrorKind::NotFound {
                eprintln!("cannot remove test directory {}: {error}", self.display());
            }
        }
    }
}

#[test]
fn removes_fixture_on_normal_exit() {
    let path;
    {
        let temporary = TestTempDir::new("test-temp-normal");
        path = PathBuf::from(temporary.as_str());
        fs::write(temporary.join("fixture"), b"fixture").unwrap();
    }
    assert!(!path.exists());
}

#[test]
fn removes_fixture_on_panic() {
    let mut path = None;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let temporary = TestTempDir::new("test-temp-panic");
        path = Some(temporary.to_path_buf());
        fs::write(temporary.join("fixture"), b"fixture").unwrap();
        panic!("fixture assertion");
    }));
    assert!(result.is_err());
    assert!(!path.unwrap().exists());
}

#[test]
fn concurrent_fixtures_are_unique_and_drop_independently() {
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let start = barrier.clone();
    let worker = std::thread::spawn(move || {
        start.wait();
        TestTempDir::new("test-temp-parallel")
    });
    barrier.wait();
    let first = TestTempDir::new("test-temp-parallel");
    let second = worker.join().unwrap();
    let path = first.to_path_buf();
    assert_ne!(*first, *second);
    drop(first);
    assert!(!path.exists());
    assert!(second.is_dir());
}
