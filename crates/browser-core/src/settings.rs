// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use store::Store;

pub const SUGGESTIONS: &str = "suggestions";
pub const SUGGESTIONS_NOTE: &str = "Shown under the address field as you type. Nothing you type leaves this device before you open it.";
pub const SEARCH_SHORTCUTS: &str = "search_shortcuts";
pub const SEARCH_SHORTCUTS_NOTE: &str = "Type !g, !yt, !w, !gh, !a and others before or after your words to search that site instead of your search engine.";
pub const PASSKEYS: &str = "passkeys";
pub const PASSKEYS_NOTE: &str = "Sites can ask for a passkey or a security key to sign you in. Off hides passkey sign-in from sites; open pages follow once they reload, Chromium tabs once Tarn restarts.";
pub const LIVE_TABS_KEY: &str = "live_tabs";
pub const SLEEP_AFTER_KEY: &str = "sleep_after";

pub const LIVE_TABS: [&str; 4] = ["3", "6", "10", "16"];
pub const LIVE_TABS_DEFAULT: usize = 2;
pub const SLEEP_AFTER: [(&str, Option<Duration>); 4] = [
    ("Never", None),
    ("10 minutes", Some(Duration::from_secs(600))),
    ("30 minutes", Some(Duration::from_secs(1_800))),
    ("2 hours", Some(Duration::from_secs(7_200))),
];
pub const SLEEP_AFTER_DEFAULT: usize = 2;
/// How long a background tab may stay unused while the system is short of memory.
pub const PRESSURE_IDLE: Duration = Duration::from_secs(300);
/// How long a background tab may stay unused while the system saves power.
pub const SAVING_POWER_IDLE: Duration = Duration::from_secs(600);

/// How short of memory the system says it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

pub fn option_index(options: &[&str], stored: Option<&str>) -> Option<usize> {
    options.iter().position(|o| Some(*o) == stored)
}

/// The stored option of `key` among `options`, or `default` when none is stored or it is unknown.
pub fn choice(store: &Store, key: &str, options: &[&str], default: usize) -> usize {
    option_index(options, store.setting(key).ok().flatten().as_deref()).unwrap_or(default)
}

pub fn search_shortcuts(store: &Store) -> bool {
    store.setting(SEARCH_SHORTCUTS).ok().flatten().as_deref() == Some("on")
}

/// Passkey and security-key sign-in (WebAuthn); on unless turned off.
pub fn passkeys(store: &Store) -> bool {
    store.setting(PASSKEYS).ok().flatten().as_deref() != Some("off")
}

pub fn sleep_after_options() -> Vec<&'static str> {
    SLEEP_AFTER.iter().map(|(name, _)| *name).collect()
}

pub fn live_tabs(store: &Store) -> usize {
    live_tabs_or(store, LIVE_TABS_DEFAULT)
}

/// How many tabs stay live, the option at `default` when none is stored: a client with less memory
/// to spare passes its own.
pub fn live_tabs_or(store: &Store, default: usize) -> usize {
    LIVE_TABS[choice(store, LIVE_TABS_KEY, &LIVE_TABS, default)].parse().unwrap_or(10)
}

/// Suggestions under the address field; on unless turned off.
pub fn suggestions(store: &Store) -> bool {
    store.setting(SUGGESTIONS).ok().flatten().as_deref() != Some("off")
}

/// How long a tab may stay off screen before it sleeps; `None` leaves sleeping to the tab limit.
pub fn sleep_after(store: &Store) -> Option<Duration> {
    let stored = store.setting(SLEEP_AFTER_KEY).ok().flatten();
    SLEEP_AFTER[SLEEP_AFTER.iter().position(|(name, _)| Some(*name) == stored.as_deref()).unwrap_or(SLEEP_AFTER_DEFAULT)].1
}

/// The idle time after which a background tab sleeps: saving power at most `SAVING_POWER_IDLE`, short
/// of memory at most `PRESSURE_IDLE`, and critically short none at all.
pub fn max_idle(sleep_after: Option<Duration>, pressure: Pressure, saving_power: bool) -> Option<Duration> {
    sleep_after.map(|idle| {
        let idle = if saving_power { idle.min(SAVING_POWER_IDLE) } else { idle };
        match pressure {
            Pressure::Normal => idle,
            Pressure::Warning => idle.min(PRESSURE_IDLE),
            Pressure::Critical => Duration::ZERO,
        }
    })
}

/// Whether every word of `query` starts a word of `text`, ignoring case; how Settings search finds a pane.
pub fn words_match(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|q| text.split_whitespace().any(|w| w.starts_with(q)))
}

