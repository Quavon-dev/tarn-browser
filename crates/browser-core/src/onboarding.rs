// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! First-run setup: the steps each client shows, the presets for the browser someone comes from,
//! and writing each choice through the setting that already holds it. Nothing here makes a
//! request: pinned apps are sleeping tiles until opened, and import reads local files only.

pub mod glide;
pub mod import_step;
pub mod lake;
pub mod opening;
pub mod privacy;
pub mod tour;

use shield::ShieldLevel;
use store::{Id, Store, TabKind};

use crate::command::{ENGINES, engine_key};
use crate::layout::TabPlacement;
use crate::shortcuts::{CtrlTab, Keystrokes, ctrl_tab, set_ctrl_tab};
use crate::theme_library::{self, Tint};
pub use tour::{Look, Scene};

pub const SETTING: &str = "onboarding";
const PENDING: &str = "pending";

/// Set on a fresh install and by "Set Up Tarn Again"; cleared when setup ends.
pub fn needed(store: &Store) -> bool {
    store.setting(SETTING).ok().flatten().as_deref() == Some(PENDING)
}

const INTRO: &str = "onboarding_intro";
const INTRO_DUE: &str = "due";

/// The settings that mark a new install: setup is pending, the first-launch intro still to play
/// and the theme follows the system's appearance.
pub const FRESH: [(&str, &str); 3] = [(SETTING, PENDING), (INTRO, INTRO_DUE), (crate::theme::MATCH_SYSTEM_SETTING, "on")];

/// Whether a new install's intro is still to play, without using it up.
pub fn intro_due(store: &Store) -> bool {
    store.setting(INTRO).ok().flatten().as_deref() == Some(INTRO_DUE)
}

/// Whether the first-launch intro is still to play; true once, and only for a new install.
pub fn take_intro(store: &Store) -> bool {
    store.setting(INTRO).ok().flatten().as_deref() == Some(INTRO_DUE) && store.set_setting(INTRO, "shown").is_ok()
}

pub fn begin(store: &Store) -> Result<(), String> {
    store.set_setting(SETTING, PENDING).map_err(|e| e.to_string())
}

pub fn finish(store: &Store) -> Result<(), String> {
    store.set_setting(SETTING, "done").map_err(|e| e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Desktop,
    Tablet,
    Phone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Source,
    Import,
    Tabs,
    Address,
    NewTab,
    CtrlTab,
    Archive,
    Habits,
    Colour,
    Design,
    Frame,
    Search,
    Shield,
    Privacy,
    Apps,
    Ready,
}

impl Step {
    pub fn title(self) -> &'static str {
        match self {
            Step::Source => "Where are you coming from?",
            Step::Import => "Bring your things over",
            Step::Tabs => "Where do your tabs go?",
            Step::Address => "Where should the address field sit?",
            Step::NewTab => "What does a new tab show?",
            Step::Archive => "Tabs you stop using",
            Step::Habits => "Small things, your way",
            Step::Colour => "Pick a colour",
            Step::Design => "Glass or Solid?",
            Step::CtrlTab => {
                if cfg!(any(target_os = "macos", target_os = "ios")) {
                    "What does ⌃Tab do?"
                } else {
                    "What does Ctrl+Tab do?"
                }
            }
            Step::Frame => "How much frame?",
            Step::Search => "Search with",
            Step::Shield => "How strict?",
            Step::Privacy => "What may Tarn do?",
            Step::Apps => "Keep your favorite apps handy",
            Step::Ready => "You're all set",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Step::Source => "Tarn sets itself up the way you're used to.",
            Step::Import => "Bookmarks, history and sign-ins, read from this device only.",
            Step::Tabs => "Your window changes as you pick.",
            Step::Address => "It holds the address, the padlock and the Shield button.",
            Step::NewTab => "What you see the moment you open one.",
            Step::Archive => "Tarn can tuck them into Archived Tabs, so the sidebar stays short. Nothing is deleted.",
            Step::Habits => "Each of these is a switch in Settings too.",
            Step::Colour => "It tints Tarn around the page.",
            Step::Design => "Change it any time in Settings › Appearance.",
            Step::CtrlTab => "How you switch tabs from the keyboard.",
            Step::Frame => "The room between the page and the window. Change it any time in Settings › Appearance.",
            Step::Search => "What the address field searches with. Tarn sends nothing until you search.",
            Step::Shield => "How much Tarn blocks. Each site can still have its own level.",
            Step::Privacy => "Each switch starts as Tarn comes and stays a switch in Settings.",
            Step::Apps => "Pin the apps you use most. They stay asleep until you open them.",
            Step::Ready => "Tarn is set up the way you picked. Change any of it in Settings.",
        }
    }
}

/// The steps of "Set up every detail": everything the tour did not already ask. Address shows
/// only with tabs in the sidebar, which is where it can move.
pub fn steps(client: Client, side_tabs: bool) -> Vec<Step> {
    use Step::*;
    [Address, NewTab, CtrlTab, Archive, Habits, Colour, Design, Frame, Search, Privacy, Apps, Ready]
        .into_iter()
        .filter(|step| applies(*step, client, side_tabs))
        .collect()
}

fn applies(step: Step, client: Client, side_tabs: bool) -> bool {
    match step {
        Step::Import | Step::Tabs | Step::Frame => client != Client::Phone,
        Step::CtrlTab | Step::Archive => client == Client::Desktop,
        Step::Address => client == Client::Desktop && side_tabs,
        Step::Habits => habits(client).next().is_some(),
        _ => true,
    }
}

/// How setup marks a choice that turns on by itself, on Habits and "What may Tarn do?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnOff {
    /// A square check box on the left of the row; the chosen row takes the accent's wash.
    CheckBox,
    /// A switch on the right of the row, which alone shows the state.
    Switch,
}

/// The one place every client takes it from.
pub const ON_OFF: OnOff = OnOff::Switch;

pub struct Habit {
    pub switch: crate::prefs::Switch,
    pub title: &'static str,
    pub note: &'static str,
    pub clients: &'static [Client],
}

const DESKTOP: &[Client] = &[Client::Desktop];
/// The clients with a tab sidebar.
const SIDEBAR: &[Client] = &[Client::Desktop, Client::Tablet];

pub const HABITS: [Habit; 5] = [
    Habit {
        switch: crate::prefs::CLOSE_SELECTS_PREVIOUS,
        title: "Closing a tab goes back to the last one",
        note: "Instead of the tab next to it",
        clients: DESKTOP,
    },
    Habit { switch: crate::prefs::HOVER_CARDS, title: "Show a card over a tab you point at", note: "Its title and address", clients: DESKTOP },
    Habit { switch: crate::prefs::DIM_SLEEPING, title: "Fade tabs that are asleep", note: "See at a glance what is loaded", clients: SIDEBAR },
    Habit { switch: crate::prefs::UNREAD_DOTS, title: "Mark tabs with something new", note: "A dot when a tab in the background changes", clients: SIDEBAR },
    Habit { switch: crate::prefs::COMPACT, title: "Tighter rows", note: crate::prefs::COMPACT_NOTE, clients: SIDEBAR },
];

/// The habits `client` offers, by their place in `HABITS`.
pub fn habits(client: Client) -> impl Iterator<Item = (usize, &'static Habit)> {
    HABITS.iter().enumerate().filter(move |(_, h)| h.clients.contains(&client))
}

/// What a new tab shows, keyed by `Choices::start_page`: its title and note.
pub const NEW_TAB: [(bool, &str, &str); 2] = [
    (false, "Straight to typing", "The command bar opens, ready for a search or an address"),
    (true, "The start page", "Your pinned apps and recent pages first"),
];

pub fn new_tab_label(start_page: bool) -> &'static str {
    NEW_TAB[usize::from(start_page)].1
}

