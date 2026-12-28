// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::browser::pages::HISTORY_TEXT;
use crate::browser::spaces::SpaceCommand;
use browser_core::settings::Pressure;
use browser_core::space_card::SpaceDraft;
use browser_core::tabs::Deletion;

fn browser() -> (tempfile::TempDir, Browser) {
    let dir = tempfile::tempdir().unwrap();
    let b = Browser::open(dir.path());
    (dir, b)
}

fn visit(b: &mut Browser, key: TabKey, url: &str) {
    b.on_event(key, "committed", &json!({ "url": url, "title": "T" }));
    b.on_event(key, "finished", &json!({ "url": url, "title": "T" }));
}

fn blocked_page(b: &Browser) -> Option<crate::browser::blocking::BlockedPage> {
    b.active_page().and_then(|p| p.blocked.clone())
}

fn asked(b: &Browser, name: &str) -> Vec<Value> {
    b.outbox.iter().filter(|(_, n, _)| *n == name).map(|(_, _, a)| a.clone()).collect()
}

#[test]
fn duplicates_close_with_one_undo_that_reopens_them() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    visit(&mut b, first, "https://a.test/x");
    let second = b.new_tab("https://a.test/x#top").unwrap();
    visit(&mut b, second, "https://a.test/x#top");
    let third = b.new_tab("https://a.test/x").unwrap();
    visit(&mut b, third, "https://a.test/x");
    assert_eq!(b.duplicate_tabs().len(), 2);
    b.close_duplicates();
    assert_eq!(b.model.tabs.len(), 1);
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("2 tabs closed"));
    b.take_toast_action();
    assert_eq!(b.model.tabs.len(), 3);
    assert!(b.toast().is_none());
}

#[test]
fn closing_the_active_tab_selects_the_neighbour_the_setting_names() {
    let (_dir, mut b) = browser();
    let tabs: Vec<TabKey> = (0..4).map(|n| b.new_tab(&format!("https://t{n}.test/")).unwrap()).collect();
    let middle = |b: &Browser| {
        b.model
            .tabs
            .iter()
            .map(|t| b.model.key(t))
            .find(|k| tabs.contains(k) && b.model.close_neighbour(*k, &[], false) != b.model.close_neighbour(*k, &[], true))
    };
    let mid = middle(&b).unwrap();
    let next = b.model.close_neighbour(mid, &[], false);
    b.activate(mid);
    b.close_tab(mid);
    assert_eq!(b.model.active, next, "Next by default");
    b.set_pref(browser_core::prefs::CLOSE_SELECTS_PREVIOUS, true);
    let mid = middle(&b).unwrap();
    let previous = b.model.close_neighbour(mid, &[], true);
    b.activate(mid);
    b.close_tab(mid);
    assert_eq!(b.model.active, previous);
}

#[test]
fn the_command_card_opens_what_was_typed_in_a_new_tab() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    let count = b.model.tabs.len();
    b.navigate_in("https://first.test/", true);
    assert_eq!((b.model.active, b.model.tabs.len()), (Some(first), count), "a blank tab takes it");
    visit(&mut b, first, "https://kept.test/");
    b.navigate_in("", true);
    assert_eq!(b.model.tabs.len(), count, "Enter with nothing typed opens no tab");
    b.navigate_in("https://new.test/", true);
    let opened = b.model.active.unwrap();
    assert_ne!(opened, first);
    assert_eq!(b.model.tabs.len(), count + 1);
    assert_eq!(b.pages[&first].url, "https://kept.test/", "the page it was opened over keeps its address");
    assert_eq!(b.pages[&opened].load.as_ref().map(|(url, _)| url.as_str()), Some("https://new.test/"));
}

#[test]
fn new_tab_keeps_the_blank_tab_it_is_pressed_on() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    assert!(b.new_tab_reuses(), "the start page's blank tab");
    b.load(first, "https://first.test/");
    assert!(!b.new_tab_reuses(), "a first load under way");
    b.new_tab(START_URL);
    let blank = b.model.active.unwrap();
    assert!(b.splits.join(first, blank));
    assert!(!b.new_tab_reuses(), "a blank pane in Split View");
}

#[test]
fn a_download_outlives_its_tab_and_is_cancelled_by_id() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    b.new_tab("https://b.test/");
    let path = "/home/u/Downloads/big.zip";
    b.on_download(key, &json!({ "id": "7", "state": "started", "name": "big.zip", "path": path }), true);
    b.close_tab(key);
    b.on_download(key, &json!({ "id": "7", "state": "progress", "done": 10, "total": 20 }), true);
    assert_eq!(b.downloads[0].done, 10);
    b.on_download(key, &json!({ "id": "7", "state": "finished", "name": "big.zip", "path": path, "url": "https://d.test/big.zip" }), true);
    assert_eq!(b.downloads[0].state, "finished");
    assert_eq!(b.core.disk.downloads(profile).unwrap()[0].path, path);
    assert!(b.download_owners.is_empty());
    b.cancel_download("8");
    assert_eq!(b.cancelled_downloads, ["8"]);
}

#[test]
fn a_finished_executable_download_warns_until_dismissed() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.on_download(key, &json!({ "id": "3", "state": "finished", "name": "report.pdf", "path": "/d/report.pdf", "url": "https://d.test/report.pdf" }), true);
    assert!(b.toast().is_some_and(|t| t.tone == browser_core::toast::Tone::Success && !t.held), "a harmless download's notice goes by itself");
    b.on_download(
        key,
        &json!({ "id": "2", "state": "finished", "name": "Setup.AppImage", "path": "/d/Setup.AppImage", "url": "https://d.test/Setup.AppImage" }),
        true,
    );
    let toast = b.toast().unwrap();
    assert_eq!((toast.tone, toast.held), (browser_core::toast::Tone::Warning, true));
    assert_eq!(toast.text, "This file type can run code; open it only if you trust the site it came from. File: \u{201C}Setup.AppImage\u{201D}");
}

#[test]
fn a_flagged_download_waits_for_keep_or_delete() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    for id in ["4", "5"] {
        b.on_download(key, &json!({ "id": id, "state": "started", "name": "x.exe", "pausable": false }), true);
        b.on_download(key, &json!({ "id": id, "state": "flagged", "name": "x.exe", "host": "evil.test" }), true);
    }
    assert_eq!(
        b.toast().map(|t| (t.tone, t.text.as_str())),
        Some((browser_core::toast::Tone::Warning, "x.exe comes from evil.test, a site on the malware list."))
    );
    assert!(b.downloads.iter().all(|d| d.state == "flagged" && d.message == "From evil.test, a site on the malware list. Not saved until you keep it."));
    assert_eq!(crate::snapshot::snapshot(&b, true).downloading, None, "a held download is not counted as saving");
    b.clear_downloads();
    assert_eq!(b.downloads.len(), 2, "Clear keeps downloads that wait for an answer");
    b.keep_download("4", true);
    assert!(b.kept_downloads.is_empty(), "Keep ignores clicks while the rows still move");
    b.downloads_moved -= browser_core::prompts::BYPASS_DELAY;
    b.on_download(key, &json!({ "id": "4", "state": "progress", "done": 0, "total": 9 }), true);
    b.keep_download("4", true);
    assert!(b.kept_downloads.is_empty(), "a progress bar appearing moves the rows");
    b.downloads_moved -= browser_core::prompts::BYPASS_DELAY;
    b.keep_download("4", true);
    assert_eq!(b.downloads.iter().find(|d| d.id == "4").map(|d| d.state.as_str()), Some("started"), "a kept row loses Keep and Delete at once");
    assert!(!browser_core::prompts::stable(b.downloads_moved, std::time::Instant::now()), "a kept row moves the rest");
    b.keep_download("5", false);
    assert_eq!(b.kept_downloads, [("4".to_owned(), true), ("5".to_owned(), false)]);
    assert_eq!(b.downloads.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["4"]);
    assert!(!b.download_owners.contains_key("5"));
    b.on_download(key, &json!({ "id": "4", "state": "started", "name": "x.exe", "path": "/d/x.exe", "pausable": false }), true);
    assert_eq!(b.downloads[0].state, "started");
    b.on_download(key, &json!({ "id": "4", "state": "finished", "name": "x.exe", "path": "/d/x.exe", "url": "https://evil.test/x.exe" }), true);
    assert_eq!(b.core.disk.downloads(profile).unwrap().len(), 1, "only the kept file is recorded");
}

#[test]
fn a_burned_tab_keeps_its_download_running_and_records_nothing() {
    let (_dir, mut b) = browser();
    b.open_burner();
    let key = b.model.active.unwrap();
    let burner_profile = b.model.profile().unwrap().1;
    b.favicons.load(&(true, burner_profile), || (vec![("a.test".to_owned(), std::sync::Arc::from("icon"))], Vec::new()));
    b.on_download(key, &json!({ "id": "9", "state": "started", "name": "a.zip", "path": "/d/a.zip" }), true);
    b.close_tab(key);
    assert!(!b.model.burner_shown());
    assert_eq!(b.released.len(), 1);
    assert!(b.favicons.icons(&(true, burner_profile)).next().is_none(), "burning forgets the burner's icons");
    b.on_download(key, &json!({ "id": "9", "state": "finished", "name": "a.zip", "path": "/d/a.zip", "url": "https://d.test/a.zip" }), true);
    assert_eq!(b.downloads[0].state, "finished");
    assert!(b.core.store(true).downloads(burner_profile).unwrap().is_empty());
    assert!(b.download_owners.is_empty());
}

#[test]
fn a_burner_tab_has_its_own_store_keeps_nothing_and_burns_on_close() {
    let (_dir, mut b) = browser();
    let home = b.model.space_ix;
    let profile = b.model.profile().unwrap().1;
    b.open_burner();
    assert!(b.model.burner_shown());
    let key = b.model.active.unwrap();
    let prop = b.store_prop(key);
    assert!(prop.starts_with("burner:") && prop.len() == 7 + 32, "{prop}");
    assert!(crate::data::StoreKey::parse(&prop).is_some());
    visit(&mut b, key, "https://burn.test/");
    let burner_profile = b.model.profile().unwrap().1;
    assert!(b.core.store(true).history(burner_profile, 10).unwrap().is_empty());
    b.close_tab(key);
    assert_eq!(b.model.space_ix, home);
    assert!(!b.model.burner_shown());
    assert_eq!(b.released.len(), 1);
    assert!(b.model.closed_tabs.newest().is_none(), "a burner tab never goes on the reopen stack");
    assert_eq!(b.model.profile().unwrap().1, profile);
}

#[test]
fn the_reader_opens_from_an_answer_for_the_page_on_screen() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/a");
    let probe = asked(&b, "readArticle");
    assert_eq!(probe.len(), 1);
    assert_eq!(probe[0]["probe"], true);
    let seq = probe[0]["seq"].as_u64().unwrap();
    b.on_event(key, "article", &json!({ "seq": seq, "url": "https://elsewhere.test/", "text": "1" }));
    assert!(b.articles.is_empty(), "an answer for another page is dropped");
    b.on_event(key, "article", &json!({ "seq": seq, "url": "https://news.test/a", "text": "1" }));
    assert!(b.articles.is_empty(), "each sequence number answers once");
    b.outbox.clear();
    b.toggle_reader();
    let read = asked(&b, "readArticle");
    let seq = read[0]["seq"].as_u64().unwrap();
    let article = json!({ "t": "Headline", "b": "By A", "p": [["h", "Part"], ["p", "Body text."]] }).to_string();
    b.on_event(key, "article", &json!({ "seq": seq, "url": "https://news.test/a", "text": article }));
    let reader = b.reader.clone().unwrap();
    assert_eq!((reader.title.as_str(), reader.blocks.len()), ("Headline", 2));
    assert!(crate::snapshot::snapshot(&b, true).views.iter().all(|v| !v.active || b.reader.is_some()));
    b.on_event(key, "committed", &json!({ "url": "https://news.test/b" }));
    assert!(b.reader.is_none(), "a new page closes the reader");
    b.toggle_reader();
    let seq = asked(&b, "readArticle").last().unwrap()["seq"].as_u64().unwrap();
    b.on_event(key, "article", &json!({ "seq": seq, "url": "https://news.test/b", "text": "" }));
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("No article found on this page"));
}

#[test]
fn a_selection_and_a_loaded_tab_reach_the_assistant_and_a_sleeping_tab_is_never_read() {
    use browser_core::assistant::Pill;
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    visit(&mut b, first, "https://a.test/");
    let menu = |b: &Browser| crate::snapshot::views(b, true).into_iter().find(|v| v.key == first).map(|v| v.assistant);
    assert_eq!(menu(&b), Some(Value::Null), "no assistant entry while AI is off");
    let profile = b.model.profile().unwrap().1;
    b.core.disk.set_profile_ai(profile, true).unwrap();
    assert_eq!(menu(&b).unwrap()[0], "Summarize");

    b.on_event(first, "assistantSelection", &json!({ "url": "https://a.test/", "text": " chosen ", "command": "Explain" }));
    assert_eq!(
        b.assistant_pages.pop(),
        Some((
            b.model.assistant_origin(&b.core, Some("https://a.test/")).unwrap(),
            Pill::Selection { url: "https://a.test/".into(), text: "chosen".into() },
            Some("Explain".into())
        ))
    );
    b.on_event(first, "assistantSelection", &json!({ "url": "https://a.test/", "text": "" }));
    assert!(b.assistant_pages.is_empty(), "nothing selected attaches nothing");
    b.on_event(first, "assistantSelection", &json!({ "url": "https://a.test/left", "text": "old" }));
    assert!(b.assistant_pages.is_empty(), "a selection from a page the tab has left is dropped");

    let second = b.new_tab("https://b.test/").unwrap();
    visit(&mut b, second, "https://b.test/");
    let listed: Vec<(TabKey, bool)> =
        b.model.assistant_tabs(&b.core, |k, t| b.current_url(k).unwrap_or_else(|| t.url.clone())).into_iter().map(|c| (c.key, c.awake)).collect();
    assert_eq!(listed, [(first, true)]);
    b.outbox.clear();
    b.read_tab_for_assistant(first);
    let seq = asked(&b, "readText")[0]["seq"].as_u64().unwrap();
    b.on_event(first, "pageText", &json!({ "seq": seq, "url": "https://a.test/", "text": "page a" }));
    assert!(matches!(b.assistant_pages.pop(), Some((_, Pill::Tab { text, .. }, None)) if text == "page a"));

    b.core.disk.set_profile_ai(profile, false).unwrap();
    b.outbox.clear();
    b.read_tab_for_assistant(first);
    assert!(asked(&b, "readText").is_empty(), "a tab is read only where the assistant is offered");
    b.core.disk.set_profile_ai(profile, true).unwrap();

    b.model.lifecycle.remove(first);
    b.outbox.clear();
    b.read_tab_for_assistant(first);
    assert!(asked(&b, "readText").is_empty(), "a sleeping tab is never woken to be read");
}

#[test]
fn a_pinch_at_the_smallest_zoom_offers_a_summary_only_where_the_assistant_may_see_the_page() {
    use browser_core::assistant::Pill;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/a");
    let pinch = |scale: f64| json!({ "scale": scale });
    assert!(!b.pinch_summarises(key, &pinch(0.4)), "nothing while AI is off");
    let profile = b.model.profile().unwrap().1;
    b.core.disk.set_profile_ai(profile, true).unwrap();
    assert!(b.pinch_summarises(key, &pinch(0.4)));
    assert!(!b.pinch_summarises(key, &pinch(0.9)), "a small pinch is not enough");

    b.outbox.clear();
    b.summarise_page();
    let seq = asked(&b, "readText")[0]["seq"].as_u64().unwrap();
    b.on_event(key, "pageText", &json!({ "seq": seq, "url": "https://news.test/a", "text": "story" }));
    let (_, pill, command) = b.assistant_pages.pop().unwrap();
    assert!(matches!(pill, Pill::Page { ref text, .. } if text == "story"));
    assert_eq!(command.as_deref(), Some(browser_core::assistant::commands::SUMMARIZE));

    let other = b.new_tab("https://b.test/").unwrap();
    b.activate(key);
    assert!(!b.pinch_summarises(other, &pinch(0.4)), "only the page on screen");
    b.set_site_level(Some(ShieldLevel::Lockdown));
    assert!(!b.pinch_summarises(key, &pinch(0.4)), "never on a Lockdown page");
    b.set_site_level(None);
    b.private_space();
    let private = b.model.active.unwrap();
    visit(&mut b, private, "https://news.test/a");
    assert!(!b.pinch_summarises(private, &pinch(0.4)), "never in a private space");
}

#[test]
fn page_text_is_kept_only_when_switched_on_and_never_in_private() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://text.test/");
    assert!(asked(&b, "readText").is_empty(), "off by default");
    b.toggle_off_setting(HISTORY_TEXT);
    b.outbox.clear();
    visit(&mut b, key, "https://text.test/");
    let ask = asked(&b, "readText");
    assert_eq!(ask[0]["maxChars"], store::MAX_HISTORY_TEXT);
    let seq = ask[0]["seq"].as_u64().unwrap();
    b.on_event(key, "pageText", &json!({ "seq": seq, "url": "https://text.test/", "text": "the quick zebrafish" }));
    let profile = b.model.profile().unwrap().1;
    assert_eq!(b.core.disk.search_history_text(profile, "zebra", 5).unwrap().len(), 1);
    assert_eq!(b.cached_text_matches("ze"), Some(Vec::new()), "under three characters there is no text search");
    assert_eq!(b.cached_text_matches("zebra"), None, "not searched yet, so the field waits");
    assert_eq!(b.search_text_matches("zebra", 6).len(), 1);
    assert_eq!(b.cached_text_matches("zebra").map(|f| f.len()), Some(1), "the matches are kept for the query");
    b.toggle_off_setting(HISTORY_TEXT);
    assert!(b.core.disk.search_history_text(profile, "zebra", 5).unwrap().is_empty(), "turning it off forgets the text");
    assert_eq!(b.cached_text_matches("zebra"), Some(Vec::new()));
    b.toggle_off_setting(HISTORY_TEXT);
    b.private_space();
    let private = b.model.active.unwrap();
    b.outbox.clear();
    visit(&mut b, private, "https://text.test/");
    assert!(asked(&b, "readText").is_empty());
}

#[test]
fn find_in_tabs_lists_text_matches_above_title_matches() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    visit(&mut b, first, "https://alpha.test/");
    let second = b.new_tab("https://beta.test/").unwrap();
    visit(&mut b, second, "https://beta.test/");
    b.outbox.clear();
    b.find_in_tabs("alpha");
    assert_eq!(b.find_rows.len(), 1);
    assert_eq!(b.find_rows[0].detail, "Title or address");
    let asks: Vec<(TabKey, Value)> = b.outbox.iter().filter(|(_, n, _)| *n == "findText").map(|(k, _, a)| (*k, a.clone())).collect();
    assert_eq!(asks.len(), 2);
    let (key, args) = asks.iter().find(|(k, _)| *k == second).unwrap();
    b.on_event(*key, "textFound", &json!({ "seq": args["seq"], "url": "https://beta.test/", "snippets": ["about alpha here"] }));
    assert_eq!(b.find_rows.len(), 2);
    assert_eq!(b.find_rows[0].label, "about alpha here");
    assert_eq!(b.find_rows[0].key, second);
    assert_eq!(b.open_find_row(second), "alpha");
    assert_eq!(b.model.active, Some(second));
}

