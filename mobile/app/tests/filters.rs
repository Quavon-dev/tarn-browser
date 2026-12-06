// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::json;
use shield::bundle::{Kind, VerifiedBundle, VerifiedList};
use shield::update::{configured, now};
use tarn_mobile::data::Memory;
use tarn_mobile::filters::UPDATES_NOTE;
use tarn_mobile::shell::Shell;

type TestShell = Shell<Memory>;

fn open(dir: &tempfile::TempDir) -> TestShell {
    TestShell::open(dir.path())
}

fn bundle() -> VerifiedBundle {
    let list = VerifiedList { name: "easylist.txt".into(), category: "ads".into(), kind: Kind::Filters, count: 2, data: b"||ads.test^\n".to_vec() };
    VerifiedBundle { version: now(), created: "2026-11-30T06:00:00Z".into(), lists: vec![list] }
}

#[test]
fn filter_list_updates_are_on_by_default_and_say_what_leaves_the_device() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    assert!(shell.filter_updates() && shell.filters.updates, "on until the user turns it off, as on the desktop");
    assert!(shell.filter_status().starts_with("GitHub, once a day. "), "{}", shell.filter_status());
    assert!(UPDATES_NOTE.contains("from GitHub, which learns your IP address"), "{UPDATES_NOTE}");
    shell.set_filter_updates(false);
    assert!(!shell.filters.updates);
    assert!(shell.filter_status().starts_with("Off; Tarn downloads no filter lists and keeps the installed ones. "), "{}", shell.filter_status());
    drop(shell);
    let shell = open(&dir);
    assert!(!shell.filter_updates() && !shell.filters.updates, "the choice is kept");
}

#[test]
fn captions_say_whether_lists_are_installed() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    if !configured() {
        assert_eq!(shell.lists_note(), "This build has no filter lists; only Shield's built-in rules apply.");
        return;
    }
    assert!(shell.lists_note().starts_with("No filter lists are installed on this device yet; they download with the next filter-list update"));
    assert!(shell.levels_note().starts_with("Standard removes tracking parameters"), "no ad or tracker blocking is claimed: {}", shell.levels_note());
    assert!(shell.filter_status().ends_with("No lists installed yet."), "{}", shell.filter_status());
    shell.set_filter_updates(false);
    assert!(shell.lists_note().contains("turn on Download filter-list updates"), "{}", shell.lists_note());

    shell.filters.installed(&bundle());
    assert!(shell.lists_note().starts_with("These switches apply the filter lists installed on this device."));
    assert!(shell.levels_note().starts_with("Standard blocks ads and trackers with the filter lists you switched on"));
    assert_eq!(shell.filter_status(), "Off; Tarn downloads no filter lists and keeps the installed ones. Lists from 2026-11-30 installed.");
    shell.set_filter_updates(true);
    assert_eq!(shell.filter_status(), "GitHub, once a day. Lists from 2026-11-30 installed.");
    shell.filters.checked(Err("offline".into()));
    assert_eq!(shell.filter_status(), "GitHub, once a day. Lists from 2026-11-30 installed. Last update failed: offline.");
    shell.filters.checked(Ok(()));
    assert_eq!(shell.filter_status(), "GitHub, once a day. Lists from 2026-11-30 installed.");
}

#[test]
fn a_listed_page_says_why_and_only_a_pop_up_site_may_open_anyway() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let key = shell.model.active.expect("an active tab");
    shell.event(key, "blocked", &json!({ "url": "https://evil.test/login", "reason": "listed", "category": "malware" }), 1);
    assert_eq!(shell.pages[&key].blocked, Some(("https://evil.test/login".to_owned(), shield::Category::Malware)), "a warning page covers the tab");
    assert!(shell.open_offer.is_none(), "no way past a malware warning from a notice");
    shell.event(key, "blocked", &json!({ "url": "https://popup.test/", "reason": "listed", "category": "popups" }), 2);
    assert_eq!(shell.notice.as_deref(), Some("Stopped a redirect to popup.test, a known pop-up ad site."));
    assert_eq!(shell.open_offer.as_ref().map(|(_, url, _)| url.as_str()), Some("https://popup.test/"));
    shell.open_offer = None;
    shell.event(key, "blocked", &json!({ "url": "https://x.test/", "reason": "listed", "category": "unknown" }), 3);
    assert!(shell.open_offer.is_none());
}