/// The labels of `closed::ARCHIVE_AFTER`, as setup offers them.
pub fn archive_label(ix: usize) -> &'static str {
    match ix {
        0 => "Keep them",
        _ => crate::closed::ARCHIVE_AFTER.get(ix).map_or("Keep them", |a| a.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Arc,
    Dia,
    Chrome,
    Safari,
    Firefox,
    Zen,
    BraveOrEdge,
    Fresh,
}

impl Source {
    pub const ALL: [Source; 8] = [Source::Arc, Source::Dia, Source::Chrome, Source::Safari, Source::Firefox, Source::Zen, Source::BraveOrEdge, Source::Fresh];

    pub fn label(self) -> &'static str {
        match self {
            Source::Arc => "Arc",
            Source::Dia => "Dia",
            Source::Chrome => "Chrome",
            Source::Safari => "Safari",
            Source::Firefox => "Firefox",
            Source::Zen => "Zen",
            Source::BraveOrEdge => "Brave or Edge",
            Source::Fresh => "Starting fresh",
        }
    }

    /// Whether the browser exists for this system, so moving from it is offered here.
    pub fn here(self) -> bool {
        match self {
            Source::Safari => cfg!(any(target_os = "macos", target_os = "ios")),
            Source::Dia => cfg!(target_os = "macos"),
            Source::Arc => !cfg!(target_os = "linux"),
            Source::Zen => !cfg!(any(target_os = "ios", target_os = "android")),
            _ => true,
        }
    }

    /// The letter and `0xRRGGBB` colour of its tile where the system has no icon for the browser.
    pub fn monogram(self) -> (char, u32) {
        match self {
            Source::Arc => ('A', 0xe0475f),
            Source::Dia => ('D', 0xe8b33a),
            Source::Chrome => ('C', 0x2f8f4e),
            Source::Safari => ('S', 0x1f7ae0),
            Source::Firefox => ('F', 0xe8681e),
            Source::Zen => ('Z', 0xe85d4a),
            Source::BraveOrEdge => ('B', 0xd8492b),
            Source::Fresh => ('✦', 0x8c8c8c),
        }
    }

    /// Its brand glyph in `crates/ui/brands`, where one is free to ship.
    pub fn brand(self) -> Option<&'static str> {
        match self {
            Source::Arc => Some("arc"),
            Source::Chrome => Some("googlechrome"),
            Source::Safari => Some("safari"),
            Source::Firefox => Some("firefoxbrowser"),
            Source::Zen => Some("zenbrowser"),
            Source::BraveOrEdge => Some("brave"),
            Source::Dia | Source::Fresh => None,
        }
    }

    /// macOS bundle identifiers of its apps, whose installed icon the tile shows.
    pub fn mac_bundles(self) -> &'static [&'static str] {
        match self {
            Source::Arc => &["company.thebrowser.Browser"],
            Source::Dia => &["company.thebrowser.dia"],
            Source::Chrome => &["com.google.Chrome"],
            Source::Safari => &["com.apple.Safari"],
            Source::Firefox => &["org.mozilla.firefox"],
            Source::Zen => &["app.zen-browser.zen"],
            Source::BraveOrEdge => &["com.brave.Browser", "com.microsoft.edgemac"],
            Source::Fresh => &[],
        }
    }

    /// Freedesktop icon names of its apps, looked up in the installed icon theme.
    pub fn desktop_icons(self) -> &'static [&'static str] {
        match self {
            Source::Chrome => &["google-chrome", "chromium", "chromium-browser"],
            Source::Firefox => &["firefox", "org.mozilla.firefox"],
            Source::Zen => &["zen-browser", "app.zen_browser.zen"],
            Source::BraveOrEdge => &["brave-browser", "com.brave.Browser", "microsoft-edge"],
            _ => &[],
        }
    }

    pub fn browsers(self) -> &'static [import::Browser] {
        use import::Browser;
        match self {
            Source::Arc => &[Browser::Arc],
            Source::Dia => &[Browser::Dia],
            Source::Chrome => &[Browser::Chrome, Browser::Chromium],
            Source::Firefox => &[Browser::Firefox],
            Source::BraveOrEdge => &[Browser::Brave, Browser::Edge],
            Source::Safari | Source::Zen | Source::Fresh => &[],
        }
    }

    pub fn preset(self) -> Preset {
        self.preset_for(theme_library::system_glass())
    }

    fn preset_for(self, system_glass: bool) -> Preset {
        let (tabs, ctrl_tab, glass, margin) = match self {
            Source::Arc | Source::Zen | Source::Fresh => (TabPlacement::Side, CtrlTab::Recent, false, crate::frame::DEFAULT),
            Source::Dia => (TabPlacement::Top, CtrlTab::Step, false, crate::frame::THIN),
            Source::Safari => (TabPlacement::Top, CtrlTab::Step, true, 0),
            Source::Chrome | Source::Firefox | Source::BraveOrEdge => (TabPlacement::Top, CtrlTab::Step, false, 0),
        };
        let archive = usize::from(self == Source::Arc);
        Preset { tabs, ctrl_tab, glass: glass || system_glass, margin, address_in_sidebar: tabs == TabPlacement::Side, archive }
    }

    pub fn style(self) -> String {
        match self {
            Source::Fresh => "Starts out Tarn-style".to_owned(),
            other => format!("Starts out {}-style", other.label()),
        }
    }

    /// The browser the user comes from; none when nothing is picked or they start fresh.
    pub fn browser(source: Option<Source>) -> Option<Source> {
        source.filter(|s| *s != Source::Fresh)
    }

    /// The setup card's heading for the picked source.
    pub fn heading(source: Option<Source>) -> String {
        Self::browser(source).map_or_else(|| "Welcome to Tarn".to_owned(), |browser| format!("From {} to Tarn", browser.label()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub tabs: TabPlacement,
    pub ctrl_tab: CtrlTab,
    pub glass: bool,
    pub margin: u8,
    pub address_in_sidebar: bool,
    /// Its place in `closed::ARCHIVE_AFTER`.
    pub archive: usize,
}

/// Apps offered for pinning: name, address and the `0xRRGGBB` colour of its monogram tile.
pub const APPS: [(&str, &str, u32); 12] = [
    ("Gmail", "https://mail.google.com/", 0xea4335),
    ("Calendar", "https://calendar.google.com/", 0x4285f4),
    ("Slack", "https://app.slack.com/", 0x611f69),
    ("Notion", "https://www.notion.so/", 0x787774),
    ("Figma", "https://www.figma.com/", 0xf24e1e),
    ("GitHub", "https://github.com/", 0x6e5494),
    ("Linear", "https://linear.app/", 0x5e6ad2),
    ("Docs", "https://docs.google.com/", 0x3b78e7),
    ("Drive", "https://drive.google.com/", 0x0f9d58),
    ("Outlook", "https://outlook.live.com/", 0x0078d4),
    ("YouTube", "https://www.youtube.com/", 0xe62117),
    ("Spotify", "https://open.spotify.com/", 0x1db954),
];

/// macOS bundle identifiers and freedesktop icon names of the desktop app for `APPS[ix]`, whose
/// installed icon its tile shows; most are sites only.
pub fn app_icons(ix: usize) -> (&'static [&'static str], &'static [&'static str]) {
    match APPS.get(ix).map(|a| a.0) {
        Some("Slack") => (&["com.tinyspeck.slackmacgap"], &["slack", "com.slack.Slack"]),
        Some("Notion") => (&["notion.id"], &["notion-app"]),
        Some("Figma") => (&["com.figma.Desktop"], &["figma-linux", "io.github.Figma_Linux.figma_linux"]),
        Some("Linear") => (&["com.linear"], &[]),
        Some("Outlook") => (&["com.microsoft.Outlook"], &[]),
        Some("Spotify") => (&["com.spotify.client"], &["spotify-client", "spotify", "com.spotify.Client"]),
        _ => (&[], &[]),
    }
}

/// The brand glyph in `crates/ui/brands` of `ENGINES[ix]`, where one is free to ship.
pub fn engine_brand(ix: usize) -> Option<&'static str> {
    ["duckduckgo", "startpage", "brave", "ecosia", "google", ""].get(ix).copied().filter(|b| !b.is_empty())
}

