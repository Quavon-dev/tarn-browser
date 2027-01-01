// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The menu bar: every command in the menu it belongs to, named, checked and greyed as things
//! stand, with the spaces, bookmarks, visits, closed tabs and profiles there are.

#[cfg(target_os = "macos")]
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::bookmarks::{RECENT, title_or_host};
use browser_core::palette::State as Known;
use browser_core::prefs::{self, ToolbarDesign};
use browser_core::space_card::{PROFILE_COLORS, color_rgb};
use browser_core::text::menu_title;
use browser_core::{quick_links, theme_library};
#[cfg(target_os = "macos")]
use rune::MenuLocation;
use rune::{MenuItem, Shortcut, Tx};
use shield::ShieldLevel;
use store::{Bookmark, Id, TabKind};

use crate::keys::{self, Command, Command as C, spec};
use crate::state::windows::Start;
use crate::state::{Layout, State};

type Item = MenuItem<State>;
/// A profile and a host.
pub type Site = ((bool, Id), String);

/// How often what the menu bar shows is compared with what there is.
const CHECK: Duration = Duration::from_millis(250);
/// Rune puts a new menu bar in place in a later turn, so its pictures are set until it surely is.
#[cfg(target_os = "macos")]
const SETTLE: Duration = Duration::from_millis(300);
/// How much of a turn reading icons may take.
#[cfg(target_os = "macos")]
const TURN: Duration = Duration::from_millis(4);

/// What Close Tab is called for a pinned tab.
pub const UNLOAD: &str = "Unload Tab";

enum Row {
    Line,
    Run(Command),
    /// Listed only while it can run.
    When(Command),
    /// Listed only with a shortcut of its own: the lists beside it, or the system's own entry, do the same.
    Bound(Command),
    /// Listed in another menu too, which shows its keys.
    Again(Command),
    Group(&'static str, &'static [Row]),
    List(Listed),
}

/// What is listed as there is.
#[derive(Clone, Copy)]
enum Listed {
    MoveTo,
    Spaces,
    Bookmarks,
    Folders,
    Visited,
    Closed,
    Extensions,
    Profiles,
}

use Row::{Again, Bound, Group, Line, List, Run, When};

const APP: &[Row] = &[
    Run(C::CheckForUpdates),
    When(C::RestartToUpdate),
    When(C::StopOutdated),
    Line,
    Run(C::Settings),
    Run(C::PrivacySettings),
    Run(C::AiSettings),
    Run(C::SyncSettings),
    Run(C::SyncNow),
    Line,
    Run(C::DefaultBrowser),
    Run(C::SetUp),
    Line,
];

const FILE: &[Row] = &[
    Run(C::NewTab),
    Run(C::NewWindow),
    #[cfg(target_os = "macos")]
    Run(C::NewChromiumWindow),
    Run(C::BurnerTab),
    Run(C::PrivateSpace),
    When(C::ClosePrivateSpace),
    Run(C::PrivateWindow),
    Run(C::BurnerWindow),
    Line,
    Run(C::EditAddress),
    Run(C::CommandBar),
    Run(C::OpenFile),
    Run(C::ReopenTab),
    Line,
    Run(C::NewGroup),
    Run(C::NewFolder),
    Run(C::LiveFolder),
    Run(C::NewSpace),
    Run(C::EditSpace),
    Run(C::SeparateSignIns),
    Run(C::ShareSpace),
    Run(C::ShareSpaces),
    Run(C::ImportSpace),
    Run(C::NewProfile),
    Run(C::EditProfile),
    Run(C::ManageProfiles),
    Line,
    Run(C::Print),
    Run(C::SavePdf),
    Run(C::Screenshot),
    Run(C::ClipToEasel),
    Run(C::ScreenshotArea),
    Run(C::ScreenshotElement),
    Run(C::ScreenshotFull),
    Line,
    Run(C::CloseWindow),
    Run(C::CloseTab),
    Run(C::CloseAll),
    #[cfg(not(target_os = "macos"))]
    Run(C::Quit),
];

const EDIT: &[Row] = &[
    Run(C::UndoClose),
    Run(C::InsertSnippet),
    #[cfg(target_os = "macos")]
    Run(C::FillPassword),
    Line,
    Run(C::Find),
    Run(C::FindNext),
    Run(C::FindPrevious),
    Run(C::FindInTabs),
];

