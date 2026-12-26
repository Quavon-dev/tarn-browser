// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use store::{Id, Store};

use crate::github::{self, Fetch, Wanted};
use crate::theme::{self, Origin, Scheme, Source, editable_colors, parse};
use crate::theme_library::{self as library, sha256};

pub const CATALOG_SEEN_SETTING: &str = "theme_catalog_seen";
pub const DOWNLOADS_SETTING: &str = "extension_downloads";

pub fn downloads_on(store: &Store) -> bool {
    store.setting(DOWNLOADS_SETTING).ok().flatten().as_deref() != Some("off")
}

pub fn shown(raw: &str) -> String {
    let clean: String = raw.chars().filter(|c| !c.is_control() && !crate::text::is_bidi(*c)).collect();
    crate::text::bounded_title(&clean)
}

#[derive(Clone, Debug)]
pub struct Download {
    pub css: String,
    pub sha256: String,
    pub resolved: github::Resolved,
}

impl Download {
    pub fn origin(&self) -> Origin {
        Origin { repo_id: self.resolved.repo_id as i64, owner_id: self.resolved.owner_id as i64, tag: self.resolved.tag.clone(), sha256: self.sha256.clone() }
    }
}

pub enum Release<'a> {
    Named(&'a str),
    Newest(u64),
}

pub fn fetch_theme(fetch: &dyn Fetch, release: Release) -> Result<Download, String> {
    let resolved = match release {
        Release::Named(input) => github::resolve_for(fetch, &github::parse_github(input)?, Wanted::Theme)?,
        Release::Newest(repo_id) => github::latest_for(fetch, repo_id, Wanted::Theme)?,
    };
    let asset = resolved.assets.first().ok_or("This release has no theme.css file; a theme repository publishes one with each release.")?;
    let bytes = fetch.get(&asset.url, theme::MAX_THEME_BYTES as u64).map_err(|e| e.describe())?;
    let css = String::from_utf8(bytes).map_err(|_| "theme.css is not UTF-8 text.".to_owned())?;
    parse(&css, Source::Unverified).map_err(|e| e.to_string())?;
    Ok(Download { sha256: sha256(css.as_bytes()), css, resolved })
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub download: Download,
    pub existing: Option<Id>,
    pub name: String,
    pub lines: Vec<String>,
}

impl Pending {
    pub fn title(&self) -> String {
        let r = &self.download.resolved;
        format!(
            "{} \u{201C}{}\u{201D} from {} ({})?",
            if self.existing.is_some() { "Update" } else { "Install" },
            self.name,
            shown(&r.full_name),
            shown(&r.tag)
        )
    }
}

pub fn pending(store: &Store, result: Result<Download, String>, existing: Option<Id>) -> Result<Pending, (bool, String)> {
    let previous = existing.and_then(|id| store.theme(id).ok().flatten());
    let d = result.map_err(|e| (true, e))?;
    if library::withdrawn(store, &d.sha256, Some(d.resolved.repo_id)) {
        return Err((true, "This theme or one from the same repository was withdrawn as unsafe and cannot be installed.".to_owned()));
    }
    if previous.as_ref().is_some_and(|p| p.tag == d.resolved.tag && p.sha256 == d.sha256) {
        return Err((false, "This theme is up to date.".to_owned()));
    }
    let name = parse(&d.css, Source::Unverified).map(|p| p.meta.name).unwrap_or_default();
    let lines = summary(&d, previous.as_ref());
    Ok(Pending { name: if name.is_empty() { "Untitled".to_owned() } else { shown(&name) }, lines, download: d, existing })
}

pub fn confirm(store: &Store, p: &Pending, now: i64) -> Result<(Id, Option<Scheme>), String> {
    let d = &p.download;
    if library::withdrawn(store, &d.sha256, Some(d.resolved.repo_id)) {
        return Err("This was withdrawn as unsafe and cannot be installed.".to_owned());
    }
    let id = theme::save(store, p.existing.unwrap_or(0), &d.resolved.source(), &d.css, d.origin(), now)?;
    let scheme = parse(&d.css, Source::Unverified).map_or(Scheme::Dark, |t| t.meta.scheme);
    Ok((id, p.existing.is_none().then_some(scheme)))
}

pub fn catalog_configured() -> bool {
    shield::catalog::THEME_CATALOG_PUBLIC_KEY != [0; 32]
}

pub fn cached_catalog(dir: &Path) -> Option<shield::catalog::Index> {
    let (index, sig) = (std::fs::read(dir.join("index.json")).ok()?, std::fs::read(dir.join("index.sig")).ok()?);
    shield::catalog::verify_catalog(&shield::catalog::THEMES, &index, &sig, &shield::catalog::THEME_CATALOG_PUBLIC_KEY).ok()
}

pub fn fetch_catalog(fetch: &dyn Fetch, dir: &Path, last: Option<u64>, now: u64) -> Result<shield::catalog::Index, String> {
    use shield::catalog::{THEME_CATALOG_PUBLIC_KEY, THEMES, check_fetched, verify_catalog};
    let (index, sig) = github::catalog_files(fetch, &THEMES)?;
    let parsed = verify_catalog(&THEMES, &index, &sig, &THEME_CATALOG_PUBLIC_KEY).map_err(|e| e.to_string())?;
    check_fetched(&parsed, last, now).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(dir.join("index.json"), &index))
        .and_then(|()| std::fs::write(dir.join("index.sig"), &sig))
        .map_err(|e| e.to_string())?;
    Ok(parsed)
}

pub fn last_catalog(store: &Store) -> Option<u64> {
    store.setting(CATALOG_SEEN_SETTING).ok().flatten().and_then(|v| v.parse().ok())
}

pub fn catalog_fetched(store: &Store, index: &shield::catalog::Index) -> bool {
    store.set_setting(CATALOG_SEEN_SETTING, &index.version.to_string()).ok();
    merge_catalog_revocations(store, index)
}

pub fn merge_cached_catalog(store: &Store, dir: &Path) -> bool {
    catalog_configured().then(|| cached_catalog(dir)).flatten().is_some_and(|index| merge_catalog_revocations(store, &index))
}

pub fn merge_catalog_revocations(store: &Store, index: &shield::catalog::Index) -> bool {
    library::merge_revocations(store, &shield::revocations::Revocations { sha256: index.revoked.iter().map(|r| r.sha256.clone()).collect() })
}

/// An official catalog entry: a theme, a search bar effect or a backdrop. Ids are unique across them.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Theme(shield::catalog::ThemeEntry),
    Effect(shield::catalog::EffectEntry),
    Backdrop(shield::catalog::BackdropEntry),
}

impl Item {
    pub fn id(&self) -> &str {
        match self {
            Item::Theme(e) => &e.id,
            Item::Effect(e) => &e.id,
            Item::Backdrop(e) => &e.id,
        }
    }

    pub fn sha256(&self) -> &str {
        match self {
            Item::Theme(e) => &e.sha256,
            Item::Effect(e) => &e.sha256,
            Item::Backdrop(e) => &e.sha256,
        }
    }

