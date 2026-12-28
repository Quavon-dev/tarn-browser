// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub use browser_core::layout::sidebar_open;
use gpui::{Context, Window};
use store::Store;

use crate::browser::{Browser, CommandMode};
use crate::sidebar::SIDEBAR_WIDTH;

/// App-wide appearance and behaviour switches, stored as text in the `settings` table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pref {
    CompactToolbar,
    SidebarToolbar,
    SidebarChats,
    SidebarBookmarks,
    FavoritesEverywhere,
    SmallTiles,
    WideTiles,
    SidebarCards,
    DimSleeping,
    UnreadDots,
    PullRequestGroup,
    HoverCards,
    PagePreviews,
    AutoHideSidebar,
    HideToolbar,
    Gestures,
    ReduceMotion,
    Suggestions,
    SearchShortcuts,
    NewTabStartPage,
    ClosePrevious,
    TearOffTemporary,
    BlockAds,
    BlockTrackers,
    BlockAnnoyances,
    BlockMalware,
    BlockAdult,
    BlockPopups,
    YouTubeAds,
    UpdateChecks,
    NightlyUpdates,
    ExtensionsEverySite,
    ExtensionsBitwarden,
    HistoryText,
    SortDownloads,
    LocalhostFromApps,
    Passwords,
    Passkeys,
    FeatureHints,
    CompactDensity,
    AgentControl,
    AgentProfile,
    AgentTabs,
    AutoPictureInPicture,
    ChromiumNetworkTime,
    ShieldSites,
    MiniWindow,
    OriginalLogo,
    QuickLinks,
    Haptics,
    SiteScripts,
    LocalDevtools,
    SystemScreenshots,
    YtDlp,
    YtDlpAudioOnly,
}

