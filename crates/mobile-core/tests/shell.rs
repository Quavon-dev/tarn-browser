// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use mobile_core::data::{Memory, Platform};
use mobile_core::events::Answer;
use mobile_core::shell::{Effect, Shell};
use serde_json::{Value, json};
use shield::ShieldLevel;

type TestShell = Shell<Memory>;

fn add_space<D: Platform>(shell: &mut Shell<D>, name: &str) -> bool {
    let mut draft = shell.space_draft(None);
    draft.name = name.into();
    shell.save_space(&draft)
}

fn add_profile<D: Platform>(shell: &mut Shell<D>, name: &str) -> bool {
    let mut draft = shell.space_draft(None);
    draft.profile = None;
    draft.profile_name = name.into();
    draft.name = "Home".into();
    shell.save_space(&draft)
}

fn live_tabs() -> usize {
    browser_core::settings::LIVE_TABS[mobile_core::shell::LIVE_TABS_DEFAULT].parse().unwrap()
}

fn open() -> (tempfile::TempDir, TestShell) {
    let dir = tempfile::tempdir().unwrap();
    let shell = TestShell::open(dir.path());
    (dir, shell)
}

fn active(shell: &TestShell) -> browser_core::tabs::TabKey {
    shell.model.active.expect("an active tab")
}

fn finish(shell: &mut TestShell, url: &str, title: &str) {
    let key = active(shell);
    let page = json!({ "url": url, "title": title, "canGoBack": true, "canGoForward": false });
    shell.event(key, "committed", &page, 1);
    shell.event(key, "finished", &page, 2);
}

#[test]
fn a_fresh_app_shows_one_empty_tab_without_a_load() {
    let (_dir, shell) = open();
    assert_eq!(shell.tab_count(), 1);
    let views = shell.views();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].load, None);
    assert_eq!(views[0].level, ShieldLevel::Standard);
    assert!(!views[0].profile.starts_with("private:"));
}

#[test]
fn the_address_bar_loads_urls_and_searches_with_a_new_seq_each_time() {
    let (_dir, mut shell) = open();
    shell.navigate("example.com");
    let first = shell.views()[0].load.clone().unwrap();
    assert_eq!(first.url, "https://example.com/");
    shell.navigate("example.com");
    let again = shell.views()[0].load.clone().unwrap();
    assert_eq!(again.url, first.url);
    assert!(again.seq > first.seq, "the same URL loads again");
    shell.set_search_engine(1);
    shell.navigate("rust lifetimes");
    assert_eq!(shell.views()[0].load.clone().unwrap().url, "https://www.startpage.com/sp/search?query=rust+lifetimes");
}

#[test]
fn only_open_file_marks_its_load_as_a_file() {
    let (_dir, mut shell) = open();
    shell.navigate("example.com");
    let url = browser_core::open_file::stage(&shell.opened_dir(), "page.html", b"<p>hi</p>").unwrap();
    shell.open_file(&url);
    let views = shell.views();
    let load = |key| views.iter().find(|v| v.key == key).and_then(|v| v.load.clone()).unwrap();
    let opened = load(active(&shell));
    assert_eq!((opened.url.as_str(), opened.file), (url.as_str(), true));
    assert_eq!(shell.tab_title(active(&shell)), "page.html", "a file without a title shows its name");
    assert!(views.iter().filter(|v| v.key != active(&shell)).all(|v| v.load.as_ref().is_none_or(|l| !l.file)));
    shell.navigate(url.as_str());
    let typed = shell.views().into_iter().find(|v| v.key == active(&shell)).and_then(|v| v.load).unwrap();
    assert!(typed.seq == opened.seq || !typed.file, "a typed file: address is not an Open File");
}

#[test]
fn closing_the_private_space_deletes_its_opened_files() {
    let (dir, mut shell) = open();
    let kept = browser_core::open_file::stage(&shell.opened_dir(), "a.html", b"a").unwrap().to_file_path().unwrap();
    shell.enter_private();
    assert!(shell.model.private());
    let private = browser_core::open_file::stage(&shell.opened_dir(), "b.html", b"b").unwrap().to_file_path().unwrap();
    shell.close_private();
    assert!(kept.exists() && !private.exists());
    drop(shell);
    TestShell::open(dir.path());
    assert!(!kept.exists(), "a launch clears every staged copy");
}

#[test]
fn a_slept_file_tab_wakes_as_open_file() {
    let (_dir, mut shell) = open();
    let url = browser_core::open_file::stage(&shell.opened_dir(), "page.html", b"<p>hi</p>").unwrap();
    shell.open_file(&url);
    let file = active(&shell);
    finish(&mut shell, url.as_str(), "page.html");
    for n in 0..live_tabs() {
        shell.new_tab(Some(&format!("https://t{n}.test/")));
    }
    assert!(shell.views().iter().all(|v| v.key != file), "the file tab sleeps");
    shell.activate(file);
    let load = |shell: &TestShell| shell.views().into_iter().find(|v| v.key == file).and_then(|v| v.load).map(|l| (l.url, l.file));
    assert_eq!(load(&shell), Some((url.to_string(), true)));
    let home = shell.model.space_ix;
    let draft = shell.space_draft(None);
    assert!(shell.save_space(&draft));
    let other = shell.model.space_ix;
    shell.switch_space(home);
    assert!(shell.move_tab(file, other));
    shell.switch_space(other);
    shell.activate(file);
    assert_eq!(load(&shell), Some((url.to_string(), true)), "and so does one moved to another space");
}

#[test]
fn a_burner_shows_a_second_file_in_a_fresh_view() {
    let (_dir, mut shell) = open();
    shell.open_burner();
    let key = active(&shell);
    let first = browser_core::open_file::stage(&shell.opened_dir(), "a.html", b"a").unwrap();
    shell.open_file(&first);
    let born = shell.model.lifecycle.born(key);
    let second = browser_core::open_file::stage(&shell.opened_dir(), "b.html", b"b").unwrap();
    shell.open_file(&second);
    assert_eq!(active(&shell), key);
    assert!(shell.model.lifecycle.born(key).is_some() && shell.model.lifecycle.born(key) != born);
    let load = shell.views().into_iter().find(|v| v.key == key).and_then(|v| v.load).unwrap();
    assert_eq!((load.url.as_str(), load.file), (second.as_str(), true));
}

#[test]
fn burning_deletes_the_burners_opened_files() {
    let (_dir, mut shell) = open();
    shell.open_burner();
    assert!(shell.in_burner());
    let burned = browser_core::open_file::stage(&shell.opened_dir(), "c.pdf", b"c").unwrap().to_file_path().unwrap();
    shell.burn();
    assert!(!burned.exists());
}

#[test]
fn rejected_and_external_input_never_loads() {
    let (_dir, mut shell) = open();
    shell.navigate("javascript:alert(1)");
    assert!(shell.notice.is_some());
    assert_eq!(shell.views()[0].load, None);
    shell.navigate("mailto:a@example.com");
    assert_eq!(shell.external.as_ref().map(|(_, u)| u.as_str()), Some("mailto:a@example.com"));
    assert_eq!(shell.confirm_external(false), vec![]);
    assert!(shell.external.is_none());
    shell.navigate("mailto:a@example.com");
    assert_eq!(shell.confirm_external(true), vec![Effect::Open("mailto:a@example.com".into())]);
}

#[test]
fn a_hand_off_names_the_page_that_asked_and_none_for_a_typed_one() {
    let (_dir, mut shell) = open();
    shell.navigate("https://news.test/");
    finish(&mut shell, "https://news.test/", "News");
    let key = active(&shell);
    shell.event(key, "external", &json!({ "url": "mailto:a@example.com", "origin": "https://news.test" }), 1);
    assert_eq!(shell.external_origin.as_deref(), Some("https://news.test"));
    shell.confirm_external(false);
    shell.navigate("mailto:b@example.com");
    assert_eq!(shell.external_origin, None, "the user typed it");
}

#[test]
fn history_feeds_suggestions_and_titles_follow() {
    let (_dir, mut shell) = open();
    shell.navigate("https://docs.rs/");
    finish(&mut shell, "https://docs.rs/", "Docs.rs");
    shell.event(active(&shell), "title", &json!({ "title": "Docs.rs — crates" }), 3);
    shell.navigate("https://example.com/");
    finish(&mut shell, "https://example.com/", "Example Domain");
    let found = shell.suggestions("doc", "docs").0;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "Docs.rs — crates");
    assert!(shell.suggestions("", " ").0.is_empty());
    assert_eq!(shell.history().len(), 2);
    assert_eq!(shell.model.active_tab().unwrap().title, "Example Domain");
}

#[test]
fn only_addresses_the_user_opened_complete() {
    let (_dir, mut shell) = open();
    shell.navigate("https://docs.rs/");
    finish(&mut shell, "https://docs.rs/", "Docs.rs");
    finish(&mut shell, "https://evil.test/", "Planted");
    finish(&mut shell, "https://evil.test/", "Planted");
    shell.navigate("https://example.com/");
    finish(&mut shell, "https://example.com/", "Example");
    let suffix = |shell: &TestShell, typed: &str, value: &str| shell.suggestions(typed, value).1.map(|c| c.suffix);
    assert_eq!(suffix(&shell, "d", "do").as_deref(), Some("cs.rs"));
    assert_eq!(suffix(&shell, "e", "ev"), None, "a page led there, however often");
    assert_eq!(suffix(&shell, "e", "ex").as_deref(), Some("ample.com"));
    shell.navigate("https://paypal.com/");
    finish(&mut shell, "https://paypal.com.evil.test/", "Redirected");
    assert_eq!(suffix(&shell, "p", "pa"), None, "a redirect to another host, though its tab is open");
}

#[test]
fn tabs_open_close_and_reopen() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.test/");
    let first = active(&shell);
    let second = shell.new_tab(Some("https://b.test/")).unwrap();
    assert_eq!(shell.tab_count(), 2);
    assert_eq!(active(&shell), second);
    finish(&mut shell, "https://b.test/page", "B");
    shell.close_tab(second);
    assert_eq!(shell.tab_count(), 1);
    assert_eq!(active(&shell), first);
    assert!(shell.reopen_closed());
    assert_eq!(shell.tab_count(), 2);
    let reopened = active(&shell);
    assert_ne!(reopened, first);
    assert_eq!(shell.views().iter().find(|v| v.key == reopened).unwrap().load.as_ref().unwrap().url, "https://b.test/page");
    shell.close_tab(first);
    shell.close_tab(reopened);
    assert_eq!(shell.tab_count(), 1, "closing the last tab leaves an empty one");
}

#[test]
fn an_empty_tab_closed_while_its_first_page_loads_reopens_at_that_page() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.test/");
    let empty = shell.new_tab(None).unwrap();
    shell.navigate("https://b.test/");
    shell.close_tab(empty);
    assert!(shell.reopen_closed());
    let reopened = active(&shell);
    assert_eq!(shell.views().iter().find(|v| v.key == reopened).unwrap().load.as_ref().unwrap().url, "https://b.test/");
}

#[test]
fn a_tab_whose_first_page_never_loaded_reopens_at_it_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut shell = TestShell::open(dir.path());
        shell.navigate("https://a.test/");
        finish(&mut shell, "https://a.test/", "A");
        shell.new_tab(None);
        shell.navigate("https://b.test/");
        shell.open_typed_in_new_tab("https://c.test/");
        shell.new_tab(None);
    }
    let shell = TestShell::open(dir.path());
    let mut urls: Vec<_> = shell.model.tabs.iter().map(|t| t.url.as_str()).collect();
    urls.sort();
    assert_eq!(urls, ["", "https://a.test/", "https://b.test/", "https://c.test/"]);
}

#[test]
fn what_new_tab_opens_gets_a_tab_and_nothing_else_does() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.test/");
    let first = active(&shell);
    shell.navigate_typed("https://b.test/");
    assert_eq!((shell.tab_count(), active(&shell)), (1, first), "typing over a page loads in its tab");
    shell.open_typed_in_new_tab("https://c.test/");
    assert_eq!(shell.tab_count(), 2);
    assert_ne!(active(&shell), first);
    assert!(!shell.reopen_closed(), "nothing was created and thrown away");
}

#[test]
fn only_recent_tabs_keep_a_view() {
    let (_dir, mut shell) = open();
    for n in 0..10 {
        shell.new_tab(Some(&format!("https://t{n}.test/")));
    }
    assert_eq!(shell.views().len(), live_tabs());
}

#[test]
fn the_private_space_uses_its_own_ephemeral_store_and_forgets_everything() {
    let (_dir, mut shell) = open();
    let normal = shell.views()[0].profile.clone();
    shell.enter_private();
    assert!(shell.model.private());
    let first_session = shell.views()[0].profile.clone();
    assert!(first_session.starts_with("private:"));
    shell.navigate("https://secret.test/");
    finish(&mut shell, "https://secret.test/", "Secret");
    assert_eq!(shell.history().len(), 1);
    shell.close_private();
    assert!(!shell.model.private());
    assert_eq!(shell.views()[0].profile, normal);
    assert!(shell.core.disk.history(1, 10).unwrap().iter().all(|h| !h.url.contains("secret")), "nothing reaches disk");
    shell.enter_private();
    assert_ne!(shell.views()[0].profile, first_session, "a new session gets a new store");
    assert!(shell.history().is_empty());
    assert_eq!(shell.tab_count(), 1);
}

#[test]
fn spaces_and_profiles_have_their_own_tabs_and_stores() {
    let (_dir, mut shell) = open();
    let personal = shell.views()[0].profile.clone();
    assert!(add_space(&mut shell, "Work"));
    assert_eq!(shell.views()[0].profile, personal, "a space of the same profile shares its store");
    assert!(add_profile(&mut shell, "Banking"));
    let banking = shell.views()[0].profile.clone();
    assert_ne!(banking, personal);
    let names: Vec<(String, String)> = shell.spaces().into_iter().map(|s| (s.name, s.profile)).collect();
    assert_eq!(names, [("Home".into(), "Personal".into()), ("Work".into(), "Personal".into()), ("Home".into(), "Banking".into())]);
    shell.switch_space(0);
    assert_eq!(shell.views()[0].profile, personal);
}

#[test]
fn space_drafts_create_edit_and_add_a_profile_only_when_saved() {
    let (_dir, mut shell) = open();
    let mut draft = shell.space_draft(None);
    assert_eq!(draft.name, "Space 2");
    draft.name = "Work".into();
    draft.icon = "code".into();
    assert!(shell.save_space(&draft));
    let work = shell.model.space_ix;
    assert_eq!(shell.model.spaces[work].space.name, "Work", "a new space is switched to");

    let mut edit = shell.space_draft(Some(work));
    edit.name = "Home".into();
    assert!(!shell.save_space(&edit), "a name taken in the profile is refused");
    edit.name = "Code".into();
    edit.color = "blue".into();
    assert_eq!(shell.model.spaces[work].space.name, "Work", "nothing changes before Save");
    assert!(shell.save_space(&edit));
    assert_eq!((shell.model.spaces[work].space.name.as_str(), shell.model.spaces[work].space.color.as_str()), ("Code", "blue"));

    let mut fresh = shell.space_draft(None);
    fresh.profile = None;
    fresh.profile_name = "Banking".into();
    fresh.profile_color = "green".into();
    assert!(shell.save_space(&fresh));
    let names: Vec<(String, String)> = shell.spaces().into_iter().map(|s| (s.name, s.profile)).collect();
    assert_eq!(names, [("Home".into(), "Personal".into()), ("Code".into(), "Personal".into()), ("Space 3".into(), "Banking".into())]);
    assert_eq!(shell.model.current_space().map(|s| s.space.name.as_str()), Some("Space 3"));
}

