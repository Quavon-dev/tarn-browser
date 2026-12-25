// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Brings another browser's data into a profile (browser-import plan): history, bookmarks and
//! the sidebar's spaces through the store, cookies into the profile's WebKit jar, which the cookie bridge carries to
//! Chromium on each site's next load; on Windows straight into its Chromium jar. Only a normal
//! persistent profile is a target.

use std::collections::{HashMap, HashSet, VecDeque};

use engine::cookies::{Cookie, SameSite};
use engine::nav_policy::{self, Decision};
pub use import::{Bookmark, Browser, Error, Outcome, Parsed, Sidebar, Source, Space, Visit, available, sources};
use shield::ShieldLevel;
use store::{Id, Store, TabKind};
use url::Url;

use crate::shield_card::thousands;
use crate::space_card::valid_name;
use crate::text::{bounded_title, clean_title};
use crate::{Core, WebsiteData, now};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kinds {
    pub cookies: bool,
    pub history: bool,
    pub bookmarks: bool,
    /// Spaces with their pinned and open tabs and folders, Favorites and link rules, from a browser that has them.
    pub sidebar: bool,
}

impl Kinds {
    /// What the confirm step's choice imports: everything the source gives (`everything`), or
    /// history and bookmarks only.
    pub fn chosen(source: &Source, everything: bool) -> Self {
        Kinds { cookies: everything && cookies_readable(source.browser), history: true, bookmarks: true, sidebar: everything }
    }
}

/// What was read from a source; `None` for a kind that was not asked for.
#[derive(Debug, Default)]
pub struct Read {
    pub cookies: Option<import::Result<Parsed<import::Cookie>>>,
    pub history: Option<import::Result<Parsed<Visit>>>,
    pub bookmarks: Option<import::Result<Parsed<Bookmark>>>,
    pub sidebar: Option<import::Result<Sidebar>>,
    /// The history `Core::import_history_batch` already added, which `Core::import` then only
    /// reports.
    pub history_added: Option<Result<Outcome, Error>>,
    /// The profile's history was cleared or its data reset while the history went in, so
    /// `Core::import` writes nothing more.
    pub history_stopped: bool,
}

/// Visits per batch of `Core::import_history_batch`.
const HISTORY_BATCH: usize = 2000;

/// How long a shell waits between batches, so the window draws and takes input meanwhile.
pub const BATCH_PAUSE: std::time::Duration = std::time::Duration::from_millis(1);

/// History waiting to be written a batch at a time, so a large import leaves the window free
/// between batches instead of stalling it until every visit is in.
pub struct PendingHistory {
    visits: Vec<Visit>,
    written: usize,
    out: Outcome,
    error: Option<Error>,
    /// The profile's history revision when the import began; a clear or reset since then ends it.
    rev: u64,
    stopped: bool,
}

impl PendingHistory {
    /// Takes `read`'s history, if it was read, to write in batches.
    pub fn take(read: &mut Read, disk: &Store, profile_id: Id) -> Option<Self> {
        let Some(Ok(parsed)) = read.history.take_if(|h| h.is_ok()) else { return None };
        let out = Outcome { skipped: parsed.skipped, ..Outcome::default() };
        Some(PendingHistory { visits: parsed.items, written: 0, out, error: None, rev: disk.history_changes(profile_id), stopped: false })
    }

    /// Puts the outcome into `read` for `Core::import`; visits left unwritten count as failed.
    pub fn finish(mut self, read: &mut Read) {
        read.history_stopped = self.stopped;
        read.history_added = Some(match self.error.take() {
            Some(e) if self.written == 0 => Err(e),
            _ => {
                self.out.failed += self.visits.len() - self.written;
                Ok(self.out)
            }
        });
    }
}

/// Reads `kinds` from `source`. Blocks on disk and on the keychain prompt, so it runs off the
/// main thread.
pub fn read(source: &Source, kinds: Kinds) -> Read {
    Read {
        cookies: kinds.cookies.then(|| source.cookies()),
        history: kinds.history.then(|| source.history()),
        bookmarks: kinds.bookmarks.then(|| source.bookmarks()),
        sidebar: kinds.sidebar.then(|| source.sidebar()).flatten(),
        history_added: None,
        history_stopped: false,
    }
}

/// Per kind, what was imported or why nothing was.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub cookies: Option<Result<Outcome, Error>>,
    pub history: Option<Result<Outcome, Error>>,
    pub bookmarks: Option<Result<Outcome, Error>>,
    /// Pinned and open tabs, Favorites and routes.
    pub spaces: Option<Result<Outcome, Error>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Private and Lockdown profiles keep website data in memory only.
    NotPersistent,
    /// The profile has no open runtime to write cookies into.
    NotOpen,
}

/// A source cookie as the bridge writes it. WebKit reads a cookie without `SameSite` as `Lax`.
pub fn engine_cookie(c: &mut import::Cookie) -> Cookie {
    Cookie {
        name: std::mem::take(&mut c.name),
        value: std::mem::take(&mut c.value),
        domain: c.host.trim_start_matches('.').to_ascii_lowercase(),
        host_only: !c.host.starts_with('.'),
        path: std::mem::take(&mut c.path),
        secure: c.secure,
        http_only: c.http_only,
        same_site: match c.same_site {
            import::SameSite::None => SameSite::None,
            import::SameSite::Strict => SameSite::Strict,
            import::SameSite::Lax | import::SameSite::Unspecified => SameSite::Lax,
        },
        expires: c.expires,
        partitioned: c.partitioned,
    }
}

pub fn cookies_readable(browser: Browser) -> bool {
    !cfg!(windows) || browser == Browser::Firefox
}

#[derive(Debug, PartialEq, Eq)]
pub struct Confirm {
    pub message: String,
    pub detail: String,
    pub cookies: bool,
}

pub fn confirm(source: &Source, profile: &str, device: &str) -> Confirm {
    let name = source.browser.name();
    let cookies = cookies_readable(source.browser);
    let key = match source.browser {
        _ if !cookies => format!(" Tarn cannot read {name}’s cookies on Windows, so they are left out."),
        Browser::Firefox => String::new(),
        _ if cfg!(target_os = "linux") => {
            format!(" To read the cookies, Tarn takes {name}’s Safe Storage key from your keyring, which may ask you to unlock it.")
        }
        _ => format!(" To read the cookies, macOS asks once whether Tarn may use {name}’s Safe Storage key."),
    };
    Confirm {
        message: format!("Import from {name} ({}) into “{}”?", bounded_title(&source.label), bounded_title(profile)),
        detail: format!(
            "Cookies keep you signed in to sites; history and bookmarks join the library{}. Everything is copied on {device} and sent nowhere.{key}",
            if source.browser == Browser::Arc {
                ", spaces come with their pinned tabs, folders and open tabs, Favorites become tiles, and Air Traffic Control rules send links to their spaces"
            } else {
                ""
            }
        ),
        cookies,
    }
}

