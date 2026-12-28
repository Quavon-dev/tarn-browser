// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pages of Settings as rows ready to draw, each with the call it makes. A shell draws the kinds
//! of rows and sends the calls back unchanged; `docs/shared-core.md` §3 has the rules.

mod about;
mod ai;
mod browsing;
pub(crate) mod extensions;
mod privacy;
pub(crate) mod profiles;
pub(crate) mod rows;
mod shortcuts;
mod site;
mod sync;
mod themes;
mod writing;

pub(crate) use browsing::{follow_servers, servers};
pub(crate) use profiles::{card_faces, space_menu, space_page};
use std::collections::BTreeMap;
use std::time::Instant;

use browser_core::command::bounded_host;
use browser_core::extensions::StoreLink;
use browser_core::layout::Layout;
use browser_core::palette::Command;
use browser_core::prefs::{self, Switch};
use browser_core::settings_layout::{self as layout, Fold, Hit, Opens, Pane};
use browser_core::tabs::TabKey;
use browser_core::toast::Tone;
use serde_json::{Value, json};
use store::Id;

use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session};
use crate::shell::Shell;
use crate::state;

/// The page of Settings that is open, with what was typed in its forms and not sent yet.
#[derive(Default)]
pub(crate) struct Open {
    pub id: String,
    /// The profile, and whether it is a private one, that the page opened in: what it shows and saves is that one's.
    pub profile: Option<(bool, Id)>,
    /// By the row's key, then the field's name.
    pub drafts: BTreeMap<String, BTreeMap<String, String>>,
}

impl Open {
    fn new(id: &str, profile: Option<(bool, Id)>) -> Self {
        Open { id: id.to_owned(), profile, drafts: BTreeMap::new() }
    }

    fn private(&self) -> bool {
        self.profile.is_some_and(|(private, _)| private)
    }

    /// The saved profile the page belongs to: none in a private space.
    fn saved_profile(&self) -> Option<Id> {
        self.profile.filter(|(private, _)| !private).map(|(_, id)| id)
    }

    fn draft(&self, key: &str, name: &str) -> Option<&str> {
        self.drafts.get(key)?.get(name).map(String::as_str)
    }
}

const EMPTIED: &str = "What you emptied was not saved. It is still as it was before.";
const UNSAVED: &str = "Your changes could not be saved. They are still on the page of Settings you left.";
const DRAFTED: &str = "Not saved yet. The page of Settings you left keeps your draft until Tarn closes.";
const DRAFTED_PRIVATE: &str = "Not saved yet. The page of Settings you left keeps your draft until the private space closes.";

/// The forms whose text is kept when their page is left without saving it: never a search or a secret.
const DRAFTS: [&str; 12] = [
    ai::COMMAND,
    extensions::REPO,
    extensions::SERVER,
    profiles::EDIT,
    profiles::FORM,
    profiles::SNAPSHOT,
    shortcuts::FORM,
    site::CSS,
    site::SCRIPT,
    themes::GITHUB,
    writing::NOTE,
    writing::SNIPPET,
];
const MAX_KEPT: usize = 32;

/// What Settings remembers between its pages: a row's work may end after the user went on.
#[derive(Default)]
pub(crate) struct Kept {
    message: Option<Message>,
    themes: themes::Kept,
    extensions: extensions::Kept,
    ai: ai::Kept,
    /// The pages left with a draft, for when each opens again in the same profile, the oldest first.
    left: Vec<Left>,
}

struct Left {
    open: Open,
    message: Option<Message>,
}

struct Message {
    page: String,
    tone: Tone,
    text: String,
}

impl Kept {
    fn say(&mut self, page: &str, tone: Tone, text: impl Into<String>) {
        self.message = Some(Message { page: page.to_owned(), tone, text: text.into() });
    }

    /// Says `done`, or why it was not; an empty `done` only clears what was said before.
    fn report(&mut self, page: &str, result: Result<(), String>, done: &str) {
        self.message = None;
        match result {
            Ok(()) if done.is_empty() => {}
            Ok(()) => self.say(page, Tone::Info, done),
            Err(why) => self.say(page, Tone::Warning, why),
        }
    }
}

