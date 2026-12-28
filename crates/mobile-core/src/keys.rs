// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A hardware keyboard: which of Tarn's shortcuts it reaches, with the keys the user chose for
//! them, and what each does. Keys are written `ctrl+alt+shift+cmd+k`, as `nsh-shared` stores them.

use std::time::Instant;

use browser_core::haptics::Event as Haptic;
use browser_core::shortcuts::{self, Action, Keyboard, Keystrokes, SELECTABLE_TABS, SWITCHABLE_SPACES};
use browser_core::switcher::{MAX_CARDS, SHOW_DELAY, Switcher};
use serde_json::{Value, json};

use crate::clock::Change;
use crate::data::Platform;
use crate::panels;
use crate::session::{Out, Session, haptic, key_of, pick_file, show, tab_name};
use crate::shell::Shell;

/// Editing keys and Esc, which Tarn's own shortcuts never take.
const EDITING: [&str; 7] = ["mod+z", "mod+shift+z", "mod+x", "mod+c", "mod+v", "mod+a", "escape"];

/// The keys of a tablet's or phone's keyboard; `apple`: ⌘ is the command key instead of Ctrl.
pub(crate) struct Keys {
    pub apple: bool,
    pub tablet: bool,
    pub wide: bool,
}

pub(crate) fn of<D: Platform>(s: &Shell<D>) -> Keys {
    Keys { apple: cfg!(target_os = "ios"), tablet: s.sidebar_layout, wide: s.wide }
}

fn numbered() -> impl Iterator<Item = Action> {
    (1..=SELECTABLE_TABS).map(Action::SelectTab).chain((1..=SWITCHABLE_SPACES).map(Action::SwitchSpace))
}

impl Keys {
    fn canonical(&self, keys: &str) -> Option<String> {
        let (mods, key) = keys.trim().rsplit_once('+').unwrap_or(("", keys.trim()));
        let mods: Vec<&str> = mods.split('+').filter(|m| !m.is_empty()).map(|m| if m == "mod" { if self.apple { "cmd" } else { "ctrl" } } else { m }).collect();
        let order = ["ctrl", "alt", "shift", "cmd"];
        let known = !key.is_empty() && !key.contains(char::is_whitespace) && mods.iter().all(|m| order.contains(m));
        known.then(|| order.into_iter().filter(|m| mods.contains(m)).chain([key]).collect::<Vec<_>>().join("+"))
    }

    /// Keys as `parse` reads them, to show how they are typed.
    pub fn example(&self) -> &'static str {
        if self.apple { "cmd+shift+y" } else { "ctrl+shift+y" }
    }

    /// What `pressed` does, as the user set the shortcuts.
    pub fn action(&self, pressed: &str, stored: &std::collections::HashMap<String, String>) -> Option<Action> {
        let pressed = self.canonical(pressed)?;
        let set = numbered().find(|a| shortcuts::default_keys(*a, self.keyboard()).is_some_and(|keys| self.written(&keys) == pressed));
        set.or_else(|| shortcuts::keymap(self, stored).into_iter().find(|(keys, _)| *keys == pressed).map(|(_, action)| action))
    }

    /// The keys that run `action`, as the user set them, in words.
    pub fn shown(&self, action: Action, stored: &std::collections::HashMap<String, String>) -> Option<String> {
        shortcuts::keymap(self, stored).iter().find(|(_, a)| *a == action).map(|(keys, _)| self.display(keys))
    }

    /// Every shortcut under its section, with its keys.
    pub fn list(&self, stored: &std::collections::HashMap<String, String>) -> Vec<(&'static str, Vec<(&'static str, String)>)> {
        let map = shortcuts::keymap(self, stored);
        let defaults = shortcuts::table(self.keyboard(), |a| self.offered(a));
        let own = |label: &str| map.iter().find(|(_, a)| shortcuts::label(*a) == label).map(|(keys, _)| self.display(keys));
        defaults.into_iter().map(|(name, rows)| (name, rows.into_iter().map(|(label, keys)| (label, own(label).unwrap_or(keys))).collect())).collect()
    }
}

impl Keystrokes for Keys {
    fn keyboard(&self) -> Keyboard {
        if self.apple { Keyboard::Apple } else { Keyboard::Other }
    }

    fn offered(&self, action: Action) -> bool {
        match action {
            Action::ToggleSplitView
            | Action::FocusNextPane
            | Action::FocusPreviousPane
            | Action::SwapPanes
            | Action::RotateSplitLayout
            | Action::RemoveFromSplitView => self.tablet && self.wide,
            Action::ToggleSidebar | Action::ToggleTabsOnTop | Action::ToggleShortcuts | Action::NewGroup => self.tablet,
            Action::CloseAllTabs
            | Action::CopyMarkdownLink
            | Action::PictureInPicture
            | Action::ToggleLibrary
            | Action::NewWindow
            | Action::CloseWindow
            | Action::Minimize
            | Action::ToggleFullScreen
            | Action::HideTarn
            | Action::HideOthers => false,
            _ => true,
        }
    }

