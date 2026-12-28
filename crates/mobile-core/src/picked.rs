// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::data::Platform;

const GONE: &str = "The file could not be read.";

/// A file the shell copied into the app's cache folder for one read; it goes with this.
pub(crate) struct Picked(PathBuf);

impl Picked {
    /// Refuses, and leaves alone, a file outside that folder.
    pub fn new<D: Platform>(path: &Path) -> Result<Picked, String> {
        let cache = D::cache_dir().and_then(|dir| dir.canonicalize().ok());
        let file = path.canonicalize().ok().filter(|file| file.is_file() && cache.is_some_and(|dir| file.starts_with(dir)));
        file.map(Picked).ok_or_else(|| GONE.to_owned())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn read(&self, max: u64) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        std::fs::File::open(&self.0).and_then(|file| file.take(max + 1).read_to_end(&mut bytes)).map_err(|_| GONE.to_owned())?;
        if bytes.len() as u64 > max { Err("The file is too large.".to_owned()) } else { Ok(bytes) }
    }
}

impl Drop for Picked {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Memory;

    #[test]
    fn a_picked_file_is_read_once_and_only_from_the_cache_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme.css");
        std::fs::write(&path, "abc").unwrap();
        let picked = Picked::new::<Memory>(&path).unwrap();
        assert_eq!((picked.read(3).unwrap(), picked.read(2).is_err()), (b"abc".to_vec(), true));
        drop(picked);
        assert!(!path.exists());
        let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(Picked::new::<Memory>(&outside).is_err());
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(Picked::new::<Memory>(&link).is_err(), "a link leads out of the folder");
        }
        assert!(outside.exists() && Picked::new::<Memory>(dir.path()).is_err());
    }
}