/// What a page builder reads.
struct Ctx<'a, D: Platform> {
    s: &'a Shell<D>,
    open: &'a Open,
    size: (f32, f32),
}

impl<D: Platform> Ctx<'_, D> {
    fn layout(&self) -> Layout {
        crate::tablet::layout(self.s, self.size)
    }

    fn mac(&self) -> bool {
        self.layout() == Layout::Mac
    }

    /// Whether the phone's bar shows, whose rows Settings then has.
    fn phone(&self) -> bool {
        !self.mac()
    }

    fn switch(&self, switch: Switch, label: &str, note: &str) -> Value {
        rows::switch(switch.key, label, note, self.s.switch_on(switch), |on| rows::call("switch", json!({ "key": switch.key, "on": on })))
    }

    /// Two named sides of a switch.
    fn sides(&self, switch: Switch, label: &str, note: &str, sides: [(&str, bool); 2]) -> Value {
        let now = self.s.switch_on(switch);
        let options = sides.map(|(name, on)| rows::option(name, on == now, rows::call("switch", json!({ "key": switch.key, "on": on }))));
        rows::choice(switch.key, label, note, options.into())
    }
}

/// The switches a row may turn, so a call names nothing else.
const SWITCHES: [Switch; 30] = [
    browser_core::snippets::EXPAND,
    browser_core::quick_links::SHOW,
    browser_core::devtools::LOCAL_PAGES,
    browser_core::theme_library::LIQUID_CLEAR,
    browser_core::theme_library::SEE_THROUGH,
    prefs::AUTO_HIDE_SIDEBAR,
    prefs::AUTO_PICTURE_IN_PICTURE,
    prefs::CLOSE_SELECTS_PREVIOUS,
    prefs::COMPACT,
    prefs::DIM_SLEEPING,
    prefs::FAVORITES_EVERYWHERE,
    prefs::FEATURE_HINTS,
    prefs::HAPTICS,
    prefs::LEFT_HANDED,
    prefs::LOCALHOST_FROM_APPS_MOBILE,
    prefs::MINI_WINDOW,
    prefs::NEW_TAB_START_PAGE,
    prefs::ORIGINAL_LOGO,
    state::PLUS_BAR,
    prefs::PULL_REQUEST_GROUP,
    prefs::REDUCE_MOTION,
    prefs::SHIELD_SITES,
    prefs::SHRINK_BAR,
    prefs::SIDEBAR_BOOKMARKS,
    prefs::SIDEBAR_CARDS,
    prefs::SIDEBAR_CHATS,
    prefs::UNREAD_DOTS,
    prefs::HOVER_CARDS,
    prefs::PAGE_PREVIEWS,
    prefs::SMALL_TILES,
];

/// The page `Settings` opens a pane on.
fn pane_page(pane: Pane) -> &'static str {
    match pane {
        Pane::Profile | Pane::General => "general",
        Pane::Sync => "sync",
        Pane::Search => "search",
        Pane::Tabs => "tabs",
        Pane::Appearance => "appearance",
        Pane::Privacy => "privacy",
        Pane::Extensions => "extensions",
        Pane::Ai => "ai",
        Pane::Developer => "developer",
    }
}

/// The page that holds a folded group, `None` where this shell has none of it.
fn fold_page<D: Platform>(s: &Shell<D>, fold: Fold) -> Option<&'static str> {
    Some(match fold {
        Fold::Week => "profile",
        Fold::SearchMore | Fold::Downloads => "search",
        Fold::Links if crate::device::RECEIVES_LINKS => "search",
        Fold::Themes => "appearance",
        Fold::Effects => "effects",
        Fold::Window => "window",
        Fold::Motion => "motion",
        Fold::Blocking => "blocking",
        Fold::Sites => "sites",
        Fold::Connections => "connections",
        Fold::About => "about",
        Fold::OfficialExtensions if browser_core::extensions::install::catalog_configured() => "official",
        Fold::ExtensionAccess => "access",
        Fold::Commands if ai::on(s).is_some() => "commands",
        Fold::Chats if state::offered(s, Opens::Pane(Pane::Ai)) => "chats",
        _ => return None,
    })
}

