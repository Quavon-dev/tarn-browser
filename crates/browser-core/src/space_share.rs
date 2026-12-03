// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A space shared as a `.tarnspace` file: its name, icon, colour, pinned folders and pinned tabs
//! (address and title), nothing else. The file is the only channel: Tarn sends it nowhere and a
//! later file of the same space updates the space it made. A file is untrusted input.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};

use engine::nav_policy::{self, Decision};
use serde::{Deserialize, Serialize};
use store::{Id, Store, TabKind};
use url::Url;

use crate::icon;
use crate::import::{Bookmark, Outcome, Pinned};
use crate::space_card::{MAX_NAME, custom_color, valid_name};
use crate::tabs::SpaceRef;
use crate::text::clean_title;
use crate::{Core, WebsiteData};

pub const EXTENSION: &str = "tarnspace";
const FORMAT: &str = "tarn-space";
const VERSION: u32 = 1;
const MAX_FILE: usize = 1024 * 1024;
/// Folders and pinned tabs together.
const MAX_ITEMS: usize = 2_000;
const MAX_DEPTH: usize = 8;
const MAX_URL: usize = 8 * 1024;
const MAX_COLOR_NAME: usize = 16;

pub const ADD: &str = "Add as New Space";
pub const UPDATE: &str = "Update Existing Space";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    version: u32,
    id: String,
    name: String,
    icon: String,
    color: String,
    items: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Item {
    Tab { title: String, url: String },
    Folder { name: String, items: Vec<Item> },
}

/// A checked space file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub items: Vec<Bookmark>,
}

impl Shared {
    /// Pinned tabs and folders, nested ones included.
    pub fn counts(&self) -> (usize, usize) {
        count(&self.items)
    }

    /// The confirmation's title and text; `existing` names the local space an earlier import of
    /// this file made, which an update changes.
    pub fn question(&self, profile: &str, existing: Option<&str>) -> (String, String) {
        let (tabs, folders) = count(&self.items);
        let plural = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let what = match folders {
            0 => plural(tabs, "pinned tab"),
            _ => format!("{} in {}", plural(tabs, "pinned tab"), plural(folders, "folder")),
        };
        let name = crate::text::bounded_title(&self.name);
        let profile = crate::text::bounded_title(profile);
        let detail = match existing {
            Some(local) => format!(
                "{what}. Updating your space “{}” in “{profile}” gives it this file's name, icon and colour, adds the pinned tabs and folders the file lists and removes the ones it no longer lists. Or add it as a new space.",
                crate::text::bounded_title(local)
            ),
            None => format!("{what}. It is added as a new space to the profile “{profile}”. Its pages load only when you open them."),
        };
        (format!("Import the space “{name}”?"), detail)
    }
}

fn count(items: &[Bookmark]) -> (usize, usize) {
    items.iter().fold((0, 0), |(tabs, folders), item| match item {
        Bookmark::Url { .. } => (tabs + 1, folders),
        Bookmark::Folder { children, .. } => {
            let (t, f) = count(children);
            (tabs + t, folders + 1 + f)
        }
    })
}

/// The file a shared space is saved as.
pub fn file_name(space: &str) -> String {
    let name = engine::downloads::sanitize_filename(&clean_title(space).replace(['/', '\\'], "-"));
    format!("{}.{EXTENSION}", if name.is_empty() { "Space" } else { &name })
}

/// The local `.tarnspace` file another app asked Tarn to open, if `arg` names one: a `file:` URL,
/// or an absolute path as Windows passes an opened file on the command line.
pub fn opened_file(arg: &str) -> Option<PathBuf> {
    let path = match Url::parse(arg) {
        Ok(url) if url.scheme() == "file" => url.to_file_path().ok().filter(|_| url.host_str().is_none_or(str::is_empty))?,
        _ => PathBuf::from(arg),
    };
    let local = path.is_absolute()
        && match path.components().next() {
            Some(Component::Prefix(p)) => matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
            _ => true,
        };
    (local && path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))).then_some(path)
}