impl Pref {
    pub const ALL: [Pref; 55] = [
        Pref::CompactToolbar,
        Pref::SidebarToolbar,
        Pref::SidebarChats,
        Pref::SidebarBookmarks,
        Pref::FavoritesEverywhere,
        Pref::SmallTiles,
        Pref::WideTiles,
        Pref::SidebarCards,
        Pref::DimSleeping,
        Pref::UnreadDots,
        Pref::PullRequestGroup,
        Pref::HoverCards,
        Pref::PagePreviews,
        Pref::AutoHideSidebar,
        Pref::HideToolbar,
        Pref::Gestures,
        Pref::ReduceMotion,
        Pref::Suggestions,
        Pref::SearchShortcuts,
        Pref::NewTabStartPage,
        Pref::ClosePrevious,
        Pref::TearOffTemporary,
        Pref::BlockAds,
        Pref::BlockTrackers,
        Pref::BlockAnnoyances,
        Pref::BlockMalware,
        Pref::BlockAdult,
        Pref::BlockPopups,
        Pref::YouTubeAds,
        Pref::UpdateChecks,
        Pref::NightlyUpdates,
        Pref::ExtensionsEverySite,
        Pref::ExtensionsBitwarden,
        Pref::HistoryText,
        Pref::SortDownloads,
        Pref::LocalhostFromApps,
        Pref::Passwords,
        Pref::Passkeys,
        Pref::FeatureHints,
        Pref::CompactDensity,
        Pref::AgentControl,
        Pref::AgentProfile,
        Pref::AgentTabs,
        Pref::AutoPictureInPicture,
        Pref::ChromiumNetworkTime,
        Pref::ShieldSites,
        Pref::MiniWindow,
        Pref::OriginalLogo,
        Pref::QuickLinks,
        Pref::Haptics,
        Pref::SiteScripts,
        Pref::LocalDevtools,
        Pref::SystemScreenshots,
        Pref::YtDlp,
        Pref::YtDlpAudioOnly,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Pref::CompactToolbar => browser_core::prefs::COMPACT_TOOLBAR.key,
            Pref::SidebarToolbar => browser_core::prefs::SIDEBAR_TOOLBAR.key,
            Pref::SidebarChats => browser_core::prefs::SIDEBAR_CHATS.key,
            Pref::SidebarBookmarks => browser_core::prefs::SIDEBAR_BOOKMARKS.key,
            Pref::FavoritesEverywhere => browser_core::prefs::FAVORITES_EVERYWHERE.key,
            Pref::SmallTiles => browser_core::prefs::SMALL_TILES.key,
            Pref::WideTiles => browser_core::prefs::WIDE_TILES.key,
            Pref::SidebarCards => browser_core::prefs::SIDEBAR_CARDS.key,
            Pref::DimSleeping => browser_core::prefs::DIM_SLEEPING.key,
            Pref::UnreadDots => browser_core::prefs::UNREAD_DOTS.key,
            Pref::PullRequestGroup => browser_core::prefs::PULL_REQUEST_GROUP.key,
            Pref::HoverCards => browser_core::prefs::HOVER_CARDS.key,
            Pref::PagePreviews => browser_core::prefs::PAGE_PREVIEWS.key,
            Pref::AutoHideSidebar => "auto_hide_sidebar",
            Pref::HideToolbar => browser_core::prefs::HIDE_TOOLBAR.key,
            Pref::Gestures => "gestures",
            Pref::ReduceMotion => "reduce_motion",
            Pref::Suggestions => browser_core::settings::SUGGESTIONS,
            Pref::SearchShortcuts => browser_core::settings::SEARCH_SHORTCUTS,
            Pref::NewTabStartPage => "new_tab_start_page",
            Pref::ClosePrevious => "close_selects_previous",
            Pref::TearOffTemporary => "tear_off_temporary",
            Pref::BlockAds => "block_ads",
            Pref::BlockTrackers => "block_trackers",
            Pref::BlockAnnoyances => "block_annoyances",
            Pref::BlockMalware => "block_malware",
            Pref::BlockAdult => "block_adult",
            Pref::BlockPopups => "block_popups",
            Pref::YouTubeAds => shield::groups::YOUTUBE_SETTING,
            Pref::UpdateChecks => browser_core::onboarding::privacy::UPDATE_CHECKS.key,
            Pref::NightlyUpdates => "nightly_updates",
            Pref::ExtensionsEverySite => "extensions_every_site",
            Pref::ExtensionsBitwarden => "extensions_bitwarden",
            Pref::HistoryText => "history_text",
            Pref::SortDownloads => "sort_downloads",
            Pref::LocalhostFromApps => browser_core::incoming::LOCALHOST_FROM_APPS,
            Pref::Passwords => browser_core::passwords::AUTOFILL.key,
            Pref::Passkeys => browser_core::settings::PASSKEYS,
            Pref::FeatureHints => browser_core::prefs::FEATURE_HINTS.key,
            Pref::CompactDensity => browser_core::prefs::COMPACT.key,
            Pref::AgentControl => browser_core::agent::SETTING,
            Pref::AgentProfile => browser_core::agent::SETTING_PROFILE,
            Pref::AgentTabs => browser_core::agent::SETTING_TABS,
            Pref::AutoPictureInPicture => browser_core::prefs::AUTO_PICTURE_IN_PICTURE.key,
            Pref::ChromiumNetworkTime => browser_core::prefs::CHROMIUM_NETWORK_TIME.key,
            Pref::ShieldSites => browser_core::prefs::SHIELD_SITES.key,
            Pref::MiniWindow => browser_core::prefs::MINI_WINDOW.key,
            Pref::OriginalLogo => browser_core::prefs::ORIGINAL_LOGO.key,
            Pref::QuickLinks => browser_core::quick_links::SHOW.key,
            Pref::Haptics => browser_core::prefs::HAPTICS.key,
            Pref::SiteScripts => browser_core::settings::SITE_SCRIPTS,
            Pref::LocalDevtools => browser_core::devtools::LOCAL_PAGES.key,
            Pref::SystemScreenshots => browser_core::system_screenshots::SHOW.key,
            Pref::YtDlp => browser_core::ytdlp::ENABLED.key,
            Pref::YtDlpAudioOnly => browser_core::ytdlp::AUDIO_ONLY.key,
        }
    }

    /// Every blocking switch is on by default except adult content, which is the user's choice.
    fn default(self) -> bool {
        if self == Pref::Passwords {
            return browser_core::passwords::AUTOFILL.default;
        }
        matches!(
            self,
            Pref::Gestures
                | Pref::SidebarToolbar
                | Pref::SidebarChats
                | Pref::SidebarBookmarks
                | Pref::SidebarCards
                | Pref::UnreadDots
                | Pref::HoverCards
                | Pref::PagePreviews
                | Pref::Suggestions
                | Pref::TearOffTemporary
                | Pref::BlockAds
                | Pref::BlockTrackers
                | Pref::BlockAnnoyances
                | Pref::BlockMalware
                | Pref::BlockPopups
                | Pref::YouTubeAds
                | Pref::UpdateChecks
                | Pref::ExtensionsEverySite
                | Pref::LocalhostFromApps
                | Pref::Passkeys
                | Pref::FeatureHints
                | Pref::AutoPictureInPicture
                | Pref::ShieldSites
                | Pref::MiniWindow
                | Pref::QuickLinks
                | Pref::Haptics
                | Pref::NewTabStartPage
        )
    }

    pub fn blocking(self) -> bool {
        matches!(
            self,
            Pref::BlockAds | Pref::BlockTrackers | Pref::BlockAnnoyances | Pref::BlockMalware | Pref::BlockAdult | Pref::BlockPopups | Pref::YouTubeAds
        )
    }
}