fn fold_row(fold: Fold, page: &str, value: Option<String>) -> Value {
    let info = layout::fold_info(fold);
    rows::with(rows::opens(page, info.title, info.summary, page), json!({ "value": value }))
}

/// The pages whose rows search reads one by one, with the section each belongs to; the others list the user's own spaces and profiles.
const SEARCHED: [(Pane, &str); 17] = [
    (Pane::Sync, "sync"),
    (Pane::Search, "search"),
    (Pane::Search, "snippets"),
    (Pane::Tabs, "tabs"),
    (Pane::Appearance, "appearance"),
    (Pane::Appearance, "effects"),
    (Pane::Appearance, "window"),
    (Pane::Appearance, "motion"),
    (Pane::Privacy, "privacy"),
    (Pane::Privacy, "blocking"),
    (Pane::Privacy, "sites"),
    (Pane::Privacy, "connections"),
    (Pane::Extensions, "extensions"),
    (Pane::Extensions, "access"),
    (Pane::Ai, "ai"),
    (Pane::Developer, "developer"),
    (Pane::General, "about"),
];

pub(crate) fn page<D: Platform>(session: &Session<D>, open: &Open) -> Value {
    let c = Ctx { s: &session.shell, open, size: session.size };
    let (id, ix) = open.id.split_once(':').unwrap_or((&open.id, ""));
    let section = |pane: Pane| layout::section_of(pane).name.to_owned();
    let fold = |fold: Fold| layout::fold_info(fold).title.to_owned();
    let (title, blocks) = match id {
        "general" => (section(Pane::General), about::general(&c)),
        "profile" => (layout::info(Pane::Profile).name.to_owned(), profiles::card(&c, ix)),
        "spaces" => ("Spaces".to_owned(), profiles::spaces(&c)),
        "space" => (if ix == "new" { "New Space" } else { "Edit Space" }.to_owned(), profiles::space(&c, ix)),
        "appearance" => (section(Pane::Appearance), themes::page(&c)),
        "effects" => (fold(Fold::Effects), themes::effects(&c)),
        "window" => (fold(Fold::Window), themes::window(&c)),
        "motion" => (fold(Fold::Motion), themes::motion(&c)),
        "privacy" => (section(Pane::Privacy), privacy::page(&c)),
        "blocking" => (fold(Fold::Blocking), privacy::blocking(&c)),
        "sites" => (fold(Fold::Sites), privacy::sites(&c)),
        "connections" => (fold(Fold::Connections), privacy::connections(&c)),
        "site" => (bounded_host(ix), site::page(&c, ix)),
        "tabs" => (section(Pane::Tabs), browsing::tabs(&c)),
        "search" => (section(Pane::Search), browsing::search(&c)),
        "extensions" => (section(Pane::Extensions), extensions::page(&c)),
        "extension" => (extensions::title(c.s, ix), extensions::one(&c, ix)),
        "official" => (fold(Fold::OfficialExtensions), extensions::official(&c)),
        "access" => (fold(Fold::ExtensionAccess), extensions::access(&c)),
        "ai" => (section(Pane::Ai), ai::page(&c)),
        "commands" => (fold(Fold::Commands), ai::commands(&c)),
        "command" => (ai::command_title(ix), ai::command(&c, ix)),
        "chats" => (fold(Fold::Chats), ai::chats(&c)),
        "notes" => ("Notes".to_owned(), writing::notes(&c)),
        "note" => (writing::note_title(ix), writing::note(&c, ix)),
        "snippets" => ("Snippets".to_owned(), writing::snippets(&c)),
        "snippet" => (writing::snippet_title(&c, ix), writing::snippet(&c, ix)),
        "sync" => (section(Pane::Sync), sync::page(&c)),
        "developer" => (section(Pane::Developer), browsing::developer(&c)),
        "shortcuts" => ("Keyboard Shortcuts".to_owned(), shortcuts::page(&c)),
        "shortcut" => (shortcuts::title(c.s, ix), shortcuts::one(&c, ix)),
        "about" => (fold(Fold::About), about::page()),
        "licences" => ("Open-Source Licences".to_owned(), about::licences(open)),
        "licence" => ("Licence".to_owned(), about::licence(ix)),
        _ => (String::new(), Vec::new()),
    };
    let title = if id == "profile" && !ix.is_empty() { "Edit Profile".to_owned() } else { title };
    let message = c.s.settings.message.as_ref().filter(|m| m.page == open.id);
    let message = message.map(|m| json!({ "text": m.text, "tone": if m.tone == Tone::Warning { "warning" } else { "info" } }));
    let mut shown = json!({ "id": open.id, "title": title, "message": message, "blocks": blocks });
    if open.drafts.keys().any(|key| DRAFTS.contains(&key.as_str())) {
        shown["cancel"] = rows::call("cancel", json!({}));
    }
    shown
}