    fn find(index: &shield::catalog::Index, id: &str) -> Option<Item> {
        let theme = index.themes.iter().find(|e| e.id == id).cloned().map(Item::Theme);
        theme
            .or_else(|| index.effects.iter().find(|e| e.id == id).cloned().map(Item::Effect))
            .or_else(|| index.backdrops.iter().find(|e| e.id == id).cloned().map(Item::Backdrop))
    }
}

/// The file of an official entry and its hash, once it matches the entry.
pub fn fetch_official(fetch: &dyn Fetch, item: &Item) -> Result<(String, String), String> {
    match item {
        Item::Theme(entry) => fetch_official_theme(fetch, entry),
        Item::Effect(entry) => fetch_official_effect(fetch, entry),
        Item::Backdrop(entry) => fetch_official_backdrop(fetch, entry),
    }
}

pub fn fetch_official_backdrop(fetch: &dyn Fetch, entry: &shield::catalog::BackdropEntry) -> Result<(String, String), String> {
    let bytes = fetch.get(&entry.url, entry.size.min(shield::catalog::MAX_BACKDROP_BYTES)).map_err(|e| e.describe())?;
    let hash = sha256(&bytes);
    if bytes.len() as u64 != entry.size || hash != entry.sha256 {
        return Err("The backdrop differs from the one the catalog lists.".to_owned());
    }
    let css = String::from_utf8(bytes).map_err(|_| "The backdrop is not UTF-8 text.".to_owned())?;
    let scene = crate::backdrop_file::parse(&css).map_err(|e| e.to_string())?.scene;
    if scene.layers.len() != usize::from(entry.layers) || scene.reacts() != entry.reacts {
        return Err("The backdrop draws something other than the catalog lists.".to_owned());
    }
    Ok((css, hash))
}

pub fn fetch_official_effect(fetch: &dyn Fetch, entry: &shield::catalog::EffectEntry) -> Result<(String, String), String> {
    let bytes = fetch.get(&entry.url, entry.size.min(shield::catalog::MAX_EFFECT_BYTES)).map_err(|e| e.describe())?;
    let hash = sha256(&bytes);
    if bytes.len() as u64 != entry.size || hash != entry.sha256 {
        return Err("The effect differs from the one the catalog lists.".to_owned());
    }
    let css = String::from_utf8(bytes).map_err(|_| "The effect is not UTF-8 text.".to_owned())?;
    let parsed = crate::effect_file::parse(&css).map_err(|e| e.to_string())?;
    if parsed.style.kind.name() != entry.kind {
        return Err("The effect draws something other than the catalog lists.".to_owned());
    }
    Ok((css, hash))
}

fn fetch_official_theme(fetch: &dyn Fetch, entry: &shield::catalog::ThemeEntry) -> Result<(String, String), String> {
    let bytes = fetch.get(&entry.url, entry.size.min(shield::catalog::MAX_THEME_BYTES)).map_err(|e| e.describe())?;
    let hash = sha256(&bytes);
    if bytes.len() as u64 != entry.size || hash != entry.sha256 {
        return Err("The theme differs from the one the catalog lists.".to_owned());
    }
    let css = String::from_utf8(bytes).map_err(|_| "The theme is not UTF-8 text.".to_owned())?;
    let parsed = parse(&css, Source::Official).map_err(|e| e.to_string())?;
    let hosts: Vec<String> = parsed.sites.iter().flat_map(|s| s.hosts.iter().map(ToString::to_string)).collect();
    if !hosts.iter().all(|h| entry.page_css && entry.hosts.contains(h)) {
        return Err("The theme styles more websites than the catalog lists.".to_owned());
    }
    Ok((css, hash))
}

/// Saves a fetched official entry; a newly installed theme comes back with its scheme, for the
/// shell to show it, and a newly installed effect or backdrop is chosen here.
pub fn save_official(
    store: &Store,
    item: &Item,
    existing: Option<Id>,
    fetched: Result<(String, String), String>,
    now: i64,
) -> Result<(Id, Option<Scheme>), String> {
    if let Some(id) = existing {
        let source = match item {
            Item::Theme(_) => store.theme(id).ok().flatten().map(|row| row.source),
            Item::Effect(_) => store.effect(id).ok().flatten().map(|row| row.source),
            Item::Backdrop(_) => store.backdrop(id).ok().flatten().map(|row| row.source),
        };
        if source.as_deref() != Some(format!("official:{}", item.id()).as_str()) {
            return Err("It was removed or replaced while it updated.".to_owned());
        }
    }
    match item {
        Item::Theme(entry) => save_official_theme(store, entry, existing, fetched, now),
        Item::Effect(entry) => save_official_effect(store, entry, existing, fetched, now).map(|id| (id, None)),
        Item::Backdrop(entry) => save_official_backdrop(store, entry, existing, fetched, now).map(|id| (id, None)),
    }
}

pub fn save_official_backdrop(
    store: &Store,
    entry: &shield::catalog::BackdropEntry,
    existing: Option<Id>,
    fetched: Result<(String, String), String>,
    now: i64,
) -> Result<Id, String> {
    let (css, sha256) = fetched?;
    if library::withdrawn(store, &sha256, None) {
        return Err("This backdrop was withdrawn as unsafe and cannot be installed.".to_owned());
    }
    let id = crate::backdrop_file::save(store, existing.unwrap_or(0), &format!("official:{}", entry.id), &css, Origin { sha256, ..Default::default() }, now)?;
    if existing.is_none() {
        library::set_backdrop_choice(store, library::BackdropChoice::Installed(id))?;
    }
    Ok(id)
}

pub fn save_official_effect(
    store: &Store,
    entry: &shield::catalog::EffectEntry,
    existing: Option<Id>,
    fetched: Result<(String, String), String>,
    now: i64,
) -> Result<Id, String> {
    let (css, sha256) = fetched?;
    if library::withdrawn(store, &sha256, None) {
        return Err("This effect was withdrawn as unsafe and cannot be installed.".to_owned());
    }
    let id = crate::effect_file::save(store, existing.unwrap_or(0), &format!("official:{}", entry.id), &css, Origin { sha256, ..Default::default() }, now)?;
    if existing.is_none() {
        library::set_effect_choice(store, library::EffectChoice::Installed(id))?;
    }
    Ok(id)
}

fn save_official_theme(
    store: &Store,
    entry: &shield::catalog::ThemeEntry,
    existing: Option<Id>,
    fetched: Result<(String, String), String>,
    now: i64,
) -> Result<(Id, Option<Scheme>), String> {
    let (css, sha256) = fetched?;
    if library::withdrawn(store, &sha256, None) {
        return Err("This was withdrawn as unsafe and cannot be installed.".to_owned());
    }
    let id = theme::save(store, existing.unwrap_or(0), &format!("official:{}", entry.id), &css, Origin { sha256, ..Default::default() }, now)?;
    let scheme = if entry.scheme == "light" { Scheme::Light } else { Scheme::Dark };
    Ok((id, existing.is_none().then_some(scheme)))
}

