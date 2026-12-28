// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::tab_menu::Command;
use browser_core::tabs::{Deletion, TabKey};
use browser_core::toast::Tone;
use mobile_core::data::{Memory, Platform};
use mobile_core::scripts::{HISTORY_TEXT, SORT_DOWNLOADS, TransferState};
use mobile_core::shell::{Effect, Shell};
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::Schedule;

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

fn open() -> (tempfile::TempDir, TestShell) {
    let dir = tempfile::tempdir().unwrap();
    let shell = TestShell::open(dir.path());
    (dir, shell)
}

fn active(shell: &TestShell) -> TabKey {
    shell.model.active.expect("an active tab")
}

fn visit(shell: &mut TestShell, url: &str, title: &str) -> Vec<Effect> {
    let key = active(shell);
    shell.navigate(url);
    let page = json!({ "url": url, "title": title, "canGoBack": false, "canGoForward": false });
    shell.event(key, "committed", &page, 1);
    shell.event(key, "finished", &page, 2)
}

fn command<'a>(effects: &'a [Effect], name: &str) -> Option<&'a Value> {
    effects.iter().find_map(|e| match e {
        Effect::Command(_, n, args) if *n == name => Some(args),
        _ => None,
    })
}

fn seq(args: &Value) -> u64 {
    args["seq"].as_u64().unwrap()
}

#[test]
fn cookie_banner_lists_follow_their_switch() {
    let (_dir, mut shell) = open();
    assert!(shell.views()[0].lists.contains(&"annoyances".to_owned()));
    shell.set_filter_switch("block_annoyances", false);
    assert!(!shell.views()[0].lists.contains(&"annoyances".to_owned()));
}

#[test]
fn duplicates_close_as_one_entry_that_undo_brings_back() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    shell.new_tab(None);
    visit(&mut shell, "https://a.test/#x", "A");
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    assert_eq!(shell.tab_count(), 4);
    shell.close_duplicates();
    assert_eq!(shell.tab_count(), 2);
    assert_eq!(shell.notice.as_deref(), Some("2 tabs closed"));
    assert!(shell.can_undo());
    assert!(shell.undo_close());
    assert_eq!(shell.tab_count(), 4);
    shell.close_duplicates();
    shell.notice = Some("something else".into());
    assert!(!shell.can_undo(), "Undo belongs to its own toast");
}

#[test]
fn clean_links_drop_tracking_parameters_and_count_them() {
    let (_dir, mut shell) = open();
    let id = shell.profile_id().unwrap();
    let counted = |shell: &TestShell| shell.store().shield_week(id).unwrap().iter().map(|d| d.tracking_params).sum::<i64>();
    visit(&mut shell, "https://a.test/p?id=3&utm_source=x&fbclid=y", "A");
    assert_eq!(counted(&shell), 2, "the typed address loses its two");
    let copied = shell.copy_link(true).unwrap();
    assert_eq!(copied, "https://a.test/p?id=3");
    assert_eq!(shell.notice.as_deref(), Some("Link copied, 2 tracking parameters removed"));
    assert_eq!(shell.notice_tone(), Tone::Success);
    shell.notice = Some("something else".into());
    assert_eq!(shell.notice_tone(), Tone::Info, "a tone belongs to its own notice");
    assert_eq!(counted(&shell), 4, "the copied link of the committed page loses its two");
    visit(&mut shell, "https://a.test/p?id=3", "A");
    shell.copy_link(true).unwrap();
    assert_eq!(counted(&shell), 4, "a page already clean counts nothing more");
}

#[test]
fn site_css_dark_mode_and_zaps_reach_the_component_and_reload_the_host() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let first = shell.views()[0].load.clone().unwrap().seq;
    assert!(shell.set_site_dark(true));
    assert!(shell.set_site_css("body {\n color: red }"));
    let view = shell.views()[0].clone();
    let sheet = &view.styles["a.test"];
    assert!(sheet.starts_with(engine::page_scripts::DARK_CSS) && sheet.ends_with("body {  color: red }"));
    assert!(view.load.unwrap().seq > first, "the host's tab loads again with its new sheet");
    assert!(!shell.set_site_css(&"a".repeat(64 * 1024 + 1)));

    let picked = shell.pick();
    let args = command(&picked, "pick").unwrap().clone();
    let key = active(&shell);
    shell.event(key, "picked", &json!({ "seq": seq(&args) + 1, "url": "https://a.test/", "selector": "#ad" }), 3);
    assert_eq!(shell.site_zaps(), 0, "an answer to another request is dropped");
    shell.event(key, "picked", &json!({ "seq": seq(&args), "url": "https://other.test/", "selector": "#ad" }), 3);
    assert_eq!(shell.site_zaps(), 0, "a selector for another host is dropped");
    shell.pick();
    let args = shell.picking.unwrap().1;
    shell.event(key, "picked", &json!({ "seq": args, "url": "https://a.test/", "selector": "#ad" }), 3);
    assert_eq!(shell.site_zaps(), 1);
    assert_eq!(shell.views()[0].zaps["a.test"], vec!["#ad".to_owned()]);
    shell.clear_site_zaps();
    assert!(shell.views()[0].zaps.is_empty());
    assert!(!shell.views()[0].sort_downloads);
    shell.set_setting_on(SORT_DOWNLOADS, true);
    assert!(shell.views()[0].sort_downloads);
    assert!(shell.views()[0].safe_browsing);
    shell.set_choice(browser_core::onboarding::privacy::BLOCK_DANGEROUS, false);
    assert!(!shell.views()[0].safe_browsing, "Malware off also stops the system's Safe Browsing check");
}

#[test]
fn web_inspector_follows_the_developer_switch_and_the_developer_profile() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://dev.test/", "Dev");
    assert!(!shell.views()[0].inspectable && !shell.measures(), "off by default");
    shell.set_setting_on("developer_tools", true);
    assert!(shell.views()[0].inspectable && shell.measures());
    shell.set_setting_on("developer_tools", false);
    assert!(!shell.has_dev_profile());
    shell.open_dev_profile();
    assert!(shell.has_dev_profile());
    let profile = shell.model.profile().unwrap();
    shell.open_dev_profile();
    assert_eq!(shell.model.profile(), Some(profile), "a second use opens the same profile");
    visit(&mut shell, "https://dev.test/", "Dev");
    assert!(shell.views().iter().all(|v| v.inspectable) && shell.measures(), "always on in the Developer profile");
}

#[test]
fn json_pages_are_read_only_with_the_developer_tools_and_never_at_lockdown() {
    let (_dir, mut shell) = open();
    assert!(command(&visit(&mut shell, "https://api.test/a.json", "A"), "readJson").is_none(), "off by default");
    shell.set_setting_on("developer_tools", true);
    let args = command(&visit(&mut shell, "https://api.test/a.json", "A"), "readJson").unwrap().clone();
    assert_eq!(args["maxBytes"], json!(devkit::json_view::MAX_BYTES));
    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    assert!(command(&visit(&mut shell, "https://api.test/b.json", "B"), "readJson").is_none(), "never at Lockdown");
    shell.set_site_level(None);
    shell.set_setting_on("developer_tools", false);
    shell.open_dev_profile();
    assert!(command(&visit(&mut shell, "https://api.test/a.json", "A"), "readJson").is_some(), "always in the Developer profile");
}

#[test]
fn the_json_viewer_shows_the_page_it_read_until_the_page_changes() {
    let (_dir, mut shell) = open();
    shell.set_setting_on("developer_tools", true);
    let args = command(&visit(&mut shell, "https://api.test/a.json", "A"), "readJson").unwrap().clone();
    let key = active(&shell);
    let answer = json!({ "seq": seq(&args), "url": "https://api.test/a.json", "text": r#"{"a":[1,2]}"# });
    assert!(!shell.json_answer(key, &json!({ "seq": seq(&args) + 1, "url": "https://api.test/a.json" })), "another request's answer");
    assert!(shell.json_answer(key, &answer));
    assert!(!shell.json_answer(key, &answer), "answered once");
    shell.show_json(key, &json!({ "url": "https://api.test/other.json" }), devkit::json_view::Tree::parse("{}").unwrap());
    assert!(shell.active_json().is_none(), "a tree read from another page is dropped");
    shell.show_json(key, &answer, devkit::json_view::Tree::parse(r#"{"a":[1,2]}"#).unwrap());
    let rows = shell.active_json().unwrap().rows.len();
    shell.toggle_json_node(&[0]);
    assert_ne!(shell.active_json().unwrap().rows.len(), rows, "a node opens or closes");
    shell.set_json_raw(true);
    assert!(shell.active_json().unwrap().raw);
    shell.source = Some((TabKey { private: false, id: i64::MAX }, String::new()));
    assert!(shell.active_json().is_some(), "another tab's source leaves the viewer");
    shell.source = Some((key, String::new()));
    assert!(shell.active_json().is_none(), "this tab's source covers it");
    shell.source = None;
    shell.event(key, "committed", &json!({ "url": "https://api.test/b.json", "title": "", "canGoBack": true, "canGoForward": false }), 4);
    assert!(shell.active_json().is_none(), "leaving the page closes the viewer");
}

#[test]
fn responsive_sizes_follow_the_developer_tools_and_leave_split_view_alone() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    shell.cycle_responsive();
    assert!(!shell.offers_responsive() && shell.responsive_preset().is_none(), "off without the developer tools");
    shell.set_setting_on("developer_tools", true);
    assert!(shell.offers_responsive());
    assert_eq!(shell.responsive_preset(), Some(devkit::responsive::PRESETS[0]));
    shell.cycle_responsive();
    assert_eq!(shell.responsive_preset(), Some(devkit::responsive::PRESETS[1]));
    let key = active(&shell);
    shell.split_with(key);
    assert!(!shell.offers_responsive() && shell.responsive_preset().is_none(), "never in split view");
    shell.splits.close(key);
    (2..devkit::responsive::PRESETS.len()).for_each(|_| shell.cycle_responsive());
    assert!(shell.responsive_preset().is_some());
    shell.cycle_responsive();
    assert!(shell.responsive_preset().is_none(), "the cycle ends at the page's own size");
    shell.cycle_responsive();
    shell.set_setting_on("developer_tools", false);
    shell.set_setting_on("developer_tools", true);
    assert!(shell.responsive_preset().is_none(), "turning the developer tools off ends the size");
}

#[test]
fn a_local_server_opens_in_a_new_tab() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let before = active(&shell);
    shell.open_local_server(5173);
    assert_ne!(active(&shell), before);
    assert_eq!(shell.model.tab(active(&shell)).unwrap().url, "http://localhost:5173/");
}

#[test]
fn web_inspector_on_local_pages_needs_its_switch_and_a_loopback_page() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "http://localhost:3000/", "Local");
    assert!(!shell.views()[0].inspectable, "off by default");
    shell.set_switch(browser_core::devtools::LOCAL_PAGES, true);
    assert_eq!(shell.views()[0].inspectable, !cfg!(target_os = "android"));
    visit(&mut shell, "http://localhost.evil.test/", "Remote");
    assert!(!shell.views().iter().any(|v| v.inspectable));
}

#[test]
fn the_youtube_ad_script_follows_its_switch() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://www.youtube.com/", "YouTube");
    let script = shell.views()[0].youtube.clone().expect("on by default");
    assert_eq!(script, *shell.core.youtube_script.borrow());
    shell.set_filter_switch(shield::groups::YOUTUBE_SETTING, false);
    assert_eq!(shell.views()[0].youtube, None);
}

#[test]
fn deleting_a_profiles_last_space_deletes_the_profile() {
    let (_dir, mut shell) = open();
    assert!(add_profile(&mut shell, "Work"));
    visit(&mut shell, "https://work.test/", "Work");
    let space = shell.model.current_space().unwrap().clone();
    let ix = shell.model.space_ix;
    let profile = shell.model.profile_deleted_with(ix).expect("the profile's last space");
    let store = shell.profile_props().unwrap().profile;
    let asked = shell.model.deletion(ix).unwrap();
    assert_eq!((asked.space, asked.profile), (space.space.id, Some(profile)));
    shell.delete_space_or_profile(&Deletion { profile: None, ..asked.clone() });
    assert!(shell.core.disk.profiles().unwrap().iter().any(|p| p.id == profile), "nothing happens unless the user was told");
    shell.delete_space_or_profile(&asked);
    assert!(shell.core.disk.profiles().unwrap().iter().all(|p| p.id != profile));
    assert!(shell.model.current_space().is_some_and(|s| s.space.profile_id != profile));
    assert!(shell.views().iter().all(|v| v.profile != store), "its pages are gone");
    let last = shell.model.space_ix;
    assert_eq!(shell.model.profile_deleted_with(last), None, "the last profile stays");
}