    fn written(&self, keys: &str) -> String {
        self.canonical(keys).unwrap_or_else(|| keys.to_owned())
    }

    fn parse(&self, raw: &str) -> Result<String, &'static str> {
        let keys = self.canonical(&raw.to_lowercase()).ok_or("Not a key combination.")?;
        let (command, wrong) = if self.apple { ("cmd", "Use ⌘ with the key.") } else { ("ctrl", "Use Ctrl with the key.") };
        if keys.split('+').any(|part| part == command) { Ok(keys) } else { Err(wrong) }
    }

    fn fixed(&self, keys: &str) -> bool {
        let keys = self.written(keys);
        let set = numbered().filter_map(|a| shortcuts::default_keys(a, self.keyboard()));
        EDITING.iter().map(|k| (*k).to_owned()).chain(set).any(|k| self.written(&k) == keys)
    }

    fn display(&self, keys: &str) -> String {
        let keys = self.written(keys);
        shortcuts::shown(&if self.apple { keys.replace("cmd", "mod") } else { keys }, self.keyboard())
    }
}

/// The list of shortcuts, for the card that shows it. `pressed` are all keys Tarn takes with what they do, for a system that has to know them before.
pub(crate) fn list<D: Platform>(s: &Shell<D>) -> Value {
    let (own, stored) = (of(s), shortcuts::stored(&s.core.disk));
    let set = numbered().filter_map(|a| shortcuts::default_keys(a, own.keyboard()).map(|keys| (keys, a)));
    let pressed = shortcuts::keymap(&own, &stored).into_iter().chain(set).map(|(keys, action)| {
        let label = match action {
            Action::SelectTab(n) => format!("Select tab {n}"),
            Action::SwitchSpace(n) => format!("Switch to space {n}"),
            _ => shortcuts::label(action).to_owned(),
        };
        json!({ "keys": own.written(&keys), "label": label })
    });
    let sections = own.list(&stored).into_iter().map(|(title, rows)| {
        let rows = rows.into_iter().map(|(label, keys)| json!({ "label": label, "keys": keys }));
        json!({ "title": title, "rows": rows.collect::<Vec<_>>() })
    });
    json!({ "title": shortcuts::label(Action::ToggleShortcuts), "sections": sections.collect::<Vec<_>>(), "pressed": pressed.collect::<Vec<_>>() })
}

/// The recent tabs on screen while Ctrl is held, the one that letting go shows marked.
pub(crate) fn switcher<D: Platform>(session: &Session<D>) -> Value {
    let Some(open) = session.switcher.as_ref().filter(|s| s.shown) else { return Value::Null };
    json!({ "tabs": open.order.iter().map(|key| tab_name(*key)).collect::<Vec<_>>(), "at": open.index, "hint": "Tab to move · Let go to switch · Esc to stay" })
}

/// A key went down. The result says whether Tarn took it: `"held"` while letting go of the
/// modifier has still to be told, `"back"` where the shell closes what lies over the page.
pub(crate) fn pressed<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let keys = call["keys"].as_str().unwrap_or_default();
    if keys == "escape" {
        return escape(session);
    }
    let own = of(&session.shell);
    if own.canonical(keys) == own.canonical("mod+z") {
        return undo(session, call);
    }
    let stored = shortcuts::stored(&session.shell.core.disk);
    let Some(action) = own.action(keys, &stored) else { return Out::default() };
    let recent = matches!(action, Action::RecentTab | Action::RecentTabBack);
    if call["again"] == true && !recent && !matches!(action, Action::NextTab | Action::PreviousTab | Action::ZoomIn | Action::ZoomOut) {
        return Out { result: json!(true), ..Out::default() };
    }
    let out = session.act_on(action, now);
    Out { result: if session.switcher.is_some() { json!("held") } else { json!(true) }, ..out }
}

/// Undo belongs to the text field or the page that has the keyboard (`typing`), else to Tarn.
fn undo<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    if call["typing"] == true {
        return Out::default();
    }
    let mut undone = false;
    let out = session.done(|s| undone = s.undo_last());
    Out { result: json!(undone), ..out }
}

