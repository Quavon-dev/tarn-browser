// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn two_windows() -> (tempfile::TempDir, Browser, Browser) {
    let dir = tempfile::tempdir().unwrap();
    let core = Browser::open_core(dir.path());
    let first = Browser::saved_windows(&core).remove(0);
    let themes = themes::Themes::open(&core.disk, &dir.path().join("filters"));
    let mut a = Browser::new(core.clone(), first, None, HashSet::new(), themes.clone());
    a.new_tab("https://first.test/");
    let row = Browser::window_row(&core, SavedWindow::default());
    let b = Browser::new(core, row, None, a.model.lifecycle.live().collect(), themes);
    (dir, a, b)
}

#[test]
fn windows_share_the_core_and_keep_their_own_tabs_and_space() {
    let (_dir, mut a, mut b) = two_windows();
    assert!(Rc::ptr_eq(&a.core, &b.core));
    assert_eq!(a.core.disk.windows().unwrap().len(), 2);
    let key = a.new_tab("https://a.test/").unwrap();
    assert_ne!(b.model.active, Some(key), "a tab opened in one window does not take the other's focus");
    a.save_space(&a.new_space_draft());
    assert_ne!(a.model.space_ix, b.model.space_ix, "each window keeps its space");
    b.sync_shared();
    assert_eq!(b.model.spaces.len(), a.model.spaces.len(), "a space made in one window shows in the other");
}

#[test]
fn a_tab_dragged_out_opens_alone_in_a_temporary_window_that_takes_it_along() {
    let (_dir, mut a, b) = two_windows();
    let (kept, torn) = (a.new_tab("https://kept.test/").unwrap(), a.new_tab("https://torn.test/").unwrap());
    let (row, plan) = a.tear_off(torn).unwrap();
    assert!(plan.confined.is_some(), "temporary is the default");
    assert_eq!((a.model.tab(torn), a.model.active), (None, Some(kept)), "the window shows another tab");
    let themes = b.themes.clone();
    let mut c = Browser::new(a.core.clone(), row, Some(plan), HashSet::new(), themes);
    assert_eq!((c.model.spaces.len(), c.model.active), (1, Some(torn)));
    let temporary = plan.confined.map(|(_, id)| id);
    a.model.reload_spaces(&a.core);
    assert!(a.model.spaces.iter().all(|s| Some(s.space.id) != temporary), "other windows do not list its space");
    c.close_window();
    assert!(a.core.disk.tab(torn.id).is_err(), "its tabs go with the window");
}

#[test]
fn a_mini_window_closes_with_its_space_deleted_elsewhere_and_with_its_window() {
    let (_dir, mut a, mut b) = two_windows();
    a.save_space(&a.new_space_draft());
    let space = a.model.current_space().map(|s| (s.private, s.space.id)).unwrap();
    assert!(a.open_app_links(&["https://mini.test/".to_owned()]));
    b.sync_shared();
    b.delete_space(space);
    a.sync_shared();
    assert!(!a.mini_window(), "its space is gone");
    assert!(a.open_app_links(&["https://mini.test/".to_owned()]));
    a.close_window();
    assert!(a.link_peek.is_none());
}

#[test]
fn a_tab_closed_in_one_window_leaves_the_other_on_sync() {
    let (_dir, mut a, mut b) = two_windows();
    let shared = b.new_tab("https://both.test/").unwrap();
    a.sync_shared();
    a.activate(shared);
    a.close_tab(shared);
    b.sync_shared();
    assert!(b.model.tab(shared).is_none());
    assert!(!b.pages.contains_key(&shared));
    assert!(b.model.active.is_some_and(|k| k != shared), "the window shows another tab");
}

#[test]
fn private_and_burner_spaces_stay_per_window_and_burn_with_their_window() {
    let (_dir, mut a, mut b) = two_windows();
    a.private_space();
    b.private_space();
    assert_eq!(a.model.profile(), b.model.profile(), "windows share the one private session");
    a.open_burner();
    let burner = a.model.profile().unwrap().1;
    b.sync_shared();
    assert!(b.model.spaces.iter().all(|s| s.space.profile_id != burner), "another window never shows the burner");
    let row = a.window().id;
    a.close_window();
    assert!(a.released.len() == 1 && !a.core.profiles.borrow().contains_key(&(true, burner)));
    assert!(a.core.disk.windows().unwrap().iter().all(|w| w.id != row), "a closed window's row goes");
    assert_eq!(b.core.disk.windows().unwrap().len(), 1);
}

#[test]
fn a_new_window_row_keeps_its_size_for_the_next_launch() {
    let (dir, a, mut b) = two_windows();
    b.set_window_size(900., 700.);
    let id = b.window().id;
    drop((a, b));
    let core = Browser::open_core(dir.path());
    let rows = Browser::saved_windows(&core);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|w| w.id == id && w.width == 900. && w.height == 700.));
}

#[test]
fn a_download_shows_in_every_window_and_is_recorded_once() {
    let (_dir, mut a, mut b) = two_windows();
    let key = a.model.active.unwrap();
    let profile = a.model.profile().unwrap().1;
    let finished = json!({ "id": "3", "state": "finished", "name": "f.zip", "path": "/d/f.zip", "url": "https://d.test/f.zip" });
    a.on_download(key, &finished, true);
    b.on_download(key, &finished, false);
    assert_eq!((a.downloads.len(), b.downloads.len()), (1, 1));
    assert_eq!(a.core.disk.downloads(profile).unwrap().len(), 1);
}

