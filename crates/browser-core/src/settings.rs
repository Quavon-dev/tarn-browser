use std::time::Duration;

use store::Store;

pub const SUGGESTIONS: &str = "suggestions";
pub const SEARCH_SHORTCUTS: &str = "search_shortcuts";
pub const SEARCH_SHORTCUTS_NOTE: &str = "Type !g, !yt, !w, !gh, !a and others before or after your words to search that site instead of your search engine.";
pub const PASSKEYS: &str = "passkeys";
pub const PASSKEYS_NOTE: &str =
    "Sites can ask for a passkey or a security key to sign you in. Off hides passkey sign-in from sites in WebKit tabs; open pages follow once they reload.";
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

#[cfg(test)]
mod tests {
    use super::*;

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