#[test]
fn shield_counts_each_kind_once_per_page_and_skips_local_popups() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    b.on_event(key, "committed", &json!({ "url": "https://c.test/" }));
    for _ in 0..3 {
        b.on_event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://c.test/" }));
    }
    b.on_event(key, "shielded", &json!({ "kind": "popup", "url": "http://192.168.1.1/" }));
    b.on_event(key, "shielded", &json!({ "kind": "local_network", "url": "http://10.0.0.1/" }));
    let stats = b.core.disk.shield_stats(profile).unwrap();
    assert_eq!((stats.https_upgrades, stats.local_blocked), (1, 1));
    let day = b.core.disk.shield_week(profile).unwrap().pop().unwrap();
    assert_eq!(day.popups_blocked, 0);
    b.on_event(key, "committed", &json!({ "url": "https://c.test/next" }));
    b.on_event(key, "shielded", &json!({ "kind": "popup", "url": "https://ads.test/" }));
    b.on_event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://c.test/" }));
    assert_eq!(b.core.disk.shield_stats(profile).unwrap().https_upgrades, 2);
    assert_eq!(b.core.disk.shield_week(profile).unwrap().pop().unwrap().popups_blocked, 1);
}

#[test]
fn picked_elements_are_hidden_per_host_outside_private_spaces() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://zap.test/page");
    b.outbox.clear();
    b.zap_element();
    let seq = asked(&b, "pick")[0]["seq"].as_u64().unwrap();
    b.on_event(key, "picked", &json!({ "seq": seq, "url": "https://zap.test/page", "selector": "div.ad > p:nth-of-type(2)" }));
    assert_eq!(b.zapped(Some("zap.test")), [("zap.test".to_owned(), "div.ad > p:nth-of-type(2)".to_owned())]);
    assert_eq!(b.zaps(key)["zap.test"][0], "div.ad > p:nth-of-type(2)");
    b.zap_element();
    let seq = asked(&b, "pick").last().unwrap()["seq"].as_u64().unwrap();
    b.on_event(key, "picked", &json!({ "seq": seq, "url": "https://zap.test/page", "selector": "</style>" }));
    assert_eq!(b.zapped(None).len(), 1, "only the picker's shape is stored");
    b.unzap("zap.test", None);
    assert!(b.zapped(None).is_empty());
    b.private_space();
    let private = b.model.active.unwrap();
    assert_eq!(b.zaps(private), json!({}));
    assert!(!b.zappable());
}

#[test]
fn site_styles_carry_dark_mode_and_css_and_reload_the_host() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://style.test/");
    b.outbox.clear();
    b.toggle_site_dark();
    assert!(b.site_dark());
    assert_eq!(asked(&b, "reload").len(), 1);
    b.save_site_css("p { margin: 0 }").unwrap();
    let css = b.styles(key)["style.test"].as_str().unwrap().to_owned();
    assert!(css.starts_with(engine::page_scripts::DARK_CSS) && css.ends_with("p { margin: 0 }"));
    assert!(b.save_site_css(&"x".repeat(store::MAX_SITE_CSS + 1)).unwrap_err().contains("KiB"));
    assert_eq!(b.site_css(), "p { margin: 0 }");
}

#[test]
fn site_scripts_run_only_while_both_switches_are_on_and_never_in_the_private_space() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile_of(&b.core, key);
    visit(&mut b, key, "https://script.test/");
    b.save_site_script("document.title = 'x'").unwrap();
    assert_eq!(b.site_script().map(|s| s.enabled), Some(false), "a new script starts switched off");
    b.set_site_script_enabled("script.test", true);
    assert_eq!(b.site_scripts_in(false, profile), json!({}), "site scripts are off in Settings by default");
    b.outbox.clear();
    b.toggle_off_setting(browser_core::settings::SITE_SCRIPTS);
    assert!(b.site_scripts_on());
    assert_eq!(asked(&b, "reload").len(), 1, "the host's tab loads again with the script");
    assert_eq!(b.site_scripts_in(false, profile), json!({ "script.test": "document.title = 'x'" }));
    assert!(b.save_site_script(&"x".repeat(store::MAX_SITE_SCRIPT + 1)).unwrap_err().contains("KiB"));
    b.set_site_script_enabled("script.test", false);
    assert_eq!(b.site_scripts_in(false, profile), json!({}));
    visit(&mut b, key, "https://other.test/");
    b.set_site_script_enabled("script.test", true);
    assert!(b.site_script().is_none(), "the confirmed host's script switches, not the open tab's");
    assert_eq!(b.site_scripts_in(false, profile), json!({ "script.test": "document.title = 'x'" }));
    b.set_site_script_enabled("script.test", false);
    b.private_space();
    let private = b.model.active.unwrap();
    visit(&mut b, private, "https://script.test/");
    assert!(b.site_script().is_none());
    assert_eq!(b.site_scripts_in(true, b.model.profile_of(&b.core, private)), json!({}));
}

#[test]
fn ruled_hosts_open_in_their_space_and_spaces_switch_on_schedule() {
    let (_dir, mut b) = browser();
    let home = b.model.space_ix;
    let home_id = b.model.current_space().unwrap().space.id;
    b.save_space(&b.new_space_draft());
    let work = b.model.space_ix;
    b.switch_space_by_user(home);
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://docs.test/");
    let work_id = b.model.spaces[work].space.id;
    b.route_site("docs.test", Some(work_id));
    assert_eq!(b.route_choices("docs.test").1, Some(work_id));
    b.on_event(key, "popup", &json!({ "url": "https://docs.test/signin", "link": false }));
    assert_eq!(b.model.space_ix, home, "a script pop-up keeps its opener");
    b.on_event(key, "popup", &json!({ "url": "https://docs.test/new", "link": true }));
    assert_eq!(b.model.space_ix, work);
    assert!(b.pages.values().any(|p| p.load.as_ref().is_some_and(|l| l.0 == "https://docs.test/new")));
    assert_eq!(b.space_rule_rows().len(), 1);
    b.switch_space_by_user(home);
    let before = b.model.tabs.len();
    b.new_tab(START_URL);
    b.navigate_in("https://docs.test/typed", false);
    assert_eq!(b.model.space_ix, work);
    b.switch_space_by_user(home);
    assert_eq!(b.model.tabs.len(), before, "the blank tab that was routed away is gone");
    b.switch_space_by_user(home);
    b.core.disk.set_space_schedule(work_id, store::Schedule { days: 0x7f, start: 0, end: 0 }).unwrap();
    b.model.reload_spaces(&b.core);
    b.schedule_tick();
    assert_eq!(b.model.space_ix, home, "a manual switch holds for an hour");
    b.switched_at = None;
    b.schedule_tick();
    assert_eq!(b.model.current_space().unwrap().space.id, work_id);
    assert_ne!(home_id, work_id);
}

#[test]
fn snapshots_restore_into_a_new_space_and_commands_switch_and_move() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://one.test/");
    b.new_tab("https://two.test/");
    b.save_snapshot();
    let saved = b.snapshots();
    assert_eq!(saved.len(), 1);
    let spaces = b.model.spaces.len();
    b.restore_snapshot(&saved[0], true);
    assert_eq!(b.model.spaces.len(), spaces + 1);
    assert_eq!(b.model.tabs.len(), 2);
    let commands = b.space_commands();
    let switch = commands.iter().find(|(l, _)| l == "Switch to Home").map(|(_, c)| *c).unwrap();
    assert!(commands.iter().any(|(l, c)| l == "Move Tab to Home" && matches!(c, SpaceCommand::Move(..))));
    b.run_space_command(switch);
    assert_eq!(b.model.current_space().unwrap().space.name, "Home");
}

#[test]
fn clean_links_drop_tracking_parameters_and_pages_go_to_the_reading_list() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://shop.test/item?id=4&utm_source=x&utm_medium=y");
    assert_eq!(b.copy_link(true).as_deref(), Some("https://shop.test/item?id=4"));
    assert_eq!(b.toast().unwrap().text, "Link copied, 2 tracking parameters removed");
    assert_eq!(b.toast().unwrap().tone, browser_core::toast::Tone::Success);
    let profile = b.model.profile().unwrap().1;
    assert_eq!(b.core.disk.shield_stats(profile).unwrap().tracking_params, 2);
    assert!(b.qr_code().is_some_and(|(code, host)| !code.is_empty() && host == "shop.test"));
    b.save_for_later();
    b.save_for_later();
    assert_eq!(b.folder_pages(crate::browser::tools::READING_LIST).len(), 1);
    assert_eq!(b.toast().unwrap().text, "Saved to Reading List");
    let id = b.folder_pages(crate::browser::tools::READING_LIST)[0].id;
    b.remove_bookmark(id);
    assert!(b.folder_pages(crate::browser::tools::READING_LIST).is_empty());
}

#[test]
fn a_split_shows_its_panes_and_a_closed_pane_hands_the_focus_on() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    visit(&mut b, first, "https://a.test/");
    let second = b.new_tab("https://b.test/").unwrap();
    let third = b.new_tab("https://c.test/").unwrap();
    // Both tabs can open within the same millisecond; the later one is the more recent.
    b.model.touch(&b.core, third, browser_core::now() + 1);
    b.activate(first);
    b.open_split();
    assert_eq!(b.shown_split().map(|s| s.panes().to_vec()), Some(vec![first, third]), "the most recently used tab joins");
    assert_eq!(b.model.active, Some(third));
    b.split_with(second);
    let snap = crate::snapshot::snapshot(&b, true);
    let shown: Vec<_> = snap.views.iter().filter(|v| v.active).map(|v| (v.key, v.pane)).collect();
    assert_eq!(shown.len(), 3);
    assert!(shown.contains(&(first, Some(0))) && shown.contains(&(second, Some(2))));
    assert_eq!(snap.split.as_ref().map(|s| (s.panes.len(), s.dividers.len())), Some((3, 2)));
    let rows = crate::snapshot::rows(&b);
    assert_eq!(rows.iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), [crate::snapshot::RowKind::Split(third)], "a split lists as one row");
    assert_eq!(rows[0].panes.iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), [first, third, second].map(crate::snapshot::RowKind::Tab), "in layout order");
    assert!(rows[0].panes.iter().all(|r| r.split == Some(true)));
    assert!(crate::snapshot::snapshot(&b, false).split.is_none(), "a panel covers the split");

    b.close_tab(second);
    assert_eq!(b.model.active, Some(third), "the neighbouring pane takes the focus");
    b.on_event(first, "pressed", &Value::Null);
    assert_eq!(b.model.active, Some(first));
    b.swap_panes();
    assert_eq!(b.shown_split().unwrap().panes(), [third, first]);
    b.leave_split(first);
    assert!(b.shown_split().is_none() && b.model.active == Some(first), "a split left with one pane ends");
}

#[test]
fn a_split_out_of_sight_waits_and_its_edge_fades() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    let second = b.new_tab("https://b.test/").unwrap();
    b.open_split();
    let other = b.new_tab("https://c.test/").unwrap();
    assert!(b.shown_split().is_none());
    let rows = crate::snapshot::rows(&b);
    let edge = |key| rows.iter().flat_map(|r| [r].into_iter().chain(&r.panes)).find(|r| r.kind == crate::snapshot::RowKind::Tab(key)).map(|r| r.split);
    assert_eq!((edge(first), edge(second), edge(other)), (Some(Some(false)), Some(Some(false)), Some(None)));
    b.on_event(first, "pressed", &Value::Null);
    assert_eq!(b.model.active, Some(other), "a hidden pane takes no clicks");
    b.activate(first);
    assert_eq!(b.shown_split().map(|s| s.panes().to_vec()), Some(vec![second, first]));
    b.toggle_split();
    assert!(b.shown_split().is_none() && b.splits.of(second).is_none());
}

#[test]
fn a_lone_tab_splits_with_a_copy_but_the_burner_says_it_needs_another() {
    let (_dir, mut b) = browser();
    let only = b.model.active.unwrap();
    visit(&mut b, only, "https://a.test/");
    b.open_split();
    let copy = b.model.active.unwrap();
    assert_ne!(copy, only);
    assert_eq!(b.model.tab(copy).map(|t| t.url.as_str()), Some("https://a.test/"));
    b.open_burner();
    b.open_split();
    assert!(b.shown_split().is_none());
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("Split View needs a second tab"));
}

#[test]
fn a_tab_dropped_on_a_grouped_row_joins_its_group_and_other_windows_reload() {
    let (_dir, mut b) = browser();
    let a = b.model.active.unwrap();
    let c = b.new_tab("https://c.test/").unwrap();
    let d = b.new_tab("https://d.test/").unwrap();
    let id = b.new_group(Some(a)).unwrap();
    let here = b.model.current_space().map(|s| (s.private, s.space.id));
    b.regrouped_space = None;
    b.move_tab_to(c, a, false);
    assert_eq!(b.model.tab(c).unwrap().group_id, Some(id));
    assert_eq!(b.regrouped_space, here, "other windows on this space reload its groups");
    b.regrouped_space = None;
    b.move_tab_to(a, c, false);
    assert_eq!(b.regrouped_space, None, "a reorder inside the group changes no group");
    b.move_tab_to(c, d, false);
    assert_eq!((b.model.tab(c).unwrap().group_id, b.regrouped_space), (None, here), "leaving the group reloads too");
    b.new_folder(None);
    let folder = b.model.folders[0].id;
    b.regrouped_space = None;
    b.move_to_folder(d, folder);
    assert_eq!(b.regrouped_space, None, "filing an ungrouped tab changes no group");
    b.move_to_folder(a, folder);
    assert_eq!((b.model.tab(a).unwrap().group_id, b.regrouped_space), (None, here), "filing a grouped tab takes it out of its group and reloads");
}

#[test]
fn a_dragged_tab_takes_the_place_of_the_row_it_lands_on() {
    let (_dir, mut b) = browser();
    let d = b.model.active.unwrap();
    let c = b.new_tab("https://c.test/").unwrap();
    let a = b.new_tab("https://a.test/").unwrap();
    let order = |b: &Browser| b.model.ephemeral_keys();
    assert_eq!(order(&b), [a, c, d]);
    b.move_tab_to(d, a, false);
    assert_eq!(order(&b), [d, a, c], "the upper half of a row puts it above");
    b.move_tab_to(d, c, true);
    assert_eq!(order(&b), [a, c, d], "the lower half puts it below");
    b.move_tab_to(d, a, true);
    assert_eq!(order(&b), [a, d, c], "below a row above it");
    b.move_tab_to(a, c, false);
    assert_eq!(order(&b), [d, a, c], "above a row below it");
    b.pin_toggle(a);
    b.move_tab_to(c, a, false);
    assert_eq!(b.model.tab(c).unwrap().kind, TabKind::Pinned, "a row of another zone takes the tab into it");
    b.move_tab_to(d, d, true);
    assert_eq!(order(&b), [d]);
}

#[test]
fn the_space_card_creates_edits_and_adds_a_profile() {
    let (_dir, mut b) = browser();
    let home = b.model.space_ix;
    let mut draft = b.new_space_draft();
    draft.name = "Work".into();
    draft.color = "blue".into();
    draft.icon = "code".into();
    assert!(b.save_space(&draft));
    assert!(!b.save_space(&draft), "a taken name is refused");
    assert_ne!(b.model.space_ix, home, "the new space is shown");
    let work = b.model.current_space().unwrap().clone();
    assert_eq!((work.space.name.as_str(), work.space.color.as_str(), work.space.icon.as_str()), ("Work", "blue", "code"));
    b.switch_space_by_user(home);
    let mut edit = SpaceDraft::edit(&work);
    edit.name = "Code".into();
    edit.schedule.days = 0b011_1110;
    assert!(b.save_space(&edit));
    assert_eq!(b.model.space_ix, home, "an edit keeps the shown space");
    let saved = b.model.spaces.iter().find(|s| s.space.id == work.space.id).unwrap();
    assert_eq!((saved.space.name.as_str(), saved.space.schedule), ("Code", store::Schedule { days: 0b011_1110, start: 9, end: 17 }));
    let mut fresh = b.new_space_draft();
    fresh.profile = None;
    fresh.profile_name = "Second".into();
    fresh.profile_color = "green".into();
    assert!(b.save_space(&fresh));
    let second = b.core.disk.profiles().unwrap().into_iter().find(|p| p.name == "Second").unwrap();
    assert_eq!(second.color, "green");
    assert_eq!(b.model.current_space().unwrap().space.profile_id, second.id, "the new profile's space is shown");
}

#[test]
fn a_space_shows_its_theme_until_it_is_left_or_deleted() {
    let (_dir, mut b) = browser();
    let home = b.model.space_ix;
    let shown = || super::themes::SHOWN.with_borrow(Clone::clone);
    let mut draft = b.new_space_draft();
    draft.name = "Work".into();
    draft.theme = Some(browser_core::theme::ThemeRef::BuiltIn("high-contrast"));
    assert!(b.save_space(&draft));
    assert_eq!(shown(), draft.theme, "the new space shows its theme");
    let work = b.model.current_space().map(|s| (s.private, s.space.id)).unwrap();
    b.switch_space_by_user(home);
    assert_eq!(shown(), None, "back on Default");
    b.switch_space_by_user(b.model.spaces.iter().position(|s| (s.private, s.space.id) == work).unwrap());
    assert_eq!(shown(), draft.theme);
    b.delete_space_or_profile(&b.model.deletion(b.model.space_ix).unwrap());
    assert_eq!(shown(), None, "deleting the space in use leaves its theme too");
}

#[test]
fn spaces_and_folders_are_renamed_and_folders_nest() {
    let (_dir, mut b) = browser();
    let mut draft = SpaceDraft::edit(b.model.current_space().unwrap());
    draft.name = "  Work  ".into();
    b.save_space(&draft);
    assert_eq!(b.model.current_space().unwrap().space.name, "Work");
    draft.name = " ".into();
    assert!(!b.save_space(&draft));
    assert_eq!(b.model.current_space().unwrap().space.name, "Work", "a blank name is ignored");
    b.new_folder(None);
    let parent = b.model.folders[0].id;
    b.new_folder(Some(parent));
    let child = b.model.folders.iter().find(|f| f.id != parent).unwrap();
    assert_eq!(child.parent_id, Some(parent));
    assert!(b.model.expanded.contains(&parent));
    b.rename_folder(parent, "Reading");
    assert_eq!(b.model.folders.iter().find(|f| f.id == parent).unwrap().name, "Reading");
}

#[test]
fn a_typed_search_forgets_the_last_count_and_a_step_keeps_it() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.on_event(key, "found", &json!({ "matched": 0 }));
    b.find("x", false);
    assert_eq!(b.pages[&key].found, Some(0));
    b.find_typed("xy");
    assert_eq!(b.pages[&key].found, None);
}

#[test]
fn site_icons_load_at_start_fetch_inside_the_tab_and_go_with_history() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    b.core.disk.set_favicon(profile, "b.test", b"png").unwrap();
    let icons = b.site_icons(&Default::default()).unwrap();
    assert_eq!(icons.find("www.b.test").as_deref(), Some(engine::favicon::data_uri(b"png").as_str()));
    assert!(b.site_icons(&icons).is_none(), "unchanged");
    visit(&mut b, key, "https://b.test/");
    assert!(asked(&b, "readIconLinks").is_empty(), "a fresh stored icon is not fetched again");
    visit(&mut b, key, "http://a.test/");
    assert!(asked(&b, "readIconLinks").is_empty(), "only https");
    for _ in 0..engine::favicon::MAX_TRIES {
        b.outbox.clear();
        visit(&mut b, key, "https://a.test/x");
        let seq = asked(&b, "readIconLinks")[0]["seq"].as_u64().unwrap();
        b.on_event(key, "iconLinks", &json!({ "seq": seq, "url": "https://a.test/x", "text": "https://a.test/i.png\t32x32\nhttps://evil.test/p.png\t64x64" }));
        let fetch = asked(&b, "fetchIcon");
        assert_eq!(fetch[0]["urls"], json!(["https://a.test/i.png", "https://a.test/favicon.ico"]));
        assert_eq!(fetch[0]["page"], "https://a.test/x");
        b.on_icon_event(
            key,
            &json!({ "seq": fetch[0]["seq"], "url": "https://a.test/x", "text": "bm90IGFuIGltYWdl" }),
            engine::favicon::normalize("bm90IGFuIGltYWdl"),
        );
    }
    b.outbox.clear();
    visit(&mut b, key, "https://a.test/x");
    assert!(asked(&b, "readIconLinks").is_empty(), "gives up after MAX_TRIES failed fetches");
    assert!(b.core.disk.favicons(profile).unwrap().iter().all(|(h, _)| h == "b.test"));
    b.clear_history(browser_core::library::HistoryRange::All);
    let cleared = b.site_icons(&icons).unwrap();
    assert!(cleared.find("b.test").is_none());
    b.outbox.clear();
    visit(&mut b, key, "https://a.test/x");
    assert_eq!(asked(&b, "readIconLinks").len(), 1, "a history clear starts over");
    b.close_tab(key);
    let next = b.new_tab("https://a.test/x").unwrap();
    b.outbox.clear();
    visit(&mut b, next, "https://a.test/x");
    assert_eq!(asked(&b, "readIconLinks").len(), 1, "a closed tab's unanswered request does not hold the host");
}

