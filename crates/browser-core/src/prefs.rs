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
/// Touch clients and haptic trackpads play a haptic for taps, toggles, closed tabs, copies and rejected addresses.
pub const HAPTICS: Switch = Switch { key: "haptics", default: true };
/// Off on phones and tablets: + opens the address field over the page there.
pub const NEW_TAB_START_PAGE: Switch = Switch { key: "new_tab_start_page", default: !cfg!(any(target_os = "ios", target_os = "android")) };
pub const CLOSE_SELECTS_PREVIOUS: Switch = Switch { key: "close_selects_previous", default: false };
pub const TEAR_OFF_TEMPORARY: Switch = Switch { key: "tear_off_temporary", default: true };
/// A playing video moves into Picture in Picture when its tab leaves the screen, and back after.
pub const AUTO_PICTURE_IN_PICTURE: Switch = Switch { key: "auto_picture_in_picture", default: true };
/// Settings' switch for the toasts that name a command's shortcut (`hints`), on every client.
pub const FEATURE_HINTS: Switch = Switch { key: "feature_hints", default: true };
/// Settings' Appearance switch for compact density: tighter sidebar and tab strip rows on every client.
pub const COMPACT: Switch = Switch { key: "compact_density", default: false };
/// On a phone: the tab overview shows one wide card per row instead of a grid.
pub const TAB_CARDS: Switch = Switch { key: "phone_tab_cards", default: false };
/// On a phone: a wide New Tab button takes the address's place in the bar, the address sits above it.
pub const PLUS_BAR: Switch = Switch { key: "phone_plus_bar", default: false };
/// On a phone: the bar's menu and tabs buttons change sides.
pub const LEFT_HANDED: Switch = Switch { key: "phone_left_handed", default: false };
/// On a phone: the bar shrinks to the address while a page scrolls down.
pub const SHRINK_BAR: Switch = Switch { key: "phone_shrink_bar", default: true };
/// A card with the tab's title while the pointer rests on a tab, on every client.
pub const HOVER_CARDS: Switch = Switch { key: "tab_hover_cards", default: true };
/// The card also shows a snapshot of an awake tab's page, kept in memory while the pointer rests.
pub const PAGE_PREVIEWS: Switch = Switch { key: "tab_page_previews", default: true };
/// Chromium may check the time with Google (`clients2.google.com`) when it starts; off by default.
pub const CHROMIUM_NETWORK_TIME: Switch = Switch { key: "chromium_network_time", default: false };
pub const NETWORK_TIME_TITLE: &str = "Let Chromium check the time with Google";
pub const NETWORK_TIME_NOTE: &str = "Off: Tarn blocks this request. When on, Chromium asks Google's time server (clients2.google.com) for the current time when it starts; Google sees the request and your IP address. Turn it on only if your computer's clock is often wrong. Applies to every profile, the next time Tarn starts.";
/// Suggestions also match what visited pages said: the start of each page's text is kept with its
/// visit on this device, never for private spaces or Lockdown pages.
pub const HISTORY_TEXT: Switch = Switch { key: "history_text", default: false };
/// Finished files go into subfolders of Downloads by type.
pub const SORT_DOWNLOADS: Switch = Switch { key: "sort_downloads", default: false };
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
/// The sidebar stays hidden and slides in over the page at the window's left edge.
pub const AUTO_HIDE_SIDEBAR: Switch = Switch { key: "auto_hide_sidebar", default: false };
/// The bar above the page stays hidden and comes back at the window's top edge.
pub const HIDE_TOOLBAR: Switch = Switch { key: "hide_toolbar", default: false };

/// Where the address field sits (Settings › Appearance › Design), kept in `SIDEBAR_TOOLBAR` and
/// `COMPACT_TOOLBAR`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarDesign {
    Sidebar,
    Classic,
    Compact,
}

impl ToolbarDesign {
    pub const ALL: [ToolbarDesign; 3] = [ToolbarDesign::Sidebar, ToolbarDesign::Classic, ToolbarDesign::Compact];

    pub fn of(store: &Store) -> ToolbarDesign {
        match (SIDEBAR_TOOLBAR.on(store), COMPACT_TOOLBAR.on(store)) {
            (true, _) => ToolbarDesign::Sidebar,
            (false, false) => ToolbarDesign::Classic,
            (false, true) => ToolbarDesign::Compact,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ToolbarDesign::Sidebar => "Sidebar",
            ToolbarDesign::Classic => "Classic",
            ToolbarDesign::Compact => "Compact",
        }
    }