const VIEW: &[Row] = &[
    Run(C::ToggleSidebar),
    Run(C::TabsOnTop),
    Run(C::GesturesBar),
    Run(C::SidebarToolbar),
    Run(C::SidebarChats),
    Run(C::SidebarBookmarks),
    Run(C::BookmarksBar),
    Run(C::SidebarCalendar),
    Run(C::FavoritesEverywhere),
    Run(C::ToggleQuickLinks),
    Run(C::CompactToolbar),
    Run(C::AutoHideSidebar),
    Run(C::HideToolbar),
    Run(C::LiquidGlass),
    Group(
        "Appearance",
        &[
            Run(C::Themes),
            Run(C::SpaceTheme),
            Run(C::AddTheme),
            Run(C::NextBackdrop),
            Run(C::NextEffect),
            Run(C::GlassStyle),
            Line,
            Run(C::HoverCards),
            Run(C::UnreadDots),
            Run(C::DimSleeping),
        ],
    ),
    Line,
    Run(C::Reload),
    Run(C::ReloadOrigin),
    Run(C::Stop),
    Line,
    Run(C::ZoomIn),
    Run(C::ZoomOut),
    Run(C::ZoomReset),
    Run(C::FullScreen),
    Line,
    Run(C::Reader),
    Run(C::TranslatePage),
    Run(C::ReadAloud),
    Run(C::PlayPause),
    Run(C::PictureInPicture),
    Run(C::AutoPictureInPicture),
    Line,
    Group(
        "Assistant",
        &[Run(C::Assistant), Run(C::AskPage), Run(C::AskVoice), Run(C::NewChat), Line, Run(C::GroupWithAssistant), Run(C::TidyTitles), When(C::StopAgent)],
    ),
    Group(
        "Developer",
        &[
            Run(C::DeveloperTools),
            Line,
            Run(C::Inspector),
            #[cfg(target_os = "macos")]
            Run(C::MoveInspector),
            Run(C::Measure),
            Run(C::DeviceSize),
            Run(C::LocalServers),
        ],
    ),
    Run(C::ViewSource),
    Line,
    Run(C::AllTabs),
    Run(C::SwipeGestures),
    Run(C::NextRegion),
    Run(C::PreviousRegion),
    Run(C::Shortcuts),
];

const TABS: &[Row] = &[
    Run(C::Back),
    Run(C::Forward),
    Line,
    Run(C::NextTab),
    Run(C::PreviousTab),
    Run(C::RecentTab),
    Run(C::RecentTabBack),
    When(C::ShowPlaying),
    Line,
    Run(C::ShowLibrary),
    Run(C::PinTab),
    Run(C::RenameTab),
    When(C::ResetTitle),
    When(C::ReturnPinned),
    When(C::SetPinned),
    When(C::KeepPeek),
    When(C::OpenInTarn),
    Line,
    Run(C::DuplicateTab),
    Run(C::CopyLink),
    Run(C::CopyClean),
    Run(C::CopyMarkdown),
    Run(C::CopyTitle),
    Run(C::Share),
    Run(C::QrCode),
    Line,
    Run(C::ToggleSplit),
    When(C::NextPane),
    When(C::PreviousPane),
    When(C::SwapPanes),
    When(C::RotateSplit),
    When(C::LeaveSplit),
    List(Listed::MoveTo),
    Bound(C::MoveToSpace),
    Run(C::TabToWindow),
    Run(C::AddToGroup),
    When(C::LiveSource),
    When(C::StopLive),
    Line,
    Run(C::MuteTab),
    Run(C::MuteSite),
    Run(C::SiteSettings),
    Run(C::EditSiteScript),
    Run(C::ZapElement),
    Group(
        "Protection on This Site",
        &[
            Run(C::PauseSite),
            Line,
            Run(C::SiteDefault),
            Run(C::SiteStandard),
            Run(C::SiteStrict),
            Run(C::SiteLockdown),
            Line,
            Run(C::DarkSite),
            Run(C::ClearSite),
        ],
    ),
    Line,
    Run(C::SleepOthers),
    Run(C::CloseOthers),
    Run(C::CloseBelow),
    Run(C::CloseDuplicates),
    Run(C::CleanUp),
    Line,
    List(Listed::Spaces),
    Run(C::NextSpace),
    Run(C::PreviousSpace),
    Run(C::HideSpace),
    Run(C::DeleteSpace),
];

const BOOKMARKS: &[Row] = &[
    Run(C::BookmarkPage),
    Run(C::BookmarkAll),
    Run(C::SaveForLater),
    Run(C::ReadingList),
    Run(C::AddQuickLink),
    Run(C::ShowBookmarks),
    When(C::ImportData),
    When(C::ImportBookmarks),
    When(C::ExportBookmarks),
    List(Listed::Bookmarks),
    List(Listed::Folders),
];

const HISTORY: &[Row] = &[
    List(Listed::Visited),
    List(Listed::Closed),
    Line,
    Run(C::ShowHistory),
    Bound(C::Recent),
    Run(C::BackHistory),
    Run(C::ForwardHistory),
    Run(C::ShowArchived),
    Run(C::ClearHistory),
    Line,
    Run(C::ShowNotes),
    Run(C::NewNote),
    Run(C::ShowEasels),
    Run(C::NewEasel),
    Run(C::RefreshClips),
    Run(C::ShowSnippets),
    Run(C::NewSnippet),
    Line,
    Run(C::ShowSnapshots),
    Run(C::SaveSnapshot),
    Run(C::ShowMemory),
];