/// Saves what was changed on the open page about something that exists, as leaving the page does.
/// What would be made anew, runs code or lowers a protection waits for its own button, and what was
/// typed in a private space, or outside of it, stays there.
pub(crate) fn save<D: Platform>(session: &mut Session<D>, now: Instant) -> Out {
    save_all(session, now).0
}

/// As `save`, and whether something of it could not be saved.
fn save_all<D: Platform>(session: &mut Session<D>, now: Instant) -> (Out, bool) {
    let Some(open) = session.settings.as_ref().filter(|open| !open.drafts.is_empty() && open.private() == profiles::private_page(&open.id)) else {
        return (Out::default(), false);
    };
    let shown = page(session, open);
    let rows = shown["blocks"].as_array().into_iter().flatten().filter_map(|b| b["rows"].as_array()).flatten();
    let acts = rows.filter_map(|row| row["acts"].as_array()).flatten();
    let changed = acts.filter_map(|act| Some((act["saves"].as_str().filter(|key| open.drafts.contains_key(*key))?.to_owned(), act["call"].clone())));
    let saves: Vec<(String, Value)> = changed.collect();
    let mut out = Out::default();
    for (_, call) in &saves {
        let saved = run(session, call, now);
        out.effects.extend(saved.effects);
        out.change = out.change.max(saved.change);
    }
    let failed = session.settings.as_ref().is_some_and(|open| saves.iter().any(|(key, _)| open.drafts.contains_key(key)));
    (out, failed)
}

/// Turns to the page `id`, or closes Settings. What was changed is saved where `save` does; the rest
/// is there again, as typed, when its page opens the next time in the same profile.
pub(crate) fn turn<D: Platform>(session: &mut Session<D>, id: Option<&str>, now: Instant) -> Out {
    let (mut out, failed) = save_all(session, now);
    out.change = out.change.max(Change::Screen);
    let left = session.settings.take();
    let was = left.as_ref().map(|open| open.id.clone());
    let emptied = left.as_ref().is_some_and(|open| emptied(&session.shell, open));
    let left = left.and_then(|open| keep(session, open));
    let profile = session.shell.model.profile();
    let kept = &mut session.shell.settings;
    session.settings = id.map(|id| match kept.left.iter().position(|left| left.open.id == id && left.open.profile == profile) {
        Some(ix) => {
            let left = kept.left.remove(ix);
            kept.message = left.message;
            left.open
        }
        None => Open::new(id, profile),
    });
    prune(session);
    let mut said = None;
    if let Some((id, profile)) = left
        && session.shell.settings.left.iter().any(|kept| kept.open.id == id && kept.open.profile == profile)
    {
        let private = profile.is_some_and(|(private, _)| private);
        said = Some(if failed { (Tone::Warning, UNSAVED) } else { (Tone::Info, if private { DRAFTED_PRIVATE } else { DRAFTED }) });
    }
    let said = match (said, emptied) {
        (Some((_, text)), true) => Some((Tone::Warning, format!("{text} {EMPTIED}"))),
        (None, true) => Some((Tone::Warning, EMPTIED.to_owned())),
        (said, false) => said.map(|(tone, text)| (tone, text.to_owned())),
    };
    if let Some((tone, text)) = said {
        session.shell.toast_as(tone, text);
    }
    opened(session, was.as_deref());
    out
}