fn summary_line(kind: &str, browser: &str, result: &Option<Result<Outcome, Error>>) -> Option<String> {
    Some(match result.as_ref()? {
        Ok(o) if o.skipped + o.failed == 0 => format!("{kind}: {} imported.", thousands(o.imported as u64)),
        Ok(o) => format!("{kind}: {} imported, {} skipped.", thousands(o.imported as u64), thousands((o.skipped + o.failed) as u64)),
        Err(Error::KeychainDenied) if cfg!(target_os = "linux") => format!("{kind}: the keyring stayed locked, so none were imported."),
        Err(Error::KeychainDenied) => format!("{kind}: macOS did not give Tarn {browser}’s Safe Storage key, so none were imported."),
        Err(Error::DiskAccess) if cfg!(windows) => format!("{kind}: Windows did not let Tarn read {browser}’s files. Quit {browser} and try again."),
        Err(Error::DiskAccess) if cfg!(target_os = "linux") => format!("{kind}: Tarn may not read {browser}’s files. Check their permissions, then try again."),
        Err(Error::DiskAccess) => format!(
            "{kind}: macOS did not let Tarn read {browser}’s files. Allow Tarn in System Settings › Privacy & Security › Full Disk Access, then try again."
        ),
        Err(Error::NotFound) => format!("{kind}: none found in this profile."),
        Err(e) => format!("{kind}: could not be imported ({e})."),
    })
}

pub fn summary(browser: &str, report: Option<&Report>) -> String {
    let Some(r) = report else { return "The import did not finish. History, bookmarks and spaces may have been added; cookies may be incomplete.".into() };
    [("Cookies", &r.cookies), ("History", &r.history), ("Bookmarks", &r.bookmarks), ("Tabs, Favorites and routes", &r.spaces)]
        .into_iter()
        .filter_map(|(kind, result)| summary_line(kind, browser, result))
        .collect::<Vec<_>>()
        .join("\n")
}

fn store_error(e: store::Error) -> Error {
    match e {
        store::Error::Sql(e) => Error::Database(e.to_string()),
        other => Error::Database(other.to_string()),
    }
}

/// Adds the visits the profile does not have yet.
pub fn import_history(store: &Store, profile_id: Id, parsed: &Parsed<Visit>) -> Result<Outcome, Error> {
    let added = store.add_history_bulk(profile_id, parsed.items.iter().map(|v| (v.url.as_str(), v.title.as_str(), v.visited_at))).map_err(store_error)?;
    Ok(Outcome { imported: added, skipped: parsed.skipped + parsed.items.len() - added, failed: 0 })
}

/// Adds the bookmark tree under one top-level "Imported from <browser>" folder. A folder of the
/// same name at the same place is reused and a URL its folder already holds is skipped, so a
/// second import adds nothing twice.
pub fn import_bookmarks(store: &Store, profile_id: Id, browser: &str, parsed: &Parsed<Bookmark>) -> Result<Outcome, Error> {
    let title = format!("Imported from {browser}");
    let mut out = Outcome { skipped: parsed.skipped, ..Outcome::default() };
    if parsed.items.is_empty() {
        return Ok(out);
    }
    store
        .batch(|s| {
            let mut existing = s.bookmarks(profile_id)?;
            let root = folder(s, profile_id, &mut existing, None, &title)?;
            add(s, profile_id, &mut Held::new(existing), Some(root), &parsed.items, &mut out)
        })
        .map_err(store_error)?;
    Ok(out)
}

/// Each existing folder is reused once, so same-named siblings keep matching their own folder.
fn folder(s: &Store, profile_id: Id, existing: &mut Vec<store::Bookmark>, parent: Option<Id>, title: &str) -> Result<Id, store::Error> {
    let title = clean_title(title);
    match existing.iter().position(|b| b.parent_id == parent && b.url.is_none() && clean_title(&b.title) == title) {
        Some(ix) => Ok(existing.remove(ix).id),
        None => Ok(s.add_bookmark(profile_id, parent, None, &title, now())?.id),
    }
}

pub(crate) fn import_bar(store: &Store, profile: Id, parsed: &Parsed<Bookmark>) -> Result<Outcome, Error> {
    let mut out = Outcome { skipped: parsed.skipped, ..Default::default() };
    store.batch(|db| add(db, profile, &mut Held::new(db.bookmarks(profile)?), None, &parsed.items, &mut out)).map_err(store_error)?;
    Ok(out)
}

/// What the profile already holds, keyed so that a large import stays linear.
struct Held {
    pages: HashSet<(Option<Id>, String)>,
    folders: HashMap<(Option<Id>, String), VecDeque<Id>>,
}

impl Held {
    fn new(bookmarks: Vec<store::Bookmark>) -> Self {
        let mut held = Held { pages: HashSet::new(), folders: HashMap::new() };
        for b in bookmarks {
            match b.url {
                Some(url) => {
                    held.pages.insert((b.parent_id, url));
                }
                None => held.folders.entry((b.parent_id, clean_title(&b.title))).or_default().push_back(b.id),
            }
        }
        held
    }
}

fn add(s: &Store, profile_id: Id, held: &mut Held, parent: Option<Id>, nodes: &[Bookmark], out: &mut Outcome) -> Result<(), store::Error> {
    for node in nodes {
        match node {
            Bookmark::Url { url, .. } if held.pages.contains(&(parent, url.clone())) => out.skipped += 1,
            Bookmark::Url { title, url } => {
                s.add_bookmark(profile_id, parent, Some(url), &clean_title(title), now())?;
                out.imported += 1;
            }
            Bookmark::Folder { title, children } => {
                let title = clean_title(title);
                let id = match held.folders.get_mut(&(parent, title.clone())).and_then(VecDeque::pop_front) {
                    Some(id) => id,
                    None => s.add_bookmark(profile_id, parent, None, &title, now())?.id,
                };
                add(s, profile_id, held, Some(id), children, out)?;
            }
        }
    }
    Ok(())
}