/// The brand glyph in `crates/ui/brands` of `APPS[ix]`, where one is free to ship.
pub fn app_brand(ix: usize) -> Option<&'static str> {
    ["gmail", "googlecalendar", "slack", "notion", "figma", "github", "linear", "googledocs", "googledrive", "", "youtube", "spotify"]
        .get(ix)
        .copied()
        .filter(|b| !b.is_empty())
}

pub fn app_brand_tile(ix: usize, glyph: &str) -> Option<String> {
    let inner = glyph.split_once('>')?.1.rsplit_once("</svg>")?.0;
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#{:06x}"/><g transform="translate(14 14) scale(1.5)" fill="#fff">{inner}</g></svg>"##,
        APPS.get(ix)?.2
    ))
}

/// Every brand glyph setup names, for the shells' asset tests.
pub fn brands() -> impl Iterator<Item = &'static str> {
    Source::ALL.into_iter().filter_map(Source::brand).chain((0..ENGINES.len()).filter_map(engine_brand)).chain((0..APPS.len()).filter_map(app_brand))
}

/// The letter and `0xRRGGBB` colour of the tile for `ENGINES[ix]` when the profile has no icon for it.
pub fn engine_mark(ix: usize) -> (char, u32) {
    [('D', 0xde5833), ('S', 0x6573ff), ('B', 0xfb542b), ('E', 0x36a852), ('G', 0x4285f4), ('B', 0x008373)].get(ix).copied().unwrap_or(('?', 0x8c8c8c))
}

pub fn pin_label(count: usize) -> String {
    match count {
        0 => "Continue".to_owned(),
        1 => "Pin 1 Tab".to_owned(),
        n => format!("Pin {n} Tabs"),
    }
}

/// Everything setup can set. `tint: None` keeps the current theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub source: Option<Source>,
    pub tabs: TabPlacement,
    pub address_in_sidebar: bool,
    pub start_page: bool,
    /// Its place in `closed::ARCHIVE_AFTER`.
    pub archive: usize,
    pub habits: [bool; HABITS.len()],
    pub privacy: [bool; privacy::CHOICES.len()],
    pub tint: Option<Tint>,
    /// The look the tour picked; `None` keeps the current theme.
    pub look: Option<Look>,
    /// Whether the user's first own colours are light, as the look in front is.
    pub light: bool,
    pub glass: bool,
    pub ctrl_tab: CtrlTab,
    pub margin: u8,
    pub engine: usize,
    pub shield: ShieldLevel,
    pub apps: Vec<usize>,
    glass_chosen: bool,
}

/// What Ctrl+Tab does, where the shell keeps its shortcuts.
pub trait TabKeys {
    fn mode(&self, store: &Store) -> CtrlTab;
    fn set_mode(&self, store: &Store, mode: CtrlTab) -> Result<(), String>;
}

impl<K: Keystrokes> TabKeys for K {
    fn mode(&self, store: &Store) -> CtrlTab {
        ctrl_tab(self, store)
    }
    fn set_mode(&self, store: &Store, mode: CtrlTab) -> Result<(), String> {
        set_ctrl_tab(self, store, mode)
    }
}

/// What setup writes into: the store, the shell's key syntax and the profile and space it shows.
pub struct Target<'a, K: TabKeys> {
    pub store: &'a Store,
    pub keys: &'a K,
    pub profile: Id,
    pub space: Id,
    pub now: i64,
}

impl Choices {
    /// The colours to show for the choice: the picked ones, or what a first pick starts from, which
    /// is as light as the look in front.
    pub fn shown_tint(&self) -> Tint {
        self.tint.clone().unwrap_or_else(|| Tint { light: self.look.map_or(self.light, |look| look == Look::Daylight), ..Tint::default() })
    }

    pub fn tint_mut(&mut self) -> &mut Tint {
        let shown = self.shown_tint();
        self.tint.get_or_insert(shown)
    }

    pub fn current<K: TabKeys>(t: &Target<K>) -> Choices {
        let engine = t.store.setting(&engine_key(false, t.profile)).ok().flatten();
        let shield = t.store.profile(t.profile).map_or(ShieldLevel::default(), |p| p.shield_level);
        Choices {
            source: None,
            tabs: TabPlacement::load(t.store),
            address_in_sidebar: crate::prefs::SIDEBAR_TOOLBAR.on(t.store),
            start_page: crate::prefs::NEW_TAB_START_PAGE.on(t.store),
            archive: crate::closed::archive_after_index(t.store),
            habits: HABITS.each_ref().map(|h| h.switch.on(t.store)),
            privacy: privacy::CHOICES.each_ref().map(|c| c.switch.on(t.store)),
            tint: theme_library::your_colours(t.store).filter(|_| theme_library::your_colours_active(t.store)),
            look: Look::current(t.store),
            light: Look::current(t.store) == Some(Look::Daylight),
            glass: theme_library::glass_on(t.store),
            ctrl_tab: t.keys.mode(t.store),
            margin: crate::frame::margin(t.store),
            engine: ENGINES.iter().position(|e| Some(e.name) == engine.as_deref()).unwrap_or(0),
            shield,
            apps: Vec::new(),
            glass_chosen: false,
        }
    }

    pub fn pick_source(&mut self, source: Source) {
        let p = source.preset();
        self.source = Some(source);
        (self.tabs, self.ctrl_tab, self.margin) = (p.tabs, p.ctrl_tab, p.margin);
        if !self.glass_chosen {
            self.glass = p.glass;
        }
        (self.address_in_sidebar, self.start_page, self.archive) = (p.address_in_sidebar, crate::prefs::NEW_TAB_START_PAGE.default, p.archive);
    }

    pub fn toggle_app(&mut self, ix: usize) {
        if ix >= APPS.len() {
            return;
        }
        match self.apps.iter().position(|a| *a == ix) {
            Some(at) => drop(self.apps.remove(at)),
            None => self.apps.push(ix),
        }
    }