    /// The switches to save for this design; Sidebar keeps the bar it falls back to as it was.
    pub fn switches(self) -> Vec<(Switch, bool)> {
        match self {
            ToolbarDesign::Sidebar => vec![(SIDEBAR_TOOLBAR, true)],
            ToolbarDesign::Classic | ToolbarDesign::Compact => vec![(SIDEBAR_TOOLBAR, false), (COMPACT_TOOLBAR, self == ToolbarDesign::Compact)],
        }
    }

    /// Whether the bar above the page is the slim one: Sidebar falls back to it while the sidebar
    /// is hidden or the tabs are on top.
    pub fn slim(self) -> bool {
        self != ToolbarDesign::Classic
    }
}
/// The profile's latest assistant chats under the pinned sites.
pub const SIDEBAR_CHATS: Switch = Switch { key: "sidebar_chats", default: true };
/// The profile's bookmarks in the sidebar, folded until opened.
pub const SIDEBAR_BOOKMARKS: Switch = Switch { key: "sidebar_bookmarks", default: true };
/// The profile's top-level bookmarks and folders in a row above the page, on the desktop.
pub const BOOKMARKS_BAR: Switch = Switch { key: "bookmarks_bar", default: false };
/// The compact row of pinned sites in place of square or wide tiles.
pub const SMALL_TILES: Switch = Switch { key: "sidebar_small_tiles", default: false };
/// Wide, short pinned tiles in place of square ones.
pub const WIDE_TILES: Switch = Switch { key: "sidebar_wide_tiles", default: false };
/// Groups and folders as cards; off keeps the classic coloured badges.
pub const SIDEBAR_CARDS: Switch = Switch { key: "sidebar_cards", default: true };
/// Sleeping tabs greyed out with a moon.
pub const DIM_SLEEPING: Switch = Switch { key: "sidebar_dim_sleeping", default: false };
/// Each space of a profile shows the profile's pinned tiles, not only its own; off keeps a tile in the one space that holds it.
pub const FAVORITES_EVERYWHERE: Switch = Switch { key: "favorites_in_every_space", default: false };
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

    /// The shape the user picked; `None` leaves it to the client's own look.
    pub fn chosen(store: &Store) -> Option<TileShape> {
        let stored = |s: Switch| store.setting(s.key).ok().flatten().is_some();
        (stored(SMALL_TILES) || stored(WIDE_TILES)).then(|| TileShape::new(SMALL_TILES.on(store), WIDE_TILES.on(store)))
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

/// How a phone shows the open tabs. It is kept as `TAB_CARDS`, whose on and off are cards and grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabView {
    #[default]
    Cards,
    Grid,
    List,
}

impl TabView {
    pub const ALL: [TabView; 3] = [TabView::Cards, TabView::Grid, TabView::List];
    pub const NOTE: &'static str = "One wide card per row, small pages side by side, or one line per tab.";

    pub fn name(self) -> &'static str {
        ["Cards", "Grid", "List"][self as usize]
    }

    pub fn key(self) -> &'static str {
        ["cards", "grid", "list"][self as usize]
    }

    fn stored(self) -> &'static str {
        ["on", "off", "list"][self as usize]
    }

    pub fn load(store: &Store) -> TabView {
        let stored = store.setting(TAB_CARDS.key).ok().flatten();
        TabView::ALL.into_iter().find(|view| Some(view.stored()) == stored.as_deref()).unwrap_or_default()
    }

    pub fn save(self, store: &Store) -> bool {
        store.set_setting(TAB_CARDS.key, self.stored()).is_ok()
    }
}

pub const SHIELD_SITES: Switch = Switch { key: store::SHIELD_SITES, default: true };

pub fn set_switch(store: &Store, switch: Switch, on: bool) -> bool {
    if switch == SHIELD_SITES { set_shield_sites(store, on) } else { switch.set(store, on) }
}