#[test]
fn clean_up_archives_tabs_unused_for_longer_than_settings_allow() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://old.test/", "Old");
    let old = active(&shell);
    shell.new_tab(Some("https://new.test/"));
    shell.core.store(false).touch_tab(old.id, 1).unwrap();
    assert_eq!(shell.archive_unused_tabs(), 0, "archiving is off by default");
    shell.set_archive_after(1);
    assert!(shell.model.tab(old).is_none(), "choosing a time archives at once");
    assert!(shell.reading_list().is_empty() && shell.bookmarks().iter().any(|b| b.url.as_deref() == Some("https://old.test/")));
    shell.clean_up();
    assert!(shell.notice.is_some());
}

#[test]
fn closing_the_active_tab_goes_to_the_next_or_the_previous_one() {
    let (_dir, mut shell) = open();
    shell.new_tab(Some("https://b.test/"));
    shell.new_tab(Some("https://c.test/"));
    let [before, middle, after] = shell.model.visible_tab_order()[..] else { panic!("three tabs") };
    shell.activate(middle);
    shell.close_tab(middle);
    assert_eq!(shell.model.active, Some(after));
    shell.set_switch(browser_core::prefs::CLOSE_SELECTS_PREVIOUS, true);
    shell.close_tab(after);
    assert_eq!(shell.model.active, Some(before));
}

#[test]
fn bookmarks_are_added_renamed_moved_and_deleted() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A page");
    let id = shell.bookmark_tab(None).unwrap();
    assert_eq!(shell.bookmark_tab(None), Some(id), "a bookmarked address keeps its bookmark");
    shell.new_tab(Some("https://b.test/"));
    let all = shell.bookmark_all_tabs().unwrap();
    let inside = |shell: &TestShell, folder: Option<i64>| shell.bookmarks().into_iter().filter(|b| b.parent_id == folder).count();
    assert_eq!(inside(&shell, Some(all)), 2);
    let folder = shell.new_bookmark_folder(None).unwrap();
    shell.rename_bookmark(folder, "  Work ");
    shell.rename_bookmark(folder, "   ");
    assert!(shell.bookmarks().iter().any(|b| b.id == folder && b.title == "Work"), "a blank name is ignored");
    shell.move_bookmark(id, Some(folder));
    assert_eq!(inside(&shell, Some(folder)), 1);
    shell.delete_bookmark(id);
    assert_eq!(inside(&shell, Some(folder)), 0);
}

#[test]
fn a_page_saves_as_a_pdf_in_downloads_and_prints() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://doc.test/page", "Q3 / Q4");
    let key = active(&shell);
    let saved = shell.save_pdf();
    let args = command(&saved, "pdf").unwrap().clone();
    assert_eq!(args["name"], "Q3 - Q4.pdf");
    shell.event(key, "pdf", &json!({ "seq": seq(&args), "path": "/d/Q3 - Q4.pdf" }), 3);
    assert_eq!(shell.downloads().iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["/d/Q3 - Q4.pdf"]);
    assert_eq!(shell.notice.as_deref(), Some("PDF saved to Downloads"));
    assert_eq!(command(&shell.print(), "print").unwrap()["title"], "Q3 / Q4");
}

#[test]
fn captures_save_an_area_or_a_picked_element_and_record_it_once() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://cap.test/page", "Q3 / Q4");
    let key = active(&shell);
    let full = shell.capture_full_page();
    let args = command(&full, "screenshot").unwrap().clone();
    assert_eq!((args["fullPage"].clone(), args["name"].clone(), args["copy"].clone()), (json!(true), json!("Q3 - Q4.png"), json!(true)));
    let other = TabKey { private: key.private, id: key.id + 1 };
    shell.event(other, "screenshot", &json!({ "seq": seq(&args), "path": "/d/elsewhere.png" }), 3);
    assert!(shell.downloads().is_empty(), "only the tab asked answers");
    shell.event(key, "screenshot", &json!({ "seq": seq(&args), "path": "/d/Q3 - Q4.png" }), 3);
    shell.event(key, "screenshot", &json!({ "seq": seq(&args), "path": "/d/again.png" }), 3);
    assert_eq!(shell.downloads().iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["/d/Q3 - Q4.png"]);
    assert_eq!(shell.notice.as_deref(), Some("Screenshot saved to Downloads"));

    let picking = shell.capture_element((800., 600.));
    let pick = command(&picking, "pick").unwrap().clone();
    assert_eq!(pick["rect"], true);
    let answer = shell.event(key, "picked", &json!({ "seq": seq(&pick), "url": "https://cap.test/page", "rect": "[-20, 500, 2000, 400]" }), 4);
    let shot = command(&answer, "screenshot").unwrap().clone();
    assert_eq!([&shot["x"], &shot["y"], &shot["width"], &shot["height"]].map(|v| v.as_f64().unwrap()), [0., 500., 800., 100.]);
    assert!(shell.capturing.is_none());
    shell.event(key, "screenshot", &json!({ "seq": seq(&shot), "message": "WebKit could not capture the page" }), 5);
    assert_eq!(shell.notice.as_deref(), Some("Download failed: WebKit could not capture the page"));

    shell.capture_element((800., 600.));
    assert!(shell.capturing.is_some());
    let cancel = shell.cancel_pick();
    assert!(command(&cancel, "pickCancel").is_some() && shell.capturing.is_none());

    let area = shell.screenshot(key, json!({ "x": 10., "y": 20., "width": 100., "height": 50. }));
    assert_eq!(command(&area, "screenshot").unwrap()["width"], 100.);

    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    assert!(shell.capture_element((800., 600.)).is_empty(), "no picker on a Lockdown page");
    assert_eq!(shell.notice.as_deref(), Some(browser_core::capture::NO_PICKER));

    shell.new_tab(Some("https://cap.test/kept"));
    shell.take_screenshot();
    shell.close_tab(key);
    assert!(shell.shots.values().all(|s| s.key != key) && !shell.shots.is_empty(), "a closed tab's captures are dropped, others kept");

    shell.enter_private();
    visit(&mut shell, "https://cap.test/private", "Private");
    let private = shell.take_screenshot();
    assert_eq!(command(&private, "screenshot").unwrap()["copy"], false, "a private capture never reaches the pasteboard");
}