pub const TEAR_OFF_NOTE: &str = "Its temporary space closes with the window.";
pub const TEAR_OFF_MORE: &str = "A temporary window lists only its own space; a full window lists every space and profile. Pinned tabs and tiles open in a full window, except from a temporary one.";
pub const LOCALHOST_MORE: &str = "Localhost and 127.0.0.1, from a terminal, editor or other app. Off guards against a link in a mail reaching services running here; Open Anyway on the notice still opens it. Links to other addresses on your network are refused; Open Anyway on the notice opens them.";
pub const DESIGN_NOTE: (&str, &str) = (
    "Where the address field sits.",
    "In the sidebar, in a bar above the page, or in a slimmer bar. Back, Forward and Reload stay at the top of the sidebar in all three; with tabs on top, or the sidebar hidden, they join the bar and Sidebar shows as Compact.",
);
pub const GROUPS_NOTE: (&str, &str) =
    ("Cards show a folder with its first sites.", "Closed, a card also shows how many tabs it holds; Classic keeps the coloured badges.");
pub const PREVIEWS_NOTE: (&str, &str) = (
    "While the pointer rests on a tab.",
    "Page shows a snapshot of it with its title, Title the title alone. Snapshots stay on this computer and are dropped when the pointer leaves.",
);
pub const UNREAD_NOTE: (&str, &str) =
    ("A dot when a tab's title changes in the background, and on a live folder's new items.", "For example, a new message count.");
pub const FAVORITES_NOTE: &str =
    "Every space of a profile shows that profile's favorite tiles, once per site. Other profiles and private spaces keep their own.";
pub const HISTORY_TEXT_MORE: &str =
    "So history suggestions match what a page said. Never for the private space or Lockdown pages; cleared with history, and when you turn this off.";

pub fn in_menu<'a>(names: impl IntoIterator<Item = &'a str>) -> bool {
    names.into_iter().map(|name| name.chars().count() + 2).sum::<usize>() > 28
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_choices_go_in_a_menu() {
        assert!(!in_menu(LIVE_TABS));
        assert!(!in_menu(["Sidebar", "Classic", "Compact"]));
        assert!(in_menu(sleep_after_options()));
        assert!(in_menu(["Temporary window", "Full window"]));
        assert!(in_menu(crate::command::ENGINES.iter().map(|e| e.name)));
    }

    #[test]
    fn words_match_from_word_starts_ignoring_case() {
        assert!(words_match("COOKIE ban", "Privacy cookie banners"));
        assert!(words_match("  ", "Privacy"));
        assert!(!words_match("ock", "lockdown"), "words match from their start");
        assert!(!words_match("cookie zoom2", "cookie zoom"));
    }

    #[test]
    fn tab_choices_default_and_ignore_unknown_values() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!((live_tabs(&store), sleep_after(&store)), (10, Some(Duration::from_secs(1_800))));
        store.set_setting(LIVE_TABS_KEY, "16").unwrap();
        store.set_setting(SLEEP_AFTER_KEY, "Never").unwrap();
        assert_eq!((live_tabs(&store), sleep_after(&store)), (16, None));
        assert!(suggestions(&store), "suggestions are on by default");
        store.set_setting(SUGGESTIONS, "off").unwrap();
        assert!(!suggestions(&store));
        assert_eq!(live_tabs_or(&store, 1), 16, "a stored choice beats the client's default");
        assert!(passkeys(&store), "passkeys are on by default");
        store.set_setting(PASSKEYS, "off").unwrap();
        assert!(!passkeys(&store));
        store.set_setting(LIVE_TABS_KEY, "999").unwrap();
        store.set_setting(SLEEP_AFTER_KEY, "1 week").unwrap();
        assert_eq!((live_tabs(&store), sleep_after(&store)), (10, Some(Duration::from_secs(1_800))));
        assert_eq!(live_tabs_or(&store, 1), 6);
    }

    #[test]
    fn pressure_and_saving_power_shorten_sleep_but_never_turn_it_on() {
        let (ten, two_hours) = (Some(Duration::from_secs(600)), Some(Duration::from_secs(7_200)));
        assert_eq!(max_idle(ten, Pressure::Normal, false), ten);
        assert_eq!(max_idle(ten, Pressure::Warning, false), Some(PRESSURE_IDLE));
        assert_eq!(max_idle(ten, Pressure::Critical, false), Some(Duration::ZERO));
        assert_eq!(max_idle(two_hours, Pressure::Normal, true), Some(SAVING_POWER_IDLE));
        assert_eq!(max_idle(two_hours, Pressure::Warning, true), Some(PRESSURE_IDLE));
        assert_eq!(max_idle(Some(Duration::from_secs(60)), Pressure::Normal, true), Some(Duration::from_secs(60)));
        for pressure in [Pressure::Normal, Pressure::Warning, Pressure::Critical] {
            assert_eq!(max_idle(None, pressure, true), None);
        }
    }
}