/// Enum-valued settings, stored by option name so reordering options keeps choices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Accent,
    LiveTabs,
    SleepAfter,
    ArchiveAfter,
}

pub use browser_core::settings::{LIVE_TABS, live_tabs, option_index, sleep_after};
const SIDEBAR_WIDTH_SETTING: &str = "sidebar_width";
pub const SIDEBAR_MIN_WIDTH: f32 = 200.;
pub const SIDEBAR_MAX_WIDTH: f32 = 420.;

pub fn clamp_sidebar_width(width: f32) -> f32 {
    if width.is_finite() { width.round().clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH) } else { SIDEBAR_WIDTH }
}

pub fn sidebar_width(store: &Store) -> f32 {
    store.setting(SIDEBAR_WIDTH_SETTING).ok().flatten().and_then(|w| w.parse().ok()).map_or(SIDEBAR_WIDTH, clamp_sidebar_width)
}

/// How long an unused tab stays open, in milliseconds; `None` keeps tabs open.
pub fn archive_after(store: &Store) -> Option<i64> {
    browser_core::closed::archive_after(store)
}

impl Choice {
    pub fn options(self) -> Vec<&'static str> {
        match self {
            Choice::Accent => std::iter::once(THEME_ACCENT).chain(ui::theme::ACCENTS.iter().map(|(name, _)| *name)).collect(),
            Choice::LiveTabs => LIVE_TABS.to_vec(),
            Choice::SleepAfter => browser_core::settings::sleep_after_options(),
            Choice::ArchiveAfter => browser_core::closed::ARCHIVE_AFTER.iter().map(|(name, _)| *name).collect(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Choice::Accent => "accent",
            Choice::LiveTabs => browser_core::settings::LIVE_TABS_KEY,
            Choice::SleepAfter => browser_core::settings::SLEEP_AFTER_KEY,
            Choice::ArchiveAfter => browser_core::closed::ARCHIVE_AFTER_SETTING,
        }
    }

    fn default(self) -> usize {
        match self {
            Choice::Accent | Choice::ArchiveAfter => 0,
            Choice::LiveTabs => browser_core::settings::LIVE_TABS_DEFAULT,
            Choice::SleepAfter => browser_core::settings::SLEEP_AFTER_DEFAULT,
        }
    }

    pub fn load(self, store: &Store) -> usize {
        browser_core::settings::choice(store, self.key(), &self.options(), self.default())
    }
}

/// The accent choice that keeps the theme's own accent.
pub const THEME_ACCENT: &str = "Theme";

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Prefs(u64);