#[test]
fn the_mini_player_follows_the_tab_left_playing_and_sends_its_controls() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://music.test/", "Music");
    let key = active(&shell);
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    let asked = shell.settle_media(Some(key));
    let args = command(&asked, "readMedia").expect("the tab left is asked for its media").clone();
    shell.event(key, "mediaState", &json!({ "seq": seq(&args), "url": "https://music.test/", "text": r#"{"playing":true,"title":"","position":1}"# }), 3);
    assert_eq!(shell.mini_player(), Some((key, "Music".to_owned(), true)), "an untitled media shows its tab's title");
    assert!(command(&shell.poll_media(), "readMedia").is_some(), "polls while it plays");

    let pressed = shell.press_media(browser_core::media::Control::PlayPause);
    assert_eq!(command(&pressed, "media"), Some(&json!({ "action": "pause" })));
    assert!(command(&pressed, "readMedia").is_some(), "asked again after the press");
    assert!(shell.poll_media().is_empty(), "nothing polls while paused");

    shell.activate(key);
    assert_eq!(shell.mini_player(), None, "the tab on screen has its own controls");
    shell.close_or_unload(key);
    shell.settle_media(None);
    assert_eq!(shell.player.tab(), None);
}

#[test]
fn a_meet_call_left_shows_its_chat_under_the_mini_player_and_sends_typed_lines() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://meet.google.com/abc-defg-hij", "Meet");
    let key = active(&shell);
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    let asked = shell.settle_media(Some(key));
    let media = command(&asked, "readMedia").unwrap().clone();
    let meet = command(&asked, "readMeet").expect("a Meet call is asked for its chat").clone();
    shell.event(
        key,
        "mediaState",
        &json!({ "seq": seq(&media), "url": "https://meet.google.com/abc-defg-hij", "text": r#"{"playing":true,"title":"Call"}"# }),
        3,
    );
    shell.event(key, "meetChat", &json!({ "seq": seq(&meet), "url": "https://meet.google.com/abc-defg-hij", "text": r#"[["Ana","hi"]]"# }), 3);
    assert_eq!(shell.meet_chat(), Some((key, vec![("Ana".to_owned(), "hi".to_owned())])));
    let sent = command(&shell.send_meet(key, " hello\u{202e} "), "sendMeet").unwrap().clone();
    assert_eq!(sent["text"], "hello");
    shell.event(key, "meetChat", &json!({ "seq": seq(&sent), "url": "https://meet.google.com/abc-defg-hij", "text": r#"[["Ana","hi"],["","hello"]]"# }), 3);
    assert_eq!(shell.meet_chat().map(|c| c.1.len()), Some(2), "the send answers the chat with the line");
    let b = active(&shell);
    assert!(shell.send_meet(key, " ").is_empty() && shell.send_meet(b, "hi").is_empty(), "a blank line, or one for a tab without a Meet call, is not sent");
    shell.activate(key);
    assert_eq!(shell.meet_chat(), None, "the tab on screen shows its own chat");

    shell.new_tab(None);
    visit(&mut shell, "https://music.test/", "Music");
    let music = active(&shell);
    shell.new_tab(None);
    assert!(command(&shell.settle_media(Some(music)), "readMeet").is_none(), "only a Meet call is asked for its chat");
}

#[test]
fn a_playing_video_floats_while_its_tab_is_away_and_comes_back_with_it() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://video.test/", "Video");
    let key = active(&shell);
    shell.settle_pip();
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    let left = shell.settle_pip();
    let args = command(&left, "pictureInPicture").expect("the tab left is asked to float its video").clone();
    assert_eq!(args["mode"], "enter");
    assert!(shell.event(key, "pictureInPicture", &json!({ "seq": seq(&args), "url": "https://video.test/", "text": "pip" }), 3).is_empty());

    shell.activate(key);
    assert_eq!(command(&shell.settle_pip(), "pictureInPicture"), Some(&json!({ "mode": "exit" })), "back on screen, the video returns");
    assert!(shell.settle_pip().is_empty());

    shell.set_choice(browser_core::prefs::AUTO_PICTURE_IN_PICTURE, false);
    shell.new_tab(None);
    assert!(command(&shell.settle_pip(), "pictureInPicture").is_none(), "the switch off leaves the video in its page");
}

#[test]
fn a_video_floats_beside_a_paused_one_only_once_its_page_said_it_plays() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://video.test/", "Video");
    let key = active(&shell);
    shell.settle_pip();
    let leave = |shell: &mut TestShell, media: &str| {
        shell.activate(key);
        shell.settle_pip();
        shell.new_tab(None);
        let asked = shell.settle_media(Some(key));
        let media_seq = seq(command(&asked, "readMedia").unwrap());
        let left = shell.settle_pip();
        let pip_seq = seq(command(&left, "pictureInPicture").unwrap());
        shell.event(key, "mediaState", &json!({ "seq": media_seq, "url": "https://video.test/", "text": media }), 3);
        shell.event(key, "pictureInPicture", &json!({ "seq": pip_seq, "url": "https://video.test/", "text": "paused" }), 3)
    };
    assert!(leave(&mut shell, r#"{"playing":false,"title":""}"#).is_empty(), "everything is paused");
    assert!(leave(&mut shell, "").is_empty(), "nothing is audible");
    let again = leave(&mut shell, r#"{"playing":true,"title":""}"#);
    let args = command(&again, "pictureInPicture").expect("one video plays beside a paused one");
    assert_eq!((&args["mode"], &args["playing"]), (&json!("enter"), &json!(true)));
}

/// `key` leaves the screen: the requests its page still has to answer, for its media and to float its video.
fn leave(shell: &mut TestShell, key: TabKey) -> (u64, u64) {
    shell.activate(key);
    shell.settle_pip();
    shell.new_tab(None);
    let asked = shell.settle_media(Some(key));
    let left = shell.settle_pip();
    (seq(command(&asked, "readMedia").unwrap()), seq(command(&left, "pictureInPicture").unwrap()))
}

#[test]
fn a_video_floats_beside_a_paused_one_also_when_its_media_is_answered_last() {
    let (_dir, mut shell) = open();
    let url = "https://video.test/";
    visit(&mut shell, url, "Video");
    let key = active(&shell);
    let paused = |shell: &mut TestShell, seq: u64| shell.event(key, "pictureInPicture", &json!({ "seq": seq, "url": url, "text": "paused" }), 3);
    let media = |shell: &mut TestShell, seq: u64, playing: bool| {
        let text = json!({ "playing": playing, "title": "" }).to_string();
        let effects = shell.event(key, "mediaState", &json!({ "seq": seq, "url": url, "text": text }), 3);
        command(&effects, "pictureInPicture").map(|args| args["playing"].clone())
    };

    let (media_seq, pip_seq) = leave(&mut shell, key);
    assert!(paused(&mut shell, pip_seq).is_empty(), "its media is not answered yet");
    assert_eq!(media(&mut shell, media_seq, true), Some(json!(true)));

    shell.activate(key);
    shell.settle_pip();
    let polled = seq(command(&shell.poll_media(), "readMedia").unwrap());
    assert_eq!(media(&mut shell, polled, false), None);
    let (media_seq, pip_seq) = leave(&mut shell, key);
    paused(&mut shell, pip_seq);
    assert_eq!(media(&mut shell, media_seq, false), None, "everything is paused");
    let pressed = shell.press_media(browser_core::media::Control::PlayPause);
    assert_eq!(media(&mut shell, seq(command(&pressed, "readMedia").unwrap()), true), None, "what plays only later stays in its page");

    let polled = seq(command(&shell.poll_media(), "readMedia").unwrap());
    media(&mut shell, polled, false);
    let (media_seq, pip_seq) = leave(&mut shell, key);
    paused(&mut shell, pip_seq);
    shell.activate(key);
    assert_eq!(media(&mut shell, media_seq, true), None, "its tab is on screen again");

    let polled = seq(command(&shell.poll_media(), "readMedia").unwrap());
    media(&mut shell, polled, false);
    let (media_seq, pip_seq) = leave(&mut shell, key);
    paused(&mut shell, pip_seq);
    shell.event(key, "committed", &json!({ "url": url, "title": "Video" }), 4);
    assert_eq!(media(&mut shell, media_seq, true), None, "another document");
}

#[test]
fn an_answer_the_last_document_still_owed_says_nothing_of_the_next() {
    let (_dir, mut shell) = open();
    let url = "https://video.test/";
    visit(&mut shell, url, "Video");
    let key = active(&shell);
    let (media_seq, pip_seq) = leave(&mut shell, key);
    shell.event(key, "committed", &json!({ "url": url, "title": "Video" }), 4);
    shell.event(key, "mediaState", &json!({ "seq": media_seq, "url": url, "text": r#"{"playing":true,"title":""}"# }), 4);
    shell.event(key, "pictureInPicture", &json!({ "seq": pip_seq, "url": url, "text": "pip" }), 4);
    assert!(shell.poll_media().is_empty(), "the mini-player shows nothing of it");
    shell.activate(key);
    let back = shell.settle_pip().iter().any(|e| matches!(e, Effect::Command(k, "pictureInPicture", args) if *k == key && args["mode"] == "exit"));
    assert!(!back, "no video of it to take back");
    shell.new_tab(None);
    let pip_seq = seq(command(&shell.settle_pip(), "pictureInPicture").unwrap());
    let again = shell.event(key, "pictureInPicture", &json!({ "seq": pip_seq, "url": url, "text": "paused" }), 5);
    assert_eq!(command(&again, "pictureInPicture"), None);
}

#[test]
fn no_video_floats_beside_a_paused_one_once_the_switch_is_off() {
    let url = "https://video.test/";
    for media_first in [true, false] {
        let (_dir, mut shell) = open();
        visit(&mut shell, url, "Video");
        let key = active(&shell);
        let (media_seq, pip_seq) = leave(&mut shell, key);
        let mut answers = [
            ("mediaState", json!({ "seq": media_seq, "url": url, "text": r#"{"playing":true,"title":""}"# })),
            ("pictureInPicture", json!({ "seq": pip_seq, "url": url, "text": "paused" })),
        ];
        if !media_first {
            answers.reverse();
        }
        shell.event(key, answers[0].0, &answers[0].1, 3);
        shell.set_choice(browser_core::prefs::AUTO_PICTURE_IN_PICTURE, false);
        let effects = shell.event(key, answers[1].0, &answers[1].1, 3);
        assert_eq!(command(&effects, "pictureInPicture"), None, "media first: {media_first}");
    }
}

#[test]
fn what_a_page_said_of_its_media_ends_with_its_document() {
    let (_dir, mut shell) = open();
    let url = "https://video.test/";
    visit(&mut shell, url, "Video");
    let key = active(&shell);
    for (same_document, asked_again) in [(true, true), (false, false)] {
        let (media_seq, _) = leave(&mut shell, key);
        shell.event(key, "mediaState", &json!({ "seq": media_seq, "url": url, "text": r#"{"playing":true,"title":""}"# }), 3);
        shell.activate(key);
        shell.settle_pip();
        shell.event(key, "committed", &json!({ "url": url, "title": "Video", "sameDocument": same_document }), 4);
        let (_, pip_seq) = leave(&mut shell, key);
        let again = shell.event(key, "pictureInPicture", &json!({ "seq": pip_seq, "url": url, "text": "paused" }), 5);
        assert_eq!(command(&again, "pictureInPicture").is_some(), asked_again, "same document: {same_document}");
    }
}

#[test]
fn only_the_pane_with_the_focus_of_a_split_left_is_asked_for_its_media() {
    let (_dir, mut shell) = open();
    shell.set_wide(true);
    visit(&mut shell, "https://video.test/", "Video");
    let video = active(&shell);
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    let b = active(&shell);
    let away = shell.new_tab(None).unwrap();
    shell.activate(video);
    shell.split_with(b);
    assert_eq!((active(&shell), shell.visible_tabs()), (b, vec![video, b]));
    shell.settle_pip();
    shell.activate(away);
    let mut left = shell.settle_media(Some(b));
    left.extend(shell.settle_pip());
    let asked = |name: &str| -> Vec<TabKey> {
        left.iter()
            .filter_map(|e| match e {
                Effect::Command(k, n, _) if *n == name => Some(*k),
                _ => None,
            })
            .collect()
    };
    assert_eq!((asked("readMedia"), asked("pictureInPicture")), (vec![b], vec![video, b]));
}

#[test]
fn only_the_tab_the_mini_player_shows_playing_is_polled() {
    let (_dir, mut shell) = open();
    let mut left_playing = |url: &str, pip: bool| {
        visit(&mut shell, url, "Media");
        let key = active(&shell);
        let (media_seq, _) = leave(&mut shell, key);
        let text = json!({ "playing": true, "title": "", "pip": pip }).to_string();
        shell.event(key, "mediaState", &json!({ "seq": media_seq, "url": url, "text": text }), 3);
        key
    };
    let video = left_playing("https://video.test/", true);
    let other = left_playing("https://other.test/", true);
    let polled = shell.poll_media();
    assert!(polled.iter().all(|e| !matches!(e, Effect::Command(k, ..) if *k == other)), "a video in Picture in Picture beside it is not");
    let answer = |shell: &mut TestShell, seq: u64, pip: bool| {
        let text = json!({ "playing": true, "title": "", "pip": pip, "back": true }).to_string();
        shell.event(video, "mediaState", &json!({ "seq": seq, "url": "https://video.test/", "text": text }), 3);
    };
    answer(&mut shell, seq(command(&polled, "readMedia").unwrap()), false);
    assert_eq!(active(&shell), video, "back in its page, its tab shows");

    let (media_seq, _) = leave(&mut shell, video);
    answer(&mut shell, media_seq, true);
    let polled = seq(command(&shell.poll_media(), "readMedia").unwrap());
    answer(&mut shell, polled, false);
    assert_ne!(active(&shell), video, "at most once a minute");
}

#[test]
fn a_page_in_another_language_is_offered_translation_on_the_device() {
    let (_dir, mut shell) = open();
    shell.translation.available = true;
    let finished = visit(&mut shell, "https://de.test/", "Seite");
    let key = active(&shell);
    let asked = command(&finished, "translationStep").expect("the page is asked for its language").clone();
    assert_eq!(asked["step"], "language");
    shell.event(key, "translationStep", &json!({ "seq": seq(&asked), "url": "https://de.test/", "text": "de-DE" }), 3);
    assert_eq!(shell.translation_action(), Some("Translate"));

    let read = shell.take_translation_action();
    let args = command(&read, "translationStep").expect("the page's text is read").clone();
    assert_eq!(args["step"], "read");
    let batch = shell.event(key, "translationStep", &json!({ "seq": seq(&args), "url": "https://de.test/", "text": r#"["Hallo"]"# }), 4);
    assert!(matches!(&batch[..], [Effect::Translate { start: 0, texts, source, .. }] if texts == &["Hallo"] && source == "de"));
    let written = shell.translated(key, "https://de.test/", 0, Ok(vec!["Hello".into()]));
    assert_eq!(command(&written, "translationStep"), Some(&json!({ "step": "write", "start": 0, "texts": ["Hello"] })));
    assert_eq!(shell.translation_action(), Some("Show Original"));
    assert!(command(&shell.take_translation_action(), "reload").is_some());

    assert!(command(&visit(&mut shell, "https://de.test/other", "Andere"), "translationStep").is_none(), "offered once per host");
    shell.set_default_level(shield::ShieldLevel::Lockdown);
    assert!(command(&visit(&mut shell, "https://fr.test/", "Page"), "translationStep").is_none(), "never under Lockdown");
}

#[test]
fn closing_the_private_space_forgets_its_translation_offers() {
    let (_dir, mut shell) = open();
    shell.translation.available = true;
    shell.enter_private();
    let asked = command(&visit(&mut shell, "https://de.test/", "Seite"), "translationStep").expect("a private page is asked too").clone();
    shell.event(active(&shell), "translationStep", &json!({ "seq": seq(&asked), "url": "https://de.test/", "text": "de" }), 3);
    assert_eq!(shell.translation_action(), Some("Translate"));
    shell.close_private();
    assert_eq!(shell.translation_action(), None);
    shell.enter_private();
    assert!(command(&visit(&mut shell, "https://de.test/", "Seite"), "translationStep").is_some(), "the next private space starts with no offers");
}

#[test]
fn snippets_expand_in_the_address_bar_and_insert_only_on_request() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://form.test/", "Form");
    let key = active(&shell);
    let profile = shell.model.profile().unwrap().1;
    shell.core.disk.save_snippet(profile, "sig", "Best,\nAda").unwrap();
    shell.snippets_changed();
    assert_eq!(shell.expand_snippet("hi ;sig").as_deref(), Some("hi Best, Ada"));
    assert_eq!(shell.expand_snippet("hi;sig"), None);

    assert!(shell.insert_snippet("x").is_empty(), "only from an opened list");
    assert_eq!(shell.snippet_target(), Some(key));
    let typed = shell.insert_snippet("Best,\nAda");
    let args = command(&typed, "insertText").unwrap().clone();
    assert_eq!(args["text"], "Best,\nAda");
    shell.event(key, "textInserted", &json!({ "seq": seq(&args) + 1, "inserted": false }), 3);
    assert!(shell.inserting.is_some(), "another request's answer is dropped");
    shell.event(key, "textInserted", &json!({ "seq": seq(&args), "inserted": false }), 3);
    assert_eq!(shell.notice.as_deref(), Some(browser_core::snippets::NO_FIELD_TOUCH));

    shell.snippet_target();
    visit(&mut shell, "https://elsewhere.test/", "Elsewhere");
    assert!(shell.insert_snippet("secret").is_empty(), "nothing is typed into a page the list was not opened on");
    assert_eq!(shell.notice.as_deref(), Some(browser_core::snippets::PAGE_CHANGED));

    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    assert_eq!(shell.snippet_target(), None);
    assert!(shell.insert_snippet("x").is_empty());
    assert_eq!(shell.notice.as_deref(), Some(browser_core::snippets::NO_INSERT));
    shell.enter_private();
    assert!(shell.snippets().is_empty(), "a private space has no snippets on disk");
}

#[test]
fn notes_save_in_the_profile_and_never_in_a_private_space() {
    let (_dir, mut shell) = open();
    let profile = shell.model.profile().unwrap().1;
    let draft = browser_core::notes::Draft { id: None, title: "Trip".into(), body: "Reef".into() };
    draft.save(&shell.core.disk, profile).unwrap();
    assert_eq!(browser_core::notes::rows(&shell.core.disk.notes(profile).unwrap(), "reef")[0].title, "Trip");
    shell.enter_private();
    let (private, id) = shell.model.profile().unwrap();
    assert!(private);
    assert!(draft.save(shell.core.store(true), id).is_err(), "a private space writes no note");
    assert!(shell.core.store(true).notes(id).unwrap().is_empty());
}

#[test]
fn private_spaces_never_send_or_keep_zaps() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    shell.pick();
    let seq = shell.picking.unwrap().1;
    shell.event(active(&shell), "picked", &json!({ "seq": seq, "url": "https://a.test/", "selector": "#ad" }), 3);
    shell.enter_private();
    visit(&mut shell, "https://a.test/", "A");
    assert!(shell.pick().is_empty());
    assert!(shell.views()[0].zaps.is_empty());
}

#[test]
fn the_reader_probes_after_a_load_and_parses_only_the_current_pages_article() {
    let (_dir, mut shell) = open();
    let effects = visit(&mut shell, "https://a.test/story", "Story");
    let probe = command(&effects, "readArticle").unwrap().clone();
    assert_eq!(probe["probe"], json!(true));
    let key = active(&shell);
    shell.event(key, "article", &json!({ "seq": seq(&probe), "url": "https://a.test/other", "text": "1" }), 3);
    assert!(!shell.active_page().unwrap().article, "an answer for another page is dropped");
    let effects = visit(&mut shell, "https://a.test/story", "Story");
    let probe = command(&effects, "readArticle").unwrap().clone();
    shell.event(key, "article", &json!({ "seq": seq(&probe), "url": "https://a.test/story", "text": "1" }), 3);
    assert!(shell.active_page().unwrap().article);

    let open = shell.open_reader();
    let args = command(&open, "readArticle").unwrap().clone();
    assert_eq!(args["probe"], json!(false));
    let article = json!({ "t": "Story", "b": "Ann", "p": [["h", "Part"], ["p", "Words"]] }).to_string();
    shell.event(key, "article", &json!({ "seq": seq(&args), "url": "https://a.test/story", "text": article }), 3);
    let reader = shell.reader.clone().unwrap();
    assert_eq!(reader.article.title, "Story");
    assert_eq!(reader.spoken(), "Story\n\nPart\n\nWords");
    shell.event(key, "article", &json!({ "seq": seq(&args), "url": "https://a.test/story", "text": article }), 3);
    let again = shell.open_reader();
    let args = command(&again, "readArticle").unwrap().clone();
    shell.reader = None;
    shell.event(key, "article", &json!({ "seq": seq(&args), "url": "https://a.test/story", "text": "{" }), 3);
    assert!(shell.reader.is_none());
    assert_eq!(shell.notice.as_deref(), Some("This page has no article to read."));
    shell.reader = Some(reader);
    shell.event(key, "committed", &json!({ "url": "https://a.test/next", "title": "", "canGoBack": true, "canGoForward": false }), 4);
    assert!(shell.reader.is_none(), "a navigation closes the reader");
}

#[test]
fn view_source_shows_the_current_pages_markup_until_the_page_changes() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    let args = command(&shell.view_source(), "readSource").unwrap().clone();
    shell.event(key, "pageSource", &json!({ "seq": seq(&args), "url": "https://a.test/", "text": "" }), 3);
    assert!(shell.source.is_none());
    assert_eq!(shell.notice.as_deref(), Some("Tarn can't read this page's source."));
    let args = command(&shell.view_source(), "readSource").unwrap().clone();
    shell.event(key, "pageSource", &json!({ "seq": seq(&args), "url": "https://a.test/", "text": "<html></html>" }), 3);
    assert_eq!(shell.source, Some((key, "<html></html>".to_owned())));
    assert!(shell.view_source().is_empty() && shell.source.is_none(), "View Page Source again shows the page");
    let args = command(&shell.view_source(), "readSource").unwrap().clone();
    shell.event(key, "pageSource", &json!({ "seq": seq(&args), "url": "https://a.test/", "text": "<html></html>" }), 3);
    shell.event(key, "committed", &json!({ "url": "https://a.test/next", "title": "", "canGoBack": true, "canGoForward": false }), 4);
    assert!(shell.source.is_none(), "leaving the page closes its source");
}

struct PageWorld(Memory);

impl Platform for PageWorld {
    type Device = mobile_core::device::Recorder;

    fn store_id(&self) -> String {
        self.0.store_id()
    }

    fn page_world_scripts() -> bool {
        true
    }
}

impl browser_core::WebsiteData for PageWorld {
    type RuleLists = ();

    fn persistent(uuid: &str, own: &str, sink: std::rc::Rc<dyn Fn(engine::Event)>) -> Option<Self> {
        Memory::persistent(uuid, own, sink).map(PageWorld)
    }

    fn ephemeral(sink: std::rc::Rc<dyn Fn(engine::Event)>) -> Option<Self> {
        Memory::ephemeral(sink).map(PageWorld)
    }

    fn wipe_persistent(_: &str) {}

    fn import_cookies(&self, cookies: Vec<engine::cookies::Cookie>, now: i64, done: Box<dyn FnOnce(usize, usize)>) {
        self.0.import_cookies(cookies, now, done);
    }
}

#[test]
fn page_world_platforms_run_no_script_a_page_did_not_ask_for() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<PageWorld>::open(dir.path());
    let key = shell.model.active.unwrap();
    shell.navigate("https://a.test/story");
    let page = json!({ "url": "https://a.test/story", "title": "Story", "canGoBack": false, "canGoForward": false });
    shell.event(key, "committed", &page, 1);
    assert!(shell.event(key, "finished", &page, 2).is_empty(), "no probe after a load");
    assert!(shell.offers_reader(), "the reader is offered without a probe");
    assert_eq!(command(&shell.open_reader(), "readArticle").unwrap()["probe"], json!(false));
}

#[test]
fn site_scripts_reach_the_component_only_while_both_switches_are_on_and_never_in_private_spaces() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    assert!(shell.save_site_script("document.title = 'x'"));
    assert_eq!(shell.site_script().map(|s| s.enabled), Some(false), "a new script starts switched off");
    shell.set_site_script_enabled("a.test", true);
    assert_eq!(shell.views()[0].site_scripts, json!({}), "site scripts are off in Settings by default");
    let first = shell.views()[0].load.clone().unwrap().seq;
    shell.set_setting_on(browser_core::settings::SITE_SCRIPTS, true);
    assert_eq!(shell.views()[0].site_scripts, json!({ "a.test": "document.title = 'x'" }));
    assert!(shell.views()[0].load.clone().unwrap().seq > first, "the host's tab loads again with the script");
    shell.set_site_script_enabled("a.test", false);
    assert_eq!(shell.views()[0].site_scripts, json!({}));
    assert!(!shell.save_site_script(&"a".repeat(64 * 1024 + 1)));
    visit(&mut shell, "https://b.test/", "B");
    shell.set_site_script_enabled("a.test", true);
    assert!(shell.site_script().is_none(), "the confirmed host's script switches, not the open tab's");
    assert!(shell.store().site_script_for(shell.profile_id().unwrap(), "a.test").unwrap().unwrap().enabled);
    shell.enter_private();
    visit(&mut shell, "https://a.test/", "A");
    assert!(shell.site_script().is_none() && !shell.save_site_script("alert(1)"));
    assert!(shell.views().iter().all(|v| v.site_scripts == json!({})), "never in a private space");
}

#[test]
fn search_shortcuts_are_off_until_switched_on_and_work_in_private_spaces() {
    let (_dir, mut shell) = open();
    let shown = |shell: &TestShell| shell.active_page().map(|p| p.url.clone());
    assert!(!shell.search_shortcuts());
    shell.navigate_typed("!yt cats");
    assert_eq!(shown(&shell).as_deref(), Some("https://duckduckgo.com/?q=%21yt+cats"));
    shell.set_setting_on(browser_core::settings::SEARCH_SHORTCUTS, true);
    shell.navigate("notes !yt");
    assert_eq!(shown(&shell).as_deref(), Some("https://duckduckgo.com/?q=notes+%21yt"), "bookmark and history rows ignore shortcuts");
    shell.navigate_typed("!yt cats");
    assert_eq!(shown(&shell).as_deref(), Some("https://www.youtube.com/results?search_query=cats"));
    shell.enter_private();
    shell.navigate_typed("cats !w");
    assert_eq!(shown(&shell).as_deref(), Some("https://en.wikipedia.org/w/index.php?search=cats"));
}

#[test]
fn page_text_is_kept_only_when_switched_on_and_never_in_private_spaces() {
    let (_dir, mut shell) = open();
    let effects = visit(&mut shell, "https://a.test/", "A");
    assert!(command(&effects, "readText").is_none());
    shell.set_setting_on(HISTORY_TEXT, true);
    let effects = visit(&mut shell, "https://a.test/", "A");
    let args = command(&effects, "readText").unwrap().clone();
    assert_eq!(args["maxChars"], json!(store::MAX_HISTORY_TEXT));
    shell.event(active(&shell), "pageText", &json!({ "seq": seq(&args), "url": "https://a.test/", "text": "quokka marsupial" }), 3);
    assert_eq!(shell.search_history("quokka").len(), 1);
    assert!(shell.filter_history("quokka").is_empty(), "typing filters titles and addresses; the text search follows a pause");
    assert!(shell.search_history("qu").is_empty(), "the text search starts at three characters");
    shell.set_setting_on(HISTORY_TEXT, false);
    assert!(shell.search_history("quokka").is_empty(), "switching off forgets the text");

    shell.set_setting_on(HISTORY_TEXT, true);
    shell.enter_private();
    let effects = visit(&mut shell, "https://a.test/", "A");
    assert!(command(&effects, "readText").is_none());
}

#[test]
fn find_in_tabs_lists_names_at_once_and_text_rows_above_them() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "Quokka facts");
    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "Other");
    let effects = shell.find_in_tabs("quokka");
    assert_eq!(effects.len(), 2, "every live tab with a page searches");
    let rows = &shell.find_tabs.rows;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].snippet.is_none());
    let seq = shell.find_tabs.seq;
    let b = active(&shell);
    shell.event(b, "textFound", &json!({ "seq": seq, "url": "https://b.test/", "snippets": ["a quokka here"] }), 3);
    shell.event(b, "textFound", &json!({ "seq": seq, "url": "https://b.test/", "snippets": [], "matched": 4 }), 3);
    shell.event(b, "textFound", &json!({ "seq": seq - 1, "url": "https://b.test/", "snippets": ["late"] }), 3);
    let rows = &shell.find_tabs.rows;
    assert_eq!(rows[0].snippet.as_deref(), Some("a quokka here"));
    assert_eq!(rows[1].snippet.as_deref(), Some("4 matches on this page"));
    assert_eq!(rows.len(), 3);
}

#[test]
fn shield_events_count_once_per_page_and_skip_local_popups() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    for _ in 0..3 {
        shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://a.test/" }), 3);
    }
    shell.event(key, "shielded", &json!({ "kind": "popup", "url": "http://localhost/" }), 3);
    shell.event(key, "shielded", &json!({ "kind": "popup", "url": "https://a.test/" }), 3);
    shell.event(key, "shielded", &json!({ "kind": "local_network", "url": "https://a.test/" }), 3);
    let id = shell.profile_id().unwrap();
    let week = shell.store().shield_week(id).unwrap();
    let sum = |f: fn(&store::ShieldDay) -> i64| week.iter().map(f).sum::<i64>();
    assert_eq!((sum(|d| d.https_upgrades), sum(|d| d.popups_blocked), sum(|d| d.local_blocked)), (1, 1, 1));
    visit(&mut shell, "https://a.test/2", "A");
    shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://a.test/" }), 3);
    assert_eq!(shell.store().shield_week(id).unwrap().iter().map(|d| d.https_upgrades).sum::<i64>(), 2);
}

#[test]
fn the_shield_chip_counts_what_shield_stopped_on_the_open_site() {
    let (_dir, mut shell) = open();
    assert_eq!(shell.site_shield_total(), 0, "no page, no count");
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://a.test/" }), 3);
    shell.event(key, "shielded", &json!({ "kind": "local_network", "url": "https://a.test/" }), 3);
    assert_eq!(shell.site_shield_total(), 2);
    visit(&mut shell, "https://b.test/", "B");
    assert_eq!(shell.site_shield_total(), 0, "another site has its own count");
}

#[test]
fn a_burner_tab_has_its_own_store_keeps_no_records_and_is_released_when_burned() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let normal = shell.views()[0].profile.clone();
    shell.open_burner();
    assert!(shell.in_burner());
    let burner = shell.views()[0].profile.clone();
    assert!(burner.starts_with("burner:"), "{burner}");
    shell.enter_private();
    let private = shell.views()[0].profile.clone();
    assert!(!shell.in_burner(), "leaving the burner burns it");
    assert!(shell.core.profiles.borrow().values().all(|rt| !burner.ends_with(rt.data().store_id().trim_start_matches("private:"))), "its store is released");
    assert_ne!(burner.trim_start_matches("burner:"), private.trim_start_matches("private:"));
    shell.close_private();

    shell.open_burner();
    let second = shell.views()[0].profile.clone();
    assert_ne!(second, burner, "every burner gets a new store");
    let effects = visit(&mut shell, "https://burned.test/", "Burned");
    assert!(command(&effects, "readIconLinks").is_none(), "a burner asks for no site icon");
    let burned = shell.model.profile().unwrap();
    assert!(shell.icons.find(&burned, "burned.test").is_none(), "a burner keeps no site icon, not even in memory");
    shell.event(active(&shell), "download", &json!({ "id": "1", "state": "finished", "name": "x.txt", "path": "/x" }), 3);
    shell.close_tab(active(&shell));
    assert!(!shell.in_burner());
    assert_eq!(shell.views()[0].profile, normal, "closing the burner tab returns to the space it came from");
    assert!(shell.history().iter().all(|h| h.url != "https://burned.test/"));
    assert!(shell.downloads().is_empty());
    assert!(shell.spaces().iter().all(|s| !s.burner));
    assert!(shell.icons.find(&burned, "burned.test").is_none(), "burning forgets the burner's icons");
}

#[test]
fn closing_the_private_space_returns_to_the_space_it_was_entered_from() {
    let (_dir, mut shell) = open();
    add_space(&mut shell, "Work");
    let work = shell.model.current_space().unwrap().space.id;
    shell.enter_private();
    assert!(shell.model.private());
    shell.close_private();
    assert_eq!(shell.model.current_space().map(|s| (s.private, s.space.id)), Some((false, work)));
}

#[test]
fn a_burner_keeps_one_tab_and_leaves_nothing_to_reopen() {
    let (_dir, mut shell) = open();
    shell.open_burner();
    visit(&mut shell, "https://burned.test/", "Burned");
    let key = active(&shell);
    assert_eq!(shell.new_tab(Some("https://next.test/")), Some(key), "new tabs load in the burner's own tab");
    assert_eq!(shell.tab_count(), 1);
    shell.close_duplicates();
    shell.close_private();
    assert!(!shell.reopen_closed(), "nothing of the burner is left to reopen");
}

#[test]
fn downloads_outlive_their_tab_and_reach_history() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "1", "state": "started", "name": "a.zip", "pausable": true }), 3);
    shell.event(key, "download", &json!({ "id": "1", "state": "paused", "done": 5 }), 3);
    let other = shell.new_tab(None).unwrap();
    shell.close_tab(key);
    assert_eq!(shell.transfers.len(), 1, "closing the tab keeps its download");
    let resume = shell.transfer_command("1", "downloadResume", false);
    assert_eq!(resume, vec![Effect::Command(other, "downloadResume", json!({ "id": "1" }))], "commands go through a view still shown");
    assert!(add_profile(&mut shell, "Other"));
    shell.event(key, "download", &json!({ "id": "1", "state": "finished", "name": "a.zip", "path": "/a.zip" }), 4);
    assert!(shell.transfers.is_empty());
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("a.zip")));
    assert!(shell.downloads().is_empty(), "not kept in the profile shown when it ended");
    shell.choose_space(0, 5);
    assert_eq!(shell.downloads().iter().map(|d| d.url.as_str()).collect::<Vec<_>>(), ["a.zip"], "kept in the profile it started in");
    let unknown = TabKey { private: false, id: 9_999 };
    shell.event(unknown, "download", &json!({ "id": "2", "state": "failed", "name": "b.zip", "message": "gone" }), 6);
    assert_eq!(shell.downloads().len(), 2, "an event from a view the shell no longer knows is still kept");
    let refused = engine::nav_policy::FRAME_DOWNLOAD_BLOCKED;
    shell.event(unknown, "download", &json!({ "id": "", "state": "failed", "message": refused }), 7);
    assert!(shell.notices_behind().iter().any(|(text, _)| text == refused), "a refused one is told as it is");
    assert_eq!(shell.downloads().len(), 2, "and not listed");
    shell.event(unknown, "download", &json!({ "id": "3", "state": "failed", "name": "plan.zip", "local": true }), 8);
    assert!(
        shell.notices_behind().iter().map(|n| n.0.as_str()).chain(shell.notice.as_deref()).any(|text| text == "Tarn cannot show plan.zip"),
        "a file of the device was never a download"
    );
    assert_eq!(shell.downloads().len(), 2, "nor is it listed as one");
}

#[test]
fn a_popup_that_only_downloaded_or_closed_itself_goes_back_to_its_opener() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let opener = active(&shell);
    shell.new_tab(Some("https://b.test/")).unwrap();
    shell.activate(opener);
    for event in ["onlyDownloaded", "closed"] {
        shell.event(opener, "popup", &json!({ "url": "https://a.test/a.zip", "page": true }), 3);
        let popup = active(&shell);
        assert_ne!(popup, opener);
        shell.event(popup, "download", &json!({ "id": event, "state": "started", "name": "a.zip" }), 3);
        shell.event(popup, event, &Value::Null, 3);
        assert!(shell.model.tab(popup).is_none(), "{event}");
        assert_eq!(shell.model.active, Some(opener), "{event}");
        assert!(shell.notice.as_deref().is_some_and(|n| n.contains("a.zip")), "{event}: the download is still announced");
    }
    assert_eq!(shell.transfers.len(), 2);
    shell.event(opener, "onlyDownloaded", &Value::Null, 4);
    assert!(shell.model.tab(opener).is_some(), "a tab the user opened stays");
}

#[test]
fn a_popup_over_the_limit_says_so() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    shell.event(active(&shell), "blocked", &json!({ "url": "", "reason": "popup_limit", "popup": true }), 3);
    assert_eq!(shell.notice, Some(engine::nav_policy::popup_blocked_notice(None)));
}

#[test]
fn a_finished_download_that_can_run_code_warns() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "1", "state": "finished", "name": "a.zip", "path": "/a.zip" }), 3);
    assert_eq!(shell.notice_tone(), Tone::Success);
    assert!(!shell.notice_held(), "a harmless download gives way");
    shell.event(key, "download", &json!({ "id": "2", "state": "finished", "name": "tool.exe", "path": "/tool.exe" }), 3);
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("can run code") && n.contains("tool.exe")));
    assert_eq!(shell.notice_tone(), Tone::Warning);
    assert!(shell.notice_held(), "the warning waits until dismissed");
    shell.dismiss_notice();
    assert!(shell.notice.is_none());
}