/// Splits what another app handed Tarn into the space files to open and the links.
pub fn split_opened(args: Vec<String>) -> (Vec<PathBuf>, Vec<String>) {
    let (mut spaces, mut links) = (Vec::new(), Vec::new());
    for arg in args {
        match opened_file(&arg) {
            Some(path) => spaces.push(path),
            None => links.push(arg),
        }
    }
    (spaces, links)
}

/// The space file to open of those another app handed Tarn; several at once are refused with the
/// notice to show.
pub fn single(paths: &[PathBuf]) -> Result<Option<&Path>, &'static str> {
    match paths {
        [] => Ok(None),
        [path] => Ok(Some(path)),
        _ => Err("Open one space file at a time."),
    }
}

/// Reads a space file, at most `MAX_FILE` bytes of it.
pub fn read_file(path: &Path) -> Result<Shared, &'static str> {
    let mut bytes = Vec::new();
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return Err("Tarn could not read the file.");
    }
    let file = std::fs::File::open(path).map_err(|_| "Tarn could not read the file.")?;
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes).map_err(|_| "Tarn could not read the file.")?;
    read(&bytes)
}

/// Checks a space file: format and version, sizes, counts and nesting, names and titles without
/// control, bidi or invisible characters, a known icon and colour, and every address through the
/// gate synced tabs pass. Anything else refuses the whole file.
pub fn read(bytes: &[u8]) -> Result<Shared, &'static str> {
    const NOT: &str = "This is not a Tarn space file, or it is damaged.";
    if bytes.len() > MAX_FILE {
        return Err("The space file is too large.");
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| NOT)?;
    if file.format != FORMAT {
        return Err(NOT);
    }
    if file.version != VERSION {
        return Err("This space file was made by a newer Tarn.");
    }
    if file.id.len() != 32 || !file.id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(NOT);
    }
    let name = text(&file.name, MAX_NAME).and_then(|n| valid_name(n, [])).ok_or(NOT)?;
    if !(file.icon.is_empty() || icon::parse(&file.icon).is_some_and(|i| i.as_str() == file.icon)) || !color(&file.color) {
        return Err(NOT);
    }
    let mut left = MAX_ITEMS;
    let items = items(file.items, 1, &mut left)?;
    Ok(Shared { id: file.id, name, icon: file.icon, color: file.color, items })
}

fn items(items: Vec<Item>, depth: usize, left: &mut usize) -> Result<Vec<Bookmark>, &'static str> {
    const NOT: &str = "This space file holds something Tarn does not open.";
    if items.len() > *left {
        return Err("The space file holds too many tabs and folders.");
    }
    *left -= items.len();
    items
        .into_iter()
        .map(|item| match item {
            Item::Tab { title, url } => {
                let title = text(&title, engine::view_policy::MAX_TITLE).ok_or(NOT)?;
                Ok(Bookmark::Url { title: title.to_owned(), url: page(&url).ok_or(NOT)?.into() })
            }
            Item::Folder { .. } if depth > MAX_DEPTH => Err("The space file nests its folders too deeply."),
            Item::Folder { name, items: children } => {
                let name = text(&name, engine::view_policy::MAX_TITLE).ok_or(NOT)?;
                Ok(Bookmark::Folder { title: name.to_owned(), children: self::items(children, depth + 1, left)? })
            }
        })
        .collect()
}

/// `raw` when it is at most `max` characters with no control, bidi or invisible character.
fn text(raw: &str, max: usize) -> Option<&str> {
    let clean = raw.chars().all(|c| !c.is_control() && !store::is_invisible(c));
    (clean && raw.chars().count() <= max).then_some(raw)
}

/// The address a pinned tab may hold: one the sync gate allows, with no user name or password.
fn page(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok().filter(|u| raw.len() <= MAX_URL && u.as_str().len() <= MAX_URL)?;
    let allowed = nav_policy::decide(&url, nav_policy::Source::Sync) == Decision::Allow;
    (allowed && url.username().is_empty() && url.password().is_none()).then_some(url)
}