const EXTENSIONS: &[Row] = &[Run(C::Extensions), Run(C::InstallExtension), When(C::CloseSidePanel), List(Listed::Extensions)];

const WINDOW: &[Row] = &[
    Bound(C::ZoomWindow),
    Line,
    #[cfg(target_os = "macos")]
    Bound(C::BringAllToFront),
    Line,
    List(Listed::Profiles),
    Group("Profile Data", &[Run(C::DeveloperProfile), Run(C::ExportProfile), Line, Run(C::DeleteProfileData), Run(C::DeleteProfile)]),
    Line,
    Run(C::ShowDownloads),
    When(C::ToastAction),
];

/// The app's own menu has no name here.
const MENUS: [(&str, &[Row]); 9] = [
    ("", APP),
    ("File", FILE),
    ("Edit", EDIT),
    ("View", VIEW),
    ("Tabs", TABS),
    ("Bookmarks", BOOKMARKS),
    ("History", HISTORY),
    ("Extensions", EXTENSIONS),
    ("Window", WINDOW),
];

/// The picture beside an entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Picture {
    Site(String),
    Folder,
    Dot(u32),
}

/// An entry's title, picture and check mark, in the order the menu shows them.
#[cfg(target_os = "macos")]
pub struct Mark {
    pub title: String,
    pub picture: Option<Picture>,
    pub checked: bool,
}

#[derive(Default)]
pub struct Shown {
    checked: Option<Instant>,
    signature: u64,
    #[cfg(target_os = "macos")]
    pictures: Option<Pictures>,
    /// The sites' icons the menu bar has shown, for the next one.
    pub icons: HashMap<Site, Arc<[u8]>>,
}

/// The marks of each menu, until Rune's new menu bar has them.
#[cfg(target_os = "macos")]
struct Pictures {
    since: Option<Instant>,
    set: Option<Instant>,
    unread: BTreeSet<Site>,
    marks: Vec<(String, Vec<Mark>)>,
}

pub struct Bar<'a> {
    s: &'a State,
    known: Known,
    pictures: HashMap<String, Picture>,
    /// The addresses the entries open, which no title shows.
    addresses: DefaultHasher,
}

/// An entry of a list: it runs in the window used last, or in a new one.
pub fn entry(title: &str, id: String, act: impl Fn(&mut State, &mut Tx) + Send + Sync + 'static) -> Item {
    let act: crate::Act = Arc::new(act);
    MenuItem::with_action(menu_title(title), move |s: &mut State, tx: &mut Tx| {
        if !s.any_open() {
            s.open_window(Start::New, tx);
        }
        crate::in_window(s, s.front.clone(), act.clone(), tx);
    })
    .id(id)
}

fn heading(title: &str, id: &str) -> Item {
    entry(title, id.to_owned(), |_, _| {}).enabled(false)
}

pub fn items(s: &State) -> Vec<Item> {
    Bar::of(s).items()
}

impl<'a> Bar<'a> {
    fn of(s: &'a State) -> Bar<'a> {
        Bar { s, known: s.palette_state(), pictures: HashMap::new(), addresses: DefaultHasher::new() }
    }

    fn items(&mut self) -> Vec<Item> {
        let mut all = Vec::new();
        for (menu, rows) in MENUS {
            let rows = self.rows(rows).into_iter();
            all.extend(rows.map(|item| if menu.is_empty() { item } else { item.menu(menu) }));
        }
        all.extend(keys::dock());
        all
    }

    fn rows(&mut self, rows: &[Row]) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        for row in rows {
            match row {
                Line => {
                    if out.last().is_some_and(|i| !i.is_separator()) {
                        out.push(MenuItem::separator());
                    }
                }
                Run(c) => out.push(self.command(*c)),
                When(c) => out.extend(self.s.runs(*c, &self.known).then(|| self.command(*c))),
                Bound(c) => out.extend(self.s.bindings.get(*c).map(|_| self.command(*c))),
                Again(c) => out.push(self.plain(*c).id(format!("again.{}", spec(*c).id))),
                Group(title, rows) => {
                    let inside = self.rows(rows);
                    out.push(MenuItem::submenu(*title, inside).id(format!("group-{title}")));
                }
                List(what) => out.extend(match what {
                    Listed::MoveTo => self.move_to(),
                    Listed::Spaces => self.spaces(),
                    Listed::Bookmarks => self.bookmarks(),
                    Listed::Folders => self.folders(),
                    Listed::Visited => self.visited(),
                    Listed::Closed => self.closed(),
                    Listed::Extensions => self.extensions(),
                    Listed::Profiles => self.profiles(),
                }),
            }
        }
        out
    }