#[test]
fn a_download_warning_shows_on_any_tab_in_front_and_a_harmless_notice_only_on_its_own() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "1", "state": "finished", "name": "tool.exe", "path": "/tool.exe" }), 3);
    assert!(shell.is_download_notice() && shell.notice_held());
    let other = shell.new_tab(Some("https://b.test/")).unwrap();
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("tool.exe")), "a warning follows the tab in front");
    shell.close_tab(key);
    shell.dismiss_notice();
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("tool.exe")), "and outlives the tab it came from");
    shell.dismiss_notice();
    assert!(shell.notice.is_none());
    shell.event(other, "download", &json!({ "id": "2", "state": "started", "name": "b.zip" }), 4);
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("b.zip")));
    let third = shell.new_tab(Some("https://c.test/")).unwrap();
    assert!(shell.notice.is_none(), "a harmless notice stays with its tab");
    shell.close_tab(other);
    shell.dismiss_notice();
    assert_eq!(shell.model.active, Some(third));
    assert!(shell.notice.as_deref().is_none_or(|n| !n.contains("b.zip")), "and goes with it");
}

#[test]
fn a_private_download_warning_stays_in_the_private_space() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let normal = active(&shell);
    shell.enter_private();
    visit(&mut shell, "https://p.test/", "P");
    let private = active(&shell);
    shell.event(private, "download", &json!({ "id": "1", "state": "finished", "name": "secret.exe", "path": "/secret.exe" }), 3);
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("secret.exe")));
    shell.switch_space(0);
    assert_eq!(shell.model.active, Some(normal));
    assert!(shell.notice.as_deref().is_none_or(|n| !n.contains("secret.exe")), "a private warning is not shown in the normal space");
    shell.enter_private();
    assert_eq!(shell.model.active, Some(private));
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("secret.exe")), "and is still there back in the private space");
}