fn blank(form: &BTreeMap<String, String>) -> bool {
    form.values().all(|text| text.trim().is_empty())
}

/// Whether a form on `open` empties something that exists, which leaving neither saves nor keeps.
fn emptied<D: Platform>(s: &Shell<D>, open: &Open) -> bool {
    let id = open.id.split_once(':').map_or(writing::NEW, |(_, id)| id);
    open.drafts.iter().filter(|(_, form)| blank(form)).any(|(key, _)| match key.as_str() {
        site::CSS | site::SCRIPT => site::stored(s, open.profile, id, key),
        ai::COMMAND | profiles::EDIT | profiles::FORM | writing::NOTE | writing::SNIPPET => id != writing::NEW,
        _ => false,
    })
}

/// Remembers the drafts of a page that was left, if there are any, and answers whose they are.
fn keep<D: Platform>(session: &mut Session<D>, mut open: Open) -> Option<(String, Option<(bool, Id)>)> {
    open.drafts.retain(|key, form| DRAFTS.contains(&key.as_str()) && !blank(form));
    if open.drafts.is_empty() {
        return None;
    }
    let whose = (open.id.clone(), open.profile);
    let kept = &mut session.shell.settings;
    let message = kept.message.take_if(|m| m.page == open.id);
    if kept.left.len() == MAX_KEPT {
        kept.left.remove(0);
    }
    kept.left.push(Left { open, message });
    Some(whose)
}

/// Lets go of the drafts of a private space that closed and of what was deleted, whose id another may get.
fn prune<D: Platform>(session: &mut Session<D>) {
    let s = &mut session.shell;
    let mut left = std::mem::take(&mut s.settings.left);
    left.retain(|left| {
        let there = match left.open.profile {
            Some((true, id)) => s.model.spaces.iter().any(|space| space.private && space.space.profile_id == id),
            Some((false, id)) => s.core.disk.profile(id).is_ok(),
            None => false,
        };
        there && page_exists(s, &left.open)
    });
    s.settings.left = left;
}

/// Whether what the page `open` is about is still there.
fn page_exists<D: Platform>(s: &Shell<D>, open: &Open) -> bool {
    let (kind, id) = open.id.split_once(':').unwrap_or((&open.id, writing::NEW));
    id == writing::NEW
        || match kind {
            "space" => profiles::space_at(s, id).is_some(),
            "profile" => id.parse().is_ok_and(|id| s.core.disk.profile(id).is_ok()),
            "note" | "snippet" => open.saved_profile().is_some_and(|profile| writing::exists(s, profile, kind, id)),
            "command" => open.saved_profile().is_some_and(|profile| ai::exists(s, profile, id)),
            _ => true,
        }
}

/// Leaves a page whose profile is no longer the one shown, so nothing typed from here on reaches the other.
pub(crate) fn follow_profile<D: Platform>(session: &mut Session<D>, now: Instant) -> Out {
    let moved = session.settings.as_ref().filter(|open| open.profile != session.shell.model.profile()).map(|open| open.id.clone());
    match moved {
        Some(id) => turn(session, Some(&id), now),
        None => {
            if !session.shell.settings.left.is_empty() {
                prune(session);
            }
            Out::default()
        }
    }
}

/// What a page needs once it opens, `left` being the page before it.
fn opened<D: Platform>(session: &mut Session<D>, left: Option<&str>) {
    let syncs = session.settings.as_ref().is_some_and(|open| open.id == "sync");
    if syncs != (left == Some("sync")) {
        session.shell.show_sync(syncs);
    }
    match session.settings.as_ref().map(|open| open.id.as_str()) {
        Some("developer") => browsing::look_for_servers(&mut session.shell),
        Some("extensions" | "official") => extensions::opened(&mut session.shell),
        Some("ai") => ai::opened(&mut session.shell),
        _ => {}
    }
}