pub const STORE_REFUSED: &str = "Themes, effects and backdrops are not installed from links in private spaces, burner tabs or Lockdown.";
pub const STORE_NO_CATALOG: &str = "The official theme catalog is not available in this build.";
pub const STORE_DOWNLOADS_OFF: &str = "Theme, effect and backdrop downloads are off in Settings, under Connections Tarn makes.";
pub const STORE_BUSY: &str = "An install is already in progress.";
pub const STORE_UNKNOWN: &str = "This is not in the official catalog of themes, effects and backdrops.";
pub const STORE_WITHDRAWN: &str = "This was withdrawn as unsafe and cannot be installed.";
pub const STORE_CHANGED: &str = "The official catalog changed since you opened the link; open it again.";

#[derive(Clone, Debug, PartialEq)]
pub enum StoreOffer {
    Listed(Item),
    Unlisted(String),
}

impl crate::extensions::install::Listed for StoreOffer {
    fn listed(&self) -> (&str, &str) {
        match self {
            StoreOffer::Listed(e) => (e.id(), e.sha256()),
            StoreOffer::Unlisted(id) => (id, ""),
        }
    }
}

pub fn store_step(
    store: &Store,
    id: &str,
    context: crate::extensions::install::StoreContext,
    index: Option<&shield::catalog::Index>,
    now: u64,
) -> Result<StoreOffer, String> {
    let refuse = |why: &str| Err(why.to_owned());
    if !context.allowed {
        return refuse(STORE_REFUSED);
    }
    if !context.configured {
        return refuse(STORE_NO_CATALOG);
    }
    if !context.downloads {
        return refuse(STORE_DOWNLOADS_OFF);
    }
    if context.busy {
        return refuse(STORE_BUSY);
    }
    let Some(index) = index.filter(|c| !shield::catalog::is_old(c, now)) else { return Ok(StoreOffer::Unlisted(id.to_owned())) };
    let Some(item) = Item::find(index, id) else { return refuse(STORE_UNKNOWN) };
    if library::withdrawn(store, item.sha256(), None) || index.revoked.iter().any(|r| r.id == id && r.sha256 == item.sha256()) {
        return refuse(STORE_WITHDRAWN);
    }
    let source = format!("official:{id}");
    let (installed, name) = match &item {
        Item::Theme(e) => (store.themes().unwrap_or_default().iter().any(|t| t.source == source && t.sha256 == e.sha256), &e.name),
        Item::Effect(e) => (store.effects().unwrap_or_default().iter().any(|t| t.source == source && t.sha256 == e.sha256), &e.name),
        Item::Backdrop(e) => (store.backdrops().unwrap_or_default().iter().any(|t| t.source == source && t.sha256 == e.sha256), &e.name),
    };
    if installed {
        return Err(format!("\u{201C}{}\u{201D} is already installed.", shown(name)));
    }
    Ok(StoreOffer::Listed(item))
}

/// An unlisted offer is checked without the catalog, so it never comes back as an entry the user
/// has not seen.
pub fn store_confirm(
    store: &Store,
    offered: &StoreOffer,
    context: crate::extensions::install::StoreContext,
    index: Option<&shield::catalog::Index>,
    now: u64,
) -> Result<StoreOffer, String> {
    let (id, _) = crate::extensions::install::Listed::listed(offered);
    match offered {
        StoreOffer::Unlisted(_) => store_step(store, id, context, None, now),
        StoreOffer::Listed(_) => match store_step(store, id, context, index, now)? {
            current if current == *offered => Ok(current),
            _ => Err(STORE_CHANGED.to_owned()),
        },
    }
}

pub fn installed_official(store: &Store, item: &Item) -> Option<Id> {
    match item {
        Item::Theme(e) => installed_official_theme(store, &e.id),
        Item::Effect(e) => installed_official_effect(store, &e.id),
        Item::Backdrop(e) => installed_official_backdrop(store, &e.id),
    }
}

pub fn installed_official_theme(store: &Store, id: &str) -> Option<Id> {
    let source = format!("official:{id}");
    store.themes().unwrap_or_default().into_iter().find(|t| t.source == source).map(|t| t.id)
}

pub fn installed_official_effect(store: &Store, id: &str) -> Option<Id> {
    let source = format!("official:{id}");
    store.effects().unwrap_or_default().into_iter().find(|e| e.source == source).map(|e| e.id)
}

pub fn installed_official_backdrop(store: &Store, id: &str) -> Option<Id> {
    let source = format!("official:{id}");
    store.backdrops().unwrap_or_default().into_iter().find(|b| b.source == source).map(|b| b.id)
}

pub fn any_official(store: &Store) -> bool {
    let official = |source: &str| matches!(theme::source_of(source), Source::Official);
    store.themes().unwrap_or_default().iter().any(|t| official(&t.source))
        || store.effects().unwrap_or_default().iter().any(|e| official(&e.source))
        || store.backdrops().unwrap_or_default().iter().any(|b| official(&b.source))
}