#[test]
fn a_private_download_leaves_no_record_in_a_later_private_space() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let normal = active(&shell);
    shell.event(normal, "download", &json!({ "id": "1", "state": "started", "name": "a.zip" }), 3);
    shell.enter_private();
    let private = active(&shell);
    shell.event(private, "download", &json!({ "id": "2", "state": "started", "name": "secret.zip" }), 3);
    let listed = |shell: &TestShell| shell.listed_transfers().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(listed(&shell), ["secret.zip"]);
    let before = shell.model.profile();
    shell.switch_space(0);
    assert_eq!(listed(&shell), ["a.zip"], "an ordinary space never lists a private download");
    shell.close_private();
    let running = |shell: &TestShell| shell.transfers.iter().map(|t| (t.name.clone(), t.done)).collect::<Vec<_>>();
    assert_eq!(running(&shell), [("a.zip".into(), 0), ("secret.zip".into(), 0)], "no engine was told to stop it");
    shell.enter_private();
    let again = active(&shell);
    assert_eq!(shell.model.profile(), before, "a later session takes the profile's id again");
    assert!(listed(&shell).is_empty());
    shell.event(again, "download", &json!({ "id": "2", "state": "progress", "done": 7 }), 4);
    assert_eq!(running(&shell), [("a.zip".into(), 0), ("secret.zip".into(), 7)]);
    shell.event(again, "download", &json!({ "id": "2", "state": "finished", "name": "secret.zip", "path": "/secret.zip" }), 4);
    assert_eq!(running(&shell), [("a.zip".into(), 0)]);
    assert!(shell.downloads().is_empty() && listed(&shell).is_empty());
    shell.switch_space(0);
    let front = active(&shell);
    shell.event(front, "download", &json!({ "id": "1", "state": "finished", "name": "a.zip", "path": "/a.zip" }), 5);
    assert_eq!(shell.downloads().iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["/a.zip"]);
}

#[test]
fn a_download_goes_on_while_its_profile_takes_another_store() {
    for private in [true, false] {
        let (_dir, mut shell) = open();
        if private {
            shell.enter_private();
        } else {
            shell.set_default_level(ShieldLevel::Lockdown);
        }
        let key = active(&shell);
        shell.event(key, "download", &json!({ "id": "1", "state": "started", "name": "a.zip" }), 3);
        let store = |shell: &TestShell| shell.profile_props().unwrap().profile;
        let mut before = store(&shell);
        for swap in [|s: &mut TestShell| s.clear_data(), |s: &mut TestShell| assert!(s.set_default_level(ShieldLevel::Standard))] {
            swap(&mut shell);
            assert_ne!(std::mem::replace(&mut before, store(&shell)), store(&shell));
            assert_eq!(shell.listed_transfers().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["a.zip"], "private: {private}");
        }
        shell.event(key, "download", &json!({ "id": "1", "state": "finished", "name": "a.zip", "path": "/a.zip" }), 4);
        assert!(shell.transfers.is_empty());
        assert_eq!(shell.downloads().len(), 1, "private: {private}");
    }
}