/// Most Favorites an import adds to a space's tiles; the rest are skipped.
pub const MAX_FAVORITE_TILES: usize = 48;

/// Adds each space's pinned tabs and folders and its open tabs, the Favorites as tiles of every
/// space it brought (or of the profile's first visible space), each counted once, and the rules that send links to those
/// spaces. A space, or a folder at the same place, of the same name is reused, and a page its
/// folder already pins, an open tab or tile it already has, or a rule for a host that already has
/// one is skipped, so a second import adds nothing twice. Addresses pass the gate synced tabs pass.
pub fn import_sidebar(store: &Store, profile_id: Id, browser: &str, sidebar: &Sidebar) -> Result<Outcome, Error> {
    let mut out = Outcome { skipped: sidebar.spaces.skipped + sidebar.routes.skipped, ..Outcome::default() };
    store
        .batch(|s| {
            let mut rules = s.space_rules()?;
            let mut planned = Vec::new();
            for route in sidebar.routes.items.iter().filter(|r| r.space < sidebar.spaces.items.len()) {
                if let Some(pattern) = crate::routing::imported_pattern(&route.text, route.contains).filter(|p| !already_routed(&rules, p)) {
                    rules.push(store::SpaceRule { id: 0, host_pattern: pattern.clone(), space_id: 0 });
                    planned.push((route.space, pattern));
                }
            }
            out.skipped += sidebar.routes.items.len() - planned.len();
            let routed: HashSet<usize> = planned.iter().map(|(space, _)| *space).collect();
            let mut spaces = s.spaces(profile_id)?;
            let mut ids = HashMap::new();
            for (ix, space) in sidebar.spaces.items.iter().enumerate() {
                if space.pinned.is_empty() && space.open.is_empty() && !routed.contains(&ix) {
                    continue;
                }
                let name = valid_name(&space.title, []).unwrap_or_else(|| browser.to_owned());
                let id = match spaces.iter().find(|x| x.name.trim().eq_ignore_ascii_case(&name)) {
                    Some(x) => x.id,
                    None => {
                        let icon = crate::icon::parse(&space.icon).map_or("", |i| i.as_str());
                        let made = s.create_space(profile_id, &name, icon)?;
                        let id = made.id;
                        spaces.push(made);
                        id
                    }
                };
                ids.insert(ix, id);
                Pinned::of(s, id)?.add(s, None, &space.pinned, &mut out)?;
                count(&add_pages(s, id, TabKind::Ephemeral, &space.open)?, &mut out);
            }
            if !sidebar.favorites.is_empty() {
                let mut targets: Vec<Id> = ids.values().copied().collect();
                targets.sort_unstable();
                targets.dedup();
                if targets.is_empty() {
                    targets.extend(spaces.iter().find(|x| !x.hidden).map(|x| x.id));
                }
                let (tiles, past) = sidebar.favorites.split_at(sidebar.favorites.len().min(MAX_FAVORITE_TILES));
                out.skipped += past.len();
                let mut added = vec![false; tiles.len()];
                for space in targets {
                    for (any, new) in added.iter_mut().zip(add_pages(s, space, TabKind::Tile, tiles)?) {
                        *any |= new;
                    }
                }
                count(&added, &mut out);
            }
            for (ix, pattern) in planned {
                match ids.get(&ix).map(|&space| s.set_space_rule(&pattern, space)) {
                    Some(Ok(())) => out.imported += 1,
                    Some(Err(store::Error::Invalid(_))) | None => out.skipped += 1,
                    Some(Err(e)) => return Err(e),
                }
            }
            Ok(())
        })
        .map_err(store_error)?;
    Ok(out)
}

/// Whether `rules` already send the host of `pattern`, or for `*.host` any of its subdomains, to a space.
fn already_routed(rules: &[store::SpaceRule], pattern: &str) -> bool {
    let host = pattern.strip_prefix("*.").unwrap_or(pattern);
    let inside = |r: &store::SpaceRule| r.host_pattern.trim_start_matches("*.").strip_suffix(host).is_some_and(|sub| sub.ends_with('.'));
    Url::parse(&format!("https://{host}/")).is_ok_and(|u| crate::routing::route(rules, &u, false).is_some()) || (pattern != host && rules.iter().any(inside))
}

/// Adds `pages` as `kind` tabs of `space`, leaving out any it already has as that kind; whether
/// each page was added.
fn add_pages(s: &Store, space: Id, kind: TabKind, pages: &[Bookmark]) -> Result<Vec<bool>, store::Error> {
    let mut have: HashSet<String> = s.tabs(space)?.into_iter().filter(|t| t.kind == kind).map(|t| t.pinned_url.unwrap_or(t.url)).collect();
    pages
        .iter()
        .map(|page| {
            let Bookmark::Url { title, url } = page else { return Ok(false) };
            match Url::parse(url).ok().filter(|u| nav_policy::decide(u, nav_policy::Source::Sync) == Decision::Allow) {
                Some(u) if have.insert(u.as_str().to_owned()) => s.create_tab(space, kind, None, u.as_str(), &clean_title(title)).map(|_| true),
                _ => Ok(false),
            }
        })
        .collect()
}

fn count(added: &[bool], out: &mut Outcome) {
    let n = added.iter().filter(|a| **a).count();
    out.imported += n;
    out.skipped += added.len() - n;
}

fn folder_key(name: &str) -> String {
    clean_title(&name.chars().filter(|c| !store::is_invisible(*c)).collect::<String>()).to_ascii_lowercase()
}

/// A space's pinned folders and pages, which an import adds to without adding anything twice.
pub(crate) struct Pinned {
    space: Id,
    /// Each existing folder once, reused at most once.
    folders: HashMap<(Option<Id>, String), Vec<Id>>,
    /// Every pinned page by folder, including those this import adds.
    pages: HashMap<(Option<Id>, String), Id>,
    /// The folders and pinned tabs the import reused or added.
    pub kept_folders: HashSet<Id>,
    pub kept_tabs: HashSet<Id>,
}

impl Pinned {
    pub(crate) fn of(s: &Store, space: Id) -> Result<Self, store::Error> {
        let mut folders: HashMap<(Option<Id>, String), Vec<Id>> = HashMap::new();
        for f in s.folders(space)?.into_iter().rev() {
            folders.entry((f.parent_id, folder_key(&f.name))).or_default().push(f.id);
        }
        let pages = s.tabs(space)?.into_iter().filter(|t| t.kind == TabKind::Pinned).map(|t| ((t.folder_id, t.pinned_url.unwrap_or(t.url)), t.id)).collect();
        Ok(Pinned { space, folders, pages, kept_folders: HashSet::new(), kept_tabs: HashSet::new() })
    }