/// The user pressed Install in Tarn on a page of Tarn's stores in `tab`: its card opens in Settings.
pub(crate) fn store_link<D: Platform>(session: &mut Session<D>, tab: TabKey, payload: &str, now: Instant) -> Out {
    let s = &mut session.shell;
    let (page, offered) = match StoreLink::parse(payload).filter(|_| s.core.admit_store_link(now)) {
        Some(StoreLink::Extension(id)) => ("settings:extensions", extensions::store_link(s, tab, &id, now)),
        Some(StoreLink::Theme(id)) => ("settings:appearance", themes::store_link(s, tab, &id, now)),
        None => return Out::default(),
    };
    let out = Out::of(Change::Data);
    match offered {
        Ok(()) => out.ask(show(page)),
        Err(why) => {
            s.toast_as(Tone::Warning, why);
            out
        }
    }
}

/// The question a row's call needs answered first.
pub(crate) fn question<D: Platform>(s: &Shell<D>, call: &Value) -> Option<Value> {
    let act = text(call, "act");
    themes::question(s, act, call)
        .or_else(|| privacy::question(act))
        .or_else(|| profiles::question(s, act, call))
        .or_else(|| extensions::question(s, act, call))
        .or_else(|| ai::question(s, act, call))
        .or_else(|| writing::question(s, act, call))
        .or_else(|| site::question(s, act, call))
}

/// Runs `{"do": "setting", "act": …}`, the call of a row.
pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let page = session.settings.as_ref().map(|open| open.id.clone()).unwrap_or_default();
    session.shell.settings.message = None;
    let act = text(call, "act");
    match act {
        "draft" => {
            if let Some(open) = &mut session.settings {
                open.drafts.entry(text(call, "key").to_owned()).or_default().insert(text(call, "name").to_owned(), text(call, "text").to_owned());
            }
            return Out::of(Change::Screen);
        }
        "cancel" => {
            if let Some(open) = &mut session.settings {
                open.drafts.clear();
            }
            return back(Out::of(Change::Screen));
        }
        "switch" => {
            let (key, on) = (text(call, "key"), call["on"] == true);
            let Some(switch) = SWITCHES.into_iter().find(|s| s.key == key) else { return Out::default() };
            let out = done(session, |s| match switch {
                prefs::ORIGINAL_LOGO => s.set_switch(switch, on),
                prefs::AUTO_HIDE_SIDEBAR => s.set_auto_hide_sidebar(on),
                _ => s.set_choice(switch, on),
            });
            session.shell.apply_theme();
            return out;
        }
        _ => {}
    }
    browsing::run(session, act, call)
        .or_else(|| sync::run(session, act, call))
        .or_else(|| extensions::run(session, &page, act, call, now))
        .or_else(|| ai::run(session, &page, act, call))
        .or_else(|| writing::run(session, &page, act, call))
        .or_else(|| privacy::run(session, act, call))
        .or_else(|| about::run(session, act, call))
        .or_else(|| site::run(session, act, call))
        .or_else(|| shortcuts::run(session, &page, act, call))
        .or_else(|| profiles::run(session, &page, act, call))
        .or_else(|| themes::run(session, &page, act, call, now))
        .unwrap_or_default()
}

