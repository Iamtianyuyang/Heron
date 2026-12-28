use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// An owned test directory whose cleanup failures are visible to the test.
pub struct TestDir(PathBuf);

impl TestDir {
    pub fn new(prefix: &str) -> io::Result<Self> {
        let dir = tempfile::Builder::new().prefix(prefix).tempdir()?;
        Ok(Self(dir.keep()))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    fn remove(&self) -> io::Result<()> {
        // Windows can keep SQLite and index files busy briefly after shutdown.
        let deadline = Instant::now() + Duration::from_secs(5);
        while let Err(error) = fs::remove_dir_all(self.path()) {
            if error.kind() == io::ErrorKind::NotFound && !self.path().try_exists()? {
                return Ok(());
            }
            if !cfg!(windows) || Instant::now() >= deadline {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        if let Err(error) = self.remove() {
            if std::thread::panicking() {
                eprintln!("failed to remove test directory {:?}: {error}", self.path());
            } else {
                panic!("failed to remove test directory {:?}: {error}", self.path());
            }
        }
    }
}
