// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sync through a folder the user picks (threat model S19). Each device writes one encrypted file,
//! `<device id>.tarnsync`, and reads the others'; whatever syncs that folder (iCloud Drive, Google
//! Drive, Dropbox, OneDrive, Syncthing) carries the files. Tarn connects to nobody.

use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ::sync::{KdfParams, SALT_LEN, Snapshot, SyncError};
use sha2::{Digest, Sha256};
use store::{Id, Store};

pub use ::sync::{MAX_FILE_LEN, SyncKey};

pub const EXTENSION: &str = ".tarnsync";
/// How long a deletion is remembered: a device away for longer brings deleted items back.
pub const TOMBSTONE_DAYS: i64 = 90;
/// How often a desktop shell compares the folder's [`FsDir::stamp`] and the profile's revision with
/// the last round's, and how often it runs a round when neither changed.
pub const CHECK_EVERY: Duration = Duration::from_secs(5);
pub const ROUND_EVERY: Duration = Duration::from_secs(60);

/// Whether a shell runs a round: never ran, the folder or the profile changed since the last one
/// (`(stamp, revision)`), or [`ROUND_EVERY`] passed.
pub fn due(last_run: Option<Instant>, seen: (u64, i64), now: (u64, i64)) -> bool {
    last_run.is_none_or(|at| at.elapsed() >= ROUND_EVERY) || seen != now
}

const PROFILE: &str = "sync_profile";
const FOLDER: &str = "sync_folder";
const DEVICE: &str = "sync_device";
const SEQ: &str = "sync_seq";
const WRITTEN: &str = "sync_written";
const LAST: &str = "sync_last";
const PEER: &str = "sync_peer:";

/// The synced folder, wherever it lives: a path on desktop, a platform grant on mobile.
pub trait SyncDir {
    /// File names in the folder.
    fn list(&self) -> io::Result<Vec<String>>;
    fn read(&self, name: &str) -> io::Result<Vec<u8>>;
    /// Replaces `name` whole or not at all, so a reader never sees half a file; on Android a
    /// documents provider that cannot rename is the exception (threat model S19).
    fn write_atomic(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
}

/// A folder on a local disk, kept in sync by another app.
pub struct FsDir(pub PathBuf);

impl FsDir {
    /// Changes when a sync file in the folder appears, goes, or is rewritten; opens no file, so a
    /// cloud drive downloads nothing for it.
    pub fn stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut entries: Vec<_> = std::fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(EXTENSION))
            .map(|e| (e.file_name(), e.metadata().ok().map(|m| (m.len(), m.modified().ok(), inode(&m)))))
            .collect();
        entries.sort();
        let mut hasher = std::hash::DefaultHasher::new();
        entries.hash(&mut hasher);
        hasher.finish()
    }
}

/// Each atomic write renames a new file in, so its inode changes even where a change time is coarse.
#[cfg(unix)]
fn inode(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(meta)
}

#[cfg(not(unix))]
fn inode(_: &std::fs::Metadata) -> u64 {
    0
}

