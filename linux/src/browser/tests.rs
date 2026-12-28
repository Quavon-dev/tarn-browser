// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::data::StoreKey;
use browser_core::settings::Pressure;

fn browser() -> (tempfile::TempDir, Browser) {
    let dir = tempfile::tempdir().unwrap();
    let b = Browser::open(dir.path());
    (dir, b)
}

fn active(b: &Browser) -> TabKey {
    b.model.active.unwrap()
}

#[test]
fn a_fresh_window_opens_one_blank_tab() {
    let (_dir, b) = browser();
    assert_eq!(b.model.tabs.len(), 1);
    let page = b.active_page().unwrap();
    assert_eq!(page.load.as_ref().map(|l| l.0.as_str()), Some(START_URL));
}

#[test]
fn typed_addresses_load_with_a_new_sequence_and_the_site_level() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.navigate_in("example.com", false);
    let first = b.pages[&key].load.clone().unwrap();
    assert_eq!(first.0, "https://example.com/");
    assert!(b.pages[&key].loading, "a load the shell starts shows as loading before it commits");
    assert!(crate::extensions::is_loading(key.id as u64), "and extensions hear it before the engine starts it");
    b.on_event(key, "started", &json!({}));
    b.stop();
    assert!(!crate::extensions::is_loading(key.id as u64), "a load the user stops ends for extensions too");
    b.navigate_in("example.com", false);
    assert!(b.pages[&key].load.as_ref().unwrap().1 > first.1, "the same URL loads again");
    b.on_event(key, "committed", &json!({ "url": "https://example.com/", "title": "", "canGoBack": false }));
    b.set_site_level(Some(ShieldLevel::Lockdown));
    assert_eq!(b.pages[&key].level, ShieldLevel::Lockdown);
    assert_eq!(b.levels(key)["example.com"], "lockdown");
    assert_eq!(b.levels(key)["*"], "standard");
    b.set_site_level(None);
    assert_eq!(b.pages[&key].level, ShieldLevel::Standard);
}

#[test]
fn store_links_install_only_from_a_profile_tab_outside_lockdown() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let ext = browser_core::extensions::STORE_URL;
    b.on_event(key, "committed", &json!({ "url": "https://example.com/", "title": "" }));
    assert!(b.store_link_allowed(key, ext));
    b.set_site_level(Some(ShieldLevel::Lockdown));
    assert!(!b.store_link_allowed(key, ext), "from a Lockdown site");
    b.set_site_level(None);
    assert!(b.store_link_allowed(key, ext));
    assert!(b.store_link_allowed(key, browser_core::extensions::THEME_STORE_URL));
    b.navigate_in("https://extensions.tarnbrowser.com/install/helper", false);
    assert!(b.pages[&key].loading);
    b.on_event(key, browser_core::extensions::STORE_EVENT, &json!({ "id": "helper" }));
    assert!(!b.pages[&key].loading, "the cancelled load stops");
    b.on_event(key, "popup", &json!({ "url": "https://extensions.tarnbrowser.com/install/helper" }));
    let popup = active(&b);
    assert_ne!(popup, key);
    assert!(b.pages[&popup].link, "a page's pop-up loads as the page's link, not as the user's own load");
    let view = crate::snapshot::snapshot(&b, true).views.into_iter().find(|v| v.key == popup).unwrap();
    assert!(view.link);
    b.navigate_in("https://extensions.tarnbrowser.com/install/helper", false);
    assert!(!b.pages[&popup].link, "the user's own load in that tab is theirs");
    b.activate(key);
    b.private_space();
    let private = active(&b);
    assert!(!b.store_link_allowed(private, ext), "never from the private space");
    assert!(!b.store_link_allowed(key, ext), "only from the space shown");
    b.open_burner();
    assert!(!b.store_link_allowed(active(&b), ext), "never from a burner tab");
}

#[test]
fn tabs_close_and_reopen_in_their_space() {
    let (_dir, mut b) = browser();
    let first = active(&b);
    let second = b.new_tab("https://b.test/").unwrap();
    b.on_event(second, "finished", &json!({ "url": "https://b.test/", "title": "B" }));
    b.close_tab(second);
    assert_eq!(b.model.tabs.len(), 1);
    assert_eq!(b.model.active, Some(first));
    b.reopen();
    assert_eq!(b.model.tabs.len(), 2);
    let reopened = active(&b);
    assert_eq!(b.pages[&reopened].load.as_ref().unwrap().0, "https://b.test/");
}

#[test]
fn profiles_have_separate_stores_and_the_private_space_is_ephemeral() {
    let (_dir, mut b) = browser();
    let a = b.store_prop(active(&b));
    b.new_profile();
    assert_eq!(b.model.current_space().unwrap().space.name, "Profile 2");
    let other = b.store_prop(active(&b));
    assert!(matches!(StoreKey::parse(&a), Some(StoreKey::Persistent(_))));
    assert!(matches!(StoreKey::parse(&other), Some(StoreKey::Persistent(_))));
    assert_ne!(a, other);
    b.private_space();
    let key = active(&b);
    assert!(key.private);
    assert!(matches!(StoreKey::parse(&b.store_prop(key)), Some(StoreKey::Ephemeral(_))));
    b.on_event(key, "finished", &json!({ "url": "https://secret.test/", "title": "S" }));
    let disk = b.core.disk.profiles().unwrap().iter().flat_map(|p| b.core.disk.history(p.id, 100).unwrap()).count();
    assert_eq!(disk, 0, "private history stays off disk");
}

#[test]
fn spaces_switch_and_tabs_move_between_them() {
    let (_dir, mut b) = browser();
    let key = b.new_tab("https://moved.test/").unwrap();
    b.on_event(key, "committed", &json!({ "url": "https://moved.test/" }));
    let home = b.model.space_ix;
    b.save_space(&b.new_space_draft());
    assert_ne!(b.model.space_ix, home);
    b.switch_space(home);
    let target = b.model.move_targets(&b.core, key)[0];
    b.move_to_space(key, target);
    assert!(b.model.tab(key).is_none());
    b.switch_space(target);
    assert!(b.model.tab(key).is_some());
}