#[test]
fn clearing_the_downloads_list_keeps_running_downloads() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "1", "state": "finished", "name": "a.zip", "path": "/a.zip" }), 3);
    shell.event(key, "download", &json!({ "id": "2", "state": "started", "name": "b.pdf", "pausable": true }), 3);
    assert_eq!(shell.downloads().len(), 1);
    shell.clear_downloads();
    assert!(shell.downloads().is_empty());
    assert_eq!(shell.transfers.len(), 1, "a download still saving stays");
    assert!(shell.can_restore_downloads());
    shell.restore_downloads();
    assert_eq!(shell.downloads().iter().map(|d| d.url.as_str()).collect::<Vec<_>>(), ["a.zip"], "Undo puts the cleared list back");
    shell.event(key, "download", &json!({ "id": "2", "state": "progress", "done": 1, "path": "/b.pdf" }), 4);
    shell.transfer_command("2", "downloadCancel", false);
    let cancelled = shell.downloads().into_iter().find(|d| d.url == "b.pdf").map(|d| (d.state, d.started_at, d.path));
    assert_eq!(cancelled, Some(("cancelled".to_owned(), 3, "/b.pdf".to_owned())), "a cancelled download is listed from when it started");
}

#[test]
fn a_download_warning_waits_until_dismissed() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "1", "state": "failed", "name": "a.zip", "message": "gone" }), 3);
    shell.event(key, "download", &json!({ "id": "2", "state": "started", "name": "b.zip" }), 3);
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("a.zip")), "a harmless notice does not replace a warning");
    assert!(shell.notice_held());
    shell.dismiss_notice();
    assert!(shell.notice.as_deref().is_some_and(|n| n.contains("b.zip")));
    assert!(!shell.notice_held());
    shell.dismiss_notice();
    assert_eq!(shell.notice, None);
}

#[test]
fn tabs_move_between_spaces_of_one_profile() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    add_space(&mut shell, "Work");
    let work = shell.model.space_ix;
    shell.choose_space(0, 1);
    let targets = shell.move_targets(key);
    assert_eq!(targets, vec![(work, "Work".to_owned())]);
    assert!(shell.move_tab(key, work));
    shell.choose_space(work, 2);
    assert!(shell.model.tabs.iter().any(|t| t.url == "https://a.test/"));
}

fn link_not_shown_yet(shell: &mut TestShell) -> TabKey {
    visit(shell, "https://a.test/", "A");
    shell.event(active(shell), "popup", &json!({ "url": "https://b.test/x", "link": true }), 3);
    active(shell)
}

fn active_load(shell: &TestShell) -> (String, Option<String>) {
    let load = shell.views().into_iter().find(|v| Some(v.key) == shell.model.active).unwrap().load.unwrap();
    (load.url, load.opener)
}

#[test]
fn an_address_a_tab_has_not_shown_yet_stays_the_link_it_was_opened_as() {
    let link = ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned()));
    let (_dir, mut shell) = open();
    let key = link_not_shown_yet(&mut shell);
    shell.run_tab_command(key, Command::Duplicate);
    assert_ne!(active(&shell), key);
    assert_eq!(active_load(&shell), link, "duplicated");
    assert_eq!(shell.model.active_tab().unwrap().url, "");
    shell.reload_hung();
    assert_eq!(active_load(&shell), link, "loaded in a new view");

    shell.run_tab_command(key, Command::TogglePin);
    shell.run_tab_command(key, Command::SetPinnedUrl);
    assert_ne!(shell.model.tab(key).unwrap().pinned_url.as_deref(), Some("https://b.test/x"), "not kept as the tab's own page");

    let copy = active(&shell);
    shell.event(copy, "committed", &json!({ "url": "https://b.test/x", "title": "B" }), 4);
    shell.run_tab_command(copy, Command::Duplicate);
    assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), None), "a page the tab has shown opens as before");
}

#[test]
fn a_link_not_shown_yet_beside_itself_in_a_split_stays_a_link() {
    let (_dir, mut shell) = open();
    let first = active(&shell);
    let key = link_not_shown_yet(&mut shell);
    shell.close_many(&[first]);
    shell.set_wide(true);
    shell.split_with(key);
    assert_ne!(active(&shell), key);
    assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned())));
}

#[test]
fn a_link_not_shown_yet_moves_to_another_space_with_its_page() {
    let (_dir, mut shell) = open();
    add_space(&mut shell, "Work");
    let work = shell.model.space_ix;
    shell.choose_space(0, 1);
    let key = link_not_shown_yet(&mut shell);
    assert!(shell.move_tab(key, work));
    shell.choose_space(work, 2);
    assert_eq!(shell.model.tab(key).unwrap().url, "");
    shell.activate(key);
    assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned())));
}

fn trust(shell: &mut TestShell) {
    shell.set_cert_step(browser_core::cert_error::Step::Confirm);
    let (at, cert) = shell.begin_cert_trust().unwrap();
    shell.end_cert_trust(at, &cert, true);
}

#[test]
fn a_link_that_did_not_open_keeps_its_page_when_the_user_goes_on() {
    let error = json!({ "url": "https://b.test/x", "problem": "untrusted", "chain": ["3082"] });
    let link = ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned()));
    for engine_page in [false, true] {
        let (_dir, mut shell) = open();
        visit(&mut shell, "https://a.test/", "A");
        let key = active(&shell);
        shell.event(key, "certificate_error", &error, 3);
        if engine_page {
            shell.event(key, "committed", &json!({ "url": "https://b.test/x", "title": "" }), 3);
        }
        trust(&mut shell);
        assert_eq!(active_load(&shell), link, "in its page's own tab");
        shell.event(key, "certificate_error", &json!({ "url": "https://c.test/", "problem": "untrusted", "chain": ["3083"] }), 4);
        trust(&mut shell);
        assert_eq!(active_load(&shell), ("https://c.test/".to_owned(), link.1.clone()), "and where it redirected");

        let key = link_not_shown_yet(&mut shell);
        shell.event(key, "certificate_error", &error, 5);
        trust(&mut shell);
        assert_eq!(active_load(&shell), link, "in a tab of its own");

        shell.navigate("https://b.test/x");
        shell.event(key, "certificate_error", &error, 6);
        trust(&mut shell);
        assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), None), "the user's own address");
    }
}

#[test]
fn a_failed_link_reopened_copied_or_past_its_warning_keeps_its_page() {
    let from = Some("https://a.test/".to_owned());
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "failed", &json!({ "url": "https://b.test/x", "message": "offline", "errorPage": true }), 3);
    shell.run_tab_command(key, Command::Duplicate);
    assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), from.clone()));
    shell.close_many(&[key]);
    assert!(shell.reopen_closed());
    assert_ne!(active_load(&shell).0, "https://b.test/x", "the page the tab showed comes back, not what failed");

    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "blocked", &json!({ "url": "https://evil.test/x", "reason": "listed", "category": "malware" }), 4);
    shell.warning_shown = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5)).unwrap();
    shell.visit_anyway();
    assert_eq!(active_load(&shell), ("https://evil.test/x".to_owned(), from.clone()));

    visit(&mut shell, "https://a.test/", "A");
    let failed = json!({ "url": "https://plain.test/x", "message": "net::ERR_CONNECTION_REFUSED" });
    assert!(shell.set_default_level(shield::ShieldLevel::Lockdown));
    shell.event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "http://plain.test/x" }), 5);
    shell.event(key, "failed", &failed, 5);
    shell.try_https();
    assert_eq!(active_load(&shell), ("https://plain.test/x".to_owned(), from));
}

#[test]
fn reloading_a_link_not_shown_yet_loads_it_as_that_link() {
    let link = ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned()));
    let (_dir, mut shell) = open();
    let key = link_not_shown_yet(&mut shell);
    assert_eq!(shell.event(key, "pullReload", &Value::Null, 4), []);
    assert_eq!(active_load(&shell), link);
    shell.event(key, "failed", &json!({ "url": "https://b.test/x", "message": "offline", "errorPage": true }), 5);
    shell.event(key, "committed", &json!({ "url": "https://b.test/x", "title": "" }), 5);
    assert_eq!(shell.reload_active("reload"), []);
    assert_eq!(active_load(&shell), link, "the engine's error page is not that page");
    shell.event(key, "committed", &json!({ "url": "https://b.test/x", "title": "B" }), 7);
    assert_eq!(shell.reload_active("reload"), [Effect::Command(key, "reload", Value::Null)]);
}

#[test]
fn retrying_an_address_that_failed_loads_it_as_it_was_opened() {
    for engine_page in [false, true] {
        let failed = json!({ "url": "https://b.test/x", "message": "offline", "errorPage": engine_page });
        let (_dir, mut shell) = open();
        visit(&mut shell, "https://a.test/", "A");
        let key = active(&shell);
        shell.event(key, "failed", &failed, 3);
        assert_eq!(shell.reload_active("reload"), []);
        assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned())), "a link of the page");
        shell.event(key, "failed", &failed, 4);
        assert_eq!(shell.reload_active("reload"), []);
        assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), Some("https://a.test/".to_owned())), "and once more");
    }
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    shell.navigate("https://b.test/x");
    let key = active(&shell);
    shell.event(key, "failed", &json!({ "url": "https://b.test/x", "message": "offline" }), 3);
    assert_eq!(shell.reload_active("reload"), []);
    assert_eq!(active_load(&shell), ("https://b.test/x".to_owned(), None), "the user's own address, not the page before it");
}

#[test]
fn a_closed_link_whose_page_failed_saves_no_address() {
    let (_dir, mut shell) = open();
    let key = link_not_shown_yet(&mut shell);
    shell.event(key, "failed", &json!({ "url": "https://b.test/x", "message": "offline", "errorPage": true }), 4);
    shell.event(key, "committed", &json!({ "url": "https://b.test/x", "title": "" }), 4);
    shell.close_tab(key);
    assert!(shell.reopen_closed());
    assert_eq!(shell.model.active_tab().unwrap().url, "");
}

#[test]
fn schedules_switch_spaces_unless_switched_by_hand_within_the_hour() {
    let (_dir, mut shell) = open();
    add_space(&mut shell, "Work");
    let work = shell.model.space_ix;
    let mut draft = shell.space_draft(Some(work));
    draft.schedule = Schedule { days: 0b011_1110, start: 9, end: 17 };
    assert!(shell.save_space(&draft));
    assert_eq!(shell.model.spaces[work].space.schedule.start, 9);
    shell.choose_space(0, 1_000);
    assert!(!shell.follow_schedule(1, 10, 2_000), "held after a manual switch");
    assert!(shell.follow_schedule(1, 10, 1_000 + browser_core::schedule::MANUAL_HOLD));
    assert_eq!(shell.model.space_ix, work);
    shell.enter_private();
    shell.choose_space(0, 0);
    shell.enter_private();
    assert!(!shell.follow_schedule(1, 10, i64::MAX / 2), "never leaves the private space");
}

#[test]
fn ruled_hosts_open_link_popups_in_their_space() {
    let (_dir, mut shell) = open();
    add_space(&mut shell, "Work");
    let work = shell.model.space_ix;
    shell.choose_space(0, 1);
    visit(&mut shell, "https://docs.test/", "Docs");
    assert!(shell.set_site_rule(Some(work)));
    assert_eq!(shell.site_rule().unwrap().space, Some(work));
    shell.new_tab(None);
    visit(&mut shell, "https://a.test/", "A");
    shell.event(active(&shell), "popup", &json!({ "url": "https://docs.test/script" }), 3);
    assert_eq!(shell.model.space_ix, 0, "a script's pop-up keeps its opener's space");
    assert_eq!(shell.views().iter().filter_map(|v| v.load.clone()).next_back().unwrap().opener.as_deref(), Some("https://a.test/"));
    shell.event(active(&shell), "committed", &json!({ "url": "https://docs.test/script", "title": "" }), 3);
    shell.event(active(&shell), "popup", &json!({ "url": "https://docs.test/x", "link": true }), 3);
    assert_eq!(shell.model.space_ix, work);
    let load = shell.views().iter().filter_map(|v| v.load.clone()).find(|l| l.url == "https://docs.test/x").unwrap();
    assert_eq!(load.opener.as_deref(), Some("https://docs.test/script"), "a routed link is still its page's link");
    shell.choose_space(0, 4);
    visit(&mut shell, "https://a.test/", "A");
    shell.event(active(&shell), "popup", &json!({ "url": "https://docs.test/y", "link": true, "page": true }), 4);
    assert_eq!(shell.model.space_ix, work);
    let window = active(&shell);
    shell.open_offer = None;
    shell.event(window, "blocked", &json!({ "url": "https://popup.test/", "reason": "listed", "category": "popups" }), 5);
    assert!(shell.open_offer.is_none(), "a page's window routed to another space is still the page's");
}