impl SyncDir for FsDir {
    fn list(&self) -> io::Result<Vec<String>> {
        std::fs::read_dir(&self.0)?.map(|e| Ok(e?.file_name().to_string_lossy().into_owned())).collect()
    }

    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let path = self.0.join(name);
        let not_file = || io::Error::new(io::ErrorKind::InvalidData, "not a file");
        if !std::fs::symlink_metadata(&path)?.is_file() {
            return Err(not_file());
        }
        // Whoever shares the folder could swap a link in after the check above.
        let file = crate::ext_package::no_follow(false).open(&path)?;
        if !file.metadata()?.is_file() {
            return Err(not_file());
        }
        // Windows opens a cloud drive's placeholder, itself a reparse point, only by following it;
        // the file followed must then be the entry itself, never a link swapped in.
        #[cfg(windows)]
        {
            let entry = crate::ext_package::no_follow(true).open(&path)?;
            let id = |f: &std::fs::File| winapi_util::file::information(f).map(|i| (i.volume_serial_number(), i.file_index()));
            if entry.metadata()?.is_symlink() || id(&entry)? != id(&file)? {
                return Err(not_file());
            }
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_LEN as u64 + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn write_atomic(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let tmp = self.0.join(format!(".{name}.tmp"));
        // Whoever shares the folder could plant a link here: remove the entry, then create it
        // exclusively, which never follows a link.
        match std::fs::remove_file(&tmp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        fill_and_rename(file, &tmp, &self.0.join(name), bytes)
    }
}

/// Writes `file`, just created at `tmp`, and moves it to `to`; `tmp` is gone either way.
pub(crate) fn fill_and_rename(mut file: std::fs::File, tmp: &Path, to: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let written = written.and_then(|()| std::fs::rename(tmp, to));
    if written.is_err() {
        std::fs::remove_file(tmp).ok();
    }
    written
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Store(store::Error),
    Sync(SyncError),
    /// A private profile never syncs.
    Private,
    /// Joining needs a file from another device in the folder.
    NoSet,
    /// The folder holds files that this key cannot open: another set or another passphrase.
    OtherSet,
    /// The folder holds more sync files of other sets than joining tries.
    Crowded,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "The sync folder could not be used: {e}"),
            Error::Store(e) => write!(f, "Profile data could not be read or saved: {e}"),
            Error::Sync(SyncError::Decrypt) => f.write_str("The passphrase is wrong, or a sync file was changed."),
            Error::Sync(SyncError::TooMany | SyncError::TooLong | SyncError::TooLarge) => f.write_str("There is too much to sync."),
            Error::Sync(e) => write!(f, "A sync file could not be read ({e:?})."),
            Error::Private => f.write_str("A private profile does not sync."),
            Error::NoSet => f.write_str("This folder has no sync files yet. Start a new sync set instead."),
            Error::OtherSet => f.write_str("This folder already holds a sync set. Join it with its passphrase, or pick an empty folder."),
            Error::Crowded => f.write_str("This folder holds sync files of several sets. Remove the ones you do not know, or pick another folder."),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<store::Error> for Error {
    fn from(e: store::Error) -> Self {
        Error::Store(e)
    }
}

impl From<SyncError> for Error {
    fn from(e: SyncError) -> Self {
        Error::Sync(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub profile: Id,
    /// What the shell needs to reach the folder again: a path, or a platform grant.
    pub folder: String,
}

/// Off by default: on only once the user turned it on with [`enable`].
pub fn config(store: &Store) -> Option<Config> {
    let profile = store.setting(PROFILE).ok()??.parse().ok()?;
    Some(Config { profile, folder: store.setting(FOLDER).ok()??.to_owned() })
}

/// When this device last finished a sync, in milliseconds since the epoch.
pub fn last_synced(store: &Store) -> Option<i64> {
    store.setting(LAST).ok()??.parse().ok()
}

/// Secret-store account of this data folder's key, beside the AI token's: one per device id, so a
/// second data folder (a test run) never replaces the key of the first.
pub fn key_account(store: &Store) -> Result<String> {
    Ok(format!("sync-key-{}", device(store)?))
}

fn device(store: &Store) -> Result<String> {
    if let Some(id) = store.setting(DEVICE)? {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    store.set_setting(DEVICE, &id)?;
    Ok(id)
}

fn number(store: &Store, key: &str) -> Result<u64> {
    Ok(store.setting(key)?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

/// Peer files in `dir`: `<device id>.tarnsync` with a well-formed id other than `own`.
fn peers(dir: &dyn SyncDir, own: &str) -> Result<Vec<(String, String)>> {
    let mut names: Vec<(String, String)> = dir
        .list()?
        .into_iter()
        .filter_map(|name| {
            let id = name.strip_suffix(EXTENSION)?.to_owned();
            let ok = id.len() == 32 && id != own && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            ok.then_some((name, id))
        })
        .collect();
    names.sort();
    Ok(names)
}

pub const ABOUT: &str = "Spaces, folders, pinned tabs, tiles, bookmarks and Shield levels sync through a folder that iCloud Drive, Google Drive, Dropbox, OneDrive or Syncthing keeps in sync. Each device writes one file there, encrypted with your passphrase; Tarn itself connects to nobody. The folder's provider sees an encrypted file per device, its size and when it changes.";
pub const NEVER: &str =
    "History, passwords, cookies, site data and private spaces never sync. The passphrase is not stored; the key made from it stays on this device.";

/// "Last synced 5 min ago", or that this device has not synced yet.
pub fn status_line(store: &Store, now: i64) -> String {
    match last_synced(store).map(|at| crate::library::ago(store, at, now)) {
        None => "Not synced yet".into(),
        Some(ago) if ago == "Just now" => "Last synced just now".into(),
        Some(ago) => format!("Last synced {ago}"),
    }
}

/// Shortest passphrase for a new set: the file sits with a cloud provider, open to guessing offline.
pub const MIN_PASSPHRASE: usize = 12;

/// What is wrong with a new set's passphrase and its confirmation, if anything.
pub fn passphrase_problem(passphrase: &str, confirmation: &str) -> Option<&'static str> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        Some("Use a passphrase of at least 12 characters.")
    } else if passphrase != confirmation {
        Some("The two passphrases differ.")
    } else {
        None
    }
}

/// Folders of cloud drives found under `home`, each with a `Tarn` folder inside it to sync through.
pub fn suggested_folders(home: &std::path::Path) -> Vec<(&'static str, PathBuf)> {
    let mut found = Vec::new();
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if icloud.is_dir() {
        found.push(("iCloud Drive", icloud.join("Tarn")));
    }
    let drives = std::fs::read_dir(home.join("Library/CloudStorage")).into_iter().flatten().flatten();
    if let Some(google) = drives.map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("GoogleDrive-"))).min() {
        found.extend(google_drive(&google).map(|dir| ("Google Drive", dir)));
    }
    let windows_drive = PathBuf::from("G:\\My Drive");
    if cfg!(windows) && windows_drive.is_dir() {
        found.push(("Google Drive", windows_drive.join("Tarn")));
    }
    let windows_icloud = cfg!(windows).then_some(("iCloud Drive", "iCloudDrive"));
    for (name, dir) in [("Dropbox", "Dropbox"), ("OneDrive", "OneDrive")].into_iter().chain(windows_icloud) {
        if home.join(dir).is_dir() {
            found.push((name, home.join(dir).join("Tarn")));
        }
    }
    found
}

/// The `Tarn` folder in a Google Drive root: in "My Drive", which Google Drive names in the
/// system's language, so otherwise in the root's only visible folder. Shared drives and other
/// computers sit beside it, so with several none is guessed.
fn google_drive(root: &Path) -> Option<PathBuf> {
    let english = root.join("My Drive");
    if english.is_dir() {
        return Some(english.join("Tarn"));
    }
    let mut visible = std::fs::read_dir(root).ok()?.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.') && e.path().is_dir());
    let only = visible.next()?;
    visible.next().is_none().then(|| only.path().join("Tarn"))
}

/// A key for a new sync set. Runs Argon2id: call it off the UI thread.
pub fn new_key(passphrase: &str) -> Result<SyncKey> {
    Ok(SyncKey::derive(passphrase, SyncKey::new_salt()?, KdfParams::DEFAULT)?)
}

/// Whether a file failed to open because it is no sync file at all, so joining or starting a set
/// passes it over.
fn not_sync_file(e: SyncError) -> bool {
    matches!(e, SyncError::BadMagic | SyncError::Truncated)
}

/// How many different salts and KDF parameters joining tries, each with one Argon2id run, before it
/// takes the folder for another set: whoever shares the folder could plant many.
const MAX_JOIN_HEADERS: usize = 4;

/// The key of the set in `dir`, from a peer file's salt and KDF parameters, checked by opening that
/// file. Runs Argon2id: call it off the UI thread. A file that is no sync file is passed over.
pub fn join_key(store: &Store, dir: &dyn SyncDir, passphrase: &str) -> Result<SyncKey> {
    join_key_with(store, dir, &mut |params, salt| SyncKey::derive(passphrase, salt, params))
}

fn join_key_with(
    store: &Store,
    dir: &dyn SyncDir,
    derive: &mut dyn FnMut(KdfParams, [u8; SALT_LEN]) -> std::result::Result<SyncKey, SyncError>,
) -> Result<SyncKey> {
    let mut keys: Vec<((KdfParams, [u8; SALT_LEN]), SyncKey)> = Vec::new();
    let mut tried = 0;
    let mut error = Error::NoSet;
    for (name, _) in peers(dir, &device(store)?)? {
        let Ok(bytes) = dir.read(&name) else { continue };
        let header = match ::sync::header_kdf(&bytes) {
            Ok(header) => header,
            Err(e) => {
                if !not_sync_file(e) {
                    error = e.into();
                }
                continue;
            }
        };
        let ix = match keys.iter().position(|(h, _)| *h == header) {
            Some(ix) => ix,
            None if tried == MAX_JOIN_HEADERS => return Err(Error::Crowded),
            None => {
                tried += 1;
                let Ok(key) = derive(header.0, header.1) else { continue };
                keys.push((header, key));
                keys.len() - 1
            }
        };
        match ::sync::open_with_key(&bytes, &keys[ix].1) {
            Ok(_) => return Ok(keys.swap_remove(ix).1),
            Err(e) => error = e.into(),
        }
    }
    Err(error)
}

/// Turns sync on for `profile` through `dir`, then syncs once. Refused when the folder holds sync
/// files `key` cannot open, so a new set never forks an existing one. The caller keeps the key in the
/// platform's secret store under [`key_account`] ([`SyncKey::export`]).
pub fn enable(store: &Store, dir: &dyn SyncDir, profile: Id, folder: &str, key: &SyncKey) -> Result<Report> {
    if store.profile(profile)?.is_private {
        return Err(Error::Private);
    }
    let own = device(store)?;
    for (name, _) in peers(dir, &own)? {
        match ::sync::open_with_key(&dir.read(&name)?, key) {
            Err(SyncError::KeyMismatch | SyncError::Decrypt) => return Err(Error::OtherSet),
            Err(e) if !not_sync_file(e) => return Err(e.into()),
            _ => {}
        }
    }
    store.sync_claim_ids(profile)?;
    store.set_setting(PROFILE, &profile.to_string())?;
    store.set_setting(FOLDER, folder)?;
    store.delete_setting(WRITTEN)?;
    run(store, dir, key)
}

/// Turns sync off. Local data stays as it is; the caller deletes the stored key.
pub fn disable(store: &Store) -> Result<()> {
    for key in [PROFILE, FOLDER, WRITTEN, LAST] {
        store.delete_setting(key)?;
    }
    Ok(())
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Something from another device was applied: reload what shows the profile.
    pub changed: bool,
    /// Peer files left out: unreadable, tampered with, from another set, or older than one seen before.
    pub refused: usize,
    /// The profile's Shield level or a per-site level changed: the shell rereads them ([`crate::Core::refresh_levels`]).
    pub levels: bool,
    /// [`Store::sync_revision`] read before this device's file was made: a later one means a change it missed.
    pub revision: i64,
}

fn levels(store: &Store, profile: Id) -> Result<(shield::ShieldLevel, Vec<(String, shield::ShieldLevel)>)> {
    let mut overrides = store.site_overrides(profile)?;
    overrides.sort();
    Ok((store.profile(profile)?.shield_level, overrides))
}

/// Sync stops when the profile it syncs is deleted or reset, so a reset is not undone from the
/// other devices' files. The shell then deletes the key ([`stale_key`]).
pub fn forget_profile(store: &Store, profile: Id) {
    if config(store).is_some_and(|c| c.profile == profile) {
        disable(store).ok();
    }
}

/// The secret-store account whose key the shell deletes, and forgets in memory, when it holds a
/// key while sync is off: after [`forget_profile`] turned it off.
pub fn stale_key(store: &Store, holds_key: bool) -> Option<String> {
    (holds_key && config(store).is_none()).then(|| key_account(store).ok()).flatten()
}

/// Cleans a peer's text as a space file's is checked (`space_share`) and clears a live folder
/// source this device would not accept from the user. Icons and colours are drawn only from the
/// known ones, so an unknown one shows the default.
fn tidy(mut peer: Snapshot) -> Snapshot {
    use crate::space_share::tidy as text;
    use engine::view_policy::MAX_TITLE;
    for s in &mut peer.spaces {
        s.name = text(&s.name, crate::space_card::MAX_NAME);
    }
    for f in &mut peer.folders {
        f.name = text(&f.name, MAX_TITLE);
        if crate::live_folder::Source::parse(&f.live_source).is_none_or(|source| source.url().as_str() != f.live_source) {
            f.live_source.clear();
        }
    }
    for t in &mut peer.tabs {
        t.title = text(&t.title, MAX_TITLE);
    }
    for b in &mut peer.bookmarks {
        b.title = text(&b.title, MAX_TITLE);
    }
    peer
}

/// One round: merges every peer file this key opens into the profile, then writes this device's
/// file when its content changed or the file is missing. Does nothing while sync is off.
pub fn run(store: &Store, dir: &dyn SyncDir, key: &SyncKey) -> Result<Report> {
    let Some(config) = config(store) else { return Ok(Report::default()) };
    if store.profile(config.profile)?.is_private {
        return Err(Error::Private);
    }
    let own = device(store)?;
    let mut merged = store.sync_snapshot(config.profile, &own)?;
    let mut report = Report::default();
    let mut seen = Vec::new();
    for (name, id) in peers(dir, &own)? {
        let last = number(store, &format!("{PEER}{id}"))?;
        let peer = dir
            .read(&name)
            .ok()
            .and_then(|bytes| ::sync::open_with_key(&bytes, key).ok())
            .and_then(|snapshot| ::sync::validate(snapshot).ok())
            .filter(|snapshot| snapshot.device == id && snapshot.seq >= last)
            .map(tidy);
        match peer {
            Some(peer) => {
                seen.push((id, peer.seq));
                merged = ::sync::merge(merged, peer);
            }
            None => report.refused += 1,
        }
    }
    let before = levels(store, config.profile)?;
    report.changed = store.sync_apply(config.profile, &own, &merged)?;
    report.levels = levels(store, config.profile)? != before;
    for (id, seq) in seen {
        store.set_setting(&format!("{PEER}{id}"), &seq.to_string())?;
    }
    let now = crate::now();
    store.forget_sync_tombstones(now - TOMBSTONE_DAYS * 24 * 60 * 60 * 1000)?;

    report.revision = store.sync_revision()?;
    let mut out = ::sync::validate(store.sync_snapshot(config.profile, &own)?)?;
    let digest: String = Sha256::digest(serde_json::to_vec(&out).unwrap_or_default()).iter().map(|b| format!("{b:02x}")).collect();
    let name = format!("{own}{EXTENSION}");
    if store.setting(WRITTEN)?.as_deref() != Some(digest.as_str()) || !dir.list()?.contains(&name) {
        out.seq = number(store, SEQ)? + 1;
        dir.write_atomic(&name, &::sync::seal_with_key(&out, key)?)?;
        store.set_setting(SEQ, &out.seq.to_string())?;
        store.set_setting(WRITTEN, &digest)?;
    }
    store.set_setting(LAST, &now.to_string())?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::TabKind;

    /// Argon2id at its lowest accepted cost is slow in debug builds; a fixed key costs nothing.
    fn key(byte: u8) -> SyncKey {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let params = [KdfParams::MIN.memory_kib, KdfParams::MIN.iterations, KdfParams::MIN.parallelism].map(u32::to_le_bytes).concat();
        SyncKey::import(&format!("{}{}{}", hex(&[byte; 32]), hex(&[1; 16]), hex(&params))).unwrap()
    }

    fn device() -> (Store, Id) {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", &uuid::Uuid::new_v4().to_string(), false).unwrap();
        (store, profile.id)
    }

    fn names(store: &Store, profile: Id) -> Vec<String> {
        let mut names: Vec<String> = store.spaces(profile).unwrap().into_iter().map(|s| s.name).collect();
        names.sort();
        names
    }

    #[test]
    fn a_profile_synced_after_another_gets_the_items_that_one_shared() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let (a, first) = device();
        let second = a.create_profile("Q", &uuid::Uuid::new_v4().to_string(), false).unwrap().id;
        let work = a.create_space(first, "Work", "").unwrap();
        a.create_tab(work.id, TabKind::Pinned, None, "https://a.test/", "A").unwrap();
        a.add_bookmark(first, None, Some("https://b.test/"), "B", 1).unwrap();
        enable(&a, &dir, first, "folder", &key(1)).unwrap();
        let (b, pb) = device();
        enable(&b, &dir, pb, "folder", &key(1)).unwrap();
        disable(&a).unwrap();
        enable(&a, &dir, second, "folder", &key(1)).unwrap();
        assert_eq!(names(&a, second), ["Work"]);
        let copy = a.spaces(second).unwrap().remove(0);
        assert_eq!(a.tabs(copy.id).unwrap().len(), 1);
        assert_eq!(a.bookmarks(second).unwrap().len(), 1);
        assert_eq!(names(&a, first), ["Work"], "the first profile keeps its own");
        assert_eq!(a.bookmarks(first).unwrap().len(), 1);
    }

    #[test]
    fn two_devices_converge_through_one_folder() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let (a, pa) = device();
        let (b, pb) = device();
        let work = a.create_space(pa, "Work", "").unwrap();
        a.create_tab(work.id, TabKind::Pinned, None, "https://a.test/", "A").unwrap();
        a.add_bookmark(pa, None, Some("https://b.test/"), "B", 1).unwrap();
        b.create_space(pb, "Home", "").unwrap();

        assert!(run(&a, &dir, &key(1)).unwrap() == Report::default(), "off until enabled");
        assert!(dir.list().unwrap().is_empty());
        enable(&a, &dir, pa, "folder", &key(1)).unwrap();
        assert!(matches!(enable(&b, &dir, pb, "folder", &key(2)), Err(Error::OtherSet)));
        assert!(config(&b).is_none());
        enable(&b, &dir, pb, "folder", &key(1)).unwrap();
        run(&a, &dir, &key(1)).unwrap();

        assert_eq!(names(&a, pa), ["Home", "Work"]);
        assert_eq!(names(&a, pa), names(&b, pb));
        let b_work = b.spaces(pb).unwrap().into_iter().find(|s| s.name == "Work").unwrap();
        assert_eq!(b.tabs(b_work.id).unwrap()[0].pinned_url.as_deref(), Some("https://a.test/"));
        assert_eq!(b.bookmarks(pb).unwrap()[0].title, "B");

        b.delete_space(b_work.id).unwrap();
        run(&b, &dir, &key(1)).unwrap();
        let applied = run(&a, &dir, &key(1)).unwrap();
        assert!(applied.changed);
        assert_eq!(applied.revision, a.sync_revision().unwrap(), "what a round applied is no change of its own");
        assert_eq!(names(&a, pa), ["Home"]);
        assert!(!run(&a, &dir, &key(1)).unwrap().changed);

        disable(&a).unwrap();
        assert!(config(&a).is_none());
        assert_eq!(names(&a, pa), ["Home"], "turning off keeps local data");
    }

    #[test]
    fn tampered_rolled_back_and_renamed_files_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let (a, pa) = device();
        let (b, pb) = device();
        enable(&b, &dir, pb, "folder", &key(1)).unwrap();
        enable(&a, &dir, pa, "folder", &key(1)).unwrap();
        let file = format!("{}{EXTENSION}", a.setting(DEVICE).unwrap().unwrap());
        let old = dir.read(&file).unwrap();

        a.create_space(pa, "New", "").unwrap();
        run(&a, &dir, &key(1)).unwrap();
        assert!(run(&b, &dir, &key(1)).unwrap().refused == 0);

        dir.write_atomic(&file, &old).unwrap();
        assert_eq!(run(&b, &dir, &key(1)).unwrap().refused, 1, "an older file from a device is a rollback");

        let mut tampered = dir.read(&file).unwrap();
        *tampered.last_mut().unwrap() ^= 1;
        dir.write_atomic(&file, &tampered).unwrap();
        assert_eq!(run(&b, &dir, &key(1)).unwrap().refused, 1);

        dir.write_atomic(&format!("{}{EXTENSION}", "c".repeat(32)), &old).unwrap();
        assert_eq!(run(&b, &dir, &key(1)).unwrap().refused, 2, "a file under another device's name");
    }