#[test]
fn a_pop_up_window_to_a_listed_site_gets_no_open_anyway() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let key = shell.model.active.expect("an active tab");
    shell.event(key, "blocked", &json!({ "url": "https://popup.test/", "reason": "listed", "category": "popups", "popup": true }), 1);
    assert_eq!(shell.notice.as_deref(), Some("Blocked a pop-up window to popup.test."));
    assert!(shell.open_offer.is_none(), "desktop refuses such a window without an offer");
    shell.event(key, "blocked", &json!({ "url": "https://evil.test/", "reason": "listed", "category": "malware", "popup": true }), 2);
    assert!(shell.notice.as_deref().is_some_and(|n| n.starts_with("Dangerous site blocked.")));
    assert!(shell.open_offer.is_none());
}

#[test]
fn a_tab_the_user_opened_from_a_link_is_theirs_and_a_window_a_page_opened_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let opener = shell.model.active.expect("an active tab");
    shell.navigate("https://a.test/");
    shell.event(opener, "committed", &json!({ "url": "https://a.test/", "title": "" }), 1);
    let refused = |shell: &mut TestShell, key, seq| {
        shell.open_offer = None;
        shell.event(key, "blocked", &json!({ "url": "https://popup.test/", "reason": "listed", "category": "popups" }), seq);
        (shell.pages[&key].loading, shell.open_offer.is_some(), shell.notice.clone().unwrap_or_default())
    };

    shell.event(opener, "popup", &json!({ "url": "https://short.test/", "link": true }), 2);
    let link = shell.model.active.unwrap();
    assert_ne!(link, opener);
    assert!(shell.pages[&link].loading);
    let (loading, offer, notice) = refused(&mut shell, link, 3);
    assert!(!loading, "no endless spinner in the new tab");
    assert!(offer, "the user opened it, so the user may open it anyway: {notice}");

    shell.event(opener, "popup", &json!({ "url": "https://ok.test/r", "link": true, "page": true }), 4);
    let window = shell.model.active.unwrap();
    assert_ne!(window, link);
    let (loading, offer, notice) = refused(&mut shell, window, 5);
    assert!(!loading);
    assert!(!offer, "a redirect in a window a page opened gets no Open Anyway");
    assert_eq!(notice, "Blocked a pop-up window to popup.test.");
    shell.event(window, "committed", &json!({ "url": "https://ok.test/r", "title": "" }), 6);
    let (_, offer, _) = refused(&mut shell, window, 7);
    assert!(!offer, "nor a later hop the page starts");

    shell.activate(opener);
    shell.set_tab_choice(browser_core::settings::SLEEP_AFTER_KEY, "10 minutes");
    shell.sleep_idle_tabs(std::time::Instant::now(), browser_core::settings::Pressure::Critical);
    assert!(!shell.model.lifecycle.live().any(|k| k == window), "the window sleeps");
    shell.activate(window);
    assert!(shell.model.lifecycle.live().any(|k| k == window));
    let (_, offer, _) = refused(&mut shell, window, 8);
    assert!(!offer, "sleeping and waking does not make the window the user's");

    shell.navigate("https://b.test/");
    let (_, offer, _) = refused(&mut shell, window, 9);
    assert!(offer, "once the user loads something there, the tab is theirs");
}

