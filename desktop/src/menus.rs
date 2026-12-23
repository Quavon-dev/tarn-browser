//! The browser's own menus, drawn by Rune in the window that opened them. Pages are drawn by the
//! shell too (Chromium offscreen), so a menu sits over a page like over anything else.

pub mod more;

use std::rc::Rc;

use rune::{Align, El, Side, SpringPair, Transition, Tx, Vec2, col, el, row, text};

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
    /// Opens another menu in this one's place.
    more: bool,
}

impl Item {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Item {
        Item { id: id.into(), title: title.into(), icon: None, checked: false, enabled: true, keys: None, destructive: false, more: false }
    }
    pub fn destructive(mut self) -> Item {
        self.destructive = true;
        self
    }
    pub fn more(mut self) -> Item {
        self.more = true;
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

type Drawn = Rc<dyn Fn(&State, &Palette) -> El>;
type Pick = Rc<dyn Fn(&mut State, &str, &mut Tx)>;

/// The open menu: where it hangs, what it lists, and what picking an item does.
pub struct OpenMenu {
    window: String,
    anchor: String,
    side: Side,
    align: Align,
    width: f32,
    entries: Vec<Entry>,
    pick: Pick,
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
    if s.menu.as_ref().is_some_and(|m| m.anchor == anchor) {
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
    // The menu takes the keyboard from a page in Chromium's own view, so Esc reaches it and a
    // click back in the page closes it.
    tx.focus_when_shown(format!("menu-{anchor}"), false);
    s.menu = Some(OpenMenu { window, anchor, side, align, width, entries, pick: Rc::new(pick) });
    tx.instant();
}

fn shield_entries(s: &State, header: &str) -> Vec<Entry> {
    let mut v = vec![Entry::Header(header.to_owned())];
    for level in [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown] {
        let name = shield_label(level);
        v.push(Entry::Item(Item::new(format!("shield-{name}"), name).checked(s.shield() == level)));
    }
    v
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

pub fn spaces(s: &mut State, tx: &mut Tx) {
    let mut entries: Vec<Entry> = s
        .spaces
        .iter()
        .enumerate()
        .map(|(i, sp)| {
            let item = Item::new(format!("space-{i}"), sp.name.clone()).checked(i == s.space()).keys((i < 9).then(|| format!("ctrl+{}", i + 1)).as_deref());
            Entry::Item(if sp.private { item.icon("eye-off") } else { item })
        })
        .collect();
    entries.push(Entry::Separator);
    let own = [Command::EditSpace, Command::HideSpace, Command::ShareSpace, Command::DeleteSpace];
    entries.extend(own.map(|c| command_item(s, c)));
    entries.push(Entry::Separator);
    entries.extend([Command::NewSpace, Command::ImportSpace].map(|c| command_item(s, c)));
    entries.push(Entry::Item(Item::new("space-private", "Private Space").icon("eye-off").keys(s.bindings.get(Command::PrivateSpace))));
    let (anchor, side, align) = crate::spaces::anchor(s);
    open(s, tx, anchor, side, align, 220.0, entries, |s, picked, tx| match picked {
        id if id.starts_with("tarn.") => run_item(s, id, tx),
        "space-private" => s.private_space(),
        p => {
            if let Some(i) = p.strip_prefix("space-").and_then(|i| i.parse().ok()) {
                s.switch_space(i);
            }
        }
    });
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

fn engine_item(s: &State, key: TabKey) -> Option<Entry> {
    let t = s.tab(key)?;
    let other = if t.engine == WebEngine::Chromium { "WebKit" } else { "Chromium" };
    (s.can_use_chromium(key) || t.engine == WebEngine::Chromium).then(|| Entry::Item(Item::new("switch-engine", format!("Reopen in {other}")).icon("reload")))
}

pub fn page(s: &mut State, tx: &mut Tx) {
    let Some(key) = s.model.active else { return };
    let pinned = s.tab(key).is_some_and(|t| t.kind != store::TabKind::Ephemeral);
    let mut entries = vec![
        Entry::Item(Item::new("reload", "Reload Page").icon("reload").keys(s.bindings.get(Command::Reload))),
        command_item(s, Command::ReloadOrigin),
        command_item(s, Command::Stop),
        Entry::Item(Item::new("copy-link", "Copy Link").icon("link")),
        Entry::Item(Item::new("find", "Find in Page…").icon("search").keys(s.bindings.get(Command::Find))),
        Entry::Item(Item::new("print", "Print…").keys(s.bindings.get(Command::Print))),
        Entry::Separator,
        Entry::Item(Item::new("pin", if pinned { "Unpin Tab" } else { "Pin Tab" }).keys(s.bindings.get(Command::PinTab))),
    ];
    entries.extend(engine_item(s, key));
    entries.extend(more::page_items(s));
    entries.push(Entry::Separator);
    entries.extend(shield_entries(s, "Shield"));
    entries.extend([Entry::Separator, Entry::Item(Item::new("settings", "Settings…").icon("gear").keys(s.bindings.get(Command::Settings)))]);
    open(s, tx, "page-menu", Side::Bottom, Align::End, 250.0, entries, move |s, picked, tx| match picked {
        "reload" => s.with_page(|v| v.reload()),
        "tarn.reload-origin" => crate::views::run_command(s, Command::ReloadOrigin, tx),
        "tarn.stop" => crate::views::run_command(s, Command::Stop, tx),
        "copy-link" => {
            if let Some(url) = s.active_tab().map(|t| t.url.clone()) {
                tx.copy(url);
            }
        }
        "find" => crate::views::run_command(s, Command::Find, tx),
        "print" => s.with_page(|v| v.print()),
        "pin" => s.toggle_pin(key),
        "switch-engine" => s.switch_engine(key),
        "mute" => s.toggle_mute(key),
        "settings" => crate::settings::show(s, Section::General, tx),
        id if id.starts_with("tarn.") => run_item(s, id, tx),
        p => pick_shield(s, p),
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
    Entry::Item(Item::new(spec.id, spec.title).keys(s.bindings.get(c)))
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

pub fn clear_site(s: &mut State, tx: &mut Tx) {
    let Some((key, profile, host)) = s.current_site() else { return };
    let Some(page) = s.pages.get(&key) else { return };
    let Some(url) = s.model.tab(key).and_then(|t| url::Url::parse(&t.url).ok()) else { return };
    let engine = page.engine();
    let (heading, label) = if engine == WebEngine::WebKit {
        (host.clone(), "Clear WebKit cookies and site data")
    } else {
        (url.origin().ascii_serialization(), "Clear Chromium data for this origin")
    };
    let entries = vec![Entry::Header(heading), Entry::Item(Item::new("clear", label)), Entry::Item(Item::new("cancel", "Cancel"))];
    open(s, tx, "toolbar", Side::Bottom, Align::Center, 320.0, entries, move |s, id, _| {
        if id != "clear"
            || !s.current_site().is_some_and(|(k, p, h)| k == key && p == profile && h == host)
            || !s.model.tab(key).is_some_and(|t| t.url == url.as_str())
        {
            return;
        }
        let Some(page) = s.pages.get(&key).filter(|p| p.engine() == engine) else { return };
        if let Some(view) = page.osr() {
            let weak = Rc::downgrade(&view);
            view.clear_origin(&url, move |ok| {
                if let Some(view) = weak.upgrade().filter(|_| ok) {
                    view.reload();
                }
            });
        } else if let Some(view) = page.webkit()
            && let Some(rt) = s.core.profiles.borrow().get(&(key.private, profile))
        {
            let weak = Rc::downgrade(&view);
            let host_now = host.clone();
            rt.data.clear_site_data(&host, move |_| {
                if let Some(view) = weak.upgrade().filter(|v| v.url().is_some_and(|u| u.host_str() == Some(host_now.as_str()))) {
                    view.reload();
                }
            });
        }
    });
}

pub fn recent(s: &mut State, tx: &mut Tx) {
    let Some((private, profile)) = s.model.profile() else { return };
    let mut entries = vec![Entry::Header("Recently Closed".into())];
    entries.extend(s.model.closed_tabs.recent(private, profile).into_iter().map(|(serial, title, _)| Entry::Item(Item::new(serial.to_string(), title))));
    if entries.len() == 1 {
        return s.show_toast("No recently closed tabs");
    }
    open(s, tx, "toolbar", Side::Bottom, Align::Center, 320.0, entries, |s, id, _| {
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
    open(s, tx, "toolbar", Side::Bottom, Align::Center, 250.0, entries, move |s, id, _| {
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
            Entry::Item(Item::new("open-link", "Open Link in New Tab")),
            Entry::Item(Item::new("peek-link", "Peek at Link")),
            Entry::Item(Item::new("copy-link-url", "Copy Link Address").icon("link")),
            Entry::Separator,
        ]);
        let _ = link;
    }
    if let Some(_image) = &menu.image {
        entries.extend([
            Entry::Item(Item::new("open-image", "Open Image in New Tab")),
            Entry::Item(Item::new("copy-image-url", "Copy Image Address")),
            Entry::Item(Item::new("save-image", "Save Image").icon("circle-arrow-down")),
            Entry::Separator,
        ]);
    }
    if !menu.selection.trim().is_empty() {
        let short: String = menu.selection.chars().take(24).collect();
        entries.extend([
            Entry::Item(Item::new("copy", "Copy")),
            Entry::Item(Item::new("search", format!("Search for “{short}”")).icon("search")),
        ]);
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
            Entry::Item(Item::new("snippet", "Insert Snippet…").more()),
            Entry::Separator,
        ]);
    }
    let (back, forward) = s.tab(key).map_or((false, false), |t| (t.back, t.forward));
    entries.extend([
        Entry::Item(Item::new("back", "Back").enabled(back).keys(s.bindings.get(Command::Back))),
        Entry::Item(Item::new("forward", "Forward").enabled(forward).keys(s.bindings.get(Command::Forward))),
        Entry::Item(Item::new("reload", "Reload").keys(s.bindings.get(Command::Reload))),
    ]);
    entries.extend([Entry::Separator, Entry::Item(Item::new("zap", "Zap Element…").icon("eye-off"))]);
    if s.inspectable(key) {
        entries.push(Entry::Item(Item::new("inspect", "Inspect").icon("code")));
    }
    entries.extend(crate::extensions::page_entries(s, key, &menu.context));
    s.page_menu = None;
    let open_at = move |s: &mut State, url: &str| {
        if let Some(new) = s.model.open_tab(&s.core, url, None, browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top) {
            s.model.reload_space(&s.core);
            s.select_key(new);
        }
    };
    open(s, tx, "page-menu-anchor", Side::Bottom, Align::Start, 240.0, entries, move |s, picked, tx| {
        let view = s.pages.get(&key).and_then(|p| p.osr());
        match picked {
            "open-link" => open_at(s, menu.link.as_deref().unwrap_or_default()),
            "copy-link-url" => tx.copy(menu.link.clone().unwrap_or_default()),
            "open-image" => open_at(s, menu.image.as_deref().unwrap_or_default()),
            "peek-link" => {
                let from = s.pages.get(&key).and_then(|p| p.url());
                s.open_peek(Some(key), menu.link.as_deref().unwrap_or_default(), Some(from));
            }
            "save-image" => {
                let url = menu.image.as_deref().and_then(|u| url::Url::parse(u).ok());
                if !url.zip(view).is_some_and(|(url, v)| v.download(&url)) {
                    s.show_toast("This picture cannot be saved");
                }
            }
            "snippet" => insert_snippet(s, "page-menu-anchor", tx),
            "zap" => s.pick(crate::picker::Aim::Hide),
            "inspect" => s.inspect(key, Some((menu.x, menu.y))),
            "copy-image-url" => tx.copy(menu.image.clone().unwrap_or_default()),
            "search" => {
                if let Some(url) = s.to_url(&format!("{} ", menu.selection.trim())) {
                    open_at(s, &url);
                }
            }
            "ask" => s.ask_selection(key, None),
            id if id.starts_with("ask-") => s.ask_selection(key, id.strip_prefix("ask-").map(str::to_owned)),
            "copy" => drop(view.map(|v| v.edit('c'))),
            "cut" => drop(view.map(|v| v.edit('x'))),
            "paste" => drop(view.map(|v| v.edit('v'))),
            "back" => drop(view.map(|v| v.back())),
            "forward" => drop(view.map(|v| v.forward())),
            "reload" => drop(view.map(|v| v.reload())),
            id => drop(crate::extensions::pick_entry(s, key, id, &menu.context)),
        }
    });
}

/// The profile's snippets, to type one into the page's focused field.
pub fn insert_snippet(s: &mut State, anchor: &str, tx: &mut Tx) {
    let Some(key) = s.model.active else { return };
    let snippets = crate::library::snippets::snippet_items(s);
    if snippets.is_empty() {
        return s.show_toast(browser_core::snippets::EMPTY);
    }
    let entries = std::iter::once(Entry::Header("Insert Snippet".into()))
        .chain(snippets.into_iter().map(|(id, name)| Entry::Item(Item::new(id.to_string(), name))))
        .collect();
    open(s, tx, anchor, Side::Bottom, Align::Start, 240.0, entries, move |s, id, _| {
        if let Ok(id) = id.parse() {
            s.insert_snippet(key, id);
        }
    });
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

/// The open menu, when it belongs to `window`.
pub fn render(s: &State, p: &Palette, window: &str) -> Option<El> {
    let m = s.menu.as_ref().filter(|m| m.window == window)?;
    // Questions that give a program or an extension more access show in Tarn's own colours (S29).
    let secure = matches!(&*m.anchor, "ai-all-access" | "server-every").then(|| s.secure_palette_in(p.ink.r > 0.5));
    let p = secure.as_ref().unwrap_or(p);
    let mut list = col()
        .key(format!("menu-{}", m.anchor))
        .role("menu")
        .focusable(true)
        .w(m.width)
        .radius(radius::FLOAT)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(10.0, 32.0, p.shadow)
        .padding(space::S2)
        .anchored(m.anchor.clone(), m.side, m.align, space::S2)
        .anchored_round()
        .transition(pop(m.side, m.align))
        // Not a modal: Rune hides a page in Chromium's own view behind a modal, while it cuts an
        // overlay like this one out of it, so the page stays in sight.
        .on_escape(|s: &mut State, tx: &mut Tx| {
            s.menu = None;
            tx.instant();
        })
        .child(crate::views::outside(close_menu));
    for (i, e) in m.entries.iter().enumerate() {
        list = list.child(match e {
            Entry::Separator => el().h(1.0).mx(space::S4).my(space::S2).fill(p.line),
            Entry::Header(h) => row().h(26.0).px(space::S4).center_y().child(text(h.clone()).font(type_::LABEL).color(p.ink_faint).truncate()),
            Entry::Item(it) => item_row(i, it, p),
            Entry::View(f) => f(s, p),
        });
    }
    Some(list)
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

fn item_row(i: usize, it: &Item, p: &Palette) -> El {
    let ink = if !it.enabled {
        p.ink_faint
    } else if it.destructive {
        p.danger
    } else {
        p.ink
    };
    let lead = match (it.checked, it.icon) {
        (true, _) => glyph("check", 14.0, p.ink),
        (false, Some(icon)) => glyph(icon, 14.0, p.ink_muted),
        (false, None) => el().size(14.0, 14.0),
    };
    let mut r = row()
        .key(format!("item-{i}"))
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
        r = r.child(text(k.clone()).font(type_::LABEL).color(p.ink_faint));
    }
    if it.more {
        r = r.child(glyph("chevron-right", 12.0, p.ink_faint));
    }
    if !it.enabled {
        return r;
    }
    let id = it.id.clone();
    r.focusable(true).hover_fill(p.hover).press_fill(p.press).on_press(move |s: &mut State, tx: &mut Tx| {
        pick(s, &id, tx);
        tx.instant();
    })
}