    fn plain(&self, c: Command) -> Item {
        let (s, recording) = (self.s, self.s.recording.is_some());
        let item = MenuItem::with_action(name(s, c, &self.known), move |s: &mut State, tx: &mut Tx| crate::menu_command(s, c, tx));
        // ⌘W also closes Settings and a mini window, where no tab counts.
        let runs = s.runs(c, &self.known) || c == C::CloseTab && s.focused != s.front;
        let item = item.enabled(recording || runs);
        match checked(s, c) {
            Some(on) => item.checked(on),
            None => item,
        }
    }

    /// While a shortcut is being recorded every entry lets the window hear its keys first, since
    /// AppKit otherwise hands a ⌘ chord to the menu before any view.
    fn command(&self, c: Command) -> Item {
        let item = self.plain(c).id(spec(c).id);
        let item = if self.s.recording.is_some() { item.keys_first() } else { item };
        match self.s.bindings.get(c).and_then(|k| k.parse::<Shortcut>().ok()) {
            Some(k) => item.key_equivalent(k),
            None => item,
        }
    }

    fn pictured(&mut self, item: Item, picture: Picture) -> Item {
        self.pictures.insert(item.item_id().to_owned(), picture);
        item
    }

    fn page(&mut self, id: String, title: &str, url: &str) -> Item {
        url.hash(&mut self.addresses);
        let to = url.to_owned();
        let item = entry(title, id, move |s, _| s.new_tab(&to));
        self.pictured(item, Picture::Site(crate::state::host_of(url)))
    }

    fn move_to(&mut self) -> Vec<Item> {
        let s = self.s;
        let Some(key) = s.model.active else { return Vec::new() };
        let targets = s.model.move_targets(&s.core, key).into_iter().take(RECENT);
        let to = |ix: usize| {
            entry(&s.model.spaces[ix].space.name, format!("move-to-{ix}"), move |s, _| {
                if let Some(key) = s.model.active {
                    s.move_to_space(key, ix);
                }
            })
        };
        let targets: Vec<Item> = targets.map(to).collect();
        if targets.is_empty() { Vec::new() } else { vec![MenuItem::submenu("Move to Space", targets).id("move-to-space")] }
    }

    fn spaces(&mut self) -> Vec<Item> {
        let spaces = self.s.model.spaces.iter().enumerate();
        let spaces = spaces.map(|(ix, sp)| {
            let item = entry(&sp.space.name, format!("space-{ix}"), move |s, _| s.switch_space(ix)).checked(ix == self.s.model.space_ix);
            let item = if self.s.recording.is_some() { item.keys_first() } else { item };
            let held = if cfg!(target_os = "macos") { "ctrl" } else { "alt" };
            match format!("{held}+{}", ix + 1).parse::<Shortcut>() {
                Ok(keys) if ix < 9 => item.key_equivalent(keys),
                _ => item,
            }
        });
        vec![MenuItem::submenu("Spaces", spaces.collect::<Vec<_>>()).id("spaces")]
    }

    fn mark(&mut self, b: &Bookmark, id: String) -> Item {
        let url = b.url.as_deref().unwrap_or_default();
        self.page(id, &title_or_host(&b.title, url), url)
    }

    fn bookmarks(&mut self) -> Vec<Item> {
        let marks = self.s.bookmarks();
        let recent = browser_core::bookmarks::recent(&marks, RECENT);
        if recent.is_empty() {
            return Vec::new();
        }
        let mut out = vec![MenuItem::separator(), heading("Recent Bookmarks", "recent-bookmarks")];
        out.extend(recent.into_iter().map(|b| self.mark(b, format!("recent-mark-{}", b.id))));
        out
    }

    fn folders(&mut self) -> Vec<Item> {
        let marks = self.s.bookmarks();
        let folders = self.inside(&marks, None, |b| b.url.is_none());
        if folders.is_empty() { folders } else { std::iter::once(MenuItem::separator()).chain(folders).collect() }
    }

    fn inside(&mut self, marks: &[Bookmark], parent: Option<Id>, listed: fn(&Bookmark) -> bool) -> Vec<Item> {
        let rows: Vec<&Bookmark> = marks.iter().filter(|b| b.parent_id == parent && listed(b)).take(RECENT).collect();
        let mut out = Vec::new();
        for b in rows {
            let id = format!("mark-{}", b.id);
            out.push(if b.url.is_some() {
                self.mark(b, id)
            } else {
                let mut inside = self.inside(marks, Some(b.id), |_| true);
                if inside.is_empty() {
                    inside.push(heading("Empty", &format!("empty-{}", b.id)));
                }
                let folder = MenuItem::submenu(menu_title(&b.title), inside).id(id);
                self.pictured(folder, Picture::Folder)
            });
        }
        out
    }