#[test]
fn pins_and_folders_rearrange_tabs() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.pin_toggle(key);
    assert_eq!(b.model.tab(key).unwrap().kind, TabKind::Pinned);
    b.new_folder(None);
    let folder = b.model.folders[0].id;
    b.move_to_folder(key, folder);
    assert_eq!(b.model.tab(key).unwrap().folder_id, Some(folder));
    assert!(b.model.expanded.contains(&folder));
}

#[test]
fn rebuild_reloads_and_other_blocks_show_a_notice() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let seq = b.pages[&key].load.as_ref().unwrap().1;
    b.on_event(key, "blocked", &json!({ "url": "https://x.test/", "reason": "rebuild" }));
    assert!(b.pages[&key].load.as_ref().unwrap().1 > seq);
    b.on_event(key, "blocked", &json!({ "url": "http://x.test/", "reason": "https_only" }));
    assert!(matches!(b.notice, Some(Notice::Message(ref m)) if m.contains("HTTPS")));
    b.on_event(key, "external", &json!({ "url": "mailto:a@b.test", "origin": "https://x.test" }));
    assert_eq!(b.notice, Some(Notice::External { url: "mailto:a@b.test".into(), origin: Some("https://x.test".into()) }));
}

#[test]
fn open_anyway_loads_a_refused_local_address_as_the_users_own_navigation() {
    use engine::view_policy::{Levels, Navigation, Verdict, navigation};
    let (_dir, mut b) = browser();
    let key = active(&b);
    let public = Url::parse("https://evil.test/").unwrap();
    let target = Url::parse("http://192.168.1.1/admin").unwrap();
    let nav = |from_shell| Navigation {
        url: &target,
        site_filtered: true,
        filtered: true,
        from_shell,
        user_link: false,
        user_step: false,
        page: Some(&public),
        upgraded: false,
        likely_subframe: false,
        file_open: false,
    };
    assert_eq!(navigation(&Levels::default(), ShieldLevel::Standard, &nav(false)), Verdict::Blocked("local_network"));
    b.on_event(key, "committed", &json!({ "url": public.as_str() }));
    b.on_event(key, "blocked", &json!({ "url": target.as_str(), "reason": "local_network" }));
    assert!(!b.pages[&key].loading);
    let Some(Notice::Open { key: offered, ref url, ref message }) = b.notice else { panic!("{:?}", b.notice) };
    assert_eq!((offered, url.as_str()), (key, target.as_str()));
    assert!(message.ends_with("192.168.1.1/admin"));
    let seq = b.pages[&key].load.as_ref().unwrap().1;
    b.open_anyway();
    let load = b.pages[&key].load.clone().unwrap();
    assert!(load.0 == target.as_str() && load.1 > seq, "a shell load, which the view marks from_shell");
    assert_eq!(b.notice, None);
    assert_eq!(navigation(&Levels::default(), ShieldLevel::Standard, &nav(true)), Verdict::Allow { javascript: true });
    b.open_anyway();
    assert_eq!(b.pages[&key].load.as_ref().unwrap().1, load.1, "the offer is used once");

    b.on_event(key, "blocked", &json!({ "url": "http://u:p@10.0.0.1/", "reason": "local_network" }));
    assert!(matches!(b.notice, Some(Notice::Message(_))), "no offer for an address with credentials");
    b.on_event(key, "blocked", &json!({ "url": target.as_str(), "reason": "local_network" }));
    b.on_event(key, "committed", &json!({ "url": "https://next.test/" }));
    assert_eq!(b.notice, None, "the offer goes with the next page");

    b.on_event(key, "blocked", &json!({ "url": "https://tracker.example/pixel", "reason": "local_network" }));
    assert!(matches!(b.notice, Some(Notice::Message(_))), "only an address on the local network");
    b.on_event(key, "blocked", &json!({ "url": "https://tracker.example/pixel", "reason": "shield" }));
    assert!(matches!(b.notice, Some(Notice::Message(_))));
}

#[test]
fn only_open_file_loads_a_file_url_from_the_shell() {
    use engine::view_policy::{Levels, Navigation, Verdict, navigation};
    let (dir, mut b) = browser();
    let path = dir.path().join("page.html");
    std::fs::write(&path, "<p>local</p>").unwrap();
    let url = browser_core::open_file::url_for(&path).unwrap();
    b.open_file(&url);
    let key = active(&b);
    let view = crate::snapshot::snapshot(&b, true).views.into_iter().find(|v| v.key == key).unwrap();
    assert_eq!((view.load.unwrap().0, view.file, view.link), (url.to_string(), true, false));
    let tab = b.model.tab(key).cloned().unwrap();
    assert_eq!(crate::snapshot::tab_label(&tab, &b, key), "page.html", "a file without a title shows its name");
    b.duplicate_tab(key);
    let copy = active(&b);
    assert!(copy != key && b.pages[&copy].file, "a copy of an opened file is an Open File too");
    b.close_tab(copy);
    let nav = |from_shell, file_open| Navigation {
        url: &url,
        site_filtered: true,
        filtered: true,
        from_shell,
        user_link: false,
        user_step: false,
        page: None,
        upgraded: false,
        likely_subframe: false,
        file_open,
    };
    let verdict = |from_shell, file_open| navigation(&Levels::default(), ShieldLevel::Standard, &nav(from_shell, file_open));
    assert_eq!(verdict(true, true), Verdict::Allow { javascript: true }, "the shell's Open File load");
    assert_eq!(verdict(true, false), Verdict::Blocked("nav_policy"), "a plain shell load");
    assert_eq!(verdict(false, true), Verdict::Blocked("nav_policy"), "a page's link");
    assert_eq!(verdict(false, false), Verdict::Blocked("nav_policy"));
    b.unload(key);
    b.load(key, url.as_str());
    assert!(b.pages[&key].file, "a slept tab loads its opened file again as Open File");
    let home = b.model.space_ix;
    b.save_space(&b.new_space_draft());
    let other = b.model.space_ix;
    b.switch_space(home);
    b.move_to_space(key, other);
    b.switch_space(other);
    b.activate(key);
    assert!(b.pages[&key].file, "and so does one moved to another space");
    b.load(key, "https://a.test/");
    assert!(!b.pages[&key].file, "any other load of the tab is a plain one");
}