impl Prefs {
    pub fn load(store: &Store) -> Self {
        Pref::ALL.into_iter().fold(Prefs(0), |prefs, pref| {
            let on = match store.setting(pref.key()).ok().flatten().as_deref() {
                Some("on") => true,
                Some("off") => false,
                _ if pref == Pref::SidebarToolbar => browser_core::prefs::SIDEBAR_TOOLBAR.on(store),
                _ => pref.default(),
            };
            prefs.with(pref, on)
        })
    }

    pub fn get(self, pref: Pref) -> bool {
        self.0 & (1 << pref as u64) != 0
    }

    fn with(self, pref: Pref, on: bool) -> Self {
        if on { Prefs(self.0 | 1 << pref as u64) } else { Prefs(self.0 & !(1 << pref as u64)) }
    }
}

impl crate::shared::AppCore {
    pub fn pref(&self, pref: Pref) -> bool {
        self.prefs.get().get(pref) || (pref == Pref::ReduceMotion && engine::reduce_motion())
    }

    /// Whether the updater checks for updates on its own; Chromium may be the default engine only then.
    pub fn update_checks(&self) -> bool {
        self.updater.is_some() && self.pref(Pref::UpdateChecks)
    }

    /// Chromium may be the default engine; local builds allow it without an updater.
    pub fn chromium_allowed(&self) -> bool {
        self.update_checks() || browser_core::staleness::LOCAL_BUILD
    }

    /// Chromium's staleness gate follows the switch; local builds keep it on without an updater.
    pub(crate) fn set_update_checks(&self, on: bool) {
        let mut updates = self.updates.get();
        updates.checks_on = on || browser_core::staleness::LOCAL_BUILD;
        self.updates.set(updates);
    }
}

impl Browser {
    pub fn pref(&self, pref: Pref) -> bool {
        self.core.pref(pref)
    }

