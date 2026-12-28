// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The extensions of the profile shown: installing one, always with its consent card (S18), and
//! what each may do and reach.

use std::path::PathBuf;
use std::time::Instant;

use browser_core::ext_package::MAX_ARCHIVE_BYTES;
use browser_core::extensions::install::{self, Fetched, Pending, Slot, StoreCatalog, StoreContext, StoreSheet};
use browser_core::extensions::{
    EVERY_SITE_SETTING, Install, STORE_URL, WEB_STORE_NOTE, badge, every_site_setting, may_use, may_use_all_sites, updatable, web_store_page,
};
use browser_core::github::Asset;
use browser_core::settings_layout::Fold;
use browser_core::tabs::TabKey;
use browser_core::tarn_ext::runtime::Reason;
use browser_core::tarn_ext::servers::{self, EVERY};
use browser_core::text::bounded_title;
use browser_core::theme_fetch::{downloads_on, shown};
use browser_core::toast::Tone;
use engine::tarn_ext::PageKind;
use serde_json::{Value, json};
use shield::catalog::Index;
use store::{Id, InstalledExtension};

use super::rows::{self, act, acts, block, call, field, form, item, opens, says, small, switch, with};
use super::{Ctx, asks, back, fold_row, show, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::device::{Device, Transport};
use crate::picked::Picked;
use crate::session::{Out, Session};
use crate::shell::Shell;

const NO_WORLDS: &str = "Content scripts are not supported by this Android System WebView. Extensions' network rules, pages and storage still work.";
const NOT_HERE: &str =
    "Extensions never run in a private space, a burner tab or a profile at Lockdown. Switch to the space of a profile that is not at Lockdown to manage them.";
const DOWNLOADS_OFF: &str = "Theme and extension downloads are off.";
const PACKED: &str = "extensionFolder";
pub(super) const REPO: &str = "repository";
pub(super) const SERVER: &str = "server";

#[derive(Default)]
pub(super) struct Kept {
    busy: Option<&'static str>,
    pending: Option<Card>,
    cards: u64,
    choice: Option<(String, Vec<Asset>)>,
    catalog: Option<Index>,
    sheet: StoreSheet,
}

/// The consent card on screen; its number and age keep a press meant for another card out.
struct Card {
    number: u64,
    since: Instant,
    pending: Pending,
}

impl Kept {
    fn waits(&self) -> bool {
        self.busy.is_some() || self.pending.is_some() || self.choice.is_some()
    }

    fn drop_waiting(&mut self) {
        self.choice = None;
        if let Some(card) = self.pending.take() {
            card.pending.slot.discard();
        }
    }
}

/// What an install says it can do; extensions have a page of their own in this Settings.
fn lines(pending: &Pending) -> Vec<String> {
    pending.lines().iter().map(|line| line.replace("Extensions & AI", "Extensions")).collect()
}

fn now_secs() -> u64 {
    (browser_core::now() / 1000) as u64
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// The persistent profile shown and its data-store seed; `None` where no extension may run.
fn managed<D: Platform>(s: &Shell<D>) -> Option<(Id, String)> {
    let (private, id) = s.model.profile()?;
    let level = s.core.disk.profile(id).ok()?.shield_level;
    may_use(private, s.model.burner_shown(), level).then_some(())?;
    Some((id, s.core.profiles.borrow().get(&(false, id))?.own_store.clone()))
}

fn installed<D: Platform>(s: &Shell<D>) -> Vec<InstalledExtension> {
    managed(s).map(|(id, _)| s.core.disk.extensions(id).unwrap_or_default()).unwrap_or_default()
}

fn catalog_dir<D: Platform>(s: &Shell<D>) -> PathBuf {
    s.ext.root.with_file_name("catalog-extensions")
}

fn card(key: &str, title: String, lines: Vec<String>, acts: Vec<Value>) -> Value {
    rows::row("question", key, "", "", json!({ "title": title, "lines": lines, "acts": acts }))
}

fn bare(act: &str) -> Value {
    call(act, json!({}))
}

fn agreed(label: &str, call: Value) -> Value {
    with(act(label, with(call, json!({ "confirmed": true }))), json!({ "main": true, "waits": crate::cards::waits(true) }))
}

/// What waits for the user, above every page of extensions.
fn head<D: Platform>(s: &Shell<D>) -> Vec<Value> {
    if managed(s).is_none() {
        return vec![block("", "", vec![says("notHere", "muted", NOT_HERE)])];
    }
    let kept = &s.settings.extensions;
    let mut rows = Vec::new();
    if !D::Device::worlds_supported() {
        rows.push(says("worlds", "warning", NO_WORLDS));
    }
    rows.extend(kept.busy.map(|busy| says("busy", "muted", busy)));
    rows.extend(kept.sheet.shown().map(|offer| {
        let (title, lines) = install::store_sheet(&offer.entry);
        card("offer", title, lines, vec![agreed("Install", bare("takeOffer")), act("Cancel", bare("dropOffer"))])
    }));
    rows.extend(kept.pending.as_ref().map(|Card { number, pending, .. }| {
        let yes = if pending.slot.previous.is_some() { "Update" } else { "Install" };
        let install = call("installExtension", json!({ "card": number }));
        card("consent", pending.title(), lines(pending), vec![agreed(yes, install), act("Cancel", bare("dropExtension"))])
    }));
    rows.extend(kept.choice.as_ref().map(|(_, assets)| {
        let assets = assets.iter().map(|a| act(shown(&a.name), call("extensionAsset", json!({ "url": a.url }))));
        acts("asset", "This release has several packages. Choose one:", "", assets.chain([act("Cancel", bare("dropExtension"))]).collect())
    }));
    if rows.is_empty() { Vec::new() } else { vec![block("", "", rows)] }
}

pub(super) fn page<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let mut blocks = head(s);
    if managed(s).is_none() {
        return blocks;
    }
    let list: Vec<Value> = installed(s)
        .iter()
        .map(|r| {
            let row = opens(&format!("extension:{}", r.install_id), &shown(&r.name), &version(r), &format!("extension:{}", r.install_id));
            with(row, json!({ "value": if r.enabled { "On" } else { "Off" } }))
        })
        .collect();
    let none = "No extensions yet. An extension runs only on the sites you allow, never in private spaces, burner tabs or Lockdown.";
    blocks.push(block("Installed", "", if list.is_empty() { vec![says("none", "muted", none)] } else { list }));
    let idle = json!({ "enabled": !s.settings.extensions.waits() });
    let repo = field("repo", "GitHub repository", c.open.draft(REPO, "repo").unwrap_or_default(), "owner/repository");
    let file = with(act("Choose File…", bare("extensionFile")), json!({ "pick": { "kind": "file", "types": ["*/*"], "max": MAX_ARCHIVE_BYTES } }));
    let github =
        "An extension from a repository's release. Tarn asks GitHub only when you press Install. A Chrome Web Store link or extension id opens its store page.";
    blocks.push(block(
        "Add",
        "",
        vec![
            acts(
                "store",
                "Tarn's extension store",
                "Official extensions with screenshots and search; Install in Tarn asks here first.",
                vec![act("Open", bare("extensionStore"))],
            ),
            form(REPO, "From GitHub", github, vec![repo], vec![with(act("Install", bare("extensionRepo")), idle.clone())]),
            acts(
                "package",
                "A folder or package file",
                "An unpacked extension folder, or a .zip, .crx or .xpi package. Nobody reviewed it.",
                vec![with(act("Choose Folder…", bare("pickExtensionFolder")), idle.clone()), with(with(file, idle), json!({ "main": true }))],
            ),
        ],
    ));
    let folds = [Fold::OfficialExtensions, Fold::ExtensionAccess];
    let more = folds.into_iter().filter_map(|fold| Some(fold_row(fold, super::fold_page(s, fold)?, None)));
    blocks.push(block("More", "", more.collect()));
    blocks
}

fn version(r: &InstalledExtension) -> String {
    format!("{} · {}", shown(&r.version), badge(&r.source))
}

pub(super) fn official<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let mut blocks = head(s);
    if managed(s).is_none() {
        return blocks;
    }
    let kept = &s.settings.extensions;
    let idle = json!({ "enabled": !kept.waits() });
    let ask = with(act("Show Official Extensions", bare("officialExtensions")), idle.clone());
    blocks.push(block("", "", vec![acts("show", "Reviewed and signed by Tarn", "Tarn asks GitHub for the list only when you ask for it.", vec![ask])]));
    let listed = kept.catalog.as_ref().map(|index| install::catalog_rows(index, &installed(s))).unwrap_or_default();
    let rows: Vec<Value> = listed
        .into_iter()
        .map(|(id, name, description, version, has)| {
            let get = with(act("Install", call("officialExtension", json!({ "id": id }))), idle.clone());
            let detail = if has { format!("{version} · Installed · {description}") } else { format!("{version} · {description}") };
            item(&format!("official:{id}"), &name, &detail, if has { Vec::new() } else { vec![get] })
        })
        .collect();
    if !rows.is_empty() {
        blocks.push(block("", "", rows));
    }
    blocks
}