#[test]
fn pages_wait_for_the_cached_filter_lists_at_launch() {
    let dir = tempfile::tempdir().unwrap();
    let shell = open(&dir);
    assert!(!shell.filters_held, "nothing is cached, so nothing waits");
    drop(shell);
    if !configured() {
        return;
    }
    shield::cache::save_state(&dir.path().join("filters"), &shield::cache::State { version: Some(1), ..Default::default() }).unwrap();
    let mut shell = open(&dir);
    assert!(shell.filters_held);
    let key = shell.model.active.expect("an active tab");
    shell.navigate("https://example.test/");
    let load = |shell: &TestShell| shell.views().into_iter().find(|v| v.key == key).and_then(|v| v.load);
    assert!(load(&shell).is_none(), "the load waits");
    shell.filters_loaded(None);
    assert_eq!(load(&shell).map(|l| l.url), Some("https://example.test/".to_owned()));
}

#[test]
fn switching_malware_off_and_on_quickly_ends_with_its_set_installed() {
    use browser_core::site::Sets;
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let set = || shield::domains::DomainSet::from_bytes(&shield::domains::DomainSet::encode(["evil.test"])).map(std::sync::Arc::new);
    let read = |keep: &[shield::Category]| Sets { malware: set().filter(|_| keep.contains(&shield::Category::Malware)), ..Sets::default() };
    let mut live = Sets { malware: set(), ..Sets::default() };

    let off = shell.toggle_set_switch("block_malware").unwrap();
    assert!(!off.read, "switching off reads nothing");
    live.install(Sets::default(), &off.keep);
    assert!(live.malware.is_none(), "dropped at once");

    let on = shell.toggle_set_switch("block_malware").unwrap();
    assert!(on.read);
    live.install(Sets::default(), &on.keep);
    let off_again = shell.toggle_set_switch("block_malware").unwrap();
    live.install(Sets::default(), &off_again.keep);
    live.install(read(&on.keep), &shell.set_categories());
    assert!(live.malware.is_none(), "a read that ends after the switch went off installs nothing");

    let on = shell.toggle_set_switch("block_malware").unwrap();
    live.install(Sets::default(), &on.keep);
    live.install(read(&on.keep), &shell.set_categories());
    assert!(live.malware.is_some() && shell.filter_switch("block_malware"));
}

#[test]
fn a_cache_read_never_puts_back_sets_older_than_the_installed_bundle() {
    use browser_core::site::Sets;
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let set = |host: &str| shield::domains::DomainSet::from_bytes(&shield::domains::DomainSet::encode([host])).map(std::sync::Arc::new);
    let finish_read = |shell: &TestShell, live: &mut Sets, version: u64, host: &str| {
        if let Some(keep) = shell.cached_sets_keep(version) {
            live.install(Sets { malware: set(host), ..Sets::default() }, &keep);
        }
    };
    let installed = bundle();
    let mut live = Sets::default();
    finish_read(&shell, &mut live, installed.version - 1, "first.test");
    assert!(live.malware.is_some(), "with nothing installed, the cache is the newest there is");

    shell.filters.installed(&installed);
    live.install(Sets { malware: set("new.test"), ..Sets::default() }, &shell.set_categories());
    finish_read(&shell, &mut live, installed.version - 1, "old.test");
    let malware = live.malware.as_ref().unwrap();
    assert!(malware.contains("new.test") && !malware.contains("old.test"), "a read that began before a newer bundle went in installs nothing");

    finish_read(&shell, &mut live, installed.version, "same.test");
    assert!(live.malware.as_ref().unwrap().contains("same.test"), "a read of the installed bundle goes in");
}

#[test]
fn the_switches_choose_the_domain_sets() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    assert_eq!(shell.set_categories(), [shield::Category::Malware, shield::Category::Popups], "adult content stays off by default");
    shell.set_filter_switch("block_malware", false);
    assert_eq!(shell.set_categories(), [shield::Category::Popups]);
}

#[test]
fn the_malware_set_follows_the_setup_choice_as_it_follows_settings() {
    use browser_core::onboarding::privacy::BLOCK_DANGEROUS;
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    shell.set_choice(BLOCK_DANGEROUS, false);
    let off = shell.sets_change();
    assert!(!off.read && !off.keep.contains(&shield::Category::Malware), "setup turning it off drops the set");
    shell.set_choice(BLOCK_DANGEROUS, true);
    let on = shell.sets_change();
    assert!(on.read && on.keep.contains(&shield::Category::Malware), "setup turning it on reads the set back");
    assert_eq!(shell.toggle_set_switch("block_malware").unwrap().keep, off.keep, "the Settings switch takes the same path");
}