#[test]
fn a_burner_tab_neither_fetches_nor_keeps_site_icons() {
    let (_dir, mut b) = browser();
    b.open_burner();
    let key = b.model.active.unwrap();
    let profile = (true, b.model.profile().unwrap().1);
    b.outbox.clear();
    visit(&mut b, key, "https://a.test/x");
    assert!(asked(&b, "readIconLinks").is_empty(), "a burner tab asks for no icons");
    let ticket = b.favicons.request(&profile, "a.test").unwrap();
    b.requests.insert(900, crate::browser::pages::Request::IconData(key, profile, "a.test".to_owned(), ticket));
    b.on_icon_event(key, &json!({ "seq": 900, "url": "https://a.test/x" }), Some(b"png".to_vec()));
    assert!(b.favicons.icons(&profile).next().is_none(), "a burner answer never enters memory");
    assert!(!b.favicons.is_requested(&profile, "a.test", ticket));
    assert!(b.site_icons(&Default::default()).is_none_or(|icons| icons.find("a.test").is_none()));
}

#[test]
fn the_suggestions_switch_turns_off_history_rows_completion_and_text_search() {
    let (_dir, mut b) = browser();
    let history = [store::HistoryEntry { url: "https://zebra.test/".into(), title: "Zebra".into(), visited_at: browser_core::now(), visits: 5, typed: 3 }];
    let (rows, completion) = b.address_edit("ze", "zeb", &history, 6);
    assert_eq!(rows, [("Zebra".to_owned(), "https://zebra.test/".to_owned())]);
    assert_eq!(completion.map(|c| c.suffix), Some("ra.test".to_owned()));
    b.toggle_off_setting(HISTORY_TEXT);
    assert_eq!(b.cached_text_matches("zebra"), None, "on by default, so the text is searched");
    b.toggle_setting(browser_core::settings::SUGGESTIONS);
    assert!(!b.suggestions());
    let (rows, completion) = b.address_edit("ze", "zeb", &history, 6);
    assert!(rows.is_empty() && completion.is_none());
    assert_eq!(b.cached_text_matches("zebra"), Some(Vec::new()));
    assert!(b.search_text_matches("zebra", 6).is_empty());
}

#[test]
fn search_shortcuts_are_off_until_switched_on_and_work_in_the_private_space() {
    let (_dir, mut b) = browser();
    let loaded = |b: &Browser| b.pages[&b.model.active.unwrap()].load.as_ref().map(|(url, _)| url.clone());
    assert!(!b.search_shortcuts());
    b.navigate_in("!yt cats", false);
    assert_eq!(loaded(&b).as_deref(), Some("https://duckduckgo.com/?q=%21yt+cats"));
    b.toggle_off_setting(browser_core::settings::SEARCH_SHORTCUTS);
    assert!(b.search_shortcuts());
    b.navigate_in("!yt cats", false);
    assert_eq!(loaded(&b).as_deref(), Some("https://www.youtube.com/results?search_query=cats"));
    b.private_space();
    b.navigate_in("cats !w", true);
    assert_eq!(loaded(&b).as_deref(), Some("https://en.wikipedia.org/w/index.php?search=cats"));
}

#[test]
fn the_tab_choices_set_the_live_limit_and_the_sleep_time() {
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    let tabs: Vec<TabKey> = (0..5).map(|n| b.new_tab(&format!("https://t{n}.test/")).unwrap()).collect();
    b.on_event(tabs[0], "playing", &json!({ "playing": true }));
    let live = |b: &Browser, key| b.model.lifecycle.live().any(|k| k == key);
    let number = b.model.lifecycle.born(tabs[0]);
    b.set_live_tabs(0);
    b.apply_tab_choices(false, 1);
    assert_eq!(b.model.lifecycle.born(tabs[0]), number, "the playing tab keeps its view");
    assert_eq!(browser_core::settings::live_tabs(&b.core.disk), 3);
    assert!(!live(&b, first) && !live(&b, tabs[1]) && b.pages[&first].load.is_none(), "the least recent tabs sleep");
    assert!(live(&b, tabs[0]), "a playing tab stays awake");
    assert!(tabs[2..].iter().all(|k| live(&b, *k)));
    assert!(!b.set_sleep_after(0));
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(3 * 3_600), Pressure::Warning, false);
    b.settle_sleeps();
    assert!(live(&b, tabs[2]), "Never keeps idle tabs awake, short of memory too");
    assert!(!b.set_sleep_after(9), "an unknown choice is ignored");
    assert!(b.set_sleep_after(1), "turning sleep on after Never counts idle times afresh");
    b.apply_tab_choices(true, 1);
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(9 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(live(&b, tabs[2]));
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(11 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(!live(&b, tabs[2]) && live(&b, tabs[4]), "after ten minutes, not the shown tab");
}

#[test]
fn background_tabs_over_the_memory_budget_sleep_heaviest_first() {
    use crate::memory::Usage;
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let pinned = b.model.active.unwrap();
    b.pin_toggle(pinned);
    let heavy = b.new_tab("https://heavy.test/").unwrap();
    let recent = b.new_tab("https://recent.test/").unwrap();
    let playing = b.new_tab("https://play.test/").unwrap();
    b.on_event(playing, "playing", &json!({ "playing": true }));
    let pane = b.new_tab("https://pane.test/").unwrap();
    let shown = b.new_tab("https://shown.test/").unwrap();
    b.split_with(pane);
    assert!(b.in_split(pane) && b.in_split(shown));
    let start = Instant::now();
    let sizes = [(pinned, 500), (heavy, 600), (recent, 300), (playing, 500), (pane, 5000), (shown, 100)];
    let usage = sizes.iter().enumerate().map(|(pid, (key, size))| {
        b.processes.insert(*key, pid as i32 + 100);
        (pid as i32 + 100, Usage { footprint: *size, cpu_ns: 0 })
    });
    let usage = usage.collect();
    b.samples.record(usage, start);
    let eleven_minutes_ago = start - Duration::from_secs(11 * 60);
    b.used.extend([pinned, heavy, playing, pane].map(|k| (k, eleven_minutes_ago)));
    b.used.insert(recent, start - Duration::from_secs(30));
    let live = |b: &Browser, key| b.model.lifecycle.live().any(|k| k == key);

    b.sleep_over_budget(start, 1500);

    b.settle_sleeps();
    assert!(!live(&b, heavy) && b.pages[&heavy].load.is_none(), "the heaviest idle tab sleeps");
    assert!([pinned, recent, playing, pane, shown].iter().all(|k| live(&b, *k)), "pinned, recent, playing and shown tabs stay awake");

    b.sleep_over_budget(start + Duration::from_secs(31 * 60), 1000);

    b.settle_sleeps();
    assert!(!live(&b, pinned), "a pinned tab sleeps after half an hour");
    assert!(live(&b, recent), "only as many sleep as the budget needs");
    assert!(live(&b, playing) && live(&b, pane) && live(&b, shown));
}

fn answer_keep(b: &mut Browser, key: TabKey, url: &str, keep: Value) {
    let seq = b.outbox.iter().rev().find(|(k, n, _)| *k == key && *n == "readKeep").map(|(_, _, a)| a["seq"].clone()).expect("the page was asked");
    b.on_event(key, "pageKeep", &json!({ "seq": seq, "url": url, "text": keep.to_string() }));
}

#[test]
fn typed_input_keeps_a_tab_awake_and_a_slept_tab_scrolls_back_once_its_page_loads() {
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let (typed, plain) = (b.new_tab("https://typed.test/").unwrap(), b.new_tab("https://plain.test/").unwrap());
    b.new_tab("https://shown.test/").unwrap();
    visit(&mut b, typed, "https://typed.test/");
    visit(&mut b, plain, "https://plain.test/");
    let live = |b: &Browser, key| b.model.lifecycle.live().any(|k| k == key);
    let late = Instant::now() + Duration::from_secs(2 * 3_600);
    b.outbox.clear();
    b.sleep_idle_tabs(late, Pressure::Normal, false);
    assert_eq!(asked(&b, "readKeep").len(), 2, "each idle tab is asked what sleep would lose");
    assert!(live(&b, typed) && live(&b, plain), "until the page answers, the tab stays awake");
    answer_keep(&mut b, typed, "https://typed.test/", json!({ "edited": true, "x": 0, "y": 40 }));
    answer_keep(&mut b, plain, "https://plain.test/", json!({ "edited": false, "x": 0, "y": 640 }));
    assert!(live(&b, typed) && b.typed_in.contains(&typed), "typed input keeps the tab awake");
    assert!(!live(&b, plain) && b.pages[&plain].load.is_none());
    b.outbox.clear();
    b.sleep_idle_tabs(late, Pressure::Critical, false);
    b.sleep_over_budget(Instant::now(), 0);
    assert!(asked(&b, "readKeep").is_empty() && live(&b, typed), "neither the idle timer nor the budget asks again");
    b.sleep_tab(typed);
    answer_keep(&mut b, typed, "https://typed.test/", json!({ "edited": true, "x": 0, "y": 0 }));
    assert!(!live(&b, typed) && !b.typed_in.contains(&typed), "Sleep Tab sleeps it anyway");
    b.activate(plain);
    b.outbox.clear();
    b.on_event(plain, "committed", &json!({ "url": "https://plain.test/", "title": "T" }));
    assert!(asked(&b, "scrollTo").is_empty(), "the offset waits for the load to finish");
    b.on_event(plain, "finished", &json!({ "url": "https://plain.test/", "title": "T" }));
    assert_eq!(asked(&b, "scrollTo"), [json!({ "x": 0.0, "y": 640.0 })]);
    b.outbox.clear();
    b.on_event(plain, "finished", &json!({ "url": "https://plain.test/", "title": "T" }));
    assert!(asked(&b, "scrollTo").is_empty(), "once");
}

#[test]
fn typed_input_keeps_a_tab_above_the_live_tab_limit_and_a_plain_one_sleeps() {
    let (_dir, mut b) = browser();
    b.set_live_tabs(0);
    b.apply_tab_choices(false, 1);
    let live = |b: &Browser, key| b.model.lifecycle.live().any(|k| k == key);
    let typed = b.new_tab("https://typed.test/").unwrap();
    visit(&mut b, typed, "https://typed.test/");
    let plain = b.new_tab("https://plain.test/").unwrap();
    visit(&mut b, plain, "https://plain.test/");
    assert_eq!(asked(&b, "readKeep").len(), 1, "the tab that left the screen is asked what sleep would lose");
    answer_keep(&mut b, typed, "https://typed.test/", json!({ "edited": true, "x": 0, "y": 0 }));
    for n in 0..3 {
        let key = b.new_tab(&format!("https://more{n}.test/")).unwrap();
        visit(&mut b, key, &format!("https://more{n}.test/"));
    }
    assert!(!live(&b, plain), "an ordinary tab beyond the limit sleeps");
    assert!(live(&b, typed) && b.typed_in.contains(&typed), "typed input keeps its tab awake beyond the limit");
}

#[test]
fn a_tab_slept_by_the_live_tab_limit_scrolls_back_to_where_it_was_left() {
    let (_dir, mut b) = browser();
    b.set_live_tabs(0);
    b.apply_tab_choices(false, 1);
    let first = b.new_tab("https://first.test/").unwrap();
    visit(&mut b, first, "https://first.test/");
    let second = b.new_tab("https://second.test/").unwrap();
    visit(&mut b, second, "https://second.test/");
    answer_keep(&mut b, first, "https://first.test/", json!({ "edited": false, "x": 0, "y": 480 }));
    for n in 0..3 {
        let key = b.new_tab(&format!("https://more{n}.test/")).unwrap();
        visit(&mut b, key, &format!("https://more{n}.test/"));
    }
    assert!(!b.model.lifecycle.live().any(|k| k == first));
    b.activate(first);
    b.outbox.clear();
    b.on_event(first, "finished", &json!({ "url": "https://first.test/", "title": "T" }));
    assert_eq!(asked(&b, "scrollTo"), [json!({ "x": 0.0, "y": 480.0 })]);
}

#[test]
fn a_page_that_does_not_answer_sleeps_after_the_wait_and_lockdown_asks_nothing() {
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let silent = b.new_tab("https://silent.test/").unwrap();
    b.new_tab("https://shown.test/").unwrap();
    visit(&mut b, silent, "https://silent.test/");
    b.outbox.clear();
    b.sleep_tab(silent);
    assert!(!b.expire_keeps(Instant::now()) && b.model.lifecycle.live().any(|k| k == silent));
    assert!(b.expire_keeps(Instant::now() + Duration::from_secs(6)));
    assert!(!b.model.lifecycle.live().any(|k| k == silent) && b.pages[&silent].scroll_back.is_none());
    let locked = b.new_tab("https://locked.test/").unwrap();
    visit(&mut b, locked, "https://locked.test/");
    b.set_site_level(Some(ShieldLevel::Lockdown));
    b.new_tab("https://other.test/").unwrap();
    b.outbox.clear();
    b.sleep_tab(locked);
    assert!(asked(&b, "readKeep").is_empty(), "no script of Tarn's runs on a Lockdown page");
    assert!(!b.model.lifecycle.live().any(|k| k == locked), "it sleeps at once, as the scroll offset and typed input are not read");
}

#[test]
fn sleep_after_never_turns_the_memory_budget_off() {
    use crate::memory::Usage;
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let heavy = b.new_tab("https://heavy.test/").unwrap();
    b.new_tab("https://shown.test/").unwrap();
    b.processes.insert(heavy, 100);
    b.samples.record([(100, Usage { footprint: 4 * engine::lifecycle::BACKGROUND_BUDGET, cpu_ns: 0 })].into(), Instant::now());
    b.used.insert(heavy, Instant::now() - Duration::from_secs(11 * 60));
    let live = |b: &Browser| b.model.lifecycle.live().any(|k| k == heavy);
    b.set_sleep_after(0);
    b.idle_tick(1, Pressure::Normal);
    b.settle_sleeps();
    assert!(live(&b), "Never keeps the budget from sleeping tabs");
    b.set_sleep_after(2);
    b.idle_tick(1, Pressure::Normal);
    b.settle_sleeps();
    assert!(!live(&b), "with a sleep time the budget applies");
}

#[test]
fn save_pdf_names_the_file_after_the_page_and_print_asks_the_active_tab() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.outbox.clear();
    b.print();
    assert!(b.pdf_name().is_none() && asked(&b, "print").is_empty(), "the start page has nothing to print");
    b.on_event(key, "committed", &json!({ "url": "https://news.example/a", "title": "Q3 / Q4 report" }));
    b.on_event(key, "finished", &json!({ "url": "https://news.example/a", "title": "Q3 / Q4 report" }));
    let url = "https://news.example/a".to_owned();
    assert_eq!(b.pdf_name(), Some((key, url.clone(), "Q3 - Q4 report.pdf".to_owned())));
    b.print();
    assert_eq!(asked(&b, "print").len(), 1);
    b.save_pdf(key, &url, std::path::Path::new("/d/Q3 - Q4 report.pdf"));
    assert_eq!(asked(&b, "pdf"), [json!({ "path": "/d/Q3 - Q4 report.pdf" })]);
    b.outbox.clear();
    visit(&mut b, key, "https://news.example/b");
    b.save_pdf(key, &url, std::path::Path::new("/d/x.pdf"));
    assert!(asked(&b, "pdf").is_empty(), "a tab that moved on is not saved under the old page's name");
    b.close_tab(key);
    b.save_pdf(key, "https://news.example/b", std::path::Path::new("/d/x.pdf"));
    assert!(asked(&b, "pdf").is_empty(), "a closed tab gets no command");
}

#[test]
fn tabs_are_bookmarked_once_filed_into_folders_and_reopened_from_them() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    assert_eq!(b.bookmark_tab(None), None, "the start page is not bookmarked");
    visit(&mut b, first, "https://a.test/");
    let id = b.bookmark_tab(None).unwrap();
    assert_eq!(b.bookmark_tab(Some(first)), Some(id));
    assert_eq!(b.bookmarks()[0].title, "T", "the page's current title is saved");
    let second = b.new_tab("https://b.test/").unwrap();
    visit(&mut b, second, "https://b.test/");
    let folder = b.bookmark_all_tabs().unwrap();
    let marks = b.bookmarks();
    assert_eq!(
        marks.iter().filter(|m| m.parent_id == Some(folder)).filter_map(|m| m.url.as_deref()).collect::<Vec<_>>(),
        ["https://b.test/", "https://a.test/"]
    );
    let sub = b.new_bookmark_folder(Some(folder)).unwrap();
    b.rename_bookmark(sub, "  Work  ");
    b.rename_bookmark(sub, " ");
    b.move_bookmark(id, Some(sub));
    b.move_bookmark(folder, Some(sub));
    let marks = b.bookmarks();
    let get = |id| marks.iter().find(|m| m.id == id).unwrap();
    assert_eq!(get(sub).title, "Work", "a blank name keeps the old one");
    assert_eq!(get(id).parent_id, Some(sub));
    assert_eq!(get(folder).parent_id, None, "a folder cannot move into its own subfolder");
    b.open_bookmark("https://a.test/");
    assert_eq!(b.model.active, Some(first), "an open page is switched to");
    let tabs = b.model.tabs.len();
    b.open_bookmark("javascript:alert(1)");
    assert_eq!(b.model.tabs.len(), tabs, "a bookmarklet is refused like a typed one");
    b.open_bookmark("https://c.test/");
    assert_eq!(b.model.tabs.len(), tabs + 1);
    assert_eq!(b.active_page().and_then(|p| p.typed.as_deref()), Some("https://c.test/"));
    b.delete_bookmark(folder);
    assert!(b.bookmarks().is_empty(), "a folder goes with everything in it");
}

fn group_row(b: &Browser, id: Id) -> crate::snapshot::Row {
    crate::snapshot::rows(b).into_iter().find(|r| r.kind == crate::snapshot::RowKind::Group(id)).unwrap()
}

fn pane_keys(row: &crate::snapshot::Row) -> Vec<crate::snapshot::RowKind> {
    row.panes.iter().map(|r| r.kind.clone()).collect()
}

#[test]
fn a_group_takes_a_listed_symbol_or_one_emoji_as_its_icon_and_keeps_it_when_reopened() {
    let (_dir, mut b) = browser();
    let a = b.new_tab("https://a.test/").unwrap();
    let id = b.new_group(Some(a)).unwrap();
    b.set_group_icon(id, "briefcase");
    assert_eq!(group_row(&b, id).icon, "briefcase");
    b.set_group_icon(id, "not a symbol");
    assert_eq!(group_row(&b, id).icon, "briefcase", "anything else changes nothing");
    assert!(b.toast().is_some(), "and says why");
    b.set_group_icon(id, "🚀");
    assert_eq!(group_row(&b, id).icon, "🚀");
    b.close_group(id);
    b.reopen();
    let reopened = b.model.groups.iter().find(|g| g.name == b.model.groups[0].name).map(|g| g.icon.clone());
    assert_eq!(reopened.as_deref(), Some("🚀"), "a reopened group keeps its icon");
}

