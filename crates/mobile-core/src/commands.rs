// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command bar: which commands it offers, what choosing one does, and the further actions of its rows.

use std::time::Instant;

use browser_core::haptics::Event as Haptic;
use browser_core::palette::{self, Action, Command, Entry, Item};
use browser_core::prefs::{self, ToolbarDesign};
use browser_core::shortcuts::{self, Keystrokes as _};
use browser_core::tabs::TabKey;
use browser_core::text::bounded_title;
use browser_core::toast::Tone;
use browser_core::{live_folder, quick_links, space_share, sync, tab_menu, tarn_ext, theme_library};
use engine::tarn_ext::PageKind;
use serde_json::{Value, json};
use store::{Id, TabKind};

use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session, haptic, pick_file, show};
use crate::shell::Shell;
use crate::{assistant, easels, keys, page_tools, panels, settings_pages};

/// What the field on a phone lists.
const PHONE: [Command; 12] = [
    Command::ReopenClosedTab,
    Command::CopyLink,
    Command::TogglePin,
    Command::Reader,
    Command::ShowHistory,
    Command::ShowDownloads,
    Command::ManageBookmarks,
    Command::InsertSnippet,
    Command::OpenNotes,
    Command::OpenSnippets,
    Command::OpenEasels,
    Command::Settings,
];

/// Has the user pick the file of a shared space.
pub(crate) fn import_space() -> Out {
    Out::of(Change::Screen).ask(pick_file(space_share::MAX_FILE, json!({ "do": "spaceFile" })))
}

const EXTENSION_WORDS: &str = "extension add-on install options settings";

/// A row of the command card.
#[derive(Clone)]
pub(crate) enum Row {
    Item(Entry),
    Extension(String, Extension),
}

#[derive(Clone)]
pub(crate) enum Extension {
    Install,
    Options(Id, String),
    Servers(String),
    Command(String, String),
}

/// The rows of the extensions of the profile on screen, by their label.
pub(crate) fn extensions<D: Platform>(s: &Shell<D>) -> Vec<(String, Extension)> {
    let Some(profile) = s.extension_profile() else { return Vec::new() };
    let installed = s.core.disk.extensions(profile).unwrap_or_default();
    let options = installed.iter().filter(|r| s.ext.rt.has_options(profile, &r.install_id));
    let options = options.map(|r| (format!("Extension Options: {}", bounded_title(&r.name)), Extension::Options(profile, r.install_id.clone())));
    let servers = installed.iter().filter(|r| s.server_grants(profile, &r.install_id).is_some());
    let servers = servers.map(|r| (format!("Add Server: {}\u{2026}", bounded_title(&r.name)), Extension::Servers(r.install_id.clone())));
    let commands = s.ext.rt.commands(profile).into_iter();
    let commands = commands.map(|(install, name, command)| (tarn_ext::command_label(&name, &command), Extension::Command(install, command.name)));
    std::iter::once(("Install Extension\u{2026}".to_owned(), Extension::Install)).chain(options).chain(servers).chain(commands).collect()
}

impl<D: Platform> Session<D> {
    pub(crate) fn offers(&self, command: Command) -> bool {
        let s = &self.shell;
        if PHONE.contains(&command) {
            return true;
        }
        if !s.sidebar_layout {
            return false;
        }
        if let Some(action) = shortcuts::for_command(command) {
            return keys::of(s).offered(action);
        }
        match command {
            Command::CloseSplit => s.wide,
            Command::AutoHideSidebar | Command::SidebarToolbar | Command::SidebarChats | Command::SidebarBookmarks => !s.tabs_on_top(),
            Command::ZapElement => s.zappable(),
            Command::SaveForLater | Command::ShowQrCode => s.share_url().is_some(),
            Command::TakeScreenshot | Command::CaptureArea | Command::CaptureElement | Command::CaptureFullPage | Command::ClipToEasel | Command::SavePdf => {
                s.offers_capture()
            }
            Command::ViewSource => s.offers_capture(),
            Command::Measure => s.offers_capture() && s.measures(),
            Command::ImportSpace => s.can_add_space(),
            Command::SyncNow => !D::private_process() && sync::config(&s.core.disk).is_some(),
            Command::ReturnToPinned
            | Command::CloseDuplicates
            | Command::ReadingList
            | Command::BookmarkTab
            | Command::BookmarkAllTabs
            | Command::CompactToolbar
            | Command::ChangeTheme
            | Command::GlassDesign
            | Command::NextSearchEffect
            | Command::NextBackdrop
            | Command::FavoritesEverywhere
            | Command::Ask
            | Command::AskPage
            | Command::BackHistory
            | Command::ForwardHistory
            | Command::SyncSettings
            | Command::SetUpTarn
            | Command::AddQuickLink
            | Command::ToggleQuickLinks
            | Command::KeyboardShortcuts
            | Command::OpenLiveSource
            | Command::StopLiveFolder
            | Command::SidebarCalendar
            | Command::Snapshots
            | Command::ShareSpace
            | Command::ShareAllSpaces
            | Command::RefreshLiveClips => true,
            _ => false,
        }
    }