pub(super) fn access<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let on = every_site_setting(c.s.core.disk.setting(EVERY_SITE_SETTING).ok().flatten().as_deref());
    let turn = |on| call("everySite", json!({ "on": on }));
    let row = switch("everySite", "App and Official extensions use every site they list", "", on, turn);
    vec![block("", "Unverified extensions always ask on each site.", vec![row])]
}

pub(super) fn title<D: Platform>(s: &Shell<D>, id: &str) -> String {
    installed(s).iter().find(|r| r.install_id == id).map_or_else(|| "Extension".to_owned(), |r| shown(&r.name))
}

pub(super) fn one<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    let s = c.s;
    let mut blocks = head(s);
    let rows = installed(s);
    let Some(r) = rows.iter().find(|r| r.install_id == id) else { return blocks };
    let of = |more: Value| with(json!({ "id": id }), more);
    let turn = |act: &'static str| move |on: bool| call(act, json!({ "id": id, "on": on }));
    let mut own = vec![switch("on", "On in this profile", "", r.enabled, turn("extensionOn"))];
    if may_use_all_sites(&r.source) {
        own.push(switch("sites", "Every site it lists", "", r.all_sites, turn("extensionSites")));
    }
    own.extend(
        browser_core::tarn_ext::switches(r)
            .into_iter()
            .map(|(api, on)| switch(&format!("api:{api}"), &format!("API: {api}"), "", on, |on| call("extensionApi", of(json!({ "api": api, "on": on }))))),
    );
    blocks.push(block("", &version(r), own));
    if let Some((granted, every)) = s.server_grants(r.profile_id, id) {
        let set = |server: &str, on: bool| call("extensionServer", of(json!({ "server": server, "on": on })));
        let mut reach: Vec<Value> = granted
            .iter()
            .map(|server| {
                let name = if server == EVERY { "Every server, including those on your network" } else { server };
                item(&format!("server:{server}"), name, "", vec![small("trash", format!("Remove {name}"), set(server, false))])
            })
            .collect();
        let typed = c.open.draft(SERVER, "server").unwrap_or_default();
        let server = field("server", "Server address", typed, "https://vault.example or http://192.168.1.10:8080");
        let mut add = vec![act("Add Server", call("extensionServer", of(json!({ "on": true }))))];
        if every && !granted.iter().any(|g| g == EVERY) {
            add.push(act("Allow Every Server…", set(EVERY, true)));
        }
        reach.push(form(SERVER, "", "", vec![server], add));
        let note =
            if granted.is_empty() { "Its own pages reach no server beyond what sites allow them." } else { "Its own pages may reach the servers listed here." };
        blocks.push(block("Servers", note, reach));
    }
    let mut end = Vec::new();
    if s.ext.rt.has_options(r.profile_id, id) {
        end.push(act("Options", call("extensionOptions", of(json!({})))));
    }
    end.push(act("Forget Site Answers", call("extensionForget", of(json!({})))));
    if updatable(&r.source) {
        end.push(with(act("Check for Update", call("extensionUpdate", of(json!({})))), json!({ "enabled": !s.settings.extensions.waits() })));
    }
    end.push(with(act("Remove…", call("removeExtension", of(json!({})))), json!({ "danger": true })));
    blocks.push(block("", "", vec![acts("acts", "", "", end)]));
    blocks
}