#[test]
fn a_paused_site_and_its_pop_up_rule_reach_the_component_and_can_be_taken_back() {
    use engine::nav_policy::PopupRule;
    let (_dir, mut shell) = open();
    let none = json!({ "paused": [], "exceptions": [], "popups": {} });
    shell.set_site_paused(true);
    assert_eq!(shell.views()[0].blocking, none, "a start page has no site to pause");
    shell.navigate("https://news.test/");
    finish(&mut shell, "https://news.test/a", "News");
    shell.set_site_paused(true);
    shell.set_site_popups(PopupRule::Allow);
    assert!(shell.site_paused());
    assert_eq!(shell.paused_sites(), ["news.test"]);
    assert_eq!(shell.site_popups(), PopupRule::Allow);
    assert_eq!(shell.views()[0].blocking, json!({ "paused": ["news.test"], "exceptions": [], "popups": { "https://news.test": "allow" } }));
    shell.set_site_paused(false);
    shell.set_site_popups(PopupRule::Default);
    assert_eq!(shell.views()[0].blocking, none);
}

#[test]
fn typed_words_are_searched_and_addresses_opened() {
    let (_dir, shell) = open();
    assert!(shell.searches("mountain lake") && shell.searches("tarn"));
    assert!(!shell.searches("news.test/a") && !shell.searches("https://news.test") && !shell.searches(" "));
}

#[test]
fn the_first_row_says_what_go_does_with_what_is_typed() {
    let (_dir, mut shell) = open();
    shell.set_setting_on(browser_core::settings::SEARCH_SHORTCUTS, true);
    let row = |text: &str| {
        let (does, glyph) = shell.first_row(text);
        format!("{does} / {glyph}")
    };
    let engine = browser_core::command::ENGINES[shell.search_engine()].name;
    assert_eq!(row("mountain lake"), format!("Search {engine} / search"));
    assert_eq!(row("!w lake"), "Search Wikipedia / search");
    assert_eq!(row("news.test/a"), "Open / globe");
    assert_eq!(row("mailto:a@b.test"), "Open in another app (mailto) / external-link");
    assert_eq!(row("javascript:alert(1)"), "This kind of address cannot be opened / triangle-alert");
}

#[test]
fn site_and_default_levels_reach_the_component() {
    let (_dir, mut shell) = open();
    shell.navigate("https://news.test/");
    finish(&mut shell, "https://news.test/a", "News");
    assert_eq!(shell.site_level(), Some(ShieldLevel::Standard));
    assert!(shell.set_site_level(Some(ShieldLevel::Strict)));
    assert_eq!(shell.site_level(), Some(ShieldLevel::Strict));
    assert_eq!(shell.views()[0].levels.get("news.test").map(String::as_str), Some("strict"));
    assert!(shell.set_site_level(None));
    assert_eq!(shell.views()[0].levels.keys().collect::<Vec<_>>(), ["*"], "only the profile's own level is left");
    assert_eq!(shell.views()[0].lists, ["ads", "cosmetic", "trackers", "malware", "annoyances"]);
    let store = shell.views()[0].profile.clone();
    assert!(shell.set_default_level(ShieldLevel::Lockdown));
    let view = &shell.views()[0];
    assert_eq!(view.level, ShieldLevel::Lockdown);
    assert_eq!(view.levels.get("*").map(String::as_str), Some("lockdown"));
    assert!(view.profile.starts_with("private:"), "Lockdown keeps website data in memory");
    assert!(shell.set_default_level(ShieldLevel::Standard));
    assert_eq!(shell.views()[0].profile, store);
}

#[test]
fn settings_persist() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut shell = TestShell::open(dir.path());
        shell.set_search_engine(2);
        assert!(shell.filter_switch("block_ads"));
        shell.set_filter_switch("block_ads", false);
    }
    let shell = TestShell::open(dir.path());
    assert_eq!(shell.search_engine(), 2);
    assert!(!shell.filter_switch("block_ads"));
}

#[test]
fn clear_data_empties_history_and_downloads() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.test/");
    finish(&mut shell, "https://a.test/", "A");
    shell.event(active(&shell), "download", &json!({ "state": "finished", "name": "a.pdf", "path": "/Documents/Downloads/a.pdf" }), 5);
    assert_eq!(shell.downloads().len(), 1);
    assert_eq!(shell.downloads()[0].path, "/Documents/Downloads/a.pdf");
    shell.clear_data();
    assert!(shell.history().is_empty() && shell.downloads().is_empty());
}

#[test]
fn history_loses_one_page_or_a_range() {
    use browser_core::library::HistoryRange;
    let (_dir, mut shell) = open();
    for (url, title) in [("https://a.test/", "A"), ("https://b.test/", "B")] {
        shell.navigate(url);
        finish(&mut shell, url, title);
    }
    shell.remove_history_url("https://a.test/");
    assert_eq!(shell.history().iter().map(|h| h.url.as_str()).collect::<Vec<_>>(), ["https://b.test/"]);
    let (private, profile) = shell.model.profile().unwrap();
    for (url, ago) in [("https://old.test/", 2 * 3_600_000), ("https://new.test/", 60_000)] {
        shell.core.store(private).add_history(profile, url, "", browser_core::now() - ago, false).unwrap();
    }
    shell.clear_history(HistoryRange::LastHour);
    let urls: Vec<String> = shell.history().into_iter().map(|h| h.url).collect();
    assert!(urls.iter().any(|u| u == "https://old.test/") && !urls.iter().any(|u| u == "https://new.test/"), "only the last hour goes: {urls:?}");
    shell.clear_history(HistoryRange::All);
    assert!(shell.history().is_empty());
    let (today, yesterday) = shell.day_starts(browser_core::now());
    assert!(yesterday < today && today <= browser_core::now());
}

#[test]
fn only_choosing_lockdown_asks_before_it_deletes_site_data() {
    let (_dir, mut shell) = open();
    assert_eq!(shell.shield_wipes_data(ShieldLevel::Strict), None);
    assert!(shell.shield_wipes_data(ShieldLevel::Lockdown).is_some());
    assert!(shell.set_default_level(ShieldLevel::Lockdown));
    assert_eq!(shell.shield_wipes_data(ShieldLevel::Lockdown), None, "already in Lockdown");
}

#[test]
fn prompts_queue_answer_and_remember_permissions() {
    let (_dir, mut shell) = open();
    let key = active(&shell);
    let alert = json!({ "id": 7, "kind": "text", "origin": "https://a.test", "message": "Name?", "default": "x" });
    assert_eq!(shell.event(key, "prompt", &alert, 1), vec![]);
    assert_eq!(shell.prompts.len(), 1);
    let answer = Answer { accept: true, text: Some("Ada".into()), user: None, password: None, remember: false };
    assert_eq!(shell.answer(answer), vec![Effect::Command(key, "answer", json!({ "id": 7, "accept": true, "text": "Ada" }))]);
    let camera = json!({ "id": 8, "kind": "camera", "origin": "https://a.test" });
    shell.event(key, "prompt", &camera, 2);
    let deny = Answer { accept: false, text: None, user: None, password: None, remember: true };
    shell.answer(deny);
    let again = json!({ "id": 9, "kind": "camera", "origin": "https://a.test" });
    assert_eq!(shell.event(key, "prompt", &again, 3), vec![Effect::Command(key, "answer", json!({ "id": 9, "accept": false }))]);
    assert!(shell.prompts.is_empty(), "a remembered decision is not asked again");
    shell.event(key, "prompt", &json!({ "id": 10, "kind": "camera", "origin": "https://b.test" }), 4);
    assert_eq!(shell.prompts.len(), 1, "other sites still ask");
    shell.close_tab(key);
    assert!(shell.prompts.is_empty(), "a closed tab's prompts go with it");
}

#[test]
fn a_crashed_tab_reloads_once_until_a_page_finishes() {
    let (_dir, mut shell) = open();
    let key = active(&shell);
    assert_eq!(shell.event(key, "crashed", &Value::Null, 1_000), vec![Effect::Command(key, "reload", Value::Null)]);
    assert_eq!(shell.event(key, "crashed", &Value::Null, 3_600_000), vec![], "a second crash before the page finished stays");
    assert!(shell.active_page().unwrap().error.is_some());
    shell.event(key, "finished", &json!({ "url": "https://a.test/", "title": "A" }), 3_600_001);
    assert_eq!(shell.event(key, "crashed", &Value::Null, 3_600_002), vec![Effect::Command(key, "reload", Value::Null)]);
}

#[test]
fn pulling_a_page_down_reloads_the_tab_it_shows() {
    let (_dir, mut shell) = open();
    shell.set_wide(true);
    let a = active(&shell);
    let b = shell.new_tab(Some("https://b.example/")).unwrap();
    assert_eq!(shell.event(b, "pullReload", &Value::Null, 1), shell.active_command("reload", Value::Null));
    shell.activate(a);
    shell.split_with(b);
    shell.activate(a);
    assert_eq!(shell.event(b, "pullReload", &Value::Null, 2), vec![Effect::Command(b, "reload", Value::Null)], "a split pane reloads itself");
    shell.close_tab(b);
    assert_eq!(shell.event(b, "pullReload", &Value::Null, 3), vec![], "a closed tab reloads nothing");
}

#[test]
fn popups_open_tabs_and_failures_show() {
    let (_dir, mut shell) = open();
    shell.navigate("https://opener.test/");
    finish(&mut shell, "https://opener.test/page", "Opener");
    let key = active(&shell);
    shell.event(key, "popup", &json!({ "url": "https://pop.test/" }), 1);
    assert_eq!(shell.tab_count(), 2);
    let load = shell.views().into_iter().find(|v| Some(v.key) == shell.model.active).unwrap().load.unwrap();
    assert_eq!(load.url, "https://pop.test/");
    assert_eq!(load.opener.as_deref(), Some("https://opener.test/page"), "a popup is judged from its opener's page");
    let pop = active(&shell);
    shell.event(pop, "failed", &json!({ "url": "https://pop.test/", "message": "offline" }), 2);
    assert_eq!(shell.active_page().unwrap().error.as_deref(), Some("offline"));
    assert!(shell.dismiss_error().is_empty());
    assert_eq!(shell.active_page().unwrap().error, None);
    shell.event(pop, "blocked", &json!({ "url": "http://192.168.1.1/", "reason": "local_network" }), 3);
    assert!(shell.notice.as_deref().unwrap().contains("local network"));
    shell.event(pop, "found", &json!({ "matched": 3 }), 4);
    assert_eq!(shell.found, Some((3, None)));
    shell.event(pop, "found", &json!({ "matched": 3, "current": 2 }), 4);
    assert_eq!(shell.found, Some((3, Some(2))));
    assert_eq!(shell.zoom(9.0), vec![Effect::Command(pop, "zoom", json!({ "factor": 3.0 }))]);
}

#[test]
fn open_anyway_loads_a_refused_local_address_as_a_typed_load_once() {
    let (_dir, mut shell) = open();
    shell.navigate("https://evil.test/");
    finish(&mut shell, "https://evil.test/", "Evil");
    let key = active(&shell);
    shell.event(key, "blocked", &json!({ "url": "http://192.168.1.1/admin", "reason": "local_network" }), 2);
    assert_eq!(shell.notice.as_deref(), Some("An address on your local network was blocked: 192.168.1.1/admin"));
    assert!(shell.can_open_anyway());
    let before = shell.views()[0].load.clone().unwrap().seq;
    assert!(shell.open_anyway());
    let load = shell.views()[0].load.clone().unwrap();
    assert_eq!((load.url.as_str(), load.opener), ("http://192.168.1.1/admin", None), "a shell load without an opener is the user's own");
    assert!(load.seq > before);
    assert!(!shell.open_anyway(), "the offer is used once");

    shell.event(key, "blocked", &json!({ "url": "http://u:p@10.0.0.1/", "reason": "local_network" }), 3);
    assert!(!shell.can_open_anyway(), "no offer for an address with credentials");
    shell.event(key, "blocked", &json!({ "url": "http://10.0.0.1/", "reason": "local_network" }), 4);
    let shown = shell.pages[&key].committed.clone();
    shell.event(key, "committed", &json!({ "url": shown }), 5);
    assert!(shell.can_open_anyway(), "Android loads the page before again");
    shell.event(key, "committed", &json!({ "url": "https://next.test/" }), 5);
    assert!(!shell.can_open_anyway(), "the offer goes with the next page");
    assert_eq!(shell.notice, None);
    shell.event(key, "blocked", &json!({ "url": "http://10.0.0.1/", "reason": "local_network" }), 6);
    shell.notice = Some("Tab closed".into());
    assert!(!shell.open_anyway(), "another notice replaced the offer");
}

#[test]
fn a_tab_whose_only_load_was_refused_says_why_until_it_is_answered() {
    let (_dir, mut shell) = open();
    let refuse = |shell: &mut Shell<Memory>| {
        shell.open_app_links(vec!["http://10.0.0.1/".into()], std::time::Instant::now());
        let key = active(shell);
        shell.event(key, "blocked", &json!({ "url": "http://10.0.0.1/", "reason": "local_network" }), 1);
        assert!(shell.notice_held() && shell.can_open_anyway(), "an empty tab would say nothing once the notice went");
        key
    };
    let first = active(&shell);
    let key = refuse(&mut shell);
    shell.activate(first);
    assert_eq!(shell.notice, None, "it belongs to its tab");
    shell.activate(key);
    assert!(shell.notice_held() && shell.can_open_anyway());
    shell.notice = Some("Tab closed".into());
    assert!(!shell.notice_held());
    shell.dismiss_notice();
    assert!(shell.notice_held() && shell.can_open_anyway(), "it comes back after another notice");
    assert!(shell.open_anyway());
    assert_eq!(shell.notice, None);
    finish(&mut shell, "http://10.0.0.1/", "Router");
    shell.event(key, "blocked", &json!({ "url": "http://10.0.0.2/", "reason": "local_network" }), 2);
    assert!(shell.can_open_anyway() && !shell.notice_held(), "over a page the notice goes by itself");

    refuse(&mut shell);
    shell.dismiss_notice();
    assert!(shell.notice.is_none() && !shell.can_open_anyway(), "dismissed for good");
    refuse(&mut shell);
    shell.navigate("https://a.test/");
    assert_eq!(shell.notice, None, "another load takes its place");
}

#[test]
fn shield_rule_and_popup_blocks_never_offer_open_anyway() {
    let (_dir, mut shell) = open();
    shell.navigate("https://news.test/");
    finish(&mut shell, "https://news.test/", "News");
    let key = active(&shell);
    shell.event(key, "blocked", &json!({ "url": "https://tracker.example/pixel", "reason": "shield" }), 2);
    assert_eq!(shell.notice.as_deref(), Some("Shield blocked this address."));
    assert!(!shell.can_open_anyway());
    assert!(!shell.open_anyway());
    shell.event(key, "blocked", &json!({ "url": "http://192.168.1.1/", "reason": "shield", "popup": true }), 3);
    assert!(!shell.can_open_anyway(), "a pop-up the page opened is never the user's own load");
    shell.event(key, "blocked", &json!({ "url": "https://tracker.example/pixel", "reason": "local_network" }), 4);
    assert!(!shell.can_open_anyway(), "only an address on the local network");
}

#[test]
fn a_space_round_trip_reloads_the_page_the_tab_shows_and_drops_its_prompts() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.test/");
    finish(&mut shell, "https://b.test/later", "B");
    let key = active(&shell);
    shell.event(key, "prompt", &json!({ "id": 1, "kind": "alert", "origin": "https://b.test" }), 3);
    assert!(add_space(&mut shell, "Work"));
    assert!(shell.prompts.is_empty(), "a hidden tab's view is gone, and its prompts with it");
    shell.switch_space(0);
    assert_eq!(active(&shell), key);
    assert_eq!(shell.views()[0].load.as_ref().unwrap().url, "https://b.test/later");
}

#[test]
fn an_evicted_tab_loses_its_prompts() {
    let (_dir, mut shell) = open();
    let first = active(&shell);
    shell.event(first, "prompt", &json!({ "id": 1, "kind": "alert", "origin": "https://a.test" }), 1);
    for n in 0..live_tabs() {
        shell.new_tab(Some(&format!("https://t{n}.test/")));
    }
    assert!(shell.prompts.is_empty());
}

#[test]
fn closing_the_private_space_keeps_lockdown_profiles_stores() {
    let (_dir, mut shell) = open();
    shell.set_default_level(ShieldLevel::Lockdown);
    let lockdown = shell.views()[0].profile.clone();
    shell.enter_private();
    shell.close_private();
    assert_eq!(shell.views()[0].profile, lockdown);
}