pub fn store_sheet(offer: &StoreOffer) -> (String, Vec<String>, &'static str) {
    match offer {
        StoreOffer::Listed(Item::Backdrop(e)) => {
            let mut lines = vec!["From Tarn's signed official theme catalog.".to_owned()];
            if !e.author.is_empty() {
                lines.push(format!("By {}", shown(&e.author)));
            }
            let draws = match e.layers {
                0 => "Draws nothing behind the start page.".to_owned(),
                1 => "Draws 1 layer behind the start page.".to_owned(),
                n => format!("Draws {n} layers behind the start page."),
            };
            lines.push(if e.reacts { format!("{draws} It reacts to your pointer.") } else { draws });
            lines.push("Source: Official".to_owned());
            lines.push("Tarn downloads it from GitHub only when you press Install.".to_owned());
            (format!("Install the backdrop \u{201C}{}\u{201D} {}?", shown(&e.name), shown(&e.version)), lines, "Install")
        }
        StoreOffer::Listed(Item::Effect(e)) => {
            let mut lines = vec!["From Tarn's signed official theme catalog.".to_owned()];
            if !e.author.is_empty() {
                lines.push(format!("By {}", shown(&e.author)));
            }
            lines.push(format!("Draws {} around the search field.", e.kind));
            lines.push("Source: Official".to_owned());
            lines.push("Tarn downloads it from GitHub only when you press Install.".to_owned());
            (format!("Install the effect \u{201C}{}\u{201D} {}?", shown(&e.name), shown(&e.version)), lines, "Install")
        }
        StoreOffer::Listed(Item::Theme(e)) => {
            let mut lines = vec!["From Tarn's signed official theme catalog.".to_owned()];
            if !e.author.is_empty() {
                lines.push(format!("By {}", shown(&e.author)));
            }
            lines.push(if e.scheme == "light" { "A light theme.".to_owned() } else { "A dark theme.".to_owned() });
            lines.push(if e.page_css && !e.hosts.is_empty() {
                shown(&format!("Also styles these websites: {}.", e.hosts.join(", ")))
            } else {
                "Styles no websites.".to_owned()
            });
            lines.push("Source: Official".to_owned());
            lines.push("Tarn downloads it from GitHub only when you press Install.".to_owned());
            (format!("Install \u{201C}{}\u{201D} {}?", shown(&e.name), shown(&e.version)), lines, "Install")
        }
        StoreOffer::Unlisted(_) => (
            "Install an official theme?".to_owned(),
            vec![
                "A link from themes.tarnbrowser.com asks to install an official theme.".to_owned(),
                "Tarn needs the signed official theme list to show which one. It asks GitHub for the list only when you press Continue.".to_owned(),
            ],
            "Continue",
        ),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OfficialRow {
    pub entry: Item,
    pub existing: Option<Id>,
    pub action: Option<&'static str>,
    pub name: String,
    pub detail: String,
}

/// Colours a theme may leave to its other ones (`theme::following`).
const FOLLOWING: [&str; 8] = ["page", "panel", "panel-nav", "panel-row", "fog-1", "fog-2", "fog-3", "fog-4"];

/// Every official theme, effect and backdrop with what installing it would do, in that order.
pub fn official_rows(store: &Store, index: &shield::catalog::Index) -> Vec<OfficialRow> {
    let themes: Vec<(String, String, Id)> = store.themes().unwrap_or_default().into_iter().map(|t| (t.source, t.sha256, t.id)).collect();
    let effects: Vec<(String, String, Id)> = store.effects().unwrap_or_default().into_iter().map(|e| (e.source, e.sha256, e.id)).collect();
    let backdrops: Vec<(String, String, Id)> = store.backdrops().unwrap_or_default().into_iter().map(|b| (b.source, b.sha256, b.id)).collect();
    let row = |item: Item, name: &str, author: &str, version: &str, what: &str| {
        let source = format!("official:{}", item.id());
        let installed = match item {
            Item::Theme(_) => &themes,
            Item::Effect(_) => &effects,
            Item::Backdrop(_) => &backdrops,
        };
        let row_of = installed.iter().find(|(s, _, _)| *s == source);
        let action = match row_of {
            Some((_, sha, _)) if sha == item.sha256() => None,
            Some(_) => Some("Update"),
            None => Some("Install"),
        };
        let detail = format!("{}{} · {what}", if author.is_empty() { String::new() } else { format!("{} · ", shown(author)) }, shown(version));
        OfficialRow { existing: row_of.map(|(_, _, id)| *id), action, name: shown(name), detail, entry: item }
    };
    let themes = index.themes.iter().map(|e| row(Item::Theme(e.clone()), &e.name, &e.author, &e.version, &e.scheme));
    themes
        .chain(index.effects.iter().map(|e| row(Item::Effect(e.clone()), &e.name, &e.author, &e.version, &e.kind)))
        .chain(index.backdrops.iter().map(|e| row(Item::Backdrop(e.clone()), &e.name, &e.author, &e.version, "backdrop")))
        .collect()
}

pub fn summary(download: &Download, previous: Option<&store::InstalledTheme>) -> Vec<String> {
    let parsed = parse(&download.css, Source::Unverified).ok();
    let backdrop = |p: &Option<crate::theme::Parsed>| p.as_ref().and_then(|p| p.backdrop.clone()).filter(|s| !s.layers.is_empty());
    let draws = if backdrop(&parsed).is_some() { ", draw a backdrop behind the start page" } else { "" };
    let mut lines = vec![format!("Nobody reviewed this theme. It can only change colours, fonts and corners{draws}, and the colours of websites it names.")];
    let hosts: Vec<String> = parsed.iter().flat_map(|p| p.sites.iter().flat_map(|s| s.hosts.iter().map(ToString::to_string))).collect();
    let Some(previous) = previous else {
        if !hosts.is_empty() {
            lines.push(shown(&format!("Website styles for {}; they stay off until you turn them on.", hosts.join(", "))));
        }
        if let Some(scene) = backdrop(&parsed) {
            lines.push(format!("Draws a backdrop behind the start page{}.", if scene.reacts() { ", reacting to your pointer" } else { "" }));
        }
        return lines;
    };
    let source = download.resolved.source();
    lines.extend(github::provenance(
        (&previous.source, previous.owner_id as u64, &previous.tag, &previous.sha256),
        (&source, download.resolved.owner_id, &download.resolved.tag, &download.sha256),
        shown,
    ));
    let before = parse(&previous.css, Source::Unverified).ok();
    match (backdrop(&before), backdrop(&parsed)) {
        (None, Some(b)) => lines.push(format!("Adds a backdrop behind the start page{}.", if b.reacts() { ", reacting to your pointer" } else { "" })),
        (Some(_), None) => lines.push("Removes its backdrop.".to_owned()),
        (Some(a), Some(b)) if !a.reacts() && b.reacts() => lines.push("Changes its backdrop, which now reacts to your pointer.".to_owned()),
        (Some(a), Some(b)) if a != b => lines.push("Changes its backdrop.".to_owned()),
        _ => {}
    }
    if let (Some(before), Some(after)) = (&before, &parsed) {
        let follows = |p: &crate::theme::Parsed| {
            let own = editable_colors(&crate::theme::following(p.tokens, p.meta.scheme));
            move |ix: usize, c: u32| own[ix].1 == c
        };
        let (own_before, own_after) = (follows(before), follows(after));
        let mut changed: Vec<&str> = editable_colors(&before.tokens)
            .into_iter()
            .zip(editable_colors(&after.tokens))
            .enumerate()
            .filter(|(ix, (a, b))| !FOLLOWING.contains(&a.0) || !own_before(*ix, a.1) || !own_after(*ix, b.1))
            .map(|(_, pair)| pair)
            .filter(|(a, b)| a.1 != b.1 && (a.0 != "search-color" || before.tokens.search_color != after.tokens.search_color))
            .filter(|(a, _)| {
                let follows = |t: &crate::theme::Tokens| t.selected == crate::theme::accent_selection(t.accent);
                a.0 != "selected" || !follows(&before.tokens) || !follows(&after.tokens)
            })
            .map(|(a, _)| a.0)
            .collect();
        let on_accent = |t: &crate::theme::Tokens| [("on-accent", t.on_accent), ("accent-hover", t.accent_hover), ("accent-pressed", t.accent_pressed)];
        changed.extend(on_accent(&before.tokens).into_iter().zip(on_accent(&after.tokens)).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0));
        if !changed.is_empty() {
            lines.push(format!("Changes colours: {}.", changed.join(", ")));
        }
        if before.tokens.search_effect != after.tokens.search_effect {
            lines.push(format!("Changes the search bar effect to {}.", after.tokens.search_effect.label()));
        }
        let old: Vec<String> = before.sites.iter().flat_map(|s| s.hosts.iter().map(ToString::to_string)).collect();
        let added: Vec<&String> = hosts.iter().filter(|h| !old.contains(h)).collect();
        if !added.is_empty() {
            lines.push(shown(&format!("New website styles for {}.", added.iter().map(|h| h.as_str()).collect::<Vec<_>>().join(", "))));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Item;
    use super::{Download, Release, fetch_theme, summary};
    use crate::github::testing::Fake;

    const ASSET: &str = "https://github.com/o/r/releases/download/v1/theme.css";

    fn github(assets: serde_json::Value) -> Fake {
        Fake::default()
            .with("https://api.github.com/repos/o/r", json!({ "id": 1, "owner": { "id": 2 }, "full_name": "o/r" }))
            .with("https://api.github.com/repositories/1", json!({ "id": 1, "owner": { "id": 3 }, "full_name": "o/r2" }))
            .with("https://api.github.com/repositories/1/releases/latest", json!({ "tag_name": "v1", "assets": assets }))
    }

    #[test]
    fn a_theme_is_the_theme_css_asset_of_the_release() {
        let assets = json!([
            { "name": "x.zip", "browser_download_url": "https://github.com/o/r/releases/download/v1/x.zip" },
            { "name": "theme.css", "browser_download_url": ASSET },
        ]);
        let mut fake = github(assets);
        let css = "@tarn-theme { name: Got; } :root { --tarn-accent: #222 } @tarn-site a.test { a { color: red } } @tarn-layer blobs { react: follow; }";
        fake.answers.insert(ASSET.into(), Ok(css.as_bytes().to_vec()));
        let d = fetch_theme(&fake, Release::Named("o/r")).unwrap();
        assert_eq!((d.css.as_str(), d.resolved.tag.as_str(), d.resolved.source()), (css, "v1", "github:1:o/r".to_owned()));
        assert_eq!(d.sha256.len(), 64);
        let lines = summary(&d, None);
        assert!(lines[0].starts_with("Nobody reviewed") && lines[1].contains("a.test"), "{lines:?}");
        assert_eq!(lines[2], "Draws a backdrop behind the start page, reacting to your pointer.");

        let previous = store::InstalledTheme {
            source: "github:1:o/r".into(),
            owner_id: 2,
            tag: "v1".into(),
            sha256: "old".into(),
            css: ":root { --tarn-accent: #333; --tarn-search-effect: glow }".into(),
            ..Default::default()
        };
        let moved = "https://github.com/o/r2/releases/download/v1/theme.css";
        let mut renamed = github(json!([{ "name": "theme.css", "browser_download_url": moved }]));
        renamed.answers.insert(moved.into(), Ok(css.as_bytes().to_vec()));
        assert!(fetch_theme(&fake, Release::Newest(1)).is_err(), "an asset outside the repository's current name is refused");
        let update = fetch_theme(&renamed, Release::Newest(1)).unwrap();
        let lines = summary(&update, Some(&previous)).join("\n");
        assert!(!lines.contains("search-color"), "an unset search colour follows the accent silently: {lines}");
        for expected in [
            "now named o/r2",
            "another GitHub account",
            "changed although its version did not",
            "Changes colours: accent.",
            "search bar effect to None",
            "New website styles for a.test",
            "Adds a backdrop behind the start page, reacting to your pointer.",
        ] {
            assert!(lines.contains(expected), "{expected}: {lines}");
        }
        let with = |css: &str| store::InstalledTheme { css: css.into(), ..previous.clone() };
        let said = |css: &str| summary(&update, Some(&with(css))).join("\n");
        assert!(said("@tarn-layer waves { }").contains("Changes its backdrop, which now reacts to your pointer."));
        assert!(said("@tarn-layer waves { react: avoid; }").contains("Changes its backdrop."));
        assert!(summary(&update, None)[0].contains("draw a backdrop behind the start page"));
        let unchanged = said("@tarn-layer blobs { react: follow; }");
        assert!(
            ["Adds a backdrop", "Changes its backdrop", "Removes its backdrop"].iter().all(|l| !unchanged.contains(l)),
            "an unchanged backdrop is not mentioned: {unchanged}"
        );
        let without = Download { css: ":root { --tarn-accent: #222 }".into(), ..update.clone() };
        assert!(!summary(&without, None)[0].contains("backdrop"));
        assert!(summary(&without, Some(&with("@tarn-layer waves { }"))).join("\n").contains("Removes its backdrop."));
        let labelled = summary(&without, Some(&with(":root { --tarn-accent: #222; --tarn-on-accent: #fff }"))).join("\n");
        assert!(labelled.contains("Changes colours: on-accent."), "{labelled}");
    }

    #[test]
    fn official_themes_must_match_their_entry() {
        let css = ":root { --tarn-accent: #222 } @tarn-site github.com { a { color: red } }";
        let url = "https://github.com/Quavon-dev/tarn-themes/releases/download/g-1/theme.css";
        let entry = |size: usize, sha: String, hosts: &[&str]| shield::catalog::ThemeEntry {
            id: "g".into(),
            name: "G".into(),
            author: String::new(),
            version: "1".into(),
            scheme: "dark".into(),
            url: url.into(),
            sha256: sha,
            size: size as u64,
            page_css: !hosts.is_empty(),
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
        };
        let mut fake = Fake::default();
        fake.answers.insert(url.into(), Ok(css.as_bytes().to_vec()));
        let good = entry(css.len(), crate::theme_library::sha256(css.as_bytes()), &["github.com"]);
        let fetch = |e| super::fetch_official(&fake, &Item::Theme(e));
        assert_eq!(fetch(good).unwrap().0, css);
        assert!(fetch(entry(css.len(), "0".repeat(64), &["github.com"])).is_err(), "hash");
        assert!(fetch(entry(css.len() + 1, crate::theme_library::sha256(css.as_bytes()), &["github.com"])).is_err(), "size");
        assert!(fetch(entry(css.len(), crate::theme_library::sha256(css.as_bytes()), &[])).is_err(), "styles beyond the entry");
    }

    #[test]
    fn missing_foreign_and_oversized_assets_are_refused() {
        let foreign = json!([{ "name": "theme.css", "browser_download_url": "https://github.com/evil/x/releases/download/v1/theme.css" }]);
        assert!(fetch_theme(&github(foreign), Release::Named("o/r")).unwrap_err().contains("no theme.css"));
        assert!(fetch_theme(&github(json!([])), Release::Named("o/r")).unwrap_err().contains("no theme.css"));
        let mut big = github(json!([{ "name": "THEME.css", "browser_download_url": ASSET }]));
        big.answers.insert(ASSET.into(), Ok(vec![b' '; crate::theme::MAX_THEME_BYTES + 1]));
        assert!(fetch_theme(&big, Release::Named("o/r")).is_err());
        assert!(fetch_theme(&github(json!([])), Release::Named("o/r/../../x")).is_err());
    }

    #[test]
    fn a_pending_theme_is_refused_when_withdrawn_and_saved_once_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let mut fake = github(json!([{ "name": "theme.css", "browser_download_url": ASSET }]));
        let css = "@tarn-theme { name: Got; scheme: light; } :root { --tarn-accent: #222 }";
        fake.answers.insert(ASSET.into(), Ok(css.as_bytes().to_vec()));
        let p = super::pending(&store, fetch_theme(&fake, Release::Named("o/r")), None).unwrap();
        assert_eq!(p.title(), "Install \u{201C}Got\u{201D} from o/r (v1)?");
        let (id, scheme) = super::confirm(&store, &p, 1).unwrap();
        assert_eq!(scheme, Some(crate::theme::Scheme::Light));
        let again = super::pending(&store, fetch_theme(&fake, Release::Named("o/r")), Some(id));
        assert_eq!(again.unwrap_err(), (false, "This theme is up to date.".to_owned()));
        let revoked = shield::revocations::Revocations { sha256: vec![p.download.sha256.clone()] };
        crate::theme_library::merge_revocations(&store, &revoked);
        assert!(super::confirm(&store, &p, 2).is_err());
        assert!(super::pending(&store, fetch_theme(&fake, Release::Named("o/r")), None).unwrap_err().1.contains("withdrawn"));
        assert_eq!(super::pending(&store, Err("x".into()), None).unwrap_err(), (true, "x".to_owned()));
    }

    #[test]
    fn a_store_link_offers_a_listed_theme_only_when_it_may_and_holds_to_it() {
        use super::StoreOffer::{Listed, Unlisted};
        use crate::extensions::install::StoreContext;
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let entry = |id: &str, sha: &str| shield::catalog::ThemeEntry {
            id: id.into(),
            name: id.into(),
            author: "Tarn".into(),
            version: "1".into(),
            scheme: "dark".into(),
            url: String::new(),
            sha256: sha.into(),
            size: 1,
            page_css: false,
            hosts: Vec::new(),
        };
        let css = ":root { --tarn-accent: #222 }".to_owned();
        let sha = crate::theme_library::sha256(css.as_bytes());
        let index: shield::catalog::Index =
            serde_json::from_value(json!({ "kind": "tarn-theme-catalog", "version": 5, "created": 1000, "themes": [] })).unwrap();
        let index = shield::catalog::Index { themes: vec![entry("a", &sha), entry("bad", &"e".repeat(64))], ..index };
        let ok = StoreContext { allowed: true, configured: true, downloads: true, busy: false };
        let step = |id: &str, context: StoreContext, index: Option<&shield::catalog::Index>, now: u64| super::store_step(&store, id, context, index, now);
        assert_eq!(step("a", ok, Some(&index), 1000), Ok(Listed(Item::Theme(entry("a", &sha)))));
        assert_eq!(step("a", ok, None, 1000), Ok(Unlisted("a".into())), "no catalog yet");
        assert_eq!(step("a", ok, Some(&index), 1000 + 31 * 86_400), Ok(Unlisted("a".into())), "an old catalog is not shown from");
        assert_eq!(step("a", StoreContext { allowed: false, ..ok }, Some(&index), 1000), Err(super::STORE_REFUSED.to_owned()));
        assert_eq!(step("a", StoreContext { configured: false, ..ok }, None, 1000), Err(super::STORE_NO_CATALOG.to_owned()));
        assert_eq!(step("a", StoreContext { downloads: false, ..ok }, None, 1000), Err(super::STORE_DOWNLOADS_OFF.to_owned()));
        assert_eq!(step("a", StoreContext { busy: true, ..ok }, None, 1000), Err(super::STORE_BUSY.to_owned()));
        assert_eq!(step("zz", ok, Some(&index), 1000), Err(super::STORE_UNKNOWN.to_owned()));
        crate::theme_library::merge_revocations(&store, &shield::revocations::Revocations { sha256: vec!["e".repeat(64)] });
        assert_eq!(step("bad", ok, Some(&index), 1000), Err(super::STORE_WITHDRAWN.to_owned()));
        let shown = Listed(Item::Theme(entry("a", &sha)));
        assert_eq!(super::store_confirm(&store, &shown, ok, Some(&index), 1000), Ok(shown.clone()));
        assert_eq!(
            super::store_confirm(&store, &Unlisted("a".into()), ok, Some(&index), 1000),
            Ok(Unlisted("a".into())),
            "never an entry the user has not seen"
        );
        let changed = shield::catalog::Index { themes: vec![shield::catalog::ThemeEntry { version: "2".into(), ..entry("a", &sha) }], ..index.clone() };
        assert_eq!(super::store_confirm(&store, &shown, ok, Some(&changed), 1000), Err(super::STORE_CHANGED.to_owned()), "what was shown is what installs");
        super::save_official(&store, &Item::Theme(entry("a", &sha)), None, Ok((css, sha.clone())), 1).unwrap();
        assert!(step("a", ok, Some(&index), 1000).unwrap_err().contains("already installed"));
        assert!(super::installed_official_theme(&store, "a").is_some() && super::installed_official_theme(&store, "b").is_none());
        assert!(super::any_official(&store));
        let (title, lines, button) = super::store_sheet(&shown);
        assert_eq!((title.as_str(), button), ("Install \u{201C}a\u{201D} 1?", "Install"));
        assert!(lines.contains(&"Styles no websites.".to_owned()) && lines.contains(&"A dark theme.".to_owned()));
        let sites = Listed(Item::Theme(shield::catalog::ThemeEntry { page_css: true, hosts: vec!["github.com".into()], ..entry("s", &sha) }));
        assert!(super::store_sheet(&sites).1.contains(&"Also styles these websites: github.com.".to_owned()));
        let (title, lines, button) = super::store_sheet(&Unlisted("verified-safe".into()));
        assert_eq!(button, "Continue");
        assert!(!title.contains("verified-safe") && lines.iter().all(|l| !l.contains("verified-safe")), "a page's id is not shown");
    }

    #[test]
    fn official_rows_offer_install_update_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let entry = |id: &str, sha: &str| shield::catalog::ThemeEntry {
            id: id.into(),
            name: id.into(),
            author: "A".into(),
            version: "1".into(),
            scheme: "dark".into(),
            url: String::new(),
            sha256: sha.into(),
            size: 1,
            page_css: false,
            hosts: Vec::new(),
        };
        let css = ":root { --tarn-accent: #222 }".to_owned();
        let sha = crate::theme_library::sha256(css.as_bytes());
        super::save_official(&store, &Item::Theme(entry("a", &sha)), None, Ok((css.clone(), sha.clone())), 1).unwrap();
        super::save_official(&store, &Item::Theme(entry("b", &sha)), None, Ok((css, sha.clone())), 1).unwrap();
        let index: shield::catalog::Index = serde_json::from_value(json!({
            "kind": "tarn-theme-catalog", "version": 1, "created": 0, "themes": [], "revoked": [{ "id": "x", "sha256": "f".repeat(64) }]
        }))
        .unwrap();
        let glow = crate::effects::RETIRED[0].1;
        let glow_sha = crate::theme_library::sha256(glow.as_bytes());
        super::save_official(&store, &Item::Effect(effect_entry("e", "glow", &glow_sha)), None, Ok((glow.to_owned(), glow_sha.clone())), 1).unwrap();
        let index = shield::catalog::Index {
            themes: vec![entry("a", &sha), entry("b", "other"), entry("c", "x")],
            effects: vec![effect_entry("e", "glow", "changed"), effect_entry("f", "aurora", "x")],
            ..index
        };
        let actions: Vec<_> = super::official_rows(&store, &index).into_iter().map(|r| (r.action, r.detail)).collect();
        assert_eq!(actions[0], (None, "A · 1 · dark".to_owned()));
        assert_eq!((actions[1].0, actions[2].0), (Some("Update"), Some("Install")));
        assert_eq!(
            actions[3..],
            [(Some("Update"), "Tarn · 1 · glow".to_owned()), (Some("Install"), "Tarn · 1 · aurora".to_owned())],
            "installed official effects update too"
        );
        assert!(super::catalog_fetched(&store, &index));
        assert_eq!(super::last_catalog(&store), Some(1));
        assert!(crate::theme_library::withdrawn(&store, &"f".repeat(64), None));
    }

    fn effect_entry(id: &str, kind: &str, sha: &str) -> shield::catalog::EffectEntry {
        shield::catalog::EffectEntry {
            id: id.into(),
            name: "Northern Lights".into(),
            author: "Tarn".into(),
            version: "1".into(),
            kind: kind.into(),
            url: format!("https://github.com/Quavon-dev/tarn-themes/releases/download/{id}-1/effect.css"),
            sha256: sha.into(),
            size: 1,
        }
    }

    #[test]
    fn official_effects_must_match_their_entry() {
        let css = crate::effects::RETIRED[2].1;
        let sha = crate::theme_library::sha256(css.as_bytes());
        let good = shield::catalog::EffectEntry { size: css.len() as u64, ..effect_entry("aurora", "aurora", &sha) };
        let mut fake = Fake::default();
        fake.answers.insert(good.url.clone(), Ok(css.as_bytes().to_vec()));
        let fetch = |e: shield::catalog::EffectEntry| super::fetch_official(&fake, &Item::Effect(e));
        assert_eq!(fetch(good.clone()).unwrap(), (css.to_owned(), sha.clone()));
        assert!(fetch(shield::catalog::EffectEntry { sha256: "0".repeat(64), ..good.clone() }).is_err(), "hash");
        assert!(fetch(shield::catalog::EffectEntry { size: good.size + 1, ..good.clone() }).is_err(), "size");
        assert!(fetch(shield::catalog::EffectEntry { kind: "glow".into(), ..good.clone() }).unwrap_err().contains("other than the catalog"), "kind");
        let not_an_effect = ":root { --tarn-accent: #222 }";
        let wrong = shield::catalog::EffectEntry {
            size: not_an_effect.len() as u64,
            sha256: crate::theme_library::sha256(not_an_effect.as_bytes()),
            url: "https://github.com/Quavon-dev/tarn-themes/releases/download/x-1/effect.css".into(),
            ..good
        };
        fake.answers.insert(wrong.url.clone(), Ok(not_an_effect.as_bytes().to_vec()));
        assert!(super::fetch_official(&fake, &Item::Effect(wrong)).unwrap_err().contains("--tarn-effect"));
    }

    #[test]
    fn a_store_link_finds_an_effect_installs_and_chooses_it_and_refuses_it_once_withdrawn() {
        use super::StoreOffer::Listed;
        use crate::extensions::install::StoreContext;
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let css = "@tarn-effect { name: \"Northern Lights\"; } :root { --tarn-effect: aurora; --tarn-effect-colors: #3ddc97, #4c6fff }";
        let sha = crate::theme_library::sha256(css.as_bytes());
        let effect = effect_entry("northern-lights", "aurora", &sha);
        let index: shield::catalog::Index =
            serde_json::from_value(json!({ "kind": "tarn-theme-catalog", "version": 5, "created": 1000, "themes": [] })).unwrap();
        let index = shield::catalog::Index { effects: vec![effect.clone()], ..index };
        let ok = StoreContext { allowed: true, configured: true, downloads: true, busy: false };
        let offer = super::store_step(&store, "northern-lights", ok, Some(&index), 1000).unwrap();
        assert_eq!(offer, Listed(Item::Effect(effect.clone())));
        assert_eq!(crate::extensions::install::Listed::listed(&offer), ("northern-lights", sha.as_str()));
        assert_eq!(super::store_confirm(&store, &offer, ok, Some(&index), 1000), Ok(offer.clone()));
        let (title, lines, button) = super::store_sheet(&offer);
        assert_eq!((title.as_str(), button), ("Install the effect \u{201C}Northern Lights\u{201D} 1?", "Install"));
        for line in ["By Tarn", "Draws aurora around the search field.", "Source: Official", "Tarn downloads it from GitHub only when you press Install."] {
            assert!(lines.contains(&line.to_owned()), "{line}: {lines:?}");
        }
        let Listed(item) = &offer else { unreachable!() };
        assert_eq!(super::installed_official(&store, item), None);
        let (id, scheme) = super::save_official(&store, item, None, Ok((css.to_owned(), sha.clone())), 1).unwrap();
        assert_eq!((scheme, super::installed_official(&store, item)), (None, Some(id)));
        assert_eq!(crate::theme_library::effect_choice(&store), crate::theme_library::EffectChoice::Installed(id), "a new effect is chosen");
        assert!(super::any_official(&store));
        assert!(super::store_step(&store, "northern-lights", ok, Some(&index), 1000).unwrap_err().contains("already installed"));
        crate::theme_library::set_effect_choice(&store, crate::theme_library::EffectChoice::None).unwrap();
        super::save_official(&store, item, Some(id), Ok((css.to_owned(), sha.clone())), 2).unwrap();
        assert_eq!(crate::theme_library::effect_choice(&store), crate::theme_library::EffectChoice::None, "an update leaves the choice alone");
        assert_eq!(store.effect(id).unwrap().unwrap().installed_at, 1);
        store.delete_effect(id).unwrap();
        let file = crate::theme_library::add_effect(&store, ":root { --tarn-effect: glow }", 2).unwrap();
        assert_eq!(file, id, "a file takes the freed id");
        assert!(super::save_official(&store, item, Some(id), Ok((css.to_owned(), sha.clone())), 3).unwrap_err().contains("removed or replaced"));
        assert_eq!(store.effect(id).unwrap().unwrap().source, "file", "an update in flight never overwrites another effect");
        store.delete_effect(id).unwrap();
        let withdrawn =
            shield::catalog::Index { revoked: vec![shield::catalog::Revoked { id: "northern-lights".into(), sha256: sha.clone() }], ..index.clone() };
        assert!(super::catalog_fetched(&store, &withdrawn));
        store.delete_effect(id).unwrap();
        assert_eq!(super::store_step(&store, "northern-lights", ok, Some(&index), 1000), Err(super::STORE_WITHDRAWN.to_owned()));
        assert!(super::save_official(&store, item, None, Ok((css.to_owned(), sha)), 3).unwrap_err().contains("withdrawn"));
    }

    const RAIN: &str = "@tarn-backdrop { name: \"Night Rain\"; } @tarn-layer gradient { } @tarn-layer particles { motion: fall; react: avoid; }";

    fn backdrop_entry(id: &str, css: &str) -> shield::catalog::BackdropEntry {
        shield::catalog::BackdropEntry {
            id: id.into(),
            name: "Night Rain".into(),
            author: "Tarn".into(),
            version: "1".into(),
            layers: 2,
            reacts: true,
            url: format!("https://github.com/Quavon-dev/tarn-themes/releases/download/{id}-1/backdrop.css"),
            sha256: crate::theme_library::sha256(css.as_bytes()),
            size: css.len() as u64,
        }
    }

    #[test]
    fn official_backdrops_must_match_their_entry() {
        use shield::catalog::BackdropEntry;
        let good = backdrop_entry("night-rain", RAIN);
        let mut fake = Fake::default();
        fake.answers.insert(good.url.clone(), Ok(RAIN.as_bytes().to_vec()));
        let fetch = |e: BackdropEntry| super::fetch_official(&fake, &Item::Backdrop(e));
        assert_eq!(fetch(good.clone()).unwrap(), (RAIN.to_owned(), good.sha256.clone()));
        assert!(fetch(BackdropEntry { sha256: "0".repeat(64), ..good.clone() }).is_err(), "hash");
        assert!(fetch(BackdropEntry { size: good.size + 1, ..good.clone() }).is_err(), "size");
        assert!(fetch(BackdropEntry { layers: 3, ..good.clone() }).unwrap_err().contains("other than the catalog"), "layers");
        assert!(fetch(BackdropEntry { reacts: false, ..good.clone() }).unwrap_err().contains("other than the catalog"), "reactions");
        let not_a_backdrop = "@tarn-layer waves { }";
        let wrong =
            BackdropEntry { url: "https://github.com/Quavon-dev/tarn-themes/releases/download/x-1/backdrop.css".into(), ..backdrop_entry("x", not_a_backdrop) };
        fake.answers.insert(wrong.url.clone(), Ok(not_a_backdrop.as_bytes().to_vec()));
        assert!(super::fetch_official(&fake, &Item::Backdrop(wrong)).unwrap_err().contains("not a backdrop"));
    }

    #[test]
    fn a_store_link_finds_a_backdrop_installs_and_chooses_it_and_refuses_it_once_withdrawn() {
        use super::StoreOffer::Listed;
        use crate::extensions::install::StoreContext;
        use crate::theme_library::{BackdropChoice, backdrop_choice, set_backdrop_choice};
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let backdrop = backdrop_entry("night-rain", RAIN);
        let sha = backdrop.sha256.clone();
        let index: shield::catalog::Index =
            serde_json::from_value(json!({ "kind": "tarn-theme-catalog", "version": 5, "created": 1000, "themes": [] })).unwrap();
        let index = shield::catalog::Index { backdrops: vec![backdrop.clone()], ..index };
        let ok = StoreContext { allowed: true, configured: true, downloads: true, busy: false };
        let offer = super::store_step(&store, "night-rain", ok, Some(&index), 1000).unwrap();
        assert_eq!(offer, Listed(Item::Backdrop(backdrop.clone())));
        assert_eq!(crate::extensions::install::Listed::listed(&offer), ("night-rain", sha.as_str()));
        assert_eq!(super::store_confirm(&store, &offer, ok, Some(&index), 1000), Ok(offer.clone()));
        for refused in [StoreContext { allowed: false, ..ok }, StoreContext { downloads: false, ..ok }, StoreContext { busy: true, ..ok }] {
            assert!(super::store_step(&store, "night-rain", refused, Some(&index), 1000).is_err());
        }
        let (title, lines, button) = super::store_sheet(&offer);
        assert_eq!((title.as_str(), button), ("Install the backdrop \u{201C}Night Rain\u{201D} 1?", "Install"));
        for line in [
            "By Tarn",
            "Draws 2 layers behind the start page. It reacts to your pointer.",
            "Source: Official",
            "Tarn downloads it from GitHub only when you press Install.",
        ] {
            assert!(lines.contains(&line.to_owned()), "{line}: {lines:?}");
        }
        let calm = Listed(Item::Backdrop(shield::catalog::BackdropEntry { layers: 1, reacts: false, ..backdrop.clone() }));
        assert!(super::store_sheet(&calm).1.contains(&"Draws 1 layer behind the start page.".to_owned()), "no pointer line when nothing reacts");
        let Listed(item) = &offer else { unreachable!() };
        assert_eq!(super::installed_official(&store, item), None);
        assert!(!super::any_official(&store));
        let (id, scheme) = super::save_official(&store, item, None, Ok((RAIN.to_owned(), sha.clone())), 1).unwrap();
        assert_eq!((scheme, super::installed_official(&store, item)), (None, Some(id)));
        assert_eq!(super::installed_official_backdrop(&store, "night-rain"), Some(id));
        assert_eq!(backdrop_choice(&store), BackdropChoice::Installed(id), "a new backdrop is chosen");
        assert!(super::any_official(&store));
        assert!(super::store_step(&store, "night-rain", ok, Some(&index), 1000).unwrap_err().contains("already installed"));
        set_backdrop_choice(&store, BackdropChoice::None).unwrap();
        super::save_official(&store, item, Some(id), Ok((RAIN.to_owned(), sha.clone())), 2).unwrap();
        assert_eq!(backdrop_choice(&store), BackdropChoice::None, "an update leaves the choice alone");
        assert_eq!(store.backdrop(id).unwrap().unwrap().installed_at, 1);
        let rows = super::official_rows(
            &store,
            &shield::catalog::Index { backdrops: vec![backdrop_entry("night-rain", "changed"), backdrop_entry("snow", "x")], ..index.clone() },
        );
        let actions: Vec<_> = rows.into_iter().map(|r| (r.action, r.detail, r.existing)).collect();
        assert_eq!(actions, [(Some("Update"), "Tarn · 1 · backdrop".to_owned(), Some(id)), (Some("Install"), "Tarn · 1 · backdrop".to_owned(), None)]);
        let withdrawn = shield::catalog::Index { revoked: vec![shield::catalog::Revoked { id: "night-rain".into(), sha256: sha.clone() }], ..index.clone() };
        assert!(super::catalog_fetched(&store, &withdrawn));
        assert_eq!(crate::theme_library::backdrop_rows(&store)[0].badge, "Withdrawn as unsafe");
        store.delete_backdrop(id).unwrap();
        let file = crate::theme_library::add_backdrop(&store, "@tarn-backdrop { name: \"F\"; author: \"A\"; version: \"1\"; }", 2).unwrap();
        assert_eq!(file, id, "a file takes the freed id");
        assert!(super::save_official(&store, item, Some(id), Ok((RAIN.to_owned(), sha.clone())), 3).unwrap_err().contains("removed or replaced"));
        assert_eq!(store.backdrop(id).unwrap().unwrap().source, "file", "an update in flight never overwrites another backdrop");
        store.delete_backdrop(id).unwrap();
        assert_eq!(super::store_step(&store, "night-rain", ok, Some(&index), 1000), Err(super::STORE_WITHDRAWN.to_owned()));
        assert!(super::save_official(&store, item, None, Ok((RAIN.to_owned(), sha.clone())), 3).unwrap_err().contains("withdrawn"));
        let dir2 = tempfile::tempdir().unwrap();
        let fresh = store::Store::open(dir2.path()).unwrap();
        crate::theme_library::merge_revocations(&fresh, &shield::revocations::Revocations { sha256: vec![sha.clone()] });
        assert!(
            super::save_official(&fresh, item, None, Ok((RAIN.to_owned(), sha)), 1).unwrap_err().contains("withdrawn"),
            "the filter bundle's revocations hold too"
        );
    }
}