    pub(crate) fn add(&mut self, s: &Store, parent: Option<Id>, nodes: &[Bookmark], out: &mut Outcome) -> Result<(), store::Error> {
        for node in nodes {
            match node {
                Bookmark::Url { title, url } => match Url::parse(url).ok().filter(|u| nav_policy::decide(u, nav_policy::Source::Sync) == Decision::Allow) {
                    Some(u) => match self.pages.get(&(parent, u.as_str().to_owned())) {
                        Some(id) => {
                            self.kept_tabs.insert(*id);
                            out.skipped += 1;
                        }
                        None => {
                            let id = s.create_tab(self.space, TabKind::Pinned, parent, u.as_str(), &clean_title(title))?.id;
                            self.pages.insert((parent, u.as_str().to_owned()), id);
                            self.kept_tabs.insert(id);
                            out.imported += 1;
                        }
                    },
                    None => out.skipped += 1,
                },
                Bookmark::Folder { title, children } => {
                    let name = clean_title(title);
                    let id = match self.folders.get_mut(&(parent, folder_key(&name))).and_then(Vec::pop) {
                        Some(id) => id,
                        None => s.create_folder(self.space, parent, &name)?.id,
                    };
                    self.kept_folders.insert(id);
                    self.add(s, Some(id), children, out)?;
                }
            }
        }
        Ok(())
    }
}

impl<D: WebsiteData> Core<D> {
    /// Whether `profile_id` may receive imported data: a normal profile, not private, not
    /// Lockdown, and not using the store of a Lockdown profile, which empties it whenever it opens.
    pub fn import_target(&self, private: bool, profile_id: Id) -> Result<(), Refused> {
        let mut profile = self.store(private).profile(profile_id).map_err(|_| Refused::NotOpen)?;
        if private || profile.is_private || profile.shield_level == ShieldLevel::Lockdown {
            return Err(Refused::NotPersistent);
        }
        crate::share_store(&self.disk, &mut profile);
        let lockdown_owns = self
            .disk
            .profiles()
            .unwrap_or_default()
            .into_iter()
            .any(|p| p.data_store_uuid == profile.data_store_uuid && p.shield_level == ShieldLevel::Lockdown);
        if lockdown_owns {
            return Err(Refused::NotPersistent);
        }
        Ok(())
    }

    /// A bookmarks HTML file: its toolbar entries land at the top level, its folders beside them.
    pub fn import_html(&self, private: bool, profile_id: Id, parsed: &Parsed<Bookmark>) -> Result<Result<Outcome, Error>, Refused> {
        self.import_target(private, profile_id)?;
        Ok(import_bar(&self.disk, profile_id, parsed))
    }

