// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the search bar lists besides pages: the commands of `browser_core::palette` under the names
//! that fit now, the ones only this app has, the other spaces and the extensions' commands.

use browser_core::command::{Input, Section};
use browser_core::palette::{self as core, Command as Core, Item, Row};
use browser_core::tabs::TabKey;
use browser_core::text::bounded_title;
use store::{TabKind, WebEngine};
use url::Url;

use crate::keys::{self, Command};
use crate::state::{ACTIONS, Action, ActionId, Pick, State};

const SPACE_WORDS: &str = "space workspace";

/// The command of this app that does what the core's `c` names.
fn ours(c: Core) -> Option<ActionId> {
    Some(ActionId::Command(match c {
        Core::Settings => Command::Settings,
        Core::OpenFile => Command::OpenFile,
        Core::NewGroup => Command::NewGroup,
        Core::BookmarkTab => Command::BookmarkPage,
        Core::BookmarkAllTabs => Command::BookmarkAll,
        Core::ManageBookmarks => Command::ShowBookmarks,
        Core::NewSpace => Command::NewSpace,
        Core::EditSpace => Command::EditSpace,
        Core::ShareSpace => Command::ShareSpace,
        Core::ShareAllSpaces => Command::ShareSpaces,
        Core::ImportSpace => Command::ImportSpace,
        Core::PrivateSpace => Command::PrivateSpace,
        Core::BurnerTab => Command::BurnerTab,
        Core::NewProfile => Command::NewProfile,
        Core::EditProfile => Command::EditProfile,
        Core::ReopenClosedTab => Command::ReopenTab,
        Core::ToggleSidebar => Command::ToggleSidebar,
        Core::TabDeck => Command::AllTabs,
        Core::AutoHideSidebar => Command::AutoHideSidebar,
        Core::HideToolbar => Command::HideToolbar,
        Core::CompactToolbar => Command::CompactToolbar,
        Core::SidebarToolbar => Command::SidebarToolbar,
        Core::FavoritesEverywhere => Command::FavoritesEverywhere,
        Core::ChangeTheme => Command::Themes,
        Core::GlassDesign => Command::LiquidGlass,
        Core::NextSearchEffect => Command::NextEffect,
        Core::NextBackdrop => Command::NextBackdrop,
        Core::CloseAllTabs => Command::CloseAll,
        Core::SaveSnapshot => Command::SaveSnapshot,
        Core::Snapshots => Command::ShowSnapshots,
        Core::ShowDownloads => Command::ShowDownloads,
        Core::ReloadInChromium | Core::ReloadInWebKit => return Some(ActionId::SwitchEngine),
        Core::CopyCleanLink => Command::CopyClean,
        Core::TogglePin => Command::PinTab,
        Core::ToggleMute => Command::MuteSite,
        Core::ShowHistory => Command::ShowHistory,
        Core::BackHistory => Command::BackHistory,
        Core::ForwardHistory => Command::ForwardHistory,
        Core::RenameTab => Command::RenameTab,
        Core::ResetTitle => Command::ResetTitle,
        Core::ReturnToPinned => Command::ReturnPinned,
        Core::SetPinnedUrl => Command::SetPinned,
        Core::SleepOthers => Command::SleepOthers,
        Core::Memory => Command::ShowMemory,
        Core::CloseDuplicates => Command::CloseDuplicates,
        Core::SiteSettings => Command::SiteSettings,
        Core::EditSiteScript => Command::EditSiteScript,
        Core::ZapElement => Command::ZapElement,
        Core::ToggleSplitView | Core::CloseSplit => Command::ToggleSplit,
        Core::FocusNextPane => Command::NextPane,
        Core::FocusPreviousPane => Command::PreviousPane,
        Core::SwapPanes => Command::SwapPanes,
        Core::RotateSplitLayout => Command::RotateSplit,
        Core::RemoveFromSplitView => Command::LeaveSplit,
        Core::Reader => Command::Reader,
        Core::SaveForLater => Command::SaveForLater,
        Core::Archived => Command::ShowArchived,
        Core::PictureInPicture => Command::PictureInPicture,
        Core::TakeScreenshot => Command::Screenshot,
        Core::CaptureArea => Command::ScreenshotArea,
        Core::CaptureElement => Command::ScreenshotElement,
        Core::CaptureFullPage => Command::ScreenshotFull,
        Core::Measure => Command::Measure,
        Core::ToggleInspector => Command::Inspector,
        Core::ViewSource => Command::ViewSource,
        Core::InsertSnippet => Command::InsertSnippet,
        Core::SavePdf => Command::SavePdf,
        Core::CopyMarkdownLink => Command::CopyMarkdown,
        Core::CopyTitle => Command::CopyTitle,
        Core::Share => Command::Share,
        Core::ShowQrCode => Command::QrCode,
        Core::FindInTabs => Command::FindInTabs,
        Core::ImportBrowserData => Command::ImportData,
        Core::NewWindow => Command::NewWindow,
        Core::FullScreen => Command::FullScreen,
        Core::StopLoading => Command::Stop,
        Core::ReloadFromOrigin => Command::ReloadOrigin,
        Core::CloseWindow => Command::CloseWindow,
        Core::KeyboardShortcuts => Command::Shortcuts,
        Core::Ask => Command::Assistant,
        Core::AskPage => Command::AskPage,
        Core::AskByVoice => Command::AskVoice,
        Core::SetUpTarn => Command::SetUp,
        Core::CloseSidePanel => Command::CloseSidePanel,
        Core::SyncSettings => Command::SyncSettings,
        Core::SyncNow => Command::SyncNow,
        Core::MakeLiveFolder => Command::LiveFolder,
        Core::AddQuickLink => Command::AddQuickLink,
        Core::ToggleQuickLinks => Command::ToggleQuickLinks,
        Core::OpenNotes => Command::ShowNotes,
        Core::OpenEasels => Command::ShowEasels,
        Core::ClipToEasel => Command::ClipToEasel,
        Core::SidebarCalendar => Command::SidebarCalendar,
        Core::OpenSnippets => Command::ShowSnippets,
        Core::ToastAction => Command::ToastAction,
        Core::TabsOnTop => Command::TabsOnTop,
        Core::GesturesBar => Command::GesturesBar,
        Core::SidebarChats => Command::SidebarChats,
        Core::SidebarBookmarks => Command::SidebarBookmarks,
        Core::ShowLibrary => Command::ShowLibrary,
        Core::DuplicateTab => Command::DuplicateTab,
        Core::CopyLink => Command::CopyLink,
        Core::ReadingList => Command::ReadingList,
        Core::OpenLiveSource => Command::LiveSource,
        Core::StopLiveFolder => Command::StopLive,
        Core::RefreshLiveClips => Command::RefreshClips,
        Core::OpenInTarn => Command::OpenInTarn,
        #[cfg(target_os = "macos")]
        Core::MoveInspector => Command::MoveInspector,
        #[cfg(not(target_os = "macos"))]
        Core::MoveInspector => return None,
        Core::SeparateSignIns => Command::SeparateSignIns,
        #[cfg(target_os = "macos")]
        Core::FillPassword => Command::FillPassword,
        #[cfg(not(target_os = "macos"))]
        Core::FillPassword => return None,
    }))
}