    fn visited(&mut self) -> Vec<Item> {
        let pages = self.s.recent_pages();
        if pages.is_empty() {
            return Vec::new();
        }
        let mut out = vec![heading("Recently Visited", "recently-visited")];
        out.extend(pages.iter().enumerate().map(|(i, (title, url))| self.page(format!("recent-{i}"), title, url)));
        out.push(MenuItem::separator());
        out
    }

    fn closed(&mut self) -> Vec<Item> {
        let Some((private, profile)) = self.s.model.profile() else { return Vec::new() };
        let mut out = vec![heading("Recently Closed", "recently-closed")];
        out.extend(self.rows(&[Again(C::ReopenTab)]));
        for (serial, title, url) in self.s.model.closed_tabs.recent(private, profile).into_iter().take(RECENT) {
            let item = entry(&title, format!("closed-{serial}"), move |s, _| s.reopen(Some(serial)));
            out.push(self.pictured(item, Picture::Site(crate::state::host_of(&url))));
        }
        out
    }

    fn extensions(&mut self) -> Vec<Item> {
        let mut commands = crate::extensions::menu_bar(self.s);
        if !commands.is_empty() {
            commands.insert(0, MenuItem::separator());
        }
        commands
    }

    fn profiles(&mut self) -> Vec<Item> {
        let s = self.s;
        let current = s.model.profile().filter(|(private, _)| !private).map(|(_, id)| id);
        let profiles = s.core.disk.profiles().unwrap_or_default();
        let dot = |color: &str| Picture::Dot(color_rgb(color, &PROFILE_COLORS).unwrap_or(PROFILE_COLORS[0].1));
        let mut inside: Vec<Item> = Vec::new();
        for p in profiles.iter().take(RECENT) {
            let id = p.id;
            let item = entry(&p.name, format!("profile-{id}"), move |s, _| {
                if let Some(ix) = s.model.spaces.iter().position(|sp| !sp.private && sp.space.profile_id == id) {
                    s.switch_space(ix);
                }
            });
            inside.push(self.pictured(item.checked(Some(id) == current), dot(&p.color)));
        }
        inside.push(MenuItem::separator());
        inside.extend(self.rows(&[Again(C::NewProfile), Again(C::EditProfile), Again(C::ManageProfiles)]));
        let shown = profiles.iter().find(|p| Some(p.id) == current);
        let menu = MenuItem::submenu(shown.map_or_else(|| "Profiles".to_owned(), |p| menu_title(&p.name)), inside).id("profiles");
        vec![match shown {
            Some(p) => self.pictured(menu, dot(&p.color)),
            None => menu,
        }]
    }

    /// What the menus show and do, in one number.
    fn signature(&self, items: &[Item]) -> u64 {
        fn feed(item: &Item, bar: &Bar, hash: &mut DefaultHasher) {
            (item.item_id(), item.title(), item.is_enabled(), item.checked_state(), item.is_keys_first()).hash(hash);
            item.key_equivalent_shortcut().map(Shortcut::to_string).hash(hash);
            if let Some(picture) = bar.pictures.get(item.item_id()) {
                let known = matches!(picture, Picture::Site(host) if bar.s.model.profile().is_some_and(|p| bar.s.icon_host(p, host).is_some()));
                (picture, known).hash(hash);
            }
            let inside = item.children().unwrap_or_default();
            inside.len().hash(hash);
            inside.iter().for_each(|i| feed(i, bar, hash));
        }
        let mut hash = self.addresses.clone();
        self.s.model.profile().hash(&mut hash);
        items.iter().for_each(|i| feed(i, self, &mut hash));
        hash.finish()
    }

    #[cfg(target_os = "macos")]
    fn marks(&self, items: &[Item]) -> Vec<(String, Vec<Mark>)> {
        fn list(item: &Item, bar: &Bar, out: &mut Vec<Mark>) {
            if !item.is_separator() {
                out.push(Mark { title: item.title().to_owned(), picture: bar.pictures.get(item.item_id()).cloned(), checked: item.is_checked() });
            }
            item.children().unwrap_or_default().iter().for_each(|i| list(i, bar, out));
        }
        let named = MENUS.iter().filter(|(menu, _)| !menu.is_empty()).map(|(menu, _)| {
            let mut out = Vec::new();
            let inside = items.iter().filter(|i| matches!(i.location(), MenuLocation::Named(at) if at.as_str() == *menu));
            inside.for_each(|i| list(i, self, &mut out));
            ((*menu).to_owned(), out)
        });
        named.filter(|(_, marks)| marks.iter().any(|m| m.picture.is_some())).collect()
    }
}