/// The warning a client shows when writing the switch stored under `key` failed.
pub fn not_saved(key: &str) -> String {
    let name = crate::onboarding::privacy::CHOICES.iter().find(|c| c.switch.key == key).map_or("this setting", |c| c.name);
    format!("Tarn could not save {name}.")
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

fn colour_choice(store: &Store, key: &str) -> usize {
    let stored = store.setting(key).ok().flatten();
    ACCENTS.iter().position(|(name, _)| Some(*name) == stored.as_deref()).map_or(0, |ix| ix + 1)
}

pub fn accent_choice(store: &Store) -> usize {
    colour_choice(store, ACCENT)
}

pub fn set_accent_choice(store: &Store, choice: usize) -> bool {
    set_colour_choice(store, ACCENT, choice)
}

/// The colour of the user's own for glass, apart from the accent; 0 is the theme's.
pub const GLASS_TINT: &str = "design.glass.tint";

pub fn glass_tint_choice(store: &Store) -> usize {
    colour_choice(store, GLASS_TINT)
}

pub fn set_glass_tint_choice(store: &Store, choice: usize) -> bool {
    set_colour_choice(store, GLASS_TINT, choice)
}

pub fn glass_tint(store: &Store) -> Option<u32> {
    glass_tint_choice(store).checked_sub(1).map(|ix| ACCENTS[ix].1)
}

fn set_colour_choice(store: &Store, key: &str, choice: usize) -> bool {
    let name = match choice.checked_sub(1) {
        None => THEME_ACCENT,
        Some(ix) => match ACCENTS.get(ix) {
            Some((name, _)) => name,
            None => return false,
        },
    };
    store.set_setting(key, name).is_ok()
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

/// The settings that say only how Tarn looks. Android's private space runs in a process with a
/// store of its own, which takes these from the main store when it opens (`looks`, `take_looks`).
pub const LOOKS: [&str; 25] = [
    crate::layout::SETTING,
    crate::layout::TABS_SETTING,
    ORIGINAL_LOGO.key,
    REDUCE_MOTION.key,
    HAPTICS.key,
    COMPACT.key,
    COMPACT_TOOLBAR.key,
    SIDEBAR_TOOLBAR.key,
    AUTO_HIDE_SIDEBAR.key,
    HIDE_TOOLBAR.key,
    ACCENT,
    crate::theme::DARK_SETTING,
    crate::theme::LIGHT_SETTING,
    crate::theme::MATCH_SYSTEM_SETTING,
    crate::theme_library::SEARCH_EFFECT_SETTING,
    crate::theme_library::BACKDROP_SETTING,
    crate::theme_library::DESIGN_SETTING,
    crate::theme_library::CORNERS_SETTING,
    crate::theme_library::CLASSIC_CORNERS_SETTING,
    crate::theme_library::STRENGTH_SETTING,
    GLASS_TINT,
    crate::theme_library::SEE_THROUGH.key,
    crate::theme_library::LIQUID_CLEAR.key,
    crate::theme_library::YOUR_COLOURS_SETTING,
    crate::frame::SETTING,
];
const MAX_LOOK: usize = 256;
const WITHDRAWN: &str = "theme.withdrawn";
/// The most `looks` writes: each carried file at its limit with every byte escaped, both withdrawal
/// lists from a filter bundle and the catalog, and the listed settings.
pub const MAX_LOOKS_BYTES: usize = 6 * (2 * crate::theme::MAX_THEME_BYTES + crate::effect_file::MAX_EFFECT_BYTES + crate::backdrop_file::MAX_BACKDROP_BYTES)
    + 2 * 2 * 65 * shield::revocations::MAX_HASHES
    + LOOKS.len() * (MAX_LOOK + 64);

/// The look settings of `store`, with the installed theme, effect and backdrop they name and the
/// files and repositories withdrawn from it.
pub fn looks(store: &Store) -> String {
    let mut set: serde_json::Map<String, serde_json::Value> =
        LOOKS.iter().filter_map(|key| Some(((*key).to_owned(), crate::theme_library::carry(store, key, store.setting(key).ok().flatten()?)?))).collect();
    set.insert(WITHDRAWN.to_owned(), crate::theme_library::withdrawals(store));
    serde_json::Value::Object(set).to_string()
}

/// Takes the listed settings of `looks`, installing the files they carry as any install would,
/// after merging the withdrawals it carries.
pub fn take_looks(store: &Store, json: &str) {
    if json.len() > MAX_LOOKS_BYTES {
        return;
    }
    let Ok(serde_json::Value::Object(mut set)) = serde_json::from_str(json) else { return };
    if let Some(withdrawn) = set.remove(WITHDRAWN) {
        crate::theme_library::take_withdrawals(store, &withdrawn);
    }
    let mut themes = std::collections::HashMap::new();
    for (key, value) in set.into_iter().filter(|(key, _)| LOOKS.contains(&key.as_str())) {
        let value = match value {
            serde_json::Value::String(value) => Some(value).filter(|v| v.len() <= MAX_LOOK),
            serde_json::Value::Object(_) => crate::theme_library::take_carried(store, &key, value, &mut themes),
            _ => None,
        };
        if let Some(value) = value {
            store.set_setting(&key, &value).ok();
        }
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
    fn a_tile_shape_is_the_users_only_once_picked() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(TileShape::chosen(&store), None);
        for shape in TileShape::ALL {
            for (switch, on) in shape.switches() {
                switch.set(&store, on);
            }
            assert_eq!(TileShape::chosen(&store), Some(shape));
        }
    }

    #[test]
    fn a_toolbar_design_saves_and_reads_back_and_auto_hide_starts_off() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(ToolbarDesign::of(&store), ToolbarDesign::Sidebar);
        assert!(!AUTO_HIDE_SIDEBAR.on(&store));
        assert!(!HIDE_TOOLBAR.on(&store));
        assert!(!BOOKMARKS_BAR.on(&store));
        for design in ToolbarDesign::ALL {
            design.switches().into_iter().for_each(|(switch, on)| assert!(switch.set(&store, on)));
            assert_eq!(ToolbarDesign::of(&store), design);
        }
        assert!(ToolbarDesign::Compact.slim() && ToolbarDesign::Sidebar.slim() && !ToolbarDesign::Classic.slim());
    }

    #[test]
    fn only_how_tarn_looks_goes_to_another_store() {
        let main = Store::open_in_memory().unwrap();
        crate::layout::Layout::Touch.save(&main).unwrap();
        assert!(ORIGINAL_LOGO.set(&main, true) && set_accent_choice(&main, 3));
        main.set_setting(crate::theme::DARK_SETTING, "koi").unwrap();
        main.set_setting(NEW_TAB_START_PAGE.key, "off").unwrap();
        let private = Store::open_in_memory().unwrap();
        take_looks(&private, &looks(&main));
        assert_eq!(crate::layout::Layout::load(&private), crate::layout::Layout::Touch);
        assert!(ORIGINAL_LOGO.on(&private) && accent_choice(&private) == 3);
        assert_eq!(private.setting(crate::theme::DARK_SETTING).unwrap().as_deref(), Some("koi"));
        assert!(NEW_TAB_START_PAGE.on(&private), "behaviour stays the private store's own");
        take_looks(&private, &format!(r#"{{"{}":"off","{}":"{}"}}"#, NEW_TAB_START_PAGE.key, ACCENT, "x".repeat(MAX_LOOK + 1)));
        assert!(NEW_TAB_START_PAGE.on(&private) && accent_choice(&private) == 3, "an unlisted key or an overlong value is dropped");
        take_looks(&private, "not json");
        take_looks(&private, &format!(r#"{{"{}":"{}"}}{}"#, crate::layout::SETTING, crate::layout::Layout::Gesture.key(), " ".repeat(MAX_LOOKS_BYTES)));
        assert_eq!(crate::layout::Layout::load(&private), crate::layout::Layout::Touch, "an oversized file is refused");
    }

    #[test]
    fn the_other_store_refuses_a_withdrawn_file_on_its_own() {
        use crate::theme_library as lib;
        let main = Store::open_in_memory().unwrap();
        let withdrawn = "@tarn-theme { name: Gone; scheme: dark; } :root { --tarn-accent: #660000; }";
        lib::add(&main, withdrawn, 1).unwrap();
        lib::merge_revocations(&main, &shield::revocations::Revocations { sha256: vec![lib::sha256(withdrawn.as_bytes())] });
        lib::add(&main, "@tarn-theme { name: Mine; scheme: dark; } :root { --tarn-accent: #224466; }", 1).unwrap();
        let mut set: serde_json::Value = serde_json::from_str(&looks(&main)).unwrap();
        set[crate::theme::DARK_SETTING]["css"] = withdrawn.into();
        let private = Store::open_in_memory().unwrap();
        take_looks(&private, &set.to_string());
        assert!(private.themes().unwrap().is_empty(), "withdrawn content is refused whatever hash it claims");
        assert!(lib::withdrawn(&private, &lib::sha256(withdrawn.as_bytes()), None), "the withdrawals come along");
        let mut copy: serde_json::Value = serde_json::from_str(&looks(&main)).unwrap();
        copy[crate::theme::DARK_SETTING]["sha256"] = lib::sha256(withdrawn.as_bytes()).into();
        let other = Store::open_in_memory().unwrap();
        take_looks(&other, &copy.to_string());
        assert!(other.themes().unwrap().is_empty(), "a file that names a withdrawn original is refused whatever its content");
    }

    #[test]
    fn a_carried_theme_keeps_its_website_styles_and_your_colours() {
        use crate::theme_library as lib;
        let main = Store::open_in_memory().unwrap();
        let tint = lib::Tint { colours: vec![0x224466], intensity: 60, angle: 135, light: false };
        let id = lib::set_your_colours(&main, &tint, 1).unwrap();
        lib::set_page_css(&main, id, false).unwrap();
        crate::theme::Selection { dark: crate::theme::ThemeRef::Stored(id), light: crate::theme::ThemeRef::Stored(id), match_system: true }
            .save(&main)
            .unwrap();
        let private = Store::open_in_memory().unwrap();
        take_looks(&private, &looks(&main));
        let themes = private.themes().unwrap();
        assert_eq!(themes.len(), 1, "one theme named twice is installed once");
        assert!(!themes[0].page_css);
        assert!(lib::your_colours_active(&private));
        let selection = crate::theme::Selection::load(&private);
        assert_eq!((selection.dark, selection.light), (crate::theme::ThemeRef::Stored(themes[0].id), crate::theme::ThemeRef::Stored(themes[0].id)));
    }

    #[test]
    fn installed_looks_go_to_another_store_as_files_it_installs_again() {
        use crate::theme_library as lib;
        let main = Store::open_in_memory().unwrap();
        let theme = "@tarn-theme { name: Mine; scheme: dark; } :root { --tarn-accent: #224466; }";
        lib::add(&main, theme, 1).unwrap();
        lib::add_effect(&main, ":root { --tarn-effect: flames }", 1).unwrap();
        lib::add_backdrop(&main, "@tarn-backdrop { name: Rain; } @tarn-layer particles { motion: fall; colors: #8ab4ff; }", 1).unwrap();
        lib::set_see_through(&main, true).unwrap();
        main.set_setting(lib::YOUR_COLOURS_SETTING, "224466;60;135;dark").unwrap();
        let private = Store::open_in_memory().unwrap();
        take_looks(&private, &looks(&main));
        let active = lib::current(&private, false, false);
        assert_eq!((active.parsed.meta.name.as_str(), active.notice), ("Mine", None));
        assert_eq!((lib::effect_notice(&private), lib::backdrop_notice(&private)), (None, None));
        assert_eq!(private.backdrop(1).unwrap().unwrap().name, "Rain");
        assert!(lib::SEE_THROUGH.on(&private));
        assert_eq!(private.setting(lib::YOUR_COLOURS_SETTING).unwrap().as_deref(), Some("224466;60;135;dark"));
        lib::merge_revocations(&main, &shield::revocations::Revocations { sha256: vec![lib::sha256(theme.as_bytes())] });
        let fresh = Store::open_in_memory().unwrap();
        take_looks(&fresh, &looks(&main));
        let active = lib::current(&fresh, false, false);
        assert_eq!((active.id, active.notice), (crate::theme::ThemeRef::DARK, None), "a withdrawn theme stays behind");
        assert!(fresh.themes().unwrap().is_empty());
    }

    #[test]
    fn a_failed_write_names_the_privacy_choice_or_the_setting() {
        assert_eq!(not_saved(crate::extensions::EVERY_SITE_SETTING), "Tarn could not save Extensions use every site they list.");
        assert_eq!(not_saved(NEW_TAB_START_PAGE.key), "Tarn could not save this setting.");
    }

    #[test]
    fn switches_read_their_default_until_set() {
        let store = Store::open_in_memory().unwrap();
        assert!(GESTURES.on(&store) && !REDUCE_MOTION.on(&store) && NEW_TAB_START_PAGE.on(&store) && !CLOSE_SELECTS_PREVIOUS.on(&store));
        assert!(TEAR_OFF_TEMPORARY.on(&store) && !COMPACT.on(&store) && HAPTICS.on(&store));
        assert!(HAPTICS.set(&store, false) && !HAPTICS.on(&store));
        assert!(!SORT_DOWNLOADS.on(&store) && !HISTORY_TEXT.on(&store));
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
    fn the_tab_overview_starts_as_cards_and_reads_the_older_switch() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(TabView::load(&store), TabView::Cards);
        for (on, view) in [(true, TabView::Cards), (false, TabView::Grid)] {
            TAB_CARDS.set(&store, on);
            assert_eq!(TabView::load(&store), view);
        }
        for view in TabView::ALL {
            assert!(view.save(&store));
            assert_eq!((TabView::load(&store), TAB_CARDS.on(&store)), (view, view == TabView::Cards));
        }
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