    pub fn set_pref(&mut self, pref: Pref, on: bool, cx: &mut Context<Self>) {
        let saved = match pref {
            Pref::ShieldSites => {
                crate::shield_card::touch();
                self.core.set_shield_sites(on)
            }
            _ => self.core.disk.set_setting(pref.key(), if on { "on" } else { "off" }).is_ok(),
        };
        if saved {
            self.core.prefs.set(self.core.prefs.get().with(pref, on));
            if pref == Pref::ReduceMotion {
                ui::motion::set_reduced(self.pref(Pref::ReduceMotion));
            }
            if pref == Pref::Gestures {
                #[cfg(windows)]
                engine::set_swipe_navigation(on);
            }
            if pref == Pref::OriginalLogo {
                crate::shared::show_logo(on);
                cx.refresh_windows();
            }
            if pref == Pref::LocalDevtools {
                self.sync_all_inspectable();
                crate::shared::others(cx, |b, _, _| b.sync_all_inspectable());
            }
            if pref == Pref::AgentControl {
                crate::agent::set_enabled(on, cx);
            }
            #[cfg(any(feature = "chromium", windows))]
            if matches!(pref, Pref::ChromiumNetworkTime | Pref::Passkeys) {
                crate::shared::chromium_start_prefs(self.core.prefs.get());
            }
            if matches!(pref, Pref::AgentProfile | Pref::AgentTabs) {
                crate::agent::recheck(cx);
            }
            if matches!(pref, Pref::Gestures | Pref::Passkeys | Pref::Passwords) {
                self.apply_view_prefs(cx);
                crate::shared::others(cx, |b, _, cx| b.apply_view_prefs(cx));
            }
            if let (Pref::UpdateChecks, Some(updater)) = (pref, &self.core.updater) {
                updater.set_automatic(on);
                self.core.set_update_checks(on);
                #[cfg(feature = "chromium")]
                crate::shared::check_chromium(cx);
                if !self.core.chromium_allowed() && self.core.default_web_engine.get() == store::WebEngine::Chromium {
                    self.core.disk.set_setting(browser_core::site::DEFAULT_WEB_ENGINE, store::WebEngine::WebKit.as_str()).ok();
                    self.core.default_web_engine.set(store::WebEngine::WebKit);
                }
            }
            if let (Pref::NightlyUpdates, Some(updater)) = (pref, &self.core.updater) {
                updater.set_nightly(on);
            }
            if matches!(pref, Pref::PullRequestGroup | Pref::FavoritesEverywhere) {
                self.reload_space();
                crate::shared::others(cx, |b, _, _| b.reload_space());
            }
            if pref == Pref::AutoHideSidebar {
                self.set_sidebar_open(!on, cx);
                crate::shared::others(cx, |b, _, cx| b.set_sidebar_open(!on, cx));
            }
            if pref == Pref::HistoryText && !on {
                self.core.disk.clear_history_text().ok();
                self.forget_text_matches();
                crate::shared::others(cx, |b, _, _| b.forget_text_matches());
            }
            if pref.blocking() {
                self.blocking_changed(pref, cx);
            }
            if pref == Pref::SearchShortcuts {
                self.refresh_open_suggestions(cx);
                crate::shared::others(cx, |b, _, cx| b.refresh_open_suggestions(cx));
            }
            if pref == Pref::SortDownloads {
                self.core.profiles.borrow().values().for_each(|rt| rt.stores().for_each(|data| data.set_sort_downloads(on)));
            }
            if pref == Pref::ExtensionsEverySite {
                let profiles: Vec<_> = self.core.profiles.borrow().keys().filter(|(private, _)| !private).map(|(_, id)| *id).collect();
                for id in &profiles {
                    self.core.apply_extensions(false, *id);
                    crate::tarn_ext::apply_rules(&self.core, *id);
                }
                cx.defer(move |cx| {
                    crate::shared::each(cx, |b, window, cx| profiles.iter().for_each(|id| b.restart_views_here(false, *id, None, false, window, cx)));
                });
            }
            if pref == Pref::SiteScripts {
                let profiles: Vec<_> = self.core.profiles.borrow().keys().filter(|(private, _)| !private).map(|(_, id)| *id).collect();
                let changed: Vec<_> = profiles.into_iter().filter(|id| crate::site_settings::apply_site_scripts(&self.core, false, *id)).collect();
                let hosts = browser_core::settings::enabled_site_script_hosts(&self.core.disk);
                cx.defer(move |cx| {
                    crate::shared::each(cx, |b, window, cx| {
                        for id in &changed {
                            hosts.iter().for_each(|host| b.restart_views_here(false, *id, Some(host), false, window, cx));
                        }
                        if !on {
                            let profiles: Vec<_> = changed.iter().map(|id| (false, *id)).collect();
                            b.restart_views_of(&profiles, true, window, cx);
                        }
                    });
                });
            }
            if pref == Pref::ExtensionsBitwarden {
                let profiles: Vec<_> = self.core.profiles.borrow().keys().filter(|(private, _)| !private).map(|(_, id)| *id).collect();
                for id in profiles {
                    self.core.apply_extensions(false, id);
                }
            }
            cx.refresh_windows();
        } else {
            self.show_toast_as(browser_core::toast::Tone::Warning, browser_core::prefs::not_saved(pref.key()), None, cx);
        }
    }

    pub fn set_sidebar_width(&mut self, width: f32, save: bool, cx: &mut Context<Self>) {
        self.sidebar_width = clamp_sidebar_width(width);
        self.layout_changed();
        if save {
            self.core.disk.set_setting(SIDEBAR_WIDTH_SETTING, &self.sidebar_width.to_string()).ok();
        }
        cx.notify();
    }

    /// Shows or hides the sidebar with its slide, from wherever a slide still running stands; the
    /// guarded buttons wait until it has ended.
    pub(crate) fn slide_sidebar(&mut self, open: bool) {
        if self.sidebar_open != open {
            self.sidebar_from = self.sidebar_shown();
            self.sidebar_held.borrow_mut().clear();
            self.sidebar_toggled = Some(std::time::Instant::now());
            self.layout_moving(if self.pref(Pref::ReduceMotion) { std::time::Duration::ZERO } else { ui::motion::SLIDE });
        }
        self.sidebar_open = open;
    }