/// Other words that find a command only this app has.
fn words(c: Command) -> &'static str {
    match c {
        Command::PrivateWindow => "incognito",
        Command::BurnerWindow => "incognito throwaway temporary private",
        Command::ClosePrivateSpace => "incognito burner leave end delete",
        Command::DeveloperTools => "devtools inspector",
        Command::DeviceSize => "responsive mobile phone preview devtools",
        Command::LocalServers => "localhost devtools",
        Command::Print => "paper pdf",
        Command::Find => "search text",
        Command::TranslatePage => "language",
        Command::ReadAloud => "speak voice listen",
        Command::DarkSite => "night colours colors",
        Command::PauseSite => "adblock ads shield allow",
        Command::ClearHistory => "delete browsing data",
        Command::ClearSite => "delete cookies cache storage",
        Command::BookmarksBar => "favorites favourites links row toolbar",
        Command::ImportBookmarks | Command::ExportBookmarks => "html netscape favorites favourites backup",
        Command::Extensions | Command::InstallExtension => "addons plugins",
        Command::CleanUp | Command::GroupWithAssistant => "group sort organise organize",
        Command::NewFolder | Command::AddToGroup => "organise organize",
        Command::ManageProfiles => "accounts settings",
        Command::PrivacySettings => "shield ads trackers",
        Command::DeleteProfileData => "erase clear wipe",
        _ => "",
    }
}