#[test]
fn background_tabs_cannot_take_over_the_screen_or_the_external_prompt() {
    let (_dir, mut shell) = open();
    let background = active(&shell);
    let front = shell.new_tab(Some("https://front.test/")).unwrap();
    shell.event(background, "prompt", &json!({ "id": 1, "kind": "alert", "origin": "https://bg.test" }), 1);
    assert!(shell.active_prompt().is_none(), "a background tab's prompt waits");
    let ok = Answer { accept: true, text: None, user: None, password: None, remember: false };
    assert_eq!(shell.answer(ok.clone()), vec![], "and is not answered from another tab");
    shell.event(background, "external", &json!({ "url": "evil:x", "origin": "https://evil.test" }), 2);
    assert!(shell.external.is_none());
    shell.event(front, "external", &json!({ "url": "mailto:a@b.test" }), 3);
    shell.event(front, "external", &json!({ "url": "evil:swap" }), 4);
    assert_eq!(shell.external.as_ref().map(|(_, u)| u.as_str()), Some("mailto:a@b.test"), "a pending choice is never replaced");
    shell.activate(background);
    assert_eq!(shell.answer(ok), vec![Effect::Command(background, "answer", json!({ "id": 1, "accept": true }))]);
}

#[test]
fn a_tab_queues_at_most_eight_prompts() {
    let (_dir, mut shell) = open();
    let key = active(&shell);
    for id in 0..8 {
        assert_eq!(shell.event(key, "prompt", &json!({ "id": id, "kind": "alert", "origin": "https://a.test" }), 1), vec![]);
    }
    assert_eq!(
        shell.event(key, "prompt", &json!({ "id": 8, "kind": "alert", "origin": "https://a.test" }), 1),
        vec![Effect::Command(key, "answer", json!({ "id": 8, "accept": false }))]
    );
}

#[test]
fn embedded_frames_permissions_are_never_remembered() {
    let (_dir, mut shell) = open();
    let key = active(&shell);
    let framed = json!({ "id": 1, "kind": "camera", "origin": "https://widget.test", "topOrigin": "https://site.test" });
    shell.event(key, "prompt", &framed, 1);
    assert!(!shell.active_prompt().unwrap().rememberable());
    shell.answer(Answer { accept: true, text: None, user: None, password: None, remember: true });
    let again = json!({ "id": 2, "kind": "camera", "origin": "https://widget.test" });
    assert_eq!(shell.event(key, "prompt", &again, 2), vec![], "nothing was stored for the widget");
}

#[test]
fn the_top_pages_own_permission_is_remembered_when_the_component_names_it() {
    let (_dir, mut shell) = open();
    let key = active(&shell);
    let own = json!({ "id": 1, "kind": "location", "origin": "https://site.test", "topOrigin": "https://site.test" });
    shell.event(key, "prompt", &own, 1);
    assert!(shell.active_prompt().unwrap().rememberable());
    shell.answer(Answer { accept: true, text: None, user: None, password: None, remember: true });
    let again = json!({ "id": 2, "kind": "location", "origin": "https://site.test", "topOrigin": "https://site.test" });
    assert_eq!(shell.event(key, "prompt", &again, 2), vec![Effect::Command(key, "answer", json!({ "id": 2, "accept": true }))]);
}

#[test]
fn protected_media_is_asked_and_remembered_but_declined_in_private_and_burner_tabs() {
    let (_dir, mut shell) = open();
    let drm = |id: u64| json!({ "id": id, "kind": "protected media", "origin": "https://tv.test", "topOrigin": "https://tv.test" });
    let key = active(&shell);
    assert_eq!(shell.event(key, "prompt", &drm(1), 1), vec![]);
    assert!(shell.active_prompt().is_some(), "a profile tab asks");
    shell.answer(Answer { accept: true, text: None, user: None, password: None, remember: true });
    assert_eq!(shell.event(key, "prompt", &drm(2), 2), vec![Effect::Command(key, "answer", json!({ "id": 2, "accept": true }))]);
    shell.enter_private();
    let private = active(&shell);
    assert_eq!(shell.event(private, "prompt", &drm(3), 3), vec![Effect::Command(private, "answer", json!({ "id": 3, "accept": false }))]);
    shell.close_private();
    shell.open_burner();
    let burner = active(&shell);
    assert_eq!(shell.event(burner, "prompt", &drm(4), 4), vec![Effect::Command(burner, "answer", json!({ "id": 4, "accept": false }))]);
    assert!(shell.active_prompt().is_none());
}

#[test]
fn permissions_are_neither_remembered_nor_reused_above_standard() {
    let (_dir, mut shell) = open();
    let always = Answer { accept: true, text: None, user: None, password: None, remember: true };
    let ask = |id: u64| json!({ "id": id, "kind": "camera", "origin": "https://site.test", "topOrigin": "https://site.test" });
    shell.set_default_level(ShieldLevel::Strict);
    let key = active(&shell);
    shell.event(key, "prompt", &ask(1), 1);
    assert!(!shell.remembers(shell.active_prompt().unwrap()));
    shell.answer(always.clone());
    shell.set_default_level(ShieldLevel::Standard);
    let key = active(&shell);
    assert_eq!(shell.event(key, "prompt", &ask(2), 2), vec![], "a Strict answer was not stored");
    assert!(shell.remembers(shell.active_prompt().unwrap()));
    shell.answer(always);
    assert_eq!(shell.event(key, "prompt", &ask(3), 3), vec![Effect::Command(key, "answer", json!({ "id": 3, "accept": true }))]);
    shell.set_default_level(ShieldLevel::Strict);
    let key = active(&shell);
    assert_eq!(shell.event(key, "prompt", &ask(4), 4), vec![], "a stored answer is not reused at Strict");
}

#[test]
fn camera_and_microphone_together_have_an_answer_of_their_own() {
    let (_dir, mut shell) = open();
    let always = Answer { accept: true, text: None, user: None, password: None, remember: true };
    let ask = |id: u64, kind: &str| json!({ "id": id, "kind": kind, "origin": "https://site.test", "topOrigin": "https://site.test" });
    let key = active(&shell);
    let answered = |id: u64, accept: bool| vec![Effect::Command(key, "answer", json!({ "id": id, "accept": accept }))];
    let pair = "camera+microphone";
    let profile = shell.model.profile_of(&shell.core, key).unwrap();
    shell.event(key, "prompt", &ask(1, "camera"), 1);
    shell.answer(always.clone());
    assert_eq!(shell.event(key, "prompt", &ask(2, pair), 2), vec![], "the camera's answer says nothing about the microphone");
    assert!(shell.remembers(shell.active_prompt().unwrap()));
    shell.answer(always);
    assert_eq!(shell.store().permission(profile, "https://site.test", pair).unwrap().as_deref(), Some("allow"));
    assert_eq!(shell.event(key, "prompt", &ask(3, pair), 3), answered(3, true));
    shell.store().set_permission(profile, "https://site.test", "microphone", "deny").unwrap();
    assert_eq!(shell.event(key, "prompt", &ask(4, pair), 4), answered(4, false), "one Deny refuses both");
    assert_eq!(shell.event(key, "prompt", &ask(5, "camera"), 5), answered(5, true));
}

#[test]
fn a_remembered_permission_is_reused_only_in_the_profile_that_stored_it() {
    let (_dir, mut shell) = open();
    let always = Answer { accept: true, text: None, user: None, password: None, remember: true };
    let ask = |id: u64| json!({ "id": id, "kind": "camera", "origin": "https://site.test", "topOrigin": "https://site.test" });
    let personal = active(&shell);
    assert!(add_profile(&mut shell, "Banking"));
    let banking = active(&shell);
    shell.event(banking, "prompt", &ask(1), 1);
    shell.answer(always);
    assert_eq!(shell.event(banking, "prompt", &ask(2), 2), vec![Effect::Command(banking, "answer", json!({ "id": 2, "accept": true }))]);
    shell.switch_space(0);
    assert_eq!(shell.event(personal, "prompt", &ask(3), 3), vec![], "Banking's answer is not reused in the Personal profile");
    assert!(shell.remembers(shell.active_prompt().unwrap()), "the prompt itself still offers Always Allow");
}

#[test]
fn clear_data_gives_lockdown_and_private_profiles_a_fresh_store() {
    let (_dir, mut shell) = open();
    shell.set_default_level(ShieldLevel::Lockdown);
    let before = shell.views()[0].profile.clone();
    shell.clear_data();
    let after = shell.views()[0].profile.clone();
    assert_ne!(before, after);
    assert_eq!(before.rsplit_once(':').unwrap().0, after.rsplit_once(':').unwrap().0, "same profile, new store");
    shell.enter_private();
    let private = shell.views()[0].profile.clone();
    shell.clear_data();
    assert_ne!(shell.views()[0].profile, private);
}

#[test]
fn an_external_choice_goes_away_when_another_tab_is_shown() {
    let (_dir, mut shell) = open();
    let first = active(&shell);
    let second = shell.new_tab(Some("https://b.test/")).unwrap();
    shell.event(second, "external", &json!({ "url": "tel:123" }), 1);
    assert!(shell.external.is_some());
    shell.activate(first);
    assert!(shell.external.is_none());
}

thread_local! {
    static HANDED_OFF: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    static LOOKS: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static LISTS: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

macro_rules! test_platform {
    ($name:ident, $private_process:expr) => {
        struct $name(String);

        impl browser_core::WebsiteData for $name {
            type RuleLists = ();

            fn persistent(uuid: &str, _: &str, _: std::rc::Rc<dyn Fn(engine::Event)>) -> Option<Self> {
                if $private_process { None } else { Some($name(uuid.to_ascii_lowercase())) }
            }

            fn ephemeral(downloads: std::rc::Rc<dyn Fn(engine::Event)>) -> Option<Self> {
                if $private_process {
                    Some($name("private:0123456789abcdef0123456789abcdef".into()))
                } else {
                    Memory::ephemeral(downloads).map(|m| $name(m.store_id()))
                }
            }

            fn wipe_persistent(_: &str) {}

            fn import_cookies(&self, cookies: Vec<engine::cookies::Cookie>, _: i64, done: Box<dyn FnOnce(usize, usize)>) {
                done(0, cookies.len());
            }
        }

        impl Platform for $name {
            type Device = mobile_core::device::Recorder;

            fn store_id(&self) -> String {
                self.0.clone()
            }

            fn private_process() -> bool {
                $private_process
            }

            fn lists_dir() -> Option<std::path::PathBuf> {
                LISTS.with_borrow(Clone::clone)
            }

            fn open_private_space(looks: &str) -> Option<bool> {
                HANDED_OFF.with(|h| h.borrow_mut().push("open"));
                LOOKS.set(looks.to_owned());
                Some(true)
            }

            fn close_private_space() -> Option<bool> {
                if !$private_process {
                    return None;
                }
                HANDED_OFF.with(|h| h.borrow_mut().push("close"));
                Some(true)
            }
        }
    };
}

test_platform!(MainProcess, false);
test_platform!(PrivateProcess, true);

#[test]
fn a_private_space_in_another_process_is_opened_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<MainProcess>::open(dir.path());
    shell.enter_private();
    assert!(!shell.model.private(), "the main process stays where it was");
    assert!(shell.spaces().iter().all(|s| !s.private));
    assert_eq!(HANDED_OFF.with(|h| h.take()), vec!["open"]);
}

#[test]
fn the_private_process_reads_the_main_ones_filter_lists_and_leaves_them_alone() {
    let (main_dir, private_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lists = main_dir.path().join("filters");
    std::fs::create_dir_all(lists.join("bundle.old")).unwrap();
    let state = r#"{ "version": 5, "checked": 0, "created": "" }"#;
    std::fs::write(lists.join("state.json"), state).unwrap();
    LISTS.set(Some(lists.clone()));
    let mut shell = Shell::<PrivateProcess>::open(private_dir.path());
    assert!(shell.filters_held, "pages wait for the installed lists");
    shell.set_filter_updates(true);
    assert!(!shell.filter_updates() && !shell.filters.updates, "the main process downloads them");
    shell.tick(std::time::Instant::now(), true, false);
    let (woken, wakes) = std::sync::mpsc::channel();
    shell.start_filters(std::sync::Arc::new(move || woken.send(()).unwrap_or_default()));
    while shell.filters_held {
        wakes.recv().unwrap();
        shell.run_jobs();
    }
    assert!(wakes.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "nothing further is asked for");
    let mut names: Vec<_> = std::fs::read_dir(&lists).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["bundle.old", "state.json"]);
    assert_eq!(std::fs::read_to_string(lists.join("state.json")).unwrap(), state);
    assert!(!private_dir.path().join("filters").exists());
}

#[test]
fn the_private_process_looks_as_the_main_one_did_when_it_opened() {
    let main_dir = tempfile::tempdir().unwrap();
    let mut main = Shell::<MainProcess>::open(main_dir.path());
    main.set_layout(browser_core::layout::Layout::Touch);
    assert!(browser_core::prefs::ORIGINAL_LOGO.set(&main.core.disk, true));
    main.enter_private();
    assert_eq!(HANDED_OFF.with(|h| h.take()), vec!["open"]);
    let private_dir = tempfile::tempdir().unwrap();
    std::fs::write(private_dir.path().join(mobile_core::shell::LOOKS_FILE), LOOKS.take()).unwrap();
    let private = Shell::<PrivateProcess>::open(private_dir.path());
    assert_eq!(private.layout, browser_core::layout::Layout::Touch);
    assert!(private.switch_on(browser_core::prefs::ORIGINAL_LOGO));
    assert!(!private_dir.path().join(mobile_core::shell::LOOKS_FILE).exists(), "read once");
}

#[test]
fn the_private_process_shows_only_the_private_space_and_closes_through_the_platform() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<PrivateProcess>::open(dir.path());
    assert!(shell.model.private());
    assert!(shell.views()[0].profile.starts_with("private:"));
    assert!(shell.spaces().iter().all(|s| s.private));
    assert!(!add_profile(&mut shell, "Work"), "no persistent profile in the private process");
    shell.close_private();
    assert!(shell.model.private());
    assert_eq!(HANDED_OFF.with(|h| h.take()), vec!["close"]);
}

#[test]
fn the_private_process_reaches_no_other_space_and_offers_no_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<PrivateProcess>::open(dir.path());
    let here = shell.model.space_ix;
    let others: Vec<usize> = (0..shell.model.spaces.len()).filter(|&ix| !shell.model.spaces[ix].private).collect();
    assert!(!others.is_empty(), "the model still lists the normal spaces");
    for ix in others {
        shell.choose_space(ix, 1);
        assert_eq!(shell.model.space_ix, here, "space {ix} is not reachable from the private process");
    }
    for step in [browser_core::sidebar::Step::Next, browser_core::sidebar::Step::Previous] {
        assert_eq!(shell.neighbour_space(step), None);
    }
    assert!(!shell.can_add_space());
    assert!(Shell::<MainProcess>::open(tempfile::tempdir().unwrap().path()).can_add_space());
}

#[test]
fn every_copy_link_says_so_and_copies_only_web_links() {
    let (_dir, mut shell) = open();
    shell.navigate("data:text/html,hi");
    let data = active(&shell);
    assert_eq!(shell.copy_link_of(data, false), None, "a data: page has no link to copy");
    assert_eq!(shell.copy_link_of(data, true), None);
    shell.new_tab(None);
    shell.navigate("https://example.com/?utm_source=x");
    finish(&mut shell, "https://example.com/?utm_source=x", "Example");
    let web = active(&shell);
    shell.notice = None;
    assert_eq!(shell.copy_link(false).as_deref(), Some("https://example.com/?utm_source=x"));
    assert_eq!(shell.notice.as_deref(), Some("Link copied"));
    shell.notice = None;
    assert_eq!(shell.copy_link_of(web, true).as_deref(), Some("https://example.com/"));
    assert!(shell.notice.as_deref().is_some_and(|n| n.starts_with("Link copied")));
}