    /// Saves whether the sidebar is open; a window with tabs on top keeps it hidden.
    pub fn set_sidebar_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.tab_placement == browser_core::layout::TabPlacement::Side {
            self.slide_sidebar(open);
        }
        browser_core::layout::save_sidebar(&self.core.disk, open).ok();
        self.close_peek(cx);
        self.hide_hover_card(cx);
        cx.notify();
    }

    /// The most recent tabs stay awake.
    fn set_live_tabs(&mut self, max: usize, cx: &mut Context<Self>) {
        let typed_in = &self.typed_in;
        for key in self.model.lifecycle.set_max_live_sparing(max, |_| false, |k| typed_in.contains(&k)) {
            self.sleep_unless_playing(key, cx);
        }
    }

    /// The floating sidebar steps aside and the field takes the keyboard, on the start page too.
    pub fn new_tab_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let committed = self.model.active.and_then(|k| self.tab_url(k)).unwrap_or_default();
        let pending = self.model.active.and_then(|k| self.pages.get(&k)?.retry.as_ref().map(|u| u.to_string()));
        if self.model.new_tab_reuses(&committed, pending.as_deref(), &self.splits).is_none() {
            return self.start_page(self.pref(Pref::NewTabStartPage), window, cx);
        }
        self.open_command(CommandMode::Current, window, cx);
        self.command.update(cx, |input, cx| input.set_text(String::new(), cx));
        if self.peek.window.is_some() {
            self.close_peek(cx);
        }
    }

    pub(crate) fn start_page(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let replaced = self.model.active.filter(|_| replace && !self.overlay_open() && !self.inline_editing());
        if replaced.is_some() {
            if let Some(view) = self.active_view() {
                view.set_visible(false);
            }
            self.model.active = None;
        }
        // Before the sidebar closes, so a click in it still hands the field to the main window.
        self.open_command(CommandMode::NewTab, window, cx);
        if replaced.is_some() {
            self.launcher_from = replaced;
        }
        if self.peek.window.is_some() {
            self.close_peek(cx);
        }
    }

    pub fn choice(&self, choice: Choice) -> usize {
        choice.load(&self.core.disk)
    }

    pub fn set_choice(&mut self, choice: Choice, ix: usize, cx: &mut Context<Self>) {
        let Some(name) = choice.options().get(ix).copied() else { return };
        let was_never = sleep_after(&self.core.disk).is_none();
        if self.core.disk.set_setting(choice.key(), name).is_err() {
            return;
        }
        match choice {
            Choice::Accent => crate::themes::apply(&self.core, crate::themes::system_light(cx)),
            Choice::LiveTabs => {
                let max = live_tabs(&self.core.disk);
                self.set_live_tabs(max, cx);
                crate::shared::others(cx, |b, _, cx| b.set_live_tabs(max, cx));
            }
            Choice::SleepAfter => {
                // Idle times keep counting under Never for the heavy marker; turning sleep on starts them afresh.
                if was_never && sleep_after(&self.core.disk).is_some() {
                    let now = std::time::Instant::now();
                    self.seen.values_mut().for_each(|seen| *seen = now);
                }
                self.sleep_idle_tabs(cx);
            }
            Choice::ArchiveAfter => {
                self.archive_unused_tabs(cx);
            }
        }
        cx.refresh_windows();
    }
}

#[test]
fn every_pref_has_its_own_bit() {
    for pref in Pref::ALL {
        let on = Prefs::default().with(pref, true);
        assert!(on.get(pref) && Pref::ALL.iter().filter(|p| on.get(**p)).count() == 1, "{pref:?}");
    }
}

