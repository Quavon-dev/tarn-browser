// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one-time move of the App Sandbox container's data to where the unsandboxed app keeps it
//! so existing profiles survive the switch to the unsandboxed app.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use store::Store;

pub const BUNDLE_ID: &str = "de.quavon.tarn";
/// The bundle ID of the sandboxed builds, whose container this moves out of.
pub const SANDBOXED_ID: &str = "dev.tarn.browser";
const MARKER: &str = "tarn-moved-out";
const APP_SUPPORT: &str = "Library/Application Support/Tarn";

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// No container, or its data was moved before.
    Nothing,
    /// Moved; these items were symbolic links in the container and stayed where they were.
    Moved(Vec<PathBuf>),
    /// Nothing was moved because this target exists already.
    TargetExists(PathBuf),
}

pub const MOVE_FAILED: &str = "Tarn could not move its data out of the App Sandbox container.";

/// Runs the move on the first unsandboxed start of a release build, before anything opens the
/// data; development bundles carry the same bundle ID and must not take an installed app's data.
/// `Ok` carries what kept data there. On an error nothing may start: that would create the targets,
/// so a later launch could never move the data.
pub fn at_start(bundle_id: Option<&str>, sandboxed: bool) -> Result<Option<String>, String> {
    let installed = crate::release_build() && !sandboxed && bundle_id == Some(BUNDLE_ID) && std::env::var_os("TARN_DATA_DIR").is_none();
    match std::env::home_dir().filter(|_| installed) {
        Some(home) => bring_home(&home),
        None => Ok(None),
    }
}

fn bring_home(home: &Path) -> Result<Option<String>, String> {
    // Two first starts at once would share the data out between them. A home that knows no locks
    // goes without.
    let _one_at_a_time = fs::File::open(home.join("Library")).ok().filter(|library| library.lock().is_ok());
    let again = "Fix the cause (a symbolic link or a folder Tarn cannot write) and open Tarn again; it quits without opening anything until then.";
    let moved = move_out(home);
    // The container goes first: website data in the new place would keep its profile there.
    if moved.is_ok()
        && let Err(e) = move_renamed(home)
    {
        return Err(format!("{e}\n\nWebsite data of an earlier Tarn is unchanged in ~/Library/WebKit/{SANDBOXED_ID}. {again}"));
    }
    match moved {
        Ok(Outcome::TargetExists(target)) => Ok(Some(format!(
            "Data of the sandboxed Tarn is still in ~/Library/Containers/{SANDBOXED_ID}: nothing was moved because {} exists.",
            target.display()
        ))),
        Ok(Outcome::Moved(skipped)) if !skipped.is_empty() => {
            let names: Vec<String> = skipped.iter().map(|p| p.display().to_string()).collect();
            Ok(Some(format!("Some data of the sandboxed Tarn stayed in its container because it is a symbolic link: {}.", names.join(", "))))
        }
        Ok(Outcome::Nothing | Outcome::Moved(_)) => Ok(None),
        Err(e) if e.get_ref().is_some_and(|e| e.is::<Halfway>()) => Err(format!(
            "{e}\n\nNo data was deleted. Some of it is in ~/{APP_SUPPORT} or ~/Library/WebKit/{BUNDLE_ID} already, and the rest is in ~/Library/Containers/{SANDBOXED_ID}. {again} The next start moves the rest."
        )),
        Err(e) => Err(format!("{e}\n\nYour data is unchanged in ~/Library/Containers/{SANDBOXED_ID}. {again}")),
    }
}

/// Why the move stopped, where moving back failed too.
#[derive(Debug)]
struct Halfway(String);

impl std::fmt::Display for Halfway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Halfway {}

