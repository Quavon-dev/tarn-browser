// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use store::Store;

use crate::theme::Tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub key: &'static str,
    pub default: bool,
}

pub const GESTURES: Switch = Switch { key: "gestures", default: true };
pub const REDUCE_MOTION: Switch = Switch { key: "reduce_motion", default: false };
/// Touch clients play a haptic for taps, toggles, closed tabs, copies and rejected addresses.
pub const HAPTICS: Switch = Switch { key: "haptics", default: true };
pub const NEW_TAB_START_PAGE: Switch = Switch { key: "new_tab_start_page", default: false };
pub const CLOSE_SELECTS_PREVIOUS: Switch = Switch { key: "close_selects_previous", default: false };
pub const TEAR_OFF_TEMPORARY: Switch = Switch { key: "tear_off_temporary", default: true };
/// A playing video moves into Picture in Picture when its tab leaves the screen, and back after.
pub const AUTO_PICTURE_IN_PICTURE: Switch = Switch { key: "auto_picture_in_picture", default: true };
/// Settings' switch for the toasts that name a command's shortcut (`hints`), on every client.
pub const FEATURE_HINTS: Switch = Switch { key: "feature_hints", default: true };
/// Settings' Appearance switch for compact density: tighter sidebar and tab strip rows on every client.
pub const COMPACT: Switch = Switch { key: "compact_density", default: false };
/// A card with the tab's title while the pointer rests on a tab, on every client.
pub const HOVER_CARDS: Switch = Switch { key: "tab_hover_cards", default: true };
/// The card also shows a snapshot of an awake tab's page, kept in memory while the pointer rests.
pub const PAGE_PREVIEWS: Switch = Switch { key: "tab_page_previews", default: true };
/// Chromium may check the time with Google (`clients2.google.com`) when it starts; off by default.
pub const CHROMIUM_NETWORK_TIME: Switch = Switch { key: "chromium_network_time", default: false };
/// A link from another app opens in a small window of its own, from which Open in Tarn moves it
/// into a tab; off opens it in a new tab, as before.
pub const MINI_WINDOW: Switch = Switch { key: "app_links_mini_window", default: true };
pub const MINI_WINDOW_CHOICES: [&str; 2] = ["Mini Window", "New Tab"];
pub const MINI_WINDOW_NOTE: (&str, &str) = (
    "A small window shows a link from mail, a chat or another app; Open in Tarn moves it into a tab.",
    "Several links at once open as tabs. The page opens in the space it would open in as a tab, with that space's Shield and privacy.",
);
/// The app's mark: Tarn's own by default, or the original one, in the app and as its icon wherever
/// the platform lets a running app choose it.
pub const ORIGINAL_LOGO: Switch = Switch { key: "original_logo", default: false };
pub const LOGO_CHOICES: [&str; 2] = ["Tarn", "Original"];
pub const LOGO_NOTE: &str = "The mark on the start page and in setup, and the app's icon wherever the system lets Tarn change it.";
/// A loopback link from another app opens as typed (`incoming::app_link`), on every client that
/// receives links.
pub const LOCALHOST_FROM_APPS: Switch = Switch { key: crate::incoming::LOCALHOST_FROM_APPS, default: true };
/// The same switch on iOS and Android, off until the user turns it on: there any installed app
/// can hand Tarn a link, not only a terminal or editor the user runs.
pub const LOCALHOST_FROM_APPS_MOBILE: Switch = Switch { default: false, ..LOCALHOST_FROM_APPS };
pub const COMPACT_NOTE: &str = "Shorter rows and gaps in the sidebar and the tab strip.";

/// The address field in a slimmer bar, for the Classic and Compact toolbar choice.
pub const COMPACT_TOOLBAR: Switch = Switch { key: "compact_toolbar", default: false };
/// Back, Forward, Reload and the address field at the top of the sidebar.
pub const SIDEBAR_TOOLBAR: Switch = Switch { key: "sidebar_toolbar", default: true };
/// The profile's latest assistant chats under the pinned sites.
pub const SIDEBAR_CHATS: Switch = Switch { key: "sidebar_chats", default: true };
/// The profile's bookmarks in the sidebar, folded until opened.
pub const SIDEBAR_BOOKMARKS: Switch = Switch { key: "sidebar_bookmarks", default: true };
/// The compact row of pinned sites in place of square or wide tiles.
pub const SMALL_TILES: Switch = Switch { key: "sidebar_small_tiles", default: false };
/// Wide, short pinned tiles in place of square ones.
pub const WIDE_TILES: Switch = Switch { key: "sidebar_wide_tiles", default: false };
/// Groups and folders as cards; off keeps the classic coloured badges.
pub const SIDEBAR_CARDS: Switch = Switch { key: "sidebar_cards", default: true };
/// Sleeping tabs greyed out with a moon.
pub const DIM_SLEEPING: Switch = Switch { key: "sidebar_dim_sleeping", default: false };
/// A dot on a tab that retitled itself in the background.
pub const UNREAD_DOTS: Switch = Switch { key: "sidebar_unread_dots", default: true };
pub const PULL_REQUEST_GROUP: Switch = Switch { key: "sidebar_pull_request_group", default: false };