/// Lets go of a card another profile was asked for, and shows the catalog fetched before until the
/// user asks for a newer one.
pub(super) fn opened<D: Platform>(s: &mut Shell<D>) {
    let here = managed(s).map(|(id, _)| id);
    if s.settings.extensions.pending.as_ref().is_some_and(|card| here != Some(card.pending.slot.profile_id)) {
        s.settings.extensions.drop_waiting();
    }
    if install::catalog_configured() && s.settings.extensions.catalog.is_none() {
        s.settings.extensions.catalog = install::cached_catalog(&catalog_dir(s), &install::catalog_key());
    }
}

fn every_server(typed: &str) -> bool {
    typed == EVERY || servers::requested(typed).as_deref() == Some(EVERY)
}

pub(super) fn question<D: Platform>(s: &Shell<D>, name: &str, args: &Value) -> Option<Value> {
    let named = || installed(s).into_iter().find(|r| r.install_id == text(args, "id"));
    Some(match name {
        "removeExtension" => {
            let title = format!("Remove the extension \u{201C}{}\u{201D}?", bounded_title(&named()?.name));
            asks(title, "Its files and the data it stored are deleted.", "Remove")
        }
        "extensionServer" if args["on"] == true && every_server(text(args, "server")) => {
            let (title, detail) = servers::question(&shown(&named()?.name), &[EVERY.to_owned()]);
            with(asks(title, &detail, "Allow"), json!({ "secure": true }))
        }
        "installExtension" => {
            let pending = &s.settings.extensions.pending.as_ref()?.pending;
            let yes = if pending.slot.previous.is_some() { "Update" } else { "Install" };
            with(asks(pending.title(), &lines(pending).join("\n"), yes), json!({ "danger": false, "secure": true }))
        }
        "takeOffer" => {
            let (title, lines) = install::store_sheet(&s.settings.extensions.sheet.shown()?.entry);
            with(asks(title, &lines.join("\n"), "Install"), json!({ "danger": false, "secure": true }))
        }
        _ => return None,
    })
}