#[test]
fn a_blocked_popup_keeps_the_opener_loading_and_offers_a_new_tab() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.on_event(key, "committed", &json!({ "url": "https://evil.test/" }));
    assert!(b.pages[&key].loading);
    b.on_event(key, "blocked", &json!({ "url": "http://192.168.1.1/", "reason": "shield", "popup": true }));
    assert!(b.pages[&key].loading);
    assert_eq!(b.notice, Some(Notice::NewTab { key, url: "http://192.168.1.1/".into(), message: "Blocked a pop-up window to 192.168.1.1.".into() }));
}

#[test]
fn an_agent_window_refuses_pop_ups_peeks_tear_off_and_permissions_and_burns_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let core = Browser::open_core(dir.path());
    let themes = themes::Themes::open(&core.disk, &dir.path().join("filters"));
    let mut b = Browser::new_agent(core, SavedWindow::default(), themes, None).unwrap();
    let key = active(&b);
    let profile = b.model.agent_profile.unwrap();
    assert_eq!(b.agent_sites, Some(Vec::new()), "the gate starts closed");
    let tabs = b.model.tabs.len();
    b.on_event(key, "popup", &json!({ "url": "https://pop.test/", "link": true }));
    assert_eq!(b.model.tabs.len(), tabs, "no pop-up or Ctrl-click tab");
    b.on_event(key, link_peek::PEEK_EVENT, &json!({ "url": "https://peek.test/" }));
    assert!(b.link_peek.is_none(), "no peek");
    b.on_event(key, "blocked", &json!({ "url": "https://pop.test/", "reason": "shield", "popup": true }));
    assert!(matches!(b.notice, Some(Notice::Message(_))), "a blocked pop-up offers no new tab: {:?}", b.notice);
    b.open_blocked_popup();
    assert_eq!(b.model.tabs.len(), tabs);
    assert!(b.tear_off(key).is_none(), "no tear-off");
    b.on_event(key, "prompt", &json!({ "id": 1, "kind": "camera", "origin": "https://cam.test" }));
    assert!(b.pages[&key].prompts.is_empty(), "a permission prompt never shows");
    let (to, name, args) = b.outbox.pop().unwrap();
    assert_eq!((to, name, args), (key, "answer", json!({ "id": 1, "accept": false })), "and is denied");
    let second = b.open_link_tab("https://b.test/", false).unwrap();
    assert!(b.pages[&second].link, "the agent's tab loads as a link");
    b.load_link_in(second, "http://localhost:3000/", true);
    assert!(!b.pages[&second].link, "a loopback address loads as typed");
    b.close_window();
    assert!(b.model.agent_profile.is_none(), "closing burns the agent's profile");
    assert!(b.core.store(true).tab(second.id).is_err() && b.core.store(true).spaces(profile).unwrap().is_empty());
    assert!(!b.released.is_empty(), "and releases its website data");
}

#[test]
fn a_crashed_page_reloads_once_until_a_page_finishes() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let seq = b.pages[&key].load.as_ref().unwrap().1;
    b.on_event(key, "crashed", &Value::Null);
    let after = b.pages[&key].load.as_ref().unwrap().1;
    assert!(after > seq);
    b.on_event(key, "crashed", &Value::Null);
    assert_eq!(b.pages[&key].load.as_ref().unwrap().1, after);
    assert!(b.pages[&key].error.is_some());
    assert!(!b.pages[&key].loading, "a crash that is not reloaded ends the load");
    b.on_event(key, "finished", &json!({ "url": "https://a.test/", "title": "A" }));
    b.on_event(key, "crashed", &Value::Null);
    assert!(b.pages[&key].load.as_ref().unwrap().1 > after, "a page that finished loading reloads after its next crash");
}

#[test]
fn prompts_queue_and_remembered_permissions_answer_themselves() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let ask = |id: u64| json!({ "id": id, "kind": "camera", "origin": "https://cam.test" });
    b.on_event(key, "prompt", &ask(1));
    assert_eq!(b.pages[&key].prompts.len(), 1);
    b.answer(1, true, true, "", "", "");
    assert_eq!(b.outbox.pop().unwrap().2["accept"], true);
    b.on_event(key, "prompt", &ask(2));
    assert!(b.pages[&key].prompts.is_empty(), "answered from the remembered choice");
    assert_eq!(b.outbox.pop().unwrap().2, json!({ "id": 2, "accept": true }));
    b.on_event(key, "prompt", &json!({ "id": 3, "kind": "credentials", "origin": "https://a.test", "realm": "r" }));
    b.answer(3, true, true, "", "u", "p");
    let (_, name, args) = b.outbox.pop().unwrap();
    assert_eq!((name, args["user"].as_str()), ("answer", Some("u")));
    assert!(b.core.disk.permissions(b.model.profile().unwrap().1).unwrap().iter().all(|(_, k, _)| k != "credentials"));
}

#[test]
fn a_site_prompt_answer_leaves_the_page_s_own_prompts_alone() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let camera = json!({ "id": 1, "kind": "camera", "origin": "https://cam.test" });
    b.on_event(key, "prompt", &camera);
    let site = browser_core::prompts::Prompt::from_event(&json!({ "id": 1u64 << 50, "kind": "extension", "origin": "cam.test" })).unwrap();
    b.pages.get_mut(&key).unwrap().prompts.push_front(site);
    b.answer(1 << 50, true, true, "", "", "");
    assert_eq!(b.pages[&key].prompts.iter().map(|p| p.id).collect::<Vec<_>>(), [1], "a page's prompt is not an extension's");
    assert!(b.outbox.is_empty());
    b.on_event(key, "prompt", &json!({ "id": 2, "kind": "camera", "origin": "https://cam.test" }));
    assert_eq!(b.pages[&key].prompts.len(), 2, "Always on an extension's question remembers nothing for the page");
}