/// The shape of the pinned tiles, kept in `SMALL_TILES` and `WIDE_TILES`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileShape {
    #[default]
    Square,
    Wide,
    Compact,
}

impl TileShape {
    pub const ALL: [TileShape; 3] = [TileShape::Square, TileShape::Wide, TileShape::Compact];
    pub const NAMES: [&'static str; 3] = ["Square", "Wide", "Compact"];
    pub const NOTE: &'static str = "The tiles at the top of the sidebar: square, wide and short, or a compact row that fits more.";

    pub fn new(small: bool, wide: bool) -> TileShape {
        match (small, wide) {
            (true, _) => TileShape::Compact,
            (false, true) => TileShape::Wide,
            (false, false) => TileShape::Square,
        }
    }

    pub fn from_index(ix: usize) -> TileShape {
        TileShape::ALL.get(ix).copied().unwrap_or_default()
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn switches(self) -> [(Switch, bool); 2] {
        [(SMALL_TILES, self == TileShape::Compact), (WIDE_TILES, self == TileShape::Wide)]
    }

    pub fn min_width(self) -> f32 {
        if self == TileShape::Compact { crate::tabs::SMALL_TILE_MIN_WIDTH } else { crate::tabs::TILE_MIN_WIDTH }
    }

    /// The height of tiles in a row whose full columns are `side` wide, so fewer tiles than fit
    /// a row grow wider but never taller.
    pub fn height(self, side: f32) -> f32 {
        match self {
            TileShape::Square => side,
            TileShape::Wide => (side * 0.72).round(),
            TileShape::Compact => 34.,
        }
    }

    pub fn glyph(self) -> f32 {
        if self == TileShape::Compact { 16. } else { 20. }
    }
}

pub const SHIELD_SITES: Switch = Switch { key: store::SHIELD_SITES, default: true };

pub fn set_switch(store: &Store, switch: Switch, on: bool) -> bool {
    if switch == SHIELD_SITES { set_shield_sites(store, on) } else { switch.set(store, on) }
}

pub fn set_shield_sites(store: &Store, on: bool) -> bool {
    (on || store.clear_shield_sites().is_ok()) && SHIELD_SITES.set(store, on)
}

/// What a switch reads with nothing stored. The sidebar is the same with every toolbar, so only
/// the toolbar choice carries over: someone who picked the Classic or Compact toolbar before the
/// sidebar toolbar existed keeps it; every other switch starts at its default.
pub fn stored_default(store: &Store, switch: Switch) -> bool {
    let stored = |s: Switch| store.setting(s.key).ok().flatten().is_some();
    if switch == SIDEBAR_TOOLBAR && stored(COMPACT_TOOLBAR) { false } else { switch.default }
}

impl Switch {
    /// With nothing stored, `stored_default`.
    pub fn on(self, store: &Store) -> bool {
        match store.setting(self.key).ok().flatten().as_deref() {
            Some("on") => true,
            Some("off") => false,
            _ => stored_default(store, self),
        }
    }

    pub fn set(self, store: &Store, on: bool) -> bool {
        store.set_setting(self.key, if on { "on" } else { "off" }).is_ok()
    }
}

pub const ACCENT: &str = "accent";
pub const THEME_ACCENT: &str = "Theme";

pub const ACCENTS: [(&str, u32); 9] = [
    ("Tarn", 0x1f75b0),
    ("Blue", 0x0a7aff),
    ("Purple", 0xa550a7),
    ("Pink", 0xf74f9e),
    ("Red", 0xff5257),
    ("Orange", 0xf7821b),
    ("Yellow", 0xd9a400),
    ("Green", 0x62ba46),
    ("Graphite", 0x8c8c8c),
];

pub fn accent_choice(store: &Store) -> usize {
    let stored = store.setting(ACCENT).ok().flatten();
    ACCENTS.iter().position(|(name, _)| Some(*name) == stored.as_deref()).map_or(0, |ix| ix + 1)
}

pub fn set_accent_choice(store: &Store, choice: usize) -> bool {
    let name = match choice.checked_sub(1) {
        None => THEME_ACCENT,
        Some(ix) => match ACCENTS.get(ix) {
            Some((name, _)) => name,
            None => return false,
        },
    };
    store.set_setting(ACCENT, name).is_ok()
}

pub fn accent(store: &Store) -> Option<u32> {
    accent_choice(store).checked_sub(1).map(|ix| ACCENTS[ix].1)
}

pub fn accented(tokens: Tokens, store: &Store) -> Tokens {
    match accent(store) {
        Some(color) => tokens.with_accent(color),
        None => tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_earlier_toolbar_choice_carries_over() {
        let store = Store::open_in_memory().unwrap();
        assert!(SIDEBAR_TOOLBAR.on(&store) && SIDEBAR_CARDS.on(&store), "a new install gets the toolbar in the sidebar");
        store.set_setting(COMPACT_TOOLBAR.key, "off").unwrap();
        assert!(!SIDEBAR_TOOLBAR.on(&store), "someone who picked a toolbar before keeps it");
        assert!(SIDEBAR_CARDS.on(&store) && SIDEBAR_CHATS.on(&store), "the sidebar is the same with every toolbar");
        assert_eq!(stored_default(&store, GESTURES), GESTURES.default);
    }

    #[test]
    fn switches_read_their_default_until_set() {
        let store = Store::open_in_memory().unwrap();
        assert!(GESTURES.on(&store) && !REDUCE_MOTION.on(&store) && !NEW_TAB_START_PAGE.on(&store) && !CLOSE_SELECTS_PREVIOUS.on(&store));
        assert!(TEAR_OFF_TEMPORARY.on(&store) && !COMPACT.on(&store) && HAPTICS.on(&store));
        assert!(HAPTICS.set(&store, false) && !HAPTICS.on(&store));
        assert!(!ORIGINAL_LOGO.on(&store), "Tarn's own mark until the user picks the original");
        assert!(GESTURES.set(&store, false) && CLOSE_SELECTS_PREVIOUS.set(&store, true));
        assert!(!GESTURES.on(&store) && CLOSE_SELECTS_PREVIOUS.on(&store));
        assert_eq!(store.setting("close_selects_previous").unwrap().as_deref(), Some("on"));
        store.set_setting(REDUCE_MOTION.key, "maybe").unwrap();
        assert!(!REDUCE_MOTION.on(&store), "an unknown value reads as the default");
    }

    #[test]
    fn pinned_tiles_are_square_until_another_shape_is_picked() {
        let store = Store::open_in_memory().unwrap();
        let shape = || TileShape::new(SMALL_TILES.on(&store), WIDE_TILES.on(&store));
        assert_eq!(shape(), TileShape::Square);
        assert_eq!(TileShape::Square.height(53.), 53.);
        for ix in 0..TileShape::NAMES.len() {
            TileShape::from_index(ix).switches().into_iter().for_each(|(switch, on)| {
                switch.set(&store, on);
            });
            assert_eq!(shape().index(), ix);
        }
        assert_eq!((TileShape::Wide.height(53.), TileShape::Compact.height(53.)), (38., 34.));
        assert_eq!(TileShape::new(true, true), TileShape::Compact, "compact, the older switch, wins");
    }

    #[test]
    fn a_picked_accent_moves_a_selection_taken_from_the_theme_accent() {
        let store = Store::open_in_memory().unwrap();
        let css = ":root { --tarn-accent: #202020; --tarn-sidebar: #626262; --tarn-backdrop: #626262; --tarn-text: #ffffff; --tarn-space-label: #ffffff; \
                   --tarn-muted: #ffffff; --tarn-faint: #ffffff; }";
        let theme = crate::theme::parse(css, crate::theme::Source::Yours).unwrap().tokens;
        assert_eq!(theme.selected, crate::theme::accent_selection(theme.accent));
        store.set_setting(ACCENT, "Yellow").unwrap();
        assert_eq!(accented(theme, &store).selected, theme.selected, "white text cannot be read on a yellow selection here");
        store.set_setting(ACCENT, "Purple").unwrap();
        assert_eq!(accented(theme, &store).selected, crate::theme::accent_selection(0xa550a7ff));
    }

    #[test]
    fn the_accent_is_stored_by_name_and_tints_only_the_accent() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!((accent_choice(&store), accent(&store)), (0, None));
        assert_eq!(accented(Tokens::DARK, &store), Tokens::DARK);
        assert!(set_accent_choice(&store, 2));
        assert_eq!(store.setting(ACCENT).unwrap().as_deref(), Some("Blue"));
        assert_eq!((accent_choice(&store), accent(&store)), (2, Some(0x0a7aff)));
        let tinted = accented(Tokens::DARK, &store);
        assert_eq!(tinted.accent, 0x0a7affff);
        assert_eq!(Tokens { accent: Tokens::DARK.accent, ..tinted }, Tokens::DARK);
        assert!(!set_accent_choice(&store, ACCENTS.len() + 1), "past the last accent");
        assert_eq!(accent_choice(&store), 2);
        assert!(set_accent_choice(&store, 0));
        assert_eq!((store.setting(ACCENT).unwrap().as_deref(), accent(&store)), (Some(THEME_ACCENT), None));
        store.set_setting(ACCENT, "Teal").unwrap();
        assert_eq!(accent_choice(&store), 0, "an unknown name keeps the theme's");
    }
}