fn color(raw: &str) -> bool {
    raw.is_empty() || custom_color(raw).is_some_and(|c| c == raw) || (raw.len() <= MAX_COLOR_NAME && raw.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
}

/// Strips what `read` refuses from text written by Tarn itself.
pub(crate) fn tidy(raw: &str, max: usize) -> String {
    clean_title(&raw.chars().filter(|c| !store::is_invisible(*c)).collect::<String>()).chars().take(max).collect()
}

/// The file for `space`; a private or temporary space is never shared.
pub fn export(store: &Store, space: &SpaceRef) -> Result<String, &'static str> {
    const FAILED: &str = "Tarn could not read this space.";
    if space.private || store.temporary_space(space.space.id).is_ok() {
        return Err("A private space cannot be shared.");
    }
    let id = space.space.id;
    let mut share_id = store.space_share_id(id).map_err(|_| FAILED)?;
    if share_id.is_empty() {
        share_id = uuid::Uuid::new_v4().simple().to_string();
        store.set_space_share_id(id, &share_id).map_err(|_| FAILED)?;
    }
    let mut folders: HashMap<Option<Id>, Vec<store::Folder>> = HashMap::new();
    for f in store.folders(id).map_err(|_| FAILED)? {
        folders.entry(f.parent_id).or_default().push(f);
    }
    let mut tabs: HashMap<Option<Id>, Vec<store::Tab>> = HashMap::new();
    for t in store.tabs(id).map_err(|_| FAILED)?.into_iter().filter(|t| t.kind == TabKind::Pinned) {
        tabs.entry(t.folder_id).or_default().push(t);
    }
    let mut left = MAX_ITEMS;
    let items = tree(&folders, &tabs, None, 1, &mut left)?;
    let name = valid_name(&tidy(&space.space.name, MAX_NAME), []).unwrap_or_else(|| "Space".into());
    let icon = icon::parse(&space.space.icon).map_or("", |i| i.as_str()).to_owned();
    let color = Some(space.space.color.clone()).filter(|c| color(c)).unwrap_or_default();
    let file = File { format: FORMAT.into(), version: VERSION, id: share_id, name, icon, color, items };
    serde_json::to_string_pretty(&file).map_err(|_| FAILED)
}

fn tree(
    folders: &HashMap<Option<Id>, Vec<store::Folder>>,
    tabs: &HashMap<Option<Id>, Vec<store::Tab>>,
    parent: Option<Id>,
    depth: usize,
    left: &mut usize,
) -> Result<Vec<Item>, &'static str> {
    let mut out = Vec::new();
    for f in folders.get(&parent).into_iter().flatten() {
        if depth > MAX_DEPTH {
            return Err("This space nests its folders too deeply to be shared.");
        }
        let items = tree(folders, tabs, Some(f.id), depth + 1, left)?;
        out.push(Item::Folder { name: tidy(&f.name, engine::view_policy::MAX_TITLE), items });
    }
    for t in tabs.get(&parent).into_iter().flatten() {
        let Some(url) = page(pinned_url(t)) else { continue };
        let title = if t.custom_title.is_empty() { &t.title } else { &t.custom_title };
        out.push(Item::Tab { title: tidy(title, engine::view_policy::MAX_TITLE), url: url.into() });
    }
    *left = left.checked_sub(out.len()).ok_or("This space has too many pinned tabs and folders to be shared.")?;
    Ok(out)
}

fn pinned_url(t: &store::Tab) -> &str {
    t.pinned_url.as_deref().unwrap_or(&t.url)
}

/// The space, with its name, that the latest import of this file, or the share that made it,
/// left in `profile_id`.
pub fn existing(store: &Store, profile_id: Id, shared: &Shared) -> Option<(Id, String)> {
    let id = store.space_by_share_id(profile_id, &shared.id).ok().flatten()?;
    store.spaces(profile_id).ok()?.into_iter().find(|s| s.id == id).map(|s| (id, s.name))
}

