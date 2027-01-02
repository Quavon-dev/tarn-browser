// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser's own menus, drawn by Rune in the window that opened them. Pages are drawn by the
//! shell too (Chromium offscreen), so a menu sits over a page like over anything else.

pub mod app;
pub mod engine_ask;
pub mod more;
pub mod shared;
mod submenu;

use std::rc::Rc;

use rune::{Align, El, ScrollSpec, Side, SpringPair, Transition, Tx, Vec2, col, el, row, text};

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::{self, Command};
use browser_core::tabs::TabKey;
use shield::ShieldLevel;
use store::WebEngine;

use crate::state::{Section, State, shield_label};

pub struct Item {
    id: String,
    title: String,
    icon: Option<&'static str>,
    checked: bool,
    enabled: bool,
    keys: Option<String>,
    destructive: bool,
    submenu: Option<Submenu>,
}

impl Item {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Item {
        Item { id: id.into(), title: title.into(), icon: None, checked: false, enabled: true, keys: None, destructive: false, submenu: None }
    }
    pub fn destructive(mut self) -> Item {
        self.destructive = true;
        self
    }
    /// Opens `entries` beside the menu; `pick` does what choosing one of them means.
    pub fn submenu(mut self, entries: Vec<Entry>, pick: impl Fn(&mut State, &str, &mut Tx) + 'static) -> Item {
        self.submenu = Some(Submenu { entries, pick: Rc::new(pick) });
        self
    }
    pub fn icon(mut self, name: &'static str) -> Item {
        self.icon = Some(name);
        self
    }
    pub fn checked(mut self, on: bool) -> Item {
        self.checked = on;
        self
    }
    pub fn enabled(mut self, on: bool) -> Item {
        self.enabled = on;
        self
    }
    pub fn keys(mut self, keys: Option<&str>) -> Item {
        self.keys = keys.map(keys::label);
        self
    }
}

pub enum Entry {
    Item(Item),
    Header(String),
    Separator,
    /// Drawn anew each frame, for what changes while the menu is open.
    View(Drawn),
}

struct Submenu {
    entries: Vec<Entry>,
    pick: Pick,
}

type Drawn = Rc<dyn Fn(&State, &Palette) -> El>;
type Pick = Rc<dyn Fn(&mut State, &str, &mut Tx)>;

/// The open menu: where it hangs, what it lists, and what picking an item does.
pub struct OpenMenu {
    pub window: String,
    pub anchor: String,
    side: Side,
    align: Align,
    width: f32,
    entries: Vec<Entry>,
    pick: Pick,
    open: Option<submenu::Open>,
    /// What had the keyboard when a key opened the menu, and has it again once it closes.
    back: Option<String>,
}

impl OpenMenu {
    /// A question, or the site's protection, which keep Tarn's opaque card (S29).
    fn guarded(&self) -> bool {
        self.anchor == "shield" || guarded(&self.entries)
    }
}

fn guarded(entries: &[Entry]) -> bool {
    entries.iter().any(|e| matches!(e, Entry::Item(it) if it.title == "Cancel" || it.id.starts_with(LEVEL)))
}

/// Begins the ids of the site's protection levels.
const LEVEL: &str = "shield-";

/// Whether the menu of `anchor` is open.
pub fn hangs_from(s: &State, anchor: &str) -> bool {
    s.menu.as_ref().is_some_and(|m| m.anchor == anchor)
}

/// Ends the key of what a menu at the pointer hangs from; such a menu opens to its right.
const AT_POINTER: &str = "-at-pointer";

/// What a page's own menu is anchored to, where the page asked for it.
pub fn page_anchor(key: TabKey) -> String {
    format!("page-menu-{}", crate::views::key_id(key))
}