#[test]
fn closing_a_pinned_tab_or_tile_unloads_it_and_keeps_it() {
    let (_dir, mut shell) = open();
    shell.navigate("https://example.com/");
    let pinned = active(&shell);
    shell.toggle_pin(pinned);
    shell.new_tab(None);
    shell.navigate("https://example.org/");
    let tile = active(&shell);
    browser_core::sidebar::toggle_tile(&mut shell.model, &shell.core, tile);
    for key in [pinned, tile] {
        shell.activate(key);
        shell.close_or_unload(key);
        assert!(shell.model.tab(key).is_some(), "a pinned tab or tile stays in the Mac sidebar");
        assert!(!shell.model.lifecycle.live().any(|k| k == key), "its page is unloaded");
    }
    shell.close_tab(pinned);
    assert!(shell.model.tab(pinned).is_none(), "the touch layout's Close still removes a pinned tab, which it cannot unpin");
}

#[test]
fn closing_several_tabs_says_how_many_and_undoes_together() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.test/");
    let keep = active(&shell);
    for url in ["https://b.test/", "https://c.test/"] {
        shell.new_tab(None);
        shell.navigate(url);
    }
    let others = browser_core::sidebar::other_unpinned(&shell.model, keep);
    assert_eq!(others.len(), 2);
    shell.close_many(&others);
    assert_eq!(shell.notice.as_deref(), Some("2 tabs closed"));
    assert!(shell.can_undo());
    assert!(shell.undo_close());
    assert_eq!(shell.model.tabs.len(), 3, "Undo brings both back");
    shell.close_many(&[]);
    assert_eq!(shell.model.tabs.len(), 3);
}

#[test]
fn a_tab_title_is_the_bounded_shown_title_everywhere() {
    let (_dir, mut shell) = open();
    shell.navigate("https://www.example.com/a?b");
    let key = active(&shell);
    assert_eq!(shell.tab_title(key), "www.example.com", "an untitled page shows its label, not its address");
    finish(&mut shell, "https://www.example.com/a?b", &format!("Bank\u{202e} {}", "x".repeat(900)));
    let title = shell.tab_title(key);
    assert!(title.starts_with("Bank x") && !title.contains('\u{202e}') && title.chars().count() < 500, "{title}");
}

#[test]
fn closing_the_private_space_forgets_its_undo_sort() {
    let (_dir, mut shell) = open();
    shell.enter_private();
    assert!(shell.model.private());
    for url in ["https://github.com/a", "https://gitlab.com/b"] {
        shell.new_tab(None);
        shell.navigate(url);
        finish(&mut shell, url, "");
    }
    shell.clean_up();
    assert!(shell.can_undo_sort(), "the private sort can be undone while the session lasts");
    shell.close_private();
    assert!(shell.sort_undo.is_none(), "no record of the private session's groups outlives it");
}

#[test]
fn a_burner_never_holds_a_sort_and_burning_one_keeps_the_private_spaces() {
    let (_dir, mut shell) = open();
    shell.enter_private();
    for url in ["https://github.com/a", "https://gitlab.com/b"] {
        shell.new_tab(None);
        shell.navigate(url);
        finish(&mut shell, url, "");
    }
    shell.clean_up();
    let sorted = shell.sort_undo.as_ref().map(|(text, _)| text.clone());
    assert!(sorted.is_some() && !shell.model.groups.is_empty());
    shell.open_burner();
    assert!(shell.in_burner());
    for url in ["https://github.com/c", "https://gitlab.com/d"] {
        shell.new_tab(None);
        shell.navigate(url);
        finish(&mut shell, url, "");
    }
    shell.clean_up();
    assert!(shell.model.groups.is_empty(), "a burner's tabs are never sorted");
    assert_eq!(shell.sort_undo.as_ref().map(|(text, _)| text.clone()), sorted, "so the only undo is the private space's");
    shell.burn();
    assert!(!shell.in_burner() && shell.model.private(), "back in the private space, which still exists");
    shell.undo_sort();
    assert!(shell.model.groups.is_empty(), "its sort can still be undone");
    assert!(shell.sort_undo.is_none());
}

#[test]
fn zoom_steps_from_the_page_and_resets() {
    let (_dir, mut shell) = open();
    shell.navigate("https://example.com/");
    let key = active(&shell);
    shell.zoom_by(0.1);
    shell.zoom_by(0.1);
    assert!((shell.pages[&key].zoom - 1.2).abs() < 1e-9);
    shell.zoom_by(0.0);
    assert!((shell.pages[&key].zoom - 1.0).abs() < 1e-9);
}

#[test]
fn a_finished_load_that_never_committed_leaves_the_tab_where_it_was() {
    let (_dir, mut shell) = open();
    shell.navigate("https://public.test/redirect");
    let key = active(&shell);
    let refused = json!({ "url": "http://localhost:8771/local", "title": "", "canGoBack": false, "canGoForward": false });
    shell.event(key, "finished", &refused, 1);
    assert_eq!(shell.active_url(), "https://public.test/redirect");
    assert!(!shell.model.active_tab().unwrap().url.contains("localhost"), "the refused URL is not kept for a later reload");
}

#[test]
fn a_popup_tab_is_judged_from_the_committed_opener_and_saves_no_url_before_it_commits() {
    let (_dir, mut shell) = open();
    shell.navigate("https://public.test/");
    finish(&mut shell, "https://public.test/", "Public");
    shell.navigate("http://192.168.1.1/");
    let opener = active(&shell);
    shell.event(opener, "popup", &json!({ "url": "https://public.test/redirect" }), 3);
    let load = shell.views().into_iter().find(|v| Some(v.key) == shell.model.active).unwrap().load.unwrap();
    assert_eq!(load.opener.as_deref(), Some("https://public.test/"), "a load that has not committed is not the opener");
    assert_eq!(shell.model.active_tab().unwrap().url, "", "a restored popup tab must not reload the redirect as a typed load");
}

#[test]
fn a_popup_tab_and_a_peek_take_the_opener_the_view_names() {
    let (_dir, mut shell) = open();
    shell.navigate("http://192.168.1.1/");
    finish(&mut shell, "http://192.168.1.1/", "Router");
    let opener = active(&shell);
    let mut popup = json!({ "url": "https://public.test/redirect", "from": "https://public.test/", "link": true, "peek": true });
    shell.event(opener, "popup", &popup, 3);
    assert_eq!(shell.peek.as_ref().unwrap().load.opener.as_deref(), Some("https://public.test/"));
    popup["peek"] = false.into();
    shell.event(opener, "popup", &popup, 3);
    let load = shell.views().into_iter().find(|v| Some(v.key) == shell.model.active).unwrap().load.unwrap();
    assert_eq!(load.opener.as_deref(), Some("https://public.test/"));
}

#[test]
fn clear_data_in_a_private_process_says_website_data_goes_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<PrivateProcess>::open(dir.path());
    shell.clear_data();
    assert!(shell.notice.as_deref().unwrap().contains("when the private space closes"));
}

#[test]
fn a_finished_load_after_a_commit_keeps_a_same_document_url() {
    let (_dir, mut shell) = open();
    shell.navigate("https://app.test/");
    let key = active(&shell);
    shell.event(key, "committed", &json!({ "url": "https://app.test/", "title": "App" }), 1);
    shell.event(key, "finished", &json!({ "url": "https://app.test/inbox", "title": "App" }), 2);
    let page = shell.active_page().unwrap();
    assert_eq!(page.url, "https://app.test/inbox");
    assert!(!page.loading);
}

#[test]
fn only_a_commit_saves_a_popups_url() {
    let (_dir, mut shell) = open();
    shell.navigate("https://public.test/");
    finish(&mut shell, "https://public.test/", "Public");
    let opener = active(&shell);
    shell.event(opener, "popup", &json!({ "url": "https://public.test/redirect" }), 3);
    let pop = active(&shell);
    shell.event(pop, "title", &json!({ "title": "Forbidden" }), 4);
    shell.event(pop, "finished", &json!({ "url": "https://public.test/redirect", "title": "" }), 5);
    assert_eq!(shell.model.active_tab().unwrap().url, "", "title and finished before a commit save nothing");
    shell.close_tab(pop);
    assert!(shell.reopen_closed());
    assert!(
        shell.views().iter().all(|v| v.load.as_ref().is_none_or(|l| l.url != "https://public.test/redirect")),
        "a reopened popup does not reload its redirect as a typed load"
    );
}

#[test]
fn reloading_a_hung_popup_saves_no_url_before_it_commits() {
    let (_dir, mut shell) = open();
    shell.navigate("https://public.test/");
    finish(&mut shell, "https://public.test/", "Public");
    shell.event(active(&shell), "popup", &json!({ "url": "https://public.test/redirect" }), 3);
    shell.reload_hung();
    assert_eq!(shell.model.active_tab().unwrap().url, "");
}

#[test]
fn a_page_that_has_not_committed_opens_no_popup() {
    let (_dir, mut shell) = open();
    shell.navigate("https://public.test/");
    let key = active(&shell);
    shell.event(key, "popup", &json!({ "url": "https://public.test/redirect" }), 1);
    assert_eq!(shell.tab_count(), 1);
}

#[test]
fn only_a_page_that_loaded_over_https_is_called_secure() {
    let (_dir, mut shell) = open();
    shell.navigate("http://plain.test/");
    finish(&mut shell, "http://plain.test/", "");
    assert!(!shell.page_secure());
    shell.navigate("https://down.test/");
    let key = active(&shell);
    assert!(!shell.page_secure(), "still loading over the page before it");
    shell.event(key, "failed", &json!({ "url": "https://down.test/", "message": "offline" }), 3);
    assert!(!shell.page_secure());
    shell.pages.get_mut(&key).unwrap().error = None;
    assert!(!shell.page_secure(), "a dismissed error leaves the page before it");
    shell.navigate("https://up.test/");
    finish(&mut shell, "https://up.test/", "");
    assert!(shell.page_secure());
    shell.event(key, "finished", &json!({ "url": "https://up.test/#a", "title": "" }), 4);
    assert!(shell.page_secure());
}

#[test]
fn a_failed_load_keeps_its_error_when_the_error_page_finishes() {
    let (_dir, mut shell) = open();
    shell.navigate("https://nowhere.test/");
    let key = active(&shell);
    shell.event(key, "failed", &json!({ "url": "https://nowhere.test/", "message": "host not found" }), 1);
    shell.event(key, "finished", &json!({ "url": "https://nowhere.test/", "title": "" }), 2);
    assert_eq!(shell.active_page().unwrap().error.as_deref(), Some("host not found"));
    assert_eq!(shell.model.active_tab().unwrap().url, "https://nowhere.test/", "a typed address is kept so a restart reopens it");
    shell.event(key, "committed", &json!({ "url": "https://nowhere.test/", "title": "Webpage not available" }), 3);
    let page = shell.active_page().unwrap();
    assert_eq!(page.error.as_deref(), Some("host not found"), "Android commits its own error page after failed");
    assert!(!page.loading);
}

#[test]
fn a_page_that_did_not_load_is_no_visit() {
    let (_dir, mut shell) = open();
    let visits = |shell: &Shell<_>| shell.core.disk.history(shell.profile_id().unwrap(), 10).unwrap().into_iter().map(|h| (h.url, h.title)).collect::<Vec<_>>();
    let here = [("https://here.test/".to_owned(), "Here".to_owned())];
    finish(&mut shell, "https://here.test/", "Here");
    assert_eq!(visits(&shell), here);
    let key = active(&shell);
    let error_page = |url: &str| json!({ "url": url, "title": "Webpage not available" });
    shell.navigate("https://nowhere.test/");
    shell.event(key, "failed", &json!({ "url": "https://nowhere.test/", "message": "host not found" }), 3);
    shell.event(key, "committed", &error_page("https://nowhere.test/"), 3);
    shell.event(key, "title", &json!({ "title": "Webpage not available" }), 3);
    shell.event(key, "finished", &error_page("https://nowhere.test/"), 3);
    assert_eq!(visits(&shell), here, "the engine's error page");

    shell.navigate("https://here.test/");
    shell.event(key, "failed", &json!({ "url": "https://here.test/", "message": "offline" }), 4);
    shell.event(key, "committed", &error_page("https://here.test/"), 4);
    shell.event(key, "title", &json!({ "title": "Webpage not available" }), 4);
    assert_eq!(visits(&shell), here, "an earlier visit keeps its title");

    shell.navigate("https://here.test/");
    finish(&mut shell, "https://here.test/", "Here");
    assert_eq!(visits(&shell), here);
    let times = shell.core.disk.history(shell.profile_id().unwrap(), 10).unwrap()[0].visits;
    assert_eq!(times, 2, "the retry that loads counts");
}

#[test]
fn a_link_that_does_not_load_is_named_without_a_mark_or_a_visit() {
    for link in ["https://a.test/down", "https://nowhere.test/", "http://nowhere.test/x"] {
        let (_dir, mut shell) = open();
        finish(&mut shell, "https://a.test/", "Alpha");
        let key = active(&shell);
        let error_page = json!({ "url": link, "title": "Webpage not available", "canGoBack": true, "sameDocument": true, "uncommitted": true });
        let named = |shell: &TestShell| {
            let page = shell.active_page().unwrap();
            assert!(!shell.page_secure() && !shell.page_not_secure(), "{link}");
            assert!(page.load_failed && !page.loading && page.title.is_empty(), "{link}");
            assert_eq!(shell.active_url(), link);
            assert_eq!(shell.core.disk.history(shell.profile_id().unwrap(), 10).unwrap().len(), 1, "{link}");
        };
        shell.event(key, "started", &json!({}), 3);
        shell.event(key, "failed", &json!({ "url": link, "message": "offline", "errorPage": true }), 3);
        for name in ["finished", "committed", "title", "finished"] {
            shell.event(key, name, &error_page, 3);
            named(&shell);
            assert!(shell.active_page().unwrap().error.is_some(), "{link}: {name}");
        }
        shell.dismiss_error();
        named(&shell);
        shell.event(key, "started", &json!({}), 4);
        shell.event(key, "stopped", &json!({}), 4);
        named(&shell);
        shell.event(key, "started", &json!({}), 5);
        finish(&mut shell, link, "There");
        assert!((shell.page_secure() || shell.page_not_secure()) && !shell.active_page().unwrap().load_failed, "{link}: a page that did load");
    }
}

#[test]
fn a_dismissed_error_names_the_page_the_view_still_shows() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "http://a.test/", "Alpha");
    let key = active(&shell);
    for typed in [true, false] {
        if typed {
            shell.navigate("https://down.test/");
        }
        shell.event(key, "started", &json!({}), 3);
        shell.event(key, "failed", &json!({ "url": "https://down.test/", "message": "offline" }), 3);
        assert_eq!((shell.active_url().as_str(), shell.active_page().unwrap().load_failed), ("https://down.test/", true));
        shell.dismiss_error();
        assert_eq!((shell.active_url().as_str(), shell.active_page().unwrap().load_failed), ("http://a.test/", false));
        assert!(shell.page_not_secure());
    }
}

#[test]
fn a_load_that_ends_without_a_page_does_not_rename_the_one_on_screen() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://a.test/", "Alpha");
    let key = active(&shell);
    shell.event(key, "started", &json!({}), 3);
    let none = json!({ "url": "https://a.test/file.zip", "title": "Alpha", "uncommitted": true });
    shell.event(key, "finished", &none, 3);
    assert_eq!((shell.active_url().as_str(), shell.active_page().unwrap().loading), ("https://a.test/", false));

    shell.navigate("https://b.test/");
    let mut earlier = none.clone();
    earlier["loading"] = true.into();
    shell.event(key, "finished", &earlier, 4);
    shell.event(key, "finished", &json!({ "url": "https://a.test/inbox", "title": "Alpha" }), 4);
    assert_eq!((shell.active_url().as_str(), shell.active_page().unwrap().loading), ("https://b.test/", true), "an earlier load ended");
    shell.event(key, "finished", &none, 5);
    assert_eq!((shell.active_url().as_str(), shell.active_page().unwrap().loading), ("https://a.test/", false));
}