    #[test]
    fn a_url_nav_policy_refuses_is_dropped() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let (a, pa) = device();
        let (b, pb) = device();
        let space = a.create_space(pa, "S", "").unwrap();
        a.create_tab(space.id, TabKind::Pinned, None, "javascript:alert(1)", "X").unwrap();
        a.create_tab(space.id, TabKind::Pinned, None, "https://ok.test/", "Ok").unwrap();
        a.add_bookmark(pa, None, Some("file:///etc/passwd"), "F", 1).unwrap();
        enable(&a, &dir, pa, "folder", &key(1)).unwrap();
        enable(&b, &dir, pb, "folder", &key(1)).unwrap();
        let s = b.spaces(pb).unwrap().into_iter().find(|s| s.name == "S").unwrap();
        let urls: Vec<_> = b.tabs(s.id).unwrap().into_iter().map(|t| t.url).collect();
        assert_eq!(urls, ["https://ok.test/"]);
        assert!(b.bookmarks(pb).unwrap().is_empty());
    }

    #[test]
    fn passphrases_and_suggestions() {
        assert!(passphrase_problem("short", "short").is_some());
        assert!(passphrase_problem("long enough phrase", "long enough phrase!").is_some());
        assert_eq!(passphrase_problem("long enough phrase", "long enough phrase"), None);
        let home = tempfile::tempdir().unwrap();
        assert!(suggested_folders(home.path()).is_empty());
        std::fs::create_dir_all(home.path().join("Library/Mobile Documents/com~apple~CloudDocs")).unwrap();
        let google = home.path().join("Library/CloudStorage/GoogleDrive-a@example.com");
        std::fs::create_dir_all(google.join("My Drive")).unwrap();
        std::fs::create_dir_all(home.path().join("iCloudDrive")).unwrap();
        let names: Vec<_> = suggested_folders(home.path()).into_iter().map(|(n, p)| (n, p.ends_with("Tarn"))).collect();
        let windows: &[_] = if cfg!(windows) { &[("iCloud Drive", true)] } else { &[] };
        assert_eq!(names, [&[("iCloud Drive", true), ("Google Drive", true)], windows].concat());
    }

    #[test]
    fn google_drive_is_found_under_its_localised_name_and_never_guessed() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(google_drive(root.path()), None, "no folder to sync in");
        std::fs::create_dir_all(root.path().join(".shortcut-targets-by-id")).unwrap();
        std::fs::create_dir_all(root.path().join("Meine Ablage")).unwrap();
        assert_eq!(google_drive(root.path()), Some(root.path().join("Meine Ablage").join("Tarn")));
        std::fs::create_dir_all(root.path().join("Geteilte Ablagen")).unwrap();
        assert_eq!(google_drive(root.path()), None, "two folders: the user chooses");
        std::fs::create_dir_all(root.path().join("My Drive")).unwrap();
        assert_eq!(google_drive(root.path()), Some(root.path().join("My Drive").join("Tarn")));
    }

    #[test]
    fn the_stamp_follows_sync_files_only() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let empty = dir.stamp();
        std::fs::write(folder.path().join("notes.txt"), b"x").unwrap();
        assert_eq!(dir.stamp(), empty);
        dir.write_atomic(&format!("{}{EXTENSION}", "a".repeat(32)), b"one").unwrap();
        let one = dir.stamp();
        assert_ne!(one, empty);
        dir.write_atomic(&format!("{}{EXTENSION}", "a".repeat(32)), b"three").unwrap();
        assert_ne!(dir.stamp(), one);
    }

    #[test]
    fn a_round_is_due_on_any_change_or_after_a_while() {
        let now = std::time::Instant::now();
        assert!(due(None, (1, 1), (1, 1)));
        assert!(!due(Some(now), (1, 1), (1, 1)));
        assert!(due(Some(now), (1, 1), (2, 1)), "another device wrote");
        assert!(due(Some(now), (1, 1), (1, 2)), "this device changed");
        if let Some(earlier) = now.checked_sub(ROUND_EVERY) {
            assert!(due(Some(earlier), (1, 1), (1, 1)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_planted_link_is_never_written_through() {
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(outside.path(), b"keep").unwrap();
        std::os::unix::fs::symlink(outside.path(), folder.path().join(".x.tarnsync.tmp")).unwrap();
        FsDir(folder.path().to_owned()).write_atomic("x.tarnsync", b"new").unwrap();
        assert_eq!(std::fs::read(outside.path()).unwrap(), b"keep");
        assert_eq!(std::fs::read(folder.path().join("x.tarnsync")).unwrap(), b"new");
        std::os::unix::fs::symlink(outside.path(), folder.path().join("y.tarnsync")).unwrap();
        assert!(FsDir(folder.path().to_owned()).read("y.tarnsync").is_err());
        assert_eq!(FsDir(folder.path().to_owned()).read("x.tarnsync").unwrap(), b"new");
    }

    #[test]
    fn a_write_that_fails_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("x.tarnsync/full")).unwrap();
        assert!(FsDir(folder.path().to_owned()).write_atomic("x.tarnsync", b"new").is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn joining_tries_a_few_salts_only() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let params = [KdfParams::MIN.memory_kib, KdfParams::MIN.iterations, KdfParams::MIN.parallelism].map(u32::to_le_bytes).concat();
        let salted = |salt: u8| SyncKey::import(&format!("{}{}{}", hex(&[salt; 32]), hex(&[salt; SALT_LEN]), hex(&params))).unwrap();
        let plant = |n: u8| {
            let file = ::sync::seal_with_key(&Snapshot::default(), &salted(n)).unwrap();
            dir.write_atomic(&format!("{}{EXTENSION}", hex(&[n; 16])), &file).unwrap();
        };
        let (store, _) = device();
        let mut runs = 0;
        let mut join = |dir: &FsDir| {
            join_key_with(&store, dir, &mut |_, salt| {
                runs += 1;
                Ok(if salt[0] == MAX_JOIN_HEADERS as u8 { salted(salt[0]) } else { salted(0xee) })
            })
        };
        for n in 1..=MAX_JOIN_HEADERS as u8 {
            plant(n);
        }
        assert_eq!(join(&dir).unwrap().export(), salted(MAX_JOIN_HEADERS as u8).export(), "the last salt still tried");
        plant(0);
        assert!(matches!(join(&dir), Err(Error::Crowded)), "one salt too many");
        assert_eq!(runs, 2 * MAX_JOIN_HEADERS);
    }

    #[test]
    fn a_file_that_is_no_sync_file_blocks_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        dir.write_atomic(&format!("{}{EXTENSION}", "0".repeat(32)), b"not a sync file").unwrap();
        let (a, pa) = device();
        assert!(matches!(join_key(&a, &dir, "passphrase"), Err(Error::NoSet)));
        let salt = SyncKey::new_salt().unwrap();
        let first = SyncKey::derive("long enough phrase", salt, KdfParams::MIN).unwrap();
        enable(&a, &dir, pa, "folder", &first).unwrap();
        let (b, _) = device();
        assert!(matches!(join_key(&b, &dir, "another phrase"), Err(Error::Sync(SyncError::Decrypt))));
        assert_eq!(join_key(&b, &dir, "long enough phrase").unwrap().export(), first.export());

        let mut newer = dir.read(&format!("{}{EXTENSION}", a.setting(DEVICE).unwrap().unwrap())).unwrap();
        newer[8] = 2;
        let newer_folder = tempfile::tempdir().unwrap();
        let newer_dir = FsDir(newer_folder.path().to_owned());
        newer_dir.write_atomic(&format!("{}{EXTENSION}", "e".repeat(32)), &newer).unwrap();
        let (c, pc) = device();
        assert!(matches!(enable(&c, &newer_dir, pc, "folder", &first), Err(Error::Sync(SyncError::UnsupportedVersion))), "a newer Tarn's file is a sync file");
        assert!(matches!(join_key(&c, &newer_dir, "long enough phrase"), Err(Error::Sync(SyncError::UnsupportedVersion))));
    }

    #[test]
    fn peer_text_is_cleaned_and_unknown_sources_cleared() {
        let meta = ::sync::Meta { updated_at: 1, device: "a".repeat(32), deleted: false };
        let id = "1".repeat(32);
        let peer = Snapshot {
            spaces: vec![::sync::Space {
                id: id.clone(),
                name: "Wo\u{202e}rk\u{0007}".into(),
                icon: String::new(),
                color: String::new(),
                position: 0,
                meta: meta.clone(),
            }],
            folders: ["javascript:x", "https://feed.test/rss"]
                .map(|source| ::sync::Folder {
                    id: id.clone(),
                    space: id.clone(),
                    parent: None,
                    name: "F".into(),
                    live_source: source.into(),
                    position: 0,
                    meta: meta.clone(),
                })
                .into(),
            tabs: vec![::sync::Tab {
                id: id.clone(),
                space: id,
                folder: None,
                kind: ::sync::TabKind::Pinned,
                url: "https://a.test/".into(),
                title: "A\u{200b}\nB".into(),
                position: 0,
                meta,
            }],
            ..Snapshot::default()
        };
        let out = tidy(peer);
        assert_eq!(out.spaces[0].name, "Work");
        assert_eq!(out.folders[0].live_source, "");
        assert_eq!(out.folders[1].live_source, "https://feed.test/rss");
        assert_eq!(out.tabs[0].title, "A B");
    }

    #[test]
    fn levels_are_reported_and_reset_or_deleted_profiles_stop_syncing() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let (a, pa) = device();
        let (b, pb) = device();
        enable(&a, &dir, pa, "folder", &key(1)).unwrap();
        enable(&b, &dir, pb, "folder", &key(1)).unwrap();
        a.set_site_override(pa, "a.test", Some(shield::ShieldLevel::Strict)).unwrap();
        run(&a, &dir, &key(1)).unwrap();
        assert!(run(&b, &dir, &key(1)).unwrap().levels);
        assert!(!run(&b, &dir, &key(1)).unwrap().levels);

        b.create_profile("Other", "u2", false).unwrap();
        forget_profile(&b, pb + 1);
        assert!(config(&b).is_some(), "another profile leaves sync on");
        assert_eq!(stale_key(&b, true), None);
        assert!(crate::profiles::delete(&b, pb).is_some());
        assert!(config(&b).is_none(), "deleting the synced profile turns sync off");
        assert_eq!(stale_key(&b, true), Some(key_account(&b).unwrap()), "the shell deletes the key it holds");
        assert_eq!(stale_key(&b, false), None);
        assert_ne!(key_account(&a).unwrap(), key_account(&b).unwrap());
    }

    #[test]
    fn private_profiles_and_empty_folders() {
        let folder = tempfile::tempdir().unwrap();
        let dir = FsDir(folder.path().to_owned());
        let store = Store::open_in_memory().unwrap();
        let private = store.create_profile("P", "u", true).unwrap();
        assert!(matches!(enable(&store, &dir, private.id, "folder", &key(1)), Err(Error::Private)));
        assert!(matches!(join_key(&store, &dir, "x"), Err(Error::NoSet)));
    }
}