#[test]
fn an_extension_opens_tabs_only_in_its_own_profiles_persistent_space() {
    let (_dir, mut b) = browser();
    let first = b.model.profile().unwrap().1;
    b.new_profile();
    let second = b.model.profile().unwrap().1;
    let open = |profile| crate::extensions::Note::OpenTab { profile, url: Url::parse("https://a.test/").unwrap(), active: true };
    let tabs = b.model.tabs.len();
    assert!(!b.on_extension_note(&open(first)), "not in another profile's space");
    assert_eq!(b.model.tabs.len(), tabs);
    assert!(b.on_extension_note(&open(second)));
    assert_eq!(b.model.tabs.len(), tabs + 1);
    b.private_space();
    let tabs = b.model.tabs.len();
    assert!(!b.on_extension_note(&open(second)), "never in the private space");
    assert_eq!(b.model.tabs.len(), tabs);
}

#[test]
fn a_cleared_extension_notification_takes_its_toast_away() {
    use crate::extensions::Note;
    let (_dir, mut b) = browser();
    let profile = b.model.profile().unwrap().1;
    let note = |id: &str| (profile, "ext".to_owned(), id.to_owned());
    let (p, install, id) = note("n1");
    assert!(b.on_extension_note(&Note::Notify { profile: p, install, id, text: "Ext: hi".into() }));
    assert!(b.toast().is_some());
    let (p, install, id) = note("n2");
    assert!(!b.on_extension_note(&Note::Unnotify { profile: p, install, id }), "another notification's id");
    assert!(b.toast().is_some());
    let (p, install, id) = note("n1");
    assert!(b.on_extension_note(&Note::Unnotify { profile: p, install, id }));
    assert!(b.toast().is_none());
}

#[test]
fn an_extension_changes_only_tabs_the_space_shows_for_its_own_profile() {
    let (_dir, mut b) = browser();
    let profile = b.model.profile().unwrap().1;
    let first = active(&b);
    let second = b.new_tab("https://a.test/").unwrap();
    let update = |profile, key: TabKey, url: Option<&str>, active| crate::extensions::Note::UpdateTab {
        profile,
        tab: key.id as u64,
        url: url.map(|u| Url::parse(u).unwrap()),
        active,
    };
    assert!(!b.on_extension_note(&update(profile + 1, first, None, true)), "not another profile's tab");
    assert_eq!(b.model.active, Some(second));
    assert!(b.on_extension_note(&update(profile, first, Some("https://b.test/"), true)));
    assert_eq!(b.model.active, Some(first));
    assert_eq!(b.pages[&first].load.as_ref().map(|l| l.0.as_str()), Some("https://b.test/"));
    assert!(b.pages[&first].link, "an extension's navigation loads as a link, not as typed");
    b.pages.get_mut(&first).unwrap().url = "https://b.test/".into();
    b.pages.get_mut(&first).unwrap().load = None;
    assert!(b.on_extension_note(&crate::extensions::Note::ReloadTab { profile, tab: first.id as u64 }));
    assert_eq!(b.pages[&first].load.as_ref().map(|l| l.0.as_str()), Some("https://b.test/"), "a reload is a link to the same page");
    assert!(b.pages[&first].link);
    b.pages.remove(&first);
    let stored = b.model.tab(first).unwrap().url.clone();
    assert!(b.on_extension_note(&crate::extensions::Note::ReloadTab { profile, tab: first.id as u64 }));
    assert_eq!(b.pages[&first].load.as_ref().map(|l| l.0.clone()), Some(stored), "a tab without a page loads its stored address");
    assert!(b.pages[&first].link);
    assert!(b.on_extension_note(&crate::extensions::Note::CloseTab { profile, tab: second.id as u64 }));
    assert!(b.model.tab(second).is_none());
    b.private_space();
    let private = active(&b);
    assert!(!b.on_extension_note(&crate::extensions::Note::CloseTab { profile, tab: private.id as u64 }), "never in the private space");
    assert!(b.model.tab(private).is_some());
}

#[test]
fn a_permission_the_component_cannot_place_in_a_frame_is_never_remembered() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let ask = |id: u64| json!({ "id": id, "kind": "location", "origin": "https://geo.test", "topOrigin": "" });
    b.on_event(key, "prompt", &ask(1));
    b.answer(1, true, true, "", "", "");
    b.outbox.clear();
    b.on_event(key, "prompt", &ask(2));
    assert_eq!(b.pages[&key].prompts.len(), 1, "asked again");
    assert!(b.outbox.is_empty());
}

#[test]
fn a_top_page_permission_is_remembered_at_standard_only() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let ask = |id: u64| json!({ "id": id, "kind": "camera", "origin": "https://cam.test", "topOrigin": "https://cam.test" });
    b.on_event(key, "prompt", &ask(1));
    assert!(b.remembers(&b.pages[&key].prompts[0]));
    b.answer(1, true, true, "", "", "");
    b.outbox.clear();
    b.on_event(key, "prompt", &ask(2));
    assert!(b.pages[&key].prompts.is_empty(), "not asked again");
    assert_eq!(b.outbox.last().map(|(_, n, a)| (*n, a.clone())), Some(("answer", json!({ "id": 2, "accept": true }))));
    assert_eq!(b.permissions().len(), 1, "listed in Settings › Protection › Sites");
    b.on_event(key, "committed", &json!({ "url": "https://cam.test/", "title": "", "canGoBack": false }));
    b.set_site_level(Some(ShieldLevel::Strict));
    b.outbox.clear();
    b.on_event(key, "prompt", &ask(3));
    assert_eq!(b.pages[&key].prompts.len(), 1, "asked again under Strict");
    assert!(!b.remembers(&b.pages[&key].prompts[0]));
}