/// What Settings search finds, each with the page it opens or the call it makes.
pub(crate) fn search<D: Platform>(session: &Session<D>, query: &str) -> Value {
    let s = &session.shell;
    if query.trim().is_empty() {
        return json!([]);
    }
    let found = |hit: Hit| {
        let section = layout::section_of(hit.pane);
        let info = layout::info(hit.pane);
        let (page, label, note) = match hit.fold {
            Some(fold) => (fold_page(s, fold)?, layout::fold_info(fold).title, format!("{} · {}", section.name, layout::fold_info(fold).summary)),
            None if state::offered(s, Opens::Pane(hit.pane)) => (pane_page(hit.pane), section.name, info.summary.to_owned()),
            None => return None,
        };
        Some(json!({ "glyph": section.glyph, "color": state::color(section.color << 8 | 0xff), "label": label, "note": note, "opens": page }))
    };
    let rows = SEARCHED.into_iter().flat_map(|(pane, id)| {
        let shown = page(session, &Open::new(id, s.model.profile()));
        let section = layout::section_of(pane);
        let title = shown["title"].as_str().unwrap_or_default().to_owned();
        let place = if title == section.name { title } else { format!("{} · {title}", section.name) };
        let rows = shown["blocks"].as_array().into_iter().flatten().filter_map(|b| b["rows"].as_array()).flatten();
        let named = rows.filter(|row| row["opens"].is_null() && row["kind"] != "text" && row["kind"] != "item");
        named
            .filter_map(|row| {
                let label = row["label"].as_str()?;
                let options = row["options"].as_array().into_iter().flatten().filter_map(|o| o["label"].as_str()).collect::<Vec<_>>().join(" ");
                let words = format!("{label} {} {} {options}", row["note"].as_str().unwrap_or_default(), row["words"].as_str().unwrap_or_default());
                browser_core::settings::words_match(query, &words).then(|| {
                    json!({
                        "glyph": section.glyph, "color": state::color(section.color << 8 | 0xff),
                        "label": label, "note": place, "opens": id, "row": row["key"],
                    })
                })
            })
            .collect::<Vec<_>>()
    });
    let elsewhere = layout::elsewhere(query).into_iter().filter_map(|e| {
        let (glyph, page) = match e.command {
            Command::OpenNotes => ("pencil", "notes"),
            Command::OpenSnippets => ("file-text", "snippets"),
            Command::KeyboardShortcuts => ("command", "shortcuts"),
            _ => return None,
        };
        Some(json!({ "glyph": glyph, "color": null, "label": e.name, "note": e.summary, "opens": page }))
    });
    layout::search(query).into_iter().filter_map(found).chain(rows).chain(elsewhere).collect()
}

fn text<'a>(call: &'a Value, name: &str) -> &'a str {
    call[name].as_str().unwrap_or_default()
}

fn index(call: &Value, name: &str) -> usize {
    call[name].as_u64().map_or(usize::MAX, |ix| ix as usize)
}

fn show(screen: &str) -> Value {
    json!({ "do": "show", "screen": screen })
}

/// Lets go of what was typed in the form `key`: it is saved, or what it was about is gone.
fn forget<D: Platform>(session: &mut Session<D>, key: &str) {
    if let Some(open) = &mut session.settings {
        open.drafts.remove(key);
    }
}

/// Leaves the page of a form that was saved.
fn back(mut out: Out) -> Out {
    out.result = json!({ "back": true });
    out
}

fn done<D: Platform>(session: &mut Session<D>, act: impl FnOnce(&mut Shell<D>)) -> Out {
    Out::data(session.shell.step(|s| {
        act(s);
        Vec::new()
    }))
}

/// Writes `text` where only Tarn reads it and hands the file to the system's share sheet.
fn share_file<D: Platform>(session: &mut Session<D>, page: &str, name: &str, text: Result<String, String>, failed: &str) -> Out {
    let written = text.and_then(|text| {
        let path = browser_core::shield_card::export_path(name).map_err(|_| failed.to_owned())?;
        std::fs::write(&path, text).map(|()| path).map_err(|_| failed.to_owned())
    });
    match written {
        Ok(path) => Out::of(Change::Screen).ask(json!({ "do": "shareFile", "path": path })),
        Err(why) => {
            refuse(session, page, why);
            Out::of(Change::Screen)
        }
    }
}

/// Says on the open page of Settings why something failed, or in a notice where none is open.
fn refuse<D: Platform>(session: &mut Session<D>, page: &str, why: impl Into<String>) {
    if session.settings.is_some() {
        session.shell.settings.say(page, Tone::Warning, why.into());
    } else {
        session.shell.toast_as(Tone::Warning, why.into());
    }
}

/// A question before something is deleted.
fn asks(title: impl Into<String>, detail: &str, act: &str) -> Value {
    json!({ "title": title.into(), "detail": detail, "act": act, "danger": true, "secure": false })
}