#[allow(clippy::too_many_arguments)]
pub fn open(
    s: &mut State,
    tx: &mut Tx,
    anchor: impl Into<String>,
    side: Side,
    align: Align,
    width: f32,
    entries: Vec<Entry>,
    pick: impl Fn(&mut State, &str, &mut Tx) + 'static,
) {
    let anchor = anchor.into();
    let align = if anchor.ends_with(AT_POINTER) { Align::Start } else { align };
    if hangs_from(s, &anchor) {
        s.menu = None;
        return;
    }
    // A press on the button that opened the menu closed it already (as a press outside it); its
    // release must not open it again.
    if s.menu_closed.as_ref().is_some_and(|(a, at)| *a == anchor && at.elapsed() < std::time::Duration::from_millis(500)) {
        s.menu_closed = None;
        return;
    }
    let window = tx.window_key().filter(|w| *w == crate::state::windows::SETTINGS).unwrap_or(&s.at).to_owned();
    if window == s.at && !tx.focus_visible() {
        s.keys_after_menu(tx.focused());
    }
    // The menu takes the keyboard from a page in Chromium's own view, so Esc reaches it and a
    // click back in the page closes it.
    let menu = format!("menu-{anchor}");
    let back = tx.focused().filter(|_| tx.focus_visible()).map(str::to_owned);
    // A question starts on its safe answer, so Return alone never does what it asks about.
    match entries.iter().position(|e| matches!(e, Entry::Item(it) if it.title == "Cancel")) {
        Some(cancel) => tx.focus_when_shown_in(menu, format!("item-{cancel}"), true),
        None => tx.focus_when_shown(menu, false),
    }
    s.menu = Some(OpenMenu { window, anchor, side, align, width, entries, pick: Rc::new(pick), open: None, back });
    tx.instant();
}

fn shield_entries(s: &State, header: &str) -> Vec<Entry> {
    [Entry::Header(header.to_owned())].into_iter().chain(shield_levels(s)).collect()
}

fn shield_levels(s: &State) -> Vec<Entry> {
    let level = |level| {
        let name = shield_label(level);
        Entry::Item(Item::new(format!("{LEVEL}{name}"), name).checked(s.shield() == level))
    };
    [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown].map(level).into()
}

fn pick_shield(s: &mut State, picked: &str) {
    let level = match picked {
        "shield-Standard" => ShieldLevel::Standard,
        "shield-Strict" => ShieldLevel::Strict,
        "shield-Lockdown" => ShieldLevel::Lockdown,
        _ => return,
    };
    s.choose_shield(level);
}

pub fn profile(s: &mut State, tx: &mut Tx) {
    let current = s.model.profile();
    let profiles = s.core.disk.profiles().unwrap_or_default();
    let mut entries: Vec<Entry> = profiles
        .iter()
        .map(|p| Entry::Item(Item::new(format!("profile-{}", p.id), format!("{} Profile", p.name)).icon("person").checked(current == Some((false, p.id)))))
        .collect();
    entries.extend([
        Entry::Separator,
        Entry::Item(Item::new("settings", "Settings…").icon("gear").keys(s.bindings.get(Command::Settings))),
        command_item(s, Command::Shortcuts),
        command_item(s, Command::NewProfile),
        command_item(s, Command::EditProfile),
        command_item(s, Command::DeleteProfile),
        command_item(s, Command::ManageProfiles),
        Entry::Separator,
        Entry::Item(Item::new("about", "About Tarn").icon("info")),
    ]);
    open(s, tx, "profile-button", Side::Top, Align::End, 240.0, entries, |s, picked, tx| match picked {
        "settings" => crate::settings::show(s, Section::General, tx),
        id if id.starts_with("tarn.") => run_item(s, id, tx),
        "about" => crate::settings::show(s, Section::About, tx),
        p => {
            // A profile's first space; its tabs and data are its own.
            if let Some(id) = p.strip_prefix("profile-").and_then(|i| i.parse::<store::Id>().ok())
                && let Some(ix) = s.model.spaces.iter().position(|sp| !sp.private && sp.space.profile_id == id)
            {
                s.switch_space(ix);
            }
        }
    });
}

/// Which engine the page runs in.
fn engine_shown(s: &State, key: TabKey) -> Option<Entry> {
    let name = if s.tab(key)?.engine == WebEngine::Chromium { "Chromium" } else { "WebKit" };
    Some(Entry::Item(Item::new("engine", format!("This page runs in {name}")).icon("globe").enabled(false)))
}

fn engine_item(s: &State, key: TabKey) -> Option<Entry> {
    let t = s.tab(key)?;
    let other = if t.engine == WebEngine::Chromium { "WebKit" } else { "Chromium" };
    (cfg!(target_os = "macos") && (s.can_use_chromium(key) || t.engine == WebEngine::Chromium))
        .then(|| Entry::Item(Item::new("switch-engine", format!("Reload in {other}")).icon("reload")))
}