#[test]
fn blocking_a_pages_requests_drops_its_queue() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    for id in 1..=3 {
        b.on_event(key, "prompt", &json!({ "id": id, "kind": "alert", "origin": "https://loud.test", "message": "hi" }));
    }
    b.outbox.clear();
    b.silence(1);
    assert!(b.pages[&key].prompts.is_empty());
    assert_eq!(b.outbox, vec![(key, "answer", json!({ "id": 1, "accept": false, "silence": true }))]);
}

#[test]
fn a_popup_names_its_opener_to_its_view() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.on_event(key, "popup", &json!({ "url": "https://popup.test/" }));
    let popup = b.model.active.unwrap();
    assert_ne!(popup, key);
    let views = crate::snapshot::snapshot(&b, true).views;
    let opener = views.iter().find(|v| v.key == popup).map(|v| v.opener.clone());
    assert_eq!(opener, Some(format!("{}-{}", key.private, key.id)));
}

#[test]
fn a_link_opened_in_split_view_joins_the_page_it_came_from() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.on_event(key, "popup", &json!({ "url": "https://split.test/", "link": true, "split": true }));
    let popup = b.model.active.unwrap();
    assert_ne!(popup, key);
    assert_eq!(b.shown_split().map(|s| s.panes().to_vec()), Some(vec![key, popup]));
    b.on_event(popup, "popup", &json!({ "url": "https://tab.test/" }));
    assert_eq!(b.model.tabs.len(), 3);
    assert!(!b.in_split(b.model.active.unwrap()), "a plain pop-up is a tab of its own");
}

#[test]
fn popups_open_as_new_tabs_and_downloads_are_listed() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.on_event(key, "popup", &json!({ "url": "https://popup.test/" }));
    assert_eq!(b.model.tabs.len(), 2);
    let path = "/home/u/Downloads/a.pdf";
    b.on_download(key, &json!({ "id": "1", "state": "started", "name": "a.pdf", "path": path, "pausable": false }), true);
    b.on_download(key, &json!({ "id": "1", "state": "progress", "done": 50, "total": 200 }), true);
    assert_eq!((b.downloads[0].done, b.downloads[0].total), (50, Some(200)));
    assert_eq!(crate::snapshot::snapshot(&b, true).downloading, Some(0.25));
    b.on_download(key, &json!({ "id": "1", "state": "finished", "name": "a.pdf", "path": path, "url": "https://d.test/a.pdf" }), true);
    assert_eq!(b.downloads.len(), 1);
    assert_eq!(b.downloads[0].state, "finished");
    assert_eq!(b.toast().map(|t| (t.text.as_str(), t.held)), Some(("Downloaded “a.pdf”", false)), "a finished download floats a notice that goes");
    assert_eq!(crate::snapshot::snapshot(&b, true).downloading, None);
    assert_eq!(b.core.disk.downloads(b.model.profile().unwrap().1).unwrap()[0].path, path);
    b.on_download(key, &json!({ "id": "2", "state": "failed", "name": "b.pdf", "message": "Network gone" }), true);
    assert_eq!(b.toast().map(|t| (t.text.as_str(), t.held)), Some(("Download failed: Network gone", true)), "a failure stays until dismissed");
}

#[test]
fn zoom_steps_and_is_kept_per_site() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.on_event(key, "committed", &json!({ "url": "https://z.test/" }));
    b.zoom(1);
    assert_eq!(b.pages[&key].zoom, 1.1);
    let profile = b.model.profile().unwrap().1;
    assert_eq!(b.core.disk.site_zoom(profile, "z.test").unwrap(), Some(1.1));
    b.zoom(0);
    assert_eq!(b.core.disk.site_zoom(profile, "z.test").unwrap(), None);
}

#[test]
fn the_window_reopens_on_its_space_and_tab() {
    let dir = tempfile::tempdir().unwrap();
    let wanted = {
        let mut b = Browser::open(dir.path());
        let key = b.new_tab("https://keep.test/").unwrap();
        b.new_tab("https://other.test/");
        b.activate(key);
        key
    };
    let b = Browser::open(dir.path());
    assert_eq!(b.model.active, Some(wanted));
    assert_eq!(b.active_page().unwrap().load.as_ref().unwrap().0, "https://keep.test/");
}

#[test]
fn a_tab_whose_first_page_never_loaded_reopens_at_it() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut b = Browser::open(dir.path());
        let shown = active(&b);
        b.on_event(shown, "committed", &json!({ "url": "https://a.test/", "title": "A" }));
        b.navigate_in("https://ignored.test/", false);
        b.new_tab(START_URL);
        for typed in ["https://b.test/", "https://c.test/", "https://d.test/"] {
            b.navigate_in(typed, false);
        }
        let other = b.new_tab(START_URL).unwrap();
        b.load(other, "https://extension.test/");
    }
    let b = Browser::open(dir.path());
    let mut urls: Vec<_> = b.model.tabs.iter().map(|t| t.url.as_str()).collect();
    urls.sort();
    assert_eq!(urls, [START_URL, "https://a.test/", "https://d.test/"], "a load the address field did not start is not kept before it commits");
}

#[test]
fn only_the_most_recent_tabs_stay_live() {
    let (_dir, mut b) = browser();
    let first = active(&b);
    for n in 0..browser_core::settings::live_tabs(&b.core.disk) {
        b.new_tab(&format!("https://t{n}.test/"));
    }
    assert!(b.model.lifecycle.live().all(|k| k != first));
    assert!(b.pages[&first].load.is_none(), "a sleeping tab loads again when shown");
    b.activate(first);
    assert!(b.pages[&first].load.is_some());
}