#[test]
fn groups_hold_tabs_collapse_to_the_active_one_and_reopen_as_a_group() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    let a = b.new_tab("https://a.test/").unwrap();
    let c = b.new_tab("https://c.test/").unwrap();
    let id = b.new_group(Some(a)).unwrap();
    b.set_tab_group(c, Some(id));
    assert_eq!(pane_keys(&group_row(&b, id)), [c, a].map(crate::snapshot::RowKind::Tab));
    let loose: Vec<_> = crate::snapshot::rows(&b).into_iter().filter(|r| matches!(r.kind, crate::snapshot::RowKind::Tab(_))).map(|r| r.kind).collect();
    assert_eq!(loose, [crate::snapshot::RowKind::Tab(first)], "grouped tabs show only in their card");
    b.toggle_group(id);
    let row = group_row(&b, id);
    assert!(!row.open);
    assert_eq!(pane_keys(&row), [crate::snapshot::RowKind::Tab(c)], "a collapsed group shows its active tab");
    b.rename_group(id, " Work ");
    b.set_group_color(id, "green");
    let row = group_row(&b, id);
    assert_eq!((row.label.as_str(), row.color), ("Work", 0x30d158));
    b.close_group(id);
    assert!(b.model.groups.is_empty() && b.model.tab(a).is_none() && b.model.tab(c).is_none());
    assert_eq!(b.toast().unwrap().text, "Group closed");
    b.reopen();
    let group = b.model.groups[0].clone();
    assert_eq!((group.name.as_str(), group.color.as_str()), ("Work", "green"));
    assert_eq!(b.model.tabs.iter().filter(|t| t.group_id == Some(group.id)).count(), 2);
    let grouped = b.model.tabs.iter().find(|t| t.group_id == Some(group.id)).map(|t| b.model.key(t)).unwrap();
    b.close_tab(grouped);
    b.reopen();
    assert_eq!(b.model.tab(b.model.active.unwrap()).unwrap().group_id, Some(group.id), "a closed tab reopens in its group");
    b.regrouped_space = None;
    b.ungroup(group.id);
    assert!(b.model.groups.is_empty());
    assert!(b.model.tabs.iter().all(|t| t.group_id.is_none()));
    assert_eq!(b.regrouped_space, b.model.current_space().map(|s| (s.private, s.space.id)), "other windows on this space reload it");
    assert_eq!(b.forgotten_groups.last(), Some(&(false, group.id)), "and drop the group from their reopen stacks");
}

#[test]
fn a_dropped_tab_joins_the_group_it_lands_in() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    let a = b.new_tab("https://a.test/").unwrap();
    let id = b.new_group(Some(a)).unwrap();
    b.move_tab_to(first, a, false);
    assert_eq!(b.model.tab(first).unwrap().group_id, Some(id), "dropped on a grouped tab");
    b.set_tab_group(first, None);
    b.pin_toggle(first);
    b.move_to_group(first, id);
    let tab = b.model.tab(first).unwrap();
    assert_eq!((tab.kind, tab.group_id), (TabKind::Ephemeral, Some(id)), "dropped on the group's header");
}

#[test]
fn clean_up_sorts_loose_tabs_into_groups_and_archives_unused_ones() {
    let (_dir, mut b) = browser();
    assert!(!crate::snapshot::snapshot(&b, true).cleanable);
    b.new_tab("https://github.com/tarn").unwrap();
    b.new_tab("https://gitlab.com/tarn").unwrap();
    assert!(crate::snapshot::snapshot(&b, true).cleanable);
    b.clean_up_tabs();
    assert_eq!(b.toast().unwrap().text, "Sorted 2 tabs into groups");
    let group = b.model.groups[0].clone();
    assert_eq!((group.name.as_str(), group.color.as_str()), ("Development", "indigo"));
    assert!(!crate::snapshot::snapshot(&b, true).cleanable);
    b.clean_up_tabs();
    assert_eq!(b.toast().unwrap().text, "Nothing to sort. Settings › Browsing › Tabs can archive unused tabs too.");

    let old = b.new_tab("https://old.test/").unwrap();
    b.new_tab("https://new.test/").unwrap();
    b.core.disk.touch_tab(old.id, 1).unwrap();
    assert_eq!(b.archive_unused_tabs(), 0, "archiving is off by default");
    b.set_archive_after(2);
    assert_eq!(b.archive_after_index(), 2);
    assert!(b.model.tab(old).is_none(), "choosing a time archives right away");
    let archived = b.folder_pages(browser_core::closed::ARCHIVE_FOLDER);
    assert_eq!(archived.iter().map(|m| m.url.as_deref()).collect::<Vec<_>>(), [Some("https://old.test/")]);
    b.clean_up_tabs();
    assert_eq!(b.toast().unwrap().text, "Already tidy");
}

#[test]
fn undo_sort_puts_the_tabs_back_and_removes_the_groups_clean_up_made() {
    let (_dir, mut b) = browser();
    let a = b.new_tab("https://github.com/tarn").unwrap();
    let c = b.new_tab("https://gitlab.com/tarn").unwrap();
    b.clean_up_tabs();
    let group = b.model.groups[0].clone();
    assert_eq!(group.icon, "code", "Clean Up gives the group its category's icon");
    assert!(matches!(b.toast().unwrap().action, Some(crate::browser::ToastAction::UndoSort(_))));
    b.take_toast_action();
    assert!(b.model.groups.is_empty(), "the group it made goes once empty");
    assert!([a, c].iter().all(|k| b.model.tab(*k).is_some_and(|t| t.group_id.is_none())), "and the tabs are loose again");
    assert_eq!(b.forgotten_groups.last(), Some(&(false, group.id)), "and every window forgets the group");
}

#[test]
fn site_overrides_and_zoom_levels_are_listed_and_removed() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://a.test/");
    b.set_site_level(Some(ShieldLevel::Strict));
    b.zoom(1);
    assert_eq!(b.site_overrides(), [("a.test".to_owned(), ShieldLevel::Strict)]);
    assert_eq!(b.site_zooms(), [("a.test".to_owned(), 1.1)]);
    b.outbox.clear();
    b.remove_site_zoom(None);
    assert!(b.site_zooms().is_empty());
    assert_eq!(asked(&b, "zoom"), [json!({ "factor": 1.0 })], "the open page goes back to actual size");
    b.remove_site_override("a.test");
    assert!(b.site_overrides().is_empty());
    assert_eq!(b.level_for(key, "https://a.test/"), b.default_level());
}

#[test]
fn delete_everything_empties_the_profile_and_moves_its_store() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap();
    let old = b.store_prop(key);
    visit(&mut b, key, "https://a.test/");
    b.zoom(1);
    b.set_site_level(Some(ShieldLevel::Strict));
    b.new_tab("https://b.test/");
    let (name, json) = b.export_profile().unwrap();
    assert_eq!(name, "Tarn export Personal.json");
    assert!(json.contains("https://a.test/"));
    b.on_download(key, &json!({ "id": "5", "state": "started", "name": "a.zip", "path": "/d/a.zip" }), true);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let wipes = b.delete_profile_data();
    assert_eq!(wipes, [profile_data::Wipe { key: crate::data::StoreKey::parse(&old).unwrap(), remove: Some(old.clone()) }]);
    assert!(b.core.disk.history(profile.1, 10).unwrap().is_empty());
    assert!(b.site_zooms().is_empty() && b.site_overrides().is_empty());
    assert_eq!(b.model.profile(), Some(profile));
    assert_eq!(b.model.current_space().unwrap().space.name, "Home");
    assert_eq!(b.model.tabs.len(), 1);
    assert_ne!(b.store_prop(b.model.active.unwrap()), old, "the profile moved to a new website data store");
    b.on_download(key, &json!({ "id": "5", "state": "finished", "name": "a.zip", "path": "/d/a.zip", "url": "https://d.test/a.zip" }), true);
    assert!(b.core.disk.downloads(profile.1).unwrap().is_empty(), "a download started before the wipe is not recorded");
}

#[test]
fn delete_everything_in_the_private_space_clears_its_session() {
    let (_dir, mut b) = browser();
    b.private_space();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://a.test/");
    let prop = b.store_prop(key);
    let wipes = b.delete_profile_data();
    assert_eq!(wipes, [profile_data::Wipe { key: crate::data::StoreKey::parse(&prop).unwrap(), remove: None }]);
    assert!(b.model.current_space().unwrap().private);
    assert_eq!(b.store_prop(b.model.active.unwrap()), prop, "the private session stays, emptied");
    assert!(b.export_profile().is_err(), "private data is never exported");
}

#[test]
fn only_delete_everything_drops_finished_downloads_from_the_list() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let (private, profile) = b.model.profile().unwrap();
    b.on_download(key, &json!({ "id": "6", "state": "finished", "name": "b.zip", "path": "/d/b.zip", "url": "https://d.test/b.zip" }), true);
    b.forget_profile(private, profile);
    assert_eq!(b.downloads.len(), 1, "another window keeps its list");
    b.delete_profile_data();
    assert!(b.downloads.is_empty());
}

#[test]
fn a_dangerous_site_gets_the_warning_page_and_visit_anyway_waits_then_lasts_until_quit() {
    use browser_core::site::BYPASS_DELAY;
    use shield::Category;
    let (dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/");
    b.on_event(key, "blocked", &json!({ "url": "https://evil.test/x", "reason": "listed", "category": "malware" }));
    assert_eq!(blocked_page(&b).map(|p| (p.url, p.category)), Some(("https://evil.test/x".to_owned(), Category::Malware)));
    assert!(crate::snapshot::snapshot(&b, true).blocked.is_some(), "the warning page covers the tab");
    assert!(!b.pages[&key].loading);
    b.visit_anyway();
    assert!(blocked_page(&b).is_some(), "a click right after the page showed is ignored");
    b.visit_anyway_at(b.guard_since + BYPASS_DELAY);
    assert!(blocked_page(&b).is_none());
    assert_eq!(b.pages[&key].load.as_ref().map(|l| l.0.as_str()), Some("https://evil.test/x"), "loaded as the user's own navigation");
    assert_eq!(b.blocking(key)["exceptions"], json!(["evil.test"]));
    let other = b.new_tab("https://news.test/").unwrap();
    assert_eq!(b.blocking(other)["exceptions"], json!(["evil.test"]), "remembered for the profile");
    b.private_space();
    let private = b.model.active.unwrap();
    assert_eq!(b.blocking(private)["exceptions"], json!([]), "not for another profile");
    drop(b);
    let again = Browser::open(dir.path());
    assert_eq!(again.blocking(again.model.active.unwrap())["exceptions"], json!([]), "nothing is stored");
}

#[test]
fn visit_anyway_waits_until_a_sidebar_slide_has_ended() {
    use browser_core::site::BYPASS_DELAY;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/");
    let slide = std::time::Duration::from_millis(280);
    let toggled = std::time::Instant::now();
    b.sidebar_moved(slide);
    assert!(
        !browser_core::prompts::stable(b.downloads_moved, toggled + BYPASS_DELAY + std::time::Duration::from_millis(100)),
        "the downloads panel slides too"
    );
    b.on_event(key, "blocked", &json!({ "url": "https://evil.test/x", "reason": "listed", "category": "malware" }));
    b.visit_anyway_at(toggled + BYPASS_DELAY + std::time::Duration::from_millis(100));
    assert!(blocked_page(&b).is_some(), "a warning shown mid-slide still waits for the slide to end");
    b.visit_anyway_at(b.guard_since + BYPASS_DELAY);
    assert!(blocked_page(&b).is_none());
}

#[test]
fn adult_sites_have_no_way_past_and_go_back_keeps_the_page() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/");
    b.on_event(key, "blocked", &json!({ "url": "https://adult.test/", "reason": "listed", "category": "adult" }));
    b.visit_anyway_at(b.guard_since + std::time::Duration::from_secs(60));
    assert!(blocked_page(&b).is_some(), "Visit Anyway is for malware only");
    b.leave_blocked();
    assert!(blocked_page(&b).is_none());
    assert_eq!(b.pages[&key].url, "https://news.test/");
    b.on_event(key, "blocked", &json!({ "url": "https://adult.test/", "reason": "listed", "category": "adult" }));
    b.navigate_in("https://other.test/", false);
    assert!(blocked_page(&b).is_none(), "a new load leaves the warning page");
    b.on_event(key, "blocked", &json!({ "url": "https://ads.test/", "reason": "listed", "category": "popups" }));
    assert!(blocked_page(&b).is_none());
    assert!(matches!(&b.notice, Some(Notice::Open { message, .. }) if message == "Stopped a redirect to ads.test, a known pop-up ad site."));
}

#[test]
fn pausing_a_site_drops_its_ad_rules_and_the_privacy_list_turns_it_on_again() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.navigate_in("https://news.test/", false);
    visit(&mut b, key, "https://news.test/");
    let view = |b: &Browser| crate::snapshot::views(b, true).into_iter().find(|v| v.key == key).unwrap();
    assert!(view(&b).filtered);
    b.set_site_paused("news.test", true);
    assert!(b.site_paused("news.test") && !view(&b).filtered, "the tab reloads without ad, tracker and cookie-banner rules");
    assert_eq!(b.paused_sites(), ["news.test"]);
    assert_eq!(b.blocking(key)["paused"], json!(["news.test"]));
    let profile = b.model.profile().unwrap().1;
    assert_eq!(b.core.disk.paused_sites(profile).unwrap(), ["news.test"]);
    b.set_site_paused("news.test", false);
    assert!(view(&b).filtered && b.paused_sites().is_empty());
}

#[test]
fn pop_up_rules_and_permission_rows_belong_to_the_site_in_the_popover() {
    use engine::nav_policy::PopupRule;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/a");
    b.set_site_popups(PopupRule::Block);
    assert_eq!(b.site_popups(), PopupRule::Block);
    assert_eq!(b.blocking(key)["popups"], json!({ "https://news.test": "block" }));
    b.set_site_popups(PopupRule::Default);
    assert_eq!(b.blocking(key)["popups"], json!({}));
    let profile = b.model.profile().unwrap().1;
    b.core.disk.set_permission(profile, "https://news.test", "microphone", "deny").unwrap();
    b.core.disk.set_permission(profile, "https://other.test", "camera", "allow").unwrap();
    let rows = b.site_permissions();
    assert_eq!(rows.iter().map(|r| (r.label.as_str(), r.decision.as_str())).collect::<Vec<_>>(), [("Microphone", "deny")]);
    b.set_site_permission("https://news.test", "microphone", Some("ask"));
    b.on_event(key, "prompt", &json!({ "id": 4, "kind": "microphone", "origin": "https://news.test" }));
    assert!(asked(&b, "answer").is_empty(), "Ask asks again");
    assert_eq!(b.pages[&key].prompts.len(), 1);
    b.set_site_permission("https://news.test", "microphone", None);
    assert!(b.site_permissions().is_empty());
}

#[test]
fn privacy_switches_choose_the_domain_sets_and_adult_starts_off() {
    use shield::Category;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    assert_eq!(b.set_categories(), [Category::Malware, Category::Popups]);
    assert_eq!(b.blocking(key)["sets"], json!(["malware", "popups"]));
    b.toggle_set(Category::Adult);
    b.toggle_set(Category::Popups);
    assert_eq!(b.blocking(key)["sets"], json!(["malware", "adult"]));
    b.toggle_set(Category::Malware);
    assert!(!b.lists().contains(&"malware".to_owned()), "the malware switch also turns off its rule list");
}

#[test]
fn clearing_site_data_forgets_its_zaps_and_reports_what_went() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/");
    let profile = b.model.profile().unwrap().1;
    b.core.disk.zap_element(profile, "news.test", "div.ad").unwrap();
    let mut draft = b.new_space_draft();
    draft.separate = true;
    assert!(b.save_space(&draft));
    let own = crate::data::StoreKey::parse(&b.store_prop(b.model.active.unwrap())).unwrap();
    b.switch_space(0);
    let shared = crate::data::StoreKey::parse(&b.store_prop(key)).unwrap();
    assert_eq!(b.clear_site("news.test"), [shared, own], "every store of the profile is named");
    assert!(b.core.disk.zapped_elements(profile).unwrap().is_empty());
    b.site_cleared("news.test", 2);
    assert_eq!(b.notice, Some(Notice::Message("Cleared stored data for news.test.".into())));
    assert_eq!(asked(&b, "reload").len(), 1);
    b.site_cleared("news.test", 0);
    assert_eq!(b.notice, Some(Notice::Message("news.test had no stored data.".into())));
}

#[test]
fn the_library_searches_tabs_bookmarks_history_and_downloads() {
    let (_dir, mut b) = browser();
    let (private, profile) = b.model.profile().unwrap();
    let store = b.core.store(private);
    store.add_history(profile, "https://news.test/a", "Morning News", 1, false).unwrap();
    store.add_history(profile, "https://news.test/a", "Morning News", 2, false).unwrap();
    store.add_history(profile, "https://cook.test/", "Recipes", 3, false).unwrap();
    store.add_bookmark(profile, None, Some("https://news.test/b"), "Evening News", 4).unwrap();
    store.add_download(profile, "https://files.test/n", "/tmp/news-report.pdf", "finished", 5).unwrap();
    b.new_tab("https://news.test/live");
    let history = b.library_history();
    assert_eq!(history.len(), 2);

    let all = b.library_search("", &history);
    assert_eq!(all.tab_count, b.model.tabs.len());
    assert!(all.bookmarks.is_empty() && all.history.is_empty() && all.downloads.is_empty());

    let found = b.library_search("news", &history);
    assert_eq!(found.tabs.len(), 1);
    assert_eq!(found.bookmarks.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Evening News"]);
    assert_eq!(found.history.iter().map(|l| l.url.as_str()).collect::<Vec<_>>(), ["https://news.test/a"]);
    assert_eq!(found.downloads.len(), 1);
    assert!(b.library_search("zzzz", &history).is_empty());
}

#[test]
fn library_rows_reuse_an_open_tab_and_edit_downloads_and_snapshots() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    let two = b.new_tab("https://two.test/").unwrap();
    b.activate(first);
    let tabs = b.model.tabs.len();
    b.open_url("https://two.test/");
    assert_eq!((b.model.tabs.len(), b.model.active), (tabs, Some(two)));
    b.open_url("https://three.test/");
    assert_eq!(b.model.tabs.len(), tabs + 1);

    let (private, profile) = b.model.profile().unwrap();
    b.core.store(private).add_download(profile, "https://files.test/a", "/tmp/a.zip", "finished", 1).unwrap();
    b.core.store(private).add_download(profile, "https://files.test/b", "/tmp/b.zip", "finished", 2).unwrap();
    let gone = b.saved_downloads()[0].id;
    b.remove_download(gone);
    assert_eq!(b.saved_downloads().iter().map(|d| d.id).filter(|id| *id == gone).count(), 0);
    assert_eq!(b.saved_downloads().len(), 1);

    b.save_snapshot();
    let id = b.snapshots()[0].id;
    b.rename_snapshot(id, "  ");
    assert_ne!(b.snapshots()[0].name, "");
    b.rename_snapshot(id, " Trip ");
    assert_eq!(b.snapshots()[0].name, "Trip");
}