fn escape<D: Platform>(session: &mut Session<D>) -> Out {
    if session.switcher.take().is_some() {
        return Out { result: json!(true), ..Out::of(Change::Screen) };
    }
    let over = session.field.is_some() || session.asked.is_some() || session.front.screen != "page" || session.shell.peek_view().is_some();
    Out { result: if over { json!("back") } else { json!(false) }, ..Out::default() }
}

/// The switcher's own calls: letting go of the modifier shows the marked tab, and so does pressing one.
pub(crate) fn switch<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let Some(open) = &mut session.switcher else { return Out::default() };
    if let Some(opened) = call["opened"].as_u64() {
        open.shown |= open.opened == opened;
        return Out::of(Change::Screen);
    }
    if let Some(key) = call["tab"].as_str().and_then(key_of) {
        open.pick(key);
    }
    let key = open.selected();
    session.switcher = None;
    session.activate(Some(key))
}

impl<D: Platform> Session<D> {
    fn activate(&mut self, key: Option<browser_core::tabs::TabKey>) -> Out {
        match key.filter(|key| self.shell.model.tab(*key).is_some()) {
            Some(key) => self.done(|s| s.activate(key)).ask(show("page")),
            None => Out::of(Change::Screen),
        }
    }

    /// Shows a screen, or the page again where that screen is in front.
    fn toggle(&self, screen: &str) -> Out {
        Out::of(Change::Screen).ask(show(if self.front.screen == screen { "page" } else { screen }))
    }

    pub(crate) fn act_on(&mut self, action: Action, now: Instant) -> Out {
        let active = self.shell.model.active;
        let panel = |act: &str| json!({ "do": "panelAct", "act": act });
        match action {
            Action::NewTab => self.new_tab(),
            Action::OpenFile => Out::of(Change::Screen).ask(pick_file(Shell::<D>::MAX_FILE, json!({ "do": "openFile" }))),
            Action::OpenLocation | Action::CommandBar => {
                self.open_field(false);
                Out::of(Change::Screen).ask(show("page"))
            }
            Action::CloseTab => self.done(|s| active.into_iter().for_each(|key| s.close_or_unload(key))).ask(haptic(Haptic::TabClosed)),
            Action::ReopenClosedTab => self.done(|s| {
                if !s.reopen_closed() {
                    s.toast_as(browser_core::toast::Tone::Info, "No closed tab to reopen.".into());
                }
            }),
            Action::SelectTab(n) => self.activate(self.shell.model.slot(usize::from(n))),
            Action::LastTab => self.activate(self.shell.model.slot(9)),
            Action::NextTab | Action::PreviousTab => self.activate(self.shell.model.cycled(action == Action::NextTab)),
            Action::RecentTab | Action::RecentTabBack => self.recent(action == Action::RecentTab),
            Action::TogglePin => self.done(|s| active.into_iter().for_each(|key| s.toggle_pin(key))),
            Action::NewGroup => self.done(|s| {
                browser_core::sidebar::new_group(&mut s.model, &s.core, active);
            }),
            Action::ToggleSplitView => self.done(|s| match active {
                Some(key) if s.splits.contains(key) => _ = s.splits.close(key),
                Some(key) => s.split_with(key),
                None => {}
            }),
            Action::FocusNextPane | Action::FocusPreviousPane => {
                let next = active.and_then(|key| self.shell.splits.of(key)?.next(key, action == Action::FocusNextPane));
                self.activate(next)
            }
            Action::SwapPanes => self.done(|s| {
                if let Some((key, next)) = active.and_then(|key| Some((key, s.splits.of(key)?.next(key, true)?))) {
                    s.splits.swap(key, next);
                }
            }),
            Action::RotateSplitLayout => self.done(|s| active.into_iter().for_each(|key| _ = s.splits.rotate(key))),
            Action::RemoveFromSplitView => self.done(|s| active.into_iter().for_each(|key| s.leave_split(key))),
            Action::Reload => self.act(|s| s.reload_active("reload")),
            Action::ReloadFromOrigin => self.act(|s| s.reload_active("reloadFromOrigin")),
            Action::StopLoading => self.act(Shell::stop_loading),
            Action::Back => self.act(|s| s.active_command("back", Value::Null)),
            Action::Forward => self.act(|s| s.active_command("forward", Value::Null)),
            Action::Find if active.is_some() => Out::of(Change::Screen).ask(show("find")),
            Action::FindNext | Action::FindPrevious => {
                panels::run(self, &json!({ "do": "panelAct", "act": "find", "backwards": action == Action::FindPrevious }), now)
            }
            Action::FindInTabs => self.toggle("findTabs"),
            Action::ZoomIn => self.act(|s| s.zoom_by(0.1)),
            Action::ZoomOut => self.act(|s| s.zoom_by(-0.1)),
            Action::ZoomReset => self.act(|s| s.zoom(1.)),
            Action::CopyLink | Action::CopyCleanLink => {
                let link = self.shell.copy_link(action == Action::CopyCleanLink);
                self.copied(link)
            }
            Action::TakeScreenshot => panels::run(self, &panel("screenshot"), now),
            Action::Print => panels::run(self, &panel("print"), now),
            Action::ToggleReader if self.front.screen == "reader" => self.toggle("reader"),
            Action::ToggleReader if self.shell.offers_reader() => self.act(Shell::open_reader),
            Action::BookmarkTab => panels::bookmark(self, None),
            Action::ManageBookmarks => self.toggle("bookmarks"),
            Action::ShowHistory => self.toggle("history"),
            Action::ToggleDownloads => self.toggle("downloads"),
            Action::ToggleSidebar => self.done(Shell::toggle_sidebar),
            Action::ToggleTabsOnTop => self.done(Shell::toggle_tabs_on_top),
            Action::NewSpace if self.shell.can_add_space() => Out::of(Change::Screen).ask(show("space:new")),
            Action::PrivateSpace if self.shell.model.private() => self.close_private(false),
            Action::PrivateSpace => self.done(Shell::enter_private).ask(show("page")),
            Action::BurnerTab if !self.shell.in_burner() && !D::private_process() => self.done(Shell::open_burner).ask(show("page")),
            Action::Settings => self.toggle("settings"),
            Action::ToggleShortcuts => self.toggle("shortcuts"),
            Action::SwitchSpace(n) => match self.shell.spaces().get(usize::from(n) - 1).map(|space| space.ix) {
                Some(ix) => self
                    .done(|s| {
                        s.choose_space(ix, browser_core::now());
                    })
                    .ask(show("page")),
                None => Out::default(),
            },
            _ => Out::default(),
        }
    }