    /// Writes what `step` chose into the store and says what the shell must refresh. Shield is
    /// left to the shell, whose path asks before Lockdown wipes site data.
    fn write<K: TabKeys>(&self, t: &Target<K>, step: Step, client: Client, follow: &mut Follow) -> Result<(), String> {
        let err = |e: store::Error| e.to_string();
        let switch = |s: crate::prefs::Switch, on: bool| if s.set(t.store, on) { Ok(()) } else { Err(format!("Couldn't save the {} setting", s.key)) };
        match step {
            Step::Source => {
                let side = self.tabs == TabPlacement::Side;
                let mut first_error = Ok(());
                for step in [Step::Tabs, Step::Address, Step::NewTab, Step::Design, Step::CtrlTab, Step::Archive, Step::Frame] {
                    if applies(step, client, side || step == Step::Address) {
                        let written = self.write(t, step, client, follow);
                        first_error = first_error.and(written);
                    }
                }
                first_error?;
            }
            Step::Import | Step::Ready => {}
            Step::Address => {
                switch(crate::prefs::SIDEBAR_TOOLBAR, self.address_in_sidebar)?;
                follow.prefs = true;
            }
            Step::NewTab => {
                switch(crate::prefs::NEW_TAB_START_PAGE, self.start_page)?;
                follow.prefs = true;
            }
            Step::Archive => {
                let name = crate::closed::ARCHIVE_AFTER.get(self.archive).unwrap_or(&crate::closed::ARCHIVE_AFTER[0]).0;
                t.store.set_setting(crate::closed::ARCHIVE_AFTER_SETTING, name).map_err(err)?;
                follow.prefs = true;
            }
            Step::Habits => {
                follow.prefs = true;
                for (ix, habit) in habits(client) {
                    switch(habit.switch, self.habits[ix])?;
                }
            }
            Step::Tabs => {
                self.tabs.save(t.store).map_err(err)?;
                follow.tabs = true;
            }
            Step::Colour => {
                if let Some(tint) = &self.tint {
                    theme_library::set_your_colours(t.store, tint, t.now)?;
                    crate::prefs::set_accent_choice(t.store, 0);
                    follow.theme = true;
                }
            }
            Step::Design => {
                theme_library::set_glass_on(t.store, self.glass)?;
                follow.theme = true;
            }
            Step::CtrlTab => {
                if t.keys.mode(t.store) != self.ctrl_tab {
                    t.keys.set_mode(t.store, self.ctrl_tab)?;
                    follow.keys = true;
                }
            }
            Step::Frame => {
                crate::frame::set_margin(t.store, self.margin)?;
                follow.theme = true;
            }
            Step::Search => {
                if Choices::current(t).engine != self.engine {
                    t.store.set_setting(&engine_key(false, t.profile), ENGINES.get(self.engine).unwrap_or(&ENGINES[0]).name).map_err(err)?;
                }
            }
            Step::Privacy => {
                let mut written: Vec<(&privacy::Choice, bool)> = Vec::new();
                for group in privacy::Group::ALL {
                    for (ix, choice) in privacy::choices(client, group) {
                        if choice.switch.on(t.store) == self.privacy[ix] {
                            continue;
                        }
                        if !choice.set(t.store, self.privacy[ix]) {
                            follow.privacy = written.iter().map(|(c, _)| c.switch).chain([choice.switch]).collect();
                            for (earlier, on) in written {
                                privacy::Choice::set(earlier, t.store, on);
                            }
                            return Err(format!("Couldn't save the {} setting", choice.switch.key));
                        }
                        written.push((choice, !self.privacy[ix]));
                    }
                }
                follow.privacy = written.into_iter().map(|(c, _)| c.switch).collect();
            }
            Step::Shield => follow.shield = t.store.profile(t.profile).map_or(true, |p| p.shield_level != self.shield).then_some(self.shield),
            Step::Apps => {
                let pinned: Vec<String> = t.store.tabs(t.space).map_err(err)?.into_iter().filter(|tab| tab.kind == TabKind::Tile).map(|tab| tab.url).collect();
                for &ix in &self.apps {
                    let Some((name, url, _)) = APPS.get(ix) else { continue };
                    if !pinned.iter().any(|p| p == url) {
                        let tile = t.store.create_tab(t.space, TabKind::Tile, None, url, name).map_err(err)?;
                        t.store.set_opened_by_link(tile.id, false).map_err(err)?;
                        follow.space = true;
                    }
                }
            }
        }
        Ok(())
    }

    /// One line per choice among `steps`, shown at the end.
    pub fn summary(&self, steps: &[Step], shown: impl Fn(&privacy::Choice) -> bool) -> Vec<String> {
        let has = |s: Step| steps.contains(&s);
        let mut lines = Vec::new();
        if has(Step::Tabs) {
            lines.push(format!("Tabs: {}", if self.tabs == TabPlacement::Top { "on top" } else { "in the sidebar" }));
        }
        if has(Step::Address) {
            lines.push(format!("Address field: {}", if self.address_in_sidebar { "in the sidebar" } else { "above the page" }));
        }
        if has(Step::NewTab) {
            lines.push(format!("New tab: {}", new_tab_label(self.start_page)));
        }
        if has(Step::Archive) {
            lines.push(format!(
                "Unused tabs: {}",
                if self.archive == 0 { "kept".to_owned() } else { format!("archived after {}", archive_label(self.archive)) }
            ));
        }
        if has(Step::Colour) && self.tint.is_some() {
            lines.push(format!("Colours: {}", theme_library::YOUR_COLOURS_NAME));
        }
        lines.push(format!("Style: {}", theme_library::style_name(self.glass)));
        if has(Step::CtrlTab) {
            lines.push(format!("{CTRL_TAB}: {}", self.ctrl_tab.label()));
        }
        if has(Step::Frame) {
            lines.push(format!("Frame: {}", crate::frame::Preset::of(self.margin).label()));
        }
        lines.push(format!("Search: {}", ENGINES.get(self.engine).unwrap_or(&ENGINES[0]).name));
        lines.push(format!("Shield: {}", shield_label(self.shield)));
        let off: Vec<&str> = privacy::CHOICES.iter().zip(self.privacy).filter(|(c, on)| !on && shown(c)).map(|(c, _)| c.name).collect();
        if has(Step::Privacy) && !off.is_empty() {
            lines.push(format!("Switched off: {}", off.join(", ")));
        }
        if !self.apps.is_empty() {
            lines.push(format!("Apps: {}", self.apps.iter().filter_map(|ix| APPS.get(*ix)).map(|a| a.0).collect::<Vec<_>>().join(", ")));
        }
        lines
    }
}

/// The gradient directions the colour step offers: degrees and an arrow for each.
pub const ANGLES: [(u16, &str); 8] = [(0, "↑"), (45, "↗"), (90, "→"), (135, "↘"), (180, "↓"), (225, "↙"), (270, "←"), (315, "↖")];
/// The names of `ANGLES`, for a screen reader.
pub const DIRECTIONS: [&str; ANGLES.len()] = ["Up", "Up and right", "Right", "Down and right", "Down", "Down and left", "Left", "Up and left"];
/// The tabs the previews show, with the `APPS` entry whose icon each carries.
pub const SAMPLE_TABS: [(&str, usize); 3] = [("Inbox", 0), ("Weekend trip", 7), ("Q4 roadmap", 6)];

/// The ⌃Tab key as the platform writes it.
pub const CTRL_TAB: &str = if cfg!(any(target_os = "macos", target_os = "ios")) { "⌃Tab" } else { "Ctrl+Tab" };

/// What the shell does after a setup action: the store already holds the choices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follow {
    /// Put this window's tabs where `Flow::choices` says.
    pub tabs: bool,
    /// Read the preferences for the address field, new tabs, archiving and the habits again.
    pub prefs: bool,
    /// Load the theme, design and frame again.
    pub theme: bool,
    /// Bind the keys again.
    pub keys: bool,
    /// Read the space's tabs again.
    pub space: bool,
    /// The privacy switches setup changed, for the shell's own setters to apply what they drive.
    pub privacy: Vec<crate::prefs::Switch>,
    /// Set the profile's level through the shell's own path, which asks before Lockdown.
    pub shield: Option<ShieldLevel>,
    /// Setup ended; the shell closes it.
    pub finished: bool,
    pub error: Option<String>,
}

impl Follow {
    fn merge(&mut self, other: Follow) {
        self.tabs |= other.tabs;
        self.prefs |= other.prefs;
        self.theme |= other.theme;
        self.keys |= other.keys;
        self.space |= other.space;
        self.privacy.extend(other.privacy);
        self.shield = other.shield.or(self.shield);
        self.finished |= other.finished;
        self.error = self.error.take().or(other.error);
    }
}

/// Steps written when picked, so the window is the preview and Lockdown asks on its own step;
/// the others wait for Continue.
fn live(step: Step) -> bool {
    !matches!(step, Step::Search | Step::Privacy | Step::Apps)
}

/// A slider in setup: the colour being edited, its shade, the tint's intensity, the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Hue,
    Shade,
    Intensity,
    Thickness,
}

/// Where setup is and what it chose: the same on every client, which only draws it.
#[derive(Clone, Debug)]
pub struct Flow {
    pub client: Client,
    pub steps: Vec<Step>,
    pub at: usize,
    pub choices: Choices,
    /// The tour scene showing; `None` once setup moved on to every detail.
    scene: Option<Scene>,
    /// Which of the tint's colours the picker edits, and each colour's hue and shade, kept apart
    /// from the colour so a grey keeps the hue it was dragged from.
    editing: usize,
    picker: [(f32, f32); 2],
    /// The choices as the current step found them, for Skip and Back.
    entered: Choices,
    /// The profile and space setup opened in; it writes nowhere else.
    pub profile: Id,
    pub space: Id,
    found: Vec<import::Source>,
    /// The one browser picked where its source stands for several.
    only: Option<import::Browser>,
    importable: bool,
    bring: tour::Bring,
    /// The theme and accent as the current step or scene found them, which Skip puts back.
    colours_before: (crate::theme::Selection, usize),
}