#[test]
fn settings_switch_lists_engine_and_level() {
    let (_dir, mut b) = browser();
    assert_eq!(b.lists().len(), shield::groups::SETTINGS.len());
    b.toggle_setting("block_ads");
    assert_eq!(b.lists(), ["trackers", "malware", "annoyances"]);
    b.set_search_engine(2);
    assert_eq!(b.search_engine(), 2);
    b.set_default_level(ShieldLevel::Strict);
    assert_eq!(b.default_level(), ShieldLevel::Strict);
    assert_eq!(b.pages[&active(&b)].level, ShieldLevel::Strict);
}

#[test]
fn a_blocked_popup_opens_in_a_new_tab_only_on_the_users_offer_and_once() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    let blocked = json!({ "url": "https://docs.test/win", "reason": "shield", "popup": true });
    for _ in 0..3 {
        b.on_event(key, "blocked", &blocked);
    }
    assert_eq!(b.model.tabs.len(), 1, "the page alone never opens it");
    let Some(Notice::NewTab { key: opener, ref url, ref message }) = b.notice else { panic!("{:?}", b.notice) };
    assert_eq!((opener, url.as_str(), message.as_str()), (key, "https://docs.test/win", "Blocked a pop-up window to docs.test."));
    b.open_blocked_popup();
    assert_eq!(b.model.tabs.len(), 2);
    assert_eq!(b.active_page().unwrap().load.as_ref().unwrap().0, "https://docs.test/win");
    assert_eq!(b.notice, None);
    b.open_blocked_popup();
    assert_eq!(b.model.tabs.len(), 2, "the offer is used once");

    for url in ["javascript:alert(1)", "file:///etc/passwd", "not a url"] {
        b.on_event(key, "blocked", &json!({ "url": url, "reason": "shield", "popup": true }));
        assert!(matches!(b.notice, Some(Notice::Message(_))), "no offer for {url}");
    }

    b.private_space();
    let private = active(&b);
    b.on_event(private, "blocked", &blocked);
    b.switch_space_by_user(0);
    let tabs = b.model.tabs.len();
    b.open_blocked_popup();
    assert_eq!(b.model.tabs.len(), tabs, "a private tab's pop-up never opens in another space");
}

#[test]
fn tiles_leave_the_rows_for_the_tile_grid_and_come_back() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.tile_toggle(key);
    assert_eq!(b.model.tab(key).unwrap().kind, TabKind::Tile);
    assert!(crate::snapshot::rows(&b).iter().all(|r| r.kind != crate::snapshot::RowKind::Tab(key)));
    assert_eq!(crate::snapshot::tiles(&b).iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), [crate::snapshot::RowKind::Tab(key)]);
    b.tile_toggle(key);
    assert_eq!(b.model.tab(key).unwrap().kind, TabKind::Ephemeral);
    assert!(crate::snapshot::tiles(&b).is_empty());
}

#[test]
fn rows_of_tabs_without_a_live_view_are_asleep() {
    let (_dir, mut b) = browser();
    let first = active(&b);
    let second = b.new_tab("https://two.test/").unwrap();
    let asleep = |b: &Browser, key| crate::snapshot::rows(b).into_iter().find(|r| r.kind == crate::snapshot::RowKind::Tab(key)).unwrap().asleep;
    assert!(!asleep(&b, first) && !asleep(&b, second));
    b.sleep_tab(first);
    assert!(asleep(&b, first) && !asleep(&b, second));
    b.activate(first);
    assert!(!asleep(&b, first));
}

#[test]
fn a_playing_tab_stays_awake_beyond_the_live_tab_limit() {
    let (_dir, mut b) = browser();
    let first = active(&b);
    b.on_event(first, "playing", &json!({ "playing": true }));
    for n in 0..browser_core::settings::live_tabs(&b.core.disk) {
        b.new_tab(&format!("https://t{n}.test/"));
    }
    assert!(b.model.lifecycle.live().any(|k| k == first));
    assert!(b.pages[&first].load.is_some());
    b.on_event(first, "playing", &json!({ "playing": false }));
    b.new_tab("https://next.test/");
    assert!(b.model.lifecycle.live().all(|k| k != first));
}

#[test]
fn critical_memory_sleeps_idle_tabs_at_once_and_power_saving_after_ten_minutes() {
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let (idle, _shown) = (b.new_tab("https://idle.test/").unwrap(), b.new_tab("https://shown.test/").unwrap());
    let live = |b: &Browser, key| b.model.lifecycle.live().any(|k| k == key);
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(9 * 60), Pressure::Normal, true);
    b.settle_sleeps();
    assert!(live(&b, idle));
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(11 * 60), Pressure::Normal, true);
    b.settle_sleeps();
    assert!(!live(&b, idle));
    b.activate(idle);
    b.new_tab("https://other.test/");
    b.sleep_idle_tabs(Instant::now(), Pressure::Critical, false);
    b.settle_sleeps();
    assert!(!live(&b, idle), "a tab used a moment ago sleeps when memory is critical");
}