pub fn page(s: &mut State, tx: &mut Tx) {
    let settings = Entry::Item(Item::new("settings", "Settings…").icon("gear").keys(s.bindings.get(Command::Settings)));
    let Some(key) = s.model.active else {
        let mut entries = shield_entries(s, "Shield");
        entries.extend([Entry::Separator, settings]);
        return open(s, tx, "page-menu", Side::Bottom, Align::End, 250.0, entries, |s, picked, tx| match picked {
            "settings" => crate::settings::show(s, Section::General, tx),
            p => pick_shield(s, p),
        });
    };
    let pinned = s.tab(key).is_some_and(|t| t.kind != store::TabKind::Ephemeral);
    let mut entries = vec![
        Entry::Item(Item::new("reload", "Reload Page").icon("reload").keys(s.bindings.get(Command::Reload))),
        command_item(s, Command::ReloadOrigin),
        command_item(s, Command::Stop),
        Entry::Item(Item::new("copy-link", "Copy Link").icon("link")),
        Entry::Item(Item::new("find", "Find in Page…").icon("search").keys(s.bindings.get(Command::Find))),
        Entry::Item(Item::new("print", "Print…").icon("printer").keys(s.bindings.get(Command::Print))),
        Entry::Separator,
        Entry::Item(Item::new("pin", if pinned { "Unpin Tab" } else { "Pin Tab" }).icon("pin").keys(s.bindings.get(Command::PinTab))),
    ];
    entries.extend(engine_shown(s, key));
    entries.extend(engine_item(s, key));
    entries.extend(more::page_items(s));
    let levels = Item::new("shield", format!("Shield: {}", shield_label(s.shield()))).icon("shield").submenu(shield_levels(s), |s, id, _| pick_shield(s, id));
    entries.extend([Entry::Separator, Entry::Item(levels), settings]);
    open(s, tx, "page-menu", Side::Bottom, Align::End, if cfg!(target_os = "macos") { 250.0 } else { 280.0 }, entries, move |s, picked, tx| match picked {
        "reload" => s.reload_page(),
        "tarn.reload-origin" => crate::views::run_command(s, Command::ReloadOrigin, tx),
        "tarn.stop" => crate::views::run_command(s, Command::Stop, tx),
        "copy-link" => {
            s.copy_link(key, false, tx);
        }
        "find" => crate::views::run_command(s, Command::Find, tx),
        "print" => s.with_page(|v| v.print()),
        "pin" => s.toggle_pin(key),
        "switch-engine" => s.switch_engine(key),
        "mute" => s.mute_site_of(key),
        "settings" => crate::settings::show(s, Section::General, tx),
        id => run_item(s, id, tx),
    });
}

/// The Shield button: the level for the profile and what was blocked on this page.
pub fn shield(s: &mut State, tx: &mut Tx) {
    let blocked = s.active_tab().map_or(0, |t| t.blocked);
    let mut entries =
        vec![Entry::Item(Item::new("blocked", format!("{blocked} requests blocked on this page")).icon("shield-check").enabled(false)), Entry::Separator];
    entries.extend(shield_entries(s, "Shield level"));
    entries.push(Entry::Separator);
    if let Some((.., host)) = s.current_site() {
        let on = !s.site_paused(host.trim_end_matches('.'));
        entries.push(Entry::Item(Item::new("pause", "Block on This Site").checked(on)));
        entries.push(command_item(s, Command::SiteSettings));
    }
    entries.push(Entry::Item(Item::new("privacy", "Privacy Settings…").icon("gear")));
    open(s, tx, "shield", Side::Bottom, Align::End, 260.0, entries, |s, picked, tx| match picked {
        "privacy" => crate::settings::show(s, Section::Privacy, tx),
        "pause" => s.toggle_pause(),
        id if id.starts_with("tarn.") => run_item(s, id, tx),
        p => pick_shield(s, p),
    });
}

/// A tab's menu, from a right click on it in the sidebar or the tab row.
pub fn run_item(s: &mut State, id: &str, tx: &mut Tx) {
    if let Some(spec) = keys::specs().find(|spec| spec.id == id) {
        crate::views::run_command(s, spec.command, tx);
    }
}

pub fn command_item(s: &State, c: Command) -> Entry {
    let spec = keys::spec(c);
    let row = Item::new(spec.id, spec.title).keys(s.bindings.get(c));
    Entry::Item(match command_icon(c) {
        Some(icon) => row.icon(icon),
        None => row,
    })
}