impl Flow {
    /// `found` lists the browser profiles import could read; empty where import is not offered.
    pub fn new<K: TabKeys>(t: &Target<K>, client: Client, found: Vec<import::Source>, importable: bool) -> Flow {
        let choices = Choices::current(t);
        let picker = std::array::from_fn(|ix| choices.tint.as_ref().and_then(|t| t.colours.get(ix)).map_or((200., 0.5), |c| hue_shade(*c)));
        Flow {
            client,
            steps: steps(client, choices.tabs == TabPlacement::Side),
            at: 0,
            scene: Some(Scene::Hello),
            editing: 0,
            picker,
            entered: choices.clone(),
            choices,
            found,
            only: None,
            importable,
            bring: tour::Bring::Unasked,
            colours_before: (crate::theme::Selection::load(t.store), crate::prefs::accent_choice(t.store)),
            profile: t.profile,
            space: t.space,
        }
    }

    pub fn step(&self) -> Step {
        self.steps.get(self.at).copied().unwrap_or(Step::Ready)
    }

    pub fn last(&self) -> bool {
        self.at + 1 >= self.steps.len()
    }

    fn write_step<K: TabKeys>(&self, t: &Target<K>, step: Step) -> Follow {
        let mut follow = Follow::default();
        if let Err(e) = self.choices.write(t, step, self.client, &mut follow) {
            follow.error = Some(e);
        }
        follow
    }

    fn rebuild_steps(&mut self) {
        self.steps = steps(self.client, self.choices.tabs == TabPlacement::Side);
    }

    /// The tint colour the picker edits.
    pub fn editing(&self) -> usize {
        self.choices.tint.as_ref().map_or(0, |t| self.editing.min(t.colours.len().saturating_sub(1)))
    }

    pub fn hue_shade(&self) -> (f32, f32) {
        self.picker[self.editing()]
    }

    /// Where `bar`'s knob sits, from 0 to 1.
    pub fn bar(&self, bar: Bar) -> f32 {
        let (hue, shade) = self.hue_shade();
        match bar {
            Bar::Hue => (if hue > 360. { hue.rem_euclid(360.) } else { hue }) / 360.,
            Bar::Shade => shade,
            Bar::Intensity => f32::from(self.choices.tint.as_ref().map_or(Tint::default().intensity, |t| t.intensity)) / 100.,
            Bar::Thickness => f32::from(self.choices.margin) / f32::from(crate::frame::MAX),
        }
    }

    pub fn set_bar<K: TabKeys>(&mut self, t: &Target<K>, bar: Bar, value: f32) -> Follow {
        let value = value.clamp(0., 1.);
        if bar == Bar::Thickness {
            return self.choose(t, |c| c.margin = crate::frame::snap((value * f32::from(crate::frame::MAX)).round() as u8));
        }
        if bar == Bar::Intensity {
            return self.choose(t, |c| c.tint_mut().intensity = (value * 100.).round() as u8);
        }
        let ix = self.editing();
        let (hue, shade) = &mut self.picker[ix];
        if bar == Bar::Hue {
            *hue = value * 360.;
        } else {
            *shade = value;
        }
        let colour = colour(*hue, *shade);
        self.choose(t, |c| {
            let tint = c.tint_mut();
            match tint.colours.get_mut(ix) {
                Some(slot) => *slot = colour,
                None => tint.colours.push(colour),
            }
        })
    }

    pub fn pick_swatch<K: TabKeys>(&mut self, t: &Target<K>, colour: u32) -> Follow {
        let ix = self.editing();
        self.picker[ix] = hue_shade(colour);
        self.choose(t, |c| {
            let tint = c.tint_mut();
            match tint.colours.get_mut(ix) {
                Some(slot) => *slot = colour,
                None => tint.colours.push(colour),
            }
        })
    }

    pub fn edit_colour(&mut self, ix: usize) {
        if let Some(colour) = self.choices.tint.as_ref().and_then(|t| t.colours.get(ix)) {
            self.picker[ix] = hue_shade(*colour);
            self.editing = ix;
        }
    }

    /// A second colour next to the first, for a gradient.
    pub fn add_colour<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        let (hue, shade) = self.picker[0];
        if self.choices.tint.as_ref().is_none_or(|t| t.colours.len() != 1) {
            return Follow::default();
        }
        self.picker[1] = (hue + 40., shade);
        self.editing = 1;
        self.choose(t, |c| c.tint.iter_mut().for_each(|tint| tint.colours.push(colour(hue + 40., shade))))
    }

    pub fn remove_colour<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        self.editing = 0;
        self.choose(t, |c| c.tint.iter_mut().for_each(|tint| tint.colours.truncate(1)))
    }

    fn sync_picker(&mut self) {
        let colours = self.choices.tint.as_ref().map(|t| t.colours.clone()).unwrap_or_default();
        for (ix, stored) in colours.into_iter().take(2).enumerate() {
            if stored != colour(self.picker[ix].0, self.picker[ix].1) {
                self.picker[ix] = hue_shade(stored);
            }
        }
    }

    /// Changes the current step's choice; a live step is written at once.
    pub fn choose<K: TabKeys>(&mut self, t: &Target<K>, change: impl FnOnce(&mut Choices)) -> Follow {
        let before = self.choices.clone();
        change(&mut self.choices);
        self.keep_chosen_style(t, &before);
        let step = self.step();
        if self.choices == before {
            return Follow::default();
        }
        if self.scene.is_some() {
            return self.choose_in_scene(t, &before);
        }
        if !live(step) {
            return Follow::default();
        }
        let follow = self.write_step(t, step);
        if follow.error.is_some() {
            self.reload(t);
        }
        follow
    }

    fn keep_chosen_style<K: TabKeys>(&mut self, t: &Target<K>, before: &Choices) {
        if self.choices.source == before.source && self.choices.glass != before.glass {
            self.choices.glass_chosen = true;
            return;
        }
        self.take_outside_style(t, before.glass);
    }

    fn take_outside_style<K: TabKeys>(&mut self, t: &Target<K>, known: bool) {
        let stored = theme_library::glass_on(t.store);
        if stored != known {
            for c in [&mut self.choices, &mut self.entered] {
                (c.glass, c.glass_chosen) = (stored, true);
            }
        }
    }

    /// After a write failed, shows what the store holds, so picking the same choice tries again.
    fn reload<K: TabKeys>(&mut self, t: &Target<K>) {
        let kept = self.choices.clone();
        self.choices = Choices { source: kept.source, apps: kept.apps, glass_chosen: kept.glass_chosen, ..Choices::current(t) };
        self.sync_picker();
    }

    fn moved<K: TabKeys>(&mut self, t: &Target<K>, at: usize) {
        self.at = at;
        self.sync_picker();
        self.take_outside_style(t, self.choices.glass);
        self.entered = self.choices.clone();
        self.colours_before = (crate::theme::Selection::load(t.store), crate::prefs::accent_choice(t.store));
    }

    fn moved_on<K: TabKeys>(&mut self, t: &Target<K>, at: usize) {
        self.sync_shield(t);
        self.moved(t, at);
    }

    /// Shows the level the profile really has; the shell calls it when Lockdown was not confirmed.
    pub fn sync_shield<K: TabKeys>(&mut self, t: &Target<K>) {
        if let Ok(profile) = t.store.profile(t.profile) {
            self.choices.shield = profile.shield_level;
        }
    }

    /// Leaving the privacy step without Continue shows what the store holds, whatever a failed
    /// write or its undo left there.
    fn sync_privacy<K: TabKeys>(&mut self, t: &Target<K>) {
        if self.step() == Step::Privacy {
            self.entered.privacy = privacy::CHOICES.each_ref().map(|c| c.switch.on(t.store));
        }
    }

    /// Continue: writes a waiting step, then moves on or ends setup after the last.
    pub fn next<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        if let Some(scene) = self.scene {
            return self.next_scene(t, scene);
        }
        let step = self.step();
        let mut follow = if live(step) { Follow::default() } else { self.write_step(t, step) };
        if follow.error.is_some() {
            return follow;
        }
        if self.last() {
            follow.merge(self.close(t));
        } else {
            self.moved_on(t, self.at + 1);
        }
        follow
    }

    /// Back: a waiting choice that was never written is dropped.
    pub fn back<K: TabKeys>(&mut self, t: &Target<K>) {
        if let Some(scene) = self.scene {
            return self.go(t, Scene::ALL[scene.index().saturating_sub(1)]);
        }
        self.sync_privacy(t);
        if !live(self.step()) {
            self.choices = self.entered.clone();
        }
        self.sync_shield(t);
        if self.at == 0 {
            return self.go(t, Scene::Card);
        }
        self.moved(t, self.at - 1);
    }

    /// Skip: the step goes back to how it was when it opened, then setup moves on.
    pub fn skip<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        self.take_outside_style(t, self.choices.glass);
        if self.scene.is_some() {
            return self.skip_tour(t);
        }
        let step = self.step();
        let staged = self.choices.clone();
        self.sync_privacy(t);
        let changed = self.choices != self.entered;
        self.choices = self.entered.clone();
        let mut follow = Follow::default();
        if changed && live(step) {
            follow = match (step, &self.choices.tint) {
                (Step::Colour, None) => {
                    let (selection, accent) = &self.colours_before;
                    let mut f = Follow { theme: true, ..Follow::default() };
                    if let Err(e) = selection.save(t.store) {
                        f.error = Some(e.to_string());
                    }
                    crate::prefs::set_accent_choice(t.store, *accent);
                    f
                }
                _ => self.write_step(t, step),
            };
        }
        if follow.error.is_some() {
            self.choices = staged;
        }
        if follow.error.is_none() {
            if self.last() {
                follow.merge(self.close(t));
            } else {
                self.moved_on(t, self.at + 1);
            }
        }
        follow
    }

    /// Ends setup, keeping everything written so far.
    pub fn close<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        match finish(t.store) {
            Ok(()) => Follow { finished: true, ..Follow::default() },
            Err(e) => Follow { error: Some(e), ..Follow::default() },
        }
    }
}