#[test]
fn going_back_from_a_warning_keeps_pinned_and_favourite_tabs() {
    use store::TabKind::{Ephemeral, Pinned, Tile};
    for (kind, kept) in [(Ephemeral, false), (Pinned, true), (Tile, true)] {
        let (_dir, mut shell) = open();
        let key = shell.new_tab(Some("https://b.test/")).unwrap();
        shell.core.disk.move_tab(key.id, kind, None, 0).unwrap();
        shell.model.reload_space(&shell.core);
        assert_eq!(shell.model.tab(key).unwrap().kind, kind);
        shell.event(key, "certificate_error", &json!({ "url": "https://b.test/", "problem": "untrusted", "chain": ["3082"] }), 3);
        assert!(shell.leave_cert_page().is_empty());
        assert_ne!(shell.model.active, Some(key));
        assert_eq!(shell.model.tab(key).is_some(), kept, "{kind:?}");
    }
}

#[test]
fn a_retry_that_loads_takes_the_error_away() {
    let (_dir, mut shell) = open();
    let page = json!({ "url": "https://nowhere.test/", "title": "" });
    let failed = json!({ "url": "https://nowhere.test/", "message": "host not found" });
    shell.navigate("https://nowhere.test/");
    let key = active(&shell);
    for retry in [1, 2] {
        shell.event(key, "started", &json!({}), retry);
        assert_eq!(shell.active_page().unwrap().error, None, "the new attempt has not failed");
        shell.event(key, "failed", &failed, retry);
        shell.event(key, "finished", &page, retry);
        assert_eq!(shell.active_page().unwrap().error.as_deref(), Some("host not found"));
    }
    shell.event(key, "started", &json!({}), 3);
    shell.event(key, "committed", &page, 3);
    shell.event(key, "finished", &json!({ "url": "https://nowhere.test/", "title": "Here" }), 3);
    let page = shell.active_page().unwrap();
    assert_eq!(
        (page.error.as_deref(), page.title.as_str(), page.engine_error_page),
        (None, "Here", false),
        "Android does not commit its error page every time"
    );
}

#[test]
fn views_carry_the_themes_website_sheets_but_never_in_private() {
    let (_dir, mut shell) = open();
    let css = "@tarn-theme { name: Site; } :root { --tarn-accent: #224466 } @tarn-site *.example.org { a { color: #ff0000 } }";
    let id = browser_core::theme_library::add(&shell.core.disk, css, 1).unwrap();
    shell.apply_theme();
    assert!(shell.views()[0].theme_styles.is_empty(), "an unverified theme's website styles start off");
    browser_core::theme_library::set_page_css(&shell.core.disk, id, true).unwrap();
    shell.apply_theme();
    assert_eq!(shell.views()[0].theme_styles, [("*.example.org".to_owned(), "a{color:#ff0000;}".to_owned())]);
    let profile = shell.profile_id().unwrap();
    browser_core::theme_library::set_pages(&shell.core.disk, profile, false).unwrap();
    assert!(shell.views()[0].theme_styles.is_empty(), "the profile turned theme styles off");
    browser_core::theme_library::set_pages(&shell.core.disk, profile, true).unwrap();
    shell.enter_private();
    assert!(shell.model.private());
    assert!(shell.views()[0].theme_styles.is_empty(), "never in a private space");
}

#[test]
fn a_link_opened_in_split_view_joins_its_page_on_a_wide_layout() {
    let (_dir, mut shell) = open();
    shell.navigate("https://opener.test/");
    finish(&mut shell, "https://opener.test/page", "Opener");
    let key = active(&shell);
    shell.event(key, "popup", &json!({ "url": "https://phone.test/", "link": true, "split": true }), 1);
    assert!(shell.shown_split().is_none(), "a phone opens the link as a tab");
    shell.activate(key);
    shell.set_wide(true);
    shell.event(key, "popup", &json!({ "url": "https://split.test/", "link": true, "split": true }), 2);
    let pane = active(&shell);
    assert_eq!(shell.shown_split().map(|s| s.panes().to_vec()), Some(vec![key, pane]));
}

#[test]
fn split_panes_stay_live_and_a_closed_pane_focuses_its_neighbour() {
    let (_dir, mut shell) = open();
    shell.set_wide(true);
    let a = active(&shell);
    let b = shell.new_tab(Some("https://b.example/")).unwrap();
    let c = shell.new_tab(Some("https://c.example/")).unwrap();
    shell.activate(a);
    shell.split_with(c);
    assert_eq!(shell.model.active, Some(c));
    assert_eq!(shell.shown_split().map(|s| s.panes().to_vec()), Some(vec![a, c]));
    assert_eq!(shell.pane_share(a), Some((0., 0., 0.5, 1.)));
    assert_eq!(shell.pane_share(b), None);
    for _ in 0..live_tabs() {
        shell.new_tab(Some("https://more.example/"));
    }
    shell.activate(c);
    let live: Vec<_> = shell.views().iter().map(|v| v.key).collect();
    assert!(live.contains(&a) && live.contains(&c), "both panes of the split on screen are live");
    shell.close_tab(c);
    assert_eq!(shell.model.active, Some(a), "the pane beside it takes the focus, not the tab before it");
    assert!(!shell.splits.contains(a), "a split left with one pane ends");
    shell.split_with(b);
    shell.leave_split(b);
    assert_eq!((shell.model.active, shell.shown_split()), (Some(b), None));
}

#[test]
fn a_lone_tab_splits_with_a_copy_of_its_page() {
    let (_dir, mut shell) = open();
    let blank = active(&shell);
    assert_eq!(shell.model.tabs.len(), 1);
    shell.split_with(blank);
    assert!(shell.shown_split().is_none() && shell.model.tabs.len() == 1, "a blank tab has no page to copy");
    let a = shell.new_tab(Some("https://a.example/")).unwrap();
    shell.close_tab(blank);
    shell.activate(a);
    assert_eq!(shell.model.tabs.len(), 1);
    shell.split_with(a);
    let panes = shell.shown_split().map(|s| s.panes().to_vec()).unwrap_or_default();
    assert_eq!((panes.len(), panes[0]), (2, a));
    assert_eq!(shell.model.tab(panes[1]).map(|t| t.url.clone()), shell.model.tab(a).map(|t| t.url.clone()));
}

#[test]
fn closing_the_private_space_ends_its_splits_even_when_their_panes_sleep() {
    let (_dir, mut shell) = open();
    shell.set_wide(true);
    shell.enter_private();
    let a = shell.new_tab(Some("https://a.example/")).unwrap();
    let b = shell.new_tab(Some("https://b.example/")).unwrap();
    shell.activate(a);
    shell.split_with(b);
    assert!(shell.splits.contains(a) && a.private);
    let c = shell.new_tab(Some("https://c.example/")).unwrap();
    shell.activate(c);
    for _ in 0..live_tabs() {
        shell.new_tab(Some("https://more.example/"));
    }
    shell.close_private();
    assert!(!shell.splits.contains(a) && !shell.splits.contains(b), "no private pane outlives its session");
}

#[test]
fn a_press_on_a_page_focuses_its_pane_only_in_the_split_on_screen() {
    let (_dir, mut shell) = open();
    let a = active(&shell);
    let b = shell.new_tab(Some("https://b.example/")).unwrap();
    let c = shell.new_tab(Some("https://c.example/")).unwrap();
    shell.activate(a);
    shell.split_with(b);
    shell.event(a, "pressed", &Value::Null, 1);
    assert_eq!(shell.model.active, Some(b), "a phone shows one pane, so a press focuses nothing");
    shell.set_wide(true);
    shell.event(a, "pressed", &Value::Null, 1);
    assert_eq!(shell.model.active, Some(a));
    shell.event(c, "pressed", &Value::Null, 1);
    assert_eq!(shell.model.active, Some(a), "a tab outside the split is not focused by its page");
}

#[test]
fn same_document_history_moves_back_and_forward() {
    let (_dir, mut shell) = open();
    shell.navigate("https://a.example/");
    let key = active(&shell);
    let page = json!({ "url": "https://a.example/", "title": "A", "canGoBack": false, "canGoForward": false });
    shell.event(key, "committed", &page, 1);
    shell.event(key, "history", &json!({ "canGoBack": true, "canGoForward": false }), 2);
    assert!(shell.active_page().is_some_and(|p| p.back && !p.forward));
    shell.event(key, "history", &json!({ "canGoBack": false, "canGoForward": true }), 3);
    assert!(shell.active_page().is_some_and(|p| !p.back && p.forward));
}

#[test]
fn commands_with_nothing_to_act_on_are_not_offered() {
    let (_dir, mut shell) = open();
    assert!(shell.duplicate_tabs().is_empty() && !shell.zappable());
    finish(&mut shell, "https://a.example/", "A");
    assert!(shell.zappable());
    shell.new_tab(Some("https://a.example/"));
    assert_eq!(shell.duplicate_tabs().len(), 1, "one of the two tabs on the same page");
    shell.enter_private();
    finish(&mut shell, "https://a.example/", "A");
    assert!(!shell.zappable(), "a private space keeps no hidden elements");
}

#[test]
fn views_share_the_profile_props_read_once() {
    let (_dir, mut shell) = open();
    shell.new_tab(Some("https://b.example/"));
    let props = shell.profile_props();
    assert_eq!(shell.views_from(props.as_ref()), shell.views());
    assert!(shell.views_from(None).is_empty());
}

#[test]
fn waking_a_sleeping_pane_keeps_the_live_panes_views() {
    let (_dir, mut shell) = open();
    shell.set_wide(true);
    let a = active(&shell);
    let b = shell.new_tab(Some("https://b.example/")).unwrap();
    shell.activate(a);
    shell.split_with(b);
    shell.activate(a);
    for _ in 1..live_tabs() {
        shell.new_tab(Some("https://more.example/"));
    }
    let before = shell.model.lifecycle.born(a);
    assert!(before.is_some() && shell.model.lifecycle.born(b).is_none(), "a is still live, b sleeps");
    shell.activate(a);
    assert_eq!(shell.model.lifecycle.born(a), before, "waking b does not renumber a's view");
    assert!(shell.model.lifecycle.born(b).is_some());
}

#[test]
fn store_links_install_only_from_a_profile_tab_outside_lockdown() {
    let ext = browser_core::extensions::STORE_URL;
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://example.com/", "E");
    let key = active(&shell);
    assert!(shell.store_link_allowed(key, ext));
    assert!(shell.set_site_level(Some(ShieldLevel::Lockdown)));
    assert!(!shell.store_link_allowed(key, ext), "from a Lockdown site");
    assert!(shell.set_site_level(None));
    assert!(shell.store_link_allowed(key, ext));
    shell.navigate("https://extensions.tarnbrowser.com/install/helper");
    shell.event(key, browser_core::extensions::STORE_EVENT, &json!({ "id": "helper" }), 3);
    assert!(!shell.pages[&key].loading, "the cancelled load stops");
    shell.enter_private();
    assert!(!shell.store_link_allowed(active(&shell), ext), "never from the private space");
    assert!(!shell.store_link_allowed(key, ext), "only from the space shown");
    shell.close_private();
    shell.open_burner();
    assert!(!shell.store_link_allowed(active(&shell), ext), "never from a burner tab");
    shell.burn();
    assert!(shell.set_default_level(ShieldLevel::Lockdown));
    assert!(!shell.store_link_allowed(active(&shell), ext), "never in a Lockdown profile");
}

#[test]
fn the_shown_page_is_pinged_and_offers_wait_and_reload_once_it_stops_answering() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://slow.test/", "Slow");
    let key = active(&shell);
    let silent = std::time::Instant::now() - engine::lifecycle::HANG_AFTER;
    let pinged = shell.ping_page(silent, true);
    assert!(matches!(pinged.as_slice(), [Effect::Command(k, "ping", _)] if *k == key), "{pinged:?}");
    assert!(shell.ping_page(std::time::Instant::now(), true).is_empty(), "one ping at a time");
    assert!(shell.hung(std::time::Instant::now()));
    shell.wait_for_page(std::time::Instant::now());
    assert!(!shell.hung(std::time::Instant::now()), "Wait hides the card");
    shell.event(key, "pong", &json!({ "seq": 0 }), 3);
    assert_eq!(shell.ping_page(silent, true).len(), 1, "an answer lets the next ping go");
    assert!(shell.hung(std::time::Instant::now()));
    shell.event(key, "pong", &json!({ "seq": 0 }), 4);
    assert!(!shell.hung(std::time::Instant::now()), "the answer hides the card");
    shell.ping_page(silent, true);
    assert!(shell.ping_page(silent, false).is_empty() && !shell.hung(std::time::Instant::now()), "an inactive app forgets the unanswered ping");
    shell.ping_page(silent, true);
    let born = shell.views()[0].born;
    shell.reload_hung();
    assert!(!shell.hung(std::time::Instant::now()));
    let view = &shell.views()[0];
    assert!(view.born > born, "Reload gives the tab a new view");
    assert_eq!(view.load.as_ref().map(|l| l.url.as_str()), Some("https://slow.test/"));
}

#[test]
fn the_page_is_pinged_only_while_the_user_touches_it() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://slow.test/", "Slow");
    let touched = std::time::Instant::now();
    shell.note_input(touched);
    assert!(shell.ping_page(touched + engine::lifecycle::PING_WHILE_USED, true).is_empty(), "no ping once the user left the device");
    assert_eq!(shell.ping_page(touched, true).len(), 1, "a recent touch lets the ping go");
}

#[test]
fn a_page_waiting_on_its_own_dialog_is_not_hung() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://slow.test/", "Slow");
    let key = active(&shell);
    let silent = std::time::Instant::now() - engine::lifecycle::HANG_AFTER;
    shell.ping_page(silent, true);
    shell.event(key, "prompt", &json!({ "id": 1, "kind": "confirm", "origin": "https://slow.test", "message": "Sure?" }), 3);
    assert!(shell.ping_page(silent, true).is_empty(), "no ping while the page's dialog waits");
    assert!(!shell.hung(std::time::Instant::now()), "a dialog the user has not answered yet is no hang");
    shell.answer(Answer { accept: true, text: None, user: None, password: None, remember: false });
    assert_eq!(shell.ping_page(silent, true).len(), 1, "pings start again once it is answered");
}

#[test]
fn a_permission_prompt_does_not_hide_a_hung_page() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://slow.test/", "Slow");
    let key = active(&shell);
    let silent = std::time::Instant::now() - engine::lifecycle::HANG_AFTER;
    shell.ping_page(silent, true);
    shell.event(key, "prompt", &json!({ "id": 1, "kind": "location", "origin": "https://slow.test" }), 3);
    assert!(shell.active_prompt().is_some(), "the prompt waits for an answer");
    shell.ping_page(silent, true);
    assert!(shell.hung(std::time::Instant::now()), "a permission prompt leaves the page's script running");
}

#[test]
fn only_the_active_tab_sets_the_find_count() {
    let (_dir, mut shell) = open();
    let first = active(&shell);
    let second = shell.new_tab(Some("https://b.test/")).expect("a second tab");
    shell.activate(first);
    shell.event(first, "found", &json!({ "matched": 3, "current": 2 }), 1);
    assert_eq!(shell.found, Some((3, Some(2))));
    shell.event(second, "found", &json!({}), 2);
    assert_eq!(shell.found, Some((3, Some(2))), "another tab's find does not change the bar");
}