/// The command's name while things stand as they do.
fn name(s: &State, c: Command, known: &Known) -> String {
    let pick = |on: bool, yes: &'static str, no: &'static str| if on { yes } else { no };
    let key = s.model.active;
    let tab = key.and_then(|k| s.model.tab(k));
    match c {
        C::ReturnPinned => {
            let to = key.zip(tab).and_then(|(k, t)| s.model.return_url(k, &t.url)).and_then(|u| u.host_str().map(str::to_owned));
            return to.map_or_else(|| spec(c).title.to_owned(), |host| menu_title(&format!("Return to {host}")));
        }
        C::ToastAction => return known.toast.as_deref().map_or_else(|| spec(c).title.to_owned(), menu_title),
        _ => {}
    }
    let title = match c {
        C::PinTab => pick(known.pinned, "Unpin Tab", "Pin Tab"),
        C::MuteSite => pick(known.muted == Some(true), "Unmute Site", "Mute Site"),
        C::MuteTab => pick(key.and_then(|k| s.pages.get(&k)).is_some_and(|p| p.is_muted()), "Unmute Tab", "Mute Tab"),
        C::CloseTab => pick(tab.is_some_and(|t| t.kind != TabKind::Ephemeral), UNLOAD, "Close Tab"),
        C::ToggleSplit => pick(known.split, "Close Split View", "Open in Split View"),
        C::Reader => pick(s.reading(), "Hide Reader", "Show Reader"),
        C::ViewSource => pick(s.shows_source(), "Hide Page Source", "View Page Source"),
        C::ToggleSidebar => pick(s.docked(), "Hide Sidebar", "Show Sidebar"),
        C::FullScreen => pick(s.full_screen, "Exit Full Screen", "Enter Full Screen"),
        C::Assistant => pick(s.assistant.open, "Close Assistant", "Open Assistant"),
        C::HideSpace => pick(s.model.current_space().is_some_and(|sp| sp.space.hidden), "Show Space in Sidebar", "Hide Space"),
        C::SeparateSignIns => pick(known.separate, "Share This Space's Sign-Ins with Its Profile", spec(c).title),
        C::ToggleQuickLinks => "Quick Links on Start Page",
        C::HoverCards => "Tab Cards on Hover",
        C::UnreadDots => "Unread Dots",
        C::DimSleeping => "Dim Sleeping Tabs",
        C::SwipeGestures => "Swipe Gestures",
        C::AutoPictureInPicture => "Picture in Picture When Leaving a Tab",
        C::DeveloperTools => "Developer Tools",
        C::LiquidGlass => "Liquid Glass",
        C::GlassStyle => "Clear Glass",
        C::PauseSite => "Block on This Site",
        C::SiteDefault => "Profile's Level",
        C::SiteStandard => "Standard",
        C::SiteStrict => "Strict",
        C::SiteLockdown => "Lockdown",
        C::ZoomWindow => "Zoom",
        _ => spec(c).title,
    };
    title.to_owned()
}

/// Whether what a command switches is on; `None` for one that is no switch.
fn checked(s: &State, c: Command) -> Option<bool> {
    let disk = &s.core.disk;
    let level = |level: Option<ShieldLevel>| {
        s.current_site().is_some_and(|(key, profile, host)| {
            s.core.store(key.private).site_override(profile, host.trim_end_matches('.')).is_ok_and(|chosen| chosen == level)
        })
    };
    Some(match c {
        C::TabsOnTop => s.layout == Layout::TopTabs,
        C::GesturesBar => s.layout == Layout::Gestures,
        C::SidebarToolbar => ToolbarDesign::of(disk) == ToolbarDesign::Sidebar,
        C::CompactToolbar => ToolbarDesign::of(disk) == ToolbarDesign::Compact,
        C::SidebarChats => prefs::SIDEBAR_CHATS.on(disk),
        C::SidebarBookmarks => prefs::SIDEBAR_BOOKMARKS.on(disk),
        C::BookmarksBar => prefs::BOOKMARKS_BAR.on(disk),
        C::SidebarCalendar => s.calendar_on(),
        C::FavoritesEverywhere => prefs::FAVORITES_EVERYWHERE.on(disk),
        C::ToggleQuickLinks => quick_links::SHOW.on(disk),
        C::AutoHideSidebar => prefs::AUTO_HIDE_SIDEBAR.on(disk),
        C::HideToolbar => prefs::HIDE_TOOLBAR.on(disk),
        C::LiquidGlass => theme_library::glass_on(disk),
        C::GlassStyle => theme_library::LIQUID_CLEAR.on(disk),
        C::HoverCards => s.bar.hover_cards,
        C::UnreadDots => s.bar.unread_dots,
        C::DimSleeping => s.bar.dim_sleeping,
        C::SwipeGestures => prefs::GESTURES.on(disk),
        C::AutoPictureInPicture => prefs::AUTO_PICTURE_IN_PICTURE.on(disk),
        C::DeveloperTools => crate::dev::DEVELOPER.on(disk),
        C::PauseSite => s.current_site().is_some_and(|(.., host)| !s.site_paused(host.trim_end_matches('.'))),
        C::DarkSite => s.current_site().is_some_and(|(key, profile, host)| s.core.store(key.private).site_is_dark(profile, &host).unwrap_or(false)),
        C::SiteDefault => level(None),
        C::SiteStandard => level(Some(ShieldLevel::Standard)),
        C::SiteStrict => level(Some(ShieldLevel::Strict)),
        C::SiteLockdown => level(Some(ShieldLevel::Lockdown)),
        _ => return None,
    })
}