impl State {
    pub fn palette_state(&self) -> core::State {
        let key = self.model.active;
        let tab = key.and_then(|k| self.model.tab(k));
        let url = tab.map(|t| t.url.as_str()).unwrap_or_default();
        let live = key.and_then(|k| self.live.get(&k));
        core::State {
            pinned: tab.is_some_and(|t| t.kind != TabKind::Ephemeral),
            pin_blocked: key.is_some_and(|k| self.model.pin_toggle(k).is_none()),
            split: key.is_some_and(|k| self.splits.contains(k)),
            reopenable: !self.model.closed_tabs.is_empty(),
            duplicates: !browser_core::tabs::duplicates(&self.model.tabs, key.map(|k| k.id), |t| t.url.clone()).is_empty(),
            no_tab: tab.is_none(),
            no_page: url.is_empty(),
            private: self.model.private(),
            assistant: self.assistant_allowed(),
            voice: engine::listen::AVAILABLE,
            muted: self.current_site().and_then(|(k, ..)| Some(self.pages.get(&k)?.is_muted())),
            reader: Some(self.reading()),
            custom_title: tab.is_some_and(|t| !t.custom_title.is_empty()),
            renamable: tab.is_some(),
            drifted: key.is_some_and(|k| self.model.pinned_drift(k, url).is_some()),
            returns: key.is_some_and(|k| self.model.return_url(k, url).is_some()),
            sleep_others: true,
            unpinned: !self.model.ephemeral_keys().is_empty(),
            loading: live.is_some_and(|l| l.loading),
            toast: self.toast.as_ref().and_then(crate::toast::Toast::names_action),
            developer: key.is_some_and(|k| self.tools_on(k, false)),
            inspector: key.is_some_and(|k| self.offers_inspector(k)),
            mini_window: self.mini_window().is_some(),
            side_panel: self.panel_name().is_some(),
            live_folder: browser_core::live_folder::active_folder(&self.model).map(|(_, live)| live),
            back: live.is_some_and(|l| l.back) || key.is_some_and(|k| self.page_behind(k).is_some()),
            forward: live.is_some_and(|l| l.forward),
            quick_links: browser_core::quick_links::SHOW.on(&self.core.disk),
            calendar: platform::calendar::available(),
            separate: self.model.current_space().is_some_and(|s| s.space.data_store_uuid.is_some()),
            passwords: self.fills_passwords(),
        }
    }

    /// The engine the shown tab can reload in instead of its own.
    fn other_engine(&self) -> Option<WebEngine> {
        let key = self.model.active.filter(|k| cfg!(target_os = "macos") && !k.private)?;
        if self.tab(key)?.engine == WebEngine::Chromium {
            return Some(WebEngine::WebKit);
        }
        let stale = matches!(self.core.chromium_staleness.get(), browser_core::staleness::Staleness::Unavailable(_));
        (!stale && self.can_use_chromium(key)).then_some(WebEngine::Chromium)
    }

    fn has_command(&self, c: Core) -> bool {
        match c {
            Core::ZapElement => self.current_site().is_some_and(|(k, ..)| !k.private && !self.locked_down(k, &self.model.tab(k).unwrap().url)),
            Core::SiteSettings | Core::EditSiteScript => self.current_site().is_some(),
            Core::ReadingList => browser_core::bookmarks::reading_list(&self.bookmarks()).is_some(),
            Core::ImportBrowserData => browser_core::import::available(),
            Core::SyncNow => browser_core::sync::config(&self.core.disk).is_some(),
            _ => ours(c).is_some(),
        }
    }