/// Runs `work` for the install `id` of the profile shown and loads what it changed.
fn change<D: Platform>(s: &mut Shell<D>, page: &str, id: &str, done: &str, work: impl FnOnce(&mut Shell<D>, &InstalledExtension) -> Result<(), String>) {
    let Some(r) = installed(s).into_iter().find(|r| r.install_id == id) else { return };
    let result = work(s, &r);
    s.settings.report(page, result, done);
    s.load_extensions(r.profile_id);
}

/// Fetches or reads `what` off the shell's thread; what comes back asks for consent, unless the
/// user agreed to exactly that catalog entry (`offered`) in the store's card.
fn fetch<D: Platform>(s: &mut Shell<D>, page: &str, what: Install, update_of: Option<&str>, picked: Option<Picked>, offered: Option<String>) {
    if s.settings.extensions.waits() && offered.is_none() {
        return;
    }
    let Some((profile, seed)) = managed(s) else { return };
    if what.needs_network() && !downloads_on(&s.core.disk) {
        return s.settings.say(page, Tone::Warning, DOWNLOADS_OFF);
    }
    let slot = match install::slot(&s.core.disk, profile, &s.ext.root, update_of, new_id) {
        Ok(slot) => slot,
        Err(why) => return s.settings.say(page, Tone::Warning, why),
    };
    let (revoked, locales, page) = (install::revoked(&s.core.disk), s.ext.locales.clone(), page.to_owned());
    s.settings.extensions.busy = Some(if what.needs_network() { "Downloading\u{2026}" } else { "Unpacking\u{2026}" });
    s.off_thread(move || {
        let fetched = install::fetch(&Transport::<D::Device>::default(), what, &slot, &revoked, &seed, &locales);
        drop(picked);
        move |s: &mut Shell<D>| arrived(s, &page, slot, fetched, offered)
    });
}