/// Moves the container's data below `home` item by item, or nothing at all. An error means the
/// container is as it was, unless it is `Halfway`. One cut short goes on at the next start, so the
/// marker comes last.
pub fn move_out(home: &Path) -> io::Result<Outcome> {
    let relative = format!("Library/Containers/{SANDBOXED_ID}/Data");
    let container = home.join(&relative);
    if !real_dir(home, &relative) || fs::symlink_metadata(container.join(MARKER)).is_ok() {
        return Ok(Outcome::Nothing);
    }
    // WebKit keeps its data in `~/Library/WebKit` inside a container and in a folder named after
    // the bundle outside one (`engine::data_store`).
    let candidates = [(APP_SUPPORT, APP_SUPPORT.to_owned()), ("Library/WebKit", format!("Library/WebKit/{BUNDLE_ID}"))];
    let skipped: Vec<PathBuf> =
        candidates.iter().map(|(from, _)| container.join(from)).filter(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink())).collect();
    let items: Vec<(PathBuf, PathBuf)> =
        candidates.into_iter().filter(|(from, _)| real_dir(&container, from)).map(|(from, to)| (container.join(from), home.join(to))).collect();
    if let Some((_, to)) = items.iter().find(|(_, to)| fs::symlink_metadata(to).is_ok()) {
        return Ok(Outcome::TargetExists(to.clone()));
    }
    // The sandboxed app never makes a Chromium profile; one in the container was put there.
    if fs::symlink_metadata(container.join(APP_SUPPORT).join("Chromium")).is_ok() {
        return Err(io::Error::other("the container holds a Chromium profile no sandboxed Tarn made"));
    }
    // A link the sandbox kept inside the container would be followed once the app runs without it.
    for (from, _) in &items {
        if let Some(link) = find_link(from)? {
            return Err(io::Error::other(format!("{} is a symbolic link", link.display())));
        }
    }
    // A rename within one volume needs no free space; across volumes it would be a copy.
    let volume = fs::metadata(&container)?.dev();
    for (_, to) in &items {
        if to.ancestors().find_map(|a| fs::metadata(a).ok()).is_none_or(|m| m.dev() != volume) {
            return Err(io::Error::other(format!("{} is on another volume", to.display())));
        }
    }
    let mut moved = Vec::new();
    for (from, to) in &items {
        if let Err(e) = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::rename(from, to)) {
            return Err(move_back(&moved, e));
        }
        moved.push((from, to));
    }
    if let Err(e) = move_download_paths(home, &container) {
        return Err(move_back(&moved, e));
    }
    // Without it the next start finds nothing left to move and tries to write it again.
    fs::write(container.join(MARKER), b"").ok();
    Ok(Outcome::Moved(skipped))
}

/// Renames the WebKit data that builds with the bundle ID `dev.tarn.browser` kept outside a
/// container to the current bundle ID's folder, unless that exists already.
pub fn move_renamed(home: &Path) -> io::Result<bool> {
    let from = format!("Library/WebKit/{SANDBOXED_ID}");
    let to = home.join(format!("Library/WebKit/{BUNDLE_ID}"));
    if !real_dir(home, &from) || fs::symlink_metadata(&to).is_ok() {
        return Ok(false);
    }
    fs::rename(home.join(from), to)?;
    Ok(true)
}

/// Whether `rel` below `root` is a directory reached without following a symbolic link.
fn real_dir(root: &Path, rel: &str) -> bool {
    let mut path = root.to_path_buf();
    Path::new(rel).components().all(|c| {
        path.push(c);
        fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir())
    })
}

fn find_link(dir: &Path) -> io::Result<Option<PathBuf>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Ok(Some(entry.path()));
        }
        if kind.is_dir()
            && let Some(link) = find_link(&entry.path())?
        {
            return Ok(Some(link));
        }
    }
    Ok(None)
}

fn move_back(moved: &[(&PathBuf, &PathBuf)], error: io::Error) -> io::Error {
    let failed: Vec<io::Error> = moved.iter().rev().filter_map(|(from, to)| fs::rename(to, from).err()).collect();
    match failed.first() {
        Some(back) => io::Error::other(Halfway(format!("{error}; moving back failed: {back}"))),
        None => error,
    }
}