    /// Whether `c` has something to act on, `known` being `palette_state`.
    pub fn runs(&self, c: Command, known: &core::State) -> bool {
        let id = ActionId::Command(c);
        let mut same = core::COMMANDS.iter().map(|(_, _, core)| *core).filter(|core| ours(*core) == Some(id)).peekable();
        match c {
            Command::RefreshClips => self.has_live_clips(),
            Command::RestartToUpdate => self.update_ready(),
            _ if same.peek().is_none() => self.usable(c),
            _ => same.any(|core| known.shows(core) && self.has_command(core)),
        }
    }

    /// Whether a command the core does not know has something to act on now.
    fn usable(&self, c: Command) -> bool {
        let key = self.model.active;
        let live = key.and_then(|k| self.live.get(&k));
        match c {
            Command::Back => live.is_some_and(|l| l.back) || key.is_some_and(|k| self.page_behind(k).is_some()),
            Command::Forward => live.is_some_and(|l| l.forward),
            Command::Reload
            | Command::Find
            | Command::FindNext
            | Command::FindPrevious
            | Command::ZoomIn
            | Command::ZoomOut
            | Command::ZoomReset
            | Command::Print
            | Command::MuteTab
            | Command::CloseTab
            | Command::TabToWindow
            | Command::TranslatePage
            | Command::ReadAloud => key.is_some(),
            Command::AddToGroup => key.and_then(|k| self.model.tab(k)).is_some_and(|t| t.kind == TabKind::Ephemeral),
            Command::CloseOthers => key.is_some_and(|k| !browser_core::sidebar::other_unpinned(&self.model, k).is_empty()),
            Command::CloseBelow => key.is_some_and(|k| !self.model.tabs_below(k).is_empty()),
            Command::MoveToSpace => key.is_some_and(|k| !self.model.move_targets(&self.core, k).is_empty()),
            Command::KeepPeek => self.tools.peek.is_some(),
            Command::ShowPlaying | Command::PlayPause => self.playing_tab().is_some(),
            Command::PauseSite
            | Command::DarkSite
            | Command::ClearSite
            | Command::SiteDefault
            | Command::SiteStandard
            | Command::SiteStrict
            | Command::SiteLockdown => self.current_site().is_some(),
            Command::Recent => !self.model.closed_tabs.is_empty(),
            Command::NewChat | Command::GroupWithAssistant | Command::TidyTitles => self.assistant_allowed(),
            Command::ImportBookmarks => self.import_refused().is_none() && self.library.import.running().is_none(),
            Command::ExportBookmarks => self.saved_profile().is_some(),
            Command::StopAgent => self.agent_active(),
            Command::StopOutdated => self.core.chromium_continues.get().is_some(),
            Command::ClosePrivateSpace => self.model.private_to_close().is_some(),
            _ => true,
        }
    }

    /// The commands `query` names, best first, under the names that fit now.
    fn commands(&self, query: &str) -> Vec<Pick> {
        if !browser_core::command::names_commands(query) {
            return Vec::new();
        }
        let known: Vec<ActionId> = core::COMMANDS.iter().filter_map(|(_, _, c)| ours(*c)).collect();
        let own = keys::specs().map(|s| s.command).filter(|c| !known.contains(&ActionId::Command(*c)) && self.usable(*c));
        let own: Vec<(ActionId, String, &str)> = own
            .map(|c| (ActionId::Command(c), keys::spec(c).title.to_owned(), words(c)))
            .chain(ACTIONS.iter().map(|(id, title)| (*id, (*title).to_owned(), "protection blocking level")))
            .collect();
        let extra: Vec<(String, &str)> = own.iter().map(|(_, title, words)| (title.clone(), *words)).collect();
        let mut found = core::ranked(query, &self.palette_state(), |c| self.has_command(c), &extra);
        if found.iter().any(|(_, row)| matches!(row, Row::Command(Core::ReloadInChromium | Core::ReloadInWebKit))) {
            let other = self.other_engine();
            found.retain(|(_, row)| match row {
                Row::Command(Core::ReloadInChromium) => other == Some(WebEngine::Chromium),
                Row::Command(Core::ReloadInWebKit) => other == Some(WebEngine::WebKit),
                _ => true,
            });
        }
        let id = |row| match row {
            Row::Command(c) => ours(c),
            Row::Extra(ix) => Some(own[ix].0),
        };
        found.into_iter().filter_map(|(title, row)| Some(Pick::Action(Action { id: id(row)?, title }))).collect()
    }