fn arrived<D: Platform>(s: &mut Shell<D>, page: &str, slot: Slot, fetched: Result<Fetched, String>, offered: Option<String>) {
    s.settings.extensions.busy = None;
    let name = slot.previous.as_ref().map(|p| shown(&p.name)).unwrap_or_default();
    let pending = match fetched {
        Ok(Fetched::Offer(offer)) => install::pending(slot, offer),
        Ok(Fetched::Choose(input, assets)) => return s.settings.extensions.choice = Some((input, assets)),
        Ok(Fetched::Current) => Err(up_to_date(&name)),
        Err(why) => Err(why),
    };
    match pending {
        Ok(pending) if offered.is_some_and(|id| install::store_confirmed(&id, &pending.row.source)) => finish(s, page, &pending),
        Ok(pending) => {
            let kept = &mut s.settings.extensions;
            kept.cards += 1;
            kept.pending = Some(Card { number: kept.cards, since: Instant::now(), pending });
        }
        Err(why) => s.settings.say(page, Tone::Warning, why),
    }
}

fn up_to_date(name: &str) -> String {
    format!("{name}: this extension is up to date.")
}

fn finish<D: Platform>(s: &mut Shell<D>, page: &str, pending: &Pending) {
    let update = pending.slot.previous.is_some();
    let saved = install::confirm(&s.core.disk, pending);
    if saved == Ok(true) {
        s.ext.rt.expect(pending.slot.profile_id, &pending.row.install_id, if update { Reason::Update } else { Reason::Install });
    }
    let done = if update { "Updated." } else { "Installed. It asks on each site before it runs there." };
    s.settings.report(page, saved.map(drop), done);
    s.load_extensions(pending.slot.profile_id);
}

fn store_check<D: Platform, R>(s: &Shell<D>, tab: TabKey, step: impl FnOnce(StoreContext, StoreCatalog) -> R) -> R {
    let (kept, store) = (&s.settings.extensions, &s.core.disk);
    let allowed = managed(s).is_some() && s.store_link_allowed(tab, STORE_URL);
    let context = StoreContext { allowed, configured: install::catalog_configured(), downloads: downloads_on(store), busy: kept.waits() };
    step(context, StoreCatalog { index: kept.catalog.as_ref(), now: now_secs(), revoked: &install::revoked(store), installed: &installed(s) })
}

pub(super) fn store_link<D: Platform>(s: &mut Shell<D>, tab: TabKey, id: &str, now: Instant) -> Result<(), String> {
    opened(s);
    let mut sheet = s.settings.extensions.sheet.clone();
    store_check(s, tab, |context, catalog| sheet.offer(tab, id, context, catalog, now))?;
    s.settings.extensions.sheet = sheet;
    Ok(())
}

fn take_offer<D: Platform>(s: &mut Shell<D>, page: &str, now: Instant) {
    let Some(token) = s.settings.extensions.sheet.shown().map(|o| o.token.clone()) else { return };
    let Some(offer) = s.settings.extensions.sheet.take(&token, now) else { return };
    match store_check(s, offer.tab, |context, catalog| install::store_confirm(&offer.entry, context, catalog)) {
        Ok(entry) => fetch(s, page, Install::Official(*entry), None, None, Some(offer.entry.id)),
        Err(why) => s.settings.say(page, Tone::Warning, why),
    }
}

fn ask_official<D: Platform>(s: &mut Shell<D>, page: &str) {
    if s.settings.extensions.waits() {
        return;
    }
    if !downloads_on(&s.core.disk) {
        return s.settings.say(page, Tone::Warning, DOWNLOADS_OFF);
    }
    let last = s.core.disk.setting(install::CATALOG_SEEN_SETTING).ok().flatten().and_then(|v| v.parse().ok());
    let (page, dir) = (page.to_owned(), catalog_dir(s));
    s.settings.extensions.busy = Some("Loading the official catalog\u{2026}");
    s.off_thread(move || {
        let found = install::fetch_catalog(&Transport::<D::Device>::default(), &dir, last, now_secs(), &install::catalog_key());
        move |s: &mut Shell<D>| {
            s.settings.extensions.busy = None;
            let listed = found.map(|index| {
                install::catalog_fetched(&s.core.disk, &index);
                s.settings.extensions.catalog = Some(index);
            });
            s.settings.report(&page, listed, "");
        }
    });
}