#[test]
fn prefs_default_and_roundtrip() {
    let store = Store::open_in_memory().unwrap();
    let prefs = Prefs::load(&store);
    assert!(prefs.get(Pref::Gestures) && !prefs.get(Pref::CompactToolbar) && prefs.get(Pref::SidebarToolbar));
    assert!(prefs.get(Pref::BlockAds) && prefs.get(Pref::BlockMalware) && prefs.get(Pref::YouTubeAds) && !prefs.get(Pref::BlockAdult));
    assert!(prefs.get(Pref::UpdateChecks) && !prefs.get(Pref::HistoryText) && !prefs.get(Pref::SortDownloads));
    assert!(!prefs.get(Pref::ExtensionsBitwarden) && !prefs.get(Pref::SearchShortcuts) && !prefs.get(Pref::SiteScripts));
    {
        assert_eq!(prefs.get(Pref::Passwords), browser_core::passwords::AUTOFILL.default);
        assert!(!prefs.get(Pref::Passwords));
        store.set_setting(Pref::Passwords.key(), "on").unwrap();
        assert!(Prefs::load(&store).get(Pref::Passwords));
        store.set_setting(Pref::Passwords.key(), "off").unwrap();
        assert!(!Prefs::load(&store).get(Pref::Passwords));
    }
    assert_eq!(prefs.get(Pref::Passkeys), browser_core::settings::passkeys(&store), "the switch is the setting every client reads");
    store.set_setting(Pref::Passkeys.key(), "off").unwrap();
    assert!(!Prefs::load(&store).get(Pref::Passkeys) && !browser_core::settings::passkeys(&store));
    store.set_setting(Pref::Gestures.key(), "off").unwrap();
    store.set_setting(Pref::CompactToolbar.key(), "on").unwrap();
    let prefs = Prefs::load(&store);
    assert!(!prefs.get(Pref::SidebarToolbar), "an earlier toolbar choice stays");
    assert!(!prefs.get(Pref::Gestures) && prefs.get(Pref::CompactToolbar));
}

#[test]
fn sidebar_state_persists() {
    use browser_core::layout::SIDEBAR_SETTING;
    let store = Store::open_in_memory().unwrap();
    assert!(sidebar_open(&store));
    store.set_setting(SIDEBAR_SETTING, "off").unwrap();
    assert!(!sidebar_open(&store));
    store.set_setting(SIDEBAR_SETTING, "on").unwrap();
    assert!(sidebar_open(&store));
}

#[test]
fn choices_default_and_ignore_unknown_values() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(live_tabs(&store), 10);
    store.set_setting(Choice::LiveTabs.key(), "16").unwrap();
    assert_eq!(live_tabs(&store), 16);
    store.set_setting(Choice::LiveTabs.key(), "999").unwrap();
    assert_eq!(live_tabs(&store), 10);
    assert_eq!(Choice::Accent.options()[Choice::Accent.load(&store)], THEME_ACCENT, "the theme's accent by default");
    store.set_setting(Choice::Accent.key(), "Green").unwrap();
    assert_eq!(Choice::Accent.options()[Choice::Accent.load(&store)], "Green", "a saved accent keeps its colour");
    store.set_setting(Choice::Accent.key(), "Tarn").unwrap();
    assert_eq!(ui::theme::ACCENTS[Choice::Accent.load(&store) - 1].0, "Tarn");
}

#[test]
fn sidebar_width_is_clamped_and_persists() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(sidebar_width(&store), SIDEBAR_WIDTH);
    assert_eq!(clamp_sidebar_width(120.), SIDEBAR_MIN_WIDTH);
    assert_eq!(clamp_sidebar_width(900.), SIDEBAR_MAX_WIDTH);
    assert_eq!(clamp_sidebar_width(f32::NAN), SIDEBAR_WIDTH);
    store.set_setting(SIDEBAR_WIDTH_SETTING, &clamp_sidebar_width(311.6).to_string()).unwrap();
    assert_eq!(sidebar_width(&store), 312.);
    store.set_setting(SIDEBAR_WIDTH_SETTING, "5000").unwrap();
    assert_eq!(sidebar_width(&store), SIDEBAR_MAX_WIDTH);
    store.set_setting(SIDEBAR_WIDTH_SETTING, "wide").unwrap();
    assert_eq!(sidebar_width(&store), SIDEBAR_WIDTH);
}

#[test]
fn background_tabs_sleep_after_half_an_hour_by_default() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(sleep_after(&store), Some(std::time::Duration::from_secs(1_800)));
    store.set_setting(Choice::SleepAfter.key(), "Never").unwrap();
    assert_eq!(sleep_after(&store), None);
}