const SATURATION: f32 = 0.65;

/// The `0xRRGGBB` colour at `hue` (degrees) and `shade` (0 dark to 1 light) of the colour picker.
pub fn colour(hue: f32, shade: f32) -> u32 {
    let l = 0.15 + shade.clamp(0., 1.) * 0.7;
    let c = (1. - (2. * l - 1.).abs()) * SATURATION;
    let h = hue.rem_euclid(360.) / 60.;
    let x = c * (1. - (h % 2. - 1.).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let m = l - c / 2.;
    let byte = |v: f32| ((v + m).clamp(0., 1.) * 255.).round() as u32;
    byte(r) << 16 | byte(g) << 8 | byte(b)
}

/// Where `rgb` sits on the picker: its hue in degrees and its shade.
pub fn hue_shade(rgb: u32) -> (f32, f32) {
    let [r, g, b] = [rgb >> 16 & 0xff, rgb >> 8 & 0xff, rgb & 0xff].map(|v| v as f32 / 255.);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let hue = if d == 0. {
        0.
    } else if max == r {
        60. * ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        60. * ((b - r) / d + 2.)
    } else {
        60. * ((r - g) / d + 4.)
    };
    (hue, (((max + min) / 2. - 0.15) / 0.7).clamp(0., 1.))
}

/// The heading of the setup preview's card that lists `shield_rows`.
pub const SHIELD_CARD: &str = "What Shield does";

pub fn shield_label(level: ShieldLevel) -> &'static str {
    match level {
        ShieldLevel::Standard => "Standard",
        ShieldLevel::Strict => "Strict",
        ShieldLevel::Lockdown => "Lockdown",
    }
}

pub fn shield_note(level: ShieldLevel) -> &'static str {
    match level {
        ShieldLevel::Standard => "Blocks trackers and ads; sites work as they should",
        ShieldLevel::Strict => "Adds HTTPS only and no cross-site referrer; a few sites may break",
        ShieldLevel::Lockdown => "Turns off JavaScript and keeps no site data; many sites break",
    }
}