fn command_icon(c: Command) -> Option<&'static str> {
    Some(match c {
        Command::NewFolder => "folder-plus",
        Command::NewGroup => "group",
        Command::CleanUp => "broom-sparkles",
        Command::GroupWithAssistant => "sparkles",
        Command::TidyTitles | Command::EditProfile => "pencil",
        Command::FindInTabs => "search",
        Command::Recent => "history",
        Command::CloseDuplicates => "copy",
        Command::CloseAll | Command::Stop => "close",
        Command::SwapPanes => "arrow-left-right",
        Command::RotateSplit | Command::ReloadOrigin => "reload",
        Command::LeaveSplit => "square",
        Command::ToggleSplit => "columns-2",
        Command::Settings | Command::SiteSettings => "gear",
        Command::Shortcuts => "keyboard",
        Command::NewProfile => "user-plus",
        Command::ManageProfiles => "person",
        Command::DeleteProfile => "trash",
        Command::ShowDownloads => "circle-arrow-down",
        Command::PrivateSpace => "eye-off",
        Command::ClosePrivateSpace => "close",
        Command::Print => "printer",
        Command::PinTab => "pin",
        Command::CopyClean => "link",
        Command::EditSiteScript => "code",
        _ => return None,
    })
}

pub struct HistoryRequest {
    key: TabKey,
    back: bool,
    view: std::rc::Weak<engine::osr::OsrView>,
    rows: Rc<std::cell::Cell<Option<Vec<browser_core::page_history::Entry>>>>,
}

pub fn page_history(s: &mut State, back: bool, tx: &mut Tx) {
    use browser_core::page_history;
    let Some(key) = s.model.active else { return };
    let Some(page) = s.pages.get(&key) else { return };
    if let Some(view) = page.webkit() {
        history_rows(s, key, back, page_history::entries(&view.history_list(back), back), tx);
    } else if let Some(view) = page.osr() {
        let rows = Rc::new(std::cell::Cell::new(None));
        s.history_menu = Some(HistoryRequest { key, back, view: Rc::downgrade(&view), rows: rows.clone() });
        view.navigation_history(move |list| {
            rows.set(Some(list.map(|v| page_history::chromium_entries(v, back)).unwrap_or_default()));
            None
        });
    }
}

pub fn show_history(s: &mut State, tx: &mut Tx) {
    let Some(request) = s.history_menu.take() else { return };
    if s.model.active != Some(request.key)
        || s.menu.is_some()
        || !s.pages.get(&request.key).and_then(|p| p.osr()).is_some_and(|v| request.view.ptr_eq(&Rc::downgrade(&v)))
    {
        return;
    }
    if let Some(rows) = request.rows.take() {
        history_rows(s, request.key, request.back, rows, tx);
    } else {
        s.history_menu = Some(request);
    }
}

fn history_rows(s: &mut State, key: TabKey, back: bool, rows: Vec<browser_core::page_history::Entry>, tx: &mut Tx) {
    use browser_core::page_history;
    if rows.is_empty() {
        return s.show_toast("No pages in this direction");
    }
    let mut entries = vec![Entry::Header(page_history::heading(back).into())];
    entries.extend(rows.iter().enumerate().map(|(i, row)| Entry::Item(Item::new(i.to_string(), row.menu_title()))));
    let anchor = if back { "back" } else { "forward" };
    open(s, tx, anchor, Side::Bottom, Align::Start, 320.0, entries, move |s, id, _| {
        if s.model.active == Some(key)
            && let Some(page) = s.pages.get(&key)
            && let Some(row) = id.parse::<usize>().ok().and_then(|i| rows.get(i))
        {
            if let Some(view) = page.webkit() {
                view.go_to_history(row.offset, &row.url);
            } else if let Some(view) = page.osr() {
                let row = row.clone();
                view.navigation_history(move |list| page_history::chromium_target(list?, &row));
            }
        }
    });
}

const CLEAR_SITE: &str = "clear-site";