#[test]
fn a_pop_up_to_a_store_link_keeps_its_opener() {
    let (_dir, mut shell) = open();
    add_space(&mut shell, "Work");
    let work = shell.model.space_ix;
    shell.choose_space(0, 1);
    visit(&mut shell, "https://extensions.tarnbrowser.com/", "Store");
    assert!(shell.set_site_rule(Some(work)));
    shell.new_tab(None);
    visit(&mut shell, "https://a.test/", "A");
    let link = "https://extensions.tarnbrowser.com/install/helper";
    shell.event(active(&shell), "popup", &json!({ "url": link, "link": true }), 3);
    assert_eq!(shell.model.space_ix, 0, "not routed as a fresh tab");
    let load = shell.views().iter().filter_map(|v| v.load.clone()).find(|l| l.url == link).unwrap();
    assert_eq!(load.opener.as_deref(), Some("https://a.test/"), "the page's pop-up, never the user's own load");
}

#[test]
fn snapshots_save_and_restore_a_space() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    assert!(shell.save_snapshot("Trip", 5));
    let saved = shell.snapshots();
    assert_eq!(saved.len(), 1);
    assert!(shell.restore_snapshot(&saved[0]));
    assert_eq!(shell.model.current_space().unwrap().space.name, "Trip");
    assert_eq!(shell.model.tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(), ["https://a.test/"]);
    shell.delete_snapshot(&saved[0]);
    assert!(shell.snapshots().is_empty());
}

#[test]
fn reading_list_keeps_pages_in_its_folder() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/story", "Story");
    assert!(shell.save_for_later(5));
    visit(&mut shell, "https://a.test/two", "Two");
    assert!(shell.save_for_later(6));
    let list = shell.reading_list();
    assert_eq!(list.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Story", "Two"]);
    shell.remove_from_reading_list(list[0].id);
    assert_eq!(shell.reading_list().len(), 1);
}

#[test]
fn downloads_report_progress_pause_and_flagged_files() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "7", "state": "started", "name": "a.zip", "pausable": true }), 3);
    shell.event(key, "download", &json!({ "id": "7", "state": "progress", "done": 10, "total": 100 }), 3);
    assert_eq!((shell.transfers[0].done, shell.transfers[0].total), (10, Some(100)));
    let pause = shell.transfer_command("7", "downloadPause", false);
    assert_eq!(command(&pause, "downloadPause"), Some(&json!({ "id": "7" })));
    shell.event(key, "download", &json!({ "id": "7", "state": "paused", "done": 12 }), 3);
    assert_eq!(shell.transfers[0].state, TransferState::Paused);
    shell.event(key, "download", &json!({ "id": "7", "state": "resumed" }), 3);
    assert_eq!(shell.transfers[0].state, TransferState::Saving);
    shell.event(key, "download", &json!({ "id": "7", "state": "flagged", "name": "a.zip", "host": "bad.test" }), 3);
    assert_eq!(shell.transfers[0].state, TransferState::Flagged("bad.test".into()));
    assert!(shell.transfer_command("7", "downloadKeep", true).is_empty(), "Keep ignores taps while the rows still move");
    shell.transfers_moved -= browser_core::prompts::BYPASS_DELAY;
    let kept = shell.transfer_command("7", "downloadKeep", true);
    assert_eq!(command(&kept, "downloadKeep"), Some(&json!({ "id": "7", "keep": true })));
    assert_eq!(shell.transfers[0].state, TransferState::Saving, "a kept row loses Keep and Delete at once");
    assert!(!browser_core::prompts::stable(shell.transfers_moved, std::time::Instant::now()), "a kept row moves the rest");
    shell.event(key, "download", &json!({ "id": "8", "state": "started", "name": "b.zip", "pausable": false }), 3);
    shell.event(key, "download", &json!({ "id": "8", "state": "flagged", "name": "b.zip", "host": "bad.test" }), 3);
    shell.transfers_moved -= browser_core::prompts::BYPASS_DELAY;
    shell.transfer_command("7", "downloadCancel", false);
    assert!(shell.transfer_command("8", "downloadKeep", true).is_empty(), "a removed row moves the rest");
    let keep = shell.transfer_command("8", "downloadKeep", false);
    assert_eq!(command(&keep, "downloadKeep"), Some(&json!({ "id": "8", "keep": false })));
    assert!(shell.transfers.is_empty());
}

#[test]
fn keep_waits_until_a_sidebar_slide_has_ended() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let key = active(&shell);
    shell.event(key, "download", &json!({ "id": "7", "state": "started", "name": "a.zip", "pausable": true }), 3);
    shell.event(key, "download", &json!({ "id": "7", "state": "flagged", "name": "a.zip", "host": "bad.test" }), 3);
    shell.transfers_moved -= browser_core::prompts::BYPASS_DELAY;
    let toggled = std::time::Instant::now();
    shell.toggle_sidebar();
    shell.event(key, "download", &json!({ "id": "7", "state": "paused", "done": 1 }), 3);
    assert!(
        !browser_core::prompts::stable(shell.transfers_moved, toggled + browser_core::prompts::BYPASS_DELAY + std::time::Duration::from_millis(100)),
        "a change mid-slide still waits for the slide to end"
    );
    assert!(shell.transfers_moved >= toggled + browser_core::motion::SLIDE, "the wait runs from the end of the slide");
}

#[test]
fn the_qr_code_and_share_take_only_web_pages() {
    let (_dir, mut shell) = open();
    assert!(shell.qr_code().is_none());
    visit(&mut shell, "https://a.test/page", "A");
    let (code, host) = shell.qr_code().unwrap();
    assert_eq!(host, "a.test");
    assert!(code.len() > 21);
}

#[test]
fn a_new_tab_reusing_a_closed_tabs_id_gets_its_own_view() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let closed = active(&shell);
    let born = shell.views().iter().find(|v| v.key == closed).map(|v| v.born);
    shell.close_tab(closed);
    let reused = active(&shell);
    assert_eq!(reused, closed, "the store hands the freed id to the next tab");
    let now = shell.views().iter().find(|v| v.key == reused).map(|v| v.born);
    assert!(born.is_some() && now.is_some() && born != now, "a fresh web view, not the closed tab's page");
}

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn fetch_icon(shell: &mut TestShell, url: &str, effects: &[Effect], icon: &str) -> Vec<Effect> {
    let key = active(shell);
    let links = command(effects, "readIconLinks").expect("asks for the icon links").clone();
    let fetch = shell.event(key, "iconLinks", &json!({ "seq": seq(&links), "url": url, "text": format!("{url}i.png\t32x32") }), 3);
    let args = command(&fetch, "fetchIcon").expect("fetches the icon").clone();
    assert_eq!(args["urls"], json!([format!("{url}i.png"), format!("{url}favicon.ico")]));
    shell.event(key, "iconData", &json!({ "seq": seq(&args), "url": url, "text": icon }), 4)
}

#[test]
fn site_icons_are_fetched_kept_per_profile_and_retried_after_failures() {
    let (dir, mut shell) = open();
    let effects = visit(&mut shell, "https://a.test/", "A");
    fetch_icon(&mut shell, "https://a.test/", &effects, PNG);
    assert!(shell.site_icon("https://www.a.test/page").is_some_and(|i| i.starts_with("data:image/png;base64,")));
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_none(), "a kept icon is not fetched again");
    assert!(command(&visit(&mut shell, "http://b.test/", "B"), "readIconLinks").is_none());
    assert!(command(&visit(&mut shell, "https://b.test:8443/", "B"), "readIconLinks").is_none());

    let effects = visit(&mut shell, "https://c.test/", "C");
    fetch_icon(&mut shell, "https://c.test/", &effects, "not an image");
    assert!(shell.site_icon("https://c.test/").is_none());
    let effects = visit(&mut shell, "https://c.test/", "C");
    assert!(command(&effects, "readIconLinks").is_some(), "a failed fetch is tried again on the next load");

    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    assert!(command(&visit(&mut shell, "https://c.test/", "C"), "readIconLinks").is_none(), "Lockdown pages fetch no icon");

    let reopened = TestShell::open(dir.path());
    assert!(reopened.site_icon("https://a.test/").is_some(), "stored icons load at start");

    shell.clear_data();
    assert!(shell.site_icon("https://a.test/").is_none(), "clearing history forgets the icons");
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_some());
}

#[test]
fn an_icon_answer_refused_under_lockdown_releases_its_request() {
    let (_dir, mut shell) = open();
    let effects = visit(&mut shell, "https://a.test/", "A");
    let links = command(&effects, "readIconLinks").expect("asks for the icon links").clone();
    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    let key = active(&shell);
    let fetch = shell.event(key, "iconLinks", &json!({ "seq": seq(&links), "url": "https://a.test/", "text": "https://a.test/i.png\t32x32" }), 3);
    assert!(command(&fetch, "fetchIcon").is_none(), "Lockdown refuses the answer");
    shell.set_site_level(None);
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_some(), "the refused request was released");
}

#[test]
fn a_tab_closed_after_a_clear_does_not_release_a_newer_icon_request() {
    let (_dir, mut shell) = open();
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_some());
    let first = active(&shell);
    shell.clear_data();
    shell.new_tab(None);
    let effects = visit(&mut shell, "https://a.test/", "A");
    assert!(command(&effects, "readIconLinks").is_some(), "a clear starts over");
    let second = active(&shell);
    shell.close_tab(first);
    shell.activate(second);
    fetch_icon(&mut shell, "https://a.test/", &effects, PNG);
    assert!(shell.site_icon("https://a.test/").is_some(), "the newer request still keeps its icon");
}

#[test]
fn a_closed_tab_does_not_hold_its_sites_icon_request() {
    let (_dir, mut shell) = open();
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_some());
    let closed = active(&shell);
    shell.new_tab(None);
    shell.close_tab(closed);
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_some(), "the next tab on the site asks again");

    shell.new_tab(None);
    let mover = active(&shell);
    assert!(command(&visit(&mut shell, "https://b.test/", "B"), "readIconLinks").is_some());
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_none(), "the other tab still asks for a.test");
    shell.close_tab(mover);
    shell.new_tab(None);
    assert!(command(&visit(&mut shell, "https://a.test/", "A"), "readIconLinks").is_none(), "the other tab's request is kept");
    assert!(command(&visit(&mut shell, "https://b.test/", "B"), "readIconLinks").is_some(), "closing releases the site the tab asked for");
}

#[test]
fn page_world_platforms_request_no_site_icons() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = Shell::<PageWorld>::open(dir.path());
    let key = shell.model.active.unwrap();
    shell.navigate("https://a.test/");
    let page = json!({ "url": "https://a.test/", "title": "A", "canGoBack": false, "canGoForward": false });
    shell.event(key, "committed", &page, 1);
    assert!(shell.event(key, "finished", &page, 2).is_empty(), "no icon script after a load");
    assert!(shell.site_icon("https://a.test/").is_none());
}

#[test]
fn private_spaces_show_icons_without_storing_them() {
    let (dir, mut shell) = open();
    shell.enter_private();
    let effects = visit(&mut shell, "https://p.test/", "P");
    fetch_icon(&mut shell, "https://p.test/", &effects, PNG);
    assert!(shell.site_icon("https://p.test/").is_some());
    shell.close_private();
    assert!(shell.site_icon("https://p.test/").is_none());
    assert!(TestShell::open(dir.path()).site_icon("https://p.test/").is_none());
}