/// What `level` does, read from its policy, for the setup preview.
pub fn shield_rows(level: ShieldLevel) -> [(&'static str, bool); 5] {
    let p = level.policy();
    [
        ("Trackers and ads blocked", true),
        ("Tracking parameters removed", p.strip_tracking_params),
        ("HTTPS only", p.https_only),
        ("No cross-site referrer", p.trim_referrer),
        ("JavaScript off, no site data kept", !p.javascript),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Keyboard;

    #[test]
    fn an_app_brand_tile_puts_the_glyph_white_on_the_apps_colour() {
        let tile = app_brand_tile(0, r#"<svg viewBox="0 0 24 24"><path d="M0 0h24v24z"/></svg>"#).unwrap();
        assert!(tile.contains(r##"fill="#ea4335""##) && tile.contains(r#"<path d="M0 0h24v24z"/></g>"#));
        assert_eq!(app_brand_tile(APPS.len(), "<svg></svg>"), None);
        assert_eq!(app_brand_tile(0, "no svg"), None);
    }

    pub(super) struct Keys;
    impl Keystrokes for Keys {
        fn keyboard(&self) -> Keyboard {
            Keyboard::Linux
        }
        fn offered(&self, _: crate::shortcuts::Action) -> bool {
            true
        }
        fn written(&self, keys: &str) -> String {
            keys.replace("mod", "ctrl")
        }
        fn parse(&self, raw: &str) -> Result<String, &'static str> {
            Ok(raw.to_owned())
        }
        fn fixed(&self, _: &str) -> bool {
            false
        }
        fn display(&self, keys: &str) -> String {
            keys.to_owned()
        }
    }

    pub(super) fn target(store: &Store) -> Target<'_, Keys> {
        let profile = store.create_profile("P", "uuid-p", false).unwrap();
        let space = store.create_space(profile.id, "Home", "").unwrap();
        Target { store, keys: &Keys, profile: profile.id, space: space.id, now: 1 }
    }

    #[test]
    fn a_fresh_install_needs_setup_until_finished() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        assert!(needed(&core.disk) && take_intro(&core.disk), "a new install plays the intro");
        finish(&core.disk).unwrap();
        assert!(!needed(&core.disk));
        drop(core);
        assert!(!needed(&crate::TestCore::open(dir.path(), false).disk), "an install that has a profile is not new");
        let store = Store::open_in_memory().unwrap();
        begin(&store).unwrap();
        assert!(needed(&store), "Set Up Tarn Again");
        assert!(!take_intro(&store), "setting up again never replays the first-launch intro");
        FRESH.iter().for_each(|(key, value)| store.set_setting(key, value).unwrap());
        assert!(intro_due(&store) && intro_due(&store), "asking does not use the intro up");
        assert!(take_intro(&store) && !take_intro(&store) && !intro_due(&store), "a new install plays it once");
        assert!(crate::theme::Selection::load(&store).match_system, "a new install follows the system's appearance");
    }

    #[test]
    fn each_client_gets_the_steps_it_can_use() {
        assert_eq!(steps(Client::Desktop, true).len(), 12);
        assert!(!steps(Client::Desktop, false).contains(&Step::Address), "the address field moves only beside side tabs");
        let tablet = steps(Client::Tablet, true);
        assert!(tablet.contains(&Step::Frame) && ![Step::CtrlTab, Step::Archive, Step::Address].iter().any(|s| tablet.contains(s)));
        let phone = steps(Client::Phone, true);
        assert!(![Step::CtrlTab, Step::Frame, Step::Habits].iter().any(|s| phone.contains(s)), "a phone skips what it has no use for");
        assert_eq!(*phone.last().unwrap(), Step::Ready);
        assert_eq!((habits(Client::Tablet).count(), habits(Client::Phone).count()), (3, 0), "each client offers the habits it has");
    }

    fn flow(store: &Store) -> (Target<'_, Keys>, Flow) {
        let t = target(store);
        let mut flow = Flow::new(&t, Client::Desktop, vec![import::Source { browser: import::Browser::Brave, label: String::new(), dir: "/b".into() }], true);
        flow.go(&t, Scene::Bring);
        (t, flow)
    }

    fn detail(store: &Store) -> (Target<'_, Keys>, Flow) {
        let (t, mut flow) = flow(store);
        flow.every_detail(&t);
        (t, flow)
    }

    #[test]
    fn a_first_colour_is_as_light_as_the_look_picked_before() {
        for (look, light) in [(None, false), (Some(Look::Night), false), (Some(Look::Daylight), true)] {
            let store = Store::open_in_memory().unwrap();
            let (t, mut flow) = detail(&store);
            flow.choices.look = look;
            assert_eq!(flow.choices.shown_tint().light, light);
            assert!(flow.choices.tint.is_none(), "showing it picks nothing");
            flow.pick_swatch(&t, 0xa550a7);
            assert_eq!(flow.choices.tint.as_ref().map(|t| t.light), Some(light));
        }
    }

    #[test]
    fn a_source_sets_up_the_layout_it_comes_with() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut flow) = flow(&store);
        assert!(crate::prefs::NEW_TAB_START_PAGE.set(&store, false));
        let follow = flow.pick_source(&t, Source::Arc);
        assert!(follow.prefs && follow.tabs);
        assert!(crate::prefs::SIDEBAR_TOOLBAR.on(&store) && crate::prefs::NEW_TAB_START_PAGE.on(&store), "every source opens the start page");
        assert_eq!(crate::closed::archive_after_index(&store), 1, "Arc tidies tabs after 12 hours");
        flow.pick_source(&t, Source::Chrome);
        assert!(crate::prefs::NEW_TAB_START_PAGE.on(&store) && crate::closed::archive_after_index(&store) == 0);
        assert!(!crate::prefs::SIDEBAR_TOOLBAR.on(&store), "a source with tabs on top still sets the address field");
    }

    #[test]
    fn a_refused_shortcut_still_lets_the_rest_of_the_preset_through() {
        use crate::shortcuts::{Action, default, save};
        let store = Store::open_in_memory().unwrap();
        let (t, mut flow) = flow(&store);
        save(&Keys, &store, Action::NextTab, "ctrl+shift+y").unwrap();
        save(&Keys, &store, Action::NewTab, &default(&Keys, Action::NextTab)).unwrap();
        let follow = flow.choose(&t, |c| c.pick_source(Source::Chrome));
        assert!(follow.error.is_some(), "the taken keys are reported");
        assert_eq!(flow.choices.ctrl_tab, CtrlTab::Recent, "the flow shows what was saved, so picking again retries");
        assert_eq!(crate::frame::margin(&store), 0, "steps after ⌃Tab are still written");
    }

    #[test]
    fn habits_and_the_picker_write_through_the_flow() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut flow) = detail(&store);
        flow.at = flow.steps.iter().position(|s| *s == Step::Habits).unwrap();
        flow.choose(&t, |c| c.habits[2] = !c.habits[2]);
        assert_eq!(crate::prefs::DIM_SLEEPING.on(&store), flow.choices.habits[2]);
        flow.at = flow.steps.iter().position(|s| *s == Step::Colour).unwrap();
        assert!(flow.choices.tint.is_none(), "an unused Your Colours is not picked up");
        flow.set_bar(&t, Bar::Hue, 1.);
        assert_eq!(flow.bar(Bar::Hue), 1., "the knob stays at the end it was dragged to");
        flow.set_bar(&t, Bar::Hue, 0.5);
        assert_eq!(flow.choices.tint.as_ref().map(|t| t.colours.len()), Some(1), "the first drag makes a colour");
        flow.add_colour(&t);
        assert_eq!(flow.editing(), 1);
        flow.set_bar(&t, Bar::Shade, 0.2);
        assert_eq!(flow.hue_shade(), (220., 0.2));
        flow.remove_colour(&t);
        assert_eq!(flow.editing(), 0);
        flow.at = flow.steps.iter().position(|s| *s == Step::Frame).unwrap();
        flow.set_bar(&t, Bar::Thickness, 0.7);
        assert_eq!(crate::frame::margin(&store), 8);
    }

    #[test]
    fn every_source_writes_its_preset_at_once() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = flow(&store);
        for source in Source::ALL {
            let follow = f.choose(&t, |c| c.pick_source(source));
            assert!(follow.error.is_none(), "{source:?}");
            let now = Choices::current(&t);
            let p = source.preset();
            assert_eq!((now.tabs, now.ctrl_tab, now.glass, now.margin), (p.tabs, p.ctrl_tab, p.glass, p.margin), "{source:?}");
            assert_eq!(f.import_from().is_some(), source == Source::BraveOrEdge, "{source:?}");
        }
        let touch = Flow::new(&t, Client::Phone, Vec::new(), false);
        assert!(!touch.steps.contains(&Step::CtrlTab));
    }

    #[test]
    fn a_style_picked_in_settings_during_setup_outlasts_every_preset() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = flow(&store);
        theme_library::set_glass_on(&store, true).unwrap();
        f.start_fresh(&t);
        assert!(theme_library::glass_on(&store), "Start fresh keeps the Glass picked in Settings");
        f.pick_source(&t, Source::Chrome);
        assert!(theme_library::glass_on(&store) && f.choices.glass, "so does any later source");

        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = flow(&store);
        f.go(&t, Scene::Card);
        theme_library::set_glass_on(&store, true).unwrap();
        let mut after = f.choices.clone();
        after.pick_source(Source::Fresh);
        f.choose(&t, |c| *c = after);
        assert!(theme_library::glass_on(&store), "also when the shell picks on a copy of the choices first");
        f.choose(&t, |c| c.pick_source(Source::Dia));
        assert!(theme_library::glass_on(&store));
        theme_library::set_glass_on(&store, false).unwrap();
        f.every_detail(&t);
        assert!(!f.choices.glass, "the next step shows the style Settings holds");

        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = flow(&store);
        f.go(&t, Scene::Card);
        f.pick_source(&t, Source::Chrome);
        theme_library::set_glass_on(&store, true).unwrap();
        f.skip(&t);
        assert!(theme_library::glass_on(&store), "skipping the tour after a pick keeps it too");
    }

    #[test]
    fn a_style_picked_in_setup_outlasts_a_later_preset() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = detail(&store);
        f.at = f.steps.iter().position(|s| *s == Step::Design).unwrap();
        f.choose(&t, |c| c.glass = true);
        assert!(theme_library::glass_on(&store));
        f.go(&t, Scene::Card);
        f.choose(&t, |c| c.pick_source(Source::Chrome));
        assert!(theme_library::glass_on(&store), "Chrome's Solid does not replace the Glass picked");
        assert_eq!(TabPlacement::load(&store), TabPlacement::Top, "the rest of the preset still applies");
    }

    #[test]
    fn every_preset_keeps_glass_where_the_system_draws_liquid_glass() {
        for source in Source::ALL {
            assert!(source.preset_for(true).glass, "{source:?}");
            assert_eq!(source.preset_for(false).glass, source == Source::Safari, "{source:?}");
        }
    }

    #[test]
    fn a_preset_leaves_custom_keys_alone_when_ctrl_tab_does_not_change() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = flow(&store);
        crate::shortcuts::save(&Keys, &store, crate::shortcuts::Action::NextTab, "ctrl+alt+n").unwrap();
        let follow = f.choose(&t, |c| c.pick_source(Source::Arc));
        assert!(!follow.keys);
        assert_eq!(crate::shortcuts::stored(&store)["keymap.tarn::NextTab"], "ctrl+alt+n");
        let mut phone = Flow::new(&t, Client::Phone, Vec::new(), false);
        phone.go(&t, Scene::Bring);
        phone.choose(&t, |c| c.pick_source(Source::Chrome));
        assert_eq!(crate::shortcuts::stored(&store)["keymap.tarn::NextTab"], "ctrl+alt+n", "a touch client writes no keys");
    }

    #[test]
    fn the_shield_scene_leaves_the_level_to_the_shell() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = flow(&store);
        f.go(&t, Scene::Shield);
        let follow = f.choose(&t, |c| c.shield = ShieldLevel::Lockdown);
        assert_eq!(follow.shield, Some(ShieldLevel::Lockdown), "the shell asks before Lockdown while Shield still shows");
        assert_eq!(Choices::current(&t).shield, ShieldLevel::Standard);
        f.sync_shield(&t);
        assert_eq!(f.choices.shield, ShieldLevel::Standard, "a Lockdown the shell has not confirmed is not shown as chosen");
        f.choose(&t, |c| c.shield = ShieldLevel::Lockdown);
        store.set_profile_shield_level(t.profile, ShieldLevel::Lockdown).unwrap();
        assert_eq!(f.next(&t).shield, None, "Continue sets nothing again");
        f.back(&t);
        assert_eq!((f.scene(), f.choices.shield), (Some(Scene::Shield), ShieldLevel::Lockdown), "Back shows the level the shell set");
        f.choose(&t, |c| c.shield = ShieldLevel::Strict);
        store.set_profile_shield_level(t.profile, ShieldLevel::Standard).unwrap();
        assert_eq!(f.skip(&t).shield, None, "Skip keeps a level another window set since");
        assert_eq!(Choices::current(&t).shield, ShieldLevel::Standard);
    }

    #[test]
    fn waiting_steps_write_on_continue_and_back_drops_them() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = detail(&store);
        f.at = f.steps.iter().position(|s| *s == Step::Search).unwrap();
        f.entered = f.choices.clone();
        f.choose(&t, |c| c.engine = 4);
        assert_eq!(Choices::current(&t).engine, 0, "nothing written before Continue");
        f.back(&t);
        assert_eq!(f.choices.engine, 0, "Back drops the unwritten pick");
        f.moved(&t, f.at + 1);
        f.choose(&t, |c| c.engine = 4);
        f.next(&t);
        assert_eq!(Choices::current(&t).engine, 4);
        assert_eq!(f.step(), Step::Privacy);
        let suggest = privacy::CHOICES.iter().position(|c| c.switch.key == crate::settings::SUGGESTIONS).unwrap();
        f.choose(&t, |c| c.privacy[suggest] = false);
        store.set_setting(crate::settings::SUGGESTIONS, "off").unwrap();
        f.skip(&t);
        assert!(!f.choices.privacy[suggest], "Skip shows what the store holds, even after a write the step could not undo");
        f.back(&t);
        assert_eq!(f.step(), Step::Privacy);
        store.set_setting(crate::settings::SUGGESTIONS, "on").unwrap();
        f.back(&t);
        f.moved(&t, f.at + 1);
        assert!(f.choices.privacy[suggest], "Back shows the store too");
        let dangerous = privacy::CHOICES.iter().position(|c| c.switch == privacy::BLOCK_DANGEROUS).unwrap();
        f.choose(&t, |c| c.privacy[dangerous] = false);
        assert!(privacy::BLOCK_DANGEROUS.on(&store), "nothing written before Continue");
        assert_eq!(f.next(&t).privacy, [privacy::BLOCK_DANGEROUS], "the shell applies what changed through its own setters");
        assert!(!privacy::BLOCK_DANGEROUS.on(&store));
        assert!(f.choices.summary(&f.steps, |c| c.offered(f.client)).iter().any(|l| l == "Switched off: Block dangerous sites"));
        assert!(
            !f.choices.summary(&f.steps, |c| c.switch != privacy::BLOCK_DANGEROUS).iter().any(|l| l.starts_with("Switched off")),
            "a switch the step did not show is not summed up"
        );
        f.choose(&t, |c| c.toggle_app(1));
        assert!(f.next(&t).space);
        assert_eq!(store.tabs(t.space).unwrap().iter().filter(|tab| tab.kind == TabKind::Tile).count(), 1);
    }

    #[test]
    fn skip_puts_a_step_back_and_closing_keeps_the_rest() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = detail(&store);
        begin(&store).unwrap();
        f.moved(&t, f.steps.iter().position(|s| *s == Step::Colour).unwrap());
        let before = crate::theme::Selection::load(&store);
        f.choose(&t, |c| c.tint = Some(Tint { colours: vec![0xa550a7], intensity: 50, angle: 90, light: false }));
        assert_ne!(crate::theme::Selection::load(&store), before);
        assert!(f.skip(&t).theme);
        assert_eq!(crate::theme::Selection::load(&store), before, "Skip puts the earlier theme back");
        assert!(f.close(&t).finished && !needed(&store));
        assert!(store.tabs(t.space).unwrap().is_empty());
    }

    #[test]
    fn the_last_step_sums_up_what_this_client_shows() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = detail(&store);
        begin(&store).unwrap();
        f.at = f.steps.len() - 1;
        assert_eq!(f.step(), Step::Ready);
        assert!(f.choices.summary(&f.steps, |c| c.offered(f.client)).iter().any(|l| l.starts_with(CTRL_TAB)));
        assert!(f.next(&t).finished && !needed(&store));
        let phone = Flow::new(&t, Client::Phone, Vec::new(), false);
        assert!(
            !f.choices
                .summary(&phone.steps, |c| c.offered(phone.client))
                .iter()
                .any(|l| l.starts_with("Tabs") || l.starts_with("Frame") || l.starts_with(CTRL_TAB))
        );
        assert_eq!(NEW_TAB.map(|(start_page, title, _)| (start_page, new_tab_label(start_page) == title)), [(false, true), (true, true)]);
        assert_eq!(pin_label(5), "Pin 5 Tabs");
        assert!(shield_rows(ShieldLevel::Standard)[2..].iter().all(|(_, on)| !on));
        assert!(shield_rows(ShieldLevel::Lockdown).iter().all(|(_, on)| *on));
        assert!(Source::ALL.iter().all(|s| (*s == Source::Fresh) == s.mac_bundles().is_empty()));
    }

    #[test]
    fn only_browsers_of_this_system_are_offered() {
        let here: Vec<Source> = Source::ALL.into_iter().filter(|s| s.here()).collect();
        assert!(here.contains(&Source::Chrome) && here.contains(&Source::Fresh));
        assert_eq!(here.contains(&Source::Safari), cfg!(any(target_os = "macos", target_os = "ios")));
        assert_eq!(here.contains(&Source::Dia), cfg!(target_os = "macos"));
        assert_eq!(here.contains(&Source::Arc), !cfg!(target_os = "linux"));
        assert_eq!(here.contains(&Source::Zen), !cfg!(any(target_os = "ios", target_os = "android")));
    }

    #[test]
    fn starting_fresh_is_welcomed_not_moved_from() {
        assert_eq!(Source::heading(Some(Source::Arc)), "From Arc to Tarn");
        assert_eq!(Source::heading(Some(Source::Fresh)), "Welcome to Tarn");
        assert_eq!(Source::heading(None), "Welcome to Tarn");
        assert_eq!(Source::browser(Some(Source::Fresh)), None);
        assert_eq!(Source::browser(Some(Source::Zen)), Some(Source::Zen));
    }

    #[test]
    fn the_picker_finds_its_own_colours_again() {
        for hue in [0., 40., 135., 200., 300.] {
            for shade in [0.2, 0.5, 0.8] {
                let (h, s) = hue_shade(colour(hue, shade));
                assert!((h - hue).abs() < 2. && (s - shade).abs() < 0.02, "{hue} {shade} -> {h} {s}");
            }
        }
        assert_eq!(colour(0., 0.5), 0xd22d2d);
        assert_eq!(colour(0., 0.), colour(360., 0.));
    }
}