/// Packs the folder the user picked into the app's cache folder and reads it like a package file.
fn read_folder<D: Platform>(s: &mut Shell<D>, page: &str, grant: String) {
    if s.settings.extensions.waits() || managed(s).is_none() {
        return s.release_folder(&grant);
    }
    let page = page.to_owned();
    s.settings.extensions.busy = Some("Unpacking\u{2026}");
    s.off_thread(move || {
        let packed = D::Device::open_folder(&grant).and_then(|folder| D::Device::packed(&folder)).and_then(|zip| {
            let file = D::cache_dir().unwrap_or_else(std::env::temp_dir).join(format!("tarn-ext-{}.zip", new_id()));
            std::fs::write(&file, zip).map(|()| file)
        });
        move |s: &mut Shell<D>| {
            s.settings.extensions.busy = None;
            s.release_folder(&grant);
            match packed {
                Ok(file) => read_file(s, &page, &file, "folder"),
                Err(e) => s.settings.say(&page, Tone::Warning, format!("The folder could not be read: {e}")),
            }
        }
    });
}

fn read_file<D: Platform>(s: &mut Shell<D>, page: &str, path: &std::path::Path, what: &str) {
    match Picked::new::<D>(path) {
        Ok(picked) => {
            let file = picked.path().to_owned();
            fetch(s, page, Install::File(file), None, Some(picked), None);
        }
        Err(_) => s.settings.say(page, Tone::Warning, format!("The {what} could not be read.")),
    }
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, page: &str, name: &str, args: &Value, now: Instant) -> Option<Out> {
    let (id, on) = (text(args, "id").to_owned(), args["on"] == true);
    let draft =
        |session: &Session<D>, key: &str, name: &str| session.settings.as_ref().and_then(|open| open.draft(key, name)).unwrap_or_default().trim().to_owned();
    let clear = |session: &mut Session<D>, key: &str| session.settings.iter_mut().for_each(|open| _ = open.drafts.remove(key));
    let (repo, typed) = (draft(session, REPO, "repo"), draft(session, SERVER, "server"));
    let s = &mut session.shell;
    let mut out = Out::of(Change::Data);
    match name {
        "extensionStore" => return Some(open_link(session, STORE_URL)),
        "extensionRepo" => {
            if let Some(url) = web_store_page(&repo) {
                clear(session, REPO);
                session.shell.settings.say(page, Tone::Info, WEB_STORE_NOTE);
                return Some(open_link(session, &url));
            }
            if repo.is_empty() {
                s.settings.say(page, Tone::Warning, "Enter a repository.");
            } else {
                fetch(s, page, Install::Github(repo), None, None, None);
            }
        }
        "extensionAsset" => {
            let url = text(args, "url");
            let chosen = s.settings.extensions.choice.take().filter(|(_, assets)| assets.iter().any(|a| a.url == url));
            if let Some((input, _)) = chosen {
                fetch(s, page, Install::GithubAsset(input, url.to_owned()), None, None, None);
            }
        }
        "extensionFile" => read_file(s, page, std::path::Path::new(text(args, "path")), "file"),
        "pickExtensionFolder" => out = out.ask(json!({ "do": "pickFolder", "call": bare(PACKED) })),
        PACKED => read_folder(s, page, text(args, "folder").to_owned()),
        "installExtension" => {
            let here = managed(s).map(|(id, _)| id);
            let ready =
                |card: &Card| args["card"] == card.number && here == Some(card.pending.slot.profile_id) && browser_core::prompts::stable(card.since, now);
            if let Some(card) = s.settings.extensions.pending.take_if(|card| ready(card)) {
                finish(s, page, &card.pending);
            }
        }
        "dropExtension" => s.settings.extensions.drop_waiting(),
        "takeOffer" => take_offer(s, page, now),
        "dropOffer" => s.settings.extensions.sheet.clear(),
        "officialExtensions" => ask_official(s, page),
        "officialExtension" => {
            let fresh = s.settings.extensions.catalog.as_ref().filter(|c| !shield::catalog::is_old(c, now_secs()));
            match fresh.map(|c| c.extensions.iter().find(|e| e.id == id).cloned()) {
                Some(entry) => fetch(s, page, Install::Official(entry?), None, None, None),
                None => s.settings.say(page, Tone::Warning, "Show official extensions again first: the list is more than 30 days old."),
            }
        }
        "everySite" => {
            let saved = s.core.disk.set_setting(EVERY_SITE_SETTING, if on { "on" } else { "off" }).map_err(|e| e.to_string());
            s.settings.report(page, saved, "");
            if let Some((profile, _)) = managed(s) {
                s.load_extensions(profile);
            }
        }
        "extensionOn" => change(s, page, &id, "", |s, r| install::set_enabled(&s.core.disk, r, on)),
        "extensionSites" => change(s, page, &id, "", |s, r| install::set_all_sites(&s.core.disk, r, on)),
        "extensionApi" => change(s, page, &id, "", |s, r| install::set_api_switch(&s.core.disk, r, text(args, "api"), on)),
        "extensionForget" => change(s, page, &id, "It asks again on every site.", |s, r| s.forget_site_answers(r.profile_id, &r.install_id)),
        "removeExtension" => {
            change(s, page, &id, "Removed.", |s, r| install::remove(&s.core.disk, &s.ext.root, r));
            return Some(back(out));
        }
        "extensionServer" => {
            let server = args["server"].as_str().unwrap_or(&typed).to_owned();
            if on && args["confirmed"] != true {
                let whole = with(args.clone(), json!({ "server": server }));
                if let Some(question) = question(s, name, &whole) {
                    return Some(Out { result: json!({ "confirm": question }), ..Out::default() });
                }
            }
            let r = installed(s).into_iter().find(|r| r.install_id == id).filter(|_| !server.is_empty())?;
            match s.set_extension_server(r.profile_id, &id, &server, on) {
                Ok(effects) => {
                    out.effects = effects;
                    clear(session, SERVER);
                }
                Err(why) => s.settings.say(page, Tone::Warning, why),
            }
        }
        "extensionOptions" => {
            let profile = managed(s)?.0;
            out.effects = s.open_options(profile, &id, PageKind::Options, now);
            if s.popup().is_some() {
                out = out.ask(show("extension"));
            }
        }
        "extensionUpdate" => {
            let r = installed(s).into_iter().find(|r| r.install_id == id)?;
            match install::update_of(&r, s.settings.extensions.catalog.as_ref()) {
                Some(what) => fetch(s, page, what, Some(&id), None, None),
                None => s.settings.say(page, Tone::Info, up_to_date(&shown(&r.name))),
            }
        }
        _ => return None,
    }
    Some(out)
}

