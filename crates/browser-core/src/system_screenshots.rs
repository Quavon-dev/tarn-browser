// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Library's read-only list of the screenshots the system itself saved, for clients that offer it.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::prefs::Switch;

/// Reads another app's files, so it is off until the user turns it on.
pub const SHOW: Switch = Switch { key: "library_system_screenshots", default: false };

pub const MAX: usize = 50;

/// The switch's words, and what turning it on lets Tarn read.
pub const TITLE: &str = "Show system screenshots in the Library";
pub const NOTE: &str = "Lists the screenshots the system saved, newest first, on the Downloads page.";
pub const FOLDER_NOTE: &str = if cfg!(target_os = "macos") {
    "Tarn reads the folder macOS saves screenshots in, only the names and dates of files named like a screenshot, and never opens or changes them. macOS may ask to allow access to that folder."
} else if cfg!(windows) {
    "Tarn reads the folder Windows saves screenshots in, only the names and dates of files named like a screenshot, and never opens or changes them."
} else {
    "Tarn reads Pictures/Screenshots, only the names and dates of files named like a screenshot, and never opens or changes them."
};

const PREFIXES: [&str; 3] = ["Screenshot", "Screen Shot", "Bildschirmfoto"];
const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "heic", "tif", "tiff", "webp"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub path: PathBuf,
    pub name: String,
    pub modified_ms: i64,
}

/// What macOS, Windows, GNOME and KDE name a screenshot: "Screenshot 2026-12-07 at 10.11.12.png",
/// "Screenshot (12).png", "Screenshot from 2026-12-07 10-11-12.png", "Screenshot_20261207_101112.png".
pub fn is_system_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e))
        && PREFIXES.iter().any(|p| stem.strip_prefix(p).is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphabetic())))
}

/// Where the system saves screenshots: `configured`, which the platform reads from its own setting or known folder,
/// else the Desktop on macOS and Pictures/Screenshots elsewhere.
pub fn folder(configured: Option<PathBuf>) -> Option<PathBuf> {
    configured.or_else(|| {
        let home = std::env::home_dir()?;
        Some(if cfg!(target_os = "macos") { home.join("Desktop") } else { home.join("Pictures").join("Screenshots") })
    })
}

/// The newest `MAX` system screenshots directly in `dir`, newest first; links and folders are skipped.
pub fn list(dir: &Path) -> Vec<Shot> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut shots: Vec<Shot> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok().filter(|n| is_system_name(n))?;
            let modified = e.metadata().ok()?.modified().ok()?;
            let modified_ms = modified.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            Some(Shot { path: e.path(), name, modified_ms })
        })
        .collect();
    shots.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then_with(|| a.name.cmp(&b.name)));
    shots.truncate(MAX);
    shots
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn only_the_systems_own_screenshot_names_match() {
        for name in [
            "Screenshot 2026-12-07 at 10.11.12.png",
            "Screen Shot 2019-01-02 at 3.04.05 PM.png",
            "Screenshot (12).PNG",
            "Screenshot from 2026-12-07 10-11-12.png",
            "Screenshot_20261207_101112.jpg",
            "Bildschirmfoto 2026-12-07 um 10.11.12.heic",
            "Screenshot.png",
        ] {
            assert!(is_system_name(name), "{name}");
        }
        for name in [
            "Screenshots.png",
            "Screenshotter notes.png",
            "My Screenshot.png",
            "Screenshot 1.txt",
            "Screenshot 1",
            "Screen Recording 2026.mov",
            "photo.png",
            ".png",
        ] {
            assert!(!is_system_name(name), "{name}");
        }
    }

    #[test]
    fn lists_the_newest_matching_files_up_to_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let at = |secs: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + secs);
        for i in 0..MAX as u64 + 5 {
            let file = std::fs::File::create(dir.path().join(format!("Screenshot {i}.png"))).unwrap();
            file.set_modified(at(i)).unwrap();
        }
        std::fs::write(dir.path().join("notes.png"), b"").unwrap();
        std::fs::create_dir(dir.path().join("Screenshot dir.png")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("notes.png"), dir.path().join("Screenshot link.png")).unwrap();
        let shots = list(dir.path());
        assert_eq!(shots.len(), MAX);
        assert_eq!(shots[0].name, format!("Screenshot {}.png", MAX + 4));
        assert!(shots.windows(2).all(|w| w[0].modified_ms > w[1].modified_ms));
        assert!(shots.iter().all(|s| s.path.parent() == Some(dir.path()) && s.name != "Screenshot link.png"));
    }

    #[test]
    fn a_missing_folder_lists_nothing() {
        assert!(list(Path::new("/nonexistent/tarn-screenshots")).is_empty());
    }
}