#[test]
fn idle_background_tabs_sleep_after_half_an_hour_or_five_minutes_when_memory_is_short() {
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let pinned = active(&b);
    b.pin_toggle(pinned);
    let playing = b.new_tab("https://play.test/").unwrap();
    b.on_event(playing, "playing", &json!({ "playing": true }));
    let idle = b.new_tab("https://idle.test/").unwrap();
    let shown = b.new_tab("https://shown.test/").unwrap();
    let start = Instant::now();
    let live = |b: &Browser, key| b.model.lifecycle.live().any(|k| k == key);
    b.sleep_idle_tabs(start + Duration::from_secs(6 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(live(&b, idle), "five minutes are not enough while memory is plentiful");
    b.sleep_idle_tabs(start + Duration::from_secs(6 * 60), Pressure::Warning, false);
    b.settle_sleeps();
    assert!(!live(&b, idle) && b.pages[&idle].load.is_none());
    assert!(live(&b, pinned) && live(&b, playing) && live(&b, shown), "pinned, playing and shown tabs stay awake");
    b.activate(idle);
    b.activate(shown);
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(29 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(live(&b, idle));
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(31 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(!live(&b, idle) && live(&b, shown));
}

#[test]
fn a_tab_whose_view_went_with_its_space_is_no_longer_playing_nor_overdue() {
    use std::time::{Duration, Instant};
    let (_dir, mut b) = browser();
    let first = active(&b);
    b.on_event(first, "playing", &json!({ "playing": true }));
    let later = b.new_tab("https://later.test/").unwrap();
    b.save_space(&b.new_space_draft());
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(40 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(!b.playing.contains(&first), "its view is gone, so it no longer plays");
    b.switch_space_by_user(0);
    b.activate(later);
    b.sleep_idle_tabs(Instant::now() + Duration::from_secs(41 * 60), Pressure::Normal, false);
    b.settle_sleeps();
    assert!(b.model.lifecycle.live().any(|k| k == first), "the idle time starts again when its space is shown");
}

#[test]
fn a_page_cannot_swap_an_offer_for_its_own() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.on_event(key, "external", &json!({ "url": "mailto:a@b.test", "origin": "https://x.test" }));
    b.on_event(key, "blocked", &json!({ "url": "https://ads.test/", "reason": "shield", "popup": true }));
    assert!(matches!(b.notice, Some(Notice::External { .. })));
}

#[test]
fn a_held_warning_outlasts_later_toasts_until_dismissed() {
    let (_dir, mut b) = browser();
    b.show_warning("flagged");
    b.show_toast("Zoom 110%", None);
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("flagged"));
    let serial = b.toast().unwrap().serial;
    b.dismiss_toast();
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("Zoom 110%"));
    b.show_toast("Zoom 125%", None);
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("Zoom 125%"), "a harmless toast gives way");
    b.expire_toast(serial);
    assert!(b.toast().is_some(), "an old serial expires nothing");
}

#[test]
fn withdrawing_a_toast_takes_only_the_one_with_that_button() {
    let (_dir, mut b) = browser();
    b.show_warning("flagged");
    b.show_toast("Saved", Some(ToastAction::Reveal("/tmp/a".into())));
    assert!(!b.withdraw_toast(&ToastAction::Reveal("/tmp/b".into())), "no toast has that button");
    assert!(b.withdraw_toast(&ToastAction::Reveal("/tmp/a".into())));
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("flagged"));
    assert!(b.toasts_behind().is_empty());
    b.show_toast("Saved", Some(ToastAction::Reveal("/tmp/a".into())));
    b.dismiss_toast();
    assert!(b.withdraw_toast(&ToastAction::Reveal("/tmp/a".into())), "the shown toast goes too");
    assert!(b.toast().is_none());
}

#[test]
fn the_toasts_waiting_stack_behind_the_shown_one_up_to_what_the_stack_draws() {
    let (_dir, mut b) = browser();
    for text in ["one", "two", "three", "four"] {
        b.show_warning(text);
    }
    b.show_toast("Zoom 110%", None);
    let behind: Vec<_> = b.toasts_behind().into_iter().map(|t| t.text).collect();
    assert_eq!(b.toast().map(|t| t.text.as_str()), Some("one"));
    assert_eq!(behind, ["two", "three"]);
    assert_eq!(behind.len(), browser_core::motion::STACK_SHOWN - 1);
}

#[test]
fn only_entering_lockdown_in_a_profile_that_keeps_data_wipes_it() {
    let (_dir, mut b) = browser();
    assert!(b.shield_wipes_data(ShieldLevel::Lockdown));
    assert!(!b.shield_wipes_data(ShieldLevel::Strict));
    b.set_default_level(ShieldLevel::Lockdown);
    assert!(!b.shield_wipes_data(ShieldLevel::Lockdown), "already in Lockdown");
    b.private_space();
    assert!(!b.shield_wipes_data(ShieldLevel::Lockdown), "a private space keeps nothing");
}

#[test]
fn a_plain_http_load_an_https_only_level_stops_shows_the_https_page() {
    let (_dir, mut b) = browser();
    let key = active(&b);
    b.set_default_level(ShieldLevel::Lockdown);
    let refused = json!({ "url": "https://plain.test/a", "message": "Could not connect: Connection refused", "domain": "g-io-error-quark" });
    b.on_event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://plain.test/a" }));
    b.on_event(key, "failed", &refused);
    let page = b.pages[&key].https.clone().expect("the HTTPS page");
    assert_eq!((page.url.as_str(), b.pages[&key].error.as_ref()), ("https://plain.test/a", None));
    let seq = b.pages[&key].load.as_ref().unwrap().1;
    b.try_https();
    assert_eq!(b.pages[&key].load.as_ref().map(|(u, s)| (u.as_str(), *s > seq)), Some(("https://plain.test/a", true)));
    assert!(b.pages[&key].https.is_none());

    b.on_event(key, "failed", &refused);
    assert!(b.pages[&key].https.as_ref().is_some_and(|p| p.detail().is_some_and(|d| d.ends_with("refused"))), "Try HTTPS failed again");
    b.load(key, "https://plain.test/a");
    b.on_event(key, "failed", &refused);
    assert!(b.pages[&key].https.is_none(), "typed as HTTPS: the engine's error");
    for domain in ["WebKitPolicyError", "g-resolver-error-quark"] {
        b.load(key, "http://plain.test/a");
        b.on_event(key, "shielded", &json!({ "kind": "https_upgrade", "url": "https://plain.test/a" }));
        b.on_event(key, "failed", &json!({ "url": "https://plain.test/a", "message": "x", "domain": domain }));
        assert!(b.pages[&key].https.is_none(), "a content rule or no network: the engine's error, {domain}");
    }
    b.on_event(key, "blocked", &json!({ "url": "http://plain.test/b", "reason": "https_only" }));
    assert!(b.pages[&key].https.is_none() && b.notice.is_some(), "the page's own navigation: a notice");
    b.on_event(key, "blocked", &json!({ "url": "http://plain.test/b", "reason": "https_only", "user": true }));
    assert_eq!(b.pages[&key].https.as_ref().map(|p| p.url.as_str()), Some("https://plain.test/b"));
    b.leave_blocked();
    assert!(b.pages[&key].https.is_none());
}