pub fn clear_site(s: &mut State, tx: &mut Tx) {
    let Some((key, profile, host)) = s.current_site() else { return };
    let entries = vec![
        more::question(format!("Clear the data of {host}?"), "You are signed out there, and its cookies and saved settings go. The page loads again."),
        Entry::Item(Item::new(CLEAR_SITE, "Clear Cookies and Site Data").icon("trash").destructive()),
        more::cancel(),
    ];
    open(s, tx, "toolbar", Side::Bottom, Align::Center, 340.0, entries, move |s, id, _| {
        if id != CLEAR_SITE || !s.current_site().is_some_and(|(k, p, h)| k == key && p == profile && h == host) {
            return;
        }
        s.forget_certificates(key, &host);
        s.unhide(&host, None);
        let Some(page) = s.pages.get(&key) else { return };
        let (chromium, webkit) = (page.osr().map(|v| Rc::downgrade(&v)), page.webkit().map(|v| Rc::downgrade(&v)));
        s.drop_handovers((key.private, profile));
        let site = host.clone();
        let shows = move |url: Option<url::Url>| url.is_some_and(|u| u.host_str() == Some(&*site));
        crate::web::clear_site(&s.core, (key.private, profile), &host, move || {
            if let Some(view) = chromium.and_then(|v| v.upgrade()).filter(|v| shows(v.url())) {
                view.reload();
            }
            if let Some(view) = webkit.and_then(|v| v.upgrade()).filter(|v| shows(v.url())) {
                view.reload();
            }
        });
    });
}

/// Where a menu about the shown tab hangs: under its address in the sidebar, else in the middle of the top.
pub fn address_or_top(s: &State) -> (&'static str, Align) {
    match crate::sidebar::menu_place(s, "field") {
        Some((at, _)) => (at, Align::Start),
        None => ("toolbar", Align::Center),
    }
}

pub fn recent(s: &mut State, tx: &mut Tx) {
    let Some((private, profile)) = s.model.profile() else { return };
    let mut entries = vec![Entry::Header("Recently Closed".into())];
    entries.extend(s.model.closed_tabs.recent(private, profile).into_iter().map(|(serial, title, _)| Entry::Item(Item::new(serial.to_string(), title))));
    if entries.len() == 1 {
        return s.show_toast("No recently closed tabs");
    }
    let (at, align) = address_or_top(s);
    open(s, tx, at, Side::Bottom, align, 320.0, entries, |s, id, _| {
        if let Ok(serial) = id.parse() {
            s.reopen(Some(serial))
        }
    });
}

pub fn move_to_space(s: &mut State, key: TabKey, tx: &mut Tx) {
    let targets = s.model.move_targets(&s.core, key);
    if targets.is_empty() {
        return s.show_toast("No other spaces in this profile");
    }
    let entries = targets.into_iter().map(|ix| Entry::Item(Item::new(ix.to_string(), s.spaces[ix].name.clone()))).collect();
    let (at, align) = address_or_top(s);
    open(s, tx, at, Side::Bottom, align, 250.0, entries, move |s, id, _| {
        if let Ok(ix) = id.parse() {
            s.move_to_space(key, ix)
        }
    });
}