#[test]
fn a_sleeping_private_window_a_page_opened_leaves_nothing_behind_when_the_space_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    shell.enter_private();
    let opener = shell.model.active.expect("a private tab");
    shell.navigate("https://a.test/");
    shell.event(opener, "committed", &json!({ "url": "https://a.test/", "title": "" }), 1);
    shell.event(opener, "popup", &json!({ "url": "https://ok.test/r", "link": true, "page": true }), 2);
    let window = shell.model.active.unwrap();
    assert!(window.private && window != opener);
    shell.activate(opener);
    shell.set_tab_choice(browser_core::settings::SLEEP_AFTER_KEY, "10 minutes");
    shell.sleep_idle_tabs(std::time::Instant::now(), browser_core::settings::Pressure::Critical);
    assert!(!shell.model.lifecycle.live().any(|k| k == window), "the window sleeps");
    shell.close_private();

    shell.enter_private();
    let mut reused = shell.model.active.expect("a private tab");
    while reused != window {
        reused = shell.new_tab(Some("https://next.test/")).expect("a new private tab");
        assert!(reused.id <= window.id, "private tab ids start again");
    }
    shell.event(reused, "blocked", &json!({ "url": "https://popup.test/", "reason": "listed", "category": "popups" }), 3);
    assert!(shell.open_offer.is_some(), "a tab the user opened in the next session is theirs: {:?}", shell.notice);
}

#[test]
fn an_install_decodes_again_after_any_set_switch_change_during_its_wait() {
    use shield::Category;
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let (decoded, switches) = (shell.set_categories(), shell.set_switches());
    assert_eq!(shell.sets_to_decode(&decoded, switches), None, "nothing changed, so the decoded sets go in");
    shell.toggle_set_switch("block_adult").unwrap();
    let again = shell.sets_to_decode(&decoded, switches).expect("adult was switched on during the wait");
    assert!(again.contains(&Category::Adult) && again.contains(&Category::Malware), "{again:?}");
    let switches = shell.set_switches();
    assert_eq!(shell.sets_to_decode(&again, switches), None);
    shell.toggle_set_switch("block_malware").unwrap();
    shell.toggle_set_switch("block_malware").unwrap();
    let back = shell.sets_to_decode(&again, switches).expect("malware went off and on again during the wait");
    assert_eq!(back, again, "the same categories, decoded again so the set dropped meanwhile comes back");
}

#[test]
fn a_set_that_cannot_be_read_back_says_so_without_failing_the_update() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    shell.sets_unread("signature check failed");
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("signature check failed")), "{:?}", shell.notice);
}

#[test]
fn every_listed_site_switch_is_offered_with_the_desktop_default() {
    for (_, key, default) in browser_core::site::SET_SWITCHES {
        let offered = tarn_mobile::shell::FILTER_SWITCHES.iter().find(|(k, ..)| *k == key);
        assert_eq!(offered.map(|(.., d)| *d), Some(default), "{key}");
    }
}

#[test]
fn a_filter_switch_the_store_refuses_keeps_its_stored_value_warns_and_changes_no_lists() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = open(&dir);
    let switches = shell.set_switches();
    let writer = store::Store::open(dir.path()).unwrap();
    writer
        .batch(|s| {
            s.set_setting("held", "on")?;
            assert!(shell.toggle_set_switch("block_malware").is_none(), "no sets change after a failed write");
            assert!(!shell.set_filter_switch("block_ads", false));
            Ok(())
        })
        .unwrap();
    assert!(shell.filter_switch("block_malware") && shell.filter_switch("block_ads"));
    assert_eq!(shell.set_switches(), switches);
    assert_eq!(shell.notice.as_deref(), Some("Tarn could not save this setting."));
    assert_eq!(shell.notice_tone(), browser_core::toast::Tone::Warning);
}