/// Paths the sandboxed app stored point into the container's home, where `Downloads` and the
/// other user folders are links to the real ones.
fn move_download_paths(home: &Path, container: &Path) -> io::Result<()> {
    let dir = home.join(APP_SUPPORT);
    if !dir.join("tarn.db").is_file() {
        return Ok(());
    }
    Store::open(&dir)
        .and_then(|store| store.move_download_paths(&container.to_string_lossy(), &home.to_string_lossy()))
        .map(drop)
        .map_err(|e| io::Error::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    const CONTAINER: &str = "Library/Containers/dev.tarn.browser/Data";

    fn seed(home: &Path) -> PathBuf {
        let container = home.join(CONTAINER);
        let data = container.join(APP_SUPPORT);
        fs::create_dir_all(data.join("filters")).unwrap();
        fs::write(data.join("filters/bundle"), "lists").unwrap();
        let store = Store::open(&data).unwrap();
        let profile = store.create_profile("P", "uuid", false).unwrap();
        store.add_download(profile.id, "https://a/", &container.join("Downloads/a.zip").to_string_lossy(), "done", 1).unwrap();
        store.add_download(profile.id, "https://b/", &format!("{}2/b.zip", container.display()), "done", 2).unwrap();
        fs::create_dir_all(container.join("Library/WebKit/WebsiteDataStore/uuid")).unwrap();
        fs::write(container.join("Library/WebKit/WebsiteDataStore/uuid/cookies"), "c").unwrap();
        fs::create_dir_all(home.join("Downloads")).unwrap();
        symlink(home.join("Downloads"), container.join("Downloads")).unwrap();
        container
    }

    fn paths(home: &Path) -> Vec<String> {
        let store = Store::open(&home.join(APP_SUPPORT)).unwrap();
        let profile = store.profiles().unwrap()[0].id;
        store.downloads(profile).unwrap().into_iter().map(|d| d.path).collect()
    }

    #[test]
    fn moves_each_item_once_and_rewrites_paths_into_it() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        assert_eq!(move_out(home).unwrap(), Outcome::Moved(Vec::new()));
        assert_eq!(fs::read_to_string(home.join(APP_SUPPORT).join("filters/bundle")).unwrap(), "lists");
        assert!(home.join("Library/WebKit/de.quavon.tarn/WebsiteDataStore/uuid/cookies").is_file());
        assert!(!container.join(APP_SUPPORT).exists() && !container.join("Library/WebKit").exists());
        assert!(fs::symlink_metadata(container.join("Downloads")).unwrap().is_symlink(), "user folder links stay");
        assert_eq!(
            paths(home),
            [format!("{}2/b.zip", container.display()), home.join("Downloads/a.zip").to_string_lossy().into_owned()],
            "only paths inside the container's home change"
        );
        assert!(container.join(MARKER).is_file());

        fs::create_dir_all(container.join("Library/WebKit/new")).unwrap();
        assert_eq!(move_out(home).unwrap(), Outcome::Nothing, "the marker keeps it from running again");
        assert!(container.join("Library/WebKit/new").is_dir());
    }

    #[test]
    fn symbolic_links_are_neither_followed_nor_moved() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        let elsewhere = home.join("elsewhere");
        fs::rename(container.join("Library/WebKit"), &elsewhere).unwrap();
        symlink(&elsewhere, container.join("Library/WebKit")).unwrap();
        assert_eq!(move_out(home).unwrap(), Outcome::Moved(vec![container.join("Library/WebKit")]));
        assert!(fs::symlink_metadata(container.join("Library/WebKit")).unwrap().is_symlink());
        assert!(elsewhere.join("WebsiteDataStore/uuid/cookies").is_file());
        assert!(!home.join("Library/WebKit/de.quavon.tarn").exists());
        assert!(home.join("Downloads").is_dir() && fs::read_dir(home.join("Downloads")).unwrap().next().is_none());
    }

    #[test]
    fn a_link_inside_an_item_moves_nothing() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        symlink(home.join("Downloads"), container.join("Library/WebKit/WebsiteDataStore/uuid/link")).unwrap();
        assert!(move_out(home).is_err());
        fs::remove_file(container.join("Library/WebKit/WebsiteDataStore/uuid/link")).unwrap();
        fs::create_dir(container.join(APP_SUPPORT).join("Chromium")).unwrap();
        assert!(move_out(home).is_err(), "a Chromium profile in the container is refused");
        assert!(container.join(APP_SUPPORT).join("tarn.db").is_file());
        assert!(!home.join(APP_SUPPORT).exists() && !home.join("Library/WebKit").exists());
        assert!(!container.join(MARKER).exists());
    }

    #[test]
    fn an_existing_target_moves_nothing() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        let target = home.join("Library/WebKit/de.quavon.tarn");
        fs::create_dir_all(&target).unwrap();
        assert_eq!(move_out(home).unwrap(), Outcome::TargetExists(target));
        assert!(container.join(APP_SUPPORT).join("tarn.db").is_file());
        assert!(!home.join(APP_SUPPORT).exists());
        assert!(!container.join(MARKER).exists());
    }

    #[test]
    fn a_move_cut_short_goes_on_at_the_next_start() {
        for first in [true, false] {
            let home = tempfile::tempdir().unwrap();
            let home = home.path();
            let container = seed(home);
            fs::create_dir_all(home.join("Library/Application Support")).unwrap();
            fs::rename(container.join(APP_SUPPORT), home.join(APP_SUPPORT)).unwrap();
            if !first {
                fs::create_dir_all(home.join("Library/WebKit")).unwrap();
                fs::rename(container.join("Library/WebKit"), home.join("Library/WebKit/de.quavon.tarn")).unwrap();
            }
            assert_eq!(bring_home(home), Ok(None));
            assert!(home.join("Library/WebKit/de.quavon.tarn/WebsiteDataStore/uuid/cookies").is_file());
            assert_eq!(paths(home)[1], home.join("Downloads/a.zip").to_string_lossy());
            assert!(container.join(MARKER).is_file());
        }
    }

    #[test]
    fn a_failure_that_cannot_be_undone_says_where_the_data_is() {
        let home = tempfile::tempdir().unwrap();
        let (from, to) = (home.path().join("from"), home.path().join("to"));
        fs::create_dir_all(from.join("full")).unwrap();
        fs::create_dir(&to).unwrap();
        let (back, there) = (home.path().join("back"), home.path().join("there"));
        fs::create_dir(&there).unwrap();
        let error = move_back(&[(&back, &there), (&from, &to)], io::Error::other("first"));
        assert!(error.get_ref().unwrap().is::<Halfway>() && error.to_string().starts_with("first; moving back failed"));
        assert!(back.is_dir(), "the others still go back");
    }

    #[test]
    fn website_data_of_the_old_bundle_id_does_not_keep_the_containers_profile_there() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        let old = home.join("Library/WebKit/dev.tarn.browser");
        fs::create_dir_all(&old).unwrap();
        assert_eq!(bring_home(home), Ok(None));
        assert!(home.join(APP_SUPPORT).join("tarn.db").is_file() && !container.join(APP_SUPPORT).exists());
        assert!(home.join("Library/WebKit/de.quavon.tarn/WebsiteDataStore/uuid/cookies").is_file());
        assert!(old.is_dir(), "the container's data wins, the other stays");
    }

    #[test]
    fn a_folder_tarn_cannot_write_moves_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        let webkit = home.join("Library/WebKit");
        fs::create_dir(&webkit).unwrap();
        fs::set_permissions(&webkit, fs::Permissions::from_mode(0o500)).unwrap();
        let refused = bring_home(home);
        fs::set_permissions(&webkit, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(refused.is_err_and(|e| e.contains("Your data is unchanged")));
        assert!(container.join(APP_SUPPORT).join("tarn.db").is_file() && !home.join(APP_SUPPORT).exists());
        assert_eq!(bring_home(home), Ok(None), "and all of it once it can");
    }

    #[test]
    fn two_starts_at_once_move_everything_once() {
        for _ in 0..20 {
            let home = tempfile::tempdir().unwrap();
            let home = home.path();
            seed(home);
            let gate = std::sync::Barrier::new(2);
            let start = || {
                gate.wait();
                bring_home(home)
            };
            let (a, b) = std::thread::scope(|s| {
                let (a, b) = (s.spawn(start), s.spawn(start));
                (a.join().unwrap(), b.join().unwrap())
            });
            assert_eq!((a, b), (Ok(None), Ok(None)));
            assert!(home.join(APP_SUPPORT).join("tarn.db").is_file());
            assert!(home.join("Library/WebKit/de.quavon.tarn/WebsiteDataStore/uuid/cookies").is_file());
        }
    }

    #[test]
    fn a_failure_on_the_second_item_moves_the_first_back() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let container = seed(home);
        fs::write(home.join("Library/WebKit"), "not a folder").unwrap();
        assert!(move_out(home).is_err());
        assert!(container.join(APP_SUPPORT).join("filters/bundle").is_file());
        assert!(!home.join(APP_SUPPORT).exists());
        assert!(container.join("Library/WebKit/WebsiteDataStore/uuid/cookies").is_file());
        assert!(!container.join(MARKER).exists(), "a failed move runs again next time");
    }

    #[test]
    fn webkit_data_of_the_old_bundle_id_moves_once_and_never_over_newer_data() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let old = home.join("Library/WebKit/dev.tarn.browser/WebsiteDataStore");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("cookies"), "c").unwrap();
        assert!(move_renamed(home).unwrap());
        assert!(home.join("Library/WebKit/de.quavon.tarn/WebsiteDataStore/cookies").is_file());
        assert!(!move_renamed(home).unwrap());
        fs::create_dir_all(&old).unwrap();
        assert!(!move_renamed(home).unwrap(), "the current folder wins");
        assert!(old.is_dir());
    }

    #[test]
    fn a_start_says_what_stayed_and_stops_where_the_move_failed() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        assert_eq!(bring_home(home), Ok(None));
        let container = seed(home);
        let link = container.join("Library/WebKit/WebsiteDataStore/uuid/link");
        symlink(home, &link).unwrap();
        assert!(bring_home(home).is_err_and(|e| e.contains("link is a symbolic link") && e.contains("Your data is unchanged")));
        fs::remove_file(link).unwrap();
        fs::create_dir_all(home.join(APP_SUPPORT)).unwrap();
        assert!(bring_home(home).unwrap().is_some_and(|kept| kept.contains("nothing was moved")));
        fs::remove_dir(home.join(APP_SUPPORT)).unwrap();
        assert_eq!(bring_home(home), Ok(None));
        assert!(home.join(APP_SUPPORT).join("tarn.db").is_file());
        assert_eq!(at_start(Some("de.quavon.tarn.dev"), false), Ok(None), "another build leaves an installed app's data alone");
    }

    #[test]
    fn no_container_is_nothing_to_do() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(move_out(home.path()).unwrap(), Outcome::Nothing);
        assert!(!home.path().join(APP_SUPPORT).exists());
    }
}