#[test]
fn summarise_in_a_peek_reads_its_page_only_on_the_click_and_only_while_it_is_offered() {
    use browser_core::ai_features::AiFeature;
    use browser_core::assistant::Pill;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://a.test/");
    b.on_event(key, "peek", &json!({ "url": "https://b.test/page", "link": true }));
    b.on_peek_event("committed", &json!({ "url": "https://b.test/page", "title": "B" }));
    b.on_peek_event("blocked", &json!({ "url": "", "reason": "popup_limit", "popup": true }));
    assert_eq!(b.notice.take(), Some(Notice::Message(engine::nav_policy::popup_blocked_notice(None))), "a peek's refused pop-up says so");
    b.on_peek_event("blocked", &json!({ "url": "http://192.168.1.2/", "reason": "local_network" }));
    assert_eq!(b.notice.take(), Some(Notice::Message(engine::nav_policy::LOCAL_NETWORK_BLOCKED.into())), "and so does a refused address");
    b.notice = Some(Notice::External { url: "mailto:a@b.test".into(), origin: None });
    b.on_peek_event("blocked", &json!({ "url": "", "reason": "popup_limit", "popup": true }));
    assert!(matches!(b.notice.take(), Some(Notice::External { .. })), "a waiting question stays");
    let offered = |b: &Browser| crate::snapshot::snapshot(b, true).link_peek.is_some_and(|p| p.summary);
    let profile = b.model.profile().unwrap().1;
    b.core.disk.set_profile_ai(profile, true).unwrap();
    assert!(!offered(&b), "off until its own switch is on");
    b.summarise_peek();
    assert!(b.peek_outbox.is_empty(), "nothing is read while it is off");
    assert!(AiFeature::Summary.set(&b.core.disk, profile, true));
    assert!(offered(&b));
    assert!(b.peek_outbox.is_empty() && b.peek_summary.is_none(), "opening the peek reads nothing");

    b.summarise_peek();
    let (name, args) = b.peek_outbox.pop().unwrap();
    let seq = args["seq"].as_u64().unwrap();
    assert_eq!(name, "readText");
    b.on_peek_event("pageText", &json!({ "seq": seq, "url": "https://b.test/other", "text": "left" }));
    assert!(b.peek_summary.is_none(), "text from a page the peek has left is dropped");
    b.summarise_peek();
    let seq = b.peek_outbox.pop().unwrap().1["seq"].as_u64().unwrap();
    b.on_peek_event("pageText", &json!({ "seq": seq + 1, "url": "https://b.test/page", "text": "stray" }));
    assert!(b.peek_summary.is_none(), "only the read Summarise asked for");
    b.on_peek_event("pageText", &json!({ "seq": seq, "url": "https://b.test/page", "text": "body" }));
    let (origin, pill) = b.peek_summary.take().expect("the page reaches the chat");
    assert_eq!(pill, Pill::Page { url: "https://b.test/page".into(), title: "B".into(), text: "body".into() });
    assert_eq!(origin.profile, profile);

    b.summarise_peek();
    let seq = b.peek_outbox.pop().unwrap().1["seq"].as_u64().unwrap();
    assert!(AiFeature::Summary.set(&b.core.disk, profile, false));
    b.on_peek_event("pageText", &json!({ "seq": seq, "url": "https://b.test/page", "text": "body" }));
    assert!(b.peek_summary.is_none() && !offered(&b), "a switch turned off while it read sends nothing");
    assert!(AiFeature::Summary.set(&b.core.disk, profile, true));

    b.on_peek_event("committed", &json!({ "url": "http://192.168.1.2/", "title": "Router" }));
    assert!(!offered(&b), "never a home-network page");
    b.close_link_peek();
    let url = url::Url::parse("https://b.test/").unwrap();
    b.open_mini_window(&url, false);
    assert!(b.mini_window() && b.peek_summary_origin().is_none(), "never in a mini window");
}

#[test]
fn a_shift_clicked_link_peeks_in_the_openers_profile_and_moves_into_a_tab() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://a.test/");
    b.on_event(key, "peek", &json!({ "url": "https://b.test/page", "link": true }));
    assert_eq!(b.model.tabs.len(), 1, "a peek is not a tab");
    let peek = crate::snapshot::snapshot(&b, true).link_peek.expect("the peek shows");
    assert_eq!((peek.view.key, peek.view.profile.clone(), peek.view.link), (key, b.store_prop(key), true));
    assert_eq!(peek.view.load.as_ref().map(|(u, _)| u.as_str()), Some("https://b.test/page"));
    let opener = format!("{}-{}", key.private, key.id);
    assert_eq!(peek.view.opener, opener, "the peek shares its opener's pop-up and prompt limits");
    assert_ne!(peek.tab, opener, "the peek is a view of its own");
    assert_eq!(crate::snapshot::tab_key(&peek.tab), Some(key), "its downloads belong to the opener");
    let tab = crate::snapshot::views(&b, true).into_iter().find(|v| v.key == key).expect("the opener's view");
    assert_eq!(
        (&peek.view.blocking, peek.view.filtered, peek.view.youtube, peek.view.inspectable, &peek.view.lists),
        (&tab.blocking, tab.filtered, tab.youtube, tab.inspectable, &tab.lists)
    );
    assert!(crate::snapshot::snapshot(&b, false).link_peek.is_none(), "hidden while a panel covers the page");
    b.on_peek_event("committed", &json!({ "url": "https://b.test/next", "title": "Next" }));
    assert_eq!(crate::snapshot::snapshot(&b, true).link_peek.map(|p| (p.host, p.title)), Some(("b.test".into(), "Next".into())));
    b.on_peek_event("prompt", &json!({ "id": 4, "kind": "text", "origin": "https://b.test" }));
    assert!(b.peek_outbox.is_empty(), "the peek asks its dialog in its own card");
    assert_eq!(crate::snapshot::snapshot(&b, true).link_peek.and_then(|p| p.prompt).map(|p| p.id), Some(4));
    b.on_peek_event("prompt", &json!({ "id": 5, "kind": "camera", "origin": "https://b.test" }));
    assert_eq!(b.peek_outbox, vec![("answer", json!({ "id": 5, "accept": false }))], "a permission or a second dialog is declined");
    b.peek_outbox.clear();
    b.answer_peek_prompt(true, "yes", false);
    assert_eq!(b.peek_outbox, vec![("answer", json!({ "id": 4, "accept": true, "text": "yes" }))]);
    assert!(b.link_peek.as_ref().is_some_and(|p| p.prompt.is_none()));
    let shown = crate::snapshot::snapshot(&b, true).link_peek.map(|p| p.tab);
    assert_eq!(crate::snapshot::peek_tab(&b), shown, "the page moves from the view the peek shows");
    let moved = b.link_peek_to_tab();
    assert!(b.link_peek.is_none());
    assert_eq!(b.model.tabs.len(), 2);
    let tab = b.model.active.unwrap();
    assert_eq!(moved, Some(tab), "into the new tab's view");
    assert_ne!(tab, key);
    assert_eq!(b.pages[&tab].load.as_ref().map(|(u, _)| u.as_str()), Some("https://b.test/next"));
    assert!(b.pages[&tab].link, "the page's link, not the user's address");
}

#[test]
fn the_recent_tab_switcher_steps_commits_and_closes_with_a_tab() {
    let (_dir, mut b) = browser();
    browser_core::switcher::Switcher::press(&mut b.switcher, &b.model, true, tarn_nsh_shared::switcher::PER_ROW);
    assert!(b.switcher.is_none(), "one tab has nowhere to go");
    b.new_tab("https://b.test/").unwrap();
    b.new_tab("https://c.test/").unwrap();
    let active = b.model.active;
    let order = b.model.recent_order();
    browser_core::switcher::Switcher::press(&mut b.switcher, &b.model, true, tarn_nsh_shared::switcher::PER_ROW);
    assert!(crate::snapshot::snapshot(&b, true).switcher.is_none(), "the strip waits out its delay");
    b.switcher.iter_mut().for_each(|s| s.shown = true);
    assert_eq!(crate::snapshot::snapshot(&b, true).switcher.map(|(cards, ix)| (cards.len(), ix)), Some((3, 1)));
    b.close_tab(order[2]);
    assert!(b.switcher.is_none(), "closing a tab closes the strip");
    assert_eq!(b.model.active, active);
    b.new_tab("https://c.test/").unwrap();
    b.activate(active.unwrap());
    let order = b.model.recent_order();
    browser_core::switcher::Switcher::press(&mut b.switcher, &b.model, true, tarn_nsh_shared::switcher::PER_ROW);
    browser_core::switcher::Switcher::press(&mut b.switcher, &b.model, true, tarn_nsh_shared::switcher::PER_ROW);
    b.commit_switcher();
    assert!(b.switcher.is_none());
    assert_eq!(b.model.active, Some(order[2]), "the second press stepped to the third most recent tab");
}

#[test]
fn a_peek_reloads_at_a_stricter_level_and_closes_with_its_tab() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.on_event(key, "peek", &json!({ "url": "https://b.test/" }));
    let seq = b.link_peek.as_ref().unwrap().load.1;
    b.on_peek_event("blocked", &json!({ "url": "https://b.test/", "reason": "rebuild" }));
    assert!(b.link_peek.as_ref().unwrap().load.1 > seq, "loaded again in a rebuilt view");
    b.on_peek_event("peek", &json!({ "url": "https://c.test/" }));
    assert_eq!(b.link_peek.as_ref().map(|p| p.load.0.as_str()), Some("https://c.test/"));
    let other = b.new_tab("https://d.test/").unwrap();
    assert!(b.link_peek.is_none(), "switching tabs closes the peek");
    b.activate(key);
    b.on_event(key, "peek", &json!({ "url": "https://b.test/" }));
    b.close_tab(key);
    assert!(b.link_peek.is_none());
    assert_eq!(b.model.active, Some(other));
}

#[test]
fn the_glass_design_is_off_until_turned_on_and_stays_on() {
    let (dir, mut b) = browser();
    assert!(!browser_core::theme_library::glass_on(&b.core.disk));
    b.toggle_glass_design();
    b.apply_theme();
    assert_eq!(b.core.disk.setting(browser_core::theme_library::DESIGN_SETTING).unwrap().as_deref(), Some("glass"), "the key the macOS client reads");
    assert_eq!(b.themes.window, browser_core::theme::Backing::Opaque, "no display, so nothing to see through");
    drop(b);
    let b = Browser::open(dir.path());
    assert!(browser_core::theme_library::glass_on(&b.core.disk));
}

#[test]
fn compact_toolbar_and_auto_hide_sidebar_are_off_until_turned_on() {
    let (_dir, mut b) = browser();
    assert!(!b.compact_toolbar() && !b.auto_hide_sidebar());
    b.toggle_off_setting(COMPACT_TOOLBAR);
    b.toggle_off_setting(AUTO_HIDE_SIDEBAR);
    assert!(b.compact_toolbar() && b.auto_hide_sidebar());
    assert!(crate::snapshot::snapshot(&b, true).compact);
    assert_eq!(b.core.disk.setting(COMPACT_TOOLBAR).unwrap().as_deref(), Some("on"), "the key the macOS client reads");
}

#[test]
fn links_from_other_apps_open_in_new_tabs_and_load_as_a_pages_link() {
    let (_dir, mut b) = browser();
    let before = b.model.tabs.len();
    let args = ["https://a.test/?utm_source=x", "javascript:alert(1)", "file:///etc/passwd", "--new-window", "http://localhost:3000/", "http://192.168.1.1/"];
    b.open_app_links(&args.map(str::to_owned));
    assert_eq!(b.model.tabs.len(), before + 3, "only web addresses open");
    let link = |b: &Browser, url: &str| b.pages.values().find(|p| p.load.as_ref().is_some_and(|(u, _)| u == url)).map(|p| p.link);
    assert_eq!(link(&b, "https://a.test/"), Some(true), "tracking parameters go and the load is a page's link");
    assert_eq!(link(&b, "http://localhost:3000/"), Some(false), "localhost opens as typed by default");
    assert_eq!(link(&b, "http://192.168.1.1/"), Some(true));
    b.toggle_setting(browser_core::incoming::LOCALHOST_FROM_APPS);
    b.set_pref(browser_core::prefs::MINI_WINDOW, false);
    b.open_app_links(&["http://localhost:4000/".to_owned()]);
    assert_eq!(link(&b, "http://localhost:4000/"), Some(true));
}

#[test]
fn a_single_link_from_another_app_opens_in_a_mini_window_that_moves_into_its_routed_space() {
    let (_dir, mut b) = browser();
    let home = b.model.space_ix;
    b.save_space(&SpaceDraft { profile: None, profile_name: "Work".into(), ..b.new_space_draft() });
    let work = b.model.space_ix;
    let (work_id, profile) = (b.model.spaces[work].space.id, b.model.spaces[work].space.profile_id);
    b.switch_space_by_user(home);
    b.core.profiles.borrow_mut().remove(&(false, profile));
    b.route_site("docs.test", Some(work_id));
    let links = |urls: &[&str]| urls.iter().map(|u| (*u).to_owned()).collect::<Vec<_>>();
    let before = b.model.tabs.len();
    assert!(b.open_app_links(&links(&["https://docs.test/a?utm_source=x"])), "Mini Window is the default");
    assert_eq!((b.model.space_ix, b.model.tabs.len()), (home, before), "no tab and no space switch");
    let shown = crate::snapshot::snapshot(&b, false);
    assert!(shown.link_peek.is_none(), "not the peek over the page");
    let mini = shown.mini_window.expect("the mini window shows, also while a panel covers the page");
    assert_eq!(mini.view.load.as_ref().map(|(u, _)| u.as_str()), Some("https://docs.test/a"), "tracking parameters go");
    assert!(mini.view.link, "S10 judges it as a page's link");
    assert_eq!(crate::snapshot::tab_key(&mini.tab), None, "it belongs to no tab");
    assert_eq!(crate::snapshot::mini_owner(&mini.tab), Some((false, profile)), "its downloads belong to its profile");
    assert!(!mini.view.profile.is_empty(), "the routed space's profile opens though no window showed it yet");

    assert!(!b.open_app_links(&links(&["https://b.test/"])), "a second link while one shows opens as a tab");
    assert_eq!(b.model.tabs.len(), before + 1);
    assert!(b.mini_window(), "switching tabs leaves the mini window");
    b.on_peek_event("prompt", &json!({ "id": 9, "kind": "confirm", "origin": "https://docs.test" }));
    assert_eq!(std::mem::take(&mut b.peek_outbox), vec![("answer", json!({ "id": 9, "accept": false }))], "a mini window declines its dialogs");

    b.on_peek_event("committed", &json!({ "url": "https://docs.test/b", "title": "B" }));
    let shown = crate::snapshot::snapshot(&b, true).mini_window.map(|p| p.tab);
    assert_eq!(crate::snapshot::peek_tab(&b), shown, "the page moves from the mini window's view");
    let moved = b.link_peek_to_tab();
    assert!(!b.mini_window());
    assert_eq!(b.model.space_ix, work, "Open in Tarn moves the page into the space it would open in");
    let tab = b.model.active.unwrap();
    assert_eq!(moved, Some(tab));
    assert_eq!(b.pages[&tab].load.as_ref().map(|(u, _)| u.as_str()), Some("https://docs.test/b"));
    assert!(b.pages[&tab].link);

    assert!(!b.open_app_links(&links(&["https://c.test/", "https://d.test/"])), "several links open as tabs");
    assert!(!b.mini_window());

    assert!(b.open_app_links(&links(&["http://localhost:3000/"])));
    assert!(!crate::snapshot::snapshot(&b, true).mini_window.unwrap().view.link, "localhost loads as typed, as its tab would");
    b.on_peek_event("blocked", &json!({ "url": "http://localhost:3000/", "reason": "rebuild" }));
    assert!(!crate::snapshot::snapshot(&b, true).mini_window.unwrap().view.link, "and again in a rebuilt view");
    b.close_link_peek();

    b.set_pref(browser_core::prefs::MINI_WINDOW, false);
    assert!(!b.open_app_links(&links(&["https://e.test/"])), "New Tab");
    assert!(!b.mini_window());

    b.set_pref(browser_core::prefs::MINI_WINDOW, true);
    b.switch_space_by_user(home);
    assert!(b.open_app_links(&links(&["https://docs.test/start"])));
    b.on_peek_event("committed", &json!({ "url": "https://docs.test/start", "title": "Start" }));
    b.on_peek_event("blocked", &json!({ "url": "https://docs.test/malware", "reason": "listed", "category": "malware" }));
    assert!(!b.mini_window(), "a warned site leaves the mini window");
    let tab = b.model.active.unwrap();
    assert_eq!((b.model.space_ix, b.pages[&tab].load.as_ref().map(|(u, _)| u.as_str())), (work, Some("https://docs.test/malware")), "for the tab that warns");

    b.switch_space_by_user(home);
    assert!(b.open_app_links(&links(&["https://docs.test/again"])));
    let asked = b.model.deletion(work).unwrap();
    assert_eq!((asked.space, asked.profile), (work_id, Some(profile)));
    b.delete_space_or_profile(&asked);
    assert!(!b.mini_window(), "a mini window whose space and profile are gone closes");
}

#[test]
fn only_a_web_page_has_a_qr_code() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "file:///home/me/a.html");
    assert!(b.qr_code().is_none());
    assert_eq!(b.toast().unwrap().text, "Only web pages have a QR code");
}

#[test]
fn open_tabs_are_offered_as_switch_to_tab_rows_across_the_profiles_spaces() {
    let (_dir, mut b) = browser();
    let docs = b.new_tab("https://docs.test/guide").unwrap();
    b.new_tab("https://news.test/").unwrap();
    let rows = b.tab_suggestions("docs");
    assert_eq!(rows.iter().map(|r| r.key).collect::<Vec<_>>(), [docs]);
    assert_eq!(rows[0].detail(), "Switch to Tab");
    assert!(b.tab_suggestions(" ").is_empty());
    assert!(b.tab_suggestions("news").is_empty(), "the current tab is not offered");
    let home = b.model.space_ix;
    b.save_space(&b.new_space_draft());
    let rows = b.tab_suggestions("docs.test/guide");
    assert_eq!(rows.iter().map(|r| (r.key, r.space.is_some())).collect::<Vec<_>>(), [(docs, true)]);
    assert!(rows[0].detail().starts_with("Switch to Tab · "));
    b.switch_to_tab(docs);
    assert_eq!((b.model.space_ix, b.model.active), (home, Some(docs)));
}

#[test]
fn page_commands_copy_the_title_or_a_markdown_link_and_close_or_sleep_tabs() {
    let (_dir, mut b) = browser();
    let key = b.new_tab("https://a.test/x").unwrap();
    b.on_event(key, "committed", &json!({ "url": "https://a.test/x", "title": "A [b]" }));
    assert_eq!(b.copy_page(true).as_deref(), Some(r"[A \[b\]](https://a.test/x)"));
    assert_eq!(b.copy_page(false).as_deref(), Some("A [b]"));
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("Title copied"));
    b.duplicate_tab(key);
    let copy = b.model.active.unwrap();
    assert_ne!(copy, key);
    assert!(b.pages[&copy].load.as_ref().is_some_and(|(u, _)| u == "https://a.test/x"));
    b.sleep_tabs(b.model.other_tabs(copy));
    b.settle_sleeps();
    assert!(b.model.lifecycle.live().all(|k| k == copy));
    b.close_all_tabs();
    assert_eq!(b.model.tabs.len(), 1, "a blank tab replaces them");
    assert_eq!(b.active_url(), None);
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("3 tabs closed"));
}

#[test]
fn a_screenshot_is_named_after_the_page_and_recorded_in_its_own_profile() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    b.on_event(key, "finished", &json!({ "url": "https://a.test/x", "title": "Q3 / Q4 report" }));
    b.take_screenshot();
    let requests = asked(&b, "screenshot");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["name"], "Q3 - Q4 report.png");
    assert_eq!(requests[0]["copy"], true);
    let seq = requests[0]["seq"].clone();
    let other = b.new_tab("https://b.test/").unwrap();
    b.on_event(other, "screenshot", &json!({ "seq": seq, "path": "/d/elsewhere.png" }));
    assert!(b.core.disk.downloads(profile).unwrap().is_empty(), "only the tab asked answers");
    b.on_event(key, "screenshot", &json!({ "seq": seq, "path": "/d/Q3 - Q4 report.png" }));
    let saved = b.core.disk.downloads(profile).unwrap();
    assert_eq!((saved.len(), saved[0].path.as_str(), saved[0].url.as_str()), (1, "/d/Q3 - Q4 report.png", "https://a.test/x"));
    let toast = b.toast().cloned().unwrap();
    assert_eq!((toast.text.as_str(), toast.action), ("Screenshot saved", Some(ToastAction::Reveal("/d/Q3 - Q4 report.png".into()))));
    b.on_event(key, "screenshot", &json!({ "seq": seq, "path": "/d/again.png" }));
    assert_eq!(b.core.disk.downloads(profile).unwrap().len(), 1, "one answer per request");

    b.activate(key);
    b.take_screenshot();
    let seq = asked(&b, "screenshot").last().unwrap()["seq"].clone();
    b.on_event(key, "screenshot", &json!({ "seq": seq, "message": "WebKit could not capture the page" }));
    assert_eq!(b.notice, Some(Notice::Message("Download failed: WebKit could not capture the page".into())));

    b.private_space();
    b.take_screenshot();
    assert_eq!(asked(&b, "screenshot").last().unwrap()["copy"], false, "a private capture never reaches the clipboard");
}