    /// Tells which keys also run `command`, now and then.
    pub(crate) fn name_keys(&mut self, command: Command) {
        let keys = keys::of(&self.shell);
        let action = shortcuts::for_command(command).filter(|action| keys.offered(*action));
        let Some((action, shown)) = action.and_then(|action| Some((action, keys.shown(action, &shortcuts::stored(&self.shell.core.disk))?))) else { return };
        self.shell.offer_hint(shortcuts::label(action), &shown, false);
    }

    pub(crate) fn commands(&self) -> palette::State {
        let s = &self.shell;
        let (active, kind, private) = (s.model.active, s.model.active_tab().map(|t| t.kind), s.model.private());
        let (url, page) = (s.active_url(), s.active_page());
        palette::State {
            pinned: kind == Some(TabKind::Pinned),
            pin_blocked: kind.is_some_and(|kind| !tab_menu::pinnable(kind, s.in_burner())),
            split: s.shown_split().is_some(),
            reopenable: !private && !s.recently_closed().is_empty(),
            duplicates: !s.duplicate_tabs().is_empty(),
            no_tab: active.is_none(),
            no_page: url.is_empty(),
            private,
            assistant: s.model.assistant_offered(&s.core, Some(url.as_str()).filter(|url| !url.is_empty())),
            returns: active.and_then(|key| s.return_url(key)).is_some(),
            reader: s.offers_reader().then_some(false),
            back: page.is_some_and(|p| p.back),
            forward: page.is_some_and(|p| p.forward),
            quick_links: s.switch_on(quick_links::SHOW),
            calendar: s.calendar_offered(),
            developer: s.measures(),
            live_folder: live_folder::active_folder(&s.model).map(|(_, live)| live),
            ..palette::State::default()
        }
    }