#[test]
fn a_certificate_error_page_keeps_a_confirmed_certificate_only_where_allowed() {
    use browser_core::cert_error::Step;
    let (_dir, mut shell) = open();
    shell.navigate("https://192.168.1.2:8006/");
    let key = active(&shell);
    let error = json!({ "url": "https://192.168.1.2:8006/", "problem": "untrusted", "chain": ["3082"] });
    shell.event(key, "certificate_error", &error, 1);
    shell.event(key, "committed", &json!({ "url": "https://192.168.1.2:8006/", "title": "", "canGoBack": false }), 2);
    shell.event(key, "finished", &json!({ "url": "https://192.168.1.2:8006/", "title": "" }), 2);
    assert!(shell.active_page().unwrap().cert.is_some(), "Android commits and finishes its own error page after the error");
    assert!(shell.begin_cert_trust().is_none(), "the confirmation comes first");
    shell.set_cert_step(Step::Confirm);
    let (at, cert) = shell.begin_cert_trust().unwrap();
    assert!(shell.begin_cert_trust().is_none(), "a second press waits for the owner check");
    shell.end_cert_trust(at, &cert, false);
    assert!(shell.cert_exceptions().is_empty() && shell.notice.is_some(), "nothing is kept without the owner");
    let (at, cert) = shell.begin_cert_trust().unwrap();
    let seq = shell.views()[0].load.clone().unwrap().seq;
    shell.end_cert_trust(at, &cert, true);
    let view = shell.views().into_iter().next().unwrap();
    assert_eq!(view.load.unwrap().seq, seq + 1, "the page loads again");
    assert_eq!((view.cert_exceptions[0].host.as_str(), view.cert_exceptions[0].port), ("192.168.1.2", 8006));
    assert!(shell.active_page().unwrap().cert.is_none());
    finish(&mut shell, "https://192.168.1.2:8006/", "PVE");
    assert!(shell.active_cert_excepted(), "the page shows as not secure");
    shell.clear_data();
    assert!(shell.cert_exceptions().is_empty() && shell.views()[0].cert_exceptions.is_empty());
    assert!(shell.active_cert_excepted(), "a removed exception still shows as not secure until quit");

    shell.event(key, "certificate_error", &error, 3);
    shell.set_site_level(Some(ShieldLevel::Lockdown));
    shell.set_cert_step(Step::Confirm);
    assert!(!shell.cert_may_continue(key) && shell.begin_cert_trust().is_none(), "never at Lockdown");
    shell.set_site_level(None);
    shell.event(key, "certificate_error", &json!({ "url": "https://192.168.1.2:8006/", "problem": "revoked", "chain": ["3082"] }), 4);
    assert!(!shell.cert_may_continue(key), "never for a revoked certificate");
    assert!(shell.dismiss_error().is_empty() && shell.active_page().unwrap().cert.is_none());

    shell.enter_private();
    shell.navigate("https://192.168.1.2:8006/");
    let private = active(&shell);
    shell.event(private, "certificate_error", &error, 5);
    assert!(!shell.cert_may_continue(private), "never in a private space");
}

#[test]
fn go_back_on_a_certificate_error_leaves_only_an_error_page_the_engine_committed() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://a.test/", "A");
    shell.navigate("https://b.test/");
    let key = active(&shell);
    let error = json!({ "url": "https://b.test/", "problem": "untrusted", "chain": ["3082"] });
    shell.event(key, "certificate_error", &error, 3);
    assert!(shell.leave_cert_page().is_empty(), "iOS: the failed load is no history entry");
    assert!(shell.active_page().unwrap().cert.is_none());
    assert_eq!(shell.active_url(), "https://a.test/", "the page still shown is named, not the one that failed");
    shell.navigate("https://b.test/");
    shell.event(key, "certificate_error", &error, 4);
    shell.event(key, "committed", &json!({ "url": "https://b.test/", "title": "", "canGoBack": true }), 5);
    assert_eq!(shell.leave_cert_page(), vec![Effect::Command(key, "back", Value::Null)], "Android: back past its error page");

    for shown in [false, true] {
        let first = shell.new_tab(Some("https://b.test/")).unwrap();
        shell.event(first, "certificate_error", &error, 6);
        if shown {
            shell.event(first, "committed", &json!({ "url": "https://b.test/", "title": "", "canGoBack": false }), 7);
        }
        assert!(shell.leave_cert_page().is_empty());
        assert_eq!(shell.model.active, Some(key), "nothing lies behind it, so its tab closes");
    }
}

#[test]
fn go_back_on_a_certificate_error_names_the_page_on_screen_again() {
    let (_dir, mut shell) = open();
    let error = json!({ "url": "https://b.test/x", "primary": 3, "chain": ["3082"] });
    finish(&mut shell, "https://a.test/", "A");
    finish(&mut shell, "https://a.test/two", "Two");
    let key = active(&shell);
    let ended =
        |title: &str| json!({ "url": "https://b.test/x", "title": title, "canGoBack": true, "canGoForward": false, "uncommitted": true, "loading": false });
    for typed in [false, true] {
        if typed {
            shell.navigate("https://b.test/x");
        }
        shell.event(key, "started", &json!({}), 3);
        shell.event(key, "certificate_error", &error, 4);
        shell.event(key, "finished", &ended("Two"), 4);
        let page = shell.active_page().unwrap();
        assert!(page.cert.is_some() && !page.loading && page.committed.as_deref() == Some("https://a.test/two"));
        assert!(shell.leave_cert_page().is_empty(), "nothing was committed that Back would leave");
        assert_eq!((shell.active_url().as_str(), shell.active_page().unwrap().stopped()), ("https://a.test/two", false));
    }
    let first = shell.new_tab(Some("https://b.test/x")).unwrap();
    shell.event(first, "certificate_error", &error, 5);
    shell.event(first, "finished", &ended("b.test"), 5);
    assert!(shell.leave_cert_page().is_empty());
    assert_eq!(shell.model.active, Some(key), "a tab that never held a page closes");
}

#[test]
fn a_page_started_load_keeps_its_certificate_page_through_the_engines_error_page() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "started", &json!({}), 3);
    let error = json!({ "url": "https://b.test/x", "problem": "untrusted", "chain": ["3082"] });
    shell.event(key, "certificate_error", &error, 4);
    shell.event(key, "committed", &json!({ "url": "https://b.test/x", "title": "", "canGoBack": true }), 5);
    shell.event(key, "finished", &json!({ "url": "https://b.test/x", "title": "" }), 6);
    let page = shell.active_page().unwrap();
    assert!(page.cert.is_some() && page.engine_error_page && !page.loading);
    assert_eq!(shell.leave_cert_page(), vec![Effect::Command(key, "back", Value::Null)]);
}

#[test]
fn a_plain_http_load_an_https_only_level_stops_shows_the_https_page() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://a.test/", "A");
    assert!(shell.set_default_level(ShieldLevel::Lockdown));
    shell.navigate("http://plain.test/x");
    let key = active(&shell);
    let refused = json!({ "url": "https://plain.test/x", "message": "net::ERR_CONNECTION_REFUSED" });
    shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "http://plain.test/x" }), 3);
    shell.event(key, "failed", &refused, 4);
    let page = shell.active_page().unwrap();
    assert_eq!((page.https.as_ref().map(|h| h.url.as_str()), page.error.as_ref()), (Some("https://plain.test/x"), None));
    shell.event(key, "committed", &json!({ "url": "https://plain.test/x", "title": "Webpage not available", "canGoBack": true }), 5);
    shell.event(key, "title", &json!({ "title": "Webpage not available" }), 5);
    let page = shell.active_page().unwrap();
    assert!(page.https.is_some() && page.title.is_empty(), "Android's own error page keeps it and names nothing");
    assert_eq!(shell.leave_cert_page(), vec![Effect::Command(key, "back", Value::Null)], "Android: back past its error page");
    assert!(shell.active_page().unwrap().https.is_none());

    shell.event(key, "blocked", &json!({ "url": "http://plain.test/y", "reason": "https_only", "user": false }), 6);
    assert!(shell.active_page().unwrap().https.is_none() && shell.notice.is_some(), "the page's own navigation: a notice");
    shell.notice = None;
    shell.event(key, "blocked", &json!({ "url": "http://plain.test/y", "reason": "https_only", "user": true }), 6);
    assert_eq!(shell.active_page().unwrap().https.as_ref().map(|h| h.url.as_str()), Some("https://plain.test/y"));
    assert!(shell.notice.is_none());
    shell.try_https();
    let page = shell.active_page().unwrap();
    assert!(page.https.is_none() && page.url == "https://plain.test/y" && page.loading);
    shell.event(key, "failed", &json!({ "url": "https://plain.test/y", "domain": "NSURLErrorDomain", "code": -1004, "message": "refused" }), 7);
    assert!(shell.active_page().unwrap().https.is_some(), "Try HTTPS failed again");
    shell.navigate("https://plain.test/y");
    shell.event(key, "failed", &json!({ "url": "https://plain.test/y", "domain": "NSURLErrorDomain", "code": -1004, "message": "refused" }), 8);
    assert!(shell.active_page().unwrap().https.is_none(), "typed as HTTPS: the engine's error");
    for (seq, blocked) in [(9, json!({ "domain": "WebKitErrorDomain", "code": 104 })), (11, json!({ "domain": "NSURLErrorDomain", "code": -1009 }))] {
        shell.navigate("http://plain.test/w");
        shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "http://plain.test/w" }), seq);
        let failed = json!({ "url": "https://plain.test/w", "message": "x", "domain": blocked["domain"], "code": blocked["code"] });
        shell.event(key, "failed", &failed, seq + 1);
        assert!(shell.active_page().unwrap().https.is_none(), "a content rule or no network: the engine's error, {blocked}");
    }
    shell.navigate("http://plain.test/z");
    shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "http://plain.test/z" }), 13);
    shell.event(key, "failed", &json!({ "url": "http://plain.test/z", "domain": "NSURLErrorDomain", "code": -1004, "message": "refused" }), 14);
    assert_eq!(shell.active_page().unwrap().https.as_ref().map(|h| h.url.as_str()), Some("https://plain.test/z"), "iOS reports the plain address");
}

#[test]
fn suggestions_stay_empty_while_the_switch_is_off() {
    let (_dir, mut shell) = open();
    shell.navigate("https://docs.rs/");
    finish(&mut shell, "https://docs.rs/", "Docs.rs");
    shell.navigate("https://example.com/");
    finish(&mut shell, "https://example.com/", "Example Domain");
    assert!(!shell.suggestion_history().is_empty());
    shell.set_setting_on(browser_core::settings::SUGGESTIONS, false);
    assert!(shell.suggestion_history().is_empty());
    assert_eq!(shell.suggestions("doc", "docs"), (Vec::new(), None));
}

#[test]
fn background_tabs_sleep_by_idle_time_pressure_and_power_saving_but_not_the_shown_or_pinned_tab() {
    use browser_core::settings::{Pressure, SLEEP_AFTER_KEY};
    use std::time::{Duration, Instant};
    let (_dir, mut shell) = open();
    let first = active(&shell);
    let pinned = shell.new_tab(Some("https://pinned.test/")).unwrap();
    shell.toggle_pin(pinned);
    let idle = shell.new_tab(Some("https://idle.test/")).unwrap();
    let shown = shell.new_tab(Some("https://shown.test/")).unwrap();
    let minutes = |n: u64| Instant::now() + Duration::from_secs(n * 60);
    let live = |shell: &TestShell, key| shell.model.lifecycle.live().any(|k| k == key);
    shell.set_tab_choice(SLEEP_AFTER_KEY, "10 minutes");
    assert!(!shell.sleep_idle_tabs(minutes(9), Pressure::Normal));
    assert!(shell.sleep_idle_tabs(minutes(11), Pressure::Normal));
    assert!(!live(&shell, first) && !live(&shell, idle), "idle temporary tabs sleep");
    assert!(live(&shell, pinned) && live(&shell, shown), "a pinned tab and the shown tab stay awake");

    shell.activate(idle);
    assert!(shell.sleep_idle_tabs(minutes(6), Pressure::Warning), "short of memory, five minutes are enough");
    assert!(!live(&shell, shown) && live(&shell, idle) && live(&shell, pinned));

    shell.activate(shown);
    assert!(shell.sleep_idle_tabs(minutes(0), Pressure::Critical), "critically short, every background tab sleeps at once");
    assert!(!live(&shell, idle) && live(&shell, shown) && live(&shell, pinned));

    shell.activate(idle);
    shell.set_tab_choice(SLEEP_AFTER_KEY, "2 hours");
    shell.saving_power = true;
    assert!(!shell.sleep_idle_tabs(minutes(9), Pressure::Normal));
    assert!(shell.sleep_idle_tabs(minutes(11), Pressure::Normal), "saving power, ten minutes are enough");

    shell.activate(shown);
    shell.set_tab_choice(SLEEP_AFTER_KEY, "Never");
    assert!(!shell.sleep_idle_tabs(minutes(0), Pressure::Critical), "Never stays Never");
}

#[test]
fn fewer_awake_tabs_put_the_least_recent_ones_to_sleep_at_once() {
    let (_dir, mut shell) = open();
    for n in 0..4 {
        shell.new_tab(Some(&format!("https://t{n}.test/")));
    }
    assert_eq!(shell.views().len(), 5);
    shell.set_tab_choice(browser_core::settings::LIVE_TABS_KEY, "3");
    assert_eq!(shell.views().len(), 3);
}

fn answer_keep(shell: &mut TestShell, key: browser_core::tabs::TabKey, url: &str, answer: &str) {
    let seq = shell
        .take_effects()
        .into_iter()
        .find_map(|e| match e {
            Effect::Command(k, "readKeep", args) if k == key => args["seq"].as_u64(),
            _ => None,
        })
        .expect("the tab was asked what sleeping would lose");
    shell.event(key, "pageKeep", &json!({ "seq": seq, "url": url, "text": answer }), 3);
}

fn open_page(shell: &mut TestShell, url: &str) -> browser_core::tabs::TabKey {
    shell.new_tab(Some(url));
    finish(shell, url, "Page");
    active(shell)
}