/// A Chromium page's own menu, where the user right-clicked.
pub fn page_context(s: &mut State, tx: &mut Tx) {
    let Some((key, menu)) = s.page_menu.clone() else { return };
    let mut entries = Vec::new();
    if let Some(link) = &menu.link {
        entries.extend([
            Entry::Item(Item::new("open-link", "Open Link in New Tab").icon("plus")),
            Entry::Item(Item::new("split-link", "Open Link in Split View").icon("columns-2")),
            Entry::Item(Item::new("peek-link", "Peek at Link").icon("app-window")),
            Entry::Item(Item::new("copy-link-url", "Copy Link Address").icon("link")),
            Entry::Separator,
        ]);
        let _ = link;
    }
    if let Some(_image) = &menu.image {
        entries.extend([
            Entry::Item(Item::new("open-image", "Open Image in New Tab").icon("plus")),
            Entry::Item(Item::new("copy-image-url", "Copy Image Address").icon("link")),
            Entry::Item(Item::new("save-image", "Save Image").icon("circle-arrow-down")),
            Entry::Separator,
        ]);
    }
    if !menu.selection.trim().is_empty() {
        entries.push(Entry::Item(Item::new("copy", "Copy").icon("copy")));
        entries.extend(s.search_label(key).map(|label| Entry::Item(Item::new("search", label).icon("search"))));
        // Only where the assistant is on and may see this page (S3).
        if let Some(commands) = s.selection_commands(key) {
            entries.push(Entry::Item(Item::new("ask", "Ask Assistant about Selection").icon("sparkles")));
            let commands = commands.into_iter().take(engine::view_policy::MAX_MENU_COMMANDS);
            entries.extend(commands.map(|name| Entry::Item(Item::new(format!("ask-{name}"), format!("{name} Selection")))));
        }
        entries.push(Entry::Separator);
    }
    if menu.editable {
        entries.extend([
            Entry::Item(Item::new("cut", "Cut")),
            Entry::Item(Item::new("copy", "Copy")),
            Entry::Item(Item::new("paste", "Paste")),
            Entry::Item(match snippets(s) {
                none if none.is_empty() => Item::new("snippet", "Insert Snippet…"),
                entries => Item::new("snippet", "Insert Snippet").submenu(entries, move |s, id, _| type_snippet(s, key, id)),
            }),
            Entry::Separator,
        ]);
    }
    let (back, forward) = s.tab(key).map_or((false, false), |t| (t.back, t.forward));
    entries.extend([
        Entry::Item(Item::new("back", "Back").icon("chevron-left").enabled(back).keys(s.bindings.get(Command::Back))),
        Entry::Item(Item::new("forward", "Forward").icon("chevron-right").enabled(forward).keys(s.bindings.get(Command::Forward))),
        Entry::Item(Item::new("reload", "Reload").icon("reload").keys(s.bindings.get(Command::Reload))),
    ]);
    entries.extend([Entry::Separator, Entry::Item(Item::new("zap", engine::view_policy::ZAP_ELEMENT).icon("eye-off"))]);
    if s.offers_inspector(key) {
        entries.push(Entry::Item(Item::new("inspect", "Inspect").icon("code")));
    }
    entries.extend(crate::extensions::page_entries(s, key, &menu.context));
    s.page_menu = None;
    // The page's link, so S10 judges it as that page's.
    let open_at = move |s: &mut State, url: &str, split: bool| {
        let from = s.pages.get(&key).and_then(|p| p.url());
        s.open_beside(key, url, Some(from), split);
    };
    open(s, tx, page_anchor(key), Side::Bottom, Align::Start, 240.0, entries, move |s, picked, tx| {
        let view = s.pages.get(&key).and_then(|p| p.osr());
        match picked {
            "open-link" | "split-link" => open_at(s, menu.link.as_deref().unwrap_or_default(), picked == "split-link"),
            "copy-link-url" => tx.copy(menu.link.clone().unwrap_or_default()),
            "open-image" => open_at(s, menu.image.as_deref().unwrap_or_default(), false),
            "peek-link" => {
                let from = s.pages.get(&key).and_then(|p| p.url());
                s.open_peek(Some(key), menu.link.as_deref().unwrap_or_default(), Some(from));
            }
            "save-image" => {
                let url = menu.image.as_deref().and_then(|u| url::Url::parse(u).ok());
                if !url.zip(s.pages.get(&key)).is_some_and(|(url, page)| page.save(&url).is_ok()) {
                    s.show_toast("This picture cannot be saved");
                }
            }
            "snippet" => insert_snippet(s, "page-menu-anchor", tx),
            "zap" => s.pick(crate::picker::Aim::Hide),
            "inspect" => s.inspect(key, Some((menu.x, menu.y))),
            "copy-image-url" => tx.copy(menu.image.clone().unwrap_or_default()),
            "search" => s.search_selection(key, &menu.selection),
            "ask" => s.ask_selection(key, None),
            id if id.starts_with("ask-") => s.ask_selection(key, id.strip_prefix("ask-").map(str::to_owned)),
            "copy" => drop(view.map(|v| v.edit('c'))),
            "cut" => drop(view.map(|v| v.edit('x'))),
            "paste" => drop(view.map(|v| v.edit('v'))),
            "back" => drop(view.map(|v| v.back())),
            "forward" => drop(view.map(|v| v.forward())),
            "reload" => s.reload_tab(key),
            id => drop(crate::extensions::pick_entry(s, key, id, &menu.context)),
        }
    });
}

/// The profile's snippets, to type one into the page's focused field.
pub fn insert_snippet(s: &mut State, anchor: &str, tx: &mut Tx) {
    let Some(key) = s.model.active else { return };
    let mut entries = snippets(s);
    if entries.is_empty() {
        return s.show_toast(browser_core::snippets::EMPTY);
    }
    entries.insert(0, Entry::Header("Insert Snippet".into()));
    open(s, tx, anchor, Side::Bottom, Align::Start, 240.0, entries, move |s, id, _| type_snippet(s, key, id));
}