    /// `call` has the size of the page, which a capture of it takes.
    pub(crate) fn run_command(&mut self, command: Command, call: &Value, now: Instant) -> Out {
        let screen = |id: &str| Out::of(Change::Screen).ask(show(id));
        let panel = |act: &str| json!({ "do": "panelAct", "act": act });
        let on_active = |session: &mut Self, act: fn(&mut Shell<D>, TabKey)| {
            session.done(|s| {
                if let Some(key) = s.model.active {
                    act(s, key);
                }
            })
        };
        let toggled = |session: &mut Self, switch: prefs::Switch| session.done(|s| s.set_switch(switch, !s.switch_on(switch)));
        match command {
            Command::ReopenClosedTab => self.done(|s| {
                s.reopen_closed();
            }),
            Command::TogglePin => on_active(self, Shell::toggle_pin),
            Command::Reader => self.act(Shell::open_reader),
            Command::ShowHistory => screen("history"),
            Command::ShowDownloads => screen("downloads"),
            Command::ManageBookmarks => screen("bookmarks"),
            Command::InsertSnippet => self.pick_snippet(),
            Command::OpenNotes => screen("settings:notes"),
            Command::OpenSnippets => screen("settings:snippets"),
            Command::OpenEasels | Command::RefreshLiveClips => screen(easels::ID),
            Command::Measure => screen(page_tools::MEASURE),
            Command::ViewSource => self.act(Shell::view_source),
            Command::Snapshots => screen("spaces"),
            Command::ShareSpace => {
                let id = self.shell.model.current_space().map(|space| space.space.id);
                settings_pages::run(self, &json!({ "do": "setting", "act": "shareSpace", "id": id }), now)
            }
            Command::ShareAllSpaces => settings_pages::run(self, &json!({ "do": "setting", "act": "shareSpaces" }), now),
            Command::ImportSpace => import_space(),
            Command::ClipToEasel => page_tools::clip_to_easel(self, call),
            Command::Settings => screen("settings"),
            Command::ReturnToPinned => on_active(self, Shell::return_to_pinned).ask(show("page")),
            Command::CloseDuplicates => self.done(Shell::close_duplicates).ask(haptic(Haptic::TabClosed)),
            Command::ZapElement => panels::run(self, &panel("zap"), now),
            Command::TakeScreenshot => panels::run(self, &panel("screenshot"), now),
            Command::CaptureFullPage => panels::run(self, &panel("fullPage"), now),
            Command::SavePdf => panels::run(self, &panel("pdf"), now),
            Command::CaptureArea => screen(page_tools::AREA),
            Command::CaptureElement => page_tools::capture_element(self, call),
            Command::SaveForLater => self.done(|s| {
                s.save_for_later(browser_core::now());
            }),
            Command::ShowQrCode => screen("qr"),
            Command::ReadingList => screen("readingList"),
            Command::BookmarkTab => panels::bookmark(self, None),
            Command::BookmarkAllTabs => panels::bookmark_all(self),
            Command::CloseSplit => on_active(self, |s, key| {
                s.splits.close(key);
            }),
            Command::AutoHideSidebar => self.done(|s| s.set_auto_hide_sidebar(!s.switch_on(prefs::AUTO_HIDE_SIDEBAR))),
            Command::SidebarToolbar => self.done(|s| s.set_choice(prefs::SIDEBAR_TOOLBAR, !s.switch_on(prefs::SIDEBAR_TOOLBAR))),
            Command::CompactToolbar => self.done(|s| {
                let next = if ToolbarDesign::of(&s.core.disk) == ToolbarDesign::Compact { ToolbarDesign::Classic } else { ToolbarDesign::Compact };
                for (switch, on) in next.switches() {
                    s.set_choice(switch, on);
                }
                s.apply_theme();
            }),
            Command::ChangeTheme => screen("settings:appearance"),
            Command::GlassDesign => self.done(Shell::toggle_glass_design),
            Command::NextSearchEffect => self.done(|s| s.next_look(|disk| theme_library::next_effect(disk).map(drop))),
            Command::NextBackdrop => self.done(|s| s.next_look(|disk| theme_library::next_backdrop(disk).map(drop))),
            Command::SidebarChats => toggled(self, prefs::SIDEBAR_CHATS),
            Command::SidebarBookmarks => toggled(self, prefs::SIDEBAR_BOOKMARKS),
            Command::SidebarCalendar => self.done(|s| s.set_calendar(!s.calendar_on())),
            Command::FavoritesEverywhere => toggled(self, prefs::FAVORITES_EVERYWHERE),
            Command::ToggleQuickLinks => toggled(self, quick_links::SHOW),
            Command::Ask | Command::AskPage => assistant::run(self, &json!({ "do": "assistant", "act": "open", "page": command == Command::AskPage }), now),
            Command::BackHistory | Command::ForwardHistory => screen(page_tools::HISTORY),
            Command::SyncSettings => screen("settings:sync"),
            Command::SyncNow => Out::of(self.shell.sync_now()),
            Command::SetUpTarn => screen("setup"),
            Command::AddQuickLink => screen("quickLink"),
            Command::KeyboardShortcuts => screen("shortcuts"),
            Command::OpenLiveSource | Command::StopLiveFolder => {
                let Some((folder, _)) = live_folder::active_folder(&self.shell.model) else { return Out::default() };
                if command == Command::OpenLiveSource { self.open_live_source(folder) } else { self.done(|s| s.stop_live_folder(folder)) }
            }
            _ => shortcuts::for_command(command).map_or_else(|| Out::of(Change::Screen), |action| self.act_on(action, now)),
        }
    }

    pub(crate) fn open_live_source(&mut self, folder: Id) -> Out {
        let Some(source) = live_folder::source_of(&self.shell.model, folder) else { return Out::default() };
        self.done(|s| {
            s.new_tab(Some(source.url().as_str()));
        })
        .ask(show("page"))
    }

    pub(crate) fn run_extension(&mut self, row: Extension, now: Instant) -> Out {
        match row {
            Extension::Install => Out::of(Change::Screen).ask(show("settings:extensions")),
            Extension::Servers(install) => Out::of(Change::Screen).ask(show(&format!("settings:extension:{install}"))),
            Extension::Options(profile, install) => {
                let out = self.act(|s| s.open_options(profile, &install, PageKind::Options, now));
                if self.shell.popup().is_some() { out.ask(show("extension")) } else { out }
            }
            Extension::Command(install, name) if name == "_execute_action" => self.act(|s| s.click_action(&install, now)).ask(show("page")),
            Extension::Command(install, name) => self.act(|s| s.run_command(&install, &name, now)).ask(show("page")),
        }
    }