fn open_link<D: Platform>(session: &mut Session<D>, url: &str) -> Out {
    session.done(|s| _ = s.new_tab(Some(url))).ask(show("page"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use browser_core::extensions::install::STORE_CONFIRM_DELAY;
    use shield::catalog::Entry;

    use super::*;
    use crate::data::Memory;

    #[test]
    fn an_offer_of_the_store_is_taken_only_once_confirmed_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::<Memory>::open(dir.path(), Arc::new(|| {}));
        session.call(r#"{"do": "settingsPage", "id": "extensions"}"#);
        let tab = session.shell.model.active.unwrap();
        let entry = Entry {
            id: "helper".into(),
            name: "Helper".into(),
            description: String::new(),
            version: "1.0".into(),
            url: "https://github.com/a/b/releases/download/v1/helper.zip".into(),
            sha256: "0".repeat(64),
            size: 1,
            permissions: Vec::new(),
            optional_permissions: Vec::new(),
            hosts: vec!["*://*.shop.test/*".into()],
        };
        let now = Instant::now();
        session.shell.settings.extensions.sheet.show(tab, entry, now);
        let offered = |session: &Session<Memory>| session.shell.settings.extensions.sheet.shown().is_some();
        let take = |session: &mut Session<Memory>, more: Value, at| session.call_at(&with(bare("takeOffer"), more), at);
        let late = now + STORE_CONFIRM_DELAY + Duration::from_secs(1);
        assert_eq!(take(&mut session, json!({}), late)["result"]["confirm"]["title"], "Install \u{201C}Helper\u{201D} 1.0?");
        assert!(offered(&session));
        take(&mut session, json!({ "confirmed": true }), now);
        assert!(offered(&session), "a press meant for what was there before takes nothing");
        take(&mut session, json!({ "confirmed": true }), late);
        assert!(!offered(&session));
        assert!(
            session.shell.settings.extensions.busy.is_none() && session.shell.settings.message.is_some(),
            "the tab is no page of the store: nothing is fetched"
        );
    }
}