/// The lasting profile an imported space goes to, with its name: the current space's.
pub fn target(model: &crate::tabs::Model, store: &Store) -> Option<(Id, String)> {
    let space = model.current_space().filter(|s| !s.private)?;
    Some((space.space.profile_id, store.profile(space.space.profile_id).ok()?.name))
}

impl<D: WebsiteData> Core<D> {
    /// Adds `shared` as a new space of the lasting profile `profile_id`, or with `update` makes
    /// that space, which `existing` found, match it: its name, icon and colour, and its pinned
    /// tabs and folders, which keeps the ones the file still lists and deletes the rest. Loose
    /// tabs stay. Returns the space.
    pub fn import_space(&self, profile_id: Id, shared: &Shared, update: Option<Id>) -> Result<Id, &'static str> {
        const FAILED: &str = "Tarn could not import the space.";
        self.import_target(false, profile_id).map_err(|_| "Spaces are imported only into a profile that keeps its data.")?;
        let disk = &self.disk;
        let spaces = disk.spaces(profile_id).map_err(|_| FAILED)?;
        let taken = |except: Option<Id>| spaces.iter().filter(move |s| Some(s.id) != except).map(|s| s.name.as_str());
        let numbered = |n: usize| {
            let suffix = format!(" {n}");
            let base: String = shared.name.chars().take(MAX_NAME - suffix.len()).collect();
            base.trim_end().to_owned() + &suffix
        };
        let name_for = |except| {
            let names = std::iter::once(shared.name.clone()).chain((2..100).map(numbered));
            names.filter_map(|n| valid_name(&n, taken(except))).next().unwrap_or_else(|| shared.name.clone())
        };
        disk.batch(|s| {
            let id = match update {
                Some(id) => {
                    if existing(s, profile_id, shared).map(|e| e.0) != Some(id) {
                        return Err(store::Error::Invalid("space"));
                    }
                    s.update_space(id, &name_for(Some(id)), &shared.color, &shared.icon)?;
                    id
                }
                None => {
                    let name = name_for(None);
                    let id = s.create_space(profile_id, &name, &shared.icon)?.id;
                    s.update_space(id, &name, &shared.color, &shared.icon)?;
                    s.set_space_share_id(id, &shared.id)?;
                    id
                }
            };
            let mut pinned = Pinned::of(s, id)?;
            pinned.add(s, None, &shared.items, &mut Outcome::default())?;
            if update.is_some() {
                // A pinned page no file can hold (a local file, an address with a password) was
                // never shared, so an update keeps it, and the folders that still hold something.
                // A live folder fills on this device from its source, so it stays with what it holds.
                let live: Vec<Id> = s.folders(id)?.into_iter().filter(|f| !f.live_source.is_empty()).map(|f| f.id).collect();
                let gone = |t: &store::Tab| {
                    t.kind == TabKind::Pinned
                        && !pinned.kept_tabs.contains(&t.id)
                        && page(pinned_url(t)).is_some()
                        && !t.folder_id.is_some_and(|f| live.contains(&f))
                };
                for tab in s.tabs(id)?.into_iter().filter(gone) {
                    s.delete_tab(tab.id)?;
                }
                loop {
                    let (folders, tabs) = (s.folders(id)?, s.tabs(id)?);
                    let holds = |f: &store::Folder| tabs.iter().any(|t| t.folder_id == Some(f.id)) || folders.iter().any(|c| c.parent_id == Some(f.id));
                    match folders.iter().find(|f| !pinned.kept_folders.contains(&f.id) && !live.contains(&f.id) && !holds(f)) {
                        Some(f) => s.delete_folder(f.id)?,
                        None => break,
                    }
                }
            }
            Ok(id)
        })
        .map_err(|_| FAILED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestCore;

    fn shared_of(core: &TestCore, space: Id) -> String {
        let profiles = core.disk.profiles().unwrap();
        let space = profiles.iter().flat_map(|p| core.disk.spaces(p.id).unwrap()).find(|s| s.id == space).unwrap();
        export(&core.disk, &SpaceRef { private: false, space }).unwrap()
    }

    #[test]
    fn a_space_round_trips_with_fresh_ids_and_updates_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let from = core.disk.create_space(profile, "Work", "code").unwrap();
        core.disk.update_space(from.id, "Work", "blue", "code").unwrap();
        let folder = core.disk.create_folder(from.id, None, "Docs").unwrap();
        core.disk.create_tab(from.id, TabKind::Pinned, Some(folder.id), "https://docs.example/", "Docs").unwrap();
        core.disk.create_tab(from.id, TabKind::Pinned, None, "https://mail.example/", "Mail").unwrap();
        core.disk.create_tab(from.id, TabKind::Ephemeral, None, "https://loose.example/", "Loose").unwrap();
        let json = shared_of(&core, from.id);
        assert!(!json.contains("loose.example"));
        let shared = read(json.as_bytes()).unwrap();
        assert_eq!((shared.name.as_str(), shared.icon.as_str(), shared.color.as_str(), shared.counts()), ("Work", "code", "blue", (2, 1)));
        assert_eq!(existing(&core.disk, profile, &shared), Some((from.id, "Work".to_owned())));

        let other = core.disk.create_profile("Other", "other", false).unwrap().id;
        assert_eq!(existing(&core.disk, other, &shared), None);
        let made = core.import_space(other, &shared, None).unwrap();
        assert_ne!(made, from.id);
        assert_eq!(existing(&core.disk, other, &shared).map(|e| e.0), Some(made));
        let tabs = core.disk.tabs(made).unwrap();
        assert_eq!(tabs.len(), 2);
        assert!(tabs.iter().all(|t| t.kind == TabKind::Pinned));
        assert_eq!(core.disk.folders(made).unwrap()[0].name, "Docs");

        let kept = tabs.iter().find(|t| t.url == "https://docs.example/").unwrap().id;
        core.disk.create_tab(made, TabKind::Ephemeral, None, "https://mine.example/", "Mine").unwrap();
        let mail = core.disk.tabs(from.id).unwrap().into_iter().find(|t| t.url == "https://mail.example/").unwrap().id;
        core.disk.delete_tab(mail).unwrap();
        core.disk.create_tab(from.id, TabKind::Pinned, None, "https://news.example/", "News").unwrap();
        core.disk.update_space(from.id, "Work Team", "#112233", "star").unwrap();
        let newer = read(shared_of(&core, from.id).as_bytes()).unwrap();
        assert_eq!(core.import_space(other, &newer, Some(made)).unwrap(), made);
        let space = core.disk.spaces(other).unwrap().into_iter().find(|s| s.id == made).unwrap();
        assert_eq!((space.name.as_str(), space.color.as_str(), space.icon.as_str()), ("Work Team", "#112233", "star"));
        let mut urls: Vec<_> = core.disk.tabs(made).unwrap().into_iter().map(|t| t.url).collect();
        urls.sort();
        assert_eq!(urls, ["https://docs.example/", "https://mine.example/", "https://news.example/"]);
        assert!(core.disk.tabs(made).unwrap().iter().any(|t| t.id == kept), "a page the file still lists keeps its tab");

        let again = core.import_space(other, &newer, None).unwrap();
        assert_eq!(core.disk.spaces(other).unwrap().into_iter().find(|s| s.id == again).unwrap().name, "Work Team 2");
        let unrelated = core.disk.create_space(other, "Unrelated", "").unwrap().id;
        assert!(core.import_space(other, &newer, Some(unrelated)).is_err());
        assert_eq!(existing(&core.disk, other, &newer).map(|e| e.0), Some(again), "the latest copy follows the file");
    }

