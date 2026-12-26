// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use store::Store;

pub const SUGGESTIONS: &str = "suggestions";
pub const SUGGESTIONS_NOTE: &str = "Shown under the address field as you type. Nothing you type leaves this device before you open it.";
pub const SEARCH_SHORTCUTS: &str = "search_shortcuts";
pub const SEARCH_SHORTCUTS_NOTE: &str = "Type !g, !yt, !w, !gh, !a and others before or after your words to search that site instead of your search engine.";
pub const PASSKEYS: &str = "passkeys";
pub const PASSKEYS_NOTE: &str = "Sites can ask for a passkey or a security key to sign you in. Off hides passkey sign-in from sites; open pages follow once they reload, Chromium tabs once Tarn restarts.";
pub const SITE_SCRIPTS: &str = "site_scripts";
pub const SITE_SCRIPTS_NOTE: &str = "JavaScript you write for one site runs on its pages once you turn that script on in the site's settings. Never in a private space, a burner tab or at Lockdown.";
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

/// Site scripts (S34); off unless turned on.
pub fn site_scripts(store: &Store) -> bool {
    store.setting(SITE_SCRIPTS).ok().flatten().as_deref() == Some("on")
}

/// What turning on `host`'s script asks the user to accept.
pub fn site_script_warning(host: &str) -> String {
    format!("This script can read and change everything on {host}'s pages, including what you type into them.")
}

/// Where the setting every site script needs is found, on settings page `page`.
pub fn site_scripts_off(page: &str) -> String {
    format!("Site scripts are off. Turn them on in {page}.")
}

pub fn site_script_unsaved(host: &str) -> String {
    format!("Your changes to the script for {host} are not saved yet.")
}

/// Saves `host`'s script and answers whether its open pages change with it, or tells the user why
/// it was not saved.
pub fn save_site_script(disk: &Store, profile_id: store::Id, host: &str, js: &str) -> Result<bool, String> {
    if js.len() > store::MAX_SITE_SCRIPT {
        return Err(format!("The script for {host} was not saved because it is longer than {} KiB.", store::MAX_SITE_SCRIPT / 1024));
    }
    let on = disk.site_script_for(profile_id, host).ok().flatten().is_some_and(|s| s.enabled);
    disk.set_site_script(profile_id, host, js).map_err(|_| format!("The script for {host} could not be saved."))?;
    Ok(on)
}

/// Saves `host`'s own style sheet, or tells the user why it was not saved.
pub fn save_site_css(store: &Store, profile_id: store::Id, host: &str, css: &str) -> Result<(), String> {
    if css.len() > store::MAX_SITE_CSS {
        return Err(format!("The CSS for {host} was not saved because it is longer than {} KiB.", store::MAX_SITE_CSS / 1024));
    }
    store.set_site_css(profile_id, host, css).map_err(|_| format!("The CSS for {host} could not be saved."))
}

/// Whether this click is the second one on `target`, made once the warning after the first was
/// `settled` for as long as guarded buttons wait.
pub fn second_click<T: PartialEq>(armed: &mut Option<(T, Instant)>, target: T, settled: impl FnOnce(Instant) -> bool) -> bool {
    match armed {
        Some((first, since)) if *first == target => {
            let confirmed = settled(*since);
            if confirmed {
                *armed = None;
            }
            confirmed
        }
        _ => {
            *armed = Some((target, Instant::now()));
            false
        }
    }
}

/// The line under a site's script editor: whether it runs, and what turning it on allows.
pub fn site_script_note(setting: bool, script: Option<&store::SiteScript>, host: &str) -> String {
    match script {
        _ if !setting => site_scripts_off("Settings › Protection › Sites"),
        Some(s) if s.enabled => "Runs on this site's pages, apart from the page's own scripts.".to_owned(),
        Some(_) => format!("Off. {}", site_script_warning(host)),
        None => "JavaScript for this site only, run once each page has loaded.".to_owned(),
    }
}

/// The scripts a profile's pages may run, as (host, JavaScript): none while the setting is off,
/// in a private space, or for a script switched off.
pub fn runnable_site_scripts(disk: &Store, store: &Store, profile_id: store::Id, private: bool) -> Vec<(String, String)> {
    if private || !site_scripts(disk) {
        return Vec::new();
    }
    let lockdown = |host: &str| matches!(store.site_override(profile_id, host), Ok(Some(shield::ShieldLevel::Lockdown)));
    store.site_scripts(profile_id).unwrap_or_default().into_iter().filter(|s| s.enabled && !lockdown(&s.host)).map(|s| (s.host, s.js)).collect()
}