    /// Going to another space or taking the shown tab there, then the extensions' commands.
    fn space_rows(&self, query: &str) -> Vec<Pick> {
        if !browser_core::command::names_commands(query) {
            return Vec::new();
        }
        let name = |ix: usize| bounded_title(&self.model.spaces[ix].space.name);
        let others = (0..self.model.spaces.len()).filter(|ix| *ix != self.model.space_ix);
        let mut rows: Vec<(Pick, String, &str)> = Vec::new();
        let mut add = |id: ActionId, title: String| rows.push((Pick::Action(Action { id, title: title.clone() }), title, SPACE_WORDS));
        others.for_each(|ix| add(ActionId::Space(ix), format!("Switch to {}", name(ix))));
        for ix in self.model.active.map(|key| self.model.move_targets(&self.core, key)).unwrap_or_default() {
            add(ActionId::MoveToSpace(ix), format!("Move Tab to {}", name(ix)));
        }
        rows.extend(self.extension_picks().into_iter().map(|(pick, title)| (Pick::Extension(pick, title.clone()), title, "")));
        let ranked = browser_core::command::rank_commands(query, rows.iter().map(|(_, title, words)| (title.as_str(), *words)));
        ranked.into_iter().map(|ix| rows[ix].0.clone()).collect()
    }

    /// Everything a query that starts with `>` lists.
    pub fn command_list(&self, query: &str) -> Vec<Pick> {
        self.commands(query).into_iter().chain(self.space_rows(query)).collect()
    }

    /// The rows for typed words, before the pages from the library: what Tarn answers itself, open
    /// tabs at a typed address, then what was typed and the commands it names; a command named in
    /// full comes before what was typed, a tab at the address with another query after it.
    pub fn typed_rows(&self, query: &str) -> Vec<Pick> {
        let mut out: Vec<Pick> = core::answers(query).into_iter().map(Pick::Answer).collect();
        let mut below = Vec::new();
        if let Some(url) = self.typed_address(query) {
            for (key, tab, space) in self.model.tabs_showing(&self.core, &url) {
                let rows = if browser_core::tabs::other_query(&url, &tab.url) { &mut below } else { &mut out };
                rows.push(match space {
                    None => Pick::Tab(key),
                    Some(space) => Pick::Elsewhere { key, title: browser_core::command::display_title(&tab.custom_title, &tab.title, &tab.url), space },
                });
            }
        }
        let mut commands = self.commands(query);
        commands.truncate(core::PLAIN_ROOM);
        let exact = named_in_full(&commands, query);
        let typed = Pick::Go(query.to_owned());
        if exact {
            out.extend(commands.into_iter().chain([typed]).chain(below));
        } else {
            out.extend([typed].into_iter().chain(below).chain(commands));
        }
        out.extend(self.space_rows(query));
        out
    }

    /// Whether `query` is the whole name of a command.
    pub fn names_command(&self, query: &str) -> bool {
        named_in_full(&self.commands(query), query)
    }

    fn typed_address(&self, query: &str) -> Option<Url> {
        match self.classify(query)? {
            Input::Navigate(u) => Some(self.core.clean_user_url(self.model.profile(), u)),
            _ => None,
        }
    }

    /// The icon, name and hint of the row that runs `query` as typed.
    pub fn typed_row(&self, query: &str) -> (&'static str, String, String) {
        use browser_core::command::{ENGINES, search_engine};
        match self.classify(query) {
            Some(Input::Navigate(u)) => ("globe", browser_core::text::bounded_url(u.as_str()), "Open".into()),
            Some(Input::External(u)) => ("globe", browser_core::text::bounded_url(u.as_str()), format!("Open in another app ({})", u.scheme())),
            Some(Input::Rejected) => ("globe", query.into(), "This kind of address cannot be opened".into()),
            _ => {
                let shortcuts = browser_core::settings::search_shortcuts(&self.core.disk);
                ("search", query.into(), format!("Search {}", search_engine(query, &ENGINES[self.search_engine()], shortcuts).name))
            }
        }
    }