/// Puts the menu bar in step with the window used last, when something it shows has changed.
pub fn refresh(s: &mut State) {
    s.menubar.checked = Some(Instant::now());
    let Some(handle) = crate::MENU.get() else { return };
    let mut bar = Bar::of(s);
    let items = bar.items();
    let signature = bar.signature(&items);
    if signature == s.menubar.signature {
        return;
    }
    #[cfg(target_os = "macos")]
    let pictures = bar.marks(&items);
    s.menubar.signature = signature;
    #[cfg(target_os = "macos")]
    show_pictures(s, pictures);
    handle.set_menu(items).ok();
}

#[cfg(target_os = "macos")]
fn show_pictures(s: &mut State, marks: Vec<(String, Vec<Mark>)>) {
    let profile = s.model.profile();
    let sites = marks.iter().flat_map(|(_, marks)| marks).filter_map(|m| match &m.picture {
        Some(Picture::Site(host)) => Some((profile?, s.icon_host(profile?, host)?.to_owned())),
        _ => None,
    });
    let unread = sites.filter(|site| !s.menubar.icons.contains_key(site)).collect();
    s.menubar.pictures = Some(Pictures { since: None, set: None, marks, unread });
}

/// Reads the icons the menu bar lacks, a little in each turn, and gives them to its entries.
#[cfg(target_os = "macos")]
fn poll_pictures(s: &mut State, tx: &mut Tx) {
    let Some(mut shown) = s.menubar.pictures.take() else { return };
    let turn = Instant::now();
    while turn.elapsed() < TURN
        && let Some(site) = shown.unread.pop_first()
    {
        if let Ok(Some(png)) = s.core.store(site.0.0).favicon(site.0.1, &site.1) {
            s.menubar.icons.insert(site, png.into());
        }
    }
    if !shown.unread.is_empty() {
        tx.wake_after(TURN * 4);
    } else if shown.set.is_none_or(|at| at.elapsed() >= SETTLE / 3) {
        crate::native::picture_menus(&shown.marks, |host| {
            let profile = s.model.profile()?;
            s.menubar.icons.get(&(profile, s.icon_host(profile, host)?.to_owned())).cloned()
        });
        shown.set = Some(turn);
        shown.since.get_or_insert(turn);
        tx.wake_after(SETTLE / 3);
    }
    s.menubar.pictures = shown.since.is_none_or(|at| at.elapsed() < SETTLE).then_some(shown);
}