#[test]
fn captures_ask_the_page_for_an_area_and_an_element_through_the_picker() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    visit(&mut b, key, "https://cap.test/page");
    b.outbox.clear();
    b.capture_full_page();
    assert_eq!(asked(&b, "screenshot")[0]["fullPage"], true);
    b.screenshot(key, json!({ "x": 10., "y": 20., "width": 100., "height": 50. }));
    let area = asked(&b, "screenshot")[1].clone();
    assert_eq!((area["x"].as_f64(), area["width"].as_f64(), area["name"].as_str()), (Some(10.), Some(100.), Some("T.png")));

    b.outbox.clear();
    b.capture_element((800., 600.));
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some(browser_core::capture::ELEMENT_HINT));
    let pick = asked(&b, "pick")[0].clone();
    assert_eq!(pick["rect"], true);
    b.on_event(key, "picked", &json!({ "seq": pick["seq"], "url": "https://cap.test/page", "rect": "[-20, 500, 2000, 400]" }));
    let shot = asked(&b, "screenshot")[0].clone();
    assert_eq!([&shot["x"], &shot["y"], &shot["width"], &shot["height"]].map(|v| v.as_f64().unwrap()), [0., 500., 800., 100.], "cut to the visible page");
    b.on_event(key, "screenshot", &json!({ "seq": shot["seq"], "path": "/d/page.png" }));
    assert_eq!(b.core.disk.downloads(profile).unwrap().len(), 1);

    b.outbox.clear();
    b.capture_element((800., 600.));
    let seq = asked(&b, "pick")[0]["seq"].clone();
    b.on_event(key, "picked", &json!({ "seq": seq, "url": "https://cap.test/page", "rect": "" }));
    assert!(asked(&b, "screenshot").is_empty() && b.toast().is_none(), "a cancelled pick captures nothing");

    b.set_site_level(Some(ShieldLevel::Lockdown));
    b.outbox.clear();
    b.capture_element((800., 600.));
    assert!(asked(&b, "pick").is_empty(), "no picker on a Lockdown page");
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some(browser_core::capture::NO_PICKER));
}

#[test]
fn the_mini_player_shows_playing_media_of_a_tab_off_screen_and_sends_its_controls() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://music.test/");
    b.outbox.clear();
    b.on_event(key, "playing", &json!({ "playing": true }));
    let seq = asked(&b, "readMedia")[0]["seq"].clone();
    b.on_event(
        key,
        "mediaState",
        &json!({ "seq": seq, "url": "https://music.test/", "text": r#"{"playing":true,"title":"Song","duration":100,"position":3}"# }),
    );
    assert!(b.player.polls());
    assert_eq!(b.mini_player(), None, "the tab on screen has its own controls");
    let other = b.new_tab("https://b.test/").unwrap();
    b.activate(other);
    assert_eq!(b.mini_player(), Some((key, "Song".to_owned(), true)));

    b.outbox.clear();
    b.press_media(browser_core::media::Control::PlayPause);
    assert_eq!(b.outbox[0], (key, "media", json!({ "action": "pause" })));
    assert_eq!(b.mini_player().map(|m| m.2), Some(false));
    assert!(!b.player.polls() && asked(&b, "readMedia").len() == 1, "asked again after the press");
    b.poll_media();
    assert_eq!(asked(&b, "readMedia").len(), 1, "nothing polls while paused");

    b.outbox.clear();
    b.settle_media(Some(other));
    assert!(asked(&b, "readMedia").is_empty(), "a tab still shown is not asked");
    b.close_tab(key);
    b.settle_media(None);
    assert_eq!(b.player.tab(), None, "a closed tab leaves the mini-player");
}

#[test]
fn a_meet_call_off_screen_shows_its_chat_under_the_mini_player_and_sends_typed_lines() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://meet.google.com/abc-defg-hij");
    b.outbox.clear();
    b.on_event(key, "playing", &json!({ "playing": true }));
    let seq = asked(&b, "readMedia")[0]["seq"].clone();
    b.on_event(key, "mediaState", &json!({ "seq": seq, "url": "https://meet.google.com/abc-defg-hij", "text": r#"{"playing":true,"title":"Call"}"# }));
    let seq = asked(&b, "readMeet")[0]["seq"].clone();
    b.on_event(key, "meetChat", &json!({ "seq": seq, "url": "https://meet.google.com/abc-defg-hij", "text": r#"[["Ana","hi"]]"# }));
    assert_eq!(b.meet_chat(), None, "the tab on screen shows its own chat");
    let other = b.new_tab("https://b.test/").unwrap();
    b.activate(other);
    assert_eq!(b.meet_chat(), Some((key, vec![("Ana".to_owned(), "hi".to_owned())])));
    b.outbox.clear();
    b.send_meet(key, "  hello\u{202e} ");
    let sent = asked(&b, "sendMeet");
    assert_eq!(sent[0]["text"], "hello");
    b.on_event(key, "meetChat", &json!({ "seq": sent[0]["seq"], "url": "https://meet.google.com/abc-defg-hij", "text": r#"[["Ana","hi"],["","hello"]]"# }));
    assert_eq!(b.meet_chat().map(|c| c.1.len()), Some(2), "the send answers the chat with the line");
    b.outbox.clear();
    b.send_meet(key, " ");
    b.send_meet(other, "hi");
    assert!(b.outbox.is_empty(), "a blank line, or one for a tab without a Meet call, is not sent");

    let music = b.new_tab("https://music.test/").unwrap();
    b.outbox.clear();
    b.on_event(music, "playing", &json!({ "playing": true }));
    assert!(asked(&b, "readMeet").is_empty(), "only a Meet call is asked for its chat");
}

#[test]
fn measure_opens_over_a_still_of_the_page_only_with_the_developer_tools_on() {
    use tarn_nsh_shared::page_overlay::Purpose;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://site.test/");
    let offered = |b: &Browser| {
        let state = browser_core::palette::State { developer: b.devtools_on(), ..browser_core::palette::State::default() };
        browser_core::palette::rows("measure", state, |_| true, &[]).iter().any(|(name, _)| name == "Measure")
    };
    b.outbox.clear();
    assert!(!offered(&b) && b.page_still(Purpose::Measure, (800., 600.)).is_none());
    assert!(asked(&b, "snapshotRect").is_empty(), "nothing is asked of the page");

    b.set_developer(true);
    assert!(offered(&b));
    let overlay = b.page_still(Purpose::Measure, (800., 600.)).unwrap();
    assert_eq!((overlay.purpose, overlay.key, overlay.page), (Purpose::Measure, key, (800., 600.)));
    let still = asked(&b, "snapshotRect")[0].clone();
    assert_eq!((still["seq"].as_u64(), still["width"].as_f64(), still["height"].as_f64()), (Some(overlay.seq), Some(800.), Some(600.)));
}

#[test]
fn clip_to_easel_keeps_the_visible_page_in_the_profiles_latest_easel_but_never_a_burner_tab() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    visit(&mut b, key, "https://site.test/");
    b.outbox.clear();
    b.clip_to_easel((800., 600.));
    let still = asked(&b, "snapshotRect")[0].clone();
    assert_eq!((still["width"].as_f64(), still["height"].as_f64()), (Some(800.), Some(600.)));
    let seq = still["seq"].as_u64().unwrap();
    let png = format!(
        "data:image/png;base64,{}",
        engine::agent_scripts::base64(&engine::favicon::png_from_premultiplied(800, 600, vec![255; 800 * 600 * 4]).unwrap())
    );
    assert!(!b.clip_shown(key, &json!({ "seq": seq + 1, "png": png })), "another still is not the clip");
    assert!(b.clip_shown(key, &json!({ "seq": seq, "png": png })));
    let easel = b.core.disk.easels(profile).unwrap()[0].id;
    assert_eq!(b.core.disk.easel_items(profile, easel).unwrap().len(), 1);
    assert!(!b.clip_shown(key, &json!({ "seq": seq, "png": png })), "a clip is kept once");

    b.open_burner();
    let burner = b.model.active.unwrap();
    visit(&mut b, burner, "https://site.test/");
    b.outbox.clear();
    b.clip_to_easel((800., 600.));
    assert!(asked(&b, "snapshotRect").is_empty(), "a burner tab is never clipped");
}

#[test]
fn snippets_expand_in_shell_fields_and_insert_only_on_request() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    visit(&mut b, key, "https://form.test/");
    assert_eq!(b.expand_snippet("see ;sig"), None);
    b.core.disk.save_snippet(profile, "sig", "Best,\nAda").unwrap();
    assert_eq!(b.expand_snippet("see ;sig"), None, "cached until the pane says it changed");
    b.snippets_changed();
    assert_eq!(b.expand_snippet("see ;sig").as_deref(), Some("see Best, Ada"));

    b.outbox.clear();
    assert_eq!(b.snippet_target(), Some(key));
    b.insert_snippet("Best,\nAda");
    let request = asked(&b, "insertText")[0].clone();
    assert_eq!(request["text"], "Best,\nAda");
    b.on_event(key, "textInserted", &json!({ "seq": request["seq"], "inserted": true }));
    assert!(b.toast().is_none());
    b.insert_snippet("x");
    assert_eq!(asked(&b, "insertText").len(), 1, "one pick per opened list");
    b.snippet_target();
    b.insert_snippet("x");
    let seq = asked(&b, "insertText").last().unwrap()["seq"].clone();
    b.on_event(key, "textInserted", &json!({ "seq": seq, "inserted": false }));
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some(browser_core::snippets::NO_FIELD));

    b.snippet_target();
    visit(&mut b, key, "https://elsewhere.test/");
    b.insert_snippet("secret");
    assert_eq!(asked(&b, "insertText").len(), 2, "nothing is typed into a page the list was not opened on");
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some(browser_core::snippets::PAGE_CHANGED));

    b.insert_answer("An answer");
    assert_eq!(asked(&b, "insertText").last().unwrap()["text"], "An answer", "the assistant's answer goes the same way");

    b.set_site_level(Some(ShieldLevel::Lockdown));
    assert_eq!(b.snippet_target(), None);
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some(browser_core::snippets::NO_INSERT));
    b.insert_answer("An answer");
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some(browser_core::snippets::NO_ANSWER_INSERT));
    assert_eq!(asked(&b, "insertText").len(), 3, "nothing is typed into a Lockdown page");
    b.private_space();
    assert!(b.snippets().is_empty(), "a private space has no snippets on disk");
}

#[test]
fn a_burner_screenshot_is_saved_but_not_recorded() {
    let (_dir, mut b) = browser();
    b.open_burner();
    let key = b.model.active.unwrap();
    let profile = b.model.profile().unwrap().1;
    b.take_screenshot();
    let seq = asked(&b, "screenshot")[0]["seq"].clone();
    b.on_event(key, "screenshot", &json!({ "seq": seq, "path": "/d/Page.png" }));
    assert!(b.core.store(true).downloads(profile).unwrap().is_empty());
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("Screenshot saved"));
}

#[test]
fn a_full_screen_page_hides_the_shell_until_the_shell_needs_it() {
    use nsh_core::desktop::WindowMode;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://video.test/");
    b.window_changed(WindowMode::Maximized);
    b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
    assert!(b.page_fullscreen.is_on());
    assert_eq!(b.window_request.take(), Some(WindowMode::FullScreen));
    b.window_changed(WindowMode::FullScreen);
    assert!(crate::snapshot::snapshot(&b, true).fullscreen);
    b.keep_page_fullscreen(false, false, false);
    assert!(b.page_fullscreen.is_on());
    b.on_event(key, "fullscreen", &json!({ "on": false }));
    assert!(!b.page_fullscreen.is_on());
    assert_eq!(b.window_request.take(), Some(WindowMode::Maximized), "the window goes back to how it was");

    b.window_changed(WindowMode::Maximized);
    for shell in [(true, false, false), (false, true, false), (false, false, true)] {
        b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
        b.window_request = None;
        b.keep_page_fullscreen(shell.0, shell.1, shell.2);
        assert!(!b.page_fullscreen.is_on(), "{shell:?}");
        assert_eq!(b.window_request.take(), Some(WindowMode::Maximized));
    }
    b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
    b.notice = Some(Notice::Message("m".into()));
    b.keep_page_fullscreen(false, false, false);
    assert!(!b.page_fullscreen.is_on(), "a notice brings the shell back");
    b.notice = None;

    b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
    b.new_tab("https://b.test/").unwrap();
    assert!(!b.page_fullscreen.is_on(), "another tab brings the shell back");
    b.window_request = None;
    b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
    assert!(!b.page_fullscreen.is_on(), "only the active tab fills the window");
    assert_eq!(b.window_request.take(), Some(WindowMode::Maximized), "WebKit's full-screen window is undone");

    b.activate(key);
    b.on_event(key, "prompt", &json!({ "id": 1, "kind": "camera", "origin": "https://video.test" }));
    b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
    assert!(!b.page_fullscreen.is_on(), "a pending prompt keeps the shell");
    assert_eq!(b.window_request.take(), Some(WindowMode::Maximized));
}

#[test]
fn full_screen_keys_and_pages_keep_a_window_that_was_already_full_screen() {
    use nsh_core::desktop::WindowMode;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.toggle_full_screen();
    assert_eq!(b.window_request.take(), Some(WindowMode::FullScreen));
    b.window_changed(WindowMode::FullScreen);
    b.on_event(key, "fullscreen", &json!({ "on": true, "windowFullScreen": true }));
    assert!(b.page_fullscreen.is_on());
    b.window_request = None;
    b.toggle_full_screen();
    assert!(!b.page_fullscreen.is_on(), "the key first gives the shell back");
    assert_eq!(b.window_request.take(), Some(WindowMode::FullScreen), "the window stays in full screen");
    b.on_event(key, "fullscreen", &json!({ "on": false }));
    assert_eq!(b.window_request.take(), None);
    b.toggle_full_screen();
    assert_eq!(b.window_request.take(), Some(WindowMode::Normal));
}

#[test]
fn a_full_screen_page_alone_fills_a_split() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    visit(&mut b, first, "https://a.test/");
    b.new_tab("https://b.test/").unwrap();
    b.activate(first);
    b.open_split();
    let active = b.model.active.unwrap();
    b.on_event(active, "fullscreen", &json!({ "on": true, "windowFullScreen": false }));
    let snap = crate::snapshot::snapshot(&b, true);
    assert!(snap.split.is_none());
    assert_eq!(snap.views.iter().filter(|v| v.active).map(|v| (v.key, v.pane)).collect::<Vec<_>>(), [(active, None)]);
}

#[test]
fn a_reset_or_deleted_profile_leaves_none_of_its_snippets_cached() {
    let (_dir, mut b) = browser();
    let first = b.current_profile().unwrap();
    b.core.disk.save_snippet(first, "sig", "Ada").unwrap();
    b.snippets_changed();
    assert_eq!(b.snippets().len(), 1);
    b.delete_profile_data();
    assert!(b.snippets().is_empty(), "Delete everything takes them");
    let new = browser_core::profiles::NewProfile {
        name: "Work",
        color: "red",
        level: ShieldLevel::Standard,
        engine: browser_core::command::ENGINES[0].name,
        share: None,
        space: ["Desk", "green", "code"],
    };
    b.create_profile(&new).unwrap();
    let work = b.current_profile().unwrap();
    b.core.disk.save_snippet(work, "sig", "Work").unwrap();
    assert_eq!(b.snippets().len(), 1);
    assert!(b.delete_profile(work));
    assert!(b.core.snippets(Some((false, work))).is_empty(), "a later profile with the same id starts with none");
}

#[test]
fn profiles_are_created_edited_switched_and_deleted_with_their_store_retired() {
    let (_dir, mut b) = browser();
    let first = b.current_profile().unwrap();
    assert!(!b.delete_profile(first), "the last profile stays");
    let new = browser_core::profiles::NewProfile {
        name: " Work ",
        color: "red",
        level: ShieldLevel::Strict,
        engine: browser_core::command::ENGINES[1].name,
        share: None,
        space: ["Desk", "green", "code"],
    };
    b.create_profile(&new).unwrap();
    let work = b.current_profile().unwrap();
    assert_ne!(work, first);
    let space = b.model.current_space().unwrap().space.clone();
    assert_eq!((space.name.as_str(), space.color.as_str(), space.icon.as_str()), ("Desk", "green", "code"));
    assert_eq!(b.core.disk.profile(work).unwrap().name, "Work");
    assert!(b.create_profile(&new).is_err(), "names are unique");
    assert_eq!(b.create_profile(&browser_core::profiles::NewProfile { name: " ", ..new }), Err("Name the profile.".to_owned()));
    std::fs::create_dir_all(b.extensions_root.join(work.to_string()).join("install")).unwrap();
    assert!(!b.edit_profile(work, "personal", "blue"), "taken by the first profile");
    assert!(b.edit_profile(work, "Office", "blue"));
    assert_eq!((b.core.disk.profile(work).unwrap().name.as_str(), b.core.disk.profile(work).unwrap().color.as_str()), ("Office", "blue"));
    let key = b.new_tab("https://work.test/").unwrap();
    let store = b.store_keys().remove(0);
    b.switch_profile(first);
    assert_eq!(b.current_profile(), Some(first));
    b.switch_profile(work);
    assert!(b.delete_profile(work));
    assert!(b.core.disk.profile(work).is_err());
    assert!(!b.extensions_root.join(work.to_string()).exists(), "its extension files go too");
    assert!(!b.pages.contains_key(&key));
    assert_eq!(b.current_profile(), Some(first));
    assert!(b.released.contains(&store));
    let crate::data::StoreKey::Persistent(uuid) = store else { panic!("a saved profile's store") };
    assert_eq!(b.retired, std::slice::from_ref(&uuid));
    assert_eq!(browser_core::profiles::retired_stores(&b.core.disk), [uuid]);
}

#[test]
fn spaces_are_edited_deleted_and_switched_by_number() {
    let (_dir, mut b) = browser();
    let home = b.model.space_ix;
    let home_key = (false, b.model.spaces[home].space.id);
    let before = b.model.spaces.len();
    assert!(!b.model.can_delete_space(home), "the last space of the last profile stays");
    b.delete_space(home_key);
    assert_eq!(b.model.spaces.len(), before);
    let mut draft = b.new_space_draft();
    (draft.name, draft.color, draft.icon) = ("Work".into(), "red".into(), "briefcase".into());
    assert!(b.save_space(&draft));
    let work = b.model.space_ix;
    assert_ne!(work, home);
    let mut edit = SpaceDraft::edit(&b.model.spaces[home]);
    edit.name = " work".into();
    assert!(!b.save_space(&edit), "taken in this profile");
    assert!(!b.save_space(&SpaceDraft { editing: Some(999), name: "Gone".into(), ..edit.clone() }), "a space deleted meanwhile");
    (edit.name, edit.color, edit.icon) = ("Home".into(), "blue".into(), "star".into());
    assert!(b.save_space(&edit));
    let edited = &b.model.spaces[home].space;
    assert_eq!((edited.color.as_str(), edited.icon.as_str()), ("blue", "star"));
    assert_eq!(b.model.space_ix, work, "editing does not switch");
    b.space_number(home + 1);
    assert_eq!(b.model.space_ix, home);
    b.space_number(9);
    assert_eq!(b.model.space_ix, home, "no ninth space");
    let key = b.new_tab("https://gone.test/").unwrap();
    b.space_number(work + 1);
    let shown = b.model.active;
    b.delete_space(home_key);
    assert_eq!(b.model.spaces.len(), before);
    assert!(b.core.disk.tab(key.id).is_err() && !b.pages.contains_key(&key));
    assert_eq!(b.model.current_space().unwrap().space.name, "Work");
    assert_eq!(b.model.active, shown, "deleting another space keeps the tab shown");
}

#[test]
fn a_space_hides_and_its_profile_goes_with_its_last_space() {
    let (_dir, mut b) = browser();
    let first = b.current_profile().unwrap();
    let new = browser_core::profiles::NewProfile {
        name: "Work",
        color: "red",
        level: ShieldLevel::Strict,
        engine: browser_core::command::ENGINES[1].name,
        share: None,
        space: ["Desk", "green", "code"],
    };
    b.create_profile(&new).unwrap();
    let work = b.current_profile().unwrap();
    let desk = b.model.current_space().map(|s| (s.private, s.space.id)).unwrap();
    b.set_space_hidden(desk, true);
    assert_eq!(b.current_profile(), Some(first), "hiding the space in use leaves it");
    assert!(b.model.spaces.iter().any(|s| (s.private, s.space.id) == desk && s.space.hidden));
    b.set_space_hidden(desk, false);
    let asked = b.model.deletion(b.model.spaces.iter().position(|s| (s.private, s.space.id) == desk).unwrap()).unwrap();
    assert_eq!(asked.profile, Some(work));
    b.delete_space_or_profile(&Deletion { profile: None, ..asked.clone() });
    assert!(b.core.disk.profile(work).is_ok(), "told only the space: the profile stays");
    b.delete_space_or_profile(&asked);
    assert!(b.core.disk.profile(work).is_err(), "the profile's last space takes the profile");
    let home = b.model.current_space().map(|s| (s.private, s.space.id)).unwrap();
    b.delete_space_or_profile(&Deletion { private: home.0, space: home.1, profile: None, store: None });
    assert!(b.core.disk.profile(first).is_ok(), "the last space of the last profile stays");
}

#[test]
fn local_pages_get_the_inspector_only_with_their_switch() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "http://localhost:3000/");
    assert!(!b.inspector_on() && crate::snapshot::views(&b, true).iter().all(|v| !v.inspectable));
    b.set_pref(browser_core::devtools::LOCAL_PAGES, true);
    assert!(b.inspector_on() && !b.devtools_on() && crate::snapshot::views(&b, true).iter().all(|v| v.inspectable));
    visit(&mut b, key, "http://localhost.evil.test/");
    assert!(!b.inspector_on() && crate::snapshot::views(&b, true).iter().all(|v| !v.inspectable));
}