    /// What the empty command bar lists: the first tabs and Favorites, which it opens on, then, as
    /// one scrolls, the core's other sections.
    pub fn empty_rows(&self) -> Vec<(Section, Pick)> {
        let sp = self.current();
        let tabs = sp.pinned.iter().chain(&sp.tabs).take(4).map(|t| (Section::SwitchTo, Pick::Tab(t.key)));
        let mut out: Vec<(Section, Pick)> = tabs.chain(sp.tiles.iter().take(4).map(|t| (Section::Favorites, Pick::Tab(t.key)))).collect();
        let (bookmarks, history) = (self.bookmarks(), self.history());
        let active = self.model.active.map(|k| k.id);
        let data = core::Data { tabs: &self.model.tabs, active, bookmarks: &bookmarks, history: &history, now: browser_core::now() };
        let mut found = core::sections(&self.palette_state(), |c| self.has_command(c), &data);
        for section in [Section::Favorites, Section::Frequent, Section::Do, Section::QuickActions] {
            for entry in found.iter_mut().filter(|(s, _)| *s == section).flat_map(|(_, rows)| std::mem::take(rows)) {
                let pick = match entry.item {
                    Item::Tab(id) => Pick::Tab(TabKey { private: self.model.private(), id }),
                    Item::Bookmark(url) | Item::History(url) => Pick::Visit(url, entry.label),
                    Item::Command(c) => match ours(c) {
                        Some(id) => Pick::Action(Action { id, title: entry.label }),
                        None => continue,
                    },
                };
                if !out.iter().any(|(_, listed)| *listed == pick) {
                    out.push((section, pick));
                }
            }
        }
        out
    }

    /// The row Enter takes while the user has picked none.
    pub fn first_pick(&self, query: &str) -> usize {
        let rows = self.results(query);
        let answers = rows.iter().take_while(|p| matches!(p, Pick::Answer(_))).count();
        core::default_row(answers, rows.len()).unwrap_or(usize::MAX)
    }

    /// Shows a tab wherever it is, going to its space first.
    pub fn go_to_tab(&mut self, key: TabKey) {
        if self.model.tab(key).is_none()
            && let Ok(tab) = self.core.store(key.private).tab(key.id)
            && let Some(ix) = self.model.spaces.iter().position(|s| s.private == key.private && s.space.id == tab.space_id)
        {
            self.switch_space(ix);
        }
        self.select_key(key);
    }
}