#[test]
fn a_selection_and_a_loaded_tab_reach_the_assistant_and_a_sleeping_tab_is_never_read() {
    use browser_core::assistant::Pill;
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://a.test/", "A");
    let first = active(&shell);
    let menu = |shell: &TestShell| shell.views().into_iter().find(|v| v.key == first).and_then(|v| v.assistant);
    assert_eq!(menu(&shell), None, "the selection menu has no assistant entry while AI is off");
    let profile = shell.model.profile().unwrap().1;
    shell.core.disk.set_profile_ai(profile, true).unwrap();
    assert_eq!(menu(&shell).unwrap()[..2], ["Summarize", "Explain"]);

    shell.event(first, "assistantSelection", &json!({ "url": "https://a.test/", "text": " chosen words ", "command": "Explain" }), 3);
    let (_, pill, chosen) = shell.assistant_pages.pop().unwrap();
    assert_eq!(pill, Pill::Selection { url: "https://a.test/".into(), text: "chosen words".into() });
    assert_eq!(chosen.as_deref(), Some("Explain"));
    shell.event(first, "assistantSelection", &json!({ "url": "https://old.test/", "text": "x" }), 4);
    shell.event(first, "assistantSelection", &json!({ "url": "https://a.test/", "text": "" }), 5);
    assert!(shell.assistant_pages.is_empty(), "a selection from a page no longer shown, or none, attaches nothing");

    shell.new_tab(None);
    visit(&mut shell, "https://b.test/", "B");
    let listed: Vec<(TabKey, bool)> = shell.model.assistant_tabs(&shell.core, |_, t| t.url.clone()).into_iter().map(|c| (c.key, c.awake)).collect();
    assert_eq!(listed, [(first, true)], "the picker lists the other tab, not the active one");
    let effects = shell.read_tab_for_assistant(first);
    let args = command(&effects, "readText").unwrap().clone();
    shell.event(first, "pageText", &json!({ "seq": seq(&args), "url": "https://a.test/", "text": "page a" }), 6);
    let (_, pill, _) = shell.assistant_pages.pop().unwrap();
    assert!(matches!(pill, Pill::Tab { ref url, ref text, .. } if url == "https://a.test/" && text == "page a"));

    shell.core.disk.set_profile_ai(profile, false).unwrap();
    assert!(shell.read_tab_for_assistant(first).is_empty(), "a tab is read only where the assistant is offered");
    shell.core.disk.set_profile_ai(profile, true).unwrap();

    shell.model.lifecycle.remove(first);
    assert!(shell.model.assistant_tabs(&shell.core, |_, t| t.url.clone()).iter().all(|c| !c.awake), "a sleeping tab shows as unavailable");
    assert!(shell.read_tab_for_assistant(first).is_empty(), "a sleeping tab is never woken to be read");
    assert!(shell.notice.is_some());
}

#[test]
fn a_tab_off_screen_for_a_minute_drops_its_back_forward_cache_once() {
    use std::time::{Duration, Instant};
    let dropped = |effects: Vec<Effect>| -> Vec<TabKey> {
        effects
            .into_iter()
            .filter_map(|e| match e {
                Effect::Command(key, "dropBackForwardCache", _) => Some(key),
                _ => None,
            })
            .collect()
    };
    let at = |start: Instant, s: u64| start + Duration::from_secs(s);
    let (_dir, mut shell) = open();
    shell.set_wide(true);
    let left = shell.new_tab(Some("https://left.test/")).unwrap();
    let pane = shell.new_tab(Some("https://pane.test/")).unwrap();
    let shown = shell.new_tab(Some("https://shown.test/")).unwrap();
    shell.activate(pane);
    shell.split_with(shown);
    let start = Instant::now();
    assert!(dropped(shell.drop_back_forward_caches(start)).is_empty());
    let first = dropped(shell.drop_back_forward_caches(at(start, 60)));
    assert!(first.contains(&left) && !first.contains(&shown) && !first.contains(&pane), "not the split's panes: {first:?}");
    assert!(dropped(shell.drop_back_forward_caches(at(start, 120))).is_empty(), "once while it stays off screen");
    shell.activate(left);
    shell.activate(shown);
    let back = Instant::now();
    assert!(!dropped(shell.drop_back_forward_caches(back + Duration::from_secs(59))).contains(&left), "left between two looks, it waits a minute");
    assert!(dropped(shell.drop_back_forward_caches(back + Duration::from_secs(60))).contains(&left));
}

#[test]
fn the_site_sheet_lists_and_changes_the_sites_permissions_and_lockdown_pages_are_never_asked_for_protected_media() {
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://tv.test/watch", "TV");
    let key = active(&shell);
    let drm = |id: u64, origin: &str| json!({ "id": id, "kind": "protected media", "origin": origin, "topOrigin": "https://tv.test" });
    shell.event(key, "prompt", &drm(1, "https://tv.test"), 1);
    shell.answer(mobile_core::events::Answer { accept: true, text: None, user: None, password: None, remember: true });
    let rows = shell.site_permissions();
    assert_eq!(rows.iter().map(|r| (r.label.as_str(), r.decision.as_str())).collect::<Vec<_>>(), [("Protected content", "allow")]);
    shell.set_site_permission(&rows[0].origin, &rows[0].kind, Some("ask"));
    assert_eq!(shell.site_permissions()[0].decision, "ask", "Ask keeps the row, as on the desktop clients");
    assert_eq!(shell.event(key, "prompt", &drm(2, "https://tv.test"), 2), vec![], "a stored Ask asks again");
    assert!(shell.active_prompt().is_some());
    shell.answer(mobile_core::events::Answer { accept: false, text: None, user: None, password: None, remember: false });
    shell.set_site_permission(&rows[0].origin, &rows[0].kind, None);
    assert!(shell.site_permissions().is_empty());

    visit(&mut shell, "https://player.test/", "Player");
    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    visit(&mut shell, "https://tv.test/watch", "TV");
    let declined = |id| vec![Effect::Command(key, "answer", json!({ "id": id, "accept": false }))];
    assert_eq!(shell.event(key, "prompt", &drm(5, "https://player.test"), 5), declined(5), "a Lockdown frame in a Standard page");
    shell.event(key, "prompt", &drm(6, "https://tv.test"), 6);
    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    let late = shell.answer(mobile_core::events::Answer { accept: true, text: None, user: None, password: None, remember: true });
    assert_eq!(late, declined(6), "an answer given after the site went to Lockdown is a decline");
    assert_eq!(shell.event(key, "prompt", &drm(3, "https://tv.test"), 3), declined(3));
    assert_eq!(shell.event(key, "prompt", &drm(4, "https://player.test"), 4), declined(4), "a frame of a Lockdown page");
    assert!(shell.active_prompt().is_none());
}

#[test]
fn a_pinch_at_minimum_zoom_summarises_only_where_the_assistant_may_see_the_page() {
    use browser_core::assistant::Pill;
    use browser_core::gesture::PINCH_EVENT;
    let (_dir, mut shell) = open();
    visit(&mut shell, "https://news.test/a", "A");
    let key = active(&shell);
    let pinch = |scale: f64| json!({ "scale": scale });
    assert!(!shell.pinch_summarises(key, &pinch(0.4)), "nothing while AI is off");
    let profile = shell.model.profile().unwrap().1;
    shell.core.disk.set_profile_ai(profile, true).unwrap();
    assert!(shell.pinch_summarises(key, &pinch(0.4)));
    assert!(!shell.pinch_summarises(key, &pinch(0.9)), "a small pinch is not enough");
    assert!(shell.event(key, PINCH_EVENT, &pinch(0.4), 3).is_empty(), "the shell alone never reads the page for a pinch");

    let read = shell.summarise_page();
    let args = command(&read, "readText").expect("the page is read").clone();
    shell.event(key, "pageText", &json!({ "seq": seq(&args), "url": "https://news.test/a", "text": "story" }), 4);
    let (_, pill, run) = shell.assistant_pages.pop().unwrap();
    assert!(matches!(pill, Pill::Page { ref text, .. } if text == "story"));
    assert_eq!(run.as_deref(), Some(browser_core::assistant::commands::SUMMARIZE));

    let other = TabKey { private: key.private, id: key.id + 1 };
    assert!(!shell.pinch_summarises(other, &pinch(0.4)), "only the page on screen");
    shell.set_site_level(Some(shield::ShieldLevel::Lockdown));
    assert!(!shell.pinch_summarises(key, &pinch(0.4)), "never on a Lockdown page");
    shell.set_site_level(None);
    shell.enter_private();
    visit(&mut shell, "https://news.test/a", "A");
    assert!(!shell.pinch_summarises(active(&shell), &pinch(0.4)), "never in a private space");
}

#[test]
fn a_group_takes_a_listed_symbol_or_one_emoji_as_its_icon() {
    let (_dir, mut shell) = open();
    let key = active(&shell);
    shell.run_tab_command(key, browser_core::tab_menu::Command::NewGroup);
    let (_, heading) = shell.sheet_order().into_iter().find(|(_, h)| h.is_some()).expect("a group heading");
    let id = heading.unwrap().0;
    let icon = |shell: &TestShell| shell.model.groups.iter().find(|g| g.id == id).unwrap().icon.clone();
    shell.set_icon(false, id, "briefcase");
    assert_eq!(icon(&shell), "briefcase");
    shell.set_icon(false, id, "not a symbol");
    assert_eq!(icon(&shell), "briefcase", "anything else is refused");
    shell.set_icon(false, id, "\u{1F680}");
    assert_eq!(icon(&shell), "\u{1F680}");
    shell.set_icon(false, id, "");
    assert_eq!(icon(&shell), "");
}

#[test]
fn auto_hide_hides_the_sidebar_and_turning_it_off_brings_it_back() {
    use browser_core::prefs::{AUTO_HIDE_SIDEBAR, ToolbarDesign};
    let (dir, mut shell) = open();
    assert!(shell.sidebar_docked() && !shell.switch_on(AUTO_HIDE_SIDEBAR));
    assert!(shell.sidebar_chrome(), "Design: Sidebar is the default");
    for (switch, on) in ToolbarDesign::Classic.switches() {
        shell.set_choice(switch, on);
    }
    assert!(shell.sidebar_docked() && !shell.sidebar_chrome(), "Classic keeps the address above the page");
    shell.set_auto_hide_sidebar(true);
    assert!(shell.switch_on(AUTO_HIDE_SIDEBAR) && !shell.sidebar_open);
    shell.toggle_sidebar();
    shell.toggle_tabs_on_top();
    shell.toggle_tabs_on_top();
    assert!(!shell.sidebar_open, "back at the side, the sidebar keeps hiding");
    shell.toggle_tabs_on_top();
    shell.toggle_sidebar();
    assert!(shell.sidebar_docked(), "the sidebar button brings it back from tabs on top");
    shell.toggle_sidebar();
    shell.toggle_tabs_on_top();
    shell.set_auto_hide_sidebar(false);
    shell.toggle_tabs_on_top();
    assert!(!shell.switch_on(AUTO_HIDE_SIDEBAR) && shell.sidebar_docked(), "turned off with tabs on top, it shows again at the side");
    shell.set_auto_hide_sidebar(true);
    shell.toggle_sidebar();
    drop(shell);
    let shell = TestShell::open(dir.path());
    assert!(!shell.sidebar_open, "a shown sidebar starts hidden again while it hides automatically");
}

#[test]
fn a_space_keeps_its_own_sign_ins_until_that_is_switched_off() {
    let (dir, mut shell) = open();
    let store = |shell: &TestShell| shell.views().iter().find(|v| Some(v.key) == shell.model.active).unwrap().profile.clone();
    let profile = store(&shell);
    let mut draft = shell.space_draft(Some(shell.model.space_ix));
    draft.separate = true;
    assert!(shell.save_space(&draft));
    let own = store(&shell);
    assert_ne!(own, profile);
    let mut second = shell.space_draft(None);
    second.separate = true;
    assert!(shell.save_space(&second));
    let other = store(&shell);
    assert!(other != own && other != profile);
    assert!(shell.core.disk.space_stores(shell.profile_id().unwrap()).unwrap().contains(&other));
    let mut draft = shell.space_draft(Some(0));
    draft.separate = false;
    assert!(shell.save_space(&draft));
    assert_eq!(browser_core::profiles::retired_stores(&shell.core.disk), shell.retired, "its store is listed until it is deleted");
    assert_eq!(shell.retired, [own]);
    shell.switch_space(0);
    assert_eq!(store(&shell), profile);
    drop(shell);
    let mut shell = TestShell::open(dir.path());
    assert_eq!(browser_core::profiles::retired_stores(&shell.core.disk), shell.retired, "a launch retries and keeps it listed");
    assert!(add_profile(&mut shell, "Banking"));
    let banking = shell.profile_id().unwrap();
    let store = shell.core.disk.profile(banking).unwrap().data_store_uuid;
    assert!(shell.delete_profile(banking) && shell.retired.contains(&store));
    assert_eq!(browser_core::profiles::retired_stores(&shell.core.disk), shell.retired);
}