    /// The row the field's list named `id`.
    pub(crate) fn row(&self, id: &str) -> Option<Row> {
        let field = self.field.as_ref()?;
        let at = |prefix: &str| id.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
        if let Some(ix) = at("h") {
            let page = field.rows.get(ix)?;
            return Some(Row::Item(Entry { item: Item::History(page.url.clone()), label: page.title.clone(), detail: String::new() }));
        }
        let ix = at("s")?;
        if palette::sectioned(&field.typed) {
            return field.sections.iter().flat_map(|(_, rows)| rows).nth(ix).cloned().map(Row::Item);
        }
        field.found.iter().flat_map(|(_, rows)| rows).nth(ix).cloned()
    }

    fn row_actions(&self, id: &str) -> Vec<(Item, String, Action)> {
        let Some(Row::Item(Entry { item, .. })) = self.row(id) else { return Vec::new() };
        let targets = self.row_targets(&item);
        let names: Vec<&str> = targets.iter().map(|(_, name)| name.as_str()).collect();
        palette::actions(&item, &names).into_iter().map(|(name, action)| (item.clone(), name, action)).collect()
    }

    fn row_targets(&self, item: &Item) -> Vec<(usize, String)> {
        let Item::Tab(id) = item else { return Vec::new() };
        if self.shell.in_burner() { Vec::new() } else { self.shell.move_targets(TabKey { private: self.shell.model.private(), id: *id }) }
    }

    /// The further actions of a row, and what choosing one does.
    pub(crate) fn row_command(&mut self, call: &Value, now: Instant) -> Out {
        let id = call["id"].as_str().unwrap_or_default();
        let actions = self.row_actions(id);
        if call["do"] == "rowMenu" {
            let rows = actions.iter().enumerate().map(|(at, (_, label, _))| json!({ "id": at.to_string(), "label": label, "enabled": true }));
            return Out { result: rows.collect(), ..Out::default() };
        }
        let chosen = call["act"].as_str().and_then(|at| at.parse::<usize>().ok()).and_then(|at| actions.into_iter().nth(at));
        let Some((item, _, action)) = chosen else { return Out::default() };
        if matches!(action, Action::Run | Action::Switch | Action::Open) {
            return self.pick(id, call, now);
        }
        let targets = self.row_targets(&item);
        self.field = None;
        match (item, action) {
            (Item::Tab(id), action) => {
                let key = TabKey { private: self.shell.model.private(), id };
                match action {
                    Action::Close => self.done(|s| s.close_tab(key)).ask(haptic(Haptic::TabClosed)),
                    Action::CopyLink => {
                        let link = self.shell.copy_link_of(key, false);
                        self.copied(link)
                    }
                    Action::MoveToSpace(at) => targets.get(at).map_or_else(Out::default, |(ix, _)| {
                        self.done(|s| {
                            s.move_tab(key, *ix);
                        })
                    }),
                    _ => Out::default(),
                }
            }
            (Item::Bookmark(url) | Item::History(url), action) => match action {
                Action::OpenInNewTab => self
                    .done(|s| {
                        s.new_tab(Some(&url));
                    })
                    .ask(show("page")),
                Action::CopyLink => {
                    self.shell.toast_as(Tone::Success, "Copied".into());
                    self.copied(Some(url))
                }
                Action::RemoveFromHistory => self.done(|s| s.remove_history_url(&url)),
                _ => Out::default(),
            },
            (Item::Command(_), _) => Out::default(),
        }
    }
}

impl<D: Platform> Shell<D> {
    fn next_look(&mut self, step: impl FnOnce(&store::Store) -> Result<(), String>) {
        if let Err(why) = step(&self.core.disk) {
            self.toast_as(Tone::Warning, why);
        }
        self.apply_theme();
    }

    pub(crate) fn stop_live_folder(&mut self, folder: Id) {
        live_folder::stop(&mut self.model, &self.core, folder);
    }
}

/// The commands and extension rows `text` names.
pub(crate) fn found<D: Platform>(session: &Session<D>, text: &str) -> Vec<Row> {
    let extra = if browser_core::command::names_commands(text) { extensions(&session.shell) } else { Vec::new() };
    let named: Vec<(String, &str)> = extra.iter().map(|(label, _)| (label.clone(), EXTENSION_WORDS)).collect();
    let rows = palette::rows(text, session.commands(), |command| session.offers(command), &named).into_iter();
    rows.map(|(label, row)| match row {
        palette::Row::Command(command) => Row::Item(Entry { item: Item::Command(command), label, detail: String::new() }),
        palette::Row::Extra(at) => Row::Extension(label, extra[at].1.clone()),
    })
    .collect()
}