fn named_in_full(commands: &[Pick], query: &str) -> bool {
    matches!(commands.first(), Some(Pick::Action(a)) if a.title.trim_end_matches('…').eq_ignore_ascii_case(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn titles(s: &State, query: &str) -> Vec<String> {
        let title = |p| match p {
            Pick::Action(a) => Some(a.title),
            Pick::Answer(a) => Some(a.label),
            _ => None,
        };
        s.results(query).into_iter().filter_map(title).collect()
    }

    #[test]
    fn plain_words_find_commands_by_name_and_by_other_words() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        assert_eq!(s.results("incognito")[0], Pick::Go("incognito".into()), "Enter still searches");
        assert!(titles(&s, "incognito").contains(&"Private Space".to_owned()));
        assert!(titles(&s, "incognito").contains(&"New Private Window".to_owned()));
        assert!(titles(&s, "devtools").iter().any(|t| t.contains("Developer Tools")));
        assert!(titles(&s, "sp").is_empty(), "two letters name nothing");
        assert!(titles(&s, "tab").len() <= core::PLAIN_ROOM);
        assert!(matches!(&s.results("pin tab")[0], Pick::Action(a) if a.title == "Pin Tab"), "named in full, it comes first");
        for asked in [">close", "> close"] {
            let found = s.results(asked);
            assert!(!found.is_empty() && found.iter().all(|p| matches!(p, Pick::Action(_))), "{asked}");
        }
    }

    #[test]
    fn a_command_that_cannot_run_now_is_left_out() {
        let mut s = fresh();
        for (query, title) in [("> reopen", "Reopen Closed Tab"), ("> zoom in", "Zoom In"), ("> pin", "Pin Tab")] {
            assert!(!titles(&s, query).contains(&title.to_owned()), "{title}");
        }
        s.new_tab("https://a.test/");
        assert!(titles(&s, "> zoom in").contains(&"Zoom In".to_owned()));
        assert!(!titles(&s, "> close split").contains(&"Close Split View".to_owned()));
        s.close_active();
        assert!(titles(&s, "> reopen").contains(&"Reopen Closed Tab".to_owned()));
    }

    #[test]
    fn the_inspector_is_offered_only_where_it_may_open() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let offered = |s: &State| ["Show or Hide Inspector", "Move Inspector to Other Side"].map(|t| titles(s, "> inspector").contains(&t.to_owned()));
        assert_eq!(offered(&s), [false; 2]);
        s.set_switch(crate::dev::DEVELOPER, true);
        assert_eq!(offered(&s), [true, cfg!(target_os = "macos")]);
        s.private_space();
        s.new_tab("https://a.test/");
        assert!(s.model.active.unwrap().private);
        if cfg!(target_os = "macos") {
            assert_eq!(offered(&s), [false; 2]);
        }
    }

    #[test]
    fn what_was_typed_says_whether_it_searches_or_opens() {
        let s = fresh();
        for query in ["dark", "12*7", "two words", "incognito"] {
            let (icon, name, hint) = s.typed_row(query);
            assert_eq!((icon, name.as_str(), hint.as_str()), ("search", query, "Search DuckDuckGo"));
        }
        assert_eq!(s.typed_row("a.test/x"), ("globe", "https://a.test/x".into(), "Open".into()));
        assert_eq!(s.typed_row("mailto:a@b.test").2, "Open in another app (mailto)");
        assert_eq!(s.typed_row("javascript:alert(1)").2, "This kind of address cannot be opened");
    }

    #[test]
    fn sums_units_and_emoji_are_answered_and_enter_still_runs_what_was_typed() {
        let s = fresh();
        for (query, label) in [("12*4", "= 48"), ("3 km in m", "= 3000 m")] {
            assert!(matches!(&s.results(query)[0], Pick::Answer(a) if a.label == label), "{query}: {:?}", s.results(query)[0]);
            assert_eq!(s.results(query)[s.first_pick(query)], Pick::Go(query.into()));
        }
        assert_eq!(s.first_pick("alpine lakes"), 0);
    }

    #[test]
    fn a_typed_address_with_another_query_opens_before_the_open_tab_is_offered() {
        let mut s = fresh();
        s.new_tab("https://a.test/x?q=1");
        let there = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        let enter = |s: &State, query: &str| s.results(query)[s.first_pick(query)].clone();
        for query in ["https://a.test/x", "https://a.test/x?q=1"] {
            assert_eq!(enter(&s, query), Pick::Tab(there), "{query}");
        }
        let other = "https://a.test/x?q=2";
        assert_eq!(s.results(other)[..2], [Pick::Go(other.into()), Pick::Tab(there)]);
        assert_eq!(enter(&s, other), Pick::Go(other.into()));
        s.new_space();
        s.new_tab("https://b.test/");
        assert_eq!(enter(&s, other), Pick::Go(other.into()));
        assert!(matches!(&s.results(other)[1], Pick::Elsewhere { key, .. } if *key == there));
        assert!(matches!(enter(&s, "https://a.test/x"), Pick::Elsewhere { key, .. } if key == there));
    }

    #[test]
    fn other_spaces_and_their_tabs_are_rows() {
        let mut s = fresh();
        s.new_tab("https://a.test/x");
        let there = s.model.active.unwrap();
        s.new_space();
        s.new_tab("https://b.test/");
        let home = s.model.spaces[0].space.name.clone();
        let named = |s: &State, query: &str| titles(s, query);
        assert!(named(&s, "switch to").contains(&format!("Switch to {home}")));
        assert!(named(&s, "workspace").contains(&format!("Move Tab to {home}")));
        assert!(matches!(&s.results("https://a.test/x")[0], Pick::Elsewhere { key, space, .. } if *key == there && *space == home));
        let row = s.results("https://a.test/x")[0].clone();
        s.run(row);
        assert_eq!((s.space(), s.model.active), (0, Some(there)));
        s.run(Pick::Action(Action { id: ActionId::MoveToSpace(1), title: String::new() }));
        assert!(s.model.tab(there).is_none());
    }
}
