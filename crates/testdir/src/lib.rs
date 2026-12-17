//! A folder for one test: made empty under the system's temp folder, named for what made it, the test and the process,
//! and removed with everything in it when the value is dropped, at the end of the test, passed or failed.
//!
//! What it promises: two tests of one run never share a folder as long as their names differ, a folder left by an
//! earlier run with the same process id is emptied first, and the path is the folder's real one (no symbolic link in
//! it), so a test may compare it with what a program it runs resolves.
//!
//! What it does not do: keep a folder to look at after a failure. `keep` hands the path over and leaves it.

use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A folder for one test; see the crate's top.
#[derive(Debug)]
pub struct TestDir(Option<PathBuf>);

impl TestDir {
    /// `std::env::temp_dir()/WHAT-NAME-PID`, empty. Panics where it cannot be made: a test cannot go on without it.
    pub fn new(what: &str, name: &str) -> TestDir {
        let dir = std::env::temp_dir().join(format!("{what}-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("making {}: {e}", dir.display()));
        let real = std::fs::canonicalize(&dir).unwrap_or(dir);
        TestDir(Some(real))
    }

    pub fn path(&self) -> &Path {
        self.0
            .as_deref()
            .expect("a TestDir has its path until it is dropped or kept")
    }

    /// The path, with the folder left in place when the value goes.
    pub fn keep(mut self) -> PathBuf {
        self.0.take().expect("a TestDir is kept once")
    }
}

impl Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        self.path()
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_there_empty_while_held_and_gone_after() {
        let path = {
            let d = TestDir::new("testdir", "held");
            assert!(d.is_dir() && std::fs::read_dir(&*d).unwrap().next().is_none());
            std::fs::write(d.join("a"), "x").unwrap();
            std::fs::create_dir(d.join("b")).unwrap();
            d.to_path_buf()
        };
        assert!(!path.exists());
    }

    #[test]
    fn a_folder_left_from_before_is_emptied_and_one_kept_stays() {
        let kept = TestDir::new("testdir", "again").keep();
        std::fs::write(kept.join("old"), "x").unwrap();
        let d = TestDir::new("testdir", "again");
        assert!(!d.join("old").exists());
        drop(d);
        assert!(!kept.exists());
    }
}