    fn recent(&mut self, forward: bool) -> Out {
        Switcher::press(&mut self.switcher, &self.shell.model, forward, MAX_CARDS);
        let first = self.switcher.as_ref().filter(|s| s.opened == s.presses).map(|s| s.opened);
        let out = Out::of(Change::Screen);
        match first {
            Some(opened) => out.ask(json!({ "do": "later", "ms": SHOW_DELAY.as_millis() as u64, "call": { "do": "switch", "opened": opened } })),
            None => out,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const PC: Keys = Keys { apple: false, tablet: true, wide: true };

    #[test]
    fn keys_reach_the_action_the_user_set_for_them() {
        let none = HashMap::new();
        assert_eq!(PC.action("ctrl+t", &none), Some(Action::NewTab));
        assert_eq!(PC.action("shift+ctrl+t", &none), Some(Action::ReopenClosedTab), "in any order");
        assert_eq!(PC.action("ctrl+3", &none), Some(Action::SelectTab(3)));
        assert_eq!(PC.action("alt+2", &none), Some(Action::SwitchSpace(2)));
        assert_eq!(PC.action("ctrl+c", &none), None, "copying stays the page's");
        let set = HashMap::from([(Action::NewTab.setting_key(), "ctrl+shift+y".to_owned())]);
        assert_eq!((PC.action("ctrl+shift+y", &set), PC.action("ctrl+t", &set)), (Some(Action::NewTab), None));
        let clash = HashMap::from([(Action::NewTab.setting_key(), "ctrl+c".to_owned())]);
        assert_eq!(PC.action("ctrl+t", &clash), Some(Action::NewTab), "a key for editing is not taken");
        assert_eq!(Keys { apple: true, ..PC }.action("cmd+t", &none), Some(Action::NewTab));
    }

    #[test]
    fn a_phone_offers_neither_split_view_nor_the_sidebar() {
        let phone = Keys { tablet: false, wide: false, ..PC };
        let none = HashMap::new();
        assert_eq!((phone.action("ctrl+s", &none), phone.action("ctrl+alt+n", &none)), (None, None));
        assert_eq!((PC.action("ctrl+s", &none), PC.action("ctrl+alt+n", &none)), (Some(Action::ToggleSidebar), Some(Action::ToggleSplitView)));
    }

    #[test]
    fn the_list_shows_the_keys_in_use() {
        let set = HashMap::from([(Action::NewTab.setting_key(), "ctrl+shift+y".to_owned())]);
        let tabs = PC.list(&set).into_iter().find(|(name, _)| *name == "Tabs").unwrap().1;
        assert!(tabs.contains(&("New tab", "Ctrl+Shift+Y".to_owned())) && tabs.contains(&("Command bar", "Ctrl+K".to_owned())));
        assert!(!tabs.iter().any(|(label, _)| *label == "Close all tabs"), "only what the app can do");
    }
}