#[test]
fn developer_tools_follow_the_switch_and_the_developer_profile() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://api.test/data.json");
    assert!(!b.devtools_on() && asked(&b, "readJson").is_empty());
    assert!(crate::snapshot::views(&b, true).iter().all(|v| !v.inspectable));
    b.set_developer(true);
    assert!(b.devtools_on() && crate::snapshot::views(&b, true).iter().all(|v| v.inspectable));
    visit(&mut b, key, "https://api.test/data.json");
    assert!(asked(&b, "clearCache").is_empty(), "only the Developer profile clears its cache");
    let seq = asked(&b, "readJson").first().and_then(|a| a["seq"].as_u64()).expect("a JSON read after the load");
    assert!(!b.json_request(key, &json!({ "seq": seq, "url": "https://evil.test/" })), "an answer for another page");
    visit(&mut b, key, "https://api.test/data.json");
    let seq = asked(&b, "readJson").last().and_then(|a| a["seq"].as_u64()).unwrap();
    assert!(b.json_request(key, &json!({ "seq": seq, "url": "https://api.test/data.json" })));
    assert!(!b.json_request(key, &json!({ "seq": seq, "url": "https://api.test/data.json" })), "an answer counts once");
    b.show_json(key, "https://api.test/old.json", devkit::json_view::Tree::parse("[]").unwrap());
    assert!(b.active_json().is_none(), "a tree for a page no longer shown");
    b.show_json(key, "https://api.test/data.json", devkit::json_view::Tree::parse(r#"{"a":1}"#).unwrap());
    assert!(b.active_json().is_some_and(|t| t.rows.len() == 2));
    b.set_json_raw(true);
    assert!(b.active_json().is_some_and(|t| t.raw));
    b.on_event(key, "committed", &json!({ "url": "https://api.test/other", "title": "T" }));
    assert!(b.active_json().is_none());
    b.outbox.clear();
    b.reload();
    assert_eq!(b.outbox.last().map(|(_, n, _)| *n), Some("reload"));
    visit(&mut b, key, "https://locked.test/data.json");
    b.set_site_level(Some(ShieldLevel::Lockdown));
    b.outbox.clear();
    visit(&mut b, key, "https://locked.test/data.json");
    assert!(asked(&b, "readJson").is_empty(), "no script of Tarn's runs on a Lockdown page");
    b.set_developer(false);
    b.create_dev_profile();
    assert!(b.current_is_dev() && b.devtools_on() && b.dev_profile().is_some());
    let dev = b.model.active.unwrap();
    b.outbox.clear();
    visit(&mut b, dev, "https://a.test/");
    assert!(!asked(&b, "clearCache").is_empty() && !asked(&b, "readJson").is_empty());
    b.reload();
    assert_eq!(b.outbox.last().map(|(_, n, _)| *n), Some("reloadFromOrigin"));
    let spaces = b.model.spaces.len();
    b.create_dev_profile();
    assert_eq!(b.model.spaces.len(), spaces, "a second Create opens the same profile");
}

#[test]
fn responsive_sizes_zoom_the_page_and_give_its_zoom_back() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.cycle_responsive();
    assert!(b.responsive_preset().is_none(), "only while the developer tools are on");
    b.set_developer(true);
    assert_eq!(b.responsive_preset().map(|p| p.name), Some("iPhone SE"));
    b.outbox.clear();
    b.fit_responsive(1000., 333.5);
    assert_eq!(asked(&b, "zoom"), [json!({ "factor": 0.5 })]);
    b.fit_responsive(1000., 333.5);
    assert_eq!(asked(&b, "zoom").len(), 1);
    b.zoom(1);
    assert_eq!(asked(&b, "zoom").len(), 1, "the zoom keys wait while a size is shown");
    let profile = b.model.profile().unwrap().1;
    b.core.disk.set_site_zoom(profile, "z.test", Some(1.25)).unwrap();
    b.on_event(key, "committed", &json!({ "url": "https://z.test/", "title": "Z" }));
    assert_eq!(asked(&b, "zoom").len(), 1, "a saved site zoom waits too");
    b.set_developer(false);
    assert_eq!(
        b.outbox.last().map(|(k, n, a)| (*k, *n, a.clone())),
        Some((key, "zoom", json!({ "factor": 1.25 }))),
        "the switch going off gives the zoom back"
    );
    b.set_developer(true);
    b.cycle_responsive();
    b.fit_responsive(1000., 333.5);
    (0..devkit::responsive::PRESETS.len()).for_each(|_| b.cycle_responsive());
    assert!(b.responsive_preset().is_none());
    assert_eq!(b.outbox.last().map(|(k, n, a)| (*k, *n, a.clone())), Some((key, "zoom", json!({ "factor": 1.25 }))));
}

#[test]
fn browser_data_imports_into_the_current_profile_and_never_into_a_private_space() {
    use browser_core::import::{self as imports, Kinds, Outcome};
    let (_dir, mut b) = browser();
    let profile = b.model.profile().unwrap().1;
    let source_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        source_dir.path().join("Bookmarks"),
        r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bookmarks Bar","children":[{"type":"url","name":"A","url":"https://a.test/"},{"type":"url","name":"J","url":"javascript:x"}]}}}"#,
    )
    .unwrap();
    let source = imports::Source { browser: imports::Browser::Chromium, label: "Default".into(), dir: source_dir.path().into() };
    let confirm = imports::confirm(&source, "Personal", "this computer");
    assert!(confirm.cookies && confirm.detail.contains("keyring"), "{}", confirm.detail);
    assert_eq!(b.core.import_target(false, profile), Ok(()));
    let read = imports::read(&source, Kinds { cookies: false, history: true, bookmarks: true, sidebar: true });
    let report = Rc::new(std::cell::RefCell::new(None));
    let slot = report.clone();
    b.core.import(profile, source.browser, read, move |r| *slot.borrow_mut() = Some(r)).unwrap();
    let report = report.take().unwrap();
    assert_eq!(report.bookmarks, Some(Ok(Outcome { imported: 1, skipped: 1, failed: 0 })));
    assert_eq!(report.history, Some(Err(imports::Error::NotFound)));
    assert_eq!(imports::summary("Chromium", Some(&report)), "History: none found in this profile.\nBookmarks: 1 imported, 1 skipped.");
    let marks = b.core.disk.bookmarks(profile).unwrap();
    assert!(marks.iter().any(|m| m.parent_id.is_none() && m.title == "Imported from Chromium"));
    assert!(marks.iter().any(|m| m.url.as_deref() == Some("https://a.test/")));
    b.private_space();
    let space = b.model.current_space().unwrap();
    assert!(space.private);
    assert!(b.core.import_target(true, space.space.profile_id).is_err(), "a private space keeps nothing, so it takes no import");
}

#[test]
fn arc_spaces_import_with_their_pinned_tabs_and_folders() {
    use browser_core::import::{self as imports, Kinds};
    let (_dir, mut b) = browser();
    let profile = b.model.profile().unwrap().1;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("Arc/User Data/Default");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        home.path().join("Arc/StorableSidebar.json"),
        r#"{"sidebar":{"containers":[{"spaces":[{"title":"Research","newContainerIDs":[{"pinned":{}},"p"]}],"items":[
            {"id":"p","childrenIds":["f"]},
            {"id":"f","title":"Papers","childrenIds":["t"],"data":{"list":{}}},
            {"id":"t","title":"A","data":{"tab":{"savedURL":"https://a.test/"}}}]}]}}"#,
    )
    .unwrap();
    let source = imports::Source { browser: imports::Browser::Arc, label: "Default".into(), dir };
    let read = imports::read(&source, Kinds { cookies: false, history: false, bookmarks: false, sidebar: true });
    let report = Rc::new(std::cell::RefCell::new(None));
    let slot = report.clone();
    b.core.import(profile, source.browser, read, move |r| *slot.borrow_mut() = Some(r)).unwrap();
    assert_eq!(imports::summary("Arc", report.take().as_ref()), "Tabs, Favorites and routes: 1 imported.");
    b.sync_shared();
    let space = b.model.spaces.iter().find(|s| !s.private && s.space.name == "Research").expect("the imported space is shown");
    let folder = b.core.disk.folders(space.space.id).unwrap().into_iter().find(|f| f.name == "Papers").unwrap();
    let tabs = b.core.disk.tabs(space.space.id).unwrap();
    assert!(tabs.iter().any(|t| t.url == "https://a.test/" && t.folder_id == Some(folder.id) && t.kind == store::TabKind::Pinned));
}

#[test]
fn filter_list_updates_default_on_switch_off_and_show_the_installed_lists() {
    let (_dir, mut b) = browser();
    let (switch, summary) = b.filter_updates();
    assert_eq!(switch, Some(true));
    assert_eq!(summary, "No lists installed yet.");
    b.toggle_setting(shield::update::SETTING);
    assert_eq!(b.filter_updates().0, Some(false));
    assert_eq!(b.core.disk.setting(shield::update::SETTING).unwrap().as_deref(), Some("off"));
    let lists =
        vec![shield::bundle::VerifiedList { name: "ads.txt".into(), category: "ads".into(), kind: shield::bundle::Kind::Filters, count: 3, data: Vec::new() }];
    let mut status = shield::update::Status::default();
    status.installed(&shield::bundle::VerifiedBundle { version: shield::update::now(), created: "2026-11-17T08:00:00Z".into(), lists });
    status.checked(Err("offline".into()));
    crate::filter_updates::set_status(status);
    assert_eq!(b.filter_updates().1, "Lists from 2026-11-17 installed. Last update failed: offline.");
    assert_eq!(crate::filter_updates::status().counts.get("ads"), Some(&3));
    b.toggle_setting(shield::update::SETTING);
    assert_eq!(b.filter_updates().0, Some(true));
}

#[test]
fn a_hovered_link_shows_until_the_pointer_leaves_or_the_page_changes() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://a.test/");
    b.on_event(key, "hover", &json!({ "url": "javascript:void(0)" }));
    assert_eq!(crate::snapshot::snapshot(&b, true).link, Some((key, "javascript:void(0)".to_owned())));
    b.on_event(key, "hover", &json!({ "url": null }));
    assert_eq!(crate::snapshot::snapshot(&b, true).link, None);
    b.on_event(key, "hover", &json!({ "url": "https://a.test/next" }));
    b.on_event(key, "committed", &json!({ "url": "https://a.test/next", "title": "T" }));
    assert_eq!(crate::snapshot::snapshot(&b, true).link, None);
    b.on_event(key, "hover", &json!({ "url": "https://a.test/again" }));
    b.on_event(key, "crashed", &json!({}));
    assert_eq!(crate::snapshot::snapshot(&b, true).link, None);
    b.on_event(key, "hover", &json!({ "url": "https://a.test/blocked" }));
    b.on_event(key, "blocked", &json!({ "url": "https://evil.test/x", "reason": "listed", "category": "malware" }));
    assert!(blocked_page(&b).is_some());
    assert_eq!(crate::snapshot::snapshot(&b, true).link, None, "a blocked page covers the view");
}

#[test]
fn the_shown_page_is_pinged_and_offers_wait_and_reload_once_it_stops_answering() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://slow.test/");
    b.outbox.clear();
    let silent = std::time::Instant::now() - engine::lifecycle::HANG_AFTER;
    let hung = |b: &Browser| crate::snapshot::snapshot(b, true).hung;
    b.ping_page(silent, true, engine::lifecycle::PING_WHILE_USED);
    assert!(asked(&b, "ping").is_empty(), "an idle computer pings no page");
    b.ping_page(silent, true, std::time::Duration::ZERO);
    b.ping_page(std::time::Instant::now(), true, std::time::Duration::ZERO);
    assert_eq!(asked(&b, "ping").len(), 1, "one ping at a time");
    assert!(asked(&b, "readSelection").is_empty(), "the ping reads nothing of the page");
    assert!(hung(&b));
    b.wait_for_page();
    assert!(!hung(&b), "Wait hides the card");
    b.on_event(key, "pong", &json!({ "seq": 0 }));
    b.ping_page(silent, true, std::time::Duration::ZERO);
    assert_eq!(asked(&b, "ping").len(), 2, "an answer lets the next ping go");
    assert!(hung(&b));
    b.on_event(key, "pong", &json!({ "seq": 0 }));
    assert!(!hung(&b), "the answer hides the card");
    b.ping_page(silent, true, std::time::Duration::ZERO);
    b.ping_page(silent, false, std::time::Duration::ZERO);
    assert!(!hung(&b), "an inactive app forgets the unanswered ping");
    b.ping_page(silent, true, std::time::Duration::ZERO);
    b.reload_hung();
    assert_eq!(b.outbox.last().map(|(k, n, _)| (*k, *n)), Some((key, "reloadFresh")));
    assert!(!hung(&b));
}

#[test]
fn a_page_waiting_on_its_own_dialog_is_not_hung() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://slow.test/");
    b.outbox.clear();
    let silent = std::time::Instant::now() - engine::lifecycle::HANG_AFTER;
    b.ping_page(silent, true, std::time::Duration::ZERO);
    b.on_event(key, "prompt", &json!({ "id": 1, "kind": "confirm", "origin": "https://slow.test", "message": "Sure?" }));
    b.ping_page(silent, true, std::time::Duration::ZERO);
    assert_eq!(asked(&b, "ping").len(), 1, "no ping while the page's dialog waits");
    assert!(!crate::snapshot::snapshot(&b, true).hung, "a dialog the user has not answered yet is no hang");
    b.answer(1, true, false, "", "", "");
    b.ping_page(silent, true, std::time::Duration::ZERO);
    assert_eq!(asked(&b, "ping").len(), 2, "pings start again once it is answered");
}

#[test]
fn a_permission_prompt_does_not_hide_a_hung_page() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://slow.test/");
    b.outbox.clear();
    let silent = std::time::Instant::now() - engine::lifecycle::HANG_AFTER;
    b.ping_page(silent, true, std::time::Duration::ZERO);
    b.on_event(key, "prompt", &json!({ "id": 1, "kind": "camera", "origin": "https://slow.test" }));
    assert_eq!(b.pages[&key].prompts.len(), 1, "the prompt waits for an answer");
    b.ping_page(silent, true, std::time::Duration::ZERO);
    assert!(crate::snapshot::snapshot(&b, true).hung, "a permission prompt leaves the page's script running");
}

#[test]
fn the_empty_command_bar_lists_sections_and_a_private_space_no_recent_or_frequent_rows() {
    use browser_core::command::Section;
    use browser_core::palette::State;
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    visit(&mut b, first, "https://a.test/");
    let second = b.new_tab("https://b.test/").unwrap();
    visit(&mut b, second, "https://b.test/");
    let history = [store::HistoryEntry { url: "https://c.test/".into(), title: "C".into(), visited_at: 0, visits: 3, typed: 0 }];
    let heads = |b: &Browser, state: &State| b.palette_sections(state, |_| true, &history).into_iter().map(|(s, _)| s).collect::<Vec<_>>();
    let shown = heads(&b, &State::default());
    assert!(shown.contains(&Section::SwitchTo) && shown.contains(&Section::Frequent) && shown.contains(&Section::QuickActions), "{shown:?}");
    b.private_space();
    assert!(b.model.private());
    let shown = heads(&b, &State { private: true, ..State::default() });
    assert!(!shown.contains(&Section::SwitchTo) && !shown.contains(&Section::Frequent), "{shown:?}");
}

#[test]
fn an_address_tarn_does_not_open_is_refused_without_a_notice_or_a_load() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://kept.test/");
    assert!(b.rejects("javascript:alert(1)") && !b.rejects("example.com") && !b.rejects("rust language"));
    let (count, load) = (b.model.tabs.len(), b.pages[&key].load.clone());
    b.navigate_in("javascript:alert(1)", true);
    assert_eq!((b.model.tabs.len(), b.pages[&key].load.clone()), (count, load));
    assert!(b.notice.is_none(), "the field shakes instead");
}

#[test]
fn a_certificate_error_shows_the_certificate_and_go_back_keeps_the_page() {
    use browser_core::cert_error::Step;
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://news.test/");
    let url = "https://192.168.1.2:8006/";
    b.on_event(key, "certificate_error", &json!({ "url": url, "problem": "untrusted", "chain": ["AQID", "not base64 !"] }));
    let cert = crate::snapshot::snapshot(&b, true).cert.expect("the error page covers the tab");
    assert_eq!((cert.error.url.as_str(), cert.error.chain[0].as_slice(), cert.step), (url, &[1u8, 2, 3][..], Step::Summary));
    assert!(!b.pages[&key].loading);
    b.set_cert_step(Step::Details);
    assert_eq!(b.pages[&key].cert.as_ref().unwrap().step, Step::Details, "Details lists the certificate");
    b.set_cert_step(Step::Confirm);
    assert_eq!(b.pages[&key].cert.as_ref().unwrap().step, Step::Details, "Linux offers no way through");
    b.leave_blocked();
    assert!(b.pages[&key].cert.is_none());
    assert_eq!(b.pages[&key].url, "https://news.test/", "Go Back keeps the page the tab had");
    b.on_event(key, "certificate_error", &json!({ "url": url, "problem": "revoked", "chain": [] }));
    b.navigate_in("https://other.test/", false);
    assert!(b.pages[&key].cert.is_none(), "a new load leaves the error page");
}

