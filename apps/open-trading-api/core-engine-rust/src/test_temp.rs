use std::fs;
use std::io::ErrorKind;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct TestTempDir(PathBuf);

impl TestTempDir {
    pub(crate) fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        assert_eq!(
            Path::new(label).file_name(),
            Some(std::ffi::OsStr::new(label))
        );
        let base = std::env::temp_dir();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("{label}-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create test directory {}: {error}", path.display()),
            }
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        self.to_str().expect("test fixture path must be UTF-8")
    }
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
        // KIS reimport retirement bundles live next to their canonical root.
        // Removing only the root leaves `<root>-kis-reimport` behind.
        if let Some(name) = self.0.file_name().and_then(|name| name.to_str()) {
            let sibling = self.0.with_file_name(format!("{name}-kis-reimport"));
            if let Err(error) = fs::remove_dir_all(&sibling) {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("cannot remove test directory {}: {error}", sibling.display());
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
    let sibling;
    {
        let temporary = TestTempDir::new("test-temp-normal");
        path = PathBuf::from(temporary.as_str());
        sibling = temporary.with_file_name(format!(
            "{}-kis-reimport",
            temporary.file_name().unwrap().to_str().unwrap()
        ));
        fs::create_dir_all(&sibling).unwrap();
        fs::write(temporary.join("fixture"), b"fixture").unwrap();
    }
    assert!(!path.exists());
    assert!(!sibling.exists(), "retirement bundle sibling must not remain");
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