fn snippets(s: &State) -> Vec<Entry> {
    crate::library::snippets::snippet_items(s).into_iter().map(|(id, name)| Entry::Item(Item::new(id.to_string(), name))).collect()
}

fn type_snippet(s: &mut State, key: TabKey, id: &str) {
    if let Ok(id) = id.parse() {
        s.insert_snippet(key, id);
    }
}

/// A Settings choice as a pop-up button's menu, the current choice checked.
pub fn choice<T: Copy + PartialEq + 'static>(
    anchor: &'static str,
    options: &'static [(T, &'static str)],
    current: T,
    set: fn(&mut State, T),
    tx: &mut Tx,
    s: &mut State,
) {
    let entries = options.iter().enumerate().map(|(i, (v, name))| Entry::Item(Item::new(i.to_string(), *name).checked(*v == current))).collect();
    open(s, tx, anchor, Side::Bottom, Align::End, 200.0, entries, move |s, picked, _| {
        if let Some((value, _)) = picked.parse::<usize>().ok().and_then(|i| options.get(i)) {
            set(s, *value);
        }
    });
}

/// Grows from the side that opened it, 0.96 to full size, on `POP_IN`; leaves on `EXIT`.
pub fn pop(side: Side, align: Align) -> Transition {
    let along = match align {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    };
    let origin = match side {
        Side::Top => Vec2::new(along, 1.0),
        Side::Bottom => Vec2::new(along, 0.0),
        Side::Left => Vec2::new(1.0, along),
        Side::Right => Vec2::new(0.0, along),
    };
    Transition::scale_anchor(0.96, origin).springs(SpringPair::new(motion::POP_IN, motion::EXIT))
}

/// Whether an open menu keeps the pointer from the rest of `window`: the click that closes it does
/// nothing else.
pub fn guards(s: &State, window: &str) -> bool {
    s.menu.as_ref().is_some_and(|m| m.window == window)
}

/// The open menu and its open submenu, when they belong to `window`.
pub fn render(s: &State, p: &Palette, window: &str) -> Vec<El> {
    let Some(m) = s.menu.as_ref().filter(|m| m.window == window) else { return Vec::new() };
    // Questions that give a program or an extension more access show in Tarn's own colours (S29).
    // So does the one before a site's data goes, which its card opens.
    let clears = m.entries.iter().any(|e| matches!(e, Entry::Item(it) if it.id == CLEAR_SITE));
    let secure = (clears || matches!(&*m.anchor, "ai-all-access" | "server-every")).then(|| s.secure_palette_in(p.ink.r > 0.5));
    let glass = secure.is_none() && window == s.at && s.liquid() && !m.guarded();
    let p = secure.as_ref().unwrap_or(p);
    let opened = m.open.as_ref().map(|o| o.row);
    let (anchor, width) = match crate::sidebar::menu_place(s, &m.anchor) {
        Some((anchor, width)) => (anchor.to_owned(), width),
        None => (m.anchor.clone(), m.width),
    };
    let sheet = Sheet { width, tall: submenu::tall(&m.entries), glass };
    let (list, p) = sheet.panel(s, format!("menu-{}", m.anchor), p);
    let p = &p;
    let mut list = list
        .anchored_fit(anchor, m.side, m.align, if m.side == Side::Right { space::BESIDE } else { space::S2 })
        .anchored_in("window")
        .anchored_round()
        .transition(sheet.shows(s, m.side, m.align))
        // Not a modal: Rune hides a page in Chromium's own view behind a modal, while it cuts an
        // overlay like this one out of it, so the page stays in sight.
        .on_escape(|s: &mut State, tx: &mut Tx| {
            if let Some(back) = s.menu.take().and_then(|m| m.back) {
                tx.focus(back, true);
            }
            tx.instant();
        })
        .child(submenu::outside(opened));
    list = submenu::tracked(list, opened);
    let settings = window == crate::state::windows::SETTINGS;
    if let Some(back) = m.back.as_ref().or(settings.then_some(&m.anchor)) {
        list = list.focus_return(back.clone());
    }
    let items = rows(s, p, &m.entries, |i, it| {
        let (id, opens) = (it.id.clone(), it.submenu.is_some());
        let row = item_row(format!("item-{i}"), it, p, move |s, tx| {
            if opens {
                return submenu::show(s, i, tx.focus_visible(), tx);
            }
            pick(s, &id, tx);
            s.lands(tx);
        });
        submenu::row(row, i, it, opened == Some(i), p)
    });
    // The glass is laid out with the panel, so what scrolls is a list of its own in it.
    list = list.child(col().shrink().min_h(0.0).scroll(ScrollSpec::default()).children(items));
    let guard =
        guards(s, window).then(|| el().key("menu-guard").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().hit().on_press(|_: &mut State| {}));
    guard.into_iter().chain([list]).chain(opened.and_then(|row| submenu::view(s, m, row, glass, p))).collect()
}