#[test]
fn a_tab_with_typed_input_is_not_put_to_sleep_by_the_limit_or_the_idle_time() {
    use browser_core::settings::{LIVE_TABS_KEY, Pressure, SLEEP_AFTER_KEY};
    use std::time::{Duration, Instant};
    let (_dir, mut shell) = open();
    shell.set_tab_choice(LIVE_TABS_KEY, "3");
    finish(&mut shell, "https://a.test/", "A");
    let a = active(&shell);
    let b = open_page(&mut shell, "https://b.test/");
    answer_keep(&mut shell, a, "https://a.test/", r#"{"edited":true,"x":0,"y":0}"#);
    let c = open_page(&mut shell, "https://c.test/");
    answer_keep(&mut shell, b, "https://b.test/", r#"{"edited":false,"x":0,"y":0}"#);
    open_page(&mut shell, "https://d.test/");
    open_page(&mut shell, "https://e.test/");
    let live = |shell: &TestShell, key| shell.model.lifecycle.live().any(|k| k == key);
    assert!(live(&shell, a), "the limit spares the tab with typed input");
    assert!(!live(&shell, b) && live(&shell, c));
    shell.set_tab_choice(SLEEP_AFTER_KEY, "10 minutes");
    shell.sleep_idle_tabs(Instant::now() + Duration::from_secs(3_600), Pressure::Critical);
    assert!(live(&shell, a), "the idle timer and memory pressure spare it too");
    assert!(!live(&shell, c));
    shell.toggle_pin(a);
    shell.close_or_unload(a);
    assert!(!live(&shell, a), "Sleep Tab still sleeps it");
}

#[test]
fn a_slept_tab_scrolls_back_once_its_page_loads_again() {
    use browser_core::settings::LIVE_TABS_KEY;
    let (_dir, mut shell) = open();
    shell.set_tab_choice(LIVE_TABS_KEY, "3");
    finish(&mut shell, "https://a.test/", "A");
    let a = active(&shell);
    open_page(&mut shell, "https://b.test/");
    answer_keep(&mut shell, a, "https://a.test/", r#"{"edited":false,"x":0,"y":640}"#);
    open_page(&mut shell, "https://c.test/");
    open_page(&mut shell, "https://d.test/");
    assert!(!shell.model.lifecycle.live().any(|k| k == a), "the limit put it to sleep");
    shell.activate(a);
    let page = json!({ "url": "https://a.test/", "title": "A", "canGoBack": false, "canGoForward": false });
    shell.event(a, "committed", &page, 4);
    let effects = shell.event(a, "finished", &page, 5);
    assert!(effects.contains(&Effect::Command(a, "scrollTo", json!({ "x": 0.0, "y": 640.0 }))));
    assert!(!shell.event(a, "finished", &page, 6).iter().any(|e| matches!(e, Effect::Command(_, "scrollTo", _))), "only once");
}

#[test]
fn a_new_private_session_scrolls_no_page_to_where_the_last_one_left_it() {
    let (_dir, mut shell) = open();
    shell.set_tab_choice(browser_core::settings::LIVE_TABS_KEY, "3");
    shell.enter_private();
    finish(&mut shell, "https://a.test/", "A");
    let first = active(&shell);
    open_page(&mut shell, "https://b.test/");
    answer_keep(&mut shell, first, "https://a.test/", r#"{"edited":false,"x":0,"y":640}"#);
    open_page(&mut shell, "https://c.test/");
    open_page(&mut shell, "https://d.test/");
    assert!(!shell.model.lifecycle.live().any(|k| k == first), "the limit put it to sleep");
    shell.close_private();
    shell.enter_private();
    let again = active(&shell);
    assert_eq!(again, first, "the ids start again");
    let page = json!({ "url": "https://a.test/", "title": "A", "canGoBack": false, "canGoForward": false });
    shell.event(again, "committed", &page, 4);
    assert!(!shell.event(again, "finished", &page, 5).iter().any(|e| matches!(e, Effect::Command(_, "scrollTo", _))));
}

#[test]
fn a_live_folder_fills_from_its_source_page_and_lets_go_of_dropped_items() {
    let (_dir, mut shell) = open();
    let folder = browser_core::sidebar::new_folder(&mut shell.model, &shell.core, None).unwrap();
    assert!(browser_core::live_folder::make_live(&mut shell.model, &shell.core, folder, "https://news.test/feed.xml"));
    shell.new_tab(Some("https://news.test/feed.xml"));
    let reader = active(&shell);
    let source = "https://news.test/feed.xml";
    let answer = |shell: &mut TestShell, text: &str| {
        let page = json!({ "url": source, "title": "Feed", "canGoBack": false, "canGoForward": false });
        shell.event(reader, "committed", &page, 1);
        let seq = shell
            .event(reader, "finished", &page, 2)
            .into_iter()
            .find_map(|e| match e {
                Effect::Command(k, "readLiveItems", args) if k == reader => args["seq"].as_u64(),
                _ => None,
            })
            .expect("the source page was read");
        shell.event(reader, "liveItems", &json!({ "seq": seq, "url": source, "text": text }), 3);
    };
    answer(&mut shell, "feed\nhttps://news.test/1\tOne\nhttps://news.test/2\tTwo");
    let items: Vec<_> = shell.model.tabs.iter().filter(|t| t.folder_id == Some(folder)).map(|t| shell.model.key(t)).collect();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|k| shell.model.unread(*k)));
    shell.activate(items[1]);
    shell.activate(reader);
    assert!(!shell.model.unread(items[1]), "an opened item is read");
    shell.activate(items[1]);
    answer(&mut shell, "feed\nhttps://news.test/1\tOne");
    assert!(shell.model.tab(items[1]).is_none() && shell.model.active.is_some_and(|a| a != items[1]), "a dropped item that was shown is let go");
}

#[test]
fn a_sync_round_drops_deleted_tabs_and_applies_synced_levels() {
    let (_dir, mut shell) = open();
    shell.navigate("example.com");
    let first = active(&shell);
    shell.new_tab(Some("https://example.org/"));
    let second = active(&shell);
    let (_, profile) = shell.model.profile().unwrap();
    shell.core.disk.delete_tab(second.id).unwrap();
    shell.core.disk.set_site_override(profile, "example.org", Some(ShieldLevel::Strict)).unwrap();
    shell.synced(true, Some(profile));
    assert_eq!(shell.tab_count(), 1);
    assert_eq!(active(&shell), first, "the tab another device closed gives way to one that is left");
    assert!(shell.views().iter().all(|v| v.key != second));
    assert_eq!(shell.core.level(false, profile, Some(&url::Url::parse("https://example.org/").unwrap())), Some(ShieldLevel::Strict));
}

#[test]
fn a_sync_round_that_moves_a_shown_tab_to_another_space_shows_the_next_one() {
    let (_dir, mut shell) = open();
    let home = shell.model.space_ix;
    let draft = shell.space_draft(None);
    assert!(shell.save_space(&draft));
    let elsewhere = shell.model.current_space().unwrap().space.id;
    shell.switch_space(home);
    shell.set_wide(true);
    let [first, second, third] = ["https://1.test/", "https://2.test/", "https://3.test/"].map(|url| shell.new_tab(Some(url)).unwrap());
    shell.activate(first);
    shell.split_with(second);
    shell.split_with(third);
    shell.core.disk.move_tab_to_space(second.id, elsewhere).unwrap();
    shell.synced(true, None);
    assert_eq!((shell.shown_split().map(|s| s.panes().to_vec()), shell.model.active), (Some(vec![first, third]), Some(third)));
    shell.core.disk.move_tab_to_space(third.id, elsewhere).unwrap();
    shell.synced(true, None);
    assert!(shell.shown_split().is_none() && !shell.splits.contains(first), "the last pane is no split");
    assert!(shell.model.active.is_some_and(|k| shell.model.tab(k).is_some()), "a moved tab gives way to one that is left");
    let [fourth, fifth] = ["https://4.test/", "https://5.test/"].map(|url| shell.new_tab(Some(url)).unwrap());
    shell.split_with(first);
    shell.activate(fourth);
    shell.core.disk.move_tab_to_space(first.id, elsewhere).unwrap();
    shell.synced(true, None);
    shell.activate(fifth);
    assert!(shell.shown_split().is_none(), "a split opened later has no pane for a tab that moved meanwhile");
}

#[test]
fn links_from_other_apps_open_as_links_of_an_opaque_page_and_a_flood_is_capped() {
    let (_dir, mut shell) = open();
    let now = std::time::Instant::now();
    shell.open_app_links(vec!["https://news.test/a".into(), "javascript:alert(1)".into()], now);
    assert_eq!(shell.tab_count(), 2, "only the web link opens");
    let load = shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == "https://news.test/a").expect("a new tab loads it");
    assert_eq!(load.opener.as_deref(), Some("about:blank"), "judged as a link, so Shield checks every hop (S10)");
    let flood: Vec<String> = (0..12).map(|i| format!("https://{i}.test/")).collect();
    shell.open_app_links(flood, now);
    assert_eq!(shell.tab_count(), 2 + 8, "at most ten links in ten seconds");
}

#[test]
fn a_link_from_another_app_never_opens_in_the_private_space_or_a_burner_tab() {
    let (_dir, mut shell) = open();
    let now = std::time::Instant::now();
    let home = shell.model.space_ix;
    shell.enter_private();
    shell.open_app_links(vec!["javascript:alert(1)".into()], now);
    assert!(shell.model.private(), "nothing opens, so nothing changes");
    shell.open_app_links(vec!["https://news.test/a".into()], now);
    assert_eq!((shell.model.private(), shell.model.space_ix), (false, home));
    assert_eq!(shell.active_url(), "https://news.test/a");
    shell.open_burner();
    shell.open_app_links(vec!["https://news.test/b".into()], now);
    assert!(!shell.in_burner() && !shell.model.private());
    assert_eq!(shell.active_url(), "https://news.test/b");
}

#[test]
fn the_app_icons_shortcuts_open_the_private_space_or_a_burner_tab() {
    let (_dir, mut shell) = open();
    let now = std::time::Instant::now();
    shell.open_app_links(vec![browser_core::incoming::BURNER_WINDOW_ARG.into()], now);
    assert!(shell.in_burner());
    assert_eq!(shell.tab_count(), 1, "no link opens for it");
    shell.open_app_links(vec![browser_core::incoming::PRIVATE_WINDOW_ARG.into()], now);
    assert!(shell.model.private() && !shell.in_burner());
}

#[test]
fn a_localhost_link_from_another_app_is_judged_as_a_link_until_settings_turns_it_on() {
    let (_dir, mut shell) = open();
    let now = std::time::Instant::now();
    let opener = |shell: &TestShell, url: &str| shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == url).map(|l| l.opener);
    shell.open_app_links(vec!["http://localhost:3000/".into()], now);
    assert_eq!(opener(&shell, "http://localhost:3000/"), Some(Some("about:blank".to_owned())), "off by default: a link S10 judges");
    shell.set_switch(browser_core::prefs::LOCALHOST_FROM_APPS_MOBILE, true);
    shell.open_app_links(vec!["http://localhost:3001/".into()], now);
    assert_eq!(opener(&shell, "http://localhost:3001/"), Some(None), "turned on, it loads as typed");
}

#[test]
fn a_single_link_from_another_app_opens_in_a_mini_window_on_a_tablet_and_open_in_tarn_moves_it_to_a_tab() {
    let (_dir, mut shell) = open();
    let now = std::time::Instant::now();
    shell.open_app_links(vec!["https://news.test/a?utm_source=x".into()], now);
    assert!(shell.mini.is_none(), "a phone opens a tab");
    assert_eq!(shell.tab_count(), 2);

    shell.mini_windows = true;
    shell.open_app_links(vec!["https://docs.test/a?utm_source=x".into()], now);
    assert_eq!(shell.tab_count(), 2, "Mini Window is the default");
    let load = shell.mini_view().and_then(|v| v.load).expect("the mini window loads the link");
    assert_eq!((load.url.as_str(), load.opener.as_deref()), ("https://docs.test/a", Some("about:blank")), "cleaned, and judged as a link (S10)");
    assert_eq!(shell.mini_view().map(|v| v.profile), shell.profile_props().map(|p| p.profile), "the current space's profile");

    shell.open_app_links(vec!["https://b.test/".into()], now);
    assert_eq!(shell.tab_count(), 3, "a second link while one shows opens as a tab");
    shell.open_app_links(vec!["https://c.test/".into(), "https://d.test/".into()], now);
    assert_eq!(shell.tab_count(), 5, "several links open as tabs");

    let page = json!({ "url": "https://docs.test/b", "title": "Docs" });
    let mini = shell.mini.clone();
    shell.mini.as_mut().unwrap().url = "http://docs.test/a".into();
    assert_eq!(shell.mini_warning(), None, "a page that is not there yet has no mark");
    shell.mini = mini;
    shell.mini_event("committed", &page);
    assert_eq!(shell.mini_heading(), Some(("Docs".to_owned(), "docs.test".to_owned())));
    assert_eq!(shell.mini_warning(), None);
    shell.mini_event("committed", &json!({ "url": "http://docs.test/b", "title": "Docs" }));
    assert_eq!(shell.mini_warning(), Some("Not Secure"));
    shell.mini_event("committed", &json!({ "url": "https://docs.test/b", "title": "Docs" }));
    assert_eq!(shell.mini_event("prompt", &json!({ "id": 7, "kind": "alert" })), vec![("answer", json!({ "id": 7, "accept": false }))]);
    assert_eq!(shell.mini_event("pullReload", &Value::Null), vec![("reload", Value::Null)]);
    shell.mini_event(mobile_core::mini_window::EVENT, &json!({ "action": "open" }));
    assert!(shell.mini.is_none() && shell.mini_view().is_none());
    assert_eq!(shell.tab_count(), 6);
    let moved = shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == "https://docs.test/b").expect("Open in Tarn loads the page in a tab");
    assert_eq!(moved.opener.as_deref(), Some("about:blank"));
    assert!(moved.adopt, "the engine may move the live page instead of loading it again");

    shell.open_app_links(vec!["https://e.test/".into()], now + std::time::Duration::from_secs(11));
    assert!(shell.mini.is_some());
    shell.mini_event(mobile_core::mini_window::EVENT, &json!({ "action": "close" }));
    assert!(shell.mini.is_none());
    assert_eq!(shell.tab_count(), 6, "close drops the page");
    shell.open_app_links(vec!["https://g.test/".into()], now + std::time::Duration::from_secs(11));
    shell.clear_data();
    assert!(shell.mini.is_none(), "clearing the profile's data closes its mini window");

    shell.set_switch(browser_core::prefs::MINI_WINDOW, false);
    shell.open_app_links(vec!["https://f.test/".into()], now + std::time::Duration::from_secs(11));
    assert!(shell.mini.is_none(), "New Tab");
    assert_eq!(shell.tab_count(), 7);
}

#[test]
fn a_download_in_the_mini_window_is_kept_in_its_own_profile() {
    let (_dir, mut shell) = open();
    shell.mini_windows = true;
    shell.open_app_links(vec!["https://docs.test/".into()], std::time::Instant::now());
    assert!(add_profile(&mut shell, "Banking"));
    let banking = shell.model.profile();
    shell.model.active = None;
    let started = json!({ "id": "9", "state": "started", "name": "a.pdf" });
    shell.mini_event("download", &started);
    assert_eq!(shell.transfers.len(), 1, "it shows without a tab on screen, in another profile");
    shell.mini_event("download", &json!({ "id": "9", "state": "finished", "name": "a.pdf", "path": "/Documents/Downloads/a.pdf" }));
    assert!(shell.transfers.is_empty() && shell.downloads().is_empty(), "the profile on screen keeps no record of it");
    shell.switch_space(0);
    assert_ne!(shell.model.profile(), banking);
    assert_eq!(shell.downloads().iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["/Documents/Downloads/a.pdf"]);
    let personal = active(&shell);
    shell.switch_space(1);
    assert_eq!(shell.model.profile(), banking);
    shell.event(personal, "download", &json!({ "id": "10", "state": "finished", "name": "b.pdf", "path": "/Documents/Downloads/b.pdf" }), 5);
    assert!(shell.downloads().is_empty(), "a tab's download is kept in its own profile too");
    shell.switch_space(0);
    assert_eq!(shell.downloads().len(), 2);
}

#[test]
fn a_listed_site_in_the_mini_window_moves_to_a_tab_that_shows_the_warning() {
    let (_dir, mut shell) = open();
    shell.mini_windows = true;
    shell.filters_held = true;
    shell.open_app_links(vec!["https://docs.test/".into()], std::time::Instant::now());
    assert_eq!(shell.mini_view().map(|v| v.load), Some(None), "held until Shield's filter lists are ready, as a tab's load is");
    shell.filters_held = false;
    shell.mini_event("blocked", &json!({ "reason": "shield", "url": "https://ads.test/", "popup": true }));
    assert!(shell.mini.is_some(), "a refused pop-up leaves the page");
    shell.mini_event("blocked", &json!({ "reason": "listed", "category": "malware", "url": "https://bad.test/" }));
    assert!(shell.mini.is_none());
    let load = shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == "https://bad.test/").expect("a tab loads the listed address");
    assert_eq!(load.opener.as_deref(), Some("about:blank"));
    assert!(!load.adopt, "a page the mini window cannot show loads afresh in the tab");

    shell.open_app_links(vec!["https://docs.test/".into()], std::time::Instant::now());
    shell.mini_event("crashed", &json!({}));
    assert!(shell.mini.is_none() && shell.views().into_iter().filter_map(|v| v.load).any(|l| l.url == "https://docs.test/"), "a tab reloads a crashed page");
}

#[test]
fn a_failed_https_upgrade_in_the_mini_window_moves_to_a_tab_that_shows_the_https_page() {
    let (_dir, mut shell) = open();
    shell.mini_windows = true;
    assert!(shell.set_default_level(ShieldLevel::Lockdown));
    shell.open_app_links(vec!["http://plain.test/x".into()], std::time::Instant::now());
    shell.mini_event("failed", &json!({ "url": "https://other.test/", "message": "net::ERR_CONNECTION_REFUSED" }));
    assert!(shell.mini.is_some(), "another host's failure is the page's own");
    shell.mini_event("failed", &json!({ "url": "https://plain.test/x", "message": "net::ERR_NAME_NOT_RESOLVED" }));
    assert!(shell.mini.is_some(), "offline: the engine's error");
    shell.mini_event("failed", &json!({ "url": "https://plain.test/x", "message": "net::ERR_CONNECTION_REFUSED" }));
    assert!(shell.mini.is_none());
    assert!(shell.views().into_iter().filter_map(|v| v.load).any(|l| l.url == "http://plain.test/x"), "the tab loads the address again and shows the page");
}