/// Hosts with a script switched on in any of the store's profiles: the pages the site scripts
/// setting changes.
pub fn enabled_site_script_hosts(store: &Store) -> Vec<String> {
    let profiles = store.profiles().unwrap_or_default();
    let mut hosts: Vec<String> = profiles.iter().flat_map(|p| store.site_scripts(p.id).unwrap_or_default()).filter(|s| s.enabled).map(|s| s.host).collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

/// `runnable_site_scripts` as the `siteScripts` prop of the NSH web view component.
pub fn site_scripts_prop(disk: &Store, store: &Store, profile_id: store::Id, private: bool) -> serde_json::Value {
    serde_json::Value::Object(runnable_site_scripts(disk, store, profile_id, private).into_iter().map(|(host, js)| (host, js.into())).collect())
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

/// How short of memory a Linux system is, by the text of `/proc/meminfo`.
pub fn linux_pressure(meminfo: &str) -> Pressure {
    let field = |name: &str| meminfo.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok());
    match field("MemAvailable:").zip(field("MemTotal:")) {
        Some((available, total)) if available * 20 < total => Pressure::Critical,
        Some((available, total)) if available * 10 < total => Pressure::Warning,
        _ => Pressure::Normal,
    }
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
    fn site_scripts_run_only_when_on_switched_on_and_outside_private_spaces() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        store.set_site_script(p, "a.test", "1").unwrap();
        store.set_site_script(p, "b.test", "2").unwrap();
        store.set_site_script_enabled(p, "b.test", true).unwrap();
        assert!(!site_scripts(&store), "site scripts are off by default");
        assert!(runnable_site_scripts(&store, &store, p, false).is_empty());
        store.set_setting(SITE_SCRIPTS, "on").unwrap();
        assert_eq!(runnable_site_scripts(&store, &store, p, false), vec![("b.test".to_owned(), "2".to_owned())]);
        assert!(runnable_site_scripts(&store, &store, p, true).is_empty(), "never in a private space");
        assert_eq!(engine::page_scripts::site_scripts_prop(&site_scripts_prop(&store, &store, p, false)), [("b.test".to_owned(), "2".to_owned())]);
        assert_eq!(store::MAX_SITE_SCRIPT, engine::page_scripts::MAX_SITE_SCRIPT);
        assert_eq!(enabled_site_script_hosts(&store), ["b.test"]);
        store.set_site_override(p, "b.test", Some(shield::ShieldLevel::Lockdown)).unwrap();
        assert!(runnable_site_scripts(&store, &store, p, false).is_empty(), "never at Lockdown");
    }

    #[test]
    fn a_site_script_is_saved_or_the_user_hears_why() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        assert_eq!(save_site_script(&store, p, "a.test", "1"), Ok(false));
        store.set_site_script_enabled(p, "a.test", true).unwrap();
        assert_eq!(save_site_script(&store, p, "a.test", "2"), Ok(true));
        let long = "x".repeat(store::MAX_SITE_SCRIPT + 1);
        assert!(save_site_script(&store, p, "a.test", &long).is_err_and(|e| e.contains("a.test") && e.contains("64 KiB")));
        assert_eq!(store.site_script_for(p, "a.test").unwrap().unwrap().js, "2");
    }

    #[test]
    fn a_sites_css_that_is_too_long_leaves_the_saved_one() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        assert_eq!(save_site_css(&store, p, "a.test", "p{}"), Ok(()));
        let long = "x".repeat(store::MAX_SITE_CSS + 1);
        assert!(save_site_css(&store, p, "a.test", &long).is_err_and(|e| e.contains("a.test") && e.contains("64 KiB")));
        assert_eq!(store.site_css_for(p, "a.test").unwrap(), "p{}");
        assert_eq!(save_site_css(&store, p, "a.test", ""), Ok(()));
        assert!(store.site_css(p).unwrap().is_empty());
    }

    #[test]
    fn a_warning_is_confirmed_by_a_later_click_on_the_same_thing() {
        let mut armed = None;
        assert!(!second_click(&mut armed, "a", |_| true));
        assert!(!second_click(&mut armed, "a", |_| false), "a double click");
        assert!(!second_click(&mut armed, "b", |_| true), "another one");
        assert!(second_click(&mut armed, "b", |_| true) && armed.is_none());
    }

    #[test]
    fn memory_is_short_below_a_tenth_available_and_critical_below_a_twentieth() {
        let meminfo = |available: u64| format!("MemTotal:       16000000 kB\nMemFree: 1 kB\nMemAvailable:    {available} kB\n");
        assert_eq!(linux_pressure(&meminfo(1_700_000)), Pressure::Normal);
        assert_eq!(linux_pressure(&meminfo(1_500_000)), Pressure::Warning);
        assert_eq!(linux_pressure(&meminfo(700_000)), Pressure::Critical);
        assert_eq!(linux_pressure("MemTotal: 16000000 kB\n"), Pressure::Normal, "an old kernel without MemAvailable");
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