#[test]
fn onboarding_applies_choices_and_finishes() {
    use browser_core::onboarding::{self as setup, Client, Flow, Scene, Source, Step, Target};
    let (_dir, mut b) = browser();
    assert!(setup::needed(&b.core.disk), "a fresh install shows setup");
    let space = b.model.current_space().map(|s| (s.space.profile_id, s.space.id)).unwrap();
    fn target(b: &Browser, (profile, space): (store::Id, store::Id)) -> Target<'_, crate::shortcuts::Linux> {
        Target { store: &b.core.disk, keys: &crate::shortcuts::Linux, profile, space, now: 1 }
    }
    let mut flow = Flow::new(&target(&b, space), Client::Desktop, Vec::new(), false);
    assert_eq!(flow.scene(), Some(Scene::Hello));
    drop(flow.next(&target(&b, space)));
    let follow = flow.pick_source(&target(&b, space), Source::Chrome);
    assert!(follow.tabs && follow.theme && follow.keys, "a source writes its preset at once");
    flow.go(&target(&b, space), Scene::Shield);
    let shield = flow.choose(&target(&b, space), |c| c.shield = ShieldLevel::Strict).shield;
    flow.every_detail(&target(&b, space));
    let offered = setup::privacy::CHOICES.iter().enumerate().filter(|(_, c)| c.offered(Client::Desktop));
    assert!(offered.clone().count() >= 6, "Linux offers the desktop choices");
    let mut changed = Vec::new();
    while !flow.last() {
        let t = target(&b, space);
        match flow.step() {
            Step::Frame => drop(flow.choose(&t, |c| c.margin = 4)),
            Step::Search => drop(flow.choose(&t, |c| c.engine = 2)),
            Step::Apps => drop(flow.choose(&t, |c| c.apps = vec![0, 5])),
            Step::Privacy => drop(flow.choose(&t, |c| offered.clone().for_each(|(ix, _)| c.privacy[ix] = false))),
            _ => {}
        }
        let at = flow.step();
        let follow = flow.next(&t);
        assert_eq!(follow.error, None);
        assert_eq!(follow.shield, None, "Continue sets no level again");
        assert_eq!(!follow.privacy.is_empty(), at == Step::Privacy, "the shell applies the privacy switches after their step");
        changed.extend(follow.privacy);
    }
    assert_eq!(changed.len(), offered.clone().count(), "each switch setup turned off reaches the shell once");
    b.apply_privacy(&changed);
    assert!(offered.clone().all(|(_, c)| !b.pref(c.switch)), "every offered privacy choice is stored off");
    assert!(!b.set_on(shield::Category::Malware));
    assert!(!b.setting_on(browser_core::incoming::LOCALHOST_FROM_APPS));
    assert_eq!(b.filter_updates().0, shield::update::configured().then_some(false));
    assert!(!browser_core::extensions::every_site_setting(b.core.disk.setting(browser_core::extensions::EVERY_SITE_SETTING).unwrap().as_deref()));
    assert_eq!(shield, Some(ShieldLevel::Strict), "the shell sets the level through its own path");
    b.set_default_level(ShieldLevel::Strict);
    b.sync_shared();
    assert_eq!(browser_core::layout::TabPlacement::load(&b.core.disk), browser_core::layout::TabPlacement::Top);
    assert_eq!(crate::shortcuts::ctrl_tab(&b.core.disk), browser_core::shortcuts::CtrlTab::Step);
    assert_eq!((browser_core::frame::margin(&b.core.disk), b.search_engine(), b.default_level()), (4, 2, ShieldLevel::Strict));
    let tiles: Vec<_> = b.model.tabs.iter().filter(|t| t.kind == store::TabKind::Tile).map(|t| t.url.clone()).collect();
    assert_eq!(tiles, ["https://mail.google.com/", "https://github.com/"]);
    assert!(tiles.iter().all(|url| b.pages.values().all(|p| p.url != *url)), "pinned apps stay asleep");
    assert!(flow.next(&target(&b, space)).finished);
    assert!(!setup::needed(&b.core.disk));
}

#[test]
fn a_live_folder_fills_from_its_source_page_and_marks_items_read() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    b.new_folder(None);
    let folder = b.model.folders[0].id;
    b.make_live_folder(folder, "javascript:alert(1)");
    assert!(browser_core::live_folder::source_of(&b.model, folder).is_none(), "only a web address");
    b.make_live_folder(folder, "https://news.test/feed.xml");
    visit(&mut b, key, "https://news.test/other");
    assert!(asked(&b, "readLiveItems").is_empty(), "only the source page is read");
    visit(&mut b, key, "https://news.test/feed.xml");
    let seq = asked(&b, "readLiveItems").last().and_then(|a| a["seq"].as_u64()).expect("the source page is read");
    let text = "feed\nhttps://news.test/1\tFirst\njavascript:alert(1)\tBad\nhttps://news.test/2\tSecond";
    b.on_event(key, "liveItems", &json!({ "seq": seq, "url": "https://news.test/feed.xml", "text": text }));
    let items: Vec<_> = b.model.tabs.iter().filter(|t| t.folder_id == Some(folder)).map(|t| (t.url.clone(), b.model.key(t))).collect();
    assert_eq!(items.iter().map(|(u, _)| u.as_str()).collect::<Vec<_>>(), ["https://news.test/1", "https://news.test/2"]);
    assert!(b.model.unread(items[0].1), "new items come unread");
    b.activate(items[0].1);
    b.model.active = Some(key);
    assert!(!b.model.unread(items[0].1) && b.model.unread(items[1].1), "an opened item is read");
    b.activate(items[1].1);
    visit(&mut b, key, "https://news.test/feed.xml");
    let seq = asked(&b, "readLiveItems").last().and_then(|a| a["seq"].as_u64()).unwrap();
    b.on_event(key, "liveItems", &json!({ "seq": seq, "url": "https://news.test/feed.xml", "text": "feed\nhttps://news.test/1\tFirst" }));
    assert!(b.model.tab(items[1].1).is_none() && b.model.active.is_some_and(|a| a != items[1].1), "a dropped item that was shown is let go");
    let again = "feed\nhttps://news.test/1\tFirst\nhttps://news.test/2\tSecond";
    visit(&mut b, key, "https://news.test/feed.xml");
    let seq = asked(&b, "readLiveItems").last().and_then(|a| a["seq"].as_u64()).unwrap();
    b.on_event(key, "liveItems", &json!({ "seq": seq, "url": "https://news.test/feed.xml", "text": again }));
    let second = b.model.tabs.iter().find(|t| t.url == "https://news.test/2").map(|t| b.model.key(t)).unwrap();
    b.stop_live_folder(folder);
    assert!(!b.model.unread(second) && b.model.tab(second).is_some(), "stopping keeps the items as tabs");
    b.outbox.clear();
    visit(&mut b, key, "https://news.test/feed.xml");
    assert!(asked(&b, "readLiveItems").is_empty());
}

#[test]
fn an_extension_sign_in_window_stops_at_its_redirect_and_never_moves_into_a_tab() {
    let (_dir, mut b) = browser();
    let profile = b.model.current_space().unwrap().space.profile_id;
    let redirect = "https://abc.chromiumapp.org/";
    let url = Url::parse("https://login.test/start").unwrap();
    assert!(b.open_auth_window(profile, 7, &url, redirect));
    let shown = crate::snapshot::snapshot(&b, false).mini_window.expect("the sign-in window shows, also while a panel covers the page");
    assert_eq!(shown.auth_redirect, json!(redirect));
    assert!(shown.view.link, "S10 judges it and its redirects as the extension's link");
    assert!(!b.open_auth_window(profile, 8, &url, redirect), "one sign-in window at a time");
    assert!(!b.open_app_links(&["https://docs.test/".to_owned()]), "a link from another app opens as a tab meanwhile");
    let tabs = b.model.tabs.len();
    b.link_peek_to_tab();
    assert!(b.mini_window() && b.model.tabs.len() == tabs, "it never moves into a tab");
    b.on_peek_event("blocked", &json!({ "url": "https://other.test/", "reason": "rebuild" }));
    assert_eq!(crate::snapshot::snapshot(&b, true).mini_window.map(|p| p.auth_redirect), Some(json!(redirect)), "a rebuilt view still stops");
    b.on_peek_event("authStop", &json!({ "url": "https://abc.chromiumapp.org/cb?code=1" }));
    assert!(!b.mini_window(), "it closes at the redirect");
    assert!(b.open_auth_window(profile, 9, &url, redirect));
    b.on_peek_event("blocked", &json!({ "url": "https://login.test/malware", "reason": "listed", "category": "malware" }));
    assert!(!b.mini_window() && b.model.tabs.len() == tabs, "a warned site ends it without a tab");
    assert!(b.open_auth_window(profile, 10, &url, redirect));
    b.close_auth_of(profile + 1);
    assert!(b.mini_window(), "another profile's Lockdown leaves it");
    b.close_auth_of(profile);
    assert!(!b.mini_window(), "its profile's Lockdown ends it");
    assert!(b.open_auth_window(profile, 11, &url, redirect));
    b.close_link_peek();
    assert!(!b.mini_window(), "Cancel, Esc and closing its window end it");
    assert!(b.open_auth_window(profile, 12, &url, redirect));
    assert!(!b.on_extension_note(&crate::extensions::Note::EndAuthFlow { profile, request: 11 }) && b.mini_window(), "another request's end leaves it");
    b.on_extension_note(&crate::extensions::Note::EndAuthFlow { profile, request: 12 });
    assert!(!b.mini_window(), "its install turned off, removed or updated ends it");
    assert!(b.open_auth_window(profile, 13, &url, redirect));
    b.open_link_peek(b.model.active.unwrap(), "https://peek.test/");
    assert_eq!(crate::snapshot::snapshot(&b, true).mini_window.map(|p| p.auth_redirect), Some(json!(redirect)), "a peek waits until it ends");
}

#[test]
fn deleting_a_profile_ends_its_extension_sign_in_window() {
    let (_dir, mut b) = browser();
    let new = browser_core::profiles::NewProfile {
        name: "Work",
        color: "red",
        level: ShieldLevel::Standard,
        engine: browser_core::command::ENGINES[0].name,
        share: None,
        space: ["Desk", "green", "code"],
    };
    b.create_profile(&new).unwrap();
    let work = b.current_profile().unwrap();
    assert!(b.open_auth_window(work, 1, &Url::parse("https://login.test/").unwrap(), "https://abc.chromiumapp.org/"));
    assert!(b.delete_profile(work));
    assert!(!b.mini_window());
}

#[test]
fn an_extension_download_goes_to_the_live_tab_in_front_of_its_profile() {
    use crate::extensions::Note;
    let (_dir, mut b) = browser();
    let profile = b.model.current_space().unwrap().space.profile_id;
    let key = b.model.active.unwrap();
    b.load(key, "https://page.test/");
    visit(&mut b, key, "https://page.test/");
    b.outbox.clear();
    let url = Url::parse("https://files.test/a.zip").unwrap();
    assert!(
        !b.on_extension_note(&Note::Download { profile: profile + 1, asked: 3, url: url.clone(), name: None }),
        "another profile's waits for its own window"
    );
    assert!(b.on_extension_note(&Note::Download { profile, asked: 4, url, name: Some("a.zip".into()) }));
    assert_eq!(asked(&b, "download"), [json!({ "request": 4, "url": "https://files.test/a.zip", "name": "a.zip" })]);
}

#[test]
fn the_logo_choice_is_kept_and_reaches_the_start_page() {
    let (dir, mut b) = browser();
    assert!(!crate::snapshot::snapshot(&b, true).original_logo, "Tarn's own mark by default");
    b.set_pref(browser_core::prefs::ORIGINAL_LOGO, true);
    assert!(crate::snapshot::snapshot(&b, true).original_logo);
    drop(b);
    let b = Browser::open(dir.path());
    assert!(crate::snapshot::snapshot(&b, true).original_logo, "kept after a restart");
}

#[test]
fn view_source_shows_the_markup_until_closed_or_the_page_changes() {
    let (_dir, mut b) = browser();
    let key = b.model.active.unwrap();
    visit(&mut b, key, "https://a.test/");
    b.view_source();
    let seq = asked(&b, "readSource").last().and_then(|a| a["seq"].as_u64()).expect("the page's source is read");
    b.on_event(key, "pageSource", &json!({ "seq": seq, "url": "https://a.test/", "text": "<html></html>" }));
    assert_eq!(b.active_source().map(|(s, cut)| (s.to_string(), cut)), Some(("<html></html>".to_owned(), false)));
    b.view_source();
    assert!(b.active_source().is_none(), "View Page Source again shows the page");
    b.view_source();
    let seq = asked(&b, "readSource").last().and_then(|a| a["seq"].as_u64()).unwrap();
    b.on_event(key, "pageSource", &json!({ "seq": seq, "url": "https://a.test/", "text": "<html></html>" }));
    visit(&mut b, key, "https://b.test/");
    assert!(b.active_source().is_none(), "leaving the page closes it");
    b.view_source();
    let seq = asked(&b, "readSource").last().and_then(|a| a["seq"].as_u64()).unwrap();
    b.on_event(key, "pageSource", &json!({ "seq": seq, "url": "https://b.test/", "text": "" }));
    assert!(b.active_source().is_none() && b.toast().is_some(), "an unreadable page says so");
}

#[test]
fn a_page_that_closes_its_window_closes_its_tab() {
    let (_dir, mut b) = browser();
    let first = b.model.active.unwrap();
    b.new_tab("https://a.test/");
    let key = b.model.active.unwrap();
    b.on_event(key, "closed", &Value::Null);
    assert!(b.model.tab(key).is_none());
    assert!(b.model.tab(first).is_some());
}

#[test]
fn an_agent_window_in_the_users_profile_signs_in_but_keeps_no_history_runs_no_extension_and_leaves_the_profile() {
    let (_dir, user) = browser();
    let mine = user.model.active.unwrap();
    let profile = user.model.profile().unwrap().1;
    let level = user.core.store(false).profile(profile).unwrap().shield_level;
    let mut b = Browser::new_agent(user.core.clone(), SavedWindow::default(), user.themes.clone(), Some(profile)).unwrap();
    let key = b.model.active.unwrap();
    assert_eq!(b.model.profile(), Some((false, profile)), "the agent's tabs are in the user's profile");
    assert_eq!(b.store_prop(key), user.store_prop(mine), "with its cookies and logins");
    assert_eq!(b.agent_sites, Some(Vec::new()), "the gate starts closed");
    assert_eq!(b.agent_gate(key), Some(Vec::new()));
    assert!(b.agent_controls(key));
    visit(&mut b, key, "https://site.test/");
    assert!(b.core.store(false).history(profile, 10).unwrap().is_empty(), "the agent leaves no history");
    assert!(asked(&b, "readIconLinks").is_empty(), "nor favicons");
    assert_eq!(b.core.store(false).profile(profile).unwrap().shield_level, level, "the profile keeps the level the user set");
    let view = crate::snapshot::views(&b, true).into_iter().find(|v| v.key == key).unwrap();
    assert!(!view.extensions, "no extension runs in the agent's window");
    assert!(b.extension_buttons().is_empty() && b.extension_keys().is_empty() && b.extension_menu(key).is_null());
    let tabs = b.model.tabs.len();
    b.on_event(key, "popup", &json!({ "url": "https://pop.test/", "link": true }));
    b.on_event(key, link_peek::PEEK_EVENT, &json!({ "url": "https://peek.test/" }));
    assert!(b.model.tabs.len() == tabs && b.link_peek.is_none(), "no pop-up, Ctrl-click tab or peek");
    assert!(b.tear_off(key).is_none(), "no tear-off");
    b.on_event(key, "prompt", &json!({ "id": 1, "kind": "camera", "origin": "https://cam.test" }));
    assert_eq!(b.outbox.pop().unwrap(), (key, "answer", json!({ "id": 1, "accept": false })), "a permission prompt is denied");
    let space = b.model.current_space().unwrap().space.id;
    b.close_window();
    assert!(b.model.agent_profile.is_none() && b.released.is_empty(), "the user's website data stays");
    assert!(b.core.store(false).profile(profile).is_ok() && b.core.store(false).tab(mine.id).is_ok(), "and so do the profile and its tabs");
    assert!(b.core.store(false).temporary_space(space).is_err() && b.core.store(false).tab(key.id).is_err(), "the agent's space and tabs go");
}

#[test]
fn a_tab_an_agent_uses_is_gated_and_opens_nothing_on_its_own_until_released() {
    let (_dir, mut b) = browser();
    let used = b.model.active.unwrap();
    let other = b.new_tab("https://other.test/").unwrap();
    let profile = b.model.profile().unwrap().1;
    b.agent_sites = Some(vec!["a.test".into()]);
    b.agent_tabs.insert(used);
    assert_eq!(b.agent_gate(used), Some(vec!["a.test".to_owned()]), "the agent's tab carries its gate");
    assert_eq!(b.agent_gate(other), None, "a tab it never used does not");
    let view = |b: &Browser, key| crate::snapshot::views(b, true).into_iter().find(|v| v.key == key).map(|v| (v.agent_sites, v.extensions));
    assert_eq!(view(&b, other), Some((Value::Null, true)));
    let tabs = b.model.tabs.len();
    b.on_event(used, "popup", &json!({ "url": "https://pop.test/", "link": true }));
    b.on_event(used, link_peek::PEEK_EVENT, &json!({ "url": "https://peek.test/" }));
    assert!(b.model.tabs.len() == tabs && b.link_peek.is_none(), "the agent's tab opens no pop-up, tab or peek");
    assert!(b.tear_off(used).is_none(), "nor tears off out of the gate");
    b.on_event(used, "blocked", &json!({ "url": "https://pop.test/", "reason": "shield", "popup": true }));
    assert!(matches!(b.notice, Some(Notice::Message(_))), "a blocked pop-up there offers no new tab: {:?}", b.notice);
    b.notice = None;
    visit(&mut b, used, "https://a.test/");
    assert_eq!(b.core.store(false).history(profile, 10).unwrap().len(), 1, "the user's tab keeps its history as before");
    b.on_event(other, "popup", &json!({ "url": "https://pop.test/", "link": true }));
    assert_eq!(b.model.tabs.len(), tabs + 1, "another tab opens pop-ups as before");
    b.agent_sites = None;
    b.agent_tabs.clear();
    assert_eq!(b.agent_gate(used), None, "released, the tab is the user's again");
    b.on_event(used, "popup", &json!({ "url": "https://pop.test/", "link": true }));
    assert_eq!(b.model.tabs.len(), tabs + 2);
}

#[test]
fn a_space_keeps_its_own_sign_ins_until_that_is_switched_off() {
    let (_dir, mut b) = browser();
    let home = b.model.active.unwrap();
    let profile = b.store_prop(home);
    visit(&mut b, home, "https://a.test/");
    b.open_link_peek(home, "https://peek.test/");
    let mut draft = SpaceDraft::edit(b.model.current_space().unwrap());
    draft.separate = true;
    assert!(b.save_space(&draft));
    let own = b.store_prop(home);
    assert!(own != profile && crate::data::StoreKey::parse(&own).is_some());
    assert!(b.link_peek.is_none(), "a page peeked with the old sign-ins closes");
    b.open_link_peek(home, "https://peek.test/");
    assert_eq!(crate::snapshot::snapshot(&b, true).link_peek.unwrap().view.profile, own, "a peek uses its opener's store");
    let mut second = b.new_space_draft();
    second.separate = true;
    assert!(b.save_space(&second));
    let other = b.store_prop(b.model.active.unwrap());
    assert!(other != own && other != profile);
    assert_eq!(b.store_keys().len(), 3, "clearing website data reaches every store");
    let tabs = b.model.tabs.len();
    b.on_event(home, "popup", &json!({ "url": "https://pop.test/" }));
    assert_eq!(b.model.tabs.len(), tabs, "a pop-up never becomes a tab with other sign-ins");
    let mut draft = SpaceDraft::edit(&b.model.spaces[0]);
    draft.separate = false;
    assert!(b.save_space(&draft));
    assert_eq!(b.store_prop(home), profile);
    assert_eq!(b.released, [crate::data::StoreKey::parse(&own).unwrap()]);
    assert_eq!(b.retired, [own], "its store is emptied");
}