#[test]
fn an_extension_sign_in_sheet_stops_at_its_redirect_and_loads_a_new_level_afresh() {
    use mobile_core::extensions::AuthSheet;
    use mobile_core::shell::Load;
    let (_dir, mut shell) = open();
    let profile = shell.model.profile().unwrap().1;
    let now = std::time::Instant::now();
    let redirect = "https://abc.chromiumapp.org/".to_owned();
    let load = Load { url: "https://login.test/".into(), seq: 0, opener: Some(redirect.clone()), file: false, adopt: false, anyway: false };
    let sheet = AuthSheet { profile, request: 7, redirect, url: "https://login.test/".into(), title: String::new(), load, page: None };
    shell.ext.auth = Some(AuthSheet { url: "http://login.test/".into(), ..sheet.clone() });
    assert!(!shell.auth_insecure(), "a page that is not there yet has no mark");
    shell.auth_event("committed", &json!({ "url": "http://login.test/", "title": "" }), now);
    assert!(shell.auth_insecure());
    shell.ext.auth = Some(sheet.clone());
    shell.auth_event("committed", &json!({ "url": "https://login.test/form", "title": "Sign in" }), now);
    let auth = shell.ext.auth.clone().unwrap();
    assert_eq!((auth.url.as_str(), auth.title.as_str()), ("https://login.test/form", "Sign in"));
    shell.auth_event("blocked", &json!({ "url": "https://strict.test/", "reason": "rebuild" }), now);
    let load = shell.ext.auth.clone().unwrap().load;
    assert!(load.url == "https://strict.test/" && load.seq > 0, "a new view loads it: {load:?}");
    assert_eq!(load.opener.as_deref(), Some("https://login.test/form"), "as a link of the page it left (S10)");
    shell.auth_event("authStop", &json!({ "url": "https://abc.chromiumapp.org/cb?code=1" }), now);
    assert!(shell.ext.auth.is_none(), "it closes at the redirect");
    shell.ext.auth = Some(sheet.clone());
    shell.auth_event("blocked", &json!({ "url": "https://bad.test/", "reason": "listed", "category": "malware" }), now);
    assert!(shell.ext.auth.is_none(), "a warned site ends it");
    shell.ext.auth = Some(sheet.clone());
    shell.close_auth_of(profile + 1);
    assert!(shell.ext.auth.is_some(), "another profile's change leaves it");
    shell.clear_data();
    assert!(shell.ext.auth.is_none(), "clearing its profile's data ends it");
    shell.ext.auth = Some(sheet);
    assert!(shell.set_default_level(ShieldLevel::Lockdown));
    assert!(shell.ext.auth.is_none(), "its profile moving to Lockdown ends it");
}

#[test]
fn a_private_or_burner_tab_is_never_captured_and_a_space_keeps_only_its_own_stills() {
    let png = "data:image/png;base64,AAAA";
    let (_dir, mut shell) = open();
    shell.new_tab(Some("http://127.0.0.1:20001/a"));
    let normal = active(&shell);
    let asked = shell.ask_still(normal, (390., 700.));
    assert!(matches!(&asked[..], [Effect::Command(k, "snapshotRect", _)] if *k == normal));
    let Effect::Command(_, _, args) = &asked[0] else { unreachable!() };
    assert!(shell.stills.answer(normal, args["seq"].as_u64(), Some(png)));
    shell.step(|_| Vec::new());
    assert!(shell.stills.get(normal).is_some(), "a tab of the space keeps its still");
    shell.step(|s| {
        s.open_burner();
        Vec::new()
    });
    let burner = active(&shell);
    assert!(shell.ask_still(burner, (390., 700.)).is_empty(), "a burner tab");
    assert_eq!(shell.stills.get(normal), None, "another space's still goes");
    shell.enter_private();
    shell.new_tab(Some("http://127.0.0.1:20001/b"));
    let private = active(&shell);
    assert!(shell.ask_still(private, (390., 700.)).is_empty(), "a private tab");
    assert_eq!(shell.stills.get(private), None);
}

#[test]
fn closing_the_private_space_leaves_no_still_of_its_tabs() {
    let png = "data:image/png;base64,AAAA";
    let (_dir, mut shell) = open();
    shell.enter_private();
    shell.new_tab(Some("http://127.0.0.1:20001/a"));
    let private = active(&shell);
    shell.stills.ask(private, 1, false);
    assert!(shell.stills.answer(private, Some(1), Some(png)));
    shell.close_private();
    assert_eq!(shell.stills.get(private), None);
}

#[test]
fn a_tab_outside_the_visible_order_keeps_its_still_for_the_tab_sheet() {
    let png = "data:image/png;base64,AAAA";
    let (_dir, mut shell) = open();
    for url in ["https://github.com/a", "https://gitlab.com/b", "https://example.com/c"] {
        shell.new_tab(None);
        shell.navigate(url);
        finish(&mut shell, url, "");
    }
    shell.clean_up();
    let groups: Vec<_> = shell.model.groups.iter().map(|g| g.id).collect();
    for id in groups {
        shell.model.toggle_group(&shell.core, id);
    }
    let order = shell.model.visible_tab_order();
    let all: Vec<_> = shell.model.tabs.iter().map(|t| shell.model.key(t)).collect();
    let hidden = *all.iter().find(|k| !order.contains(k)).expect("a tab in a group that is not on top");
    for (seq, key) in (1..).zip(&all) {
        shell.stills.ask(*key, seq, false);
        shell.stills.answer(*key, Some(seq), Some(png));
    }
    shell.keep_space_stills();
    assert!(shell.stills.get(hidden).is_some());
}

#[test]
fn a_closed_tabs_deck_still_never_reaches_the_tab_that_reuses_its_id() {
    let png = "data:image/png;base64,AAAA";
    for private in [false, true] {
        let (_dir, mut shell) = open();
        if private {
            shell.enter_private();
        }
        shell.new_tab(Some("http://127.0.0.1:20001/a"));
        shell.new_tab(Some("http://127.0.0.1:20001/b"));
        let keys = shell.model.ephemeral_keys();
        for (seq, key) in (1..).zip(&keys) {
            shell.stills.ask(*key, seq, false);
            assert!(shell.stills.answer(*key, Some(seq), Some(png)));
            shell.stills.ask(*key, seq + 100, false);
        }
        shell.close_many(&keys);
        let fresh = active(&shell);
        let seq = 100 + 1 + keys.iter().position(|k| *k == fresh).expect("the new tab reuses a closed tab's id") as u64;
        assert_eq!(shell.stills.get(fresh), None);
        assert!(!shell.stills.answer(fresh, Some(seq), Some(png)), "the closed tab's late answer");
        assert!(shell.undo_close());
        assert!(shell.model.visible_tab_order().iter().all(|k| shell.stills.get(*k).is_none()));
    }
}

#[test]
fn a_page_that_closes_its_window_closes_its_tab() {
    let (_dir, mut shell) = open();
    finish(&mut shell, "https://a.test/", "A");
    shell.new_tab(Some("https://sign-in.test/"));
    let popup = active(&shell);
    assert_eq!(shell.tab_count(), 2);
    shell.event(popup, "closed", &Value::Null, 3);
    assert_eq!(shell.tab_count(), 1);
    assert_ne!(shell.model.active, Some(popup));
}

#[test]
fn switching_to_a_space_without_tabs_says_it_opened_an_empty_one() {
    let (_dir, mut shell) = open();
    assert!(add_space(&mut shell, "Work"));
    let work = shell.model.space_ix;
    let tab = active(&shell);
    assert!(!shell.choose_space(0, 1), "Home still has its tab");
    shell.core.disk.delete_tab(tab.id).unwrap();
    shell.model.reload_spaces(&shell.core);
    assert!(shell.choose_space(work, 2));
    assert_eq!(shell.tab_count(), 1);
}

#[test]
fn a_peeked_link_shows_in_the_openers_profile_and_open_in_tab_loads_it_as_a_link_of_its_page() {
    let (_dir, mut shell) = open();
    shell.navigate("https://public.test/");
    let opener = active(&shell);
    shell.event(opener, "popup", &json!({ "url": "https://docs.test/a", "link": true, "peek": true }), 1);
    assert!(shell.peek.is_none() && shell.notice.is_some(), "a page that has not committed peeks nothing");
    finish(&mut shell, "https://public.test/", "Public");
    shell.event(opener, "popup", &json!({ "url": "https://docs.test/a", "link": true, "peek": true }), 3);
    assert_eq!(shell.tab_count(), 1, "a peek opens no tab");
    let load = shell.peek_view().and_then(|v| v.load).expect("the peek loads the link");
    assert_eq!((load.url.as_str(), load.opener.as_deref()), ("https://docs.test/a", Some("https://public.test/")), "judged from the opener (S10)");
    assert_eq!(shell.peek_view().map(|v| v.profile), shell.profile_props().map(|p| p.profile), "the opener's profile");

    shell.peek_event("committed", &json!({ "url": "https://docs.test/b", "title": "Docs" }));
    assert_eq!(shell.peek_heading(), Some(("docs.test".to_owned(), "Docs".to_owned())));
    assert_eq!(shell.peek_event("prompt", &json!({ "id": 7, "kind": "alert" })), vec![("answer", json!({ "id": 7, "accept": false }))]);
    assert_eq!(shell.peek_event("pullReload", &Value::Null), vec![("reload", Value::Null)]);
    shell.peek_event("popup", &json!({ "url": "https://ads.test/", "link": false, "page": true }));
    assert_eq!((shell.tab_count(), shell.peek.is_some()), (1, true), "a window the peeked page opens on its own does not open");
    shell.notice = None;
    shell.peek_event("blocked", &json!({ "url": "", "reason": "popup_limit", "popup": true }));
    assert_eq!(shell.notice.take(), Some(engine::nav_policy::popup_blocked_notice(None)), "a refused pop-up says so");
    shell.peek_event("popup", &json!({ "url": "https://docs.test/c", "link": true, "peek": true }));
    let load = shell.peek_view().and_then(|v| v.load).unwrap();
    assert_eq!((load.url.as_str(), load.opener.as_deref()), ("https://docs.test/c", Some("https://docs.test/b")), "a peek from the peek loads in it");

    shell.peek_event("committed", &json!({ "url": "https://docs.test/c", "title": "C" }));
    shell.peek_to_tab();
    assert!(shell.peek.is_none());
    assert_eq!(shell.tab_count(), 2);
    let moved = shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == "https://docs.test/c").expect("Open in Tab loads the page in a tab");
    assert_eq!(moved.opener.as_deref(), Some("https://docs.test/c"));

    shell.activate(opener);
    shell.event(opener, "popup", &json!({ "url": "https://evil.test/", "link": true, "peek": true }), 4);
    shell.peek_event("blocked", &json!({ "url": "https://evil.test/", "reason": "listed", "category": "malware" }));
    assert!(shell.peek.is_none() && shell.tab_count() == 3, "a warning the sheet cannot show opens in a tab");
    let warned = shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == "https://evil.test/").unwrap();
    assert_eq!(warned.opener.as_deref(), Some("https://public.test/"), "as the opener's link");

    shell.activate(opener);
    shell.event(opener, "popup", &json!({ "url": "https://docs.test/d", "link": true, "peek": true }), 5);
    shell.clear_data();
    assert!(shell.peek.is_none(), "clearing the profile's data closes its peek");
    shell.event(opener, "popup", &json!({ "url": "https://docs.test/d", "link": true, "peek": true }), 6);
    assert!(shell.peek_view().is_some());
    shell.close_tab(opener);
    assert!(shell.peek_view().is_none(), "the peek goes with its tab");
}

#[test]
fn open_in_tab_of_a_peek_in_the_burner_loads_it_in_the_burner_tab() {
    let (_dir, mut shell) = open();
    shell.open_burner();
    assert!(shell.in_burner());
    shell.navigate("https://public.test/");
    finish(&mut shell, "https://public.test/", "Public");
    let burner = active(&shell);
    shell.event(burner, "popup", &json!({ "url": "https://docs.test/", "link": true, "peek": true }), 3);
    assert_eq!(shell.peek.as_ref().map(|p| p.profile.0), Some(true), "in the burner's own profile");
    shell.peek_to_tab();
    assert_eq!(active(&shell), burner);
    let load = shell.views().into_iter().filter(|v| v.key == burner).find_map(|v| v.load).unwrap();
    assert_eq!((load.url.as_str(), load.opener.as_deref()), ("https://docs.test/", Some("https://public.test/")));
}

fn peek(shell: &mut TestShell, url: &str) {
    shell.navigate("https://public.test/");
    finish(shell, "https://public.test/", "Public");
    shell.event(active(shell), "popup", &json!({ "url": url, "link": true, "peek": true }), 3);
    assert!(shell.peek_view().is_some());
}

#[test]
fn a_private_peek_ends_with_its_session() {
    let (_dir, mut shell) = open();
    shell.enter_private();
    peek(&mut shell, "https://secret.test/");
    shell.close_private();
    assert!(shell.peek.is_none());
    shell.enter_private();
    assert!(shell.peek_view().is_none(), "the next session's first tab does not show the last one's peek");
}

#[test]
fn a_burner_peek_ends_with_the_burner() {
    let (_dir, mut shell) = open();
    shell.open_burner();
    peek(&mut shell, "https://secret.test/");
    shell.burn();
    assert!(!shell.in_burner() && shell.peek.is_none());
}

#[test]
fn a_peek_ends_with_its_deleted_profile() {
    let (_dir, mut shell) = open();
    assert!(add_profile(&mut shell, "Banking"));
    let (_, banking) = shell.model.profile().unwrap();
    peek(&mut shell, "https://bank.test/");
    assert!(shell.delete_profile(banking));
    assert!(shell.peek.is_none());
}

#[test]
fn a_peek_moves_to_a_tab_only_for_what_only_a_tab_shows() {
    let (_dir, mut shell) = open();
    peek(&mut shell, "https://docs.test/a");
    assert_eq!(shell.peek_heading().map(|h| h.0), Some("docs.test".to_owned()), "the link asked for, before a commit");
    shell.peek_event("finished", &json!({ "url": "http://localhost:8771/", "title": "" }));
    assert_eq!(shell.peek_heading().map(|h| h.0), Some("docs.test".to_owned()), "never an address that did not commit");
    shell.notice = None;
    shell.peek_event("blocked", &json!({ "url": "http://192.168.1.1/", "reason": "local_network" }));
    assert!(shell.peek.is_some() && shell.tab_count() == 1);
    assert_eq!(shell.notice.as_deref(), Some(engine::nav_policy::LOCAL_NETWORK_BLOCKED));
    shell.peek_event("blocked", &json!({ "url": "https://ads.test/", "reason": "listed", "category": "ads" }));
    assert!(shell.peek.is_some() && shell.tab_count() == 1, "a listed site that does not warn stays a notice");
    shell.peek_event("blocked", &json!({ "url": "http://plain.test/", "reason": "https_only", "user": true }));
    assert!(shell.peek.is_none() && shell.tab_count() == 2, "the HTTPS page needs a tab");
}

#[test]
fn a_link_opened_from_a_peek_takes_the_pop_up_path_of_the_peeked_page() {
    let (_dir, mut shell) = open();
    peek(&mut shell, "https://docs.test/a");
    shell.peek_event("popup", &json!({ "url": "https://docs.test/x", "link": true }));
    assert!(shell.peek.is_some() && shell.tab_count() == 1, "not before the peek has a page");
    shell.peek_event("committed", &json!({ "url": "https://docs.test/a", "title": "A" }));
    shell.peek_event("popup", &json!({ "url": "https://docs.test/x", "link": true }));
    assert!(shell.peek.is_none() && shell.tab_count() == 2);
    let load = shell.views().into_iter().filter_map(|v| v.load).find(|l| l.url == "https://docs.test/x").unwrap();
    assert_eq!(load.opener.as_deref(), Some("https://docs.test/a"), "judged from the peeked page (S10)");

    shell.open_burner();
    peek(&mut shell, "https://docs.test/b");
    shell.peek_event("committed", &json!({ "url": "https://docs.test/b", "title": "B" }));
    shell.peek_event("popup", &json!({ "url": "https://docs.test/y", "link": true }));
    assert!(shell.peek.is_some(), "a burner opens no new tab, so the peek stays");
    assert_eq!(shell.notice.as_deref(), Some("A burner tab does not open pop-ups."));
}