    #[test]
    fn an_update_keeps_a_live_folder_made_in_the_imported_space() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let from = core.disk.create_space(profile, "Team", "").unwrap();
        core.disk.create_tab(from.id, TabKind::Pinned, None, "https://a.example/", "A").unwrap();
        let shared = read(shared_of(&core, from.id).as_bytes()).unwrap();
        let other = core.disk.create_profile("Other", "other", false).unwrap().id;
        let made = core.import_space(other, &shared, None).unwrap();
        let feed = core.disk.create_folder(made, None, "Feed").unwrap();
        core.disk.set_live_source(feed.id, "https://feed.example/rss").unwrap();
        core.disk.replace_live_items(feed.id, &[("https://feed.example/1".into(), "One".into())]).unwrap();
        core.disk.create_tab(made, TabKind::Pinned, Some(feed.id), "https://mine.example/", "Mine").unwrap();
        assert_eq!(core.import_space(other, &shared, Some(made)).unwrap(), made);
        assert_eq!(core.disk.folders(made).unwrap().len(), 1);
        let mut urls: Vec<_> = core.disk.tabs(made).unwrap().into_iter().map(|t| t.url).collect();
        urls.sort();
        assert_eq!(urls, ["https://a.example/", "https://feed.example/1", "https://mine.example/"]);
    }

    #[test]
    fn updating_from_its_own_file_keeps_what_was_never_shared() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let space = core.disk.create_space(profile, "Mine", "").unwrap().id;
        let local = core.disk.create_folder(space, None, "Local").unwrap();
        core.disk.create_tab(space, TabKind::Pinned, Some(local.id), "file:///tmp/notes.html", "Notes").unwrap();
        core.disk.create_tab(space, TabKind::Pinned, None, "https://user:pw@intranet.example/", "Intranet").unwrap();
        core.disk.create_tab(space, TabKind::Pinned, None, "https://a.example/", "A").unwrap();
        let before = core.disk.tabs(space).unwrap();
        let shared = read(shared_of(&core, space).as_bytes()).unwrap();
        assert_eq!(shared.counts(), (1, 1), "only the shareable page and the folder are in the file");
        assert_eq!(core.import_space(profile, &shared, Some(space)).unwrap(), space);
        assert_eq!(core.disk.tabs(space).unwrap(), before);
        assert_eq!(core.disk.folders(space).unwrap().len(), 1);
    }

    #[test]
    fn a_long_name_still_gets_a_number_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let shared = read(file(&"n".repeat(MAX_NAME), "[]").as_bytes()).unwrap();
        let first = core.import_space(profile, &shared, None).unwrap();
        let second = core.import_space(profile, &shared, None).unwrap();
        let names: Vec<_> = core.disk.spaces(profile).unwrap().into_iter().filter(|s| s.id == first || s.id == second).map(|s| s.name).collect();
        assert_eq!(names, ["n".repeat(MAX_NAME), format!("{} 2", "n".repeat(MAX_NAME - 2))]);
    }

    #[test]
    fn private_spaces_are_never_shared() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let space = core.disk.spaces(core.disk.profiles().unwrap()[0].id).unwrap().remove(0);
        assert!(export(&core.disk, &SpaceRef { private: true, space }).is_err());
    }

    fn file(name: &str, items: &str) -> String {
        format!(
            r#"{{"format":"tarn-space","version":1,"id":"0123456789abcdef0123456789abcdef","name":{},"icon":"","color":"","items":{items}}}"#,
            serde_json::to_string(name).unwrap()
        )
    }

    #[test]
    fn untrusted_files_are_refused_whole() {
        assert!(read(file("Fine", r#"[{"type":"tab","title":"A","url":"https://a.example/"}]"#).as_bytes()).is_ok());
        for bad in [
            file("Fine", r#"[{"type":"tab","title":"A","url":"javascript:alert(1)"}]"#),
            file("Fine", r#"[{"type":"tab","title":"A","url":"file:///etc/passwd"}]"#),
            file("Fine", r#"[{"type":"tab","title":"A","url":"data:text/html,x"}]"#),
            file("Fine", r#"[{"type":"tab","title":"A","url":"https://user:pw@a.example/"}]"#),
            file("Fine", r#"[{"type":"tab","title":"A\u202eB","url":"https://a.example/"}]"#),
            file("Fine", r#"[{"type":"tab","title":"A\u200bB","url":"https://a.example/"}]"#),
            file("Fine", r#"[{"type":"tab","title":"A","url":"https://a.example/","extra":1}]"#),
            file("Fine", r#"[{"type":"script","title":"A","url":"https://a.example/"}]"#),
            file("Ev\u{202E}il", "[]"),
            file("", "[]"),
            file(&"n".repeat(MAX_NAME + 1), "[]"),
            file("Fine", &format!(r#"[{{"type":"tab","title":"A","url":"https://a.example/{}"}}]"#, "a".repeat(MAX_URL))),
            file("Fine", &format!(r#"[{{"type":"tab","title":"A","url":"https://a.example/{}"}}]"#, "\u{e9}".repeat(MAX_URL / 3))),
            file("Fine", &format!("[{}]", vec![r#"{"type":"tab","title":"A","url":"https://a.example/"}"#; MAX_ITEMS + 1].join(","))),
            file("Fine", &(0..=MAX_DEPTH).fold("[]".to_owned(), |inner, _| format!(r#"[{{"type":"folder","name":"F","items":{inner}}}]"#))),
            file("Fine", "[]").replace(r#""version":1"#, r#""version":2"#),
            file("Fine", "[]").replace("tarn-space", "other"),
            file("Fine", "[]").replace("0123456789abcdef0123456789abcdef", "../../x"),
            file("Fine", "[]").replace(r#""icon":"""#, r#""icon":"not-an-icon""#),
            file("Fine", "[]").replace(r#""color":"""#, r#""color":"url(x)""#),
            file("Fine", "[]").replace(r#""items":[]"#, r#""items":[],"history":[]"#),
            "[".repeat(100_000),
        ] {
            assert!(read(bad.as_bytes()).is_err(), "{bad:.200}");
        }
        let deepest = (0..MAX_DEPTH).fold("[]".to_owned(), |inner, _| format!(r#"[{{"type":"folder","name":"F","items":{inner}}}]"#));
        assert!(read(file("Fine", &deepest).as_bytes()).is_ok());
        assert!(read(&vec![b' '; MAX_FILE + 1]).is_err());
    }

    #[test]
    fn files_are_named_and_found_by_extension() {
        assert_eq!(file_name("Work/Play"), "Work-Play.tarnspace");
        let mixed = std::env::temp_dir().join("Work.TarnSpace");
        assert_eq!(opened_file(Url::from_file_path(&mixed).unwrap().as_str()), Some(mixed), "a file address, any case of extension");
        assert_eq!(opened_file("file:///tmp/Work.json"), None);
        assert_eq!(opened_file("https://a.example/Work.tarnspace"), None);
        assert_eq!(opened_file("file://host/tmp/Work.tarnspace"), None);
        let path = std::env::temp_dir().join("Work.tarnspace");
        assert_eq!(opened_file(path.to_str().unwrap()), Some(path.clone()), "a path from the command line");
        assert_eq!(opened_file("Work.tarnspace"), None, "only an absolute one");
        assert_eq!(opened_file(path.with_extension("json").to_str().unwrap()), None);
        let (spaces, links) = split_opened(vec!["https://a.example/".into(), path.to_str().unwrap().into(), "Work.tarnspace".into()]);
        assert_eq!((spaces, links), (vec![path.clone()], vec!["https://a.example/".to_owned(), "Work.tarnspace".to_owned()]));
        assert_eq!(single(&[]), Ok(None));
        assert_eq!(single(std::slice::from_ref(&path)), Ok(Some(path.as_path())));
        assert!(single(&[path.clone(), path]).is_err(), "several at once are refused");
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Folder.tarnspace");
        std::fs::create_dir(&folder).unwrap();
        assert!(read_file(&folder).is_err(), "only a regular file is read");
        #[cfg(unix)]
        {
            let pipe = dir.path().join("Pipe.tarnspace");
            assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
            assert!(read_file(&pipe).is_err(), "a pipe is refused without waiting for a writer");
        }
        #[cfg(windows)]
        for remote in [r"\\host\share\Work.tarnspace", r"\\?\UNC\host\share\Work.tarnspace", r"\\.\pipe\Work.tarnspace"] {
            assert_eq!(opened_file(remote), None, "{remote} is not on this computer");
        }
    }
}