#[test]
fn archiving_is_off_by_default() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(archive_after(&store), None);
    store.set_setting(Choice::ArchiveAfter.key(), "1 day").unwrap();
    assert_eq!(archive_after(&store), Some(24 * 3_600_000));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_every_site_switch_is_the_setting_every_client_reads() {
        assert_eq!(Pref::ExtensionsEverySite.key(), browser_core::extensions::EVERY_SITE_SETTING);
        assert_eq!(Pref::ExtensionsEverySite.default(), browser_core::extensions::every_site_setting(None));
        assert!(!browser_core::extensions::every_site_setting(Some("off")));
        assert!(browser_core::extensions::every_site_setting(Some("on")));
    }

    #[test]
    fn the_shared_switches_and_accent_are_the_settings_every_client_reads() {
        use browser_core::prefs;
        for (pref, switch) in [
            (Pref::Gestures, prefs::GESTURES),
            (Pref::ReduceMotion, prefs::REDUCE_MOTION),
            (Pref::NewTabStartPage, prefs::NEW_TAB_START_PAGE),
            (Pref::ClosePrevious, prefs::CLOSE_SELECTS_PREVIOUS),
            (Pref::TearOffTemporary, prefs::TEAR_OFF_TEMPORARY),
            (Pref::FeatureHints, prefs::FEATURE_HINTS),
            (Pref::CompactDensity, prefs::COMPACT),
            (Pref::AutoPictureInPicture, prefs::AUTO_PICTURE_IN_PICTURE),
            (Pref::HoverCards, prefs::HOVER_CARDS),
            (Pref::CompactToolbar, prefs::COMPACT_TOOLBAR),
            (Pref::SidebarToolbar, prefs::SIDEBAR_TOOLBAR),
            (Pref::HideToolbar, prefs::HIDE_TOOLBAR),
            (Pref::SidebarChats, prefs::SIDEBAR_CHATS),
            (Pref::SidebarBookmarks, prefs::SIDEBAR_BOOKMARKS),
            (Pref::FavoritesEverywhere, prefs::FAVORITES_EVERYWHERE),
            (Pref::SmallTiles, prefs::SMALL_TILES),
            (Pref::WideTiles, prefs::WIDE_TILES),
            (Pref::SidebarCards, prefs::SIDEBAR_CARDS),
            (Pref::DimSleeping, prefs::DIM_SLEEPING),
            (Pref::UnreadDots, prefs::UNREAD_DOTS),
            (Pref::PullRequestGroup, prefs::PULL_REQUEST_GROUP),
            (Pref::PagePreviews, prefs::PAGE_PREVIEWS),
            (Pref::ChromiumNetworkTime, prefs::CHROMIUM_NETWORK_TIME),
            (Pref::ShieldSites, prefs::SHIELD_SITES),
            (Pref::MiniWindow, prefs::MINI_WINDOW),
            (Pref::OriginalLogo, prefs::ORIGINAL_LOGO),
            (Pref::QuickLinks, browser_core::quick_links::SHOW),
            (Pref::Haptics, prefs::HAPTICS),
            (Pref::LocalDevtools, browser_core::devtools::LOCAL_PAGES),
            (Pref::SystemScreenshots, browser_core::system_screenshots::SHOW),
            (Pref::YtDlp, browser_core::ytdlp::ENABLED),
            (Pref::YtDlpAudioOnly, browser_core::ytdlp::AUDIO_ONLY),
        ] {
            assert_eq!((pref.key(), pref.default()), (switch.key, switch.default), "{pref:?}");
        }
        let store = Store::open_in_memory().unwrap();
        assert_eq!((Choice::Accent.key(), THEME_ACCENT), (prefs::ACCENT, prefs::THEME_ACCENT));
        for ix in 0..Choice::Accent.options().len() {
            store.set_setting(Choice::Accent.key(), Choice::Accent.options()[ix]).unwrap();
            assert_eq!(prefs::accent_choice(&store), ix);
        }
    }
}