    /// A profile's bookmarks as a file, which a private space never writes to disk.
    pub fn export_bookmarks(&self, private: bool, profile_id: Id) -> Result<crate::bookmark_html::Export, &'static str> {
        if private {
            return Err("A private space does not export its bookmarks.");
        }
        let marks = self.disk.bookmarks(profile_id).map_err(|_| "Could not read the bookmarks.")?;
        crate::bookmark_html::export_html(&marks).ok_or("Folders are nested too deeply to export.")
    }

    /// Writes the next batch of `pending` into `profile_id`; false once nothing is left to write
    /// now: all of it is in, a batch failed, the profile stopped taking imported data or its
    /// history was cleared since the import began. Between calls the window gets on with its work.
    pub fn import_history_batch(&self, profile_id: Id, pending: &mut PendingHistory) -> bool {
        pending.stopped |= self.disk.history_changes(profile_id) != pending.rev;
        if pending.stopped || self.import_target(false, profile_id).is_err() || pending.error.is_some() || pending.written >= pending.visits.len() {
            return false;
        }
        let batch = &pending.visits[pending.written..(pending.written + HISTORY_BATCH).min(pending.visits.len())];
        match self.disk.add_history_bulk(profile_id, batch.iter().map(|v| (v.url.as_str(), v.title.as_str(), v.visited_at))) {
            Ok(added) => {
                pending.out.imported += added;
                pending.out.skipped += batch.len() - added;
                pending.written += batch.len();
                pending.written < pending.visits.len()
            }
            Err(e) => {
                pending.error = Some(store_error(e));
                false
            }
        }
    }

    /// Writes what `read` holds into the persistent profile `profile_id`; `done` gets the report
    /// once the engine has answered for every cookie.
    /// History `import_history_batch` already added is reported even when the profile stopped
    /// taking imported data meanwhile; the other kinds are then reported as not imported.
    pub fn import(&self, profile_id: Id, browser: import::Browser, mut read: Read, done: impl FnOnce(Report) + 'static) -> Result<(), Refused> {
        let refused = self.import_target(false, profile_id).err();
        if refused.is_some() || read.history_stopped {
            // A refusal before anything went in refuses the import as a whole.
            let wrote = read.history_added.as_ref().is_some_and(|h| h.as_ref().is_ok_and(|o| o.imported > 0));
            if let (Some(refused), false) = (refused, wrote) {
                return Err(refused);
            }
            let closed = |kind: Option<_>| kind.map(|_| Err(Error::Closed));
            done(Report {
                history: read.history_added.take(),
                bookmarks: closed(read.bookmarks.map(drop)),
                spaces: closed(read.sidebar.map(drop)),
                cookies: closed(read.cookies.map(drop)),
            });
            return Ok(());
        }
        if read.cookies.as_ref().is_some_and(Result::is_ok) && !self.profiles.borrow().contains_key(&(false, profile_id)) {
            if read.history_added.is_none() {
                return Err(Refused::NotOpen);
            }
            read.cookies = Some(Err(Error::Closed));
        }
        let mut report = Report {
            history: read.history_added.or_else(|| read.history.map(|r| r.and_then(|p| import_history(&self.disk, profile_id, &p)))),
            bookmarks: read.bookmarks.map(|r| r.and_then(|p| import_bookmarks(&self.disk, profile_id, browser.name(), &p))),
            spaces: read.sidebar.map(|r| r.and_then(|p| import_sidebar(&self.disk, profile_id, browser.name(), &p))),
            cookies: None,
        };
        match read.cookies {
            Some(Ok(mut parsed)) => {
                let cookies = parsed.items.iter_mut().map(engine_cookie).collect();
                let skipped = parsed.skipped;
                // The runtime's borrow ends with this statement; WebKit answers later.
                self.profiles.borrow().get(&(false, profile_id)).ok_or(Refused::NotOpen)?.data.import_cookies(
                    cookies,
                    now() / 1000,
                    Box::new(move |imported, refused| {
                        report.cookies = Some(Ok(Outcome { imported, skipped, failed: refused }));
                        done(report);
                    }),
                );
            }
            other => {
                report.cookies = other.map(|r| r.map(|_| Outcome::default()));
                done(report);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(title: &str, url: &str) -> Bookmark {
        Bookmark::Url { title: title.into(), url: url.into() }
    }

    #[test]
    fn the_summary_names_each_kind_and_why_one_failed() {
        let report = Report {
            cookies: Some(Err(Error::KeychainDenied)),
            history: Some(Ok(Outcome { imported: 1234, skipped: 0, failed: 0 })),
            bookmarks: Some(Ok(Outcome { imported: 5, skipped: 2, failed: 1 })),
            spaces: Some(Ok(Outcome { imported: 7, skipped: 0, failed: 0 })),
        };
        let denied = if cfg!(target_os = "linux") { "the keyring stayed locked" } else { "macOS did not give Tarn Arc’s Safe Storage key" };
        assert_eq!(
            summary("Arc", Some(&report)),
            format!(
                "Cookies: {denied}, so none were imported.\nHistory: 1,234 imported.\nBookmarks: 5 imported, 3 skipped.\nTabs, Favorites and routes: 7 imported."
            )
        );
        let disk = Report { history: Some(Err(Error::DiskAccess)), ..Report::default() };
        let why = if cfg!(windows) {
            "Quit Firefox"
        } else if cfg!(target_os = "linux") {
            "Check their permissions"
        } else {
            "Full Disk Access"
        };
        assert!(summary("Firefox", Some(&disk)).contains(why));
        assert!(summary("Arc", None).starts_with("The import did not finish."));
    }

    #[test]
    fn the_confirm_step_names_source_target_and_key() {
        let source = Source { browser: Browser::Chrome, label: "Work\u{202e}".into(), dir: "/x".into() };
        let c = confirm(&source, "Personal", "this computer");
        assert_eq!(c.message, "Import from Chrome (Work) into “Personal”?");
        assert!(c.detail.contains("copied on this computer and sent nowhere"));
        assert_eq!(c.cookies, !cfg!(windows));
        assert_eq!(c.detail.contains("keyring"), cfg!(target_os = "linux"));
        let firefox = confirm(&Source { browser: Browser::Firefox, ..source.clone() }, "P", "this computer");
        assert!(firefox.cookies && !firefox.detail.contains("Safe Storage"));
        assert_eq!(Kinds::chosen(&source, false), Kinds { cookies: false, history: true, bookmarks: true, sidebar: false });
        assert_eq!(Kinds::chosen(&source, true), Kinds { cookies: !cfg!(windows), history: true, bookmarks: true, sidebar: true });
        let arc = confirm(&Source { browser: Browser::Arc, ..source }, "P", "this computer");
        assert_eq!(arc.detail.contains("left out"), cfg!(windows), "{}", arc.detail);
        assert!(!c.detail.contains("spaces") && arc.detail.contains("spaces"));
    }

    #[test]
    fn source_cookies_map_to_the_bridge_fields() {
        let mut c = import::Cookie {
            host: ".A.test".into(),
            name: "sid".into(),
            value: "v".into(),
            path: "/".into(),
            secure: true,
            http_only: true,
            same_site: import::SameSite::Unspecified,
            expires: Some(5),
            partitioned: false,
        };
        let e = engine_cookie(&mut c);
        assert_eq!((e.domain.as_str(), e.host_only, e.value.as_str(), e.same_site), ("a.test", false, "v", SameSite::Lax));
        assert!(c.value.is_empty(), "the source copy of the value is gone");
        c.host = "a.test".into();
        assert!(engine_cookie(&mut c).host_only);
    }

    #[test]
    fn a_second_import_adds_nothing_twice() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        let visits = Parsed { items: vec![Visit { url: "https://a.test/".into(), title: "A".into(), visited_at: 1 }], skipped: 2 };
        assert_eq!(import_history(&store, p, &visits).unwrap(), Outcome { imported: 1, skipped: 2, failed: 0 });
        assert_eq!(import_history(&store, p, &visits).unwrap(), Outcome { imported: 0, skipped: 3, failed: 0 });

        let folder = |t: &str, children| Bookmark::Folder { title: t.into(), children };
        let tree = Parsed {
            items: vec![folder(
                "Bookmarks\u{202e} Bar",
                vec![url("A", "https://a.test/"), folder("F", vec![url("B", "https://b.test/")]), folder("F", vec![url("C", "https://c.test/")])],
            )],
            skipped: 0,
        };
        assert_eq!(import_bookmarks(&store, p, "Arc", &tree).unwrap().imported, 3);
        assert_eq!(import_bookmarks(&store, p, "Arc", &tree).unwrap(), Outcome { imported: 0, skipped: 3, failed: 0 }, "same-named folders keep their own");
        let marks = store.bookmarks(p).unwrap();
        assert_eq!(marks.len(), 7, "Imported from Arc, Bookmarks Bar, A, F, B, F and C, once each");
        assert!(marks.iter().any(|b| b.title == "Bookmarks Bar"), "a folder title loses its bidi control");
        let root = marks.iter().find(|b| b.parent_id.is_none()).unwrap();
        assert_eq!(root.title, "Imported from Arc");
        assert_eq!(import_bookmarks(&store, p, "Firefox", &tree).unwrap().imported, 3, "another browser gets its own folder");
        assert_eq!(import_bookmarks(&store, p, "Dia", &Parsed::default()).unwrap(), Outcome::default());
        assert!(store.bookmarks(p).unwrap().iter().all(|b| b.title != "Imported from Dia"), "an empty source adds no folder");
    }

    fn sidebar() -> Sidebar {
        let folder = |t: &str, children| Bookmark::Folder { title: t.into(), children };
        let space = |title: &str, icon: &str, pinned| Space { title: title.into(), icon: icon.into(), pinned, open: vec![] };
        Sidebar {
            spaces: Parsed {
                items: vec![
                    space(
                        "Work\u{202e}",
                        "💼",
                        vec![
                            url("A", "https://a.test/"),
                            folder("F", vec![url("B", "https://b.test/"), folder("G", vec![url("C", "https://c.test/")])]),
                            folder("F", vec![url("E", "https://e.test/")]),
                        ],
                    ),
                    space("home", "not an icon", vec![url("D", "https://d.test/"), url("D again", "https://d.test/"), url("Local", "file:///etc/passwd")]),
                    space("Empty", "", vec![]),
                ],
                skipped: 1,
            },
            favorites: vec![url("Fav\u{202e}", "https://f.test/")],
            routes: Parsed::default(),
        }
    }

    #[test]
    fn spaces_arrive_with_their_pinned_tabs_and_folders_once() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let home = core.disk.spaces(p).unwrap()[0].clone();
        core.disk.rename_space(home.id, "Home").unwrap();
        let before = core.disk.spaces(p).unwrap().len();
        assert_eq!(
            import_sidebar(&core.disk, p, "Arc", &sidebar()).unwrap(),
            Outcome { imported: 6, skipped: 3, failed: 0 },
            "the second D in one space is pinned once, and a Favorite counts once in all its spaces"
        );
        let spaces = core.disk.spaces(p).unwrap();
        assert_eq!(spaces.len(), before + 1, "“home” joins the existing Home; an empty space adds nothing");
        let work = spaces.iter().find(|s| s.name == "Work").expect("the name loses its bidi control");
        assert_eq!(work.icon, "💼");
        let (tiles, tabs): (Vec<_>, Vec<_>) = core.disk.tabs(work.id).unwrap().into_iter().partition(|t| t.kind == TabKind::Tile);
        assert!(tabs.iter().all(|t| t.kind == TabKind::Pinned && t.pinned_url.as_deref() == Some(t.url.as_str())));
        assert_eq!(
            tiles.iter().map(|t| (t.url.as_str(), t.title.as_str())).collect::<Vec<_>>(),
            [("https://f.test/", "Fav")],
            "Favorites become tiles without their bidi control"
        );
        let folders = core.disk.folders(work.id).unwrap();
        let (f, g) = (folders.iter().find(|x| x.name == "F").unwrap(), folders.iter().find(|x| x.name == "G").unwrap());
        assert_eq!(g.parent_id, Some(f.id));
        let at = |url: &str| tabs.iter().find(|t| t.url == url).map(|t| t.folder_id).unwrap();
        assert_eq!((at("https://a.test/"), at("https://b.test/"), at("https://c.test/")), (None, Some(f.id), Some(g.id)));
        let second = at("https://e.test/").unwrap();
        assert!(second != f.id && folders.iter().any(|x| x.id == second && x.name == "F" && x.parent_id.is_none()), "same-named folders keep their own");
        let home_tabs = core.disk.tabs(home.id).unwrap();
        assert!(home_tabs.iter().any(|t| t.url == "https://d.test/") && !home_tabs.iter().any(|t| t.url.starts_with("file:")));
        assert!(home_tabs.iter().any(|t| t.kind == TabKind::Tile && t.url == "https://f.test/"), "every space it brought gets the Favorites");
        assert!(core.disk.bookmarks(p).unwrap().is_empty(), "Favorites no longer join the bookmarks");

        let a = tabs.iter().find(|t| t.url == "https://a.test/").unwrap().id;
        core.disk.update_tab_page(a, "https://a.test/elsewhere", "Elsewhere").unwrap();
        core.disk.rename_folder(f.id, "f").unwrap();
        assert_eq!(
            import_sidebar(&core.disk, p, "Arc", &sidebar()).unwrap(),
            Outcome { imported: 0, skipped: 9, failed: 0 },
            "a tab browsed away still counts as pinned"
        );
        assert_eq!(core.disk.spaces(p).unwrap().len(), before + 1);
        assert_eq!(core.disk.folders(work.id).unwrap().len(), 3);
        assert_eq!(core.disk.tabs(work.id).unwrap().len(), 5);
    }

    #[test]
    fn open_tabs_and_routes_arrive_once_and_routes_keep_the_users_rules() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let first = core.disk.spaces(p).unwrap()[0].id;
        core.disk.set_space_rule("*.kept.test", first).unwrap();
        core.disk.set_space_rule("*.wide.test", first).unwrap();
        core.disk.set_space_rule("deep.narrow.test", first).unwrap();
        let space = |title: &str, open| Space { title: title.into(), icon: String::new(), pinned: vec![], open };
        let route = |text: &str, contains, space| import::Route { text: text.into(), contains, space };
        let sidebar = Sidebar {
            spaces: Parsed {
                items: vec![
                    space("Work", vec![url("O", "https://o.test/"), url("O again", "https://o.test/"), url("J", "javascript:alert(1)")]),
                    space("Routed", vec![]),
                    space("Unused", vec![]),
                    space("Unroutable", vec![]),
                    space("First", vec![]),
                    space("Second", vec![]),
                ],
                skipped: 0,
            },
            favorites: vec![],
            routes: Parsed {
                items: vec![
                    route("meet.google.com", true, 0),
                    route("linear.app", false, 1),
                    route("a.test/path", true, 0),
                    route("kept.test", true, 1),
                    route("lost.test", true, 7),
                    route("*.bad*.test", false, 0),
                    route("wide.test", false, 0),
                    route("meet.wide.test", true, 0),
                    route("narrow.test", true, 0),
                    route("narrow.test", false, 0),
                    route("a.test/path", true, 3),
                    route("wide.test", false, 3),
                    route("twice.test", true, 4),
                    route("sub.twice.test", false, 5),
                ],
                skipped: 2,
            },
        };
        assert_eq!(import_sidebar(&core.disk, p, "Arc", &sidebar).unwrap(), Outcome { imported: 5, skipped: 14, failed: 0 });
        let spaces = core.disk.spaces(p).unwrap();
        let id = |name: &str| spaces.iter().find(|s| s.name == name).map(|s| s.id);
        let (work, routed) = (id("Work").unwrap(), id("Routed").expect("a space a route names comes over"));
        assert_eq!(id("Unused"), None, "a space with nothing in it and no route adds nothing");
        assert_eq!(id("Unroutable"), None, "nor one whose routes Tarn cannot hold or already has");
        assert_eq!((id("First").is_some(), id("Second")), (true, None), "nor one whose route an earlier one in the file covers");
        let open = core.disk.tabs(work).unwrap();
        assert_eq!(open.iter().map(|t| (t.kind, t.url.as_str(), t.title.as_str())).collect::<Vec<_>>(), [(TabKind::Ephemeral, "https://o.test/", "O")]);
        let rules: Vec<(String, Id)> = core.disk.space_rules().unwrap().into_iter().map(|r| (r.host_pattern, r.space_id)).collect();
        assert_eq!(
            rules,
            [
                ("*.kept.test".into(), first),
                ("*.meet.google.com".into(), work),
                ("*.twice.test".into(), id("First").unwrap()),
                ("*.wide.test".into(), first),
                ("deep.narrow.test".into(), first),
                ("linear.app".into(), routed),
                ("narrow.test".into(), work)
            ],
            "a host or subdomain the user already routes keeps its rule"
        );
        assert_eq!(import_sidebar(&core.disk, p, "Arc", &sidebar).unwrap(), Outcome { imported: 0, skipped: 19, failed: 0 });
        assert_eq!(core.disk.tabs(work).unwrap().len(), 1);
    }

    #[test]
    fn favorites_past_the_cap_are_skipped_and_without_spaces_go_to_the_first_visible() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let hidden = core.disk.spaces(p).unwrap()[0].id;
        let first = core.disk.create_space(p, "Shown", "").unwrap().id;
        core.disk.set_space_hidden(hidden, true).unwrap();
        let favorites: Vec<_> = (0..=MAX_FAVORITE_TILES).map(|i| url("F", &format!("https://f{i}.test/"))).collect();
        let sidebar = Sidebar { favorites, ..Sidebar::default() };
        assert_eq!(import_sidebar(&core.disk, p, "Arc", &sidebar).unwrap(), Outcome { imported: MAX_FAVORITE_TILES, skipped: 1, failed: 0 });
        let tiles: Vec<_> = core.disk.tabs(first).unwrap().into_iter().filter(|t| t.kind == TabKind::Tile).map(|t| t.url).collect();
        assert_eq!(tiles.len(), MAX_FAVORITE_TILES, "the first space the user sees gets them");
        assert_eq!((tiles[0].as_str(), tiles[MAX_FAVORITE_TILES - 1].as_str()), ("https://f0.test/", "https://f47.test/"), "in the source's order");
        core.disk.set_space_hidden(first, true).unwrap();
        let fresh = Sidebar { favorites: vec![url("New", "https://new.test/")], ..Sidebar::default() };
        assert_eq!(import_sidebar(&core.disk, p, "Arc", &fresh).unwrap(), Outcome { imported: 0, skipped: 1, failed: 0 }, "no visible space, no tiles");
    }

    #[test]
    fn a_closed_profile_reports_its_spaces_closed() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let mut read = Read { history: visits(HISTORY_BATCH * 2), sidebar: Some(Ok(sidebar())), ..Read::default() };
        let mut pending = PendingHistory::take(&mut read, &core.disk, p).unwrap();
        assert!(core.import_history_batch(p, &mut pending));
        core.disk.clear_history(p).unwrap();
        assert!(!core.import_history_batch(p, &mut pending));
        pending.finish(&mut read);
        let spaces = core.disk.spaces(p).unwrap().len();
        assert_eq!(reported(&core, p, read).spaces, Some(Err(Error::Closed)));
        assert_eq!(core.disk.spaces(p).unwrap().len(), spaces, "no space goes into a profile cleared meanwhile");
    }

    #[test]
    fn only_a_normal_persistent_profile_is_a_target() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let normal = core.disk.profiles().unwrap()[0].id;
        assert_eq!(core.import_target(false, normal), Ok(()));
        let lockdown = core.disk.create_profile("L", "uuid-l", false).unwrap().id;
        core.disk.set_profile_shield_level(lockdown, ShieldLevel::Lockdown).unwrap();
        assert_eq!(core.import_target(false, lockdown), Err(Refused::NotPersistent));
        let sharing = core.disk.create_profile("S", "uuid-s", false).unwrap().id;
        core.disk.set_setting(&crate::shared_key(sharing), "uuid-l").unwrap();
        assert_eq!(core.import_target(false, sharing), Err(Refused::NotPersistent), "its store is the Lockdown profile's");
        let owner = core.disk.create_profile("O", "uuid-o", false).unwrap().id;
        let locked_sharer = core.disk.create_profile("B", "uuid-b", false).unwrap().id;
        core.disk.set_setting(&crate::shared_key(locked_sharer), "uuid-o").unwrap();
        core.disk.set_profile_shield_level(locked_sharer, ShieldLevel::Lockdown).unwrap();
        assert_eq!(core.import_target(false, owner), Ok(()), "a Lockdown profile sharing this store leaves it alone");
        assert_eq!(core.import_target(false, locked_sharer), Err(Refused::NotPersistent));
        let private = core.store(true).create_profile("P", "uuid-p", true).unwrap().id;
        assert_eq!(core.import_target(true, private), Err(Refused::NotPersistent));
        let read = Read { history: Some(Ok(Parsed::default())), ..Read::default() };
        assert_eq!(core.import(lockdown, import::Browser::Arc, read, |_| panic!("nothing is written")), Err(Refused::NotPersistent));
        let read = Read { cookies: Some(Ok(Parsed::default())), ..Read::default() };
        assert_eq!(core.import(normal, import::Browser::Arc, read, |_| panic!()), Err(Refused::NotOpen), "cookies need the profile's runtime");
        let page = Bookmark::Url { title: "A".into(), url: "https://a.test/".into() };
        let parsed = Parsed { items: vec![page], skipped: 0 };
        for (private, id) in [(false, lockdown), (false, sharing), (true, private)] {
            assert_eq!(core.import_html(private, id, &parsed).map(drop), Err(Refused::NotPersistent));
        }
        assert!(core.disk.bookmarks(lockdown).unwrap().is_empty());
        assert_eq!(core.import_html(false, normal, &parsed).map(|r| r.map(|o| o.imported)), Ok(Ok(1)));
        assert!(core.export_bookmarks(false, normal).unwrap().html.contains("https://a.test/"));
        assert!(core.export_bookmarks(true, private).is_err());
    }

    fn visits(n: usize) -> Option<import::Result<Parsed<Visit>>> {
        Some(Ok(Parsed {
            items: (0..n).map(|i| Visit { url: format!("https://a.test/{i}"), title: String::new(), visited_at: i as i64 }).collect(),
            skipped: 2,
        }))
    }

    fn write_all(core: &crate::TestCore, p: Id, read: &mut Read) -> usize {
        let mut pending = PendingHistory::take(read, &core.disk, p).unwrap();
        let mut batches = 1;
        while core.import_history_batch(p, &mut pending) {
            batches += 1;
        }
        pending.finish(read);
        batches
    }

    fn reported(core: &crate::TestCore, p: Id, read: Read) -> Report {
        let report = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = report.clone();
        core.import(p, import::Browser::Chrome, read, move |r| *slot.borrow_mut() = Some(r)).unwrap();
        report.take().unwrap()
    }

    #[test]
    fn history_goes_in_by_batches_and_is_reported_once() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let mut read = Read { history: visits(HISTORY_BATCH + 3), ..Read::default() };
        assert_eq!(write_all(&core, p, &mut read), 2);
        assert_eq!(reported(&core, p, read).history, Some(Ok(Outcome { imported: HISTORY_BATCH + 3, skipped: 2, failed: 0 })));
        assert_eq!(core.disk.history(p, HISTORY_BATCH + 10).unwrap().len(), HISTORY_BATCH + 3);
        let mut again = Read { history: visits(1), ..Read::default() };
        write_all(&core, p, &mut again);
        assert_eq!(again.history_added, Some(Ok(Outcome { imported: 0, skipped: 3, failed: 0 })), "a visit already there is skipped");
    }

    #[test]
    fn a_clear_or_lockdown_during_the_import_stops_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let mut read = Read { history: visits(HISTORY_BATCH * 2), ..Read::default() };
        let mut pending = PendingHistory::take(&mut read, &core.disk, p).unwrap();
        assert!(core.import_history_batch(p, &mut pending));
        core.disk.clear_history(p).unwrap();
        assert!(!core.import_history_batch(p, &mut pending), "a cleared history is not filled again");
        pending.finish(&mut read);
        assert_eq!(read.history_added, Some(Ok(Outcome { imported: HISTORY_BATCH, skipped: 2, failed: HISTORY_BATCH })));
        assert!(core.disk.history(p, 10).unwrap().is_empty());

        let mut read = Read { history: visits(3), ..Read::default() };
        let mut pending = PendingHistory::take(&mut read, &core.disk, p).unwrap();
        core.disk.reset_profile(p, "Space").unwrap();
        assert!(!core.import_history_batch(p, &mut pending), "a profile reset meanwhile is not filled again");
        pending.finish(&mut read);

        let other = core.disk.create_profile("O", "uuid-o", false).unwrap().id;
        let mut read = Read {
            history: visits(HISTORY_BATCH * 2),
            bookmarks: Some(Ok(Parsed { items: vec![url("A", "https://a.test/")], skipped: 0 })),
            ..Read::default()
        };
        let mut pending = PendingHistory::take(&mut read, &core.disk, p).unwrap();
        core.disk.clear_history(other).unwrap();
        assert!(core.import_history_batch(p, &mut pending), "another profile's clear leaves this import going");
        core.disk.clear_history(p).unwrap();
        assert!(!core.import_history_batch(p, &mut pending));
        pending.finish(&mut read);
        let report = reported(&core, p, read);
        assert_eq!(report.history, Some(Ok(Outcome { imported: HISTORY_BATCH, skipped: 2, failed: HISTORY_BATCH })));
        assert_eq!(report.bookmarks, Some(Err(Error::Closed)), "nothing more goes into a profile cleared meanwhile");
        assert!(core.disk.bookmarks(p).unwrap().is_empty());

        let mut read = Read {
            history: visits(HISTORY_BATCH * 2),
            bookmarks: Some(Ok(Parsed { items: vec![url("A", "https://a.test/")], skipped: 0 })),
            ..Read::default()
        };
        let mut pending = PendingHistory::take(&mut read, &core.disk, p).unwrap();
        assert!(core.import_history_batch(p, &mut pending));
        core.disk.set_profile_shield_level(p, ShieldLevel::Lockdown).unwrap();
        assert!(!core.import_history_batch(p, &mut pending), "nothing more goes into a Lockdown profile");
        pending.finish(&mut read);
        let report = reported(&core, p, read);
        assert_eq!(report.history, Some(Ok(Outcome { imported: HISTORY_BATCH, skipped: 2, failed: HISTORY_BATCH })));
        assert_eq!(report.bookmarks, Some(Err(Error::Closed)), "the summary says the bookmarks were not imported");
        assert!(core.disk.bookmarks(p).unwrap().is_empty());

        let mut read = Read { history: visits(2), ..Read::default() };
        let mut pending = PendingHistory::take(&mut read, &core.disk, p).unwrap();
        let lockdown = core.disk.create_profile("L", "uuid-l", false).unwrap().id;
        core.disk.set_profile_shield_level(lockdown, ShieldLevel::Lockdown).unwrap();
        assert!(!core.import_history_batch(lockdown, &mut pending), "a Lockdown profile takes nothing");
        pending.finish(&mut read);
        assert_eq!(core.import(lockdown, import::Browser::Chrome, read, |_| panic!("nothing was written")), Err(Refused::NotPersistent));
    }

    #[test]
    fn cookies_without_a_runtime_after_the_history_went_in_are_reported_closed() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let mut read = Read { history: visits(1), cookies: Some(Ok(Parsed::default())), ..Read::default() };
        write_all(&core, p, &mut read);
        let report = reported(&core, p, read);
        assert_eq!(report.history, Some(Ok(Outcome { imported: 1, skipped: 2, failed: 0 })));
        assert_eq!(report.cookies, Some(Err(Error::Closed)));
    }

    #[test]
    fn history_and_bookmarks_import_without_a_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap()[0].id;
        let read = Read {
            history: Some(Ok(Parsed { items: vec![Visit { url: "https://a.test/".into(), title: String::new(), visited_at: 1 }], skipped: 0 })),
            bookmarks: Some(Ok(Parsed { items: vec![url("A", "https://a.test/")], skipped: 0 })),
            cookies: Some(Err(Error::KeychainDenied)),
            sidebar: None,
            history_added: None,
            history_stopped: false,
        };
        let report = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = report.clone();
        core.import(p, import::Browser::Chrome, read, move |r| *slot.borrow_mut() = Some(r)).unwrap();
        let report = report.take().unwrap();
        assert_eq!(report.cookies, Some(Err(Error::KeychainDenied)));
        assert_eq!(report.history, Some(Ok(Outcome { imported: 1, skipped: 0, failed: 0 })));
        assert_eq!(report.bookmarks.unwrap().unwrap().imported, 1);
    }
}