/// `pop` for a glass sheet. The system lays its glass out anew for each size, so a sheet of it only fades.
pub fn sheet_pop(s: &State, side: Side, align: Align) -> Transition {
    if s.over_page() { Transition::opacity().springs(SpringPair::new(motion::POP_IN, motion::EXIT)) } else { pop(side, align) }
}

/// What a menu or submenu is drawn on.
struct Sheet {
    width: f32,
    tall: f32,
    glass: bool,
}

impl Sheet {
    /// The empty panel, and the colours on it.
    fn panel(&self, s: &State, key: String, p: &Palette) -> (El, Palette) {
        let (dark, side) = (p.ink.r > 0.5, self.width.min(self.tall));
        let name = if key.starts_with("submenu") { "submenu" } else { "menu" };
        let list = col().key(key).role("menu").focusable(true).focus_group().w(self.width).padding(space::S2);
        if !self.glass {
            let solid = crate::themes::pane("menu-solid", radius::float(), 0).fill(p.float).transition(Transition::none());
            return (list.radius(radius::float()).fill(p.float).border(1.0, p.line).shadow(10.0, 32.0, p.shadow).child(solid), *p);
        }
        let danger = s.sheet_ink(p.danger, side, dark);
        (s.glass(Some(name), list, side, radius::float(), dark), Palette { danger, ..s.sheet_palette(side, dark) })
    }

    fn shows(&self, s: &State, side: Side, align: Align) -> Transition {
        if self.glass { sheet_pop(s, side, align) } else { pop(side, align) }
    }
}

fn rows(s: &State, p: &Palette, entries: &[Entry], item: impl Fn(usize, &Item) -> El) -> Vec<El> {
    let one = |(i, e): (usize, &Entry)| match e {
        Entry::Separator => el().h(1.0).mx(space::S4).my(space::S2).fill(p.line),
        Entry::Header(h) => row().h(26.0).px(space::S4).center_y().child(text(h.clone()).font(type_::LABEL).color(p.ink_faint).truncate()),
        Entry::Item(it) => item(i, it),
        Entry::View(f) => f(s, p),
    };
    entries.iter().enumerate().map(one).collect()
}

/// Closes the open menu and runs what its item `id` does.
pub fn pick(s: &mut State, id: &str, tx: &mut Tx) {
    if let Some(m) = s.menu.take() {
        (m.pick)(s, id, tx);
    }
}

fn close_menu(s: &mut State) {
    if let Some(m) = s.menu.take() {
        s.menu_closed = Some((m.anchor, std::time::Instant::now()));
    }
}

fn item_row(key: String, it: &Item, p: &Palette, press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let off = p.ink.alpha(0.45);
    let ink = if !it.enabled {
        off
    } else if it.destructive {
        p.danger
    } else {
        p.ink
    };
    let lead = match (it.checked, it.icon) {
        (true, _) => glyph("check", 14.0, p.ink),
        (false, Some(icon)) => glyph(icon, 14.0, if it.enabled { p.ink_muted } else { off }),
        (false, None) => el().size(14.0, 14.0),
    };
    let mut r = row()
        .key(key)
        .role("menuitem")
        .label(it.title.clone())
        .h(size::BUTTON)
        .px(space::S4)
        .gap(space::S4)
        .radius(radius::CONTROL)
        .center_y()
        .child(lead)
        .child(text(it.title.clone()).font(type_::BODY).color(ink).grow(1.0).truncate());
    if let Some(k) = &it.keys {
        r = r.child(text(k.clone()).font(type_::LABEL).color(if it.enabled { p.ink_faint } else { off }));
    }
    if it.submenu.is_some() {
        r = r.child(glyph("chevron-right", 12.0, p.ink_faint));
    }
    if !it.enabled {
        return r;
    }
    r.focusable(true).hover_fill(p.hover).focus_fill(p.hover).press_fill(p.press).on_press(press)
}
