// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files a page passes through on its way to a printer or a PDF. They stand in a folder of this
//! run's own in the session's runtime folder, which is in memory and the user's alone; without one
//! there are none.

use std::fs::File;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

const NAME: &str = "tarn-pages-";

/// This run's folder, locked for as long as it is in use.
static FOLDER: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);

/// A new path for one page, whose file goes with it.
pub struct Page(PathBuf);

impl Page {
    pub fn new() -> Option<Page> {
        let mut folder = FOLDER.lock().unwrap_or_else(PoisonError::into_inner);
        if folder.as_ref().is_none_or(|(dir, _)| !dir.is_dir()) {
            *folder = Some(create(&runtime()?)?);
        }
        folder.as_ref().map(|(dir, _)| Page(dir.join(format!("{}.pdf", uuid::Uuid::new_v4().simple()))))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn runtime() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|dir| dir.is_absolute())
}

fn create(root: &Path) -> Option<(PathBuf, File)> {
    let dir = root.join(format!("{NAME}{}", uuid::Uuid::new_v4().simple()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    let held = File::open(&dir).ok()?;
    held.try_lock().ok()?;
    Some((dir, held))
}

/// Removes what a run that ended without `clear` left behind.
pub fn sweep() {
    if let Some(root) = runtime() {
        sweep_in(&root);
    }
}

fn sweep_in(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(NAME) && entry.file_type().is_ok_and(|t| t.is_dir());
        if ours && File::open(entry.path()).is_ok_and(|dir| dir.try_lock().is_ok()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Removes this run's folder and all in it, as Tarn quits.
pub fn clear() {
    if let Some((dir, _held)) = FOLDER.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_runs_folder_is_the_users_alone_and_goes_once_nobody_holds_it() {
        let root = tempfile::tempdir().unwrap();
        let (dir, held) = create(root.path()).unwrap();
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::write(dir.join("page.pdf"), "page").unwrap();
        let other = root.path().join("other");
        std::fs::create_dir(&other).unwrap();
        sweep_in(root.path());
        assert!(dir.join("page.pdf").exists(), "another running Tarn keeps its folder");
        drop(held);
        sweep_in(root.path());
        assert!(!dir.exists() && other.exists());
        assert!(create(&root.path().join("missing")).is_none(), "no folder is made up where the session has none");
    }

    #[test]
    fn a_pages_file_goes_with_it() {
        let root = tempfile::tempdir().unwrap();
        let page = Page(root.path().join("page.pdf"));
        std::fs::write(page.path(), "page").unwrap();
        drop(page);
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
    }
}