#[test]
fn switching_to_an_empty_space_puts_the_cursor_in_its_start_field() {
    let (_dir, mut b) = browser();
    b.private_space();
    assert!(b.start_field);
}

#[test]
fn a_switch_the_store_refuses_keeps_its_stored_value_and_warns() {
    let (dir, mut b) = browser();
    let writer = store::Store::open(dir.path()).unwrap();
    writer
        .batch(|s| {
            s.set_setting("held", "on")?;
            b.set_pref(browser_core::prefs::NEW_TAB_START_PAGE, false);
            Ok(())
        })
        .unwrap();
    assert!(b.pref(browser_core::prefs::NEW_TAB_START_PAGE));
    let toast = b.toast().unwrap();
    assert_eq!((toast.text.as_str(), toast.tone), ("Tarn could not save this setting.", browser_core::toast::Tone::Warning));
}

#[test]
fn a_setting_the_store_refuses_keeps_its_stored_value_and_warns() {
    let (dir, mut b) = browser();
    let writer = store::Store::open(dir.path()).unwrap();
    writer
        .batch(|s| {
            s.set_setting("held", "on")?;
            b.toggle_setting(browser_core::theme_fetch::DOWNLOADS_SETTING);
            Ok(())
        })
        .unwrap();
    assert!(b.setting_on(browser_core::theme_fetch::DOWNLOADS_SETTING));
    let toast = b.toast().unwrap();
    assert_eq!((toast.text.as_str(), toast.tone), ("Tarn could not save this setting.", browser_core::toast::Tone::Warning));
}

#[test]
fn a_blocking_switch_the_store_refuses_keeps_its_stored_value_and_warns() {
    let (dir, mut b) = browser();
    let before = b.set_categories();
    let writer = store::Store::open(dir.path()).unwrap();
    writer
        .batch(|s| {
            s.set_setting("held", "on")?;
            b.toggle_set(shield::Category::Malware);
            b.toggle_set(shield::Category::Adult);
            Ok(())
        })
        .unwrap();
    assert_eq!(b.set_categories(), before);
    let toast = b.toast().unwrap();
    assert_eq!((toast.text.as_str(), toast.tone), ("Tarn could not save this setting.", browser_core::toast::Tone::Warning));
}

#[test]
fn a_popup_that_closes_itself_or_only_downloads_returns_to_its_opener() {
    let (_dir, mut b) = browser();
    let opener = b.new_tab("https://a.test/").unwrap();
    b.on_event(opener, "committed", &json!({ "url": "https://a.test/" }));
    b.new_tab("https://b.test/").unwrap();
    b.activate(opener);
    let popup = |b: &mut Browser| {
        b.on_event(opener, "popup", &json!({ "url": "https://login.test/" }));
        b.model.active.filter(|k| *k != opener).expect("the pop-up is in front")
    };
    let login = popup(&mut b);
    b.on_event(login, "closed", &json!({}));
    assert_eq!((b.model.active, b.model.tab(login).is_none()), (Some(opener), true));
    assert!(b.toast().is_none(), "no Undo for a window that closed itself");
    let download = popup(&mut b);
    b.open_link_peek(download, "https://login.test/a.zip");
    let peek = crate::snapshot::peek_tab(&b).unwrap();
    b.only_downloaded(&peek);
    assert!(b.link_peek.is_none() && b.model.tab(download).is_some(), "the peek closes, not the tab it opened from");
    b.only_downloaded(&peek);
    assert!(b.model.tab(download).is_some(), "nor for a peek already closed");
    assert!(b.open_mini_window(&Url::parse("https://a.test/a.zip").unwrap(), false));
    b.only_downloaded(&crate::snapshot::peek_tab(&b).unwrap());
    assert!(!b.mini_window());
    b.only_downloaded(&crate::snapshot::view_tab(download));
    b.only_downloaded(&crate::snapshot::view_tab(opener));
    assert!(b.model.tab(download).is_none() && b.model.tab(opener).is_some(), "only a tab a page opened");
    assert_eq!(b.model.active, Some(opener));
}

#[test]
fn a_failed_download_keeps_its_address_until_try_again_saves() {
    let (_dir, mut b) = browser();
    let key = b.new_tab("https://a.test/").unwrap();
    let failed = json!({ "id": "1", "state": "failed", "name": "a.zip", "message": "Network gone", "url": "https://d.test/a.zip" });
    b.on_download(key, &json!({ "id": "1", "state": "started", "name": "a.zip", "path": "/d/a.zip" }), true);
    assert!(b.toast().is_some_and(|t| t.text.contains("Downloading")), "a start is shown");
    b.on_download(key, &failed, true);
    let listed = |b: &Browser| b.model.profile().map(|(p, id)| b.core.store(p).downloads(id).unwrap()).unwrap();
    let entry = listed(&b).remove(0);
    assert_eq!((entry.url.as_str(), entry.state.as_str()), ("https://d.test/a.zip", "failed"));
    b.retry_download(&entry);
    assert_eq!(b.outbox.last(), Some(&(key, "download", json!({ "replaces": entry.id, "url": "https://d.test/a.zip" }))));
    assert_eq!(listed(&b).len(), 1, "kept until the new download saves");
    b.on_download(key, &json!({ "id": "2", "state": "started", "name": "a.zip", "path": "/d/a.zip", "replaces": entry.id }), true);
    assert!(listed(&b).is_empty());
    let rows = b.downloads.len();
    b.on_download(key, &json!({ "id": "", "state": "failed", "message": "refused", "only": false }), true);
    assert_eq!(b.downloads.len(), rows, "a refusal is said, not listed");
}