/// Each frame of the window used last: the menu bar follows within `CHECK`.
pub fn poll(s: &mut State, tx: &mut Tx) {
    if s.at != s.front {
        return;
    }
    match s.menubar.checked.and_then(|at| CHECK.checked_sub(at.elapsed())) {
        Some(rest) => tx.wake_after_key(crate::Wake::MenuBar.key(), rest),
        None => {
            refresh(s);
            #[cfg(target_os = "macos")]
            if s.menubar.pictures.is_some() {
                return tx.wake_after(TURN * 4);
            }
        }
    }
    #[cfg(target_os = "macos")]
    poll_pictures(s, tx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn find<'a>(items: &'a [Item], id: &str) -> Option<&'a Item> {
        items.iter().find_map(|i| if i.item_id() == id { Some(i) } else { find(i.children()?, id) })
    }

    #[test]
    fn every_command_sits_in_one_menu() {
        fn list(rows: &[Row], out: &mut Vec<Command>) {
            for row in rows {
                match row {
                    Run(c) | When(c) | Bound(c) => out.push(*c),
                    Group(_, rows) => list(rows, out),
                    Line | Again(_) | List(_) => {}
                }
            }
        }
        let mut listed = Vec::new();
        MENUS.iter().for_each(|(_, rows)| list(rows, &mut listed));
        for s in keys::specs() {
            assert_eq!(listed.iter().filter(|c| **c == s.command).count(), 1, "{}", s.title);
        }
        assert_eq!(listed.len(), keys::specs().count());
    }

    #[test]
    fn entries_are_greyed_named_and_checked_as_things_stand() {
        let mut s = fresh();
        let of = |s: &State, id: &str| find(&items(s), id).map(|i| (i.title().to_owned(), i.is_enabled(), i.checked_state()));
        for id in ["tarn.reload", "tarn.back", "tarn.pin-tab", "tarn.reopen-tab", "tarn.close-tab", "tarn.copy-link", "tarn.stop"] {
            assert!(of(&s, id).is_some_and(|(_, on, _)| !on), "{id}");
        }
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        assert_eq!(of(&s, "tarn.close-tab"), Some(("Close Tab".into(), true, None)));
        assert!(of(&s, "tarn.return-pinned").is_none() && of(&s, "tarn.next-pane").is_none());
        s.toggle_pin(key);
        assert_eq!(of(&s, "tarn.pin-tab"), Some(("Unpin Tab".into(), true, None)));
        assert_eq!(of(&s, "tarn.close-tab").unwrap().0, UNLOAD);
        for first in keys::before_page() {
            let title = of(&s, first.id).unwrap().0;
            assert!(title == UNLOAD || title == first.title, "a page could keep the keys of {title}");
        }
        assert_eq!(of(&s, "tarn.tabs-on-top"), Some(("Tabs on Top".into(), true, Some(false))));
        s.toggle_layout(Layout::TopTabs);
        assert_eq!(of(&s, "tarn.tabs-on-top").unwrap().2, Some(true));
        assert_eq!(of(&s, "tarn.toggle-sidebar").unwrap().0, "Show Sidebar");
        assert!(of(&s, "tarn.zoom-window").is_none() && of(&s, "tarn.bring-all-to-front").is_none(), "macOS lists both itself");
        s.bind(C::ZoomWindow, "mod+alt+z");
        assert!(of(&s, "tarn.zoom-window").is_some(), "with a key of its own");
        s.recording = Some(C::Back);
        let bar = items(&s);
        assert!(find(&bar, "tarn.back").is_some_and(|i| i.is_enabled() && i.is_keys_first()), "its keys can be recorded");
    }

    #[test]
    fn spaces_bookmarks_and_closed_tabs_are_listed_with_their_pictures() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.toggle_bookmark(key);
        let (private, profile) = s.model.profile().unwrap();
        let folder = s.core.store(private).add_bookmark(profile, None, None, "Reading", 0).unwrap().id;
        s.close_tab(key);
        let mut bar = Bar::of(&s);
        let items = bar.items();
        let ids = ["spaces", "recent-bookmarks", "recently-closed", "again.tarn.reopen-tab", "profiles"];
        assert!(ids.iter().all(|id| find(&items, id).is_some()));
        let first = find(&items, "space-0").unwrap().key_equivalent_shortcut();
        assert_eq!(first, (if cfg!(target_os = "macos") { "ctrl+1" } else { "alt+1" }).parse().ok().as_ref());
        let folder = find(&items, &format!("mark-{folder}")).unwrap();
        assert_eq!((folder.title(), folder.children().unwrap()[0].title()), ("Reading", "Empty"));
        assert!(bar.pictures.values().any(|p| *p == Picture::Folder));
        assert!(bar.pictures.values().any(|p| *p == Picture::Site("a.test".into())));
        assert!(matches!(bar.pictures.get("profiles"), Some(Picture::Dot(_))));
        #[cfg(target_os = "macos")]
        {
            let marks = bar.marks(&items);
            let of = |menu: &str| marks.iter().find(|(m, _)| m == menu).map(|(_, marks)| marks).unwrap();
            assert!(of("Bookmarks").iter().any(|m| m.picture == Some(Picture::Folder)));
            assert!(of("History").iter().any(|m| m.picture == Some(Picture::Site("a.test".into()))));
            assert!(of("Window").iter().any(|m| matches!(m.picture, Some(Picture::Dot(_))) && m.checked));
        }
        let before = bar.signature(&items);
        s.new_tab("https://b.test/");
        let mut bar = Bar::of(&s);
        let items = bar.items();
        assert_ne!(bar.signature(&items), before);
        assert_eq!(bar.signature(&items), Bar::of(&s).signature_now(), "nothing new, nothing to replace");
    }

    #[test]
    fn an_entry_that_opens_another_page_of_the_same_name_is_new() {
        let mut s = fresh();
        let (private, profile) = s.model.profile().unwrap();
        let mut visit = |url, at| {
            s.core.store(private).add_history(profile, url, "Shop", at, false).unwrap();
            s.refresh_library();
            Bar::of(&s).signature_now()
        };
        visit("https://shop.test/one", 1);
        let before = visit("https://shop.test/two", 2);
        assert_ne!(visit("https://shop.test/one", 3), before);
    }

    impl Bar<'_> {
        fn signature_now(mut self) -> u64 {
            let items = self.items();
            self.signature(&items)
        }
    }
}