#[test]
fn a_tab_is_live_in_one_window_at_a_time() {
    let (_dir, mut a, mut b) = two_windows();
    let first = a.model.active.unwrap();
    assert_ne!(b.model.active, Some(first), "a new window does not open on a tab another window shows");
    b.sync_shared();
    b.activate(first);
    a.elsewhere = b.model.lifecycle.live().collect();
    a.give_up(first);
    assert!(a.model.lifecycle.live().all(|k| k != first));
    assert!(a.model.active.is_some_and(|k| k != first), "the window that gave the tab up shows another");
    assert!(!a.pages.contains_key(&first), "it loads the stored address again if shown here later");
}

#[test]
fn closing_a_tab_never_takes_the_neighbour_another_window_shows() {
    let (_dir, mut a, mut b) = two_windows();
    let left = a.model.active.unwrap();
    let right = b.new_tab("https://right.test/").unwrap();
    a.sync_shared();
    a.elsewhere = b.model.lifecycle.live().collect();
    a.close_tab(left);
    assert_ne!(a.model.active, Some(right));
    assert_eq!(a.forgotten, [left], "the shell tells other windows which tabs went");
}

#[test]
fn a_sleeping_tab_keeps_its_address_title_and_file_when_it_is_moved_or_closed() {
    let (dir, mut a, mut b) = two_windows();
    let home = a.model.space_ix;
    a.save_space(&a.new_space_draft());
    let (other, elsewhere) = (a.model.space_ix, a.model.current_space().unwrap().space.id);
    a.switch_space(home);
    let path = dir.path().join("notes.html");
    std::fs::write(&path, "<p>notes").unwrap();
    let url = browser_core::open_file::url_for(&path).unwrap();
    let file = a.open_file(&url).unwrap();
    a.core.disk.update_tab_page(file.id, url.as_str(), "Notes").unwrap();
    a.model.reload_space(&a.core);
    let saved = |b: &Browser| b.core.disk.tab(file.id).map(|t| (t.url, t.title)).unwrap();
    let kept = (url.to_string(), "Notes".to_owned());
    for ix in [other, home, other] {
        a.move_to_space(file, ix);
        assert_eq!(saved(&a), kept, "no page was open to read them from");
        a.model.space_ix = ix;
        a.model.reload_space(&a.core);
    }
    assert_eq!(a.core.disk.tab(file.id).unwrap().space_id, elsewhere);

    b.sync_shared();
    b.opened_elsewhere = a.opened_files().collect();
    b.switch_space(other);
    b.activate(file);
    assert!(b.pages[&file].file, "another window opens the file too");
    b.load(file, "file:///etc/hosts");
    assert!(!b.pages[&file].file, "and no other one");

    a.close_tab(file);
    let (_, closed) = a.model.closed_tabs.pop(&a.model.spaces).unwrap();
    assert_eq!((closed.tabs[0].url.clone(), closed.tabs[0].title.clone()), kept);

    let awake = a.new_tab("https://old.test/").unwrap();
    a.core.disk.update_tab_page(awake.id, "https://old.test/", "Old").unwrap();
    a.model.reload_space(&a.core);
    a.pages.get_mut(&awake).unwrap().url = "https://new.test/".into();
    a.close_tab(awake);
    let (_, closed) = a.model.closed_tabs.pop(&a.model.spaces).unwrap();
    assert_eq!((closed.tabs[0].url.as_str(), closed.tabs[0].title.as_str()), ("https://new.test/", ""), "never the title of the page before");

    let loading = a.new_tab("https://slow.test/").unwrap();
    a.core.disk.update_tab_page(loading.id, "https://slow.test/", "Slow").unwrap();
    a.model.reload_space(&a.core);
    a.close_tab(loading);
    let (_, closed) = a.model.closed_tabs.pop(&a.model.spaces).unwrap();
    assert_eq!(closed.tabs[0].title, "Slow", "the saved title while its page has none yet");
}

#[test]
fn a_pane_moved_to_another_space_leaves_the_split_of_every_window() {
    let (_dir, mut a, mut b) = two_windows();
    let home = a.model.space_ix;
    a.save_space(&a.new_space_draft());
    let (other, elsewhere) = (a.model.space_ix, a.model.current_space().unwrap().space.id);
    a.switch_space(home);
    let [first, second, third] = ["https://1.test/", "https://2.test/", "https://3.test/"].map(|url| b.new_tab(url).unwrap());
    b.activate(first);
    b.split_with(second);
    b.split_with(third);
    a.model.reload_space(&a.core);
    a.move_to_space(second, other);
    assert_eq!(a.core.disk.tab(second.id).unwrap().space_id, elsewhere);
    b.sync_shared();
    assert_eq!((b.shown_split().map(|s| s.panes().to_vec()), b.model.active), (Some(vec![first, third]), Some(third)));
    a.move_to_space(third, other);
    b.sync_shared();
    assert!(b.shown_split().is_none() && !b.splits.contains(first), "the last pane is no split");
    assert!(b.model.active.is_some_and(|k| b.model.tab(k).is_some()));
}
