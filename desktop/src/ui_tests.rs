// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window driven by pointer and keys on Rune's headless runtime: what the state's own tests
//! cannot see, such as a drag reaching the row it is let go on.

use browser_core::command::Connection;
use browser_core::onboarding::tour::Scene;
use browser_core::tabs::TabKey;
use rune::{Color, Cx, Env, Key, KeyEvent, Runtime};
use store::TabKind;

use crate::design;
use crate::state::safety::{Offer, Slim};
use crate::state::sidebar::Subject;
use crate::state::{Layout, State, Theme};
use crate::views::key_id;

fn window(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    window_of((1280.0, 800.0), setup)
}

pub fn window_of(size: (f32, f32), setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = crate::state::tests::fresh();
    s.demo_sidebar();
    setup(&mut s);
    let mut rt = Runtime::new(s, crate::views::view, size, Env::new(true, 1.0));
    rt.on_key = Some(crate::views::number_keys);
    settle(&mut rt);
    rt
}

/// Lets motion come to rest, after telling the window that a test may have changed the state.
fn settle(rt: &mut Runtime<State>) {
    if let Some(setup) = &mut rt.state.setup {
        setup.come_to_rest();
    }
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn what_a_window_at_rest_asks_for_at_every_poll_keeps_one_timer() {
    let asks = |polls: fn(&mut State, &mut rune::Tx) -> bool, s: &mut State| {
        let mut tx = rune::Tx::default();
        for _ in 0..5 {
            tx = rune::Tx::default();
            polls(s, &mut tx);
        }
        (tx.requested().wakes().count(), tx.requested().keyed_wakes().count())
    };
    let mut s = crate::state::tests::fresh();
    s.demo_tabs();
    s.offer("Tab closed", "Undo", |_, _| {});
    let (unkeyed, keyed) = asks(crate::poll_window, &mut s);
    assert_eq!(unkeyed, 0);
    assert!(keyed > 1);
    let (unkeyed, keyed) = asks(|s, tx| crate::poll_settings(s, 0.0, tx), &mut s);
    assert_eq!((unkeyed, keyed), (0, 2), "its own and the message's");
}

fn row(key: TabKey) -> String {
    format!("tab-{}", key_id(key))
}

fn centre(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    rt.find(key).unwrap_or_else(|| panic!("{key} is not on screen"))
}

fn drag(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        rt.pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

#[test]
fn a_tab_dragged_onto_a_folder_goes_in_and_undo_takes_it_out() {
    let mut rt = window(|_| {});
    let folder = rt.state.model.folders[0].id;
    let key = *rt.state.model.ephemeral_keys().first().unwrap();
    let (from, to) = (centre(&rt, &row(key)), centre(&rt, &format!("folder-{folder}")));
    drag(&mut rt, from, to);
    rt.pointer_up(to.0, to.1);
    settle(&mut rt);
    let t = rt.state.model.tab(key).unwrap();
    assert_eq!((t.kind, t.folder_id), (TabKind::Pinned, Some(folder)));
    rt.state.undo_step();
    assert_eq!(rt.state.model.tab(key).unwrap().kind, TabKind::Ephemeral);
}

#[test]
fn a_dragged_tab_snaps_into_folders_and_favorites_and_not_into_the_place_it_came_from() {
    use browser_core::sidebar_lines::Snap;
    let mut rt = window(|_| {});
    let s = &rt.state;
    let (folder, tile) = (s.model.folders[0].id, s.current().tiles[0].key);
    let loose = s.model.tabs.iter().find(|t| t.kind == TabKind::Ephemeral && t.group_id.is_none()).map(|t| s.model.key(t)).unwrap();
    let grouped = s.model.tabs.iter().find(|t| t.group_id.is_some()).map(|t| (s.model.key(t), t.group_id.unwrap())).unwrap();
    let snap = |rt: &Runtime<State>| rt.state.drag.as_ref().unwrap().snap;
    let from = centre(&rt, &row(loose));
    drag(&mut rt, from, (from.0 + 1.0, from.1 + 8.0));
    assert_eq!(snap(&rt), None, "a row of the list");
    rt.pointer_up(from.0, from.1);
    settle(&mut rt);
    for (key, place) in [(format!("folder-{folder}"), Snap::Folder(folder)), (format!("tile-{}", key_id(tile)), Snap::Favorites)] {
        let (from, to) = (centre(&rt, &row(loose)), centre(&rt, &key));
        drag(&mut rt, from, to);
        assert_eq!(snap(&rt), Some(place));
        for x in [from.0 + 1.0, from.0] {
            rt.pointer_move(x, from.1);
            settle(&mut rt);
        }
        assert_eq!(snap(&rt), None, "back out");
        rt.pointer_up(from.0, from.1);
        settle(&mut rt);
    }
    let from = centre(&rt, &row(grouped.0));
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    assert_eq!(snap(&rt), Some(Snap::Group(grouped.1)), "it is there already");
    rt.pointer_up(from.0, from.1);
}

#[test]
fn a_tab_brought_back_to_where_it_was_lifted_stays_there_with_or_without_favorites_and_pins() {
    for bare in [false, true] {
        let mut rt = window(|s| {
            let of = |s: &State, kind| s.model.tabs.iter().filter(|t| t.kind == kind).map(|t| s.model.key(t)).collect::<Vec<_>>();
            of(s, TabKind::Tile).into_iter().for_each(|k| s.toggle_tile(k));
            if bare {
                of(s, TabKind::Pinned).into_iter().for_each(|k| s.toggle_pin(k));
                let folders: Vec<_> = s.model.folders.iter().map(|f| f.id).collect();
                folders.into_iter().for_each(|f| s.core.disk.delete_folder(f).unwrap());
                s.model.reload_space(&s.core);
                s.sync();
            }
        });
        let s = &rt.state;
        assert!(s.current().tiles.is_empty() && s.bar.pinned.is_empty() == bare);
        let key = s.model.tabs.iter().find(|t| t.kind == TabKind::Ephemeral && t.group_id.is_none()).map(|t| s.model.key(t)).unwrap();
        let tabs = |rt: &Runtime<State>| rt.state.zones.iter().find(|(z, _)| *z == crate::drag::Zone::Tabs).unwrap().1[1];
        let (from, top) = (centre(&rt, &row(key)), tabs(&rt));
        drag(&mut rt, from, (from.0, from.1 - 60.0));
        assert!(rt.find("tiles-drop").is_some() && (tabs(&rt) - top).abs() < 0.5, "no list moves");
        for x in [from.0 + 1.0, from.0] {
            rt.pointer_move(x, from.1);
            settle(&mut rt);
        }
        assert!(!rt.state.drag.unwrap().moves());
        rt.pointer_up(from.0, from.1);
        settle(&mut rt);
    }
}

#[test]
fn a_tab_dragged_out_of_its_group_leaves_it() {
    let mut rt = window(|_| {});
    let s = &rt.state;
    let (inside, last) = (s.model.tabs.iter().find(|t| t.group_id.is_some()).map(|t| s.model.key(t)).unwrap(), s.bar.tabs.last().unwrap().clone());
    let last = s.model.ephemeral_keys().into_iter().find(|k| last.item.holds(*k)).unwrap();
    let (from, to) = (centre(&rt, &row(inside)), centre(&rt, &row(last)));
    drag(&mut rt, from, (from.0 - 20.0, to.1 + 4.0));
    rt.pointer_up(from.0 - 20.0, to.1 + 4.0);
    settle(&mut rt);
    assert_eq!(rt.state.model.tab(inside).unwrap().group_id, None);
}

#[test]
fn a_tab_dragged_onto_the_page_opens_beside_it() {
    let mut rt = window(|_| {});
    let shown = rt.state.model.active.unwrap();
    let key = rt.state.model.ephemeral_keys().into_iter().find(|k| *k != shown).unwrap();
    let from = centre(&rt, &row(key));
    drag(&mut rt, from, (1100.0, 400.0));
    assert!(rt.find("split-drop").is_some(), "the side it will take is shown");
    rt.pointer_up(1100.0, 400.0);
    settle(&mut rt);
    assert_eq!(rt.state.on_screen(), [shown, key]);
    assert!(rt.find("split-column").is_some() && rt.find("split-menu").is_some());
    let line = centre(&rt, "split-column");
    drag(&mut rt, line, (line.0 + 150.0, line.1));
    rt.pointer_up(line.0 + 150.0, line.1);
    settle(&mut rt);
    let wide = rt.state.splits.of(shown).unwrap().shares()[0].1.2;
    assert!(wide > 0.6, "the divider follows the pointer: {wide}");
    // A press in the other pane makes it the shown one.
    rt.pointer_down(500.0, 400.0);
    rt.pointer_up(500.0, 400.0);
    settle(&mut rt);
    assert_eq!(rt.state.model.active, Some(shown));
}

fn on_top(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    window(|s| {
        s.layout = Layout::TopTabs;
        setup(s);
    })
}

/// Tabs on top that share a wide window's row, narrower than they may grow and wider than they must stay.
fn a_full_row() -> Runtime<State> {
    window_of((2560.0, 800.0), |s| {
        s.layout = Layout::TopTabs;
        (0..6).for_each(|n| s.new_tab(&format!("https://{n}.test/")));
    })
}

fn top(key: TabKey) -> String {
    format!("top-tab-{}", key_id(key))
}

fn press(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn strike(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt);
}

/// A second click in the middle of the large card `key` opens its menu there, inside the window.
fn opens_its_menu_at_the_pointer(rt: &mut Runtime<State>, key: &str, size: (f32, f32)) {
    let (x, y) = centre(rt, key);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
    let menu = rt.presented(&format!("menu-{key}-at-pointer")).unwrap().0;
    let near = |at: f32, from: f32, long: f32| (from - 12.0..=from + long + 12.0).contains(&at);
    assert!(near(x, menu[0], menu[2]) && near(y, menu[1], menu[3]), "{key} {size:?}: {menu:?} at {x}, {y}");
    assert!(menu[0] >= 0.0 && menu[1] >= 0.0 && menu[0] + menu[2] <= size.0 && menu[1] + menu[3] <= size.1, "{key} {size:?}: {menu:?}");
    strike(rt, Key::Escape);
    assert!(rt.state.menu.is_none() && rt.find(&format!("{key}-at-pointer")).is_none());
}

/// Where the pointer has to be to close `key` on top.
fn cross(rt: &Runtime<State>, key: TabKey) -> (f32, f32) {
    centre(rt, &format!("top-close-{}", key_id(key)))
}

#[test]
fn tabs_on_top_close_one_after_another_under_a_pointer_that_does_not_move() {
    let keys = |rt: &Runtime<State>| rt.state.current().pinned.iter().chain(&rt.state.current().tabs).map(|t| t.key).collect::<Vec<_>>();
    let width = |rt: &Runtime<State>, key| rt.presented(&top(key)).unwrap().0[2];
    let mut rt = a_full_row();
    let was = keys(&rt)[rt.state.current().pinned.len()..].to_vec();
    let (at, wide) = (cross(&rt, was[3]), width(&rt, was[0]));
    assert!(wide < crate::design::size::TOP_TAB, "the row is full");
    rt.pointer_move(at.0, at.1);
    rt.frame(1.0 / 60.0);
    for closed in 3..7 {
        press(&mut rt, at);
        // A quick hand: about eight clicks a second.
        (0..8).for_each(|_| _ = rt.frame(1.0 / 60.0));
        assert!(!keys(&rt).contains(&was[closed]) && keys(&rt).contains(&was[closed + 1]), "each click closes the tab under it");
    }
    settle(&mut rt);
    assert!((width(&rt, was[0]) - wide).abs() < 0.5 && (cross(&rt, was[7]).0 - at.0).abs() < 0.5);
    rt.pointer_move(at.0, 400.0);
    rt.frame(1.0 / 60.0);
    let part = width(&rt, was[0]);
    settle(&mut rt);
    let shared = width(&rt, was[0]);
    assert!(wide - 0.5 <= part && part < shared, "the row settles once the pointer is gone");

    rt.pointer_move(at.0, at.1);
    let at = cross(&rt, was[7]);
    press(&mut rt, at);
    settle(&mut rt);
    assert!((width(&rt, was[0]) - shared).abs() < 0.5);
    rt.state.new_tab("https://another.test/");
    settle(&mut rt);
    assert!(rt.state.top_width().is_none(), "a new tab ends it");
}

#[test]
fn closing_the_last_tab_on_top_brings_the_one_before_it_under_the_pointer() {
    let mut rt = a_full_row();
    let keys: Vec<TabKey> = rt.state.current().pinned.iter().chain(&rt.state.current().tabs).map(|t| t.key).collect();
    let (last, before) = (keys[keys.len() - 1], keys[keys.len() - 2]);
    let at = cross(&rt, last);
    rt.pointer_move(at.0, at.1);
    press(&mut rt, at);
    settle(&mut rt);
    assert!((cross(&rt, before).0 - at.0).abs() < 0.5);
}

#[test]
fn closed_rows_make_room_at_once_with_reduce_motion_and_smoothly_without() {
    for still in [false, true] {
        for layout in [Layout::Sidebar, Layout::TopTabs] {
            let mut rt = window(|s| {
                s.layout = layout;
                s.prefs.reduce_motion = still;
            });
            let loose: Vec<TabKey> =
                rt.state.model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral && t.group_id.is_none()).map(|t| rt.state.model.key(t)).collect();
            let [closed, next] = loose[..2] else { panic!("two tabs") };
            let (name, shut) = if layout == Layout::Sidebar { (row as fn(TabKey) -> String, "close") } else { (top as fn(TabKey) -> String, "top-close") };
            let (place, was) = (centre(&rt, &name(closed)), centre(&rt, &name(next)));
            let at = centre(&rt, &format!("{shut}-{}", key_id(closed)));
            rt.pointer_move(at.0, at.1);
            press(&mut rt, at);
            rt.frame(1.0 / 60.0);
            let drawn = rt.presented(&name(next)).unwrap().0;
            let now = (drawn[0] + drawn[2] / 2.0, drawn[1] + drawn[3] / 2.0);
            let off = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
            assert_eq!(off(now, place) < 0.5, still, "{layout:?}");
            settle(&mut rt);
            assert!(off(centre(&rt, &name(next)), place) < 0.5 && off(was, place) > 1.0);
        }
    }
}

fn let_go(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn tabs_on_top_are_dragged_to_a_new_place_onto_a_favorite_and_back() {
    let mut rt = on_top(|_| {});
    let order = |rt: &Runtime<State>| rt.state.current().tabs.iter().map(|t| t.key).collect::<Vec<_>>();
    let was = order(&rt);
    let to = centre(&rt, &top(was[2]));
    let from = centre(&rt, &top(was[0]));
    drag(&mut rt, from, to);
    assert!(rt.find("lifted").is_some(), "the lifted copy follows the pointer");
    assert!(centre(&rt, &top(was[1])).0 < centre(&rt, &top(was[2])).0 && centre(&rt, &top(was[2])).0 < to.0, "the tabs it passed close up");
    let_go(&mut rt, to);
    assert_eq!(order(&rt)[..3], [was[1], was[2], was[0]]);

    let tile = centre(&rt, &top(rt.state.current().tiles[0].key));
    let from = centre(&rt, &top(was[0]));
    drag(&mut rt, from, tile);
    assert!(rt.find("top-tile-drop").is_some(), "the place it will take is marked");
    let ([x, _, w, h], _) = rt.presented("lifted").unwrap();
    // The box around a tile tilted by two degrees.
    let (sin, cos) = 2f32.to_radians().sin_cos();
    let side = crate::design::size::TAB * (sin + cos);
    assert!([x + w / 2.0 - tile.0, w - side, h - side].iter().all(|off| off.abs() < 0.01), "it shrinks to a tile under the pointer");
    let_go(&mut rt, tile);
    assert_eq!(rt.state.current().tiles[0].key, was[0]);

    let (from, to) = (centre(&rt, &top(was[0])), centre(&rt, &top(was[2])));
    drag(&mut rt, from, to);
    assert!(rt.find("top-tab-drop").is_some());
    let_go(&mut rt, to);
    assert!(rt.state.current().tiles.iter().all(|t| t.key != was[0]) && order(&rt).contains(&was[0]));
}

#[test]
fn the_first_tab_on_top_is_pinned_only_when_dragged_towards_the_zone() {
    let mut rt = on_top(|s| {
        for key in s.model.tabs.iter().map(|t| s.model.key(t)).collect::<Vec<_>>() {
            s.drop_at(key, browser_core::sidebar::DropAt::zone(TabKind::Ephemeral, None, None));
        }
    });
    let key = rt.state.current().tabs[0].key;
    let from = centre(&rt, &top(key));
    drag(&mut rt, from, (from.0 + 12.0, from.1));
    let zone = centre(&rt, "pinned-drop");
    let_go(&mut rt, (from.0 + 12.0, from.1));
    assert_eq!(rt.state.model.tab(key).unwrap().kind, TabKind::Ephemeral, "a small nudge leaves it");
    drag(&mut rt, from, zone);
    let_go(&mut rt, zone);
    assert_eq!(rt.state.model.tab(key).unwrap().kind, TabKind::Pinned);
}

#[test]
fn a_tab_on_top_dragged_onto_the_page_opens_beside_it() {
    let mut rt = on_top(|_| {});
    let shown = rt.state.model.active.unwrap();
    let key = rt.state.model.ephemeral_keys().into_iter().find(|k| *k != shown).unwrap();
    let from = centre(&rt, &top(key));
    drag(&mut rt, from, (1100.0, 400.0));
    assert!(rt.find("split-drop").is_some());
    let_go(&mut rt, (1100.0, 400.0));
    assert_eq!(rt.state.on_screen(), [shown, key]);
}

#[test]
fn a_click_and_the_keyboard_show_a_tab_in_either_layout() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| s.layout = layout);
        let keys = rt.state.model.ephemeral_keys();
        let name = if layout == Layout::Sidebar { row(keys[1]) } else { top(keys[1]) };
        rt.click(&name);
        settle(&mut rt);
        assert_eq!(rt.state.model.active, Some(keys[1]));
        let title = rt.state.tab(keys[2]).unwrap().title.clone();
        rt.focus_by_role("tab", &title);
        rt.key(KeyEvent::from(Key::Text(" ".into())));
        settle(&mut rt);
        assert_eq!(rt.state.model.active, Some(keys[2]), "{layout:?}");
    }
    let mut rt = window(|_| {});
    let folder = rt.state.model.folders[0].id;
    let open = rt.state.model.expanded.contains(&folder);
    rt.focus_by_role("button", "Reading, 1 tab");
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    settle(&mut rt);
    assert_ne!(rt.state.model.expanded.contains(&folder), open);
}

#[test]
fn the_gestures_bar_lies_under_the_page_and_opens_the_deck() {
    let mut rt = window(|s| s.set_layout(Layout::Gestures));
    let (page, bar) = (rt.presented("page-area").unwrap().0, rt.presented("gestures-bar").unwrap().0);
    assert!(page[1] + page[3] <= bar[1] && bar[1] + bar[3] <= 800.0, "{page:?} {bar:?}");
    assert!(rt.find("sidebar").is_none() && rt.find("field").is_some());
    for part in ["gestures-deck", "gestures-active"] {
        rt.click(part);
        settle(&mut rt);
        assert!(rt.state.tools.deck.is_some() && rt.find("gestures-bar").is_some(), "{part}");
        rt.click(part);
        settle(&mut rt);
        assert!(rt.state.tools.deck.is_none(), "{part}");
    }
    rt.click("show-sidebar");
    settle(&mut rt);
    assert!(rt.state.docked() && rt.find("gestures-bar").is_none());
}

#[test]
fn the_picture_of_a_page_in_all_tabs_begins_at_its_top_left_corner() {
    let mut rt = window(|s| s.set_layout(Layout::Gestures));
    rt.click("gestures-deck");
    settle(&mut rt);
    let key = rt.state.model.active.unwrap();
    for (w, h) in [(90, 20), (20, 90)] {
        let png = rune::image::encode_png_rgba8(w, h, &[200, 90, 60, 255].repeat((w * h) as usize)).ok();
        rt.update(move |s, _| s.took_picture(key, png));
        settle(&mut rt);
        let card = rt.presented(&format!("deck-{}", key_id(key))).unwrap().0;
        let picture = rt.presented(&format!("deck-picture-{}", key_id(key))).unwrap().0;
        assert!((picture[0] - card[0]).abs() < 1.0 && (picture[1] - card[1]).abs() < 1.0, "{picture:?} in {card:?}");
        assert!(picture[2] >= card[2] - 1.0 && (picture[2] / picture[3] - w as f32 / h as f32).abs() < 0.05, "it fills the card undistorted: {picture:?}");
    }
}

#[test]
fn escape_puts_a_dragged_tab_back() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| s.layout = layout);
        let name = |k| if layout == Layout::Sidebar { row(k) } else { top(k) };
        let shown = rt.state.model.active.unwrap();
        let key = rt.state.model.ephemeral_keys().into_iter().find(|k| *k != shown).unwrap();
        let from = centre(&rt, &name(key));
        drag(&mut rt, from, (1100.0, 400.0));
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert!(rt.state.drag.is_none() && rt.find("lifted").is_none(), "it goes back at once");
        let_go(&mut rt, (1100.0, 400.0));
        assert_eq!(rt.state.on_screen(), [shown]);
    }
}

#[test]
fn a_header_folds_on_a_click_and_is_named_in_place() {
    let mut rt = window(|_| {});
    let folder = rt.state.model.folders[0].id;
    let inside = rt.state.model.folder_contents(folder).0[0];
    rt.click(&format!("folder-{folder}"));
    settle(&mut rt);
    assert!(rt.find(&row(inside)).is_none());
    rt.state.begin_rename(Subject::Folder(folder));
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Text("Later".into())));
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt);
    assert_eq!((&*rt.state.model.folders[0].name, rt.state.bar.rename.is_none()), ("Later", true));
}

#[test]
fn resting_on_a_tab_shows_its_card_and_leaving_takes_it_away() {
    let mut rt = window(|_| {});
    let key = rt.state.model.ephemeral_keys()[0];
    let at = centre(&rt, &row(key));
    rt.pointer_move(at.0, at.1);
    rt.frame(1.0 / 60.0);
    rt.state.poll_sidebar();
    assert!(rt.state.bar.card.is_none(), "not while the pointer passes");
    std::thread::sleep(browser_core::hover::CARD_DELAY);
    assert!(rt.state.poll_sidebar().0);
    settle(&mut rt);
    assert!(rt.find("hover-card").is_some());
    rt.pointer_move(900.0, 400.0);
    settle(&mut rt);
    assert!(rt.find("hover-card").is_none());
}

#[test]
fn the_sidebar_slides_out_again_under_a_pointer_that_never_reached_it() {
    let mut rt = window(|s| s.sidebar = false);
    for leaves in [false, true] {
        for y in [400.0, 401.0] {
            rt.pointer_move(2.0, y);
            rt.frame(1.0 / 60.0);
        }
        std::thread::sleep(browser_core::hover::OPEN_DELAY * 2);
        rt.state.poll_sidebar();
        assert!(rt.state.bar.peek.open);
        if leaves {
            rt.pointer_move(900.0, 400.0);
        }
        settle(&mut rt);
        std::thread::sleep(browser_core::hover::CLOSE_DELAY);
        rt.state.poll_sidebar();
        settle(&mut rt);
        assert_eq!(rt.state.bar.peek.open, !leaves);
        rt.state.bar.peek.closed();
        settle(&mut rt);
    }
}

#[test]
fn the_hidden_sidebar_slides_in_at_the_edge_and_goes_when_left() {
    let mut rt = window(|s| s.sidebar = false);
    rt.pointer_move(2.0, 400.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(2.0, 401.0);
    rt.frame(1.0 / 60.0);
    std::thread::sleep(browser_core::hover::OPEN_DELAY * 2);
    assert!(rt.state.poll_sidebar().0 && rt.state.bar.peek.open);
    settle(&mut rt);
    let key = rt.state.model.ephemeral_keys()[0];
    assert!(rt.find("peek").is_some());
    let at = centre(&rt, &row(key));
    rt.pointer_move(at.0, at.1);
    settle(&mut rt);
    for y in [400.0, 420.0, 790.0] {
        rt.pointer_move(5.0, y);
        settle(&mut rt);
    }
    std::thread::sleep(browser_core::hover::CLOSE_DELAY);
    rt.state.poll_sidebar();
    settle(&mut rt);
    assert!(rt.state.bar.peek.open, "the strip beside it is part of it");
    rt.pointer_move(900.0, 400.0);
    settle(&mut rt);
    std::thread::sleep(browser_core::hover::CLOSE_DELAY);
    rt.state.poll_sidebar();
    settle(&mut rt);
    assert!(!rt.state.bar.peek.open && rt.find("peek").is_none());
}

#[test]
fn a_sidebar_set_to_hide_itself_makes_room_in_every_window_until_the_switch_is_off() {
    use crate::state::windows;
    use browser_core::prefs::AUTO_HIDE_SIDEBAR;
    let mut rt = window(|s| {
        s.open_window(windows::Start::New, &mut rune::Tx::default());
        s.show(windows::MAIN);
    });
    let second = rt.state.front.clone();
    assert!(rt.find("sidebar-rail").is_some() && !AUTO_HIDE_SIDEBAR.on(&rt.state.core.disk));
    for (on, rail) in [(true, false), (false, true)] {
        rt.state.set_switch(AUTO_HIDE_SIDEBAR, on);
        settle(&mut rt);
        assert_eq!(rt.find("sidebar-rail").is_some(), rail);
        rt.state.show(&second);
        assert_eq!(rt.state.sidebar, rail, "the other window");
        rt.state.show(windows::MAIN);
    }
}

#[test]
fn a_hidden_toolbar_comes_back_at_the_top_edge_and_while_the_address_is_open() {
    use browser_core::prefs::{HIDE_TOOLBAR, SIDEBAR_TOOLBAR, ToolbarDesign};
    let mut rt = window(|s| s.set_toolbar(ToolbarDesign::Classic));
    let shows = |rt: &Runtime<State>| rt.find("lock").is_some();
    let fold = |rt: &mut Runtime<State>| {
        rt.state.poll_sidebar();
        std::thread::sleep(browser_core::hover::CLOSE_DELAY);
        rt.state.poll_sidebar();
        settle(rt);
    };
    assert!(shows(&rt) && !HIDE_TOOLBAR.on(&rt.state.core.disk), "off by default");
    rt.pointer_move(700.0, 400.0);
    rt.state.set_switch(HIDE_TOOLBAR, true);
    settle(&mut rt);
    assert!(!shows(&rt));
    rt.pointer_move(700.0, 3.0);
    settle(&mut rt);
    assert!(shows(&rt), "at the top edge");
    let at = centre(&rt, "lock");
    rt.pointer_move(at.0, at.1);
    settle(&mut rt);
    fold(&mut rt);
    assert!(shows(&rt), "while the pointer is on it");
    rt.pointer_move(700.0, 400.0);
    settle(&mut rt);
    fold(&mut rt);
    assert!(!shows(&rt));
    type Set = fn(&mut State, bool);
    let holds: [(&str, Set); 2] = [("address", |s, on| if on { s.edit_address() } else { s.address = None }), ("site card", |s, on| s.safety.site_card = on)];
    for (what, set) in holds {
        set(&mut rt.state, true);
        settle(&mut rt);
        fold(&mut rt);
        assert!(shows(&rt), "{what}");
        set(&mut rt.state, false);
        settle(&mut rt);
        fold(&mut rt);
        assert!(!shows(&rt), "{what}");
    }
    let elsewhere: [(&str, Set); 3] = [
        ("no sidebar", |s, on| s.sidebar = !on),
        ("address in the sidebar", |s, on| s.set_switch(SIDEBAR_TOOLBAR, on)),
        ("tabs on top", |s, on| s.layout = if on { Layout::TopTabs } else { Layout::Sidebar }),
    ];
    for (what, set) in elsewhere {
        set(&mut rt.state, true);
        settle(&mut rt);
        assert!(shows(&rt), "{what}");
        set(&mut rt.state, false);
        settle(&mut rt);
        assert!(!shows(&rt), "{what}");
    }
    rt.state.set_switch(HIDE_TOOLBAR, false);
    settle(&mut rt);
    assert!(shows(&rt));
}

#[test]
fn a_compact_toolbar_leaves_the_page_more_room() {
    use browser_core::prefs::ToolbarDesign;
    let top = |design| {
        let rt = window(|s| s.set_toolbar(design));
        rt.presented("page-area").unwrap().0[1]
    };
    let [sidebar, classic, compact] = ToolbarDesign::ALL.map(top);
    assert!(sidebar < compact && compact < classic, "{sidebar} {compact} {classic}");
}

#[test]
fn bookmarks_unfold_in_the_sidebar_and_a_closed_folder_is_a_card() {
    use browser_core::prefs::{SIDEBAR_BOOKMARKS, SIDEBAR_CARDS};
    let mut rt = window(|s| {
        let profile = s.model.profile().unwrap().1;
        let folder = s.core.disk.add_bookmark(profile, None, None, "Trips", 1).unwrap().id;
        s.core.disk.add_bookmark(profile, Some(folder), Some("https://lake.test/"), "Lake", 2).unwrap();
    });
    let press = |rt: &mut Runtime<State>, key: &str| {
        rt.click(key);
        settle(rt);
    };
    let mark = |rt: &Runtime<State>, title: &str| {
        let marks = rt.state.bookmarks();
        format!("bookmark-{}", marks.iter().find(|b| b.title == title).unwrap().id)
    };
    assert!(rt.find(&mark(&rt, "Trips")).is_none(), "folded at first");
    press(&mut rt, "bookmarks-header");
    assert!(rt.find(&mark(&rt, "Lake")).is_none());
    let trips = mark(&rt, "Trips");
    press(&mut rt, &trips);
    let lake = mark(&rt, "Lake");
    press(&mut rt, &lake);
    assert_eq!(rt.state.active_tab().map(|t| t.url.clone()).as_deref(), Some("https://lake.test/"));
    rt.state.set_switch(SIDEBAR_BOOKMARKS, false);
    settle(&mut rt);
    assert!(rt.find("bookmarks-header").is_none());
    assert!(rt.state.bar.cards && SIDEBAR_CARDS.on(&rt.state.core.disk));
}

#[test]
fn a_bookmark_in_the_sidebar_is_dragged_past_another_into_a_folder_and_to_the_top() {
    let mut rt = window(|s| {
        let profile = s.model.profile().unwrap().1;
        s.core.disk.add_bookmark(profile, None, None, "Trips", 1).unwrap();
        for (at, name) in ["lake", "hut", "pass"].into_iter().enumerate() {
            s.core.disk.add_bookmark(profile, None, Some(&format!("https://{name}.test/")), name, at as i64 + 2).unwrap();
        }
    });
    let ids: Vec<store::Id> = rt.state.bookmarks().iter().map(|b| b.id).collect();
    let [trips, lake, hut, pass] = ids[..] else { panic!("four bookmarks") };
    let row = |id| format!("bookmark-{id}");
    let inside = |s: &State, parent| s.bookmarks().iter().filter(|b| b.parent_id == parent).map(|b| b.id).collect::<Vec<_>>();
    rt.click("bookmarks-header");
    settle(&mut rt);
    let tabs = rt.state.model.tabs.len();
    let carry = |rt: &mut Runtime<State>, id, to: &str, dy: f32| {
        let (from, to) = (centre(rt, &row(id)), centre(rt, to));
        drag(rt, from, (to.0, to.1 + dy));
        rt.pointer_up(to.0, to.1 + dy);
        settle(rt);
    };
    carry(&mut rt, pass, &row(lake), -10.0);
    assert_eq!(inside(&rt.state, None), [trips, pass, lake, hut]);
    carry(&mut rt, pass, &row(hut), 10.0);
    assert_eq!(inside(&rt.state, None), [trips, lake, hut, pass]);
    carry(&mut rt, lake, &row(trips), 0.0);
    assert_eq!((inside(&rt.state, None), inside(&rt.state, Some(trips))), (vec![trips, hut, pass], vec![lake]));
    carry(&mut rt, pass, "bookmarks-header", 0.0);
    assert_eq!(inside(&rt.state, None), [pass, trips, hut]);
    rt.click(&row(trips));
    settle(&mut rt);
    carry(&mut rt, trips, &row(lake), 0.0);
    assert_eq!(inside(&rt.state, None), [pass, trips, hut], "a folder never goes into itself");
    assert_eq!(rt.state.model.tabs.len(), tabs, "a drag opens nothing");
}

#[test]
fn favorites_take_the_shape_the_user_picks_in_every_window() {
    use browser_core::prefs::TileShape;
    let mut rt = window(|s| {
        for key in s.model.ephemeral_keys().into_iter().take(2) {
            s.drop_at(key, browser_core::sidebar::DropAt::zone(TabKind::Tile, None, None));
        }
    });
    let high = |rt: &Runtime<State>| {
        let key = rt.state.current().tiles[0].key;
        rt.presented(&format!("tile-{}", key_id(key))).unwrap().0[3]
    };
    let own = high(&rt);
    rt.state.set_tab_looks(TileShape::Square.switches());
    settle(&mut rt);
    assert!(high(&rt) > own);
    rt.state.set_tab_looks(TileShape::Wide.switches());
    settle(&mut rt);
    assert_eq!(high(&rt), own, "short tiles are this shell's own look");
}

#[test]
fn the_switcher_shows_its_cards_and_a_click_picks_one() {
    let mut rt = window(|s| {
        s.press_switcher(true);
        s.switcher.as_mut().unwrap().0.shown = true;
    });
    let key = rt.state.switcher.as_ref().unwrap().0.order[2];
    rt.click(&format!("recent-{}", key_id(key)));
    settle(&mut rt);
    assert_eq!((rt.state.model.active, rt.state.switcher.is_none()), (Some(key), true));
}

#[test]
fn the_switcher_holds_every_tab_and_shows_that_there_are_more() {
    let mut rt = window(|s| {
        for n in 0..12 {
            s.new_tab(&format!("https://more-{n}.test/"));
        }
        s.press_switcher(true);
        let open = &mut s.switcher.as_mut().unwrap().0;
        (open.shown, open.index) = (true, 1);
        s.press_switcher(false);
    });
    let order = rt.state.switcher.as_ref().unwrap().0.order.clone();
    assert_eq!(order, browser_core::sidebar::deck(&rt.state.model), "every tab has a card, in the sidebar's order");
    let card = |ix: usize| format!("recent-{}", key_id(order[ix]));
    let shown = |rt: &Runtime<State>| (0..order.len()).filter(|ix| rt.find(&card(*ix)).is_some()).collect::<Vec<_>>();
    let start = shown(&rt);
    let last = *start.last().unwrap();
    assert!(start[0] == 0 && last < order.len() - 1);
    let at = centre(&rt, &card(last - 1));
    rt.wheel_xy(at.0, at.1, -80.0, 0.0);
    settle(&mut rt);
    assert_eq!(shown(&rt).last(), Some(&(last + 1)), "a mouse wheel moves the row by a card a notch");
    rt.wheel_event(rune::WheelEvent::new(-80.0, 0.0).at(at.0, at.1).precise(true));
    settle(&mut rt);
    assert_eq!(shown(&rt).last(), Some(&(last + 3)), "a trackpad moves it as far as it scrolls");
    assert!(shown(&rt).contains(&rt.state.switcher.as_ref().unwrap().0.index), "the picked card stays in sight");
    rt.state.press_switcher(false);
    rt.state.switcher.as_mut().unwrap().0.index = 0;
    rt.state.press_switcher(false);
    settle(&mut rt);
    assert_eq!(shown(&rt).last(), Some(&(order.len() - 1)), "back from the first is the oldest");
}

#[test]
fn the_pointer_picks_a_card_and_lights_it_without_moving_the_row() {
    let mut rt = window(|s| {
        s.press_switcher(true);
        s.switcher.as_mut().unwrap().0.shown = true;
    });
    let order = rt.state.switcher.as_ref().unwrap().0.order.clone();
    let shown: Vec<_> = order.iter().map(|k| format!("recent-{}", key_id(*k))).filter(|k| rt.find(k).is_some()).collect();
    let last = &shown[shown.len() - 2];
    assert!(rt.find("sheen").is_none(), "only the pointer lights a card");
    let at = centre(&rt, last);
    rt.pointer_move(at.0, at.1);
    rt.pointer_move(at.0 + 1.0, at.1);
    settle(&mut rt);
    assert_eq!(format!("recent-{}", key_id(rt.state.switcher.as_ref().unwrap().0.selected())), *last);
    assert!(rt.find("sheen").is_some());
    assert_eq!(centre(&rt, last), at);
}

#[test]
fn the_library_bar_names_each_section_where_it_fits_and_stays_whole_in_a_small_window() {
    use crate::library::Shelf;
    for (size, named) in [((1440.0, 900.0), true), ((1100.0, 700.0), false), ((720.0, 480.0), false)] {
        let mut rt = window_of(size, |s| s.show_shelf(Shelf::Bookmarks));
        let mut end = 0.0;
        for each in Shelf::ALL {
            let [x, _, w, _] = rt.presented(&format!("shelf-{}", each.label())).unwrap().0;
            assert_eq!(w > 50.0, named || each == Shelf::Bookmarks, "{each:?} at {size:?}: {w}");
            assert!(x >= end, "{each:?} at {size:?}");
            end = x + w;
        }
        let [x, _, w, _] = rt.presented("shelf-close").unwrap().0;
        assert!(x >= end && x + w <= size.0, "the cross at {size:?}");
        let search = rt.presented("shelf-search").unwrap().0;
        assert!(search[0] >= 0.0 && search[0] + search[2] <= size.0 && search[2] > 80.0, "the search field at {size:?}: {search:?}");
        let to = centre(&rt, "shelf-Memory");
        press(&mut rt, to);
        settle(&mut rt);
        assert_eq!(rt.state.library.shelf, Some(Shelf::Memory));
        let to = centre(&rt, "shelf-close");
        press(&mut rt, to);
        settle(&mut rt);
        assert_eq!(rt.state.library.shelf, None);
    }
}

#[test]
fn a_page_of_the_library_with_nothing_in_it_says_so_and_can_still_be_searched() {
    use crate::library::Shelf;
    let mut rt = window(|s| s.show_shelf(Shelf::Bookmarks));
    assert!(rt.find("page-empty").is_some() && rt.find("shelf-search").is_some() && rt.find("shelf-rows").is_none());
    rt.update(|s, _| {
        s.demo_library();
        s.refresh_library();
    });
    settle(&mut rt);
    assert!(rt.find("page-empty").is_none() && rt.find("shelf-rows").is_some());
}

#[test]
fn the_downloads_page_shows_what_runs_over_the_days_and_offers_a_failed_one_again() {
    use crate::library::Shelf;
    let mut rt = window(|s| {
        s.demo_library();
        s.show_shelf(Shelf::Downloads);
    });
    let top = |rt: &Runtime<State>, key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key}")).0[1];
    let failed = rt.state.saved_downloads().iter().find(|d| d.state == "failed").unwrap().id;
    let row = format!("download-{failed}-row");
    assert!(top(&rt, "transfer-1-card") < top(&rt, "transfer-2-card") && top(&rt, "transfer-2-card") < top(&rt, "shelf-rows-Today"));
    let ([_, y, _, h], [_, from, _, all]) = (rt.presented(&row).unwrap().0, rt.presented("shelf-rows-Today").unwrap().0);
    assert!(y >= from && y + h <= from + all, "the failed one is listed under its day");
    for (key, there) in [("page-pause-1", crate::native::PAUSES), ("page-cancel-1", true), ("page-saved-1", true)] {
        assert_eq!(rt.find(key).is_some(), there, "{key}");
    }
    assert!(rt.find(&format!("download-{failed}-retry")).is_some());
    for d in rt.state.saved_downloads().iter().filter(|d| d.id != failed) {
        assert!(rt.find(&format!("download-{}-retry", d.id)).is_none());
    }
    rt.click(&format!("download-{failed}-forget"));
    assert_eq!(rt.state.saved_downloads().len(), 2);
    rt.update(|s, _| {
        s.poll_library();
    });
    settle(&mut rt);
    assert!(rt.find(&row).is_none());
    rt.update(|s, _| {
        s.library.query = rune::TextEdit::new("report");
        s.refresh_library();
    });
    settle(&mut rt);
    assert!(rt.find("transfer-1-card").is_none() && rt.state.library.rows.len() == 2, "a heading and its one hit");
}

#[test]
fn the_snippets_shelf_switches_the_expansion_of_names_but_not_from_a_private_space() {
    use crate::library::Shelf;
    use browser_core::snippets::EXPAND;
    let mut rt = window(|s| s.show_shelf(Shelf::Snippets));
    for on in [false, true] {
        rt.click("snippet-expand");
        settle(&mut rt);
        assert_eq!(EXPAND.on(&rt.state.core.disk), on);
    }
    let rt = window(|s| {
        s.private_space();
        s.show_shelf(Shelf::Snippets);
    });
    assert!(rt.find("shelf-Snippets").is_some() && rt.find("snippet-expand").is_none());
}

#[test]
fn a_snippets_text_stands_over_its_key_and_its_card_opens_the_editor() {
    use crate::library::Shelf;
    for size in [(1280.0, 800.0), (760.0, 700.0)] {
        let mut rt = window_of(size, |s| s.demo_entries(Shelf::Snippets));
        let profile = rt.state.model.profile();
        let sig = rt.state.core.snippets(profile).iter().find(|sn| sn.name == "sig").unwrap().id;
        assert!(rt.find("snippet-expand").is_some() && rt.find("new-entry").is_some());
        let ([x, _, w, _], [tx, _, tw, _]) = (rt.presented(&format!("entry-{sig}-row")).unwrap().0, rt.presented(&format!("entry-{sig}-more")).unwrap().0);
        assert!(tx > x && tx + tw <= x + w, "the buttons stay in the row");
        rt.click(&format!("entry-{sig}-edit"));
        settle(&mut rt);
        assert!(rt.find("editor-title").is_some());
        rt.click("editor-cancel");
        settle(&mut rt);
        rt.click(&format!("entry-{sig}-row"));
        settle(&mut rt);
        assert!(rt.find("editor-body").is_some());
    }
}

#[test]
fn leaving_a_note_with_escape_puts_the_keyboard_on_its_row() {
    use crate::library::Shelf;
    for size in [(1280.0, 800.0), (760.0, 700.0)] {
        let mut rt = window_of(size, |s| s.demo_entries(Shelf::Notes));
        let id = rt.state.library.rows.iter().find_map(|r| if let crate::library::Row::Entry { id, .. } = r { Some(*id) } else { None }).unwrap();
        if rt.find("editor-title").is_none() {
            rt.click(&format!("entry-{id}-row"));
            settle(&mut rt);
        }
        rt.click("editor-title");
        settle(&mut rt);
        assert_eq!(focused(&mut rt).as_deref(), Some("editor-title"));
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert_eq!(focused(&mut rt), Some(format!("entry-{id}-row")), "{size:?}");
    }
}

#[test]
fn a_bookmark_is_dragged_past_another_and_into_a_folder_and_a_click_opens_it() {
    use crate::library::Shelf;
    let mut rt = window(|s| {
        s.demo_library();
        s.show_shelf(Shelf::Bookmarks);
    });
    let top = |s: &State| s.bookmarks().iter().filter(|b| b.parent_id.is_none()).map(|b| (b.id, b.title.clone())).collect::<Vec<_>>();
    let marks = top(&rt.state);
    assert_eq!(marks.len(), 3);
    let row = |ix: usize| format!("mark-{}-row", marks[ix].0);
    let (from, to) = (centre(&rt, &row(2)), centre(&rt, &row(1)));
    drag(&mut rt, from, (to.0, to.1 - 12.0));
    rt.pointer_up(to.0, to.1 - 12.0);
    settle(&mut rt);
    assert_eq!(top(&rt.state).iter().map(|m| m.0).collect::<Vec<_>>(), [marks[0].0, marks[2].0, marks[1].0]);
    let (from, to) = (centre(&rt, &row(1)), centre(&rt, &row(0)));
    drag(&mut rt, from, to);
    rt.pointer_up(to.0, to.1);
    settle(&mut rt);
    assert_eq!(rt.state.bookmarks().iter().find(|b| b.id == marks[1].0).unwrap().parent_id, Some(marks[0].0));
    let tabs = rt.state.model.tabs.len();
    rt.state.library.query = rune::TextEdit::new(&marks[2].1);
    rt.state.refresh_library();
    settle(&mut rt);
    let from = centre(&rt, &row(2));
    drag(&mut rt, from, (from.0, from.1 + 120.0));
    rt.pointer_up(from.0, from.1 + 120.0);
    settle(&mut rt);
    assert_eq!((rt.state.model.tabs.len(), rt.state.library.shelf), (tabs, Some(Shelf::Bookmarks)), "let go elsewhere in a searched list");
    let at = centre(&rt, &row(2));
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    assert_eq!((rt.state.model.tabs.len(), rt.state.library.shelf), (tabs + 1, None));
}

#[test]
fn bookmark_folders_are_cards_over_two_lists_of_pages_and_a_drag_reaches_across_them() {
    use crate::library::Shelf;
    let mut rt = window(|s| {
        let profile = s.model.profile().unwrap().1;
        let trips = s.core.disk.add_bookmark(profile, None, None, "Trips", 1).unwrap().id;
        s.core.disk.add_bookmark(profile, Some(trips), Some("https://pass.test/"), "pass", 2).unwrap();
        for (at, name) in ["lake", "hut", "map", "tide"].into_iter().enumerate() {
            s.core.disk.add_bookmark(profile, None, Some(&format!("https://{name}.test/")), name, at as i64 + 3).unwrap();
        }
        s.core.disk.add_bookmark(profile, None, None, "Kitchen", 9).unwrap();
        s.show_shelf(Shelf::Bookmarks);
    });
    let named = |s: &State, title: &str| s.bookmarks().iter().find(|b| b.title == title).map(|b| b.id).unwrap();
    let row = |rt: &Runtime<State>, title: &str| format!("mark-{}-row", named(&rt.state, title));
    let order = |s: &State| s.bookmarks().iter().filter(|b| b.parent_id.is_none() && b.url.is_some()).map(|b| b.title.clone()).collect::<Vec<_>>();
    let place = |rt: &Runtime<State>, title: &str| rt.presented(&row(rt, title)).unwrap().0;
    let ([kx, ky, ..], [tx, ty, _, th]) = (place(&rt, "Kitchen"), place(&rt, "Trips"));
    assert!(ky == ty && kx > tx, "the cards lie beside each other");
    let ([lx, ly, ..], [mx, my, ..]) = (place(&rt, "lake"), place(&rt, "map"));
    assert!(ly == my && mx > lx && ly > ty + th, "two lists under them");
    let carry = |rt: &mut Runtime<State>, from: &str, to: (f32, f32)| {
        let from = centre(rt, &row(rt, from));
        drag(rt, from, to);
        assert!(rt.find("lifted").is_some());
        rt.pointer_up(to.0, to.1);
        settle(rt);
    };
    let to = centre(&rt, &row(&rt, "tide"));
    carry(&mut rt, "lake", (to.0, to.1 + 12.0));
    assert_eq!(order(&rt.state), ["hut", "map", "tide", "lake"]);
    let to = centre(&rt, &row(&rt, "Trips"));
    let left = to.0 - 0.4 * place(&rt, "Trips")[2];
    carry(&mut rt, "Kitchen", (left, to.1));
    assert!(place(&rt, "Kitchen")[0] < place(&rt, "Trips")[0]);
    let to = centre(&rt, &row(&rt, "Trips"));
    carry(&mut rt, "map", to);
    assert_eq!(order(&rt.state), ["hut", "tide", "lake"]);
    let trips = named(&rt.state, "Trips");
    press(&mut rt, to);
    settle(&mut rt);
    assert_eq!((rt.state.library.folder, rt.state.library.rows.len()), (Some(trips), 2), "a click opens the folder");
    rt.click("folder-up");
    settle(&mut rt);
    assert_eq!(rt.state.library.folder, None);
}

#[test]
fn the_history_runs_by_day_and_the_week_picks_one_with_a_way_back() {
    use crate::library::{Row, Shelf};
    let mut rt = window(|s| {
        let (private, profile) = s.model.profile().unwrap();
        let store = s.core.store(private);
        let today = store.local_day_start(browser_core::now()).unwrap();
        for (url, at) in [("https://walks.test/map", today), ("https://walks.test/huts", today + 1), ("https://pots.test/", today - 1)] {
            store.add_history(profile, url, url, at, false).unwrap();
        }
        s.show_shelf(Shelf::History);
    });
    let visits = |rt: &Runtime<State>| rt.state.library.rows.iter().filter(|r| matches!(r, Row::Visit { .. })).count();
    let place = |rt: &Runtime<State>, url: &str| rt.presented(&format!("visit-{url}-row")).unwrap().0;
    let ([hx, hy, ..], [mx, my, ..], [px, py, ..]) =
        (place(&rt, "https://walks.test/huts"), place(&rt, "https://walks.test/map"), place(&rt, "https://pots.test/"));
    assert!(mx > hx && my > hy, "a site's further page stands under its first");
    assert!(px == hx && py > my, "the day before follows");
    let week: Vec<i64> = rt.state.library.week.iter().map(|d| d.start).collect();
    rt.click(&format!("week-{}", week[5]));
    settle(&mut rt);
    assert_eq!((rt.state.library.day, visits(&rt)), (Some(week[5]), 1));
    rt.click(&format!("week-{}", week[0]));
    settle(&mut rt);
    assert!(rt.find("page-empty").is_some() && visits(&rt) == 0);
    rt.click("all-days");
    settle(&mut rt);
    assert_eq!((rt.state.library.day, visits(&rt)), (None, 3));
    rt.click("visit-https://pots.test/-remove");
    settle(&mut rt);
    assert_eq!(visits(&rt), 2);
    assert!(rt.find("all-days").is_none());
}

#[test]
fn an_open_note_lies_beside_the_list_and_stays_once_saved() {
    use crate::library::Shelf;
    let mut rt = window(|s| s.demo_entries(Shelf::Notes));
    let place = |rt: &Runtime<State>, key: &str| rt.presented(key).unwrap().0;
    let open = |rt: &Runtime<State>| rt.state.open_note().and_then(|e| e.id);
    let ids: Vec<_> = {
        let profile = rt.state.saved_profile().unwrap();
        rt.state.core.disk.notes(profile).unwrap().iter().map(|n| n.id).collect()
    };
    let other = ids.iter().copied().find(|id| Some(*id) != open(&rt)).unwrap();
    let row = format!("entry-{other}-row");
    let ([lx, _, lw, _], [px, ..]) = (place(&rt, &row), place(&rt, "note-paper"));
    assert!(lx + lw <= px, "the paper is beside the list");
    assert!(rt.find("editor-cancel").is_none(), "nothing changed yet");
    rt.click(&row);
    settle(&mut rt);
    assert_eq!(open(&rt), Some(other));
    rt.key(KeyEvent::from(Key::Text(" and a rope".into())));
    settle(&mut rt);
    assert!(rt.find("editor-cancel").is_some());
    rt.click("editor-save");
    rt.update(|s, _| {
        s.poll_library();
    });
    settle(&mut rt);
    let profile = rt.state.saved_profile().unwrap();
    let saved = rt.state.core.disk.notes(profile).unwrap().into_iter().find(|n| n.id == other).unwrap();
    assert!(saved.body.ends_with(" and a rope"));
    assert_eq!(open(&rt), Some(other));
    assert!(rt.find("editor-cancel").is_none() && rt.find(&row).is_some());
    rt.update(|s, _| {
        s.delete_entry(other);
        s.poll_library();
    });
    settle(&mut rt);
    assert!(rt.find(&row).is_none() && open(&rt).is_some_and(|id| id != other), "the next note takes its place");
}

#[test]
fn an_empty_page_offers_only_what_has_something_to_do() {
    use crate::library::Shelf;
    for (shelf, acts) in [
        (Shelf::History, &["clear-visits"][..]),
        (Shelf::Downloads, &["clear-downloads"]),
        (Shelf::Notes, &["sort-notes", "export-notes"]),
        (Shelf::Memory, &["sleep-idle"]),
    ] {
        let mut rt = Runtime::new(crate::state::tests::fresh(), crate::views::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.state.show_shelf(shelf);
        rt.state.poll_library();
        settle(&mut rt);
        assert!(rt.find("page-empty").is_some() && rt.find("shelf-search").is_some(), "{shelf:?}");
        assert!(acts.iter().all(|key| rt.find(key).is_none()), "{shelf:?}");
    }
}

#[test]
fn return_on_a_folders_button_opens_its_menu_and_on_the_folder_opens_it() {
    use crate::library::Shelf;
    let mut rt = window(|s| {
        s.demo_library();
        s.show_shelf(Shelf::Bookmarks);
    });
    let folder = rt.state.bookmarks().iter().find(|b| b.url.is_none()).unwrap().id;
    let press = |rt: &mut Runtime<State>, key: String| {
        rt.update(|_, tx| tx.focus(key, true));
        settle(rt);
        rt.key(KeyEvent::from(Key::Enter));
        settle(rt);
    };
    press(&mut rt, format!("mark-{folder}-more"));
    assert!(rt.state.menu.is_some() && rt.state.library.folder.is_none());
    rt.state.menu = None;
    settle(&mut rt);
    press(&mut rt, format!("mark-{folder}-row"));
    assert_eq!(rt.state.library.folder, Some(folder));
}

#[test]
fn a_new_note_has_the_keyboard_and_a_click_below_its_text_writes_on() {
    use crate::library::Shelf;
    let mut rt = window(|s| s.demo_entries(Shelf::History));
    rt.click("shelf-search");
    rt.key(KeyEvent::from(Key::Text("lake".into())));
    settle(&mut rt);
    rt.update(|s, _| s.new_entry(Shelf::Notes));
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Text("Tent".into())));
    settle(&mut rt);
    let ([lx, _, lw, _], [bx, _, bw, bh]) = (rt.presented("notes-list").unwrap().0, rt.presented("new-entry").unwrap().0);
    assert!(bw == bh && bx + bw <= lx + lw, "the button is round and in the list");
    rt.click("note-below");
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Text("and pegs".into())));
    settle(&mut rt);
    let note = rt.state.open_note().unwrap();
    assert_eq!(note.texts(), ("Tent", "and pegs"));
    assert!(rt.state.library.query.text.is_empty());
}

#[test]
fn a_narrow_page_shows_the_notes_or_the_open_one() {
    use crate::library::Shelf;
    let mut rt = window_of((760.0, 700.0), |s| {
        s.window_for_tests([760.0, 700.0]);
        s.demo_entries(Shelf::Notes);
    });
    assert!(rt.find("shelf-search").is_some() && rt.find("note-paper").is_none());
    let id = rt.state.core.disk.notes(rt.state.saved_profile().unwrap()).unwrap()[0].id;
    rt.click(&format!("entry-{id}-row"));
    settle(&mut rt);
    assert!(rt.find("shelf-search").is_none() && rt.find("note-paper").is_some());
    rt.click("all-notes");
    settle(&mut rt);
    assert!(rt.find("shelf-search").is_some() && rt.find("note-paper").is_none());
}

#[test]
fn a_folder_dragged_onto_another_goes_in_with_its_tabs() {
    let mut rt = window(|s| {
        s.new_folder(None);
        s.end_rename();
    });
    let (a, b) = (rt.state.model.folders[0].id, rt.state.model.folders[1].id);
    let inside = rt.state.model.folder_contents(a).0;
    assert!(!inside.is_empty());
    let (from, mut to) = (centre(&rt, &format!("folder-{a}")), centre(&rt, &format!("folder-{b}")));
    drag(&mut rt, from, to);
    // Lifted, the folder and its tab left their two rows to the ones below.
    to.1 -= 2.0 * crate::drag::pitch();
    rt.pointer_move(to.0, to.1);
    settle(&mut rt);
    assert!(rt.find("lifted").is_some());
    rt.pointer_up(to.0, to.1);
    settle(&mut rt);
    let s = &rt.state;
    assert_eq!(s.model.folders.iter().find(|f| f.id == a).unwrap().parent_id, Some(b));
    assert_eq!(s.model.folder_contents(b).0, inside, "its tabs went along");
}

#[test]
fn a_tab_let_go_outside_the_window_gets_a_window_of_its_own() {
    let mut rt = window(|s| s.window_for_tests([1280.0, 800.0]));
    let key = *rt.state.model.ephemeral_keys().first().unwrap();
    let from = centre(&rt, &row(key));
    drag(&mut rt, from, (-40.0, 300.0));
    assert!(rt.find("tear-hint").is_some(), "it says what letting go does");
    rt.pointer_up(-40.0, 300.0);
    settle(&mut rt);
    assert!(rt.state.model.tab(key).is_none());
    let torn = rt.state.front.clone();
    rt.state.show(&torn);
    assert_eq!(rt.state.model.active, Some(key));
}

#[test]
fn screen_readers_hear_which_tab_and_settings_page_is_selected() {
    let selected = |rt: &Runtime<State>| -> Vec<String> {
        let nodes = rt.accessibility_tree().nodes;
        let tabs = nodes.iter().filter(|(_, n)| format!("{:?}", n.role()) == "Tab" && n.is_selected() == Some(true));
        tabs.filter_map(|(_, n)| n.label().map(|l| l.to_string())).collect()
    };
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| s.layout = layout);
        let keys: Vec<_> = rt.state.model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral).map(|t| rt.state.model.key(t)).collect();
        for &key in &keys[..2] {
            rt.state.select_key(key);
            settle(&mut rt);
            assert_eq!(selected(&rt), [rt.state.tab(key).unwrap().title.clone()]);
        }
    }
    let mut s = crate::state::tests::fresh();
    s.section = crate::state::Section::Privacy;
    let mut rt = Runtime::new(s, crate::settings::view, (900.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert_eq!(selected(&rt), [crate::state::Section::Privacy.label()]);
}

#[test]
fn a_question_in_settings_leaves_the_keyboard_on_its_button() {
    let mut s = crate::state::tests::fresh();
    s.section = crate::state::Section::Profiles;
    let mut rt = Runtime::new(s, crate::settings::view, (900.0, 900.0), Env::new(true, 1.0));
    rt.set_window_key(Some(crate::state::windows::SETTINGS));
    settle(&mut rt);
    for key in ["delete-profile-data", "item-3"] {
        let at = centre(&rt, key);
        press(&mut rt, at);
        settle(&mut rt);
    }
    assert!(rt.state.menu.is_none());
    assert_eq!(focused(&mut rt).as_deref(), Some("delete-profile-data"));
}

#[test]
fn a_screen_reader_is_led_into_the_page_in_sight_only() {
    let led = |rt: &Runtime<State>| -> Vec<String> {
        let nodes = rt.accessibility_tree().nodes;
        nodes.iter().filter_map(|(_, n)| n.embedded().map(str::to_owned)).collect()
    };
    let mut rt = window(|_| {});
    let keys: Vec<_> = rt.state.model.ephemeral_keys();
    for (at, &key) in keys[..2].iter().enumerate() {
        rt.state.model.tab_mut(key).unwrap().url.clear();
        let mut page = crate::web::tests_page();
        page.accessible = format!(":1.7/page/{at}");
        rt.state.pages.insert(key, page);
    }
    for (at, &key) in keys[..2].iter().enumerate() {
        rt.state.select_key(key);
        settle(&mut rt);
        assert_eq!(led(&rt), [format!(":1.7/page/{at}")]);
    }
    rt.state.pages.get_mut(&keys[1]).unwrap().accessible = ":1.7/page/late".into();
    settle(&mut rt);
    assert_eq!(led(&rt), [":1.7/page/late"], "told after the page was drawn");
    assert!(rt.state.splits.join(keys[1], keys[0]));
    settle(&mut rt);
    let mut both = led(&rt);
    both.sort();
    assert_eq!(both, [":1.7/page/0", ":1.7/page/late"], "each page beside the other");
    rt.state.close_split(keys[0]);
    rt.state.select_key(keys[1]);
    settle(&mut rt);
    assert_eq!(led(&rt), [":1.7/page/late"]);
    rt.state.live_mut(keys[1]).failed = Some("It failed.".into());
    settle(&mut rt);
    assert!(led(&rt).is_empty(), "a card stands in place of the page");
    rt.state.live_mut(keys[1]).failed = None;
    rt.state.model.tab_mut(keys[1]).unwrap().url = "https://a.test/".into();
    settle(&mut rt);
    assert!(led(&rt).is_empty(), "the page is another one than the address names");
}

#[test]
fn the_arrow_keys_move_over_both_rows_of_colours() {
    let group = |s: &mut State| {
        let id = s.model.groups[0].id;
        s.begin_style(Subject::Group(id));
    };
    let space = |s: &mut State| s.edit_space(crate::keys::Command::NewSpace);
    let profile = |s: &mut State| s.edit_space(crate::keys::Command::EditProfile);
    for (key, count, columns, setup) in [("group-colour", 11, 7, group as fn(&mut State)), ("colour", 12, 6, space), ("colour", 12, 6, profile)] {
        let mut rt = window(setup);
        let dots: Vec<_> =
            rt.elements().into_iter().filter(|e| e.role == "radio" && e.key.as_ref().is_some_and(|k| k.starts_with(&format!("{key}-")))).collect();
        let names: std::collections::HashSet<_> = dots.iter().filter_map(|e| e.label.clone()).collect();
        assert_eq!((dots.len(), names.len()), (count, count), "{names:?}");
        assert!(names.contains("Indigo") && names.contains("Vermilion"));
        let at = |i: usize| dots[i].key.clone().unwrap();
        let first = at(0);
        rt.update(|_, tx| tx.focus(first, true));
        settle(&mut rt);
        for (pressed, now) in [(Key::Right, 1), (Key::Down, columns + 1), (Key::Left, columns), (Key::Up, 0)] {
            rt.key(KeyEvent::from(pressed));
            settle(&mut rt);
            assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some(&at(now))), "{}", at(now));
        }
    }
}

/// With keyboard navigation off, as a Mac has it from the start, Tab stops at text fields only.
#[cfg(target_os = "macos")]
#[test]
fn an_open_card_keeps_the_keyboard_and_esc_closes_it() {
    let mut rt = window(|_| {});
    rt.set_full_keyboard_access(false);
    let press = |rt: &mut Runtime<State>, key: Key| {
        rt.key(KeyEvent::from(key));
        settle(rt);
        focused(rt).unwrap_or_default()
    };
    let id = rt.state.model.groups[0].id;
    for closes_from in 1..=3 {
        rt.update(|s, tx| crate::tab_menus::group(s, id, format!("group-{id}"), tx));
        settle(&mut rt);
        press(&mut rt, Key::Tab);
        assert!(rt.state.menu.is_some());
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Down);
        let first = press(&mut rt, Key::Enter);
        assert!(first.starts_with("group-colour-"), "{first}");
        let next = press(&mut rt, Key::Right);
        assert!(next.starts_with("group-colour-") && next != first, "{next}");
        for _ in 1..closes_from {
            assert_eq!(press(&mut rt, Key::Tab), "emoji-field");
        }
        press(&mut rt, Key::Escape);
        assert!(rt.state.bar.style.is_none() && rt.state.menu.is_none());
    }
    for closes_from in 0..=3 {
        rt.update(|s, _| s.edit_space(crate::keys::Command::EditSpace));
        settle(&mut rt);
        assert_eq!(focused(&mut rt).as_deref(), Some("space-name"));
        for _ in 0..closes_from {
            assert_eq!(press(&mut rt, Key::Tab), "colour-hex");
        }
        press(&mut rt, Key::Escape);
        assert!(rt.state.editor.is_none(), "after {closes_from} Tabs");
    }
}

#[test]
fn one_tab_in_edit_space_goes_to_the_next_control_and_esc_still_closes_it() {
    for (page, full, next) in [(false, false, "colour-hex"), (true, false, "colour-hex"), (false, true, "colour-none"), (true, true, "colour-none")] {
        let mut rt = window(|s| {
            let key = s.model.active.filter(|_| page);
            s.pages.extend(key.map(|k| (k, crate::web::tests_page())));
            key.into_iter().for_each(|k| s.live.entry(k).or_default().committed = true);
        });
        rt.set_full_keyboard_access(full);
        for time in 1..=2 {
            rt.update(|s, _| s.edit_space(crate::keys::Command::EditSpace));
            settle(&mut rt);
            let name = rt.state.editor.as_ref().unwrap().name.text.clone();
            rt.key(KeyEvent::from(Key::Tab));
            settle(&mut rt);
            let at = focused(&mut rt);
            rt.key(KeyEvent::from(Key::Text("#1".into())));
            settle(&mut rt);
            let e = rt.state.editor.as_ref().unwrap();
            let typed = (at.as_deref(), e.colour.text.ends_with("#1"), e.name.text == name);
            assert_eq!(typed, (Some(next), !full, true), "page behind: {page}, opened {time} times, name {:?}", e.name.text);
            rt.key(KeyEvent::from(Key::Escape));
            settle(&mut rt);
            assert!(rt.state.editor.is_none(), "page behind: {page}, every control: {full}, opened {time} times");
        }
    }
}

#[test]
fn a_long_list_on_the_start_page_stays_in_the_window_and_follows_the_arrows() {
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| s.model.active = None);
        rt.update(|s, _| s.focus_start());
        settle(&mut rt);
        for typed in ["> ", "s", "h"] {
            strike(&mut rt, Key::Text(typed.into()));
        }
        let count = rt.state.results(&rt.state.start.text.clone()).len();
        assert!(count > 15, "{count}");
        for _ in 0..count - 1 {
            strike(&mut rt, Key::Down);
            let (list, row) = (rt.presented("start-results").unwrap().0, rt.presented(&format!("pick-{}", rt.state.picked)).unwrap().0);
            assert!(list[1] + list[3] <= size.1, "{size:?}: {list:?}");
            assert!(row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3], "{size:?} {}: {row:?} {list:?}", rt.state.picked);
        }
        assert_eq!(rt.state.picked, count - 1);
    }
}

#[test]
fn the_scenes_fill_the_window_with_their_ways_in_view() {
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        for layout in [Layout::Sidebar, Layout::TopTabs, Layout::Gestures] {
            let mut rt = window_of(size, |s| s.begin_setup());
            rt.update(|s, _| s.set_layout(layout));
            settle(&mut rt);
            assert_eq!(rt.state.ground(), None, "the scenes bring their own ground");
            for at in Scene::ALL {
                assert_eq!(rt.state.setup_shown().unwrap().flow.scene(), Some(at));
                assert_eq!(rt.presented("setup").unwrap().0, [0.0, 0.0, size.0, size.1], "{size:?} {layout:?} {at:?}");
                for key in if at.chrome() { &["setup-skip", "setup-next"][..] } else { &["setup-next"] } {
                    let r = rt.presented(key).unwrap().0;
                    assert!(r[0] >= 0.0 && r[0] + r[2] <= size.0 && r[1] >= 0.0 && r[1] + r[3] <= size.1, "{key} {size:?} {layout:?} {at:?}: {r:?}");
                }
                rt.click("setup-next");
                settle(&mut rt);
            }
            assert!(rt.state.setup.is_none() && rt.presented("setup").is_none(), "done");
        }
    }
}

#[test]
fn opening_setup_lets_go_of_the_control_that_had_the_keyboard() {
    let mut rt = window(|_| {});
    strike(&mut rt, Key::Tab);
    assert!(focused(&mut rt).is_some());
    rt.update(|s, _| s.begin_setup());
    settle(&mut rt);
    let (menu, layout) = (rt.state.menu.is_some(), rt.state.layout);
    strike(&mut rt, Key::Enter);
    assert_eq!(rt.state.setup_shown().unwrap().flow.scene(), Some(Scene::Bring));
    assert_eq!((rt.state.menu.is_some(), rt.state.layout), (menu, layout));
}

#[test]
fn a_colour_in_setup_starts_as_light_as_the_look_picked_before() {
    use browser_core::onboarding::{Step, tour::Look};
    let mut rt = window(|s| s.begin_setup());
    let daylight = Look::ALL.iter().position(|l| *l == Look::Daylight).unwrap();
    rt.update(|s, _| s.setup_go(Scene::Look));
    settle(&mut rt);
    rt.click(&format!("setup-look-{daylight}"));
    rt.update(|s, _| s.setup_details());
    settle(&mut rt);
    while rt.state.setup.as_ref().unwrap().flow.step() != Step::Colour {
        rt.click("setup-next");
        settle(&mut rt);
    }
    rt.click("setup-swatch-3");
    settle(&mut rt);
    assert!(!rt.state.drawn_dark.get());
}

#[test]
fn skipping_setup_puts_the_step_back_as_it_was() {
    use browser_core::onboarding::tour::Look;
    let mut rt = window(|s| s.begin_setup());
    let state = |s: &State| (s.theme, s.layout, s.search_engine(), browser_core::frame::chosen(&s.core.disk));
    let was = state(&rt.state);
    rt.update(|s, _| s.setup_go(Scene::Look));
    settle(&mut rt);
    rt.click("setup-look-1");
    rt.click("setup-layout-1");
    settle(&mut rt);
    assert_eq!((rt.state.setup_look_shown(), rt.state.layout), (Some(Look::ALL[1]), Layout::TopTabs));
    assert_eq!(rt.state.theme, crate::state::Theme::Light);
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(rt.state.setup.is_none());
    assert_eq!(state(&rt.state), was);
    assert!(!browser_core::onboarding::needed(&rt.state.core.disk), "a skipped setup does not come back");
}

#[test]
fn setup_shows_the_level_in_force_while_lockdown_is_asked_about() {
    use shield::ShieldLevel;
    let mut rt = window(|s| s.begin_setup());
    rt.update(|s, _| s.setup_go(Scene::Shield));
    settle(&mut rt);
    let was = rt.state.shield();
    rt.click("setup-level-2");
    settle(&mut rt);
    assert_eq!(rt.state.shield(), was, "nothing changes before the answer");
    assert!(rt.state.toast.as_ref().unwrap().text.starts_with("Use Lockdown for the profile"));
    rt.click("toast-action");
    settle(&mut rt);
    assert_eq!(rt.state.shield(), ShieldLevel::Lockdown);
    rt.click("setup-dot-0");
    settle(&mut rt);
    assert_eq!(rt.state.setup_shown().unwrap().flow.scene(), Some(Scene::Hello));
    assert_eq!(rt.state.shield(), ShieldLevel::Lockdown);
}

#[test]
fn the_lockdown_question_leaves_setups_buttons_free_and_goes_with_the_scene() {
    use shield::ShieldLevel;
    let asked = |size| {
        let mut rt = window_of(size, |s| s.begin_setup());
        rt.update(|s, _| s.setup_go(Scene::Shield));
        settle(&mut rt);
        rt.click("setup-level-2");
        settle(&mut rt);
        assert!(rt.state.toast.is_some());
        rt
    };
    let mut wrong = Vec::new();
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = asked(size);
        let q = rt.presented("toast").unwrap().0;
        if q[0] < 0.0 || q[1] < 0.0 || q[0] + q[2] > size.0 || q[1] + q[3] > size.1 {
            wrong.push(format!("{size:?}: the question {q:?} leaves the window"));
        }
        for key in ["toast-action", "toast-close"] {
            let r = rt.presented(key).unwrap().0;
            if r[0] < q[0] || r[1] < q[1] || r[0] + r[2] > q[0] + q[2] || r[1] + r[3] > q[1] + q[3] {
                wrong.push(format!("{size:?}: {key} {r:?} leaves the question {q:?}"));
            }
        }
        let dots = Scene::ALL.map(|scene| format!("setup-dot-{}", scene.index()));
        let buttons = ["setup-level-0", "setup-level-1", "setup-level-2", "setup-next", "setup-skip"].map(str::to_owned);
        for key in buttons.into_iter().chain(dots) {
            let r = rt.presented(&key).unwrap().0;
            if q[0] < r[0] + r[2] && r[0] < q[0] + q[2] && q[1] < r[1] + r[3] && r[1] < q[1] + q[3] {
                wrong.push(format!("{size:?}: the question {q:?} covers {key} {r:?}"));
            }
        }
        for key in ["setup-level-0", "setup-level-1", "setup-next", "setup-skip", "setup-dot-0"] {
            let mut rt = asked(size);
            rt.click(key);
            settle(&mut rt);
            if rt.state.toast.is_some() || rt.presented("toast").is_some() {
                wrong.push(format!("{size:?}: the question stays after {key}"));
            }
            assert_ne!(rt.state.shield(), ShieldLevel::Lockdown, "{key}");
        }
        let words = rt.presented("toast-question").unwrap().0;
        if words[1] < q[1] + 12.0 || words[1] + words[3] > q[1] + q[3] - 12.0 {
            wrong.push(format!("{size:?}: the words {words:?} touch the edge of the question {q:?}"));
        }
        strike(&mut rt, Key::Escape);
        let stays = rt.state.setup_shown().is_some_and(|setup| setup.flow.scene() == Some(Scene::Shield));
        if rt.state.toast.is_some() || !stays {
            wrong.push(format!("{size:?}: Escape closes more or less than the question"));
        }
        assert_ne!(rt.state.shield(), ShieldLevel::Lockdown);
        strike(&mut rt, Key::Escape);
        assert!(rt.state.setup.is_none(), "a second Escape skips the rest");
        let mut rt = asked(size);
        rt.update(|s, _| s.setup_skip());
        if rt.state.toast.is_some() {
            wrong.push(format!("{size:?}: the question outlives setup"));
        }
        let mut rt = asked(size);
        rt.update(|s, _| s.select_slot(1));
        settle(&mut rt);
        assert!(rt.state.model.active.is_some());
        if rt.state.toast.is_some() {
            wrong.push(format!("{size:?}: the question follows into a tab"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn return_after_a_click_in_setup_goes_on_and_after_a_key_picks() {
    use browser_core::onboarding::Step;
    let scene = |rt: &Runtime<State>| rt.state.setup_shown().and_then(|s| s.flow.scene());
    let mut stayed = Vec::new();
    for (at, next, keys) in [
        (Scene::Look, Scene::Shield, &["setup-look-0", "setup-look-1", "setup-look-2", "setup-layout-0", "setup-layout-1"][..]),
        (Scene::Shield, Scene::Card, &["setup-level-0", "setup-level-1", "setup-level-2"]),
    ] {
        for key in keys {
            let mut rt = window(|s| s.begin_setup());
            rt.update(|s, _| s.setup_go(at));
            settle(&mut rt);
            rt.click(key);
            strike(&mut rt, Key::Enter);
            if scene(&rt) != Some(next) {
                stayed.push(key.to_string());
            }
        }
    }
    let mut rt = window(|s| s.begin_setup());
    rt.update(|s, _| s.setup_go(Scene::Bring));
    settle(&mut rt);
    rt.click("setup-source-0");
    strike(&mut rt, Key::Enter);
    if scene(&rt) == Some(Scene::Bring) && rt.state.menu.is_none() && rt.state.setup.as_ref().unwrap().error.is_none() {
        stayed.push("setup-source-0".into());
    }
    let mut rt = at_step(Step::Habits);
    rt.click("setup-habit-0");
    strike(&mut rt, Key::Enter);
    if rt.state.setup.as_ref().unwrap().flow.step() == Step::Habits {
        stayed.push("setup-habit-0".into());
    }
    assert!(stayed.is_empty(), "Return does nothing after a click on {stayed:?}");
    let mut rt = window(|s| s.begin_setup());
    rt.update(|s, _| s.setup_go(Scene::Shield));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("setup-level-1", true));
    settle(&mut rt);
    strike(&mut rt, Key::Enter);
    assert_eq!((scene(&rt), rt.state.shield()), (Some(Scene::Shield), shield::ShieldLevel::Strict));
}

#[test]
fn the_import_question_of_setup_starts_on_importing_all() {
    let mut rt = window(|s| s.begin_setup());
    rt.update(|s, _| {
        s.setup_go(Scene::Bring);
        s.library.import.sources = vec![import::Source { browser: import::Browser::Firefox, label: "work".into(), dir: "/nowhere".into() }];
    });
    settle(&mut rt);
    rt.update(|s, tx| crate::menus::more::import(s, 0, "setup-next".into(), tx));
    settle(&mut rt);
    assert!(rt.state.menu.is_some());
    assert_eq!(focused(&mut rt).as_deref(), Some("item-2"));
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("item-2")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Import All"));
}

#[test]
fn setup_moves_by_key_and_keeps_the_keyboard_on_its_stage() {
    let mut rt = window(|s| s.begin_setup());
    let scene = |rt: &Runtime<State>| rt.state.setup_shown().and_then(|s| s.flow.scene());
    strike(&mut rt, Key::Enter);
    assert_eq!(scene(&rt), Some(Scene::Bring));
    strike(&mut rt, Key::Enter);
    assert_eq!(scene(&rt), Some(Scene::Look), "no browser picked, nothing to ask");
    let mut left = KeyEvent::from(Key::Left);
    left.mods.alt = true;
    rt.key(left);
    settle(&mut rt);
    assert_eq!(scene(&rt), Some(Scene::Bring));
    for _ in 0..20 {
        strike(&mut rt, Key::Tab);
        let at = focused(&mut rt).unwrap();
        assert!(at.starts_with("setup-"), "{at}");
    }
    strike(&mut rt, Key::Escape);
    assert!(rt.state.setup.is_none());
}

#[test]
fn setup_never_opens_in_a_private_space_and_waits_for_its_own() {
    let mut rt = window(|s| s.private_space());
    rt.update(|s, _| s.begin_setup());
    assert!(rt.state.setup.is_none() && rt.state.toast.is_some());
    let mut rt = window(|s| s.begin_setup());
    assert!(rt.state.setup_shown().is_some());
    rt.update(|s, _| s.private_space());
    settle(&mut rt);
    assert!(rt.state.setup.is_some() && rt.state.setup_shown().is_none());
    assert!(rt.presented("setup").is_none());
}

#[test]
fn every_detail_shows_each_step_with_its_ways_and_changes_what_it_asks_about() {
    use browser_core::onboarding::Step;
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| s.begin_setup());
        rt.update(|s, _| s.setup_go(Scene::Card));
        settle(&mut rt);
        rt.click("setup-details");
        settle(&mut rt);
        let steps = rt.state.setup.as_ref().unwrap().flow.steps.clone();
        assert_eq!((steps.first(), steps.last(), steps.len()), (Some(&Step::Address), Some(&Step::Ready), 12));
        for (at, step) in steps.iter().enumerate() {
            assert_eq!(rt.state.setup.as_ref().unwrap().flow.step(), *step);
            let card = rt.presented("setup-page").unwrap().0;
            for key in ["setup-back", "setup-skip", "setup-next"] {
                let Some(r) = rt.presented(key).map(|r| r.0) else {
                    assert_eq!((key, *step), ("setup-skip", Step::Ready));
                    continue;
                };
                assert!(r[0] >= card[0] && r[0] + r[2] <= card[0] + card[2] && r[1] + r[3] <= card[1] + card[3], "{step:?} {key} {size:?}");
            }
            assert!(rt.presented("setup-at").is_some(), "{} of {}", at + 1, steps.len());
            rt.click("setup-next");
            settle(&mut rt);
        }
        assert!(rt.state.setup.is_none(), "Start Browsing on the last step ends setup");
    }
}

fn at_step(step: browser_core::onboarding::Step) -> Runtime<State> {
    let mut rt = window(|s| s.begin_setup());
    rt.update(|s, _| s.setup_details());
    settle(&mut rt);
    while rt.state.setup.as_ref().unwrap().flow.step() != step {
        rt.click("setup-next");
        settle(&mut rt);
    }
    rt
}

#[test]
fn the_theme_store_opens_beside_setup_which_waits_for_the_way_back() {
    use browser_core::onboarding::tour::Scene;
    let mut rt = window(|s| s.begin_setup());
    rt.update(|s, _| s.setup_go(Scene::Look));
    settle(&mut rt);
    rt.click("setup-store");
    settle(&mut rt);
    assert_eq!(rt.state.active_tab().map(|t| t.url.as_str()), Some(engine::tarn_ext::THEME_STORE_URL));
    assert!(rt.state.setup_shown().is_none() && rt.state.toast.is_some());
    rt.click("toast-action");
    settle(&mut rt);
    assert_eq!(rt.state.setup_shown().and_then(|setup| setup.flow.scene()), Some(Scene::Look));
}

#[test]
fn a_colour_picked_in_setup_shows_at_once_and_skip_takes_it_back() {
    use browser_core::onboarding::Step;
    let mut rt = at_step(Step::Colour);
    let shown = |s: &State| (s.theme, browser_core::theme::Selection::load(&s.core.disk));
    let was = shown(&rt.state);
    rt.click("setup-swatch-3");
    settle(&mut rt);
    assert_ne!(shown(&rt.state).1, was.1);
    rt.click("setup-colour-add");
    settle(&mut rt);
    let colours = |rt: &Runtime<State>| rt.state.setup.as_ref().unwrap().flow.choices.tint.as_ref().unwrap().colours.len();
    assert_eq!(colours(&rt), 2);
    rt.click("setup-colour-remove");
    settle(&mut rt);
    assert_eq!(colours(&rt), 1);
    rt.click("setup-skip");
    settle(&mut rt);
    assert_eq!(shown(&rt.state), was);
}

#[test]
fn the_frame_setup_leaves_alone_stays_the_designs_own() {
    use browser_core::{frame, onboarding::Step};
    let chosen = |rt: &Runtime<State>| frame::chosen(&rt.state.core.disk);
    let mut rt = at_step(Step::Search);
    assert_eq!(chosen(&rt), None, "Continue on the frame step picks none");
    rt.click("setup-back");
    settle(&mut rt);
    for (key, margin) in [("setup-frame-1", Some(frame::DEFAULT)), ("setup-frame-2", Some(frame::THIN)), ("setup-frame-0", None), ("setup-frame-3", Some(0))] {
        rt.click(key);
        settle(&mut rt);
        assert_eq!(chosen(&rt), margin, "{key}");
    }
    rt.click("setup-skip");
    settle(&mut rt);
    assert_eq!(chosen(&rt), None);
}

#[test]
fn setup_shows_the_defaults_and_going_through_it_changes_none() {
    use browser_core::{command::engine_key, frame, onboarding::Step, shortcuts::CtrlTab, theme_library};
    let seen = |s: &State| {
        let flow = &s.setup.as_ref().unwrap().flow;
        let engine = s.core.disk.setting(&engine_key(false, flow.profile)).unwrap();
        (flow.choices.clone(), engine, s.theme, s.layout, frame::chosen(&s.core.disk), browser_core::theme::Selection::load(&s.core.disk))
    };
    for way in ["setup-next", "setup-skip"] {
        let mut rt = window(|s| s.begin_setup());
        let was = seen(&rt.state);
        let c = &was.0;
        assert!(c.address_in_sidebar && c.start_page && c.privacy.iter().all(|on| *on) && c.tint.is_none() && c.apps.is_empty());
        assert_eq!((c.ctrl_tab, c.archive, c.habits, c.engine), (CtrlTab::Recent, 0, [false, true, false, true, false], 0));
        assert_eq!((c.glass, c.shield, was.4), (theme_library::system_glass(), shield::ShieldLevel::Standard, None));
        while rt.state.setup.as_ref().unwrap().flow.scene() != Some(Scene::Card) {
            rt.click("setup-next");
            settle(&mut rt);
        }
        rt.click("setup-details");
        settle(&mut rt);
        while let Some(step) = rt.state.setup.as_ref().map(|s| s.flow.step()) {
            assert_eq!(seen(&rt.state), was, "{way} {step:?}");
            rt.click(if step == Step::Ready { "setup-next" } else { way });
            settle(&mut rt);
        }
        rt.update(|s, _| s.begin_setup());
        settle(&mut rt);
        assert_eq!(seen(&rt.state), was, "{way}");
    }
}

#[test]
fn an_app_picked_in_setup_is_pinned_asleep() {
    use browser_core::onboarding::Step;
    let mut rt = at_step(Step::Apps);
    let tiles = |rt: &Runtime<State>| rt.state.model.tabs.iter().filter(|t| t.kind != TabKind::Ephemeral).count();
    let was = tiles(&rt);
    rt.click("setup-app-4");
    settle(&mut rt);
    rt.click("setup-next");
    settle(&mut rt);
    assert_eq!(tiles(&rt), was + 1);
    assert!(rt.state.pages.is_empty() && rt.state.setup_shown().is_some());
    let host = url::Url::parse(browser_core::onboarding::APPS[4].1).unwrap().host_str().unwrap().to_owned();
    let icons = rt.state.core.disk.favicons(rt.state.setup.as_ref().unwrap().flow.profile).unwrap();
    assert!(icons.iter().any(|(site, png)| *site == host && !png.is_empty()), "it has an icon before its first visit");
}

#[test]
fn any_key_or_click_ends_the_intro_and_nothing_moves_where_motion_is_reduced() {
    let first = |s: &mut State| {
        s.model.active = None;
        for (key, value) in browser_core::onboarding::FRESH {
            s.core.disk.set_setting(key, value).unwrap();
        }
    };
    for by_key in [true, false] {
        let mut rt = window(first);
        rt.update(|s, _| s.offer_setup());
        settle(&mut rt);
        assert!(rt.presented("setup-intro").is_some());
        let hint = rt.presented("intro-hint").unwrap().0;
        assert!((hint[0] + hint[2] / 2.0 - 640.0).abs() < 1.0 && (hint[1] + hint[3] - 776.0).abs() < 1.0, "at the bottom centre: {hint:?}");
        let scene = rt.state.setup.as_ref().unwrap().flow.scene();
        if by_key {
            strike(&mut rt, Key::Enter);
        } else {
            rt.click("setup-intro");
            settle(&mut rt);
        }
        assert!(rt.find("setup-intro").is_none() && rt.presented("setup").is_some());
        assert_eq!(rt.state.setup.as_ref().unwrap().flow.scene(), scene, "it ends the intro only");
        rt.update(|s, _| s.offer_setup());
        settle(&mut rt);
        assert!(rt.find("setup-intro").is_none(), "it plays once");
    }
    let mut rt = window(first);
    rt.update(|s, _| {
        s.prefs.reduce_motion = true;
        s.offer_setup();
    });
    settle(&mut rt);
    assert!(rt.find("setup-intro").is_none() && rt.presented("setup").is_some());
}

#[test]
fn setup_run_again_goes_back_to_the_tab_it_covered() {
    for picks_a_tab in [false, true] {
        let mut rt = window(|_| {});
        let keys = rt.state.model.ephemeral_keys();
        rt.update(|s, _| {
            s.select_key(keys[0]);
            s.begin_setup();
        });
        settle(&mut rt);
        assert!(rt.state.setup_shown().is_some() && rt.state.model.active.is_none());
        if picks_a_tab {
            rt.update(|s, _| {
                s.select_key(keys[1]);
                s.model.active = None;
            });
        }
        settle(&mut rt);
        strike(&mut rt, Key::Escape);
        assert_eq!(rt.state.model.active, (!picks_a_tab).then_some(keys[0]));
    }
}

#[test]
fn a_private_space_says_what_it_keeps_below_the_field() {
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| s.theme = crate::state::Theme::Light);
        rt.update(|s, _| s.private_space());
        settle(&mut rt);
        assert!(rt.state.drawn_dark.get());
        let (note, field) = (rt.presented("private-note").unwrap().0, rt.presented("start-field").unwrap().0);
        assert!(note[1] >= field[1] + field[3] && note[1] + note[3] <= size.1, "{size:?}: {note:?} {field:?}");
        assert!(note[0] >= rt.state.sidebar_width && note[0] + note[2] <= size.0, "{size:?}: {note:?}");
        rt.update(|s, _| s.focus_start());
        settle(&mut rt);
        for typed in ["> ", "s", "h"] {
            strike(&mut rt, Key::Text(typed.into()));
            let list = rt.presented("start-results").unwrap().0;
            if let Some((note, _)) = rt.presented("private-note") {
                assert!(note[1] >= list[1] + list[3] && note[1] + note[3] <= size.1, "{size:?}: {note:?} {list:?}");
            }
        }
    }
}

#[test]
fn the_wall_shows_the_easels_alike_in_rows_and_opens_each() {
    use crate::library::Shelf;
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| s.demo_entries(Shelf::Easels));
        rt.update(|s, _| while s.poll_library() {});
        settle(&mut rt);
        let profile = rt.state.saved_profile().unwrap();
        let easels = rt.state.core.disk.easels(profile).unwrap();
        let rects: Vec<_> = easels.iter().map(|e| rt.presented(&format!("entry-{}-row", e.id)).map(|r| r.0)).collect();
        let first = rects[0].unwrap();
        for r in rects.iter().flatten() {
            assert!(r[0] >= rt.state.sidebar_width && r[0] + r[2] <= size.0, "{size:?}: {r:?}");
            assert_eq!(r[2..], first[2..], "{size:?}");
        }
        opens_its_menu_at_the_pointer(&mut rt, &format!("entry-{}-row", easels[0].id), size);
        rt.click("shelf-search");
        for key in [Key::Down, Key::Down, Key::Enter] {
            rt.key(KeyEvent::from(key));
            settle(&mut rt);
        }
        let bar = rt.presented("page-bar").unwrap().0;
        assert!(rt.presented("library-bar").is_none() && bar[0] >= rt.state.sidebar_width && bar[0] + bar[2] <= size.0, "{size:?}: {bar:?}");
        for key in ["easel-back", "easel-note", "easel-add"] {
            let r = rt.presented(key).unwrap().0;
            assert!(r[0] >= bar[0] && r[0] + r[2] <= bar[0] + bar[2], "{key} {size:?}: {r:?} {bar:?}");
        }
        rt.click("easel-back");
        rt.update(|s, _| while s.poll_library() {});
        settle(&mut rt);
        assert!(rt.presented("easel-wall").is_some(), "back on the wall");
        let clip = |e: &store::Easel| {
            let items = rt.state.core.disk.easel_items(profile, e.id).unwrap();
            items.iter().find(|i| i.kind == store::EaselItemKind::Clip).map(|i| (e.id, i.id))
        };
        let (easel, clip) = easels.iter().find_map(clip).unwrap();
        rt.update(move |s, _| s.open_entry(easel));
        rt.update(|s, _| while s.poll_library() {});
        settle(&mut rt);
        let [window, picture] = ["window", "picture"].map(|part| rt.presented(&format!("easel-{part}-{clip}")).unwrap().0);
        assert!((window[0] - picture[0]).abs() < 1.0 && (window[1] - picture[1]).abs() < 1.0, "a clip begins at its page's top left corner");
    }
}

#[test]
fn a_board_keeps_a_long_name_and_the_words_of_its_notes_inside() {
    use crate::library::Shelf;
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| {
            let profile = s.saved_profile().unwrap();
            for _ in 0..4 {
                let easel = s.core.disk.save_easel(profile, None, &"A long walk ".repeat(12)).unwrap();
                browser_core::easel::add_note(&s.core.disk, profile, easel.id, "Walk in from the north side, the path is drier.").unwrap();
            }
            s.show_shelf(Shelf::Easels);
        });
        rt.update(|s, _| while s.poll_library() {});
        settle(&mut rt);
        let profile = rt.state.saved_profile().unwrap();
        let mut seen = 0;
        for easel in rt.state.core.disk.easels(profile).unwrap() {
            let note = rt.state.core.disk.easel_items(profile, easel.id).unwrap()[0].id;
            let board = format!("entry-{}-row", easel.id);
            for (inner, outer) in [(format!("entry-{}-name", easel.id), board), (format!("face-{note}-words"), format!("face-{note}"))] {
                let (Some((i, _)), Some((o, _))) = (rt.presented(&inner), rt.presented(&outer)) else { continue };
                assert!(i[0] >= o[0] && i[0] + i[2] <= o[0] + o[2], "{size:?}: {inner} {i:?} leaves {outer} {o:?}");
                seen += 1;
            }
        }
        assert!(seen > 0, "{size:?}: nothing to see");
    }
}

#[test]
fn a_hand_spreads_for_the_keyboard_and_opens_its_snapshot() {
    use crate::library::Shelf;
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| s.demo_entries(Shelf::Snapshots));
        rt.update(|s, _| while s.poll_library() {});
        settle(&mut rt);
        let id = rt.state.core.disk.snapshots(rt.state.saved_profile().unwrap()).unwrap()[0].id;
        let r = rt.presented(&format!("entry-{id}-row")).unwrap().0;
        assert!(r[0] >= rt.state.sidebar_width && r[0] + r[2] <= size.0, "{size:?}: {r:?}");
        opens_its_menu_at_the_pointer(&mut rt, &format!("entry-{id}-row"), size);
        let spaces = rt.state.spaces.len();
        rt.click(&format!("entry-{id}-row"));
        settle(&mut rt);
        assert_eq!(rt.state.spaces.len(), spaces + 1, "its tabs have a space of their own");
    }
}

#[test]
fn each_page_has_a_tile_on_the_memory_map_and_sleeping_tabs_are_listed_below() {
    use crate::library::Shelf;
    use browser_core::memory::Cost;
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| {
            s.demo_tabs();
            s.show_shelf(Shelf::Memory);
        });
        let tabs: Vec<_> = rt.state.model.tabs.iter().map(|t| rt.state.model.key(t)).collect();
        let costs = |mb: [u64; 4]| tabs.iter().zip(mb).map(|(key, mb)| (*key, Cost { footprint: mb << 20, cpu: Some(1.0), sharing: 1 })).collect();
        let read = |rt: &mut Runtime<State>, mb: [u64; 4]| {
            let costs = costs(mb);
            rt.update(move |s, _| {
                s.take_costs(costs, mb.iter().sum::<u64>() << 20);
                s.poll_library();
            });
            settle(rt);
            rt.update(|s, _| {
                s.poll_library();
            });
            settle(rt);
        };
        rt.update(|s, _| {
            let keys: Vec<_> = s.model.tabs.iter().take(4).map(|t| s.model.key(t)).collect();
            s.pages.extend(keys.into_iter().map(|key| (key, crate::web::tests_page())));
        });
        read(&mut rt, [40, 400, 5, 200]);
        let at = |rt: &Runtime<State>, i: usize| rt.presented(&format!("cost-{}-row", key_id(tabs[i]))).unwrap().0;
        opens_its_menu_at_the_pointer(&mut rt, &format!("cost-{}-row", key_id(tabs[0])), size);
        let area = |r: [f32; 4]| r[2] * r[3];
        for i in 0..4 {
            let r = at(&rt, i);
            assert!(r[0] >= rt.state.sidebar_width && r[0] + r[2] <= size.0 && r[2] > 160.0 && r[3] > 60.0, "{i} at {size:?}: {r:?}");
        }
        assert!(area(at(&rt, 1)) > area(at(&rt, 3)) && area(at(&rt, 3)) > area(at(&rt, 0)), "{size:?}");
        assert!(tabs[4..].iter().all(|key| rt.find(&format!("cost-{}-row", key_id(*key))).is_some()), "the others are listed");
        let (first, second) = (at(&rt, 1), at(&rt, 3));
        rt.click("shelf-search");
        rt.key(KeyEvent::from(Key::Down));
        read(&mut rt, [40, 100, 5, 600]);
        assert_eq!(at(&rt, 1)[..2], first[..2], "the order stays while the page shows");
        assert!(area(at(&rt, 1)) < area(first) && area(at(&rt, 3)) > area(second), "{size:?}");
        rt.click(&format!("cost-{}-sleep", key_id(tabs[3])));
        settle(&mut rt);
        assert!(rt.state.sleeping(tabs[3]) && rt.state.library.shelf == Some(Shelf::Memory));
        rt.click("shelf-search");
        rt.key(KeyEvent::from(Key::Enter));
        settle(&mut rt);
        assert_eq!((rt.state.library.shelf, rt.state.model.active), (None, Some(tabs[1])), "Return shows the picked tab");
    }
}

#[test]
fn the_import_card_offers_each_browser_profile_and_what_comes_with_it() {
    use crate::library::Shelf;
    let source = |browser, label: &str| import::Source { browser, label: label.into(), dir: std::path::PathBuf::from("/nowhere") };
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| {
            s.show_shelf(Shelf::Import);
            let chrome = import::Browser::Chrome;
            s.library.import.sources = vec![source(chrome, "Default"), source(chrome, "Profile 1"), source(import::Browser::Firefox, "work")];
        });
        let card = rt.presented("import-card").unwrap().0;
        assert!(card[0] >= rt.state.sidebar_width && card[0] + card[2] <= size.0 && card[1] + card[3] <= size.1, "{size:?}: {card:?}");
        assert!(rt.find("import-all").is_some());
        assert_eq!(rt.find("import-some").is_some(), browser_core::import::cookies_readable(import::Browser::Chrome));
        for key in ["import-all", "import-some"].into_iter().filter(|key| rt.find(key).is_some()) {
            let button = rt.presented(key).unwrap().0;
            assert!(button[1] + button[3] <= card[1] + card[3], "{size:?}: {key} {button:?} is whole on {card:?}");
        }
        rt.click("source-1");
        settle(&mut rt);
        assert_eq!(rt.state.library.import.picked, 1);
        for (key, picked) in [(Key::Right, 2), (Key::Left, 1), (Key::Right, 2)] {
            strike(&mut rt, key);
            assert_eq!((rt.state.library.import.picked, focused(&mut rt)), (picked, Some(format!("source-{picked}"))));
        }
        for runs in [true, false] {
            rt.update(move |s, _| s.library.import.pretend(runs));
            settle(&mut rt);
            assert_eq!((focused(&mut rt), rt.find("import-all").is_none()), (Some("source-2".into()), runs), "the keyboard waits at the browser");
            assert_eq!(rt.find("import-file").is_none(), runs);
        }
        rt.update(|s, _| s.private_space());
        rt.update(|s, _| s.show_shelf(Shelf::Import));
        rt.update(move |s, _| s.library.import.sources = vec![source(import::Browser::Firefox, "work")]);
        settle(&mut rt);
        assert!(
            rt.find("import-note").is_some() && rt.find("import-all").is_none() && rt.find("import-file").is_none() && rt.find("source-0").is_none(),
            "refused with its reason"
        );
    }
}

#[test]
fn the_bookmarks_page_offers_files_outside_a_private_space() {
    use crate::library::Shelf;
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| s.show_shelf(Shelf::Bookmarks));
        rt.click("marks-more");
        settle(&mut rt);
        let shown = rt.elements();
        for name in ["Import Bookmarks from File…", "Export Bookmarks…"] {
            assert!(shown.iter().any(|e| e.text.as_deref() == Some(name)), "{name} {size:?}");
        }
        rt.update(|s, _| s.private_space());
        rt.update(|s, _| s.show_shelf(Shelf::Bookmarks));
        settle(&mut rt);
        assert!(rt.find("new-mark-folder").is_some() && rt.find("marks-more").is_none());
        let known = rt.state.palette_state();
        assert!([crate::keys::Command::ImportBookmarks, crate::keys::Command::ExportBookmarks].iter().all(|c| !rt.state.runs(*c, &known)));
    }
}

#[test]
fn the_bar_over_the_reader_and_the_source_keeps_every_action_in_a_small_window() {
    type Scene<'a> = (fn(&mut State), &'a str, &'a [&'a str]);
    let reader = ["reader-aloud", "reader-look", "reader-later", "reader-close"];
    let scenes: [Scene; 3] = [
        (|s| s.demo_reader(), "reader-scroll", &reader),
        (|s| s.demo_dev("source"), "source-rows", &["source-copy", "source-close"]),
        (|s| s.demo_dev("json"), "json-rows", &["json-tree", "json-raw", "json-copy", "json-page"]),
    ];
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        for (open, content, actions) in scenes {
            let mut rt = window_of(size, open);
            settle(&mut rt);
            let bar = rt.presented("page-bar").unwrap().0;
            for key in actions {
                let r = rt.presented(key).unwrap_or_else(|| panic!("{key} {size:?}")).0;
                assert!(r[0] >= bar[0] && r[0] + r[2] <= bar[0] + bar[2], "{key} {size:?}: {r:?} {bar:?}");
            }
            assert!(bar[0] >= rt.state.sidebar_width && bar[0] + bar[2] <= size.0, "{content} {size:?}: {bar:?}");
            let below = rt.presented(content).unwrap().0;
            assert!(content == "reader-scroll" || below[1] >= bar[1] + bar[3], "{content} {size:?}: {below:?} {bar:?}");
            rt.click(actions[actions.len() - 1]);
            settle(&mut rt);
            assert!(rt.presented(content).is_none() && rt.presented("page-bar").is_none(), "{content} is left");
        }
    }
}

#[test]
fn every_part_of_an_article_ends_inside_its_column() {
    for size in [(1280.0, 4000.0), (720.0, 4000.0)] {
        let rt = window_of(size, |s| s.demo_reader());
        let all = rt.elements();
        let words = all.iter().filter(|e| e.text.as_deref().is_some_and(|t| t.len() > 100)).map(|e| e.rect).collect::<Vec<_>>();
        assert!(words.len() > 2 && words.iter().all(|r| r[0] + r[2] <= size.0), "{size:?}: {words:?}");
    }
}

#[test]
fn the_readers_card_sets_its_type_and_the_paper_the_window_takes_on() {
    let mut rt = window_of((720.0, 480.0), |s| s.demo_reader());
    let own = rt.state.palette(true).backdrop;
    for key in ["reader-look", "reader-look", "reader-look"] {
        rt.click(key);
        settle(&mut rt);
        rt.state.tools.reader.as_mut().unwrap().forget_press();
    }
    let card = rt.presented("reader-card").unwrap().0;
    for key in ["reader-smaller", "reader-larger", "reader-width-1", "reader-paper-0", "reader-paper-3"] {
        let r = rt.presented(key).unwrap().0;
        assert!(r[0] >= card[0] && r[0] + r[2] <= card[0] + card[2] && r[1] + r[3] <= 480.0, "{key}: {r:?} {card:?}");
    }
    rt.click("reader-paper-2");
    settle(&mut rt);
    assert!(!rt.state.drawn_dark.get() && rt.state.sites_see_dark(), "sepia draws light, and sites keep the user's own");
    assert_ne!(rt.state.palette(false).backdrop, own);
    rt.update(|s, _| assert!(s.close_tools() && s.reading(), "Esc closes the card first"));
    rt.click("reader-close");
    settle(&mut rt);
    assert!(rt.state.drawn_dark.get() && rt.presented("reader-top").is_none());
}

#[test]
fn an_article_fades_with_its_reader_and_goes_at_once_with_its_tab() {
    let shows = |rt: &Runtime<State>| rt.presented("reader-scroll").is_some();
    let mut rt = window(|s| s.demo_reader());
    rt.click("reader-close");
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt) && !rt.state.reading());
    settle(&mut rt);
    assert!(!shows(&rt));
    let mut rt = window(|s| s.demo_reader());
    let shown = rt.state.model.active.unwrap();
    let other = rt.state.model.tabs.iter().map(|t| TabKey { private: false, id: t.id }).find(|k| *k != shown && rt.presented(&row(*k)).is_some()).unwrap();
    rt.click(&row(other));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.model.active, Some(other));
    assert!(!shows(&rt));
}

#[test]
fn the_readers_bar_goes_as_the_article_scrolls_down_and_comes_back_on_the_way_up() {
    let mut rt = window_of((720.0, 480.0), |s| s.demo_reader());
    let at = |rt: &mut Runtime<State>, y: f32| {
        rt.update(move |_, tx| tx.scroll_to_y("reader-scroll", y));
        settle(rt);
        rt.update(|s, tx| {
            s.poll_reader(tx);
        });
        settle(rt);
        rt.presented("page-bar").unwrap().0[1]
    };
    assert!(at(&mut rt, 10.0) > 0.0);
    assert!(at(&mut rt, 200.0) < -40.0, "down");
    assert!(at(&mut rt, 190.0) < -40.0, "a small step back");
    assert!(at(&mut rt, 150.0) > 0.0, "up");
    assert!(at(&mut rt, 300.0) < -40.0);
    rt.update(|s, _| s.tools.reader.as_mut().unwrap().open_card());
    settle(&mut rt);
    assert!(rt.presented("page-bar").unwrap().0[1] > 0.0, "it stays while its card is open");
}

#[test]
fn the_cards_of_all_tabs_stay_in_the_window_and_the_arrows_follow_their_rows() {
    for (size, first) in [((1280.0, 800.0), 2), ((1700.0, 900.0), 3), ((720.0, 480.0), 1)] {
        let mut rt = window_of(size, |_| {});
        rt.update(|s, tx| s.toggle_deck(tx));
        settle(&mut rt);
        rt.key(KeyEvent::from(Key::Home));
        settle(&mut rt);
        let keys = browser_core::sidebar::deck(&rt.state.model);
        let rects: Vec<_> = keys.iter().map(|k| rt.presented(&format!("deck-{}", crate::views::key_id(*k))).unwrap().0).collect();
        assert!(rects.iter().all(|r| r[0] >= rt.state.sidebar_width && r[0] + r[2] <= size.0), "{size:?}: {rects:?}");
        assert_eq!(rects.iter().filter(|r| r[1] == rects[0][1]).count(), first, "{size:?}");
        let done = rt.presented("deck-done").unwrap().0;
        assert!(done[1] >= 0.0 && done[1] + done[3] <= rects[0][1], "{size:?}: {done:?}");
        rt.key(KeyEvent::from(Key::Down));
        settle(&mut rt);
        assert_eq!(rt.state.tools.deck.as_ref().unwrap().at, first, "{size:?}: the first card of the next row");
        rt.key(KeyEvent::from(Key::End));
        settle(&mut rt);
        let last = rt.presented(&format!("deck-{}", crate::views::key_id(*keys.last().unwrap()))).unwrap().0;
        assert!(last[1] + last[3] <= size.1, "{size:?}: {last:?}");
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert!(rt.state.tools.deck.is_none());
    }
}

#[test]
fn all_tabs_opens_at_the_open_tab_and_home_shows_the_title_again() {
    for size in [(1280.0, 800.0), (720.0, 480.0)] {
        let mut rt = window_of(size, |s| (0..12).for_each(|n| s.new_tab(&format!("https://{n}.test/"))));
        let keys = browser_core::sidebar::deck(&rt.state.model);
        let inside = |rt: &Runtime<State>, key: &str| {
            let r = rt.presented(key).unwrap().0;
            r[1] >= 0.0 && r[1] + r[3] <= size.1
        };
        for key in [keys[keys.len() - 1], keys[0]] {
            rt.update(|s, tx| {
                s.select_key(key);
                s.toggle_deck(tx);
            });
            settle(&mut rt);
            assert!(inside(&rt, &format!("deck-{}", key_id(key))), "{size:?}: the open tab's card");
            strike(&mut rt, Key::End);
            assert!(!inside(&rt, "deck-done"), "{size:?}");
            strike(&mut rt, Key::Home);
            assert!(inside(&rt, "deck-done"), "{size:?}: Done with the first card");
            strike(&mut rt, Key::Escape);
        }
    }
}

#[test]
fn every_settings_page_fits_the_smallest_window() {
    for section in crate::state::Section::ALL {
        let mut s = crate::state::tests::fresh();
        s.section = section;
        let mut rt = Runtime::new(s, crate::settings::view, (680.0, 4000.0), Env::new(true, 1.0));
        settle(&mut rt);
        let wide: Vec<_> = rt.elements().iter().filter(|e| e.key.is_some() && e.rect[0] + e.rect[2] > 680.0).map(|e| (e.key.clone(), e.rect)).collect();
        assert!(wide.is_empty(), "{}: {wide:?}", section.label());
        if section == crate::state::Section::Themes {
            let all = rt.elements();
            let label = all.iter().find(|e| e.text.as_deref() == Some("Tab mode")).unwrap().rect;
            let card = rt.presented("layout-Sidebar").unwrap().0;
            assert!(label[1] + label[3] <= card[1], "{label:?} {card:?}");
        }
    }
}

#[test]
fn a_ring_around_a_section_has_room_in_the_settings_sidebar() {
    let mut rt = Runtime::new(crate::state::tests::fresh(), crate::settings::view, (900.0, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    let list = rt.presented("settings-nav-list").unwrap().0;
    let sections = crate::state::Section::ALL.map(|sec| rt.presented(&format!("nav-{}", sec.label())).unwrap().0);
    for r in sections {
        assert!(r[0] - 3.0 >= list[0] && r[0] + r[2] + 3.0 <= list[0] + list[2] && r[1] - 3.0 >= list[1], "{r:?} {list:?}");
    }
    assert_eq!(rt.presented("settings-search-box").unwrap().0[0], sections[0][0]);
}

#[test]
fn tab_passes_back_and_forward_while_there_is_no_page_to_go_to() {
    for (back, forward) in [(false, false), (true, false), (true, true)] {
        let mut rt = window(|_| {});
        rt.set_full_keyboard_access(false);
        rt.set_tab_visits_controls(true);
        let key = rt.state.model.active.unwrap();
        rt.update(|s, _| {
            (s.live_mut(key).back, s.live_mut(key).forward) = (back, forward);
            s.sync();
        });
        settle(&mut rt);
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..80 {
            rt.key(KeyEvent::from(Key::Tab));
            settle(&mut rt);
            match focused(&mut rt) {
                Some(at) if !seen.contains(&at) => seen.push(at),
                _ => break,
            }
        }
        assert!(seen.iter().any(|at| at == "reload"), "{seen:?}");
        assert_eq!(["back", "forward"].map(|key| seen.iter().any(|at| at == key)), [back, forward], "{seen:?}");
    }
}

/// As the app's windows are: the system's keyboard navigation is off, and Tab still visits every control.
#[test]
fn tab_goes_through_every_control_of_new_space_in_order_and_back() {
    let mut rt = window(|_| {});
    rt.set_full_keyboard_access(false);
    rt.set_tab_visits_controls(true);
    rt.update(|s, _| s.edit_space(crate::keys::Command::NewSpace));
    settle(&mut rt);
    let mut walk = |shift: bool| {
        let mut seen: Vec<String> = Vec::new();
        while let Some(at) = focused(&mut rt).filter(|at| !seen.contains(at)) {
            seen.push(at);
            let mut tab = KeyEvent::from(Key::Tab);
            tab.mods.shift = shift;
            rt.key(tab);
            settle(&mut rt);
        }
        seen
    };
    let back = walk(true);
    assert_eq!(back.first().map(String::as_str), Some("space-name"));
    assert!(back.len() > 1 && back[1..].iter().all(|at| at.starts_with("in-profile-")), "{back:?}");
    let seen = walk(false);
    let mut kinds: Vec<&str> = seen.iter().map(|at| at.split('-').next().unwrap()).collect();
    kinds.dedup();
    assert_eq!(kinds, ["in", "space", "colour", "icon", "space"], "{seen:?}");
    assert_eq!(seen[seen.len() - 4..], ["space-theme-back", "space-theme-next", "space-cancel", "space-save"]);
}

#[test]
fn the_new_tab_page_types_again_once_a_card_is_left() {
    let mut rt = window(|s| s.model.active = None);
    rt.set_full_keyboard_access(false);
    for tabs in 0..=2 {
        rt.update(|s, _| {
            s.focus_start();
            s.edit_space(crate::keys::Command::EditSpace);
        });
        settle(&mut rt);
        for _ in 0..tabs {
            rt.key(KeyEvent::from(Key::Tab));
            settle(&mut rt);
        }
        assert_ne!(focused(&mut rt).as_deref(), Some("start-field"));
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert!(rt.state.editor.is_none());
        assert_eq!(focused(&mut rt).as_deref(), Some("start-field"), "after {tabs} Tabs");
    }
}

#[test]
fn the_assistant_floats_beside_the_page_which_runs_on_under_it() {
    use crate::assistant::WIDTH;
    use crate::design::size;
    for top in [false, true] {
        let mut rt = window(|s| {
            if top {
                s.layout = Layout::TopTabs
            }
        });
        let key = rt.state.model.active.unwrap();
        rt.state.pages.insert(key, crate::web::tests_page());
        settle(&mut rt);
        let (within, (wide, tall)) = (rt.state.pages[&key].within.get(), rt.state.pages[&key].size.get());
        rt.update(|s, _| s.show_assistant(true));
        settle(&mut rt);
        std::thread::sleep(crate::views::DOCKS);
        rt.update(|s, tx| assert!(crate::views::poll_docking(s, tx)));
        settle(&mut rt);
        let page = &rt.state.pages[&key];
        assert_eq!((page.within.get(), page.size.get()), (within, (wide - WIDTH - size::INSET, tall)), "top {top}: the page makes room");
        let above = if top { size::TOP_BAR + 2.0 * size::INSET } else { size::INSET };
        let sheet = rt.presented("assistant-sheet").unwrap().0;
        assert_eq!(sheet, [1280.0 - WIDTH - size::INSET, above, WIDTH, 800.0 - above - size::INSET]);
        rt.click("assistant-on");
        settle(&mut rt);
        assert!(rt.state.assistant_allowed() && rt.find("suggest-Explain").is_some(), "turned on right there");
        rt.click("suggest-Explain");
        assert_eq!(rt.state.assistant.input.text, "/Explain ");
        rt.update(|s, _| s.show_assistant(false));
        settle(&mut rt);
        assert_eq!(rt.state.pages[&key].size.get(), (wide, tall));
    }
}

#[test]
fn a_long_question_goes_on_in_a_second_line_inside_its_bubble() {
    let mut rt = window(|_| {});
    let turn = |text: &str| store::ChatTurn { you: true, text: text.into(), interrupted: false, by: None, command: false };
    rt.update(|s, _| {
        let (_, profile) = s.model.profile().unwrap();
        s.turn_on_assistant();
        let turns = [turn("11 cm"), turn("Which of these three cups fits under the spout of my coffee machine?")];
        let id = s.core.disk.save_chat(profile, None, Some("Cups"), &turns, &[]).unwrap();
        s.open_chat(id);
    });
    settle(&mut rt);
    let sheet = rt.presented("assistant-sheet").unwrap().0;
    let [short, long] = [0, 1].map(|n| rt.presented(&format!("question-{n}")).unwrap().0);
    assert!(short[2] < 80.0 && long[3] > short[3] + 10.0, "{short:?} {long:?}");
    assert!([short, long].iter().all(|[x, _, w, _]| *x > sheet[0] && x + w < sheet[0] + sheet[2]));
}

#[test]
fn no_control_gets_the_keyboard_while_the_assistant_closes_over_a_page() {
    let mut rt = window(|s| {
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
    });
    rt.update(|s, tx| {
        let (_, profile) = s.model.profile().unwrap();
        s.set_profile_ai(profile, true);
        s.show_assistant(true);
        s.poll_assistant(tx);
    });
    settle(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some("assistant-input"));
    rt.key(KeyEvent::from(Key::Text("tea".into())));
    settle(&mut rt);
    assert_eq!(rt.state.assistant.input.text, "tea");
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(!rt.state.assistant.open);
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.update(|s, tx| {
            s.poll_assistant(tx);
            s.poll_page_keys(tx);
        });
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert!(rt.state.page_takes_keys());
    assert_eq!(focused(&mut rt), None);
}

#[test]
fn a_menu_the_pointer_opened_leaves_the_keyboard_to_the_page_or_the_new_tab_page() {
    for page in [true, false] {
        for esc in [false, true] {
            let mut rt = window(|_| {});
            let key = rt.state.model.active.unwrap();
            rt.update(|s, _| {
                s.model.active = page.then_some(key);
                s.pages.insert(key, crate::web::tests_page());
                s.start.focused = false;
            });
            settle(&mut rt);
            let at = centre(&rt, &row(key));
            rt.secondary_down(at.0, at.1);
            rt.secondary_up(at.0, at.1);
            settle(&mut rt);
            assert!(rt.state.menu.is_some());
            rt.update(|s, tx| s.poll_page_keys(tx));
            if esc {
                rt.key(KeyEvent::from(Key::Escape));
            } else {
                rt.update(|s, tx| crate::menus::pick(s, "", tx));
            }
            settle(&mut rt);
            assert!(rt.state.menu.is_none());
            rt.update(|s, tx| s.poll_page_keys(tx));
            settle(&mut rt);
            assert_eq!(rt.state.page_takes_keys(), page, "Esc: {esc}");
            assert_eq!(focused(&mut rt).as_deref(), (!page).then_some("start-field"), "page: {page}, Esc: {esc}");
        }
    }
}

#[test]
fn a_menu_the_keyboard_opened_gives_it_back_to_its_button() {
    for button in ["page-menu", "space-dot-0", "shown-space", "profile-button"] {
        let mut rt = window(|s| {
            let key = s.model.active.unwrap();
            s.pages.insert(key, crate::web::tests_page());
        });
        rt.update(|_, tx| tx.focus(button, true));
        settle(&mut rt);
        for _ in 0..2 {
            rt.key(KeyEvent::from(Key::Enter));
            settle(&mut rt);
            assert!(crate::menus::hangs_from(&rt.state, button), "{button}");
            rt.update(|s, tx| s.poll_page_keys(tx));
            rt.key(KeyEvent::from(Key::Escape));
            settle(&mut rt);
            assert!(rt.state.menu.is_none());
            rt.update(|s, tx| s.poll_page_keys(tx));
            settle(&mut rt);
            assert!(!rt.state.page_takes_keys(), "{button}");
            assert_eq!(focused(&mut rt).as_deref(), Some(button));
            rt.update(|_, tx| assert!(tx.focus_visible(), "{button} shows it"));
        }
    }
}

#[test]
fn a_page_that_did_not_load_says_why_and_return_tries_again() {
    let mut rt = window(|_| {});
    let key = rt.state.model.active.unwrap();
    let fail = |rt: &mut Runtime<State>| {
        rt.update(|s, _| {
            s.load_in(key, "https://nothing.test/");
            s.pages.insert(key, crate::web::tests_page());
            let failed = engine::Event::Failed { url: "https://nothing.test/".parse().ok(), code: -1004, message: "ENGINE WORDS".into() };
            crate::web::kit_event(s, key, failed);
            s.sync();
        });
        settle(rt);
        rt.update(|s, tx| {
            s.poll_safety(tx);
        });
        settle(rt);
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    };
    let shown = fail(&mut rt);
    assert!(shown.contains("nothing.test isn't answering") && !shown.contains("ENGINE WORDS"), "{shown}");
    strike(&mut rt, Key::Enter);
    assert!(rt.state.live[&key].failed.is_none());
    fail(&mut rt);
    rt.click("error-details");
    settle(&mut rt);
    assert!(rt.elements().into_iter().any(|e| e.text.as_deref() == Some("ENGINE WORDS")));
}

#[test]
fn a_typed_file_address_offers_open_file_in_place_of_an_empty_page() {
    let mut rt = window(|s| s.new_tab("file:///etc/hosts"));
    settle(&mut rt);
    assert!(rt.presented("open-file").is_some() && rt.presented("retry").is_none());
}

#[test]
fn the_ways_on_from_a_failed_load_stay_whole_beside_the_assistant() {
    let mut rt = window_of((720.0, 480.0), |s| {
        s.demo_assistant();
        let key = s.model.active.unwrap();
        s.load_in(key, "https://typed.test/");
        s.pages.insert(key, crate::web::tests_page());
        crate::web::kit_event(s, key, engine::Event::Failed { url: "https://typed.test/".parse().ok(), code: -1, message: "It was kept from loading.".into() });
    });
    settle(&mut rt);
    let [left, _, wide, _] = rt.presented("load-error").unwrap().0;
    for key in ["retry", "error-edit"] {
        let [x, _, w, _] = rt.presented(key).unwrap().0;
        assert!(x >= left && x + w <= left + wide, "{key}: {x} {w} in {left} {wide}");
    }
}

#[test]
fn reload_on_a_failed_load_opens_the_typed_address() {
    let typed = "https://typed.test/";
    let mut rt = window(|_| {});
    let key = rt.state.model.active.unwrap();
    rt.update(|s, _| {
        s.load_in(key, typed);
        s.pages.insert(key, crate::web::tests_page());
        let failed = engine::Event::Failed { url: typed.parse().ok(), code: -1, message: "It was kept from loading.".into() };
        crate::web::kit_event(s, key, failed);
        let on = "https://busy.test/#on".parse().unwrap();
        crate::web::kit_event(s, key, engine::Event::UrlChanged { url: on, can_go_back: true, can_go_forward: false });
    });
    settle(&mut rt);
    assert_eq!(rt.state.model.tab(key).unwrap().url, typed, "the address field shows it");
    rt.click("retry");
    assert!(rt.state.live[&key].failed.is_none() && !rt.state.pages.contains_key(&key));
    assert_eq!(rt.state.model.tab(key).unwrap().url, typed, "the page made anew loads it");
}

#[test]
fn an_icon_has_the_pill_under_it_while_its_space_is_shown() {
    let mut rt = window(|s| {
        s.prefs.reduce_motion = true;
        s.new_space();
        for sp in s.model.spaces.clone() {
            s.core.disk.update_space(sp.space.id, "Work", "", "briefcase").unwrap();
        }
        s.model.reload_spaces(&s.core);
        s.sync();
    });
    for shown in [0, 1] {
        rt.update(|s, _| s.switch_space(shown));
        settle(&mut rt);
        let place = |key: &str, i: usize| rt.presented(&format!("space-{key}-{i}")).map(|(place, _)| place);
        let [x, y, _, _] = place("dot", shown).unwrap();
        assert_eq!(place("line", shown), Some([x + 3.0, y + 19.5, 16.0, 2.5]), "in the middle, at the mark's foot");
        assert_eq!(place("line", 1 - shown), None);
    }
}

#[test]
fn the_new_tab_page_types_again_once_the_command_bar_is_left() {
    let mut rt = window(|s| s.model.active = None);
    rt.update(|s, _| s.focus_start());
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Text("tea".into())));
    settle(&mut rt);
    rt.update(|s, _| s.open_command());
    settle(&mut rt);
    assert_eq!(focused(&mut rt).as_deref(), Some("command-field"));
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(rt.state.command.is_none());
    assert_eq!(focused(&mut rt).as_deref(), Some("start-field"));
    assert_eq!(rt.state.start.text, "tea");
}

#[test]
fn a_space_can_go_back_to_no_colour() {
    let mut rt = window(|s| s.edit_space(crate::keys::Command::NewSpace));
    for (key, colour) in [("colour-indigo", "indigo"), ("colour-none", "")] {
        rt.click(key);
        settle(&mut rt);
        assert_eq!(rt.state.editor.as_ref().unwrap().draft.color, colour);
    }
}

#[test]
fn a_new_profile_gets_the_colour_picked_for_it() {
    let mut rt = window(|s| s.edit_space(crate::keys::Command::NewProfile));
    rt.key(KeyEvent::from(Key::Text("Studio".into())));
    settle(&mut rt);
    rt.click("profile-colour-vermilion");
    rt.click("space-save");
    settle(&mut rt);
    let made = rt.state.core.disk.profiles().unwrap().into_iter().find(|p| p.name == "Studio").unwrap();
    assert_eq!(made.color, "vermilion");
}

#[test]
fn typing_replaces_the_space_name_a_new_profile_suggests() {
    let mut rt = window(|s| s.edit_space(crate::keys::Command::NewProfile));
    rt.key(KeyEvent::from(Key::Text("Studio".into())));
    settle(&mut rt);
    assert_eq!(rt.state.editor.as_ref().unwrap().name.text, "Studio");
    rt.update(|_, tx| tx.focus("space-name", true));
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Text("Drafts".into())));
    settle(&mut rt);
    assert_eq!(rt.state.editor.as_ref().unwrap().name.text, "Drafts");
}

#[test]
fn a_control_only_clicked_does_not_keep_the_keyboard_from_a_page_that_loads() {
    let mut rt = window(|s| {
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
    });
    let rests = |rt: &mut Runtime<State>| {
        let mut rests = false;
        rt.update(|s, tx| rests = s.keys_rest(tx));
        rests
    };
    for control in ["back", "forward", "reload", "hide-sidebar", "show-sidebar"] {
        rt.click(control);
        settle(&mut rt);
        assert!(rests(&mut rt), "{control}: {:?}", focused(&mut rt));
    }
    rt.update(|_, tx| tx.focus("reload", true));
    settle(&mut rt);
    assert!(!rests(&mut rt), "a button reached by key keeps it");
    rt.update(|s, _| s.edit_address());
    settle(&mut rt);
    assert!(!rests(&mut rt), "and so does a field: {:?}", focused(&mut rt));
}

#[test]
fn a_tab_picked_beyond_the_edge_of_its_list_scrolls_into_sight() {
    for (layout, viewport, row) in [(Layout::Sidebar, "sidebar-lists", "tab"), (Layout::TopTabs, "top-tabs-scroll", "top-tab")] {
        let mut rt = window(|s| {
            s.layout = layout;
            for i in 0..60 {
                s.new_tab(&format!("https://{i}.test/"));
            }
        });
        let keys = rt.state.model.ephemeral_keys();
        for key in [keys[0], *keys.last().unwrap(), keys[keys.len() / 2]] {
            rt.state.select_key(key);
            settle(&mut rt);
            rt.update(crate::views::reveal_shown);
            settle(&mut rt);
            let ([x, y, w, h], tab) = (rt.presented(viewport).unwrap().0, rt.presented(&format!("{row}-{}", key_id(key))).unwrap().0);
            let within = |from: f32, long: f32, at: f32, size: f32| at >= from - 0.5 && at + size <= from + long + 0.5;
            assert!(within(x, w, tab[0], tab[2]) && within(y, h, tab[1], tab[3]), "{tab:?} in {:?}", [x, y, w, h]);
        }
        if layout == Layout::TopTabs {
            let new = rt.presented("top-new").unwrap().0;
            assert!(new[0] + new[2] <= 1280.0, "the button after them stays: {new:?}");
        }
    }
}

#[test]
fn the_last_tab_of_a_full_list_stays_in_sight_when_its_split_opens_and_closes() {
    let mut rt = window(|s| (0..60).for_each(|i| s.new_tab(&format!("https://{i}.test/"))));
    let keys = rt.state.model.ephemeral_keys();
    let [.., other, last] = keys[..] else { panic!("{keys:?}") };
    rt.state.select_key(last);
    let in_sight = |rt: &mut Runtime<State>| {
        settle(rt);
        rt.update(crate::views::reveal_shown);
        settle(rt);
        let ([_, y, _, h], tab) = (rt.presented("sidebar-lists").unwrap().0, rt.presented(&format!("tab-{}", key_id(last))).unwrap().0);
        assert!(tab[1] >= y - 0.5 && tab[1] + tab[3] <= y + h + 0.5, "{tab:?} in {y} to {}", y + h);
    };
    in_sight(&mut rt);
    assert!(rt.state.splits.join(last, other));
    rt.state.sync();
    in_sight(&mut rt);
    rt.state.close_split(last);
    in_sight(&mut rt);
}

#[test]
fn many_favorites_on_top_scroll_with_the_tabs_and_leave_the_new_tab_button() {
    let mut rt = window(|s| {
        s.layout = Layout::TopTabs;
        for i in 0..60 {
            s.new_tab(&format!("https://{i}.test/"));
            let key = s.model.active.unwrap();
            s.core.disk.move_tab(key.id, TabKind::Tile, None, i).unwrap();
        }
        s.model.reload_space(&s.core);
        s.sync();
    });
    let tiles: Vec<_> = rt.state.current().tiles.iter().map(|t| t.key).collect();
    assert!(tiles.len() >= 60);
    for key in [tiles[0], *tiles.last().unwrap(), *rt.state.model.ephemeral_keys().last().unwrap()] {
        rt.state.select_key(key);
        settle(&mut rt);
        rt.update(crate::views::reveal_shown);
        settle(&mut rt);
        let ([x, _, w, _], tab) = (rt.presented("top-tabs-scroll").unwrap().0, rt.presented(&format!("top-tab-{}", key_id(key))).unwrap().0);
        assert!(tab[0] >= x - 0.5 && tab[0] + tab[2] <= x + w + 0.5, "{tab:?} in {x} to {}", x + w);
        let new = rt.presented("top-new").unwrap().0;
        assert!(new[0] >= x + w - 5.0 && new[0] + new[2] <= 1280.0, "{new:?}");
    }
}

#[test]
fn a_few_favorites_on_top_stay_in_sight_beside_tabs_that_scroll() {
    let mut rt = window(|s| {
        s.layout = Layout::TopTabs;
        (0..60).for_each(|i| s.new_tab(&format!("https://{i}.test/")));
        let key = s.model.active.unwrap();
        s.core.disk.move_tab(key.id, TabKind::Tile, None, 0).unwrap();
        s.model.reload_space(&s.core);
        s.sync();
    });
    let (tile, last) = (rt.state.current().tiles[0].key, *rt.state.model.ephemeral_keys().last().unwrap());
    rt.state.select_key(last);
    settle(&mut rt);
    rt.update(crate::views::reveal_shown);
    settle(&mut rt);
    let (tile, strip) = (rt.presented(&format!("top-tab-{}", key_id(tile))).unwrap().0, rt.presented("top-tabs-scroll").unwrap().0);
    assert!(tile[0] >= 0.0 && tile[0] + tile[2] <= strip[0], "{tile:?} beside {strip:?}");
}

#[test]
fn tabs_split_with_each_other_stand_together_on_top() {
    let mut rt = window(|s| {
        s.layout = Layout::TopTabs;
        (0..4).for_each(|i| s.new_tab(&format!("https://{i}.test/")));
    });
    let keys = rt.state.model.ephemeral_keys();
    let (first, last) = (keys[0], *keys.last().unwrap());
    rt.state.select_key(first);
    assert!(rt.state.splits.join(first, last));
    rt.state.sync();
    settle(&mut rt);
    let at = |key| rt.presented(&format!("top-tab-{}", key_id(key))).unwrap().0;
    let (pair, [a, b]) = (rt.presented(&format!("top-split-{}", key_id(first))).unwrap().0, [first, last].map(at));
    assert!(pair[0] <= a[0] && a[0] + a[2] <= b[0] && b[0] + b[2] <= pair[0] + pair[2] + 0.5, "{a:?} and {b:?} in {pair:?}");
    assert!((a[2] - at(keys[1])[2]).abs() < 0.5, "as wide as a tab alone");
}

#[test]
fn few_tabs_on_top_share_their_row_without_scrolling() {
    let rt = window(|s| s.layout = Layout::TopTabs);
    let key = rt.state.model.ephemeral_keys()[0];
    let (lane, strip) = (rt.presented("top-tabs").unwrap().0, rt.presented("top-tabs-scroll").unwrap().0);
    assert!(lane[0] >= strip[0] && lane[0] + lane[2] <= strip[0] + strip[2], "{lane:?} in {strip:?}");
    assert!(rt.presented(&format!("top-tab-{}", key_id(key))).unwrap().0[2] > 2.0 * crate::design::size::TAB);
}

#[test]
fn the_new_profile_card_wraps_its_profiles_and_keeps_save_in_a_small_window() {
    for height in [420.0, 1400.0] {
        let mut rt = window_of((900.0, height), |s| {
            for i in 0..8 {
                s.core.disk.create_profile(&format!("Another profile {i}"), &format!("uuid-{i}"), false).unwrap();
            }
            s.edit_space(crate::keys::Command::NewProfile);
        });
        let within = |rt: &Runtime<State>, key: &str, outer: [f32; 4]| {
            let at = rt.presented(key).unwrap_or_else(|| panic!("{key} is not on screen")).0;
            assert!(at[0] >= outer[0] && at[0] + at[2] <= outer[0] + outer[2], "{key} at {at:?} in {outer:?}");
            assert!(at[1] >= outer[1] && at[1] + at[3] <= outer[1] + outer[3], "{key} at {at:?} in {outer:?}");
        };
        let header = crate::design::size::HEADER;
        within(&rt, "space-card", [0.0, header, 900.0, height - header]);
        let card = rt.presented("space-card").unwrap().0;
        within(&rt, "space-save", card);
        if height > 1000.0 {
            for p in rt.state.core.disk.profiles().unwrap() {
                within(&rt, &format!("in-profile-{}", p.id), card);
                within(&rt, &format!("share-{}", p.id), card);
            }
        }
        rt.key(KeyEvent::from(Key::Text("Studio".into())));
        settle(&mut rt);
        rt.click("space-save");
        settle(&mut rt);
        assert!(rt.state.core.disk.profiles().unwrap().iter().any(|p| p.name == "Studio"));
    }
}

#[test]
fn the_edit_space_card_keeps_cancel_and_save_in_the_smallest_window() {
    let (w, h) = crate::state::windows::MIN_SIZE;
    let mut rt = window_of((w, h), |s| {
        s.edit_space(crate::keys::Command::EditSpace);
        s.editor.as_mut().unwrap().draft.schedule.days = 0b011_1110;
    });
    let inside = |at: [f32; 4], o: [f32; 4]| at[0] >= o[0] && at[1] >= o[1] && at[0] + at[2] <= o[0] + o[2] && at[1] + at[3] <= o[1] + o[3];
    let card = rt.presented("space-card").unwrap().0;
    assert!(inside(card, [0.0, 0.0, w, h]), "{card:?}");
    for key in ["space-cancel", "space-save"] {
        let at = rt.presented(key).unwrap().0;
        assert!(inside(at, card), "{key} at {at:?} in {card:?}");
    }
    rt.click("space-cancel");
    settle(&mut rt);
    assert!(rt.state.editor.is_none());
}

#[test]
fn a_new_snapshot_or_easel_is_named_by_typing_at_once() {
    use crate::library::Shelf;
    for shelf in [Shelf::Snapshots, Shelf::Easels] {
        let mut rt = window(|s| s.show_shelf(shelf));
        let (x, y) = centre(&rt, "new-entry");
        press(&mut rt, (x, y));
        settle(&mut rt);
        rt.key(KeyEvent::from(Key::Text("Eins".into())));
        settle(&mut rt);
        assert_eq!(&*rt.state.library.query.text, "", "the search field stays empty");
        rt.key(KeyEvent::from(Key::Enter));
        settle(&mut rt);
        let profile = rt.state.saved_profile().unwrap();
        let named = if shelf == Shelf::Easels {
            rt.state.core.disk.easels(profile).unwrap().into_iter().map(|e| e.title).collect::<Vec<_>>()
        } else {
            rt.state.core.disk.snapshots(profile).unwrap().into_iter().map(|e| e.name).collect()
        };
        assert_eq!(named, ["Eins"]);
    }
}

#[test]
fn the_keyboard_stays_on_what_was_renamed_wherever_it_sorts() {
    use crate::library::Shelf;
    for shelf in [Shelf::Easels, Shelf::Snapshots, Shelf::Bookmarks] {
        for key in [Key::Enter, Key::Escape] {
            let mut rt = window(|s| {
                let profile = s.saved_profile().unwrap();
                for (at, name) in ["Donau", "Reef", "Atlas"].into_iter().enumerate() {
                    match shelf {
                        Shelf::Easels => {
                            let easel = s.core.disk.save_easel(profile, None, name).unwrap();
                            browser_core::easel::add_note(&s.core.disk, profile, easel.id, name).unwrap();
                            std::thread::sleep(std::time::Duration::from_millis(3));
                        }
                        Shelf::Snapshots => drop(browser_core::snapshot::save(&s.core.disk, s.model.current_space().unwrap(), name, at as i64)),
                        _ => drop(s.core.disk.add_bookmark(profile, None, Some("https://reef.example/"), name, at as i64)),
                    }
                }
                s.show_shelf(shelf);
            });
            rt.update(|s, _| while s.poll_library() {});
            settle(&mut rt);
            let profile = rt.state.saved_profile().unwrap();
            let id = match shelf {
                Shelf::Easels => rt.state.core.disk.easels(profile).unwrap().iter().find(|e| e.title == "Reef").unwrap().id,
                Shelf::Snapshots => rt.state.core.disk.snapshots(profile).unwrap().iter().find(|e| e.name == "Reef").unwrap().id,
                _ => rt.state.bookmarks().iter().find(|b| b.title == "Reef").unwrap().id,
            };
            rt.update(|s, _| if shelf == Shelf::Bookmarks { s.rename_mark(id) } else { s.begin_rename_entry(id) });
            settle(&mut rt);
            strike(&mut rt, Key::Text("Reef two".into()));
            strike(&mut rt, key.clone());
            rt.update(|s, _| while s.poll_library() {});
            settle(&mut rt);
            assert!(rt.state.library.renaming.is_none());
            let row = format!("{}-{id}-row", if shelf == Shelf::Bookmarks { "mark" } else { "entry" });
            assert_eq!(focused(&mut rt), Some(row), "{shelf:?} {key:?}");
            if shelf == Shelf::Easels {
                strike(&mut rt, Key::Enter);
                let note = rt.state.core.disk.easel_items(profile, id).unwrap()[0].id;
                assert!(rt.presented(&format!("easel-item-{note}")).is_some(), "Return opens the one renamed");
            }
        }
    }
}

#[test]
fn a_themes_colours_wait_under_its_picture_each_by_name() {
    use browser_core::theme::ThemeRef;
    let mut s = crate::state::tests::fresh();
    s.duplicate_theme(&ThemeRef::BuiltIn("lake"));
    s.section = crate::state::Section::Themes;
    let names: Vec<_> = s.themes.pane.colours.iter().map(|(name, _)| format!("theme-colour-{name}")).collect();
    let mut rt = Runtime::new(s, crate::settings::view, (900.0, 4000.0), Env::new(true, 1.0));
    settle(&mut rt);
    let shown = |rt: &Runtime<State>| names.iter().filter(|name| rt.presented(name).is_some()).count();
    assert_eq!(shown(&rt), 3, "one group is open, the others wait folded");
    for title in ["Sidebar", "Cards and panels", "Buttons and rows", "Text and lines", "Start page"] {
        rt.click(&format!("more-{title}"));
        settle(&mut rt);
    }
    let (first, store) = (centre(&rt, "theme-card-0").1, centre(&rt, "theme-store").1);
    assert!(names.len() > 30 && names.iter().all(|name| (first..store).contains(&centre(&rt, name).1)));
    let row = |key: &str| rt.presented(key).unwrap().0;
    assert_eq!(row("theme-card-0")[1], row("theme-card-2")[1], "three beside each other");
    assert!(row("theme-colour-backdrop-from")[1] == row("theme-colour-backdrop-to")[1], "two colours beside each other");
}

#[test]
fn a_refused_colour_says_why_at_its_field() {
    use browser_core::theme::ThemeRef;
    let mut s = crate::state::tests::fresh();
    s.duplicate_theme(&ThemeRef::BuiltIn("lake"));
    s.section = crate::state::Section::Themes;
    s.themes.pane.colours[0].1.text = "#zzz".into();
    s.save_colour(0);
    let mut rt = Runtime::new(s, crate::settings::view, (900.0, 4000.0), Env::new(true, 1.0));
    settle(&mut rt);
    let name = rt.state.themes.pane.colours[0].0;
    let ((_, field), (_, why)) = (centre(&rt, &format!("theme-colour-{name}")), centre(&rt, "theme-colour-error"));
    assert!(why > field && why - field < 60.0, "{field} {why}");
}

#[test]
fn the_space_card_takes_typing_and_saves() {
    let mut rt = window(|s| s.edit_space(crate::keys::Command::NewSpace));
    assert!(rt.find("space-card").is_some());
    rt.key(KeyEvent::from(Key::Text("Reading".into())));
    rt.click("colour-teal");
    rt.click("space-save");
    settle(&mut rt);
    assert_eq!((rt.state.current().name.as_str(), rt.state.spaces.len(), rt.state.editor.is_none()), ("Reading", 2, true));
    assert_eq!(rt.state.model.current_space().unwrap().space.color, "teal");
}

#[test]
fn a_space_gets_sign_ins_of_its_own_and_shares_them_again_only_once_confirmed() {
    use crate::keys::Command;
    let mut rt = window(|s| {
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
    });
    let (key, home) = (rt.state.model.active.unwrap(), rt.state.current().name.clone());
    let own = |rt: &Runtime<State>| rt.state.model.current_space().unwrap().space.data_store_uuid.clone();
    let run = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| crate::views::run_command(s, Command::SeparateSignIns, tx));
        settle(rt);
    };
    assert!(rt.find("space-separate").is_none());
    rt.update(|s, _| s.edit_space(Command::EditSpace));
    settle(&mut rt);
    rt.click("space-own-sign-ins");
    assert_eq!(own(&rt), None, "nothing changes before the card is saved");
    rt.click("space-save");
    settle(&mut rt);
    let store = own(&rt).unwrap();
    assert!(rt.find("space-separate").is_some() && !rt.state.pages.contains_key(&key), "the page was in the profile's store");
    let mut page = crate::web::tests_page();
    page.store = Some(store.clone());
    rt.state.pages.insert(key, page);

    rt.update(|s, _| s.edit_space(Command::EditSpace));
    settle(&mut rt);
    rt.state.editor.as_mut().unwrap().name = rune::TextEdit::new("Work");
    rt.click("space-own-sign-ins");
    rt.click("space-save");
    settle(&mut rt);
    assert_ne!(home, "Work");
    assert_eq!((rt.state.current().name.as_str(), own(&rt)), ("Work", Some(store.clone())), "the rest is saved before the question");
    assert!(rt.state.menu.is_some());
    rt.click("item-2");
    settle(&mut rt);
    assert!(rt.state.menu.is_none() && own(&rt) == Some(store.clone()) && rt.state.pages.contains_key(&key), "cancelled");

    run(&mut rt);
    assert_eq!(own(&rt), Some(store));
    rt.click("item-1");
    settle(&mut rt);
    assert!(own(&rt).is_none() && rt.find("space-separate").is_none() && !rt.state.pages.contains_key(&key), "its store is gone");
    run(&mut rt);
    assert!(own(&rt).is_some() && rt.state.menu.is_none(), "keeping them separate deletes nothing, so nothing is asked");

    rt.update(|s, _| s.private_space());
    run(&mut rt);
    assert!(own(&rt).is_none() && rt.state.menu.is_none(), "a private space keeps nothing");
}

/// Two real windows of one app: each turn works on its own window's state, both draw, and closing
/// one leaves the other as it was.
#[test]
fn two_windows_draw_their_own_tabs_and_close_apart() {
    use crate::state::windows;
    let mut s = crate::state::tests::fresh();
    s.demo_sidebar();
    let shown = s.model.active.unwrap();
    let spec = rune::AppSpec::new("Tarn", windows::SIZE, || unreachable!(), crate::views::view);
    let app = rune::App::new(spec).init(move || s).turn_scope_with_key(windows::enter, windows::leave).on_close(windows::closed);
    let mut rt = app.headless_runtime(windows::SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, tx| s.open_window(windows::Start::New, tx));
    rt.frame(1.0 / 60.0);
    let second = rt.state.front.clone();
    assert_eq!(rt.shared_window_keys(), [second.as_str()]);
    let start = rt.with_window(&second, |w| {
        w.frame(1.0 / 60.0);
        w.find("start-field").is_some()
    });
    assert_eq!(start, Some(true), "the new window shows its start page");
    rt.update(|s, _| assert_eq!((s.at.as_str(), s.model.active), (windows::MAIN, Some(shown))));
    assert!(rt.find("start-field").is_none());
    assert!(rt.request_close_window(&second));
    rt.update(|s, _| assert_eq!((s.parked.len(), s.model.active), (0, Some(shown))));
}

/// Windows runs the quit hooks when it only asks, and closes the windows once the session ends.
#[test]
fn a_session_that_may_not_end_leaves_the_pages_and_one_that_ends_lets_go_of_everything() {
    use crate::state::windows;
    use rune::QuitReason;
    for reason in [QuitReason::SessionEnd, QuitReason::User] {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        s.engine.tests_started();
        let runs_on = |s: &mut State, tx: &mut rune::Tx| {
            let tabs = s.model.tabs.len();
            windows::quitting(s, tx);
            assert_eq!(s.engine.running(), cfg!(windows) && rune::session_ending());
            assert_eq!(s.model.tabs.len(), tabs);
        };
        let closes = |s: &mut State, tx: &mut rune::Tx| {
            windows::closed(s, tx);
            assert_eq!(s.engine.running(), cfg!(windows) && rune::session_ending() && s.any_open(), "the last window lets go");
        };
        let spec = rune::AppSpec::new("Tarn", windows::SIZE, || unreachable!(), crate::views::view);
        let app = rune::App::new(spec).init(move || s).turn_scope_with_key(windows::enter, windows::leave).on_close(closes).on_quit(runs_on);
        let mut rt = app.headless_runtime(windows::SIZE, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|s, tx| s.open_window(windows::Start::New, tx));
        rt.frame(1.0 / 60.0);
        rt.request_quit(reason);
        assert!(!rt.state.engine.running());
    }
}

#[test]
fn a_page_that_arrives_starts_beside_the_sidebar_and_below_the_bar() {
    use crate::design::size;
    for top in [false, true] {
        let mut rt = window(|s| {
            if top {
                s.layout = Layout::TopTabs
            }
        });
        let key = rt.state.model.active.unwrap();
        rt.state.pages.insert(key, crate::web::tests_page());
        let place = |rt: &mut Runtime<State>, loading: bool| {
            let live = rt.state.live.entry(key).or_default();
            (live.loading, live.committed) = (loading, !loading);
            settle(rt);
            let page = &rt.state.pages[&key];
            (page.within.get(), page.size.get())
        };
        let (x, y) = if top { (0.0, size::TOP_BAR + 2.0 * size::INSET) } else { (rt.state.sidebar_width + size::INSET, 0.0) };
        let free = (1280.0 - x, 800.0 - y);
        let on_its_way = crate::native::DRAWN.then_some((x, y));
        for _ in 0..2 {
            assert_eq!(place(&mut rt, true), (on_its_way, free), "top {top}: a page on its way has a slot of its own");
            assert_eq!(place(&mut rt, false), (Some((x, y)), free), "top {top}: one that is there has the whole window's");
        }
        rt.state.sidebar_width += 40.0;
        let moved = if top { (Some((x, y)), free) } else { (Some((x + 40.0, y)), (free.0 - 40.0, free.1)) };
        assert_eq!(place(&mut rt, false), moved);
    }
}

#[test]
fn the_search_bar_works_over_a_page_of_the_library_and_opening_an_address_leaves_it() {
    use crate::library::Shelf;
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| {
            s.new_tab("https://a.test/");
            s.set_layout(layout);
            s.toggle_shelf(Shelf::History);
        });
        let shelf = |rt: &Runtime<State>| rt.state.library.shelf;
        assert!(rt.find("address-field").is_none());
        let key = rt.state.model.active.unwrap();
        rt.state.live.entry(key).or_default().article = Some("https://a.test/".into());
        settle(&mut rt);
        assert!(rt.find("reader-open").is_none(), "it is the page's behind the shelf");
        rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::EditAddress, tx));
        settle(&mut rt);
        centre(&rt, "address-field");
        assert_eq!((rt.state.address.as_ref().map(|e| e.text.as_str()), shelf(&rt)), (Some(""), Some(Shelf::History)));
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert!(rt.state.address.is_none() && shelf(&rt).is_some(), "Esc puts the page's name back");
        rt.state.edit_address();
        settle(&mut rt);
        rt.state.address = Some(rune::TextEdit::new("https://a.test/"));
        rt.state.submit_address();
        assert_eq!(shelf(&rt), None, "the address the tab is at shows its page");
        rt.state.toggle_shelf(Shelf::History);
        rt.state.address = Some(rune::TextEdit::new("https://b.test/"));
        rt.state.submit_address();
        assert_eq!((shelf(&rt), rt.state.active_tab().map(|t| t.host.as_str())), (None, Some("b.test")));
    }
}

#[test]
fn a_question_starts_on_cancel_and_its_answer_takes_an_arrow_key() {
    use crate::menus::{Entry, Item, more, open};
    let mut rt = window(|_| {});
    let answers = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    for keys in [&[Key::Enter][..], &[Key::Up, Key::Enter]] {
        let answers = answers.clone();
        rt.update(|s, tx| {
            let entries = vec![Entry::Header("Delete it?".into()), Entry::Item(Item::new("delete", "Delete").destructive()), more::cancel()];
            open(s, tx, "toolbar", rune::Side::Bottom, rune::Align::Center, 240.0, entries, move |_, id, _| answers.borrow_mut().push(id.to_owned()));
        });
        settle(&mut rt);
        for key in keys {
            rt.key(KeyEvent::from(key.clone()));
        }
        settle(&mut rt);
        assert!(rt.state.menu.is_none());
    }
    assert_eq!(*answers.borrow(), ["cancel", "delete"]);
}

/// A menu of One, More (A, B) and Two, hung on `anchor`; what is picked is noted.
fn nested(rt: &mut Runtime<State>, anchor: &'static str, align: rune::Align) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
    use crate::menus::{Entry, Item, open};
    let picked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let note = |to: &std::rc::Rc<std::cell::RefCell<Vec<String>>>| {
        let to = to.clone();
        move |_: &mut State, id: &str, _: &mut rune::Tx| to.borrow_mut().push(id.to_owned())
    };
    rt.update(|s, tx| {
        let item = |t: &str| Entry::Item(Item::new(t, t));
        let more = Entry::Item(Item::new("More", "More").submenu(vec![item("A"), item("B")], note(&picked)));
        open(s, tx, anchor, rune::Side::Bottom, align, 240.0, vec![item("One"), more, item("Two")], note(&picked));
    });
    settle(rt);
    picked
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut key = None;
    rt.update(|_, tx| key = tx.focused().map(str::to_owned));
    key
}

#[test]
fn a_submenu_is_opened_walked_and_closed_with_the_keyboard() {
    let mut rt = window(|_| {});
    let picked = nested(&mut rt, "toolbar", rune::Align::Center);
    let press = |rt: &mut Runtime<State>, key: Key| {
        rt.key(KeyEvent::from(key));
        settle(rt);
    };
    let shown = |rt: &Runtime<State>| rt.find("submenu-1").is_some();
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    assert!(!shown(&rt), "a row without one");
    press(&mut rt, Key::Down);
    for (opens, closes) in [(Key::Right, Key::Left), (Key::Enter, Key::Escape)] {
        press(&mut rt, opens);
        assert!(shown(&rt) && rt.find("item-1").is_some(), "the menu stays behind it");
        assert_eq!(focused(&mut rt).as_deref(), Some("sub-item-0"));
        press(&mut rt, closes);
        assert!(!shown(&rt) && rt.state.menu.is_some());
        assert_eq!(focused(&mut rt).as_deref(), Some("item-1"));
    }
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(rt.state.menu.is_none());
    assert_eq!(*picked.borrow(), ["B"]);
}

#[test]
fn the_menu_of_every_command_opens_a_long_menu_inside_the_window_and_runs_a_pick() {
    let mut rt = window_of((900.0, 500.0), |s| s.window_for_tests([900.0, 500.0]));
    rt.update(|s, tx| crate::menus::app::show(s, "hide-sidebar", tx));
    settle(&mut rt);
    rt.click("item-4");
    settle(&mut rt);
    let [_, y, _, h] = rt.presented("submenu-4").unwrap().0;
    assert!(y >= 0.0 && y + h <= 500.0, "{y} {h}");
    rt.click("item-1");
    settle(&mut rt);
    let opened = |s: &State| s.on_start_page() || s.command.is_some();
    assert!(!opened(&rt.state));
    rt.click("sub-item-0");
    settle(&mut rt);
    assert!(rt.state.menu.is_none() && opened(&rt.state), "New Tab ran");
}

#[test]
fn a_shortcut_closes_an_open_menu_and_has_the_keyboard() {
    use crate::keys::Command;
    let open = |rt: &mut Runtime<State>| {
        let entries = vec![crate::menus::Entry::Item(crate::menus::Item::new("one", "One"))];
        rt.update(|s, tx| crate::menus::open(s, tx, "toolbar", rune::Side::Bottom, rune::Align::Center, 240.0, entries, |_, _, _| {}));
        settle(rt);
        assert!(rt.state.menu.is_some());
    };
    for c in [Command::EditAddress, Command::CommandBar, Command::NewTab, Command::Find, Command::ToggleSidebar] {
        let mut rt = window(|_| {});
        open(&mut rt);
        rt.update(|s, tx| crate::views::run_command(s, c, tx));
        settle(&mut rt);
        assert!(rt.state.menu.is_none() && rt.find("item-0").is_none(), "{c:?}");
        if c == Command::EditAddress {
            rt.key(KeyEvent::from(Key::Text("tarn".into())));
            settle(&mut rt);
            assert_eq!(&*rt.state.address.as_ref().unwrap().text, "tarn");
        }
    }
    let mut rt = window(|_| {});
    open(&mut rt);
    let (x, y) = centre(&rt, "profile-button");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.menu.is_none() && rt.find("menu-guard").is_none(), "a click elsewhere closes it and does nothing else");
    rt.click("profile-button");
    settle(&mut rt);
    assert!(rt.state.menu.is_some(), "the next one works again");
}

#[test]
fn a_menu_too_long_for_the_window_scrolls_inside_it() {
    use crate::menus::{Entry, Item, open};
    let (w, h) = (720.0, 480.0);
    for y in [40.0, 240.0, 300.0, 440.0] {
        let mut rt = window_of((w, h), |_| {});
        rt.update(|s, tx| {
            s.bar.menu_at = (40.0, y);
            let entries = (0..24).map(|i| Entry::Item(Item::new(i.to_string(), format!("Item {i}")))).collect();
            open(s, tx, "sidebar-pointer", rune::Side::Bottom, rune::Align::Start, 240.0, entries, |_, _, _| {});
        });
        settle(&mut rt);
        let [_, top, _, tall] = rt.presented("menu-sidebar-pointer").unwrap().0;
        assert!(top >= 8.0 && top + tall <= h - 8.0 && tall > 150.0, "at {y}: {top} {tall}");
        strike(&mut rt, Key::End);
        assert_eq!(focused(&mut rt).as_deref(), Some("item-23"));
        let last = centre(&rt, "item-23").1;
        assert!((top..top + tall).contains(&last), "at {y}: the last item is in reach, {last}");
    }
}

#[test]
fn a_swipe_in_small_steps_over_the_address_shows_the_tab_beside_it() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| {
            s.layout = layout;
            let middle = s.model.visible_tab_order()[1];
            s.select_key(middle);
        });
        let (from, at) = (rt.state.model.active, centre(&rt, "field"));
        let mut swipe = |dx: f32| {
            let steps = std::iter::once((rune::GesturePhase::Began, 0.0, 0.0))
                .chain([(rune::GesturePhase::Moved, 0.0, 1.0 / crate::swipe::WAY)])
                .chain([(rune::GesturePhase::Moved, dx / crate::swipe::WAY, 0.0); 10])
                .chain([(rune::GesturePhase::Ended, 0.0, 0.0)]);
            for (phase, dx, dy) in steps {
                rt.wheel_event(rune::WheelEvent::new(dx, dy).at(at.0, at.1).phase(phase).precise(true));
                rt.frame(1.0 / 60.0);
            }
            settle(&mut rt);
            rt.state.model.active
        };
        assert_ne!(swipe(-10.0), from, "{layout:?}");
        assert_eq!(swipe(10.0), from, "{layout:?}: and back");
    }
}

#[test]
fn a_swipe_that_starts_slowly_over_the_sidebar_shows_the_space_beside_it() {
    let mut rt = window(|s| {
        s.new_space();
        s.switch_space(0);
    });
    let ([x, y, w, h], _) = rt.presented("sidebar").unwrap();
    let at = (x + w / 2.0, y + h * 0.7);
    rt.pointer_move(at.0, at.1);
    let way = if crate::native::natural_scrolling() { -1.0 } else { 1.0 } / crate::swipe::WAY;
    let mut swipe = |towards: f32, first: (f32, f32)| {
        let steps = std::iter::once((rune::GesturePhase::Began, 0.0, 0.0))
            .chain([(rune::GesturePhase::Moved, first.0, first.1)])
            .chain([(rune::GesturePhase::Moved, 3.0, 0.0); 50])
            .chain([(rune::GesturePhase::Ended, 0.0, 0.0)]);
        for (phase, dx, dy) in steps {
            rt.wheel_event(rune::WheelEvent::new(dx * towards * way, dy * way).at(at.0, at.1).phase(phase).precise(true));
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        rt.state.model.space_ix
    };
    for first in [(1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        assert_eq!(swipe(1.0, first), 1, "{first:?}");
        assert_eq!(swipe(-1.0, first), 0, "{first:?}: and back");
    }
}

#[test]
fn a_slow_scroll_over_the_sidebar_still_moves_its_list() {
    let mut rt = window(|s| {
        for i in 0..60 {
            s.new_tab(&format!("https://many.test/{i}"));
        }
    });
    settle(&mut rt);
    let list = format!("lists-{}", rt.state.space());
    let ([x, y, w, h], _) = rt.presented("sidebar").unwrap();
    let at = (x + w / 2.0, y + h * 0.7);
    rt.pointer_move(at.0, at.1);
    let mut scroll = |dy: f32| {
        let steps = std::iter::once((rune::GesturePhase::Began, 0.0)).chain([(rune::GesturePhase::Moved, dy); 40]).chain([(rune::GesturePhase::Ended, 0.0)]);
        for (phase, dy) in steps {
            rt.wheel_event(rune::WheelEvent::new(0.0, dy / crate::swipe::WAY).at(at.0, at.1).phase(phase).precise(true));
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        rt.presented(&list).unwrap().0[1]
    };
    let (up, down) = (scroll(-1.0), scroll(1.0));
    assert!((up - down).abs() >= 36.0, "from {up} to {down}");
}

#[test]
fn a_submenu_follows_the_pointer_and_flips_at_the_windows_edge() {
    for (anchor, align, left) in [("toolbar", rune::Align::Center, false), ("page-menu", rune::Align::End, true)] {
        let mut rt = window(|s| {
            if left {
                s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, false);
            }
        });
        let picked = nested(&mut rt, anchor, align);
        let shown = |rt: &Runtime<State>| rt.find("submenu-1").is_some();
        let step = |rt: &mut Runtime<State>, (x, y): (f32, f32)| {
            rt.pointer_move(x, y);
            rt.frame(1.0 / 60.0);
        };
        let (more, two) = (centre(&rt, "item-1"), centre(&rt, "item-2"));
        step(&mut rt, more);
        assert!(!shown(&rt), "only once the pointer rests");
        settle(&mut rt);
        assert!(shown(&rt));
        let (menu, inner) = (rt.presented(&format!("menu-{anchor}")).unwrap().0, rt.presented("submenu-1").unwrap().0);
        assert_eq!(inner[0] < menu[0], left);
        assert!(inner[0] >= menu[0] + menu[2] || inner[0] + inner[2] <= menu[0], "beside it: {menu:?} {inner:?}");
        assert!((centre(&rt, "sub-item-0").1 - more.1).abs() < 1.0, "level with its row");

        let to = centre(&rt, "sub-item-1");
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            step(&mut rt, (more.0 + (to.0 - more.0) * t, more.1 + (to.1 - more.1) * t));
            assert!(shown(&rt), "on the way, at {t}");
        }
        step(&mut rt, two);
        settle(&mut rt);
        assert!(!shown(&rt), "another row closes it");

        rt.pointer_down(more.0, more.1);
        rt.pointer_up(more.0, more.1);
        settle(&mut rt);
        assert!(shown(&rt), "a click opens it too");
        let b = centre(&rt, "sub-item-1");
        rt.pointer_move(b.0, b.1);
        rt.pointer_down(b.0, b.1);
        rt.pointer_up(b.0, b.1);
        settle(&mut rt);
        assert!(rt.state.menu.is_none());
        assert_eq!(*picked.borrow(), ["B"]);

        nested(&mut rt, anchor, align);
        step(&mut rt, more);
        settle(&mut rt);
        rt.pointer_down(640.0, 700.0);
        rt.pointer_up(640.0, 700.0);
        settle(&mut rt);
        assert!(rt.state.menu.is_none(), "a press outside closes both");
    }
}

#[test]
fn a_tabs_menu_shows_split_view_beside_it() {
    let mut rt = window(|_| {});
    let key = *rt.state.model.ephemeral_keys().first().unwrap();
    rt.update(|s, tx| crate::tab_menus::tab(s, key, row(key), tx));
    settle(&mut rt);
    rt.focus_by_role("menuitem", "Split View");
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Right));
    settle(&mut rt);
    assert!(rt.state.menu.is_some());
    assert!(focused(&mut rt).is_some_and(|k| k.starts_with("sub-item-")));
}

#[test]
fn return_presses_the_focused_button_and_holding_it_answers_nothing() {
    let enter = || KeyEvent::from(Key::Enter);
    let focus = |rt: &mut Runtime<State>, key: &'static str| {
        rt.update(|_, tx| tx.focus(key, true));
        settle(rt);
    };
    let mut rt = window(|_| {});
    focus(&mut rt, "page-menu");
    rt.key(enter());
    settle(&mut rt);
    assert!(rt.state.menu.is_some());
    for (asked, kind) in [("prompt-yes", engine::PromptKind::Location), ("prompt", engine::PromptKind::Confirm)] {
        let guarded = kind.is_permission();
        let mut rt = window(|s| s.demo_prompt(kind));
        rt.update(|s, tx| {
            s.poll_safety(tx);
        });
        settle(&mut rt);
        focus(&mut rt, asked);
        if guarded {
            rt.update(|s, tx| {
                s.sidebar_width += 10.0;
                s.poll_safety(tx);
            });
            rt.key(enter());
            rt.frame(1.0 / 60.0);
            assert!(rt.state.front_prompt().is_some(), "{asked}: too soon after it moved");
            std::thread::sleep(browser_core::prompts::BYPASS_DELAY);
        }
        rt.repeat_key(enter());
        settle(&mut rt);
        assert!(rt.state.front_prompt().is_some(), "{asked}: held since before");
        rt.key(enter());
        settle(&mut rt);
        assert!(rt.state.front_prompt().is_none(), "{asked}");
    }
}

#[test]
fn every_answer_to_a_question_is_reached_with_tab_and_the_second_can_end_them() {
    let mut rt = window(|_| {});
    for keys in [&["prompt", "prompt-no", "prompt-yes"][..], &["prompt", "prompt-silence", "prompt-no", "prompt-yes"]] {
        rt.update(|s, tx| {
            s.demo_question(engine::PromptKind::Location);
            s.poll_safety(tx);
        });
        settle(&mut rt);
        let mut keys = keys.to_vec();
        if rt.state.may_remember() {
            keys.insert(keys.len() - 1, "prompt-always");
        }
        let mut seen = Vec::new();
        for _ in &keys {
            rt.update(|_, tx| seen.extend(tx.focused().map(str::to_owned)));
            rt.key(KeyEvent::from(Key::Tab));
            settle(&mut rt);
        }
        assert_eq!(seen, keys);
        rt.update(|s, _| s.answer_prompt(false, false));
        settle(&mut rt);
    }
}

#[test]
fn a_message_over_the_page_is_one_line_closed_with_its_cross() {
    let mut rt = window(|s| s.demo_event(engine::Event::PopupBlocked(url::Url::parse("https://b.test/").ok())));
    let [_, _, _, h] = rt.presented("notice").unwrap().0;
    assert!(h < 60.0, "{h}");
    let cross = rt.find_by_role("button", "Dismiss").unwrap().rect;
    rt.pointer_move(cross[0] + 5.0, cross[1] + 5.0);
    rt.pointer_down(cross[0] + 5.0, cross[1] + 5.0);
    rt.pointer_up(cross[0] + 5.0, cross[1] + 5.0);
    settle(&mut rt);
    assert!(rt.state.tab_safety().unwrap().notice.is_none());
}

#[test]
fn an_extensions_question_keeps_its_five_answers_inside_the_card() {
    for size in [(1280.0, 800.0), crate::state::windows::MIN_SIZE] {
        let asks = |s: &mut State| s.demo_question(engine::PromptKind::ExtensionAccess { extension: "Vault".into(), key: "a".into() });
        let mut rt = window_of(size, |s| {
            asks(s);
            s.answer_prompt(false, false);
            asks(s);
        });
        rt.update(|s, tx| {
            s.poll_safety(tx);
        });
        settle(&mut rt);
        let [left, top, w, h] = rt.presented("prompt").unwrap().0;
        for key in ["prompt-silence", "prompt-never", "prompt-no", "prompt-yes", "prompt-always"] {
            let [x, y, bw, bh] = rt.presented(key).unwrap().0;
            assert!(x >= left && x + bw <= left + w && y >= top && y + bh <= top + h, "{key} at {size:?}: {:?} in {:?}", [x, y, bw, bh], [left, top, w, h]);
        }
    }
}

#[test]
fn the_site_card_ends_inside_the_smallest_window() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window_of((720.0, 480.0), |s| {
            s.layout = layout;
            s.demo_script();
            s.safety.site_card = true;
        });
        settle(&mut rt);
        let host = rt.state.current_site().unwrap().2;
        let card = rt.find_by_role("dialog", &format!("Settings for {host}")).unwrap();
        assert!(card.rect[1] >= 0.0 && card.rect[1] + card.rect[3] <= 480.0, "{layout:?}: {:?}", card.rect);
    }
}

/// How opaque the cover of the whole site card is, in the fill of security surfaces.
#[track_caller]
fn cover(rt: &Runtime<State>) -> Option<f32> {
    let key = |e: &rune::ElementInfo, key: &str| e.key.as_deref() == Some(key);
    let all = rt.elements();
    let card = all.iter().find(|e| key(e, "site-card")).expect("the site card").rect;
    let cover = all.iter().find(|e| key(e, "glass-cover"))?;
    assert!(
        cover.fill == rt.state.secure_palette().float && cover.fill.a == 1.0 && cover.rect == card,
        "the cover covers the card: {:?} {:?} in {card:?}",
        cover.fill,
        cover.rect
    );
    Some(cover.opacity)
}

#[track_caller]
fn let_the_site_card_stand(rt: &mut Runtime<State>) {
    settle(rt);
    for _ in 0..2 {
        rt.update(|s, tx| {
            s.poll_site_card(tx);
        });
        settle(rt);
        assert_eq!(cover(rt), Some(1.0), "opaque until it stands");
        std::thread::sleep(std::time::Duration::from_millis(410));
    }
    rt.update(|s, tx| assert!(s.poll_site_card(tx) && !s.poll_site_card(tx), "it gets its glass once"));
    settle(rt);
    assert_eq!(cover(rt), Some(0.0));
}

#[test]
fn the_site_card_is_opaque_until_it_stands_and_again_when_it_moves() {
    let mut s = crate::state::tests::fresh();
    s.demo_tabs();
    s.safety.site_card = true;
    s.sheet_kind.set(crate::themes::Sheet::Drawn);
    s.sidebar_width = 30.0;
    fn view(s: &State, cx: &mut Cx<State>) -> rune::El {
        let anchors = ["lock", "sidebar-rail"].map(|key| rune::el().key(key).size(s.sidebar_width, 30.0));
        rune::col().size(1280.0, 800.0).children(anchors).children(crate::safety::site_card(s, cx, s.drawn_dark.get()).into_iter().flatten())
    }
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(false, 1.0));
    settle(&mut rt);
    let_the_site_card_stand(&mut rt);

    let at = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("site-card")).unwrap().rect;
    let before = at(&rt);
    rt.update(|s, _| s.sidebar_width = 90.0);
    rt.frame(1.0 / 60.0);
    assert_ne!(at(&rt), before);
    assert_eq!(cover(&rt), Some(1.0), "covered in the frame that moves it");
    let_the_site_card_stand(&mut rt);

    let (key, profile, host) = rt.state.current_site().unwrap();
    for editing in [Some((key.private, profile, host)), None] {
        rt.update(|s, _| s.safety.styles.editing = editing);
        let height = at(&rt)[3];
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
            assert_eq!(cover(&rt), Some(1.0), "covered in every frame that resizes it");
        }
        assert_ne!(at(&rt)[3], height);
        let_the_site_card_stand(&mut rt);
    }

    rt.update(|s, _| s.sheet_kind.set(crate::themes::Sheet::Solid));
    settle(&mut rt);
    let glass = |rt: &Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref() == Some("glass-tint"));
    assert!(!glass(&rt) && cover(&rt) == Some(1.0), "no glass, and all of the card opaque");
    std::thread::sleep(std::time::Duration::from_millis(720));
    rt.update(|s, tx| assert!(!s.poll_site_card(tx), "the time it is opaque counts for nothing"));
    rt.update(|s, _| s.sheet_kind.set(crate::themes::Sheet::Drawn));
    settle(&mut rt);
    let_the_site_card_stand(&mut rt);

    rt.update(|s, tx| {
        s.close_site_card();
        assert!(!s.poll_site_card(tx) && s.safety.card_stands.get().is_none(), "opened again, it starts opaque");
    });
}

/// `fills` from the last opaque one up, as one colour where there is one.
fn as_seen(fills: impl IntoIterator<Item = Color>) -> Vec<u32> {
    let mut seen = Vec::new();
    for fill in fills.into_iter().map(design::packed).filter(|fill| fill & 0xff != 0) {
        match seen.last_mut() {
            _ if fill & 0xff == 0xff => seen = vec![fill],
            Some(under) if *under & 0xff == 0xff => *under = browser_core::theme::over(fill, *under),
            _ => seen.push(fill),
        }
    }
    seen
}

fn only_the_site_card(s: &State, cx: &mut Cx<State>) -> rune::El {
    let dark = s.drawn_dark.get();
    crate::tip::prepare(s, cx, dark);
    let anchors = ["lock", "sidebar-rail"].map(|key| rune::el().key(key).size(30.0, 30.0));
    rune::col().size(1280.0, 800.0).children(anchors).children(crate::safety::site_card(s, cx, dark).into_iter().flatten())
}

#[test]
fn the_site_card_draws_only_what_its_glass_was_checked_for() {
    type Scene = (&'static str, fn(&mut State));
    let scenes: [Scene; 7] = [
        ("card", |_| {}),
        ("not secure", |s| {
            s.model.active = s.model.new_tab(&s.core, "http://plain.example/", None, browser_core::layout::TabPlacement::Top);
            s.model.reload_space(&s.core);
            s.sync();
        }),
        ("choices", |s| {
            let (_, profile, host) = s.current_site().unwrap();
            s.core.disk.zap_element(profile, &host, ".ad").unwrap();
            s.set_permission(false, "https://www.youtube.com", "camera", Some(true));
            let owner = s.model.profile().unwrap().1;
            s.core.disk.create_space(owner, "Other", "").unwrap();
            s.model.reload_space(&s.core);
            s.pause_site("www.youtube.com", true);
            let key = s.model.active.unwrap();
            s.set_icon(key, "youtube.com", &engine::favicon::png_from_premultiplied(1, 1, vec![255; 4]).unwrap());
            s.sync();
        }),
        ("style sheet", |s| {
            let (key, profile, host) = s.current_site().unwrap();
            s.safety.styles.editing = Some((key.private, profile, host));
            s.safety.styles.error = Some("Too long".into());
        }),
        ("script", |s| {
            s.demo_script();
            s.safety.scripts.armed = None;
        }),
        ("script with a fault", |s| {
            s.demo_script();
            s.safety.scripts.armed = None;
            s.safety.scripts.error = Some("Too long".into());
        }),
        ("unsaved script", |s| {
            s.demo_script();
            s.demo_draft();
        }),
    ];
    for (dark, (scene, setup)) in [false, true].into_iter().flat_map(|dark| scenes.map(|scene| (dark, scene))) {
        let mut s = crate::state::tests::fresh();
        s.theme = if dark { Theme::Dark } else { Theme::Light };
        s.drawn_dark.set(dark);
        s.demo_tabs();
        setup(&mut s);
        s.safety.site_card = true;
        s.sheet_kind.set(crate::themes::Sheet::Drawn);
        let mut rt = Runtime::new(s, only_the_site_card, (1280.0, 800.0), Env::new(true, 1.0));
        settle(&mut rt);
        let look = rt.state.site_look(rt.state.active_tab().unwrap().connection);
        assert!(look.glass, "{scene}");
        let tint = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("glass-tint")).unwrap();
        assert_eq!((tint.effective_fill, tint.opacity), (Some(look.p.float), 1.0), "{scene}: the glass is as thick as it was checked");
        rt.update(|s, _| s.safety.card_stands.set(s.safety.card_at));
        settle(&mut rt);
        let listed: Vec<(u32, Vec<u32>)> = look.drawn().into_iter().map(|(ink, fills)| (design::packed(ink), as_seen(fills))).collect();
        assert!(listed.contains(&(design::packed(crate::tip::focus_ink(&rt.state, dark)), vec![])), "the focus ring");
        let tile = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("site-icon")).unwrap();
        assert!(scene != "choices" || tile.fill.a == 1.0, "the site's icon lies on an opaque tile");
        let check = |rt: &Runtime<State>, state: &str| {
            let all = rt.elements();
            let mut inks = 0;
            for (i, e) in all.iter().enumerate() {
                let mut above: Vec<usize> = std::iter::successors(e.parent, |at| all[*at].parent).collect();
                let Some(card) = above.iter().position(|at| all[*at].key.as_deref() == Some("site-card")) else { continue };
                above.truncate(card);
                let key = |at: usize| all[at].key.as_deref().unwrap_or_default();
                if key(i).starts_with("glass-") {
                    continue;
                }
                let own = e.effective_fill.filter(|fill| fill.a > 0.0);
                if key(i) == "site-icon" || above.iter().any(|at| key(*at) == "site-icon") {
                    assert!(own.is_none_or(|fill| fill.a == 1.0), "{scene}: the site's icon needs an opaque tile");
                    continue;
                }
                let under = as_seen(above.iter().rev().filter_map(|at| all[*at].effective_fill));
                let with_own = as_seen(above.iter().rev().filter_map(|at| all[*at].effective_fill).chain(own));
                let said = || format!("{scene}, dark {dark}, {state}: {} {:?} {:?}", e.path, e.text, e.label);
                for ink in [e.text_color, e.border_color].into_iter().flatten().filter(|ink| ink.a > 0.0) {
                    let on = if Some(ink) == e.border_color { &under } else { &with_own };
                    assert!(listed.contains(&(design::packed(ink), on.clone())), "{} draws {} on {on:08x?}", said(), ink.hex());
                    inks += 1;
                }
                if let Some(fill) = own {
                    let carries = listed.iter().any(|(_, fills)| *fills == with_own) || listed.contains(&(design::packed(fill), under));
                    assert!(carries, "{} is filled with {}", said(), fill.hex());
                }
            }
            assert!(inks > 20, "{scene}: {inks}");
        };
        check(&rt, "at rest");
        let mut reached = std::collections::BTreeSet::new();
        for _ in 0..4 {
            let controls: Vec<_> = rt.elements().into_iter().filter(|e| e.focusable && e.path.contains("site-card-body")).collect();
            for e in controls {
                let [x, y, w, h] = e.visible;
                if w < 4.0 || h < 4.0 || !reached.insert(e.path.clone()) {
                    continue;
                }
                let (x, y) = (x + w / 2.0, y + h / 2.0);
                rt.pointer_move(x, y);
                settle(&mut rt);
                check(&rt, "under the pointer");
                rt.pointer_down(x, y);
                settle(&mut rt);
                check(&rt, "pressed");
                rt.pointer_move(1270.0, 790.0);
                rt.pointer_up(1270.0, 790.0);
            }
            let [x, y, w, h] = rt.presented("site-card-body").unwrap().0;
            rt.wheel_xy(x + w / 2.0, y + h / 2.0, 0.0, 250.0);
            settle(&mut rt);
        }
        assert!(reached.iter().any(|path| path.contains("site-privacy")) && reached.len() > 12, "{scene}: {reached:?}");
    }
}

fn site_card_over(sheet: crate::themes::Sheet, setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = crate::state::tests::fresh();
    s.demo_tabs();
    s.safety.site_card = true;
    s.sheet_kind.set(sheet);
    setup(&mut s);
    let mut rt = Runtime::new(s, only_the_site_card, (1280.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt.update(|s, _| s.safety.card_stands.set(s.safety.card_at));
    settle(&mut rt);
    rt
}

#[test]
fn the_site_cards_glass_blurs_all_that_lies_under_it() {
    use crate::themes::{SITE_BLUR, Sheet};
    let part =
        |rt: &Runtime<State>, key: &str| -> Vec<_> { rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(key))).collect() };
    let card = |rt: &Runtime<State>| part(rt, "site-card")[0].rect;
    let blurred = |rt: &Runtime<State>| {
        let panes: Vec<_> = part(rt, "glass-").into_iter().filter(|e| e.backdrop_blur > 0.0).collect();
        assert!(panes.iter().all(|e| e.rect == card(rt)), "each covers the card");
        panes.iter().map(|e| e.backdrop_blur * e.backdrop_blur).sum::<f32>().sqrt()
    };
    let rt = site_card_over(Sheet::Drawn, |_| {});
    assert!((blurred(&rt) - SITE_BLUR).abs() < 0.5 && part(&rt, "glass-cover")[0].opacity == 0.0);

    fn over_webkit(s: &State, cx: &mut Cx<State>) -> rune::El {
        s.sheet_kind.set(Sheet::Drawn);
        let look = s.site_look(browser_core::command::Connection::Secure);
        s.sheet_kind.set(Sheet::System);
        let open = s.safety.site_card;
        let card =
            open.then(|| s.site_surface(rune::el().key("site-card").size(300.0, 500.0), &look, cx.layout("site-card")).on_layout_tx(State::site_card_moved));
        // No page here is WebKit's, so only this lets the card count as glass between two frames.
        s.sheet_kind.set(Sheet::Drawn);
        rune::col().size(1280.0, 800.0).children(crate::safety::with_its_blur(s, card).into_iter().flatten())
    }
    let mut s = crate::state::tests::fresh();
    s.demo_tabs();
    s.safety.site_card = true;
    s.safety.card_view.replace(Some(rune::NativeView::new()));
    let mut rt = Runtime::new(s, over_webkit, (1280.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let by_system = |rt: &Runtime<State>| rt.native_views().iter().map(|v| v.rect).collect::<Vec<_>>();
    let poll = |rt: &mut Runtime<State>, ms: u64| {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        rt.update(|s, tx| {
            s.poll_site_card(tx);
        });
        settle(rt);
    };
    assert!((blurred(&rt) - SITE_BLUR).abs() < 0.5, "what the shell draws under the card is blurred over WebKit's pages too");
    let at = card(&rt);
    poll(&mut rt, 0);
    poll(&mut rt, 0);
    assert!(by_system(&rt).is_empty() && cover(&rt) == Some(1.0));
    poll(&mut rt, 800);
    assert_eq!(by_system(&rt), [at], "the page is blurred by the system, which is late, under the cover");
    poll(&mut rt, 0);
    assert_eq!(cover(&rt), Some(1.0), "a stall takes nothing from the time the blur needs to start");
    poll(&mut rt, 410);
    assert_eq!((by_system(&rt), cover(&rt)), (vec![at], Some(0.0)));
    rt.update(|s, tx| s.site_card_moved([0.0; 4], tx));
    poll(&mut rt, 0);
    assert_eq!(by_system(&rt), [at], "a card that moved can be seen at its old place for a frame more");
    for step in 1..=4 {
        rt.update(move |s, tx| s.site_card_moved([step as f32; 4], tx));
        poll(&mut rt, 15);
    }
    assert!(by_system(&rt).is_empty(), "no blur lies beside a card that moves");
    rt.update(move |s, tx| s.site_card_moved(at, tx));
    poll(&mut rt, 0);
    assert_eq!(cover(&rt), Some(1.0), "back at its old place, it waits for its blur again");
    poll(&mut rt, 310);
    rt.update(|s, _| s.safety.site_card = false);
    poll(&mut rt, 0);
    assert_eq!(by_system(&rt), [at], "so can a card that closed");
    poll(&mut rt, 40);
    assert!(by_system(&rt).is_empty() && rt.state.safety.card_view.borrow().is_none(), "then the blur goes too, and its view");
}

#[test]
fn the_site_card_is_opaque_in_the_very_frame_its_glass_goes() {
    fn click_the_scripts_switch(rt: &mut Runtime<State>) {
        let (x, y) = centre(rt, "site-script-on");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    let hides = |rt: &Runtime<State>| {
        let all = rt.elements();
        let card = all.iter().find(|e| e.key.as_deref() == Some("site-card")).unwrap();
        let fills = all.iter().filter(|e| matches!(e.key.as_deref(), Some("site-card" | "glass-cover")) && e.rect == card.rect);
        fills.filter_map(|e| Some(e.effective_fill?.a * e.opacity)).fold(0.0, f32::max)
    };
    type Change = (&'static str, fn(&mut Runtime<State>));
    let changes: [Change; 3] = [
        ("it asks for the second click", click_the_scripts_switch),
        ("the window turns solid", |rt| rt.update(|s, _| s.sheet_kind.set(crate::themes::Sheet::Solid))),
        ("the system asks for less transparency", |rt| rt.update(|s, _| s.themes.asked.set((true, false)))),
    ];
    for (dark, (what, change)) in [false, true].into_iter().flat_map(|dark| changes.map(|change| (dark, change))) {
        let mut rt = site_card_over(crate::themes::Sheet::Drawn, |s| {
            s.theme = if dark { Theme::Dark } else { Theme::Light };
            s.drawn_dark.set(dark);
            s.demo_script();
            s.safety.scripts.armed = None;
        });
        assert_eq!(hides(&rt), 0.0, "{what}: glass before");
        change(&mut rt);
        let hidden: Vec<f32> = (0..40)
            .map(|_| {
                rt.frame(1.0 / 60.0);
                hides(&rt)
            })
            .collect();
        assert!(!rt.state.site_look(rt.state.active_tab().unwrap().connection).glass, "{what}");
        assert_eq!(hidden, [1.0; 40], "{what}, dark {dark}: opaque in every frame");
        assert_eq!(cover(&rt), Some(1.0), "{what}, dark {dark}");
    }
}

#[test]
fn the_old_blur_goes_while_the_site_card_still_slides() {
    fn view(s: &State, cx: &mut Cx<State>) -> rune::El {
        let anchors = ["lock", "sidebar-rail"].map(|key| rune::el().key(key).size(s.sidebar_width, 30.0));
        rune::col().size(1280.0, 800.0).children(anchors).children(crate::safety::site_card(s, cx, s.drawn_dark.get()).into_iter().flatten())
    }
    let mut s = crate::state::tests::fresh();
    s.demo_tabs();
    s.safety.site_card = true;
    s.sheet_kind.set(crate::themes::Sheet::Drawn);
    s.sidebar_width = 30.0;
    let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(false, 1.0));
    settle(&mut rt);
    let_the_site_card_stand(&mut rt);
    assert!(rt.state.safety.card_blur.is_some());
    rt.poll = Some(|s, _, tx| s.poll_site_card(tx));
    settle(&mut rt);
    let (at, two_frames) = (rt.state.safety.card_at, std::time::Duration::from_millis(34));
    assert!(rt.next_wake().is_none_or(|wake| wake > two_frames), "nothing else wakes the window");
    let moved = std::time::Instant::now();
    rt.update(|s, _| s.sidebar_width = 90.0);
    assert!((0..5).any(|_| {
        rt.frame(1.0 / 60.0);
        rt.state.safety.card_at != at
    }));
    // The system may slide the card without a frame of the window's own.
    assert!(rt.next_wake().is_some_and(|wake| wake <= two_frames), "the move itself has the old blur taken away");
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    // A machine that took longer than the slide may have the blur of the new place by now.
    let slid = moved.elapsed() >= crate::state::safety::FOLLOWS;
    let blur = rt.state.safety.card_blur;
    assert!(blur.is_none() || slid && blur != at, "{blur:?}");
}

#[test]
fn what_the_site_card_asks_is_on_the_fill_of_security_surfaces() {
    let rt = site_card_over(crate::themes::Sheet::Drawn, |s| s.demo_script());
    assert!(rt.state.asks_in_site_card());
    assert_eq!(cover(&rt), Some(1.0), "all of the card, in one opaque colour");

    let mut rt = window(|s| {
        s.demo_tabs();
        s.theme = Theme::Dark;
        s.drawn_dark.set(true);
        let css = "@tarn-theme { name: \"Mine\"; scheme: dark; }\n:root { --tarn-page: #102030; --tarn-surface: #3a4a5a; }";
        s.add_css(crate::themes::library::Kind::Theme, Ok(css.into()));
    });
    assert_ne!(rt.state.palette(true).float, rt.state.secure_palette_in(true).float, "a theme whose menus have a fill of their own");
    rt.update(crate::menus::clear_site);
    settle(&mut rt);
    let menu = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("menu-toolbar")).unwrap().effective_fill.unwrap();
    assert_eq!(menu, rt.state.secure_palette().float);
}

fn connect(s: &mut State, connection: Connection) {
    let key = s.model.active;
    let space = &mut s.spaces[s.model.space_ix];
    let tab = space.tiles.iter_mut().chain(&mut space.pinned).chain(&mut space.tabs).find(|t| Some(t.key) == key);
    tab.unwrap().connection = connection;
}

fn show_slim(s: &mut State, slim: Slim) {
    match slim {
        Slim::Popup => s.demo_event(engine::Event::PopupBlocked(url::Url::parse("https://b.test/").ok())),
        Slim::Hangs => {
            s.demo_hang();
            s.live_mut(s.model.active.unwrap());
        }
        Slim::External => s.demo_event(engine::Event::ExternalScheme { url: "mailto:a@b.test".parse().unwrap(), origin: Some("https://a.test".into()) }),
    }
}

fn only_the_notices(s: &State, cx: &mut Cx<State>) -> rune::El {
    crate::tip::prepare(s, cx, s.drawn_dark.get());
    let page = rune::col().key("page").size(1280.0 - s.sidebar_width, 800.0).children(crate::safety::layers(s));
    rune::col().size(1280.0, 800.0).children(crate::safety::slim_blurs(s)).child(page)
}

/// Notices over a secure page under glass this shell draws, their buttons past their wait.
fn notices_over(dark: bool, reduce_motion: bool, setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = crate::state::tests::fresh();
    s.theme = if dark { Theme::Dark } else { Theme::Light };
    s.drawn_dark.set(dark);
    s.sidebar_width = 0.0;
    setup(&mut s);
    connect(&mut s, Connection::Secure);
    s.sheet_kind.set(crate::themes::Sheet::Drawn);
    s.tests_settle();
    let mut rt = Runtime::new(s, only_the_notices, (1280.0, 800.0), Env::new(reduce_motion, 1.0));
    settle(&mut rt);
    rt
}

fn let_the_notices_stand(rt: &mut Runtime<State>) {
    rt.update(|s, _| Slim::ALL.map(|slim| s.slim(slim)).iter().for_each(|of| of.stands.set(of.at)));
    settle(rt);
}

/// How opaque the cover of the whole bar of `slim` is, and whether glass lies under it.
#[track_caller]
fn slim_cover(rt: &Runtime<State>, slim: Slim) -> (f32, bool) {
    let all = rt.elements();
    let bar = all.iter().position(|e| e.key.as_deref() == Some(slim.key())).expect("the notice");
    let part = |key: &str| all.iter().find(|e| e.parent == Some(bar) && e.key.as_deref() == Some(key));
    let cover = part("glass-cover").expect("its cover");
    assert_eq!((cover.fill.a, cover.rect), (1.0, all[bar].rect), "{slim:?}: it covers the bar");
    (cover.opacity, part("glass-tint").is_some())
}

#[test]
fn a_slim_notice_is_glass_over_a_secure_page_only() {
    type Change = (&'static str, fn(&mut State));
    let changes: [Change; 11] = [
        ("not secure", |s| connect(s, Connection::NotSecure)),
        ("a certificate only the user trusted", |s| {
            let page = url::Url::parse("https://nas.test/").unwrap();
            connect(s, Connection::of(&page, Some(&page), |_| true));
        }),
        ("a page without a site", |s| connect(s, Connection::Unknown)),
        ("less transparency", |s| s.themes.asked.set((true, false))),
        ("more contrast", |s| s.themes.asked.set((false, true))),
        ("a solid window", |s| s.sheet_kind.set(crate::themes::Sheet::Solid)),
        ("glass of the system, which blurs no page of the shell's", |s| s.sheet_kind.set(crate::themes::Sheet::System)),
        ("a theme without glass", |s| {
            let theme = browser_core::theme::ThemeRef::BuiltIn("high-contrast");
            browser_core::theme_library::choose(&s.core.disk, theme, browser_core::theme::Scheme::Dark).unwrap();
            s.theme_changed();
        }),
        ("a link preview over it", |s| s.open_peek(s.model.active, "https://b.test/", None)),
        ("a stopped page", |s| {
            let url = "https://bad.test/".parse().unwrap();
            let key = s.model.active.unwrap();
            s.live_mut(key).safety.stopped = Some(crate::state::safety::Stopped::Listed { url, category: shield::Category::Malware });
            s.tests_settle();
        }),
        ("a button that waits", |s| s.sidebar = !s.sidebar),
    ];
    for (dark, slim) in [false, true].into_iter().flat_map(|dark| Slim::ALL.map(|slim| (dark, slim))) {
        // High Contrast is a dark theme.
        for (what, change) in changes.into_iter().filter(|(what, _)| dark || *what != "a theme without glass") {
            let mut rt = notices_over(dark, true, |s| show_slim(s, slim));
            assert_eq!(slim_cover(&rt, slim), (1.0, true), "{slim:?}, dark {dark}: opaque until it stands");
            let_the_notices_stand(&mut rt);
            assert_eq!(slim_cover(&rt, slim), (0.0, true), "{slim:?}, dark {dark}: glass over a secure page");
            rt.update(move |s, _| change(s));
            for frame in 0..30 {
                rt.frame(1.0 / 60.0);
                assert_eq!(slim_cover(&rt, slim).0, 1.0, "{slim:?}, dark {dark}: {what}, frame {frame}");
            }
            assert_eq!(slim_cover(&rt, slim).1, what == "a button that waits", "{slim:?}: {what}");
            settle(&mut rt);
            let cover = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("glass-cover")).unwrap();
            assert_eq!(cover.fill, rt.state.secure_palette().float, "{slim:?}: {what}");
        }
    }
}

#[test]
fn the_blur_of_a_slim_notice_lies_under_all_that_the_window_draws() {
    let mut rt = window(|s| show_slim(s, Slim::Popup));
    let at = rt.presented("notice").unwrap().0;
    rt.update(move |s, _| (s.safety.slim[0].blur, s.safety.slim[0].view) = (Some(at), Some(rune::NativeView::new()).into()));
    settle(&mut rt);
    let all = rt.elements();
    let place = |key: &str| all.iter().position(|e| e.key.as_deref() == Some(key)).expect(key);
    assert!(rt.native_views().iter().any(|v| near(v.rect, at)));
    assert!(place("notice-blur") < place("content"), "it would clear the notice drawn before it");
}

#[test]
fn a_refused_pop_up_without_an_address_is_a_slim_notice_too() {
    let rt = notices_over(true, true, |s| s.demo_event(engine::Event::PopupBlocked(None)));
    assert!(rt.state.slim_look(Slim::Popup).glass && rt.find("notice-open").is_none());
}

#[test]
fn every_other_notice_and_question_is_opaque() {
    use engine::PromptKind as K;
    let url = || url::Url::parse("https://b.test/").unwrap();
    let offers = [
        None,
        Some(Offer::Open(url())),
        Some(Offer::Link(url())),
        Some(Offer::WebKit(url())),
        Some(Offer::Translate("de".into(), url().into())),
        Some(Offer::ShowOriginal),
        Some(Offer::Filter),
    ];
    for (i, offer) in offers.into_iter().enumerate() {
        let mut rt = notices_over(i % 2 == 0, true, |s| {
            show_slim(s, Slim::Popup);
            s.notify(s.model.active.unwrap(), "Blocked a pop-up window", offer);
        });
        let_the_notices_stand(&mut rt);
        assert_eq!(slim_cover(&rt, Slim::Popup), (1.0, false), "notice {i}");
    }
    let kinds = [
        K::Alert,
        K::Confirm,
        K::Text { default: String::new() },
        K::Camera,
        K::Microphone,
        K::CameraAndMicrophone,
        K::Location,
        K::Credentials { realm: String::new(), failed: false },
        K::ClientCertificate { names: vec!["a".into()] },
        K::ExtensionAccess { extension: "Vault".into(), key: "a".into() },
        K::MaliciousDownload { file: "a.dmg".into() },
        K::ResendForm,
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        let what = format!("{kind:?}");
        let rt = notices_over(i % 2 == 0, true, |s| s.demo_prompt(kind));
        let all = rt.elements();
        let card = all.iter().find(|e| e.key.as_deref() == Some("prompt")).expect(&what);
        assert_eq!(card.effective_fill, Some(rt.state.secure_palette().float), "{what}");
        assert!(card.fill.a == 1.0 && all.iter().all(|e| e.key.as_deref() != Some("glass-tint")), "{what}");
    }
}

#[test]
fn the_slim_notices_draw_only_what_their_glass_was_checked_for() {
    for (dark, slim) in [false, true].into_iter().flat_map(|dark| Slim::ALL.map(|slim| (dark, slim))) {
        let mut rt = notices_over(dark, true, |s| show_slim(s, slim));
        let_the_notices_stand(&mut rt);
        let look = rt.state.slim_look(slim);
        let listed: Vec<(u32, Vec<u32>)> = look.drawn().into_iter().map(|(ink, fills)| (design::packed(ink), as_seen(fills))).collect();
        assert!(listed.contains(&(design::packed(crate::tip::focus_ink(&rt.state, dark)), vec![])), "{slim:?}, glass {}: the focus ring", look.glass);
        let check = |rt: &Runtime<State>, state: &str| {
            let all = rt.elements();
            let tint = all.iter().find(|e| e.key.as_deref() == Some("glass-tint")).unwrap();
            assert_eq!((tint.effective_fill, tint.opacity), (Some(look.p.float), 1.0), "{slim:?}: the glass is as thick as it was checked");
            let mut inks = 0;
            for (i, e) in all.iter().enumerate() {
                let mut line: Vec<usize> = std::iter::successors(Some(i), |at| all[*at].parent).collect();
                let Some(bar) = line.iter().position(|at| all[*at].key.as_deref() == Some(slim.key())) else { continue };
                line.truncate(bar);
                if e.key.as_deref().is_some_and(|key| key.starts_with("glass-")) {
                    continue;
                }
                assert_eq!(e.opacity, 1.0, "{slim:?}, {state}: {} is drawn weaker than it was checked", e.path);
                let on = as_seen(line.iter().rev().filter_map(|at| all[*at].effective_fill));
                for ink in e.text_color.into_iter().filter(|ink| ink.a > 0.0) {
                    assert!(listed.contains(&(design::packed(ink), on.clone())), "{slim:?}, dark {dark}, {state}: {} draws {} on {on:08x?}", e.path, ink.hex());
                    inks += 1;
                }
                assert!(on.is_empty() || listed.iter().any(|(_, fills)| *fills == on), "{slim:?}, dark {dark}, {state}: {} on {on:08x?}", e.path);
            }
            assert!(inks >= 2, "{slim:?}: {inks}");
        };
        check(&rt, "at rest");
        let buttons: Vec<_> = rt.elements().into_iter().filter(|e| e.focusable && e.path.contains(slim.key())).collect();
        assert_eq!(buttons.len(), if slim == Slim::Popup { 3 } else { 2 });
        for e in buttons {
            let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            rt.pointer_move(x, y);
            settle(&mut rt);
            check(&rt, "under the pointer");
            rt.pointer_down(x, y);
            settle(&mut rt);
            check(&rt, "pressed");
            rt.pointer_move(1270.0, 790.0);
            rt.pointer_up(1270.0, 790.0);
        }
    }
}

#[test]
fn the_slim_notices_are_opaque_while_they_move_and_each_has_its_own_blur() {
    let mut rt = notices_over(false, false, |s| {
        show_slim(s, Slim::Hangs);
        let key = s.model.active.unwrap();
        s.safety_event(key, engine::Event::PopupBlocked(url::Url::parse("https://b.test/").ok()));
        s.safety_event(key, engine::Event::ExternalScheme { url: "mailto:a@b.test".parse().unwrap(), origin: None });
        Slim::ALL.iter().for_each(|slim| drop(s.slim(*slim).view.replace(Some(rune::NativeView::new()))));
    });
    let place = |rt: &Runtime<State>, slim: Slim| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(slim.key())).unwrap().rect;
    let blurred = |rt: &Runtime<State>| rt.native_views().iter().map(|v| v.rect).collect::<Vec<_>>();
    let poll = |rt: &mut Runtime<State>, ms: u64| {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        rt.update(|s, tx| {
            s.poll_slim(tx);
        });
        settle(rt);
    };
    let stand = |rt: &mut Runtime<State>, rests: &[Slim], comes: &[Slim]| {
        let places = |rt: &Runtime<State>| rests.iter().chain(comes).map(|slim| place(rt, *slim)).collect::<Vec<_>>();
        let covered = |rt: &Runtime<State>| {
            assert!(blurred(rt).iter().all(|rect| places(rt).contains(rect)), "a blur stays where no notice is");
            assert!(rests.iter().all(|slim| slim_cover(rt, *slim).0 == 0.0), "what did not move keeps its glass");
            assert!(comes.iter().all(|slim| slim_cover(rt, *slim).0 == 1.0), "the blur starts late, under the cover");
        };
        covered(rt);
        for _ in 0..40 {
            if blurred(rt) == places(rt) {
                break;
            }
            poll(rt, 50);
            covered(rt);
        }
        assert_eq!(blurred(rt), places(rt), "each has a blur where it lies");
        poll(rt, 410);
        assert!(rests.iter().chain(comes).all(|slim| slim_cover(rt, *slim).0 == 0.0), "guarded {}", rt.state.guarded());
    };
    stand(&mut rt, &[], &Slim::ALL);

    rt.update(|s, _| {
        s.sidebar_width = 700.0;
        s.tests_settle();
    });
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
        assert!(Slim::ALL.iter().all(|slim| slim_cover(&rt, *slim).0 == 1.0), "covered in the frame that moves and resizes them");
    }
    poll(&mut rt, 0);
    poll(&mut rt, 40);
    stand(&mut rt, &[], &Slim::ALL);

    let below = place(&rt, Slim::External);
    rt.update(|s, _| {
        s.dismiss_notice();
        s.tests_settle();
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("notice") || e.opacity == 0.0), "no glass is left without its blur");
    assert!(place(&rt, Slim::External) != below && slim_cover(&rt, Slim::External).0 == 1.0, "the next one moved up");
    settle(&mut rt);
    poll(&mut rt, 0);
    poll(&mut rt, 40);
    stand(&mut rt, &[Slim::Hangs], &[Slim::External]);
    assert!(rt.state.slim(Slim::Popup).view.borrow().is_none(), "the view of the one that left goes");
}

#[test]
fn a_slim_notice_closed_with_its_cross_leaves_no_glass_without_its_blur() {
    for (slim, cross) in [(Slim::Popup, "notice-dismiss"), (Slim::Hangs, "hang-wait"), (Slim::External, "external-cancel")] {
        let mut rt = notices_over(false, true, |s| show_slim(s, slim));
        let_the_notices_stand(&mut rt);
        assert_eq!(slim_cover(&rt, slim), (0.0, true), "{slim:?}");
        rt.click(cross);
        rt.frame(1.0 / 60.0);
        let left = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(slim.key())).map(|e| e.opacity);
        assert!(!rt.state.slim_shows(slim) && left.unwrap_or(0.0) == 0.0, "{slim:?}: {left:?}");
    }
}

#[test]
fn a_link_preview_grows_out_of_its_link_goes_back_and_becomes_the_tab() {
    use crate::peek::Pose;
    let place = |rt: &Runtime<State>| rt.presented("peek").map(|(rect, _)| rect);
    let wait = || std::thread::sleep(std::time::Duration::from_millis(290));
    let mut rt = window(|s| s.demo_tabs());
    let page = rt.state.bar.page;
    let link = (page[0] + 200.0, page[1] + 500.0);
    let open = |rt: &mut Runtime<State>| {
        rt.update(|s, _| {
            s.open_peek(s.model.active, "https://b.test/", None);
            s.tools.peek_from = Some(link);
        });
        rt.frame(1.0 / 60.0);
        let [x, y, w, h] = place(rt).unwrap();
        assert!((x + w / 2.0 - link.0).abs() < 1.5 && (y + h / 2.0 - link.1).abs() < 1.5 && w < 200.0, "it starts at its link");
        assert!(rt.find("peek-cover").is_some(), "with nothing of the page behind in it");
        settle(rt);
        wait();
        rt.update(|s, tx| assert!(s.poll_peek_pose(tx) && s.tools.peek_pose == Pose::Open));
        settle(rt);
        assert!(rt.find("peek-cover").is_none());
        place(rt).unwrap()
    };
    let stood = open(&mut rt);
    assert!(stood[2] > 600.0 && stood[0] > page[0] && stood[0] + stood[2] < page[0] + page[2]);
    rt.update(|s, _| assert!(s.dismiss_peek()));
    rt.frame(1.0 / 60.0);
    assert!(near(place(&rt).unwrap(), stood) && rt.find("peek-tab").is_none(), "it leaves from where it stood");
    settle(&mut rt);
    assert!(place(&rt).unwrap()[2] < 200.0);
    wait();
    rt.update(|s, tx| assert!(s.poll_peek_pose(tx)));
    settle(&mut rt);
    assert!(place(&rt).is_none() && rt.find("peek-dim").is_none(), "nothing is left over the page");
    open(&mut rt);
    let key = rt.state.tools.peek.as_ref().unwrap().key;
    rt.update(|s, tx| s.grow_peek(tx));
    settle(&mut rt);
    assert!(near(place(&rt).unwrap(), page) && rt.state.model.active != Some(key), "it covers the page before it is the tab");
    wait();
    rt.update(|s, tx| assert!(s.poll_peek_pose(tx)));
    settle(&mut rt);
    assert!(rt.state.model.active == Some(key) && place(&rt).is_none());
}

#[test]
fn a_sign_in_that_opens_no_page_says_why_and_can_be_left() {
    let mut rt = window(|s| {
        s.demo_sign_in();
        let key = s.tools.peek.as_ref().unwrap().key;
        let blocked = engine::Event::Blocked {
            url: url::Url::parse("http://192.168.1.1/").unwrap(),
            message: "An address on your local network was blocked.".into(),
            category: None,
        };
        assert!(s.auth_event(key, blocked).is_none());
    });
    settle(&mut rt);
    let (card, words) = (rt.presented("peek").unwrap().0, rt.presented("sign-in-stopped").unwrap().0);
    assert!(card[2] <= 520.0 && words[1] > card[1], "{card:?} {words:?}");
    rt.focus_by_role("button", "Cancel");
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt);
    assert!(rt.state.tools.peek.is_none());
}

#[test]
fn a_waiting_sign_in_is_shown_again_or_cancelled_with_the_keyboard() {
    for (button, stays) in [("Show Sign-In", true), ("Cancel", false)] {
        let mut rt = window(|s| {
            s.demo_sign_in();
            let key = s.model.ephemeral_keys()[0];
            s.select_key(key);
        });
        for _ in 0..80 {
            if rt.find_by_role("button", button).is_ok_and(|b| b.focused) {
                break;
            }
            rt.key(KeyEvent::from(Key::Tab));
            settle(&mut rt);
        }
        assert!(rt.find_by_role("button", button).is_ok_and(|b| b.focused), "{button} is not reached with Tab");
        rt.key(KeyEvent::from(Key::Enter));
        settle(&mut rt);
        assert_eq!((rt.state.tools.peek.is_some(), rt.state.shown_peek().is_some()), (stays, stays), "{button}");
    }
}

#[test]
fn the_site_card_leaves_the_window_buttons_free() {
    const BUTTONS: f32 = 3.0 * rune::Titlebar::CAPTION_BUTTON_WIDTH;
    for (size, below) in [((1280.0, 800.0), false), ((720.0, 480.0), true)] {
        let mut s = crate::state::tests::fresh();
        s.demo_tabs();
        s.safety.site_card = true;
        let mut rt = Runtime::new(s, |s: &State, cx: &mut rune::Cx<State>| crate::views::window(s, cx, (0.0, BUTTONS)), size, Env::new(true, 1.0));
        settle(&mut rt);
        let [x, y, w, h] = rt.presented("site-card").unwrap().0;
        assert_eq!(y >= crate::design::size::HEADER, below, "{size:?}: {y}");
        assert!((below || x + w <= size.0 - BUTTONS) && y + h <= size.1, "{size:?}: {:?}", [x, y, w, h]);
    }
}

#[test]
fn an_extensions_question_about_servers_starts_below_the_window_buttons() {
    const BUTTONS: f32 = 3.0 * rune::Titlebar::CAPTION_BUTTON_WIDTH;
    for (size, below) in [((1280.0, 800.0), false), ((720.0, 480.0), true)] {
        let mut s = crate::state::tests::fresh();
        s.demo_tabs();
        s.demo_extension();
        s.demo_ask();
        s.window_for_tests([size.0.into(), size.1.into()]);
        let mut rt = Runtime::new(s, |s: &State, cx: &mut rune::Cx<State>| crate::views::window(s, cx, (0.0, BUTTONS)), size, Env::new(true, 1.0));
        settle(&mut rt);
        let y = rt.presented("extension-servers").unwrap().0[1];
        assert_eq!(y >= crate::design::size::HEADER, below, "{size:?}: {y}");
    }
}

#[test]
fn a_question_starts_below_the_window_buttons_before_the_window_was_ever_moved() {
    const BUTTONS: f32 = 3.0 * rune::Titlebar::CAPTION_BUTTON_WIDTH;
    for (wide, below) in [(1010.0, true), (1600.0, false)] {
        let mut s = crate::state::tests::fresh();
        s.demo_tabs();
        s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true);
        s.demo_event(engine::Event::ExternalScheme { url: "mailto:a@b.test".parse().unwrap(), origin: None });
        assert_eq!(s.size(), None);
        let mut rt = Runtime::new(s, |s: &State, cx: &mut rune::Cx<State>| crate::views::window(s, cx, (0.0, BUTTONS)), (wide, 700.0), Env::new(true, 1.0));
        settle(&mut rt);
        assert_eq!(rt.presented("page-asks").unwrap().0[1] >= crate::design::size::HEADER, below, "{wide}");
    }
}

#[test]
fn nothing_to_press_lies_under_the_window_buttons() {
    const BUTTONS: f32 = 3.0 * rune::Titlebar::CAPTION_BUTTON_WIDTH;
    let clear = |rt: &Runtime<State>, key: &str| {
        let [x, y, w, _] = rt.presented(key).unwrap_or_else(|| panic!("{key} is not on screen")).0;
        x + w <= 1280.0 - BUTTONS || y >= crate::design::size::HEADER
    };
    for in_sidebar in [false, true] {
        let mut s = crate::state::tests::fresh();
        s.demo_sidebar();
        s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, in_sidebar);
        let mut rt = Runtime::new(s, |s: &State, cx: &mut rune::Cx<State>| crate::views::window(s, cx, (0.0, BUTTONS)), (1280.0, 800.0), Env::new(true, 1.0));
        settle(&mut rt);
        assert!(clear(&rt, "field"), "{in_sidebar}");
        let top = rt.presented("page-area").unwrap().0[1];
        assert_eq!(top, if in_sidebar { 0.0 } else { crate::design::size::HEADER });
        rt.state.find = Some(rune::TextEdit::new("words"));
        settle(&mut rt);
        assert!(clear(&rt, "find-bar"), "{in_sidebar}");
        rt.state.find = None;
        rt.state.show_shelf(crate::library::Shelf::History);
        settle(&mut rt);
        assert!(clear(&rt, "shelf-close"), "{in_sidebar}");
        rt.state.close_shelf();
        rt.state.show_assistant(true);
        settle(&mut rt);
        assert!(clear(&rt, "assistant-close"), "{in_sidebar}");
        rt.state.show_assistant(false);
        rt.state.layout = Layout::TopTabs;
        settle(&mut rt);
        assert!(clear(&rt, "top-new"), "{in_sidebar}");
    }
}

#[test]
fn an_address_shows_its_start_while_it_fits() {
    type Setup = fn(&mut State);
    let places: [(&str, Setup); 3] = [
        ("sidebar", |s| s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true)),
        ("page", |s| s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, false)),
        ("top", |s| s.layout = Layout::TopTabs),
    ];
    for (place, setup) in places {
        let mut rt = window(setup);
        rt.state.edit_address();
        settle(&mut rt);
        for letter in "abcdefghij".chars() {
            rt.key(KeyEvent::from(Key::Text(letter.to_string())));
            settle(&mut rt);
        }
        assert_eq!(rt.state.address.as_ref().map(|e| e.text.as_str()), Some("abcdefghij"), "{place}");
        let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("address-field")).unwrap();
        assert_eq!(field.single_line_scroll, 0.0, "{place}: {:?}", field.rect);
        assert!(field.rect[2] > 100.0, "{place}: {:?}", field.rect);
    }
}

#[test]
fn settings_name_controls_and_read_values_as_they_are() {
    let mut s = crate::state::tests::fresh();
    let mut seen = 0;
    for section in crate::state::Section::ALL {
        s.section = section;
        let mut rt = Runtime::new(s, crate::settings::view, (900.0, 4000.0), Env::new(true, 1.0));
        settle(&mut rt);
        for e in rt.elements().into_iter().filter(|e| e.role == "text") {
            let (Some(text), Some(name)) = (&e.text, &e.accessible_name) else { continue };
            assert_eq!(name, text, "{section:?}");
            seen += 1;
        }
        s = rt.state;
    }
    assert!(seen > 100);
}

#[test]
fn a_page_lies_beside_the_docked_sidebar_and_stays_where_it_is_under_one_that_slides_in() {
    use crate::design::size;
    for page in [crate::web::tests_page, crate::web::tests_chromium_page] {
        let mut rt = window(|_| ());
        let key = rt.state.model.active.unwrap();
        rt.state.pages.insert(key, page());
        rt.state.live.entry(key).or_default().committed = true;
        let content = |rt: &mut Runtime<State>| {
            settle(rt);
            let ((x, _), (w, _)) = (centre(rt, &format!("page-{}", crate::views::key_id(key))), rt.state.pages[&key].size.get());
            (x - w / 2.0, w)
        };
        let beside = rt.state.sidebar_width + size::INSET;
        assert_eq!(content(&mut rt), (beside, 1280.0 - beside));
        rt.state.sidebar = false;
        assert_eq!(content(&mut rt), (0.0, 1280.0));
        rt.state.bar.peek.opened();
        assert_eq!(content(&mut rt), (0.0, 1280.0), "the page does not move");
        assert!(rt.find("peek").is_some());
        rt.state.bar.peek.closed();
        rt.state.sidebar = true;
        settle(&mut rt);
        std::thread::sleep(crate::views::DOCKS);
        rt.update(|s, tx| _ = crate::views::poll_docking(s, tx));
        assert_eq!(content(&mut rt), (beside, 1280.0 - beside));
    }
}

/// Where the command bar is drawn, after `frames` more.
fn bar_after(rt: &mut Runtime<State>, frames: usize) -> Option<[f32; 4]> {
    (0..frames).for_each(|_| _ = rt.frame(1.0 / 60.0));
    rt.presented("command-bar").filter(|(_, opacity)| *opacity > 0.0).map(|(rect, _)| rect)
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.5)
}

#[test]
fn the_command_bar_grows_out_of_the_address_and_goes_back_into_it() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| s.layout = layout);
        let field = rt.presented("field").unwrap().0;
        rt.update(|s, _| s.open_command());
        assert!(near(bar_after(&mut rt, 1).unwrap(), field), "{layout:?}: it starts as the address field");
        let part = bar_after(&mut rt, 3).unwrap();
        settle(&mut rt);
        let open = bar_after(&mut rt, 1).unwrap();
        assert!(!near(part, field) && !near(part, open), "{layout:?}: it is on its way");
        assert_eq!(open[2], 640.0);
        rt.update(|s, _| s.command = None);
        assert!(near(bar_after(&mut rt, 1).unwrap(), open), "{layout:?}: it goes from the size it had");
        let part = bar_after(&mut rt, 4).unwrap();
        assert!(!near(part, field) && !near(part, open), "{layout:?}: on its way back");
        assert!(rt.find("command-field").is_none(), "its words are gone at once");
        settle(&mut rt);
        assert!(near(bar_after(&mut rt, 1).unwrap(), field));
        std::thread::sleep(std::time::Duration::from_millis(160));
        rt.update(|s, tx| assert!(s.poll_command(tx)));
        assert!(bar_after(&mut rt, 1).is_none(), "nothing is left over the field");
    }
}

#[test]
fn a_two_finger_swipe_over_the_sidebar_pulls_the_next_space_and_its_colours() {
    let mut rt = window(|s| {
        s.new_space();
        s.switch_space(0);
    });
    let ([x, y, w, h], _) = rt.presented("sidebar").unwrap();
    let at = (x + w / 2.0, y + h * 0.7);
    rt.pointer_move(at.0, at.1);
    let way = if crate::native::natural_scrolling() { -1.0 } else { 1.0 } / crate::swipe::WAY;
    let mut wheel = |phase, dx: f32| {
        rt.wheel_event(rune::WheelEvent::new(dx * way, 0.0).at(at.0, at.1).phase(phase).precise(true));
        rt.frame(1.0 / 60.0);
        (rt.state.pulled_space(), rt.state.model.space_ix)
    };
    wheel(rune::GesturePhase::Began, 0.0);
    let share = |(pulled, _): (Option<(usize, f32)>, usize)| pulled.map_or(0.0, |(_, share)| share);
    let steps = [(); 4].map(|()| share(wheel(rune::GesturePhase::Moved, 20.0)));
    assert!(steps[3] > steps[1] && steps[1] > 0.0, "it follows the fingers: {steps:?}");
    let back = share(wheel(rune::GesturePhase::Moved, -40.0));
    assert!(back > 0.0 && back < steps[3], "and back: {back}");
    assert_eq!(wheel(rune::GesturePhase::Ended, 0.0).1, 0);
}

#[test]
fn the_spaces_are_marks_beside_the_shown_ones_name_and_never_run_into_the_buttons() {
    let (narrow, wide) = crate::state::SIDEBAR_WIDTH;
    let long = "Renovation of the summer house";
    for (spaces, width, name, named) in [
        (1, narrow, "Home", true),
        (1, narrow, long, false),
        (1, 240.0, long, true),
        (3, narrow, "Home", false),
        (3, 240.0, "Home", true),
        (3, 240.0, long, true),
        (8, narrow, "Home", false),
        (8, 240.0, "Home", false),
        (8, wide, long, true),
        (40, narrow, "Home", false),
        (40, wide, "Home", false),
    ] {
        let mut rt = window(|s| {
            s.prefs.reduce_motion = true;
            s.sidebar_width = width;
            while s.spaces.len() < spaces {
                s.new_space();
            }
            s.switch_space(spaces / 2);
            s.core.disk.rename_space(s.model.current_space().unwrap().space.id, name).unwrap();
            s.model.reload_spaces(&s.core);
            s.sync();
        });
        let shown = rt.state.space();
        let place = |rt: &Runtime<State>, key: &str| rt.presented(key).map(|(place, _)| place);
        let marks: Vec<_> = (0..rt.state.spaces.len()).filter_map(|i| Some((i, place(&rt, &format!("space-dot-{i}"))?))).collect();
        let (left, right) = (place(&rt, "downloads-button").unwrap(), place(&rt, "profile-button").unwrap());
        let ends = place(&rt, "shown-space").unwrap();
        assert!(marks[0].1[0] >= left[0] + left[2] && ends[0] + ends[2] <= right[0], "{spaces} in {width}: {marks:?}, {ends:?}");
        assert!(marks.iter().any(|(i, _)| *i == shown), "{spaces} in {width}");
        assert!(marks.iter().all(|(i, [_, _, w, h])| *h == 22.0 && *w == if *i == shown { 22.0 } else { 12.0 }), "{marks:?}");
        assert_eq!(ends[2] > 22.5, named, "{name} of {spaces} in {width}: {ends:?}");
        rt.update(|s, _| s.switch_space(spaces - 1));
        settle(&mut rt);
        assert!(rt.find(&format!("space-dot-{}", spaces - 1)).is_some(), "the last of {spaces} in {width}");
        rt.click("shown-space");
        settle(&mut rt);
        assert!(rt.state.menu.is_some(), "the button opens the menu of all spaces");
        let (menu, sidebar) = (place(&rt, "menu-shown-space").unwrap(), place(&rt, "sidebar-rail").unwrap());
        assert!(menu[0] > sidebar[0] && menu[0] + menu[2] < (sidebar[0] + sidebar[2]).max(menu[0] + 200.1), "{menu:?} is in line with {sidebar:?}");
    }
}

#[test]
fn the_pill_goes_over_to_the_next_mark_with_the_swipe() {
    let mut rt = window(|s| {
        s.new_space();
        s.switch_space(0);
        s.drop_pull();
    });
    let ([x, y, w, h], _) = rt.presented("sidebar").unwrap();
    let at = (x + w / 2.0, y + h * 0.7);
    rt.pointer_move(at.0, at.1);
    let way = if crate::native::natural_scrolling() { -1.0 } else { 1.0 } / crate::swipe::WAY;
    let mut wheel = |phase, dx: f32| {
        rt.wheel_event(rune::WheelEvent::new(dx * way, 0.0).at(at.0, at.1).phase(phase).precise(true));
        rt.frame(1.0 / 60.0);
        [0, 1].map(|i| rt.presented(&format!("space-dot-{i}")).unwrap().0[2])
    };
    assert_eq!(wheel(rune::GesturePhase::Began, 0.0), [22.0, 12.0]);
    for _ in 0..3 {
        wheel(rune::GesturePhase::Moved, 20.0);
    }
    let [from, to] = wheel(rune::GesturePhase::Moved, 20.0);
    assert!(from < 22.0 && to > 12.0 && (from + to - 34.0).abs() < 0.1, "{from}, {to}");
}

#[test]
fn a_tab_closed_from_the_keyboard_leaves_smoothly_and_at_once_with_reduce_motion() {
    for still in [false, true] {
        for layout in [Layout::Sidebar, Layout::TopTabs] {
            let mut rt = window(|s| {
                s.layout = layout;
                s.prefs.reduce_motion = still;
            });
            let loose: Vec<TabKey> =
                rt.state.model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral && t.group_id.is_none()).map(|t| rt.state.model.key(t)).collect();
            let [closed, next] = loose[..2] else { panic!("two tabs") };
            let name = if layout == Layout::Sidebar { row(next) } else { top(next) };
            rt.update(|s, _| s.select_key(closed));
            settle(&mut rt);
            let was = rt.presented(&name).unwrap().0;
            rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::CloseTab, tx));
            rt.frame(1.0 / 60.0);
            let first = rt.presented(&name).unwrap().0;
            settle(&mut rt);
            let end = rt.presented(&name).unwrap().0;
            assert!(!near(was, end));
            assert_eq!(near(first, end), still, "{layout:?}");
        }
    }
}

#[test]
fn the_command_bar_turns_round_where_it_is() {
    let mut rt = window(|_| {});
    let field = rt.presented("field").unwrap().0;
    rt.update(|s, _| s.open_command());
    let out = bar_after(&mut rt, 4).unwrap();
    rt.update(|s, _| s.command = None);
    let first = bar_after(&mut rt, 1).unwrap();
    let back = bar_after(&mut rt, 5).unwrap();
    assert!((first[2] - out[2]).abs() < (640.0 - field[2]).abs() / 2.0, "no jump: {out:?} then {first:?}");
    assert!((back[2] - field[2]).abs() < (first[2] - field[2]).abs());
    rt.update(|s, _| s.open_command());
    settle(&mut rt);
    assert_eq!(bar_after(&mut rt, 1).unwrap()[2], 640.0);
    std::thread::sleep(std::time::Duration::from_millis(260));
    rt.update(|s, tx| assert!(s.poll_command(tx) && !s.poll_command(tx), "it gets its glass once"));
    assert!(rt.state.command.is_some() && bar_after(&mut rt, 1).unwrap()[2] == 640.0);
}

#[test]
fn the_command_bar_takes_typing_from_its_first_frame() {
    let mut rt = window(|_| {});
    rt.update(|s, _| s.open_command());
    rt.frame(1.0 / 60.0);
    for letter in ["r", "u", "s", "t"] {
        rt.key(KeyEvent::from(Key::Text(letter.into())));
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(&*rt.state.command.as_ref().unwrap().text, "rust");
}

#[test]
fn the_command_bar_stands_at_once_with_reduce_motion() {
    let mut rt = window(|s| s.prefs.reduce_motion = true);
    rt.update(|s, _| s.open_command());
    let first = bar_after(&mut rt, 1).unwrap();
    settle(&mut rt);
    assert!(near(first, bar_after(&mut rt, 1).unwrap()) && first[2] == 640.0);
    rt.update(|s, _| s.command = None);
    assert!(bar_after(&mut rt, 2).is_none());
}

#[test]
fn a_question_under_the_command_bar_waits_anew_until_the_bar_is_gone() {
    let mut rt = window(|_| {});
    rt.state.tests_settle();
    assert!(!rt.state.guarded());
    rt.update(|s, _| s.open_command());
    settle(&mut rt);
    assert!(rt.state.guarded());
    rt.state.tests_settle();
    rt.update(|s, _| s.command = None);
    settle(&mut rt);
    assert!(rt.state.command_over(), "it is on its way back");
    std::thread::sleep(std::time::Duration::from_millis(160));
    rt.update(|s, tx| _ = s.poll_command(tx));
    assert!(rt.state.guarded());
}

#[test]
fn the_download_ring_fills_ends_in_a_check_mark_and_starts_anew_at_once() {
    use browser_core::library::{Ring, SAVED_FOR};
    use engine::Event as E;
    for reduce_motion in [false, true] {
        let mut rt = window(|s| {
            s.prefs.reduce_motion = reduce_motion;
            s.library.transfers.clear();
        });
        let profile = rt.state.model.profile().unwrap();
        let path = std::path::PathBuf::from("/tmp/map.pdf");
        let progress = |id, done, total| E::DownloadProgress { id, retry: None, path: path.clone(), done, total, paused: false };
        let finished = |id| E::DownloadFinished { id, url: None, path: path.clone(), started: std::time::SystemTime::now(), quarantined: true };
        let marks = |rt: &Runtime<State>| ["idle", "arrow", "ring", "check"].map(|part| rt.find(&format!("downloads-{part}")).is_some());
        assert_eq!(marks(&rt), [true, false, false, false]);
        rt.update(|s, _| s.download_event(profile, false, progress(1, 0, None)));
        settle(&mut rt);
        assert_eq!((rt.state.download_ring(), marks(&rt)), (Some(Ring::Unknown), [false, true, true, false]));
        rt.update(|s, _| {
            s.download_event(profile, false, progress(1, 30, Some(100)));
            s.download_event(profile, false, progress(2, 50, Some(100)));
        });
        settle(&mut rt);
        assert_eq!(rt.state.download_ring(), Some(Ring::Share(0.4)));
        let polled = |rt: &mut Runtime<State>| rt.state.poll_ring(&mut rune::Tx::default());
        assert_eq!([polled(&mut rt), polled(&mut rt)], [true, false], "each step of the ring is drawn once");
        rt.update(|s, _| s.download_event(profile, false, finished(1)));
        settle(&mut rt);
        assert_eq!((rt.state.download_ring(), marks(&rt)), (Some(Ring::Share(0.5)), [false, true, true, false]), "one still runs");
        rt.update(|s, _| s.download_event(profile, false, finished(2)));
        rt.frame(1.0 / 60.0);
        assert!(marks(&rt)[3]);
        rt.update(|s, _| s.download_event(profile, false, progress(3, 1, Some(4))));
        settle(&mut rt);
        assert_eq!((rt.state.download_ring(), marks(&rt)), (Some(Ring::Share(0.25)), [false, true, true, false]), "a new one takes over");
        rt.update(|s, _| s.download_event(profile, false, E::DownloadCancelled(3)));
        assert_eq!(rt.state.download_ring(), None, "the earlier check mark does not come back");
        rt.update(|s, _| s.download_event(profile, false, finished(3)));
        assert_eq!(rt.state.download_ring(), Some(Ring::Saved));
        assert!(polled(&mut rt));
        std::thread::sleep(SAVED_FOR);
        rt.update(|s, tx| assert!(s.poll_ring(tx) && !s.poll_ring(tx)));
        settle(&mut rt);
        assert_eq!(marks(&rt), [true, false, false, false]);
        rt.update(|s, _| {
            s.download_event(profile, false, progress(4, 1, Some(4)));
            s.download_event(profile, false, E::DownloadCancelled(4));
            s.download_event(profile, false, progress(5, 1, Some(4)));
            s.download_event(profile, false, E::DownloadFailed { id: Some(5), message: "no space".into() });
        });
        settle(&mut rt);
        assert_eq!(marks(&rt), [true, false, false, false], "only a saved file gets a check mark");
    }
}

fn stands(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not on screen")).0
}

#[test]
fn the_downloads_open_in_the_sidebar_over_their_button_and_close_the_same_ways() {
    for still in [false, true] {
        let mut rt = window(|s| {
            s.demo_library();
            s.prefs.reduce_motion = still;
        });
        let (sheet, button) = (stands(&rt, "sidebar-rail"), stands(&rt, "downloads-button"));
        rt.click("downloads-button");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let lists = stands(&rt, crate::sidebar::LISTS)[3];
        assert_eq!((stands(&rt, "sidebar-rail"), stands(&rt, "downloads-button")), (sheet, button), "the glass and the button keep their place");
        settle(&mut rt);
        assert_eq!((stands(&rt, crate::sidebar::LISTS)[3] - lists).abs() < 0.5, still, "it grows unless nothing may move");
        assert!(rt.state.menu.is_none());
        let panel = stands(&rt, "sidebar-downloads");
        assert!(panel[0] >= sheet[0] && panel[0] + panel[2] <= sheet[0] + sheet[2] && panel[1] + panel[3] <= button[1], "{panel:?} over {button:?}");
        let failed = rt.state.saved_downloads().iter().find(|d| d.state == "failed").unwrap().id;
        for part in ["cancel-1", "downloads-all", "downloads-folder", &format!("retry-{failed}"), &format!("forget-{failed}")] {
            assert!(rt.find(part).is_some(), "{part}");
        }
        for part in ["pause-1", "pause-2"] {
            assert_eq!(rt.find(part).is_some(), crate::native::PAUSES, "{part}");
        }
        rt.click(&format!("forget-{failed}"));
        settle(&mut rt);
        assert!(rt.find(&format!("download-{failed}-row")).is_none());
        rt.click("downloads-button");
        settle(&mut rt);
        assert!(rt.find("sidebar-downloads").is_none());
        assert_eq!(stands(&rt, "sidebar-rail"), sheet);
        rt.click("downloads-button");
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("downloads-folder", true));
        settle(&mut rt);
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert!(rt.find("sidebar-downloads").is_none(), "Esc from inside");
        rt.click("downloads-button");
        settle(&mut rt);
        rt.click("downloads-all");
        settle(&mut rt);
        assert_eq!(rt.state.library.shelf, Some(crate::library::Shelf::Downloads));
    }
}

#[test]
fn the_downloads_leave_the_open_tab_in_sight_and_half_of_the_sidebar_free() {
    for size in [(720.0, 480.0), (1280.0, 800.0)] {
        for still in [false, true] {
            let mut rt = window_of(size, |s| {
                s.window_for_tests([size.0.into(), size.1.into()]);
                s.prefs.reduce_motion = still;
                s.demo_library();
                let (private, profile) = s.model.profile().unwrap();
                for i in 0..12 {
                    s.core.store(private).add_download(profile, "https://files.example/x", &format!("/tmp/file-{i}.txt"), "failed", i).unwrap();
                }
                s.select_key(*s.model.ephemeral_keys().last().unwrap());
            });
            rt.update(crate::views::reveal_shown);
            settle(&mut rt);
            rt.click("downloads-button");
            rt.update(crate::views::reveal_shown);
            settle(&mut rt);
            let (sheet, panel, lists) = (stands(&rt, "sidebar-rail"), stands(&rt, "sidebar-downloads"), stands(&rt, crate::sidebar::LISTS));
            assert!(panel[3] <= sheet[3] / 2.0, "{panel:?} in {sheet:?}");
            let tab = stands(&rt, &row(rt.state.model.active.unwrap()));
            assert!(tab[1] >= lists[1] - 0.5 && tab[1] + tab[3] <= panel[1], "{size:?}: {tab:?} between {lists:?} and {panel:?}");
        }
    }
}

#[test]
fn the_downloads_stay_a_menu_with_the_tabs_on_top() {
    let mut rt = window(|s| {
        s.demo_library();
        s.set_layout(Layout::TopTabs);
    });
    rt.click("downloads-button");
    settle(&mut rt);
    assert!(rt.state.menu.is_some() && rt.find("sidebar-downloads").is_none());
    assert_eq!((rt.find("pause-1").is_some(), rt.find("cancel-1").is_some()), (crate::native::PAUSES, true));
}

#[test]
fn the_downloads_in_the_sidebar_are_those_of_the_shown_space_and_fit_the_narrowest_one() {
    let mut rt = window(|s| {
        s.demo_library();
        s.sidebar_width = crate::state::SIDEBAR_WIDTH.0;
    });
    let rows = |rt: &Runtime<State>| {
        let ids: Vec<_> = rt.state.saved_downloads().iter().map(|d| format!("download-{}-row", d.id)).collect();
        ids.into_iter().chain(["transfer-1-row".into(), "transfer-2-row".into()]).filter(|key| rt.find(key).is_some()).collect::<Vec<_>>()
    };
    rt.click("downloads-button");
    settle(&mut rt);
    assert_eq!(rows(&rt).len(), 5);
    let panel = stands(&rt, "sidebar-downloads");
    for key in rows(&rt).iter().map(String::as_str).chain(crate::native::PAUSES.then_some("pause-1")).chain(["cancel-1"]) {
        let at = stands(&rt, key);
        assert!(at[0] >= panel[0] && at[0] + at[2] <= panel[0] + panel[2] + 0.5, "{key}: {at:?} in {panel:?}");
    }
    rt.update(|s, _| s.private_space());
    settle(&mut rt);
    assert!(rt.state.model.private() && rt.find("sidebar-downloads").is_some() && rows(&rt).is_empty());
}

#[test]
fn today_is_one_row_that_opens_the_rest_of_the_day_with_its_next_event() {
    crate::sidebar::contents::at_nine();
    let mut rt = window(|s| s.demo_calendar(&[("Weekly call", 12, 45, "https://meet.example/weekly"), ("Review", 90, 30, "")]));
    let sheet = stands(&rt, "sidebar-rail");
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("calendar-today")).unwrap();
    assert_eq!(row.accessible_name.as_deref(), Some("Today, Weekly call in 12 min"));
    assert!(rt.find("calendar-panel").is_none() && rt.find("event-0").is_none());
    rt.click("calendar-today");
    settle(&mut rt);
    let (line, first, second) = (stands(&rt, "calendar-line"), stands(&rt, "event-0"), stands(&rt, "event-1"));
    let now = stands(&rt, "calendar-now");
    assert!(line[0] <= now[0] && now[0] < first[0] && first[0] + first[2] <= second[0] + 0.5, "{now:?} {first:?} {second:?}");
    assert!(second[0] + second[2] <= line[0] + line[2] + 0.5);
    assert_eq!(stands(&rt, "sidebar-rail"), sheet);
    assert!(rt.find("calendar-join").is_some(), "the next event stands below");
    rt.click("event-1");
    settle(&mut rt);
    assert!(rt.find("calendar-join").is_none(), "the picked one has no link");
    rt.click("event-0");
    settle(&mut rt);
    rt.click("calendar-join");
    settle(&mut rt);
    assert_eq!(rt.state.model.active.and_then(|key| rt.state.model.tab(key)).unwrap().url, "https://meet.example/weekly");
    rt.update(|_, tx| tx.focus("calendar-today", true));
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt);
    assert!(rt.find("calendar-panel").is_none(), "Return on the row folds it");
}

#[test]
fn today_says_when_nothing_is_left_and_forgets_its_events_in_a_private_space() {
    let mut rt = window(|s| s.demo_calendar(&[("Breakfast", -90, 30, "")]));
    rt.click("calendar-today");
    settle(&mut rt);
    assert!(rt.find("calendar-panel").is_some() && rt.find("calendar-line").is_none() && rt.find("calendar-join").is_none());
    rt.update(|s, _| s.demo_calendar(&[("Weekly call", 12, 45, "")]));
    settle(&mut rt);
    rt.click("event-0");
    assert!(rt.state.bar.contents.event.is_some());
    rt.update(|s, _| {
        s.private_space();
        s.poll_contents();
    });
    settle(&mut rt);
    assert!(rt.find("calendar-today").is_none() && rt.find("calendar-panel").is_none());
    assert!(rt.state.bar.contents.event.is_none());
}

/// Lifts the row of `key` and takes it to a spot at the sidebar's foot.
fn carry(rt: &mut Runtime<State>, key: TabKey, spot: &str) -> (f32, f32) {
    let from = centre(rt, &row(key));
    drag(rt, from, (from.0, from.1 - 20.0));
    let to = centre(rt, spot);
    rt.pointer_move(to.0, to.1);
    settle(rt);
    to
}

#[test]
fn a_tab_let_go_on_bookmark_is_kept_and_stays_open_until_undone() {
    let mut rt = window(|_| ());
    let key = rt.state.model.ephemeral_keys()[0];
    let (url, order) = (rt.state.model.tab(key).unwrap().url.clone(), rt.state.model.ephemeral_keys());
    let marked = |rt: &Runtime<State>| rt.state.bookmarks().iter().filter(|b| b.url.as_deref() == Some(&*url)).count();
    assert!(marked(&rt) == 0 && rt.find("drop-spots").is_none());
    let at = carry(&mut rt, key, "spot-0");
    assert!(rt.find("spot-1").is_none(), "there is no other space");
    let ([_, y, _, h], [_, top, ..]) = (stands(&rt, "lifted"), stands(&rt, "spot-0"));
    assert!(y + h <= top, "the tab in hand leaves the words of the spot in sight: {} over {top}", y + h);
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    assert!(marked(&rt) == 0 && rt.find("drop-spots").is_none(), "Esc lets go of it");
    for _ in 0..2 {
        let at = carry(&mut rt, key, "spot-0");
        rt.pointer_up(at.0, at.1);
        settle(&mut rt);
        assert_eq!((marked(&rt), rt.state.model.ephemeral_keys()), (1, order.clone()));
        assert!(rt.find("drop-spots").is_none());
        if rt.find("toast-action").is_some() {
            rt.click("toast-action");
            settle(&mut rt);
            assert_eq!(marked(&rt), 0);
        }
    }
}

#[test]
fn a_tab_let_go_on_the_last_space_moves_there_and_undo_brings_it_back() {
    let mut rt = window(|s| {
        s.new_space();
        s.switch_space(0);
    });
    let (key, order) = (rt.state.model.ephemeral_keys()[1], rt.state.model.ephemeral_keys());
    let at = carry(&mut rt, key, "spot-1");
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    assert!(rt.state.model.space_ix == 0 && !rt.state.model.ephemeral_keys().contains(&key));
    let name = rt.state.model.spaces[1].space.name.clone();
    assert_eq!(rt.state.toast.as_ref().unwrap().text, format!("Moved to {name}"));
    rt.click("toast-action");
    settle(&mut rt);
    assert_eq!(rt.state.model.ephemeral_keys(), order);
}

#[test]
fn a_private_space_offers_no_way_to_move_its_tabs_out() {
    let mut rt = window(|s| {
        s.new_space();
        s.switch_space(0);
        s.private_space();
        s.new_tab("https://example.com/");
    });
    let key = rt.state.model.active.unwrap();
    assert!(key.private);
    carry(&mut rt, key, "spot-0");
    assert!(rt.find("spot-1").is_none());
}

#[test]
fn reload_stays_whole_in_the_narrowest_sidebar_beside_the_windows_buttons_and_without_them() {
    fn beside<const LEAD: u16>(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
        crate::views::window(s, cx, (LEAD.into(), 0.0))
    }
    let least = crate::state::SIDEBAR_WIDTH.0;
    let leads: &[f32] = if crate::menus::app::needed() { &[0.0] } else { &[79.0, 0.0] };
    for (lead, width, start) in leads.iter().copied().flat_map(|lead| [least, 195.0, 240.0].map(|w| (lead, w))).flat_map(|(l, w)| [(l, w, false), (l, w, true)])
    {
        let mut s = crate::state::tests::fresh();
        s.demo_sidebar();
        s.sidebar_width = width;
        if start {
            s.model.active = None;
        }
        let view = if lead == 0.0 { beside::<0> } else { beside::<79> };
        let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
        settle(&mut rt);
        let [x, _, w, _] = stands(&rt, "sidebar");
        let last = if rt.find("stop").is_some() { "stop" } else { "reload" };
        let shown: Vec<_> = ["app-menu", "hide-sidebar", "back", "forward", last].into_iter().filter(|key| rt.find(key).is_some()).collect();
        let mut from = x.max(lead);
        for key in &shown {
            let at = stands(&rt, key);
            assert!(at[2] == 28.0 && at[0] >= from - 0.01 && at[0] + at[2] <= x + w, "{key} with {lead} before it in {width}: {at:?} after {from}");
            from = at[0] + at[2];
        }
        assert!(shown.contains(&"hide-sidebar") && shown.contains(&"back") && shown.contains(&last));
        assert_eq!(shown.contains(&"forward"), lead == 0.0 || width > least, "{lead} {width}");
    }
}

#[test]
fn the_page_that_leaves_goes_once_the_window_is_covered() {
    let mut rt = window(|_| ());
    let key = rt.state.model.active.unwrap();
    rt.state.pages.insert(key, crate::web::tests_page());
    rt.state.live.entry(key).or_default().committed = true;
    settle(&mut rt);
    let under = |rt: &Runtime<State>| [format!("page-bed-{}", key_id(key)), "page-ground".into()].map(|part| rt.find(&part).is_some());
    let hosted = !crate::native::DRAWN;
    let page = |rt: &Runtime<State>| rt.find(&format!("page-{}", key_id(key))).is_some();
    assert_eq!((under(&rt), page(&rt)), ([hosted, !hosted], true));
    rt.update(|s, _| s.model.active = None);
    rt.frame(1.0 / 60.0);
    assert_eq!(under(&rt), [hosted, true], "the cover comes first");
    rt.frame(1.0 / 60.0);
    std::thread::sleep(std::time::Duration::from_millis(120));
    settle(&mut rt);
    assert_eq!((under(&rt), page(&rt)), ([false, true], false));
}

#[test]
fn no_control_gets_the_keyboard_the_page_is_next_for() {
    for page_next in [true, false] {
        let mut rt = window(|_| ());
        assert!(rt.state.model.active.is_some());
        rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::Find, tx));
        settle(&mut rt);
        assert_eq!(focused(&mut rt).as_deref(), Some("find-field"));
        rt.update(|s, _| {
            s.close_overlays();
            s.leave_page_keys();
            if page_next {
                s.want_page_keys();
            }
        });
        settle(&mut rt);
        assert_eq!(focused(&mut rt).is_none(), page_next);
    }
}

#[test]
fn find_shows_its_bar_at_once_in_place_of_the_reader() {
    for command in [crate::keys::Command::Find, crate::keys::Command::FindNext] {
        for open in [false, true] {
            let mut rt = window(|s| s.demo_reader());
            rt.update(|s, _| s.find = open.then(|| rune::TextEdit::new("lake")));
            assert!(rt.state.reading());
            rt.update(|s, tx| crate::views::run_command(s, command, tx));
            settle(&mut rt);
            assert!(!rt.state.reading() && rt.find("find-field").is_some(), "{command:?}");
            assert_eq!(focused(&mut rt).as_deref(), Some("find-field"), "{command:?}");
            assert_eq!(rt.state.find.as_ref().unwrap().text, if open { "lake" } else { "" });
        }
    }
}

#[test]
fn find_opens_no_bar_nobody_sees_behind_a_library_page() {
    let mut rt = window(|s| s.library.shelf = Some(crate::library::Shelf::History));
    rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::Find, tx));
    assert!(rt.state.find.is_none() && rt.state.library.shelf.is_some());
}

#[test]
fn the_start_page_opens_with_its_search_field_in_place() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window(|s| s.layout = layout);
        rt.update(|s, _| s.model.active = None);
        rt.frame(1.0 / 60.0);
        let first = rt.find("start-panel").unwrap();
        settle(&mut rt);
        assert_eq!(Some(first), rt.find("start-panel"), "{layout:?}");
    }
}

#[test]
fn the_start_page_keeps_its_field_and_what_is_below_it_inside_a_narrow_window() {
    for (size, wide) in [((720.0, 480.0), None), ((1280.0, 800.0), Some(560.0))] {
        for backdrop in ["theme", "none"] {
            let mut rt = window_of(size, |s| {
                s.core.disk.set_setting(browser_core::theme_library::BACKDROP_SETTING, backdrop).unwrap();
                s.theme_changed();
                s.set_switch(crate::dev::DEVELOPER, true);
                s.model.active = None;
                s.focus_start();
            });
            for letter in ["", "s"] {
                if !letter.is_empty() {
                    rt.key(KeyEvent::from(Key::Text(letter.into())));
                }
                settle(&mut rt);
                let ([left, _, room, _], _) = rt.presented("start").unwrap();
                for part in ["start-panel", "local-servers"] {
                    let ([x, _, w, _], _) = rt.presented(part).unwrap();
                    assert!(x >= left + 8.0 && x + w <= left + room - 8.0, "{part} from {x} to {} in {left} to {}, {backdrop}", x + w, left + room);
                    assert!(wide.is_none_or(|wide| (w - wide).abs() < 0.5), "{part} is {w} wide");
                }
            }
        }
    }
}

#[test]
fn the_quick_links_end_inside_the_smallest_window() {
    for layout in [Layout::Sidebar, Layout::TopTabs] {
        let mut rt = window_of((720.0, 480.0), |s| {
            s.layout = layout;
            s.demo_quick_links();
            s.model.active = None;
        });
        settle(&mut rt);
        let ([_, y, _, h], _) = rt.presented("quick-link-0").unwrap();
        assert!(y + h <= 480.0 - crate::design::space::S6, "{layout:?}: {y} {h}");
    }
}

#[test]
fn a_page_makes_room_for_the_sidebar_once_it_has_slid_in() {
    use crate::design::size;
    let mut rt = window(|s| s.sidebar = false);
    let key = rt.state.model.active.unwrap();
    rt.state.pages.insert(key, crate::web::tests_page());
    rt.state.live.entry(key).or_default().committed = true;
    settle(&mut rt);
    let x = |rt: &Runtime<State>| rt.state.pages[&key].within.get().unwrap().0;
    assert_eq!(x(&rt), 0.0);
    rt.update(|s, _| s.sidebar = true);
    rt.frame(1.0 / 60.0);
    assert_eq!(x(&rt), 0.0, "the sidebar slides in over the page");
    std::thread::sleep(crate::views::DOCKS);
    rt.update(|s, tx| assert!(crate::views::poll_docking(s, tx)));
    settle(&mut rt);
    assert_eq!(x(&rt), rt.state.sidebar_width + size::INSET);
    rt.update(|s, _| s.sidebar = false);
    settle(&mut rt);
    assert_eq!(x(&rt), 0.0);
}

#[test]
fn a_page_made_anew_in_its_tab_is_told_where_it_lies() {
    let mut rt = window(|_| ());
    let key = rt.state.model.active.unwrap();
    rt.state.pages.insert(key, crate::web::tests_chromium_page());
    settle(&mut rt);
    let size = rt.state.pages[&key].size.get();
    assert!(size.0 > 0.0);
    rt.state.pages.insert(key, crate::web::tests_chromium_page());
    settle(&mut rt);
    assert_eq!(rt.state.pages[&key].size.get(), size);
}

#[test]
fn split_pages_begin_level_beside_the_sidebar() {
    let mut rt = window(|_| ());
    let shown = rt.state.model.active.unwrap();
    let other = rt.state.model.tabs.iter().map(|t| rt.state.model.key(t)).find(|k| *k != shown).unwrap();
    for key in [shown, other] {
        rt.state.pages.insert(key, crate::web::tests_page());
        rt.state.live.entry(key).or_default().committed = true;
    }
    assert!(rt.state.splits.join(shown, other));
    settle(&mut rt);
    assert_eq!([shown, other].iter().any(|k| crate::split::is_flush(&rt.state, *k)), !crate::native::DRAWN);
    let span = |key| {
        let [_, y, _, h] = rt.presented(&format!("page-{}", key_id(key))).unwrap().0;
        (y, y + h)
    };
    assert_eq!(span(shown), span(other));
}

#[test]
fn a_pane_not_in_use_says_why_its_page_was_stopped_and_a_click_brings_the_way_on() {
    use crate::state::safety::Stopped;
    use browser_core::cert_error::{CertError, CertPage};
    use browser_core::https_page::HttpsPage;
    let url = || url::Url::parse("https://bad.test/").unwrap();
    let cert = CertError { url: url(), problem: engine::cert::Problem::Untrusted, chain: Vec::new() };
    let malware = browser_core::site::warning_heading(shield::Category::Malware);
    let kinds = [
        (malware, "stopped-visit", Stopped::Listed { url: url(), category: shield::Category::Malware }),
        (HttpsPage::HEADING, "stopped-https", Stopped::Https(HttpsPage { url: url(), level: shield::ShieldLevel::Strict, failure: None })),
        (cert.heading(), "cert-details", Stopped::Cert(Box::new(CertPage::new(cert.clone())))),
    ];
    for (heading, way, stopped) in kinds {
        let mut rt = window(|_| ());
        let shown = rt.state.model.active.unwrap();
        let other = rt.state.model.ephemeral_keys().into_iter().find(|k| *k != shown).unwrap();
        for key in [shown, other] {
            rt.state.pages.insert(key, crate::web::tests_page());
            rt.state.live.entry(key).or_default().committed = true;
        }
        rt.state.live_mut(other).safety.stopped = Some(stopped.clone());
        assert!(rt.state.splits.join(shown, other));
        rt.state.tests_settle();
        settle(&mut rt);
        let all = rt.elements();
        let card = all.iter().position(|e| e.key.as_deref() == Some("stopped-beside")).expect(heading);
        assert_eq!((all[card].effective_fill, all[card].fill.a), (Some(rt.state.secure_ground()), 1.0));
        let inside = |i: usize| std::iter::successors(Some(i), |at| all[*at].parent).any(|at| at == card);
        let said: Vec<_> = (0..all.len()).filter(|i| inside(*i)).filter_map(|i| all[i].text.as_deref()).collect();
        assert!(said.contains(&heading) && said.iter().any(|t| t.contains("bad.test")), "{said:?}");
        assert!((0..all.len()).all(|i| !inside(i) || !all[i].focusable), "{heading}: nothing in it can be pressed");
        assert!(rt.find("stopped-page").is_none() && rt.find(way).is_none() && rt.find("pane-host").is_some());
        let at = centre(&rt, "stopped-beside");
        press(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.model.active, Some(other), "{heading}");
        assert!(rt.find("stopped-page").is_some() && rt.find(way).is_some() && rt.find("stopped-beside").is_none());
        assert!(rt.state.guarded(), "{heading}: the wait starts with the full page");
        rt.update(|s, _| s.visit_anyway());
        assert!(rt.state.live[&other].safety.stopped == Some(stopped));
    }
}

#[test]
fn a_file_field_opens_one_dialog_and_gets_only_what_the_user_picked() {
    use crate::web::FilesAsk;
    use std::path::PathBuf;
    type Given = std::rc::Rc<std::cell::RefCell<Vec<Vec<PathBuf>>>>;
    fn ask(rt: &mut Runtime<State>, multiple: bool, types: &[&str]) -> Given {
        let given = Given::default();
        let heard = given.clone();
        let types = types.iter().map(|t| (*t).to_owned()).collect();
        let ask = FilesAsk::new(multiple, types, move |files| heard.borrow_mut().push(files));
        rt.update(|s, tx| s.pick_files(ask, tx));
        given
    }
    let mut rt = window(|_| ());
    let one = ask(&mut rt, false, &["image/png"]);
    let second = ask(&mut rt, true, &[]);
    assert_eq!(*second.borrow(), [Vec::<PathBuf>::new()], "a second field gets nothing while the dialog is open");
    assert!(!rt.file_dialog_multiple() && one.borrow().is_empty());
    rt.resolve_file_dialog(Some("/tmp/a.png".into())).unwrap();
    settle(&mut rt);
    assert_eq!(*one.borrow(), [vec![PathBuf::from("/tmp/a.png")]]);

    let many = ask(&mut rt, true, &[]);
    assert!(rt.file_dialog_multiple());
    rt.resolve_file_dialog_files(Some(vec!["/tmp/a".into(), "/tmp/b".into()])).unwrap();
    settle(&mut rt);
    assert_eq!(*many.borrow(), [vec![PathBuf::from("/tmp/a"), "/tmp/b".into()]]);

    let left = ask(&mut rt, false, &[]);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert_eq!((left.borrow().as_slice(), rt.state.toast.is_some()), ([Vec::new()].as_slice(), false), "a cancel says nothing");
}

#[test]
fn a_file_dialog_that_cannot_ask_says_so_and_a_cancel_says_nothing() {
    let mut rt = window(|_| ());
    let mut pick = |picked| (rt.state.picked_file(picked), rt.state.toast.take().is_some());
    assert_eq!(pick(Ok(Some("/tmp/a".into()))), (Some("/tmp/a".into()), false));
    assert_eq!(pick(Ok(None)), (None, false));
    assert_eq!(pick(Err(rune::FileDialogError("no portal".into()))), (None, true));
}

#[test]
fn a_button_rested_on_says_what_it_does_until_a_key_or_a_security_question() {
    fn rest(rt: &mut Runtime<State>, key: &str) -> Option<String> {
        rt.pointer_move(640.0, 500.0);
        rt.frame(1.0 / 60.0);
        let at = centre(rt, key);
        rt.pointer_move(at.0, at.1);
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.help_tooltip().is_none(), "not before half a second");
        settle(rt);
        rt.help_tooltip().map(|(words, _)| words.to_owned())
    }

    let mut rt = window(|_| {});
    let keys = rt.state.bindings.get(crate::keys::Command::Back).map(crate::keys::label).unwrap();
    let tip = rest(&mut rt, "back").unwrap();
    assert!(tip.starts_with("Back") && tip.contains(&keys), "{tip}");
    let back = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("back")).unwrap();
    assert_eq!((back.accessible_name.as_deref(), back.description), (Some("Back"), Some(keys)), "its name is said once");

    let (_, [x, _, w, _]) = rest(&mut rt, "profile-button").and_then(|_| rt.help_tooltip().map(|(t, r)| (t.to_owned(), r))).unwrap();
    assert!(x >= 0.0 && x + w <= 1280.0, "inside the window");
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert!(rt.help_tooltip().is_none(), "a key takes it away");

    assert!(rest(&mut rt, "profile-button").is_some());
    rt.click("profile-button");
    settle(&mut rt);
    assert!(rt.state.menu.is_some() && rt.help_tooltip().is_none(), "none stays over the menu the button opens");
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);

    assert!(rest(&mut rt, "back").is_some());
    rt.state.demo_agent();
    settle(&mut rt);
    assert!(rt.state.agent_banner().is_some_and(|b| b.asking));
    assert!(rt.help_tooltip().is_none(), "a question clears the open tip");
    assert_eq!(rest(&mut rt, "back"), None, "and lets no other cover it");
}

#[test]
fn a_right_click_in_a_list_opens_its_menu_at_the_pointer_and_its_button_at_the_row() {
    use crate::library::Shelf;
    for shelf in [Shelf::History, Shelf::Bookmarks, Shelf::Downloads, Shelf::Notes, Shelf::Snippets] {
        for size in [(1280.0, 800.0), (720.0, 480.0)] {
            let mut rt = window_of(size, |s| if matches!(shelf, Shelf::Notes | Shelf::Snippets) { s.demo_entries(shelf) } else { s.demo_library() });
            rt.update(|s, _| {
                s.show_shelf(shelf);
                while s.poll_library() {}
            });
            settle(&mut rt);
            let listed = |rt: &Runtime<State>| {
                let keys = rt.elements().into_iter().filter_map(|e| e.key.map(|k| k.to_string()));
                keys.filter_map(|k| k.strip_suffix("-more").map(str::to_owned)).find(|k| rt.presented(&format!("{k}-row")).is_some())
            };
            let key = listed(&rt).unwrap_or_else(|| panic!("{shelf:?} {size:?}: no row"));
            opens_its_menu_at_the_pointer(&mut rt, &format!("{key}-row"), size);
            rt.click(&format!("{key}-more"));
            settle(&mut rt);
            assert!(rt.presented(&format!("menu-{key}-row")).is_some(), "{shelf:?} {size:?}");
        }
    }
}

#[test]
fn a_tab_that_slides_under_the_resting_pointer_shows_no_card() {
    let mut rt = window(|s| {
        *s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        s.bar.hover_cards = true;
    });
    let at = centre(&rt, "new-tab");
    rt.pointer_move(at.0, at.1);
    press(&mut rt, at);
    settle(&mut rt);
    assert!(rt.state.on_start_page());
    let under = |rt: &Runtime<State>| {
        rt.state.model.ephemeral_keys().into_iter().find(|k| rt.presented(&row(*k)).is_some_and(|(r, _)| (r[1]..r[1] + r[3]).contains(&at.1)))
    };
    let key = under(&rt).expect("a tab under the pointer");
    std::thread::sleep(browser_core::hover::CARD_DELAY);
    rt.state.poll_sidebar();
    assert_eq!(rt.state.bar.card, None);
    rt.pointer_move(at.0 + 1.0, at.1);
    rt.frame(1.0 / 60.0);
    std::thread::sleep(browser_core::hover::CARD_DELAY);
    rt.state.poll_sidebar();
    assert_eq!(rt.state.bar.card, Some(key), "pointed at, it does");
}

#[test]
fn the_locks_tip_stays_away_while_the_site_card_is_open() {
    for open in [false, true] {
        let mut rt = window(|s| {
            s.demo_tabs();
            s.safety.site_card = open;
        });
        let at = centre(&rt, "lock");
        rt.pointer_move(at.0, at.1);
        rt.frame(1.0 / 60.0);
        std::thread::sleep(browser_core::hover::CARD_DELAY);
        settle(&mut rt);
        assert_eq!(rt.help_tooltip().is_none(), open);
    }
}

#[test]
fn the_tip_of_a_tabs_cross_leaves_the_tabs_card_readable() {
    let mut rt = window(|s| s.bar.hover_cards = true);
    let key = *rt.state.model.ephemeral_keys().last().unwrap();
    let at = centre(&rt, &format!("close-{}", key_id(key)));
    rt.pointer_move(at.0, at.1);
    rt.frame(1.0 / 60.0);
    std::thread::sleep(browser_core::hover::CARD_DELAY);
    rt.state.poll_sidebar();
    settle(&mut rt);
    let (_, [_, y, _, h]) = rt.help_tooltip().expect("a tip");
    let (card, _) = rt.presented("hover-card").expect("a card");
    assert!(y + h <= card[1] + crate::design::space::S4, "the tip ends at {} above the words of the card at {}", y + h, card[1]);
}

#[test]
fn a_private_space_is_marked_while_the_sidebar_is_hidden() {
    let mark = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("private-mark")).and_then(|e| e.accessible_name);
    let mut rt = window(|s| s.sidebar = false);
    assert_eq!(mark(&rt), None);
    rt.state.private_space();
    settle(&mut rt);
    assert_eq!(mark(&rt).as_deref(), Some("Private space: kept in memory only"));
    rt.state.open_burner();
    settle(&mut rt);
    assert_eq!(mark(&rt).as_deref(), Some("Burner tab: nothing is kept after it closes"));
    rt.state.sidebar = true;
    settle(&mut rt);
    assert_eq!(mark(&rt), None, "the sidebar names it");
}

#[test]
fn one_click_closes_the_private_space_or_the_burner_in_every_layout() {
    use crate::state::Layout;
    for (layout, sidebar) in [(Layout::Sidebar, true), (Layout::Sidebar, false), (Layout::TopTabs, true)] {
        let mut rt = window(|s| {
            s.set_layout(layout);
            s.sidebar = sidebar;
        });
        for burner in [false, true] {
            let home = rt.state.space();
            assert!(rt.find("close-private").is_none());
            rt.update(|s, _| if burner { s.open_burner() } else { s.private_space() });
            settle(&mut rt);
            let ([x, _, w, _], _) = rt.presented("close-private").unwrap();
            assert!(x >= 0.0 && x + w <= 1280.0 && rt.state.shows_night());
            rt.click("close-private");
            settle(&mut rt);
            assert_eq!((rt.state.space(), rt.state.model.private()), (home, false), "{layout:?} {sidebar} {burner}");
            assert!(rt.state.model.spaces.iter().all(|s| !s.private));
        }
    }
}

#[test]
fn a_private_space_fades_in_by_keys_too_and_lands_at_once_with_reduced_motion() {
    for still in [false, true] {
        let mut rt = window(|s| s.prefs.reduce_motion = still);
        settle(&mut rt);
        rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::PrivateSpace, tx));
        rt.frame(1.0 / 60.0);
        let shown = rt.presented("private-lists").unwrap().1;
        assert_eq!(shown < 1.0, !still, "{shown}");
        assert!(rt.presented("open-lists").is_none_or(|(_, shown)| shown == 0.0), "nothing of the other space shows through");
        settle(&mut rt);
        assert_eq!(rt.presented("private-lists").unwrap().1, 1.0);
    }
}

#[test]
fn a_click_on_a_row_under_the_address_field_opens_it() {
    let mut rt = window(|s| {
        s.new_tab("https://winter.test/");
        s.new_tab("https://page.test/");
        s.edit_address();
    });
    settle(&mut rt);
    let page = rt.state.model.active;
    for letter in "winter".chars() {
        rt.key(KeyEvent::from(Key::Text(letter.to_string())));
        settle(&mut rt);
    }
    let query = rt.state.address.as_ref().unwrap().text.clone();
    let at = rt.state.results(&query).iter().position(|p| matches!(p, crate::state::Pick::Tab(_))).expect("the open tab");
    let (x, y) = centre(&rt, &format!("pick-{at}"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    settle(&mut rt);
    assert!(rt.state.address.is_some(), "the list waits for the button to come up");
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.address.is_none() && rt.state.model.active != page);
    assert_eq!(rt.state.active_tab().unwrap().url, "https://winter.test/");
}

#[test]
fn a_long_list_on_the_start_page_fits_the_window_and_takes_the_arrows() {
    for private in [false, true] {
        let mut rt = window(|s| {
            if private {
                s.private_space();
            }
            for i in 0..4 {
                s.new_tab(&format!("https://page{i}.test/"));
            }
            s.model.active = None;
            s.focus_start();
        });
        for letter in "page".chars() {
            rt.key(KeyEvent::from(Key::Text(letter.to_string())));
            settle(&mut rt);
        }
        let n = rt.state.results("page").len();
        assert!(n >= 7, "{n} rows");
        let ([_, y, _, h], _) = rt.presented("start-panel").unwrap();
        assert!(y + h <= 800.0, "{n} rows end at {}, private: {private}", y + h);
        for picked in 1..n {
            rt.key(KeyEvent::from(Key::Down));
            settle(&mut rt);
            assert_eq!(rt.state.picked, picked, "of {n}");
        }
    }
}

#[test]
fn the_empty_command_bar_opens_short_and_the_arrows_scroll_to_the_rest() {
    let mut rt = window(State::open_command);
    let shown = |rt: &Runtime<State>, i: usize| centre(rt, &format!("pick-{i}")).1;
    let (first, all) = (shown(&rt, 0), rt.state.results("").len());
    assert!(all > 8, "{all} rows");
    rt.key(KeyEvent::from(Key::Up));
    settle(&mut rt);
    assert_eq!(rt.state.picked, all - 1);
    let last = shown(&rt, all - 1);
    assert!(last > first && last < first + 9.0 * crate::design::size::RESULT + 28.0, "the last row is in sight: {first} {last}");
    rt.key(KeyEvent::from(Key::Down));
    settle(&mut rt);
    assert_eq!((rt.state.picked, shown(&rt, 0)), (0, first), "back at the top, under its heading");
}

#[test]
fn every_extension_is_within_reach_in_a_narrow_sidebar_and_its_popup_points_at_its_button() {
    let mut rt = window(|s| {
        (0..3).for_each(|_| s.demo_extension());
        s.set_switch(browser_core::prefs::SIDEBAR_TOOLBAR, true);
        s.sidebar_width = 240.0;
    });
    let ids: Vec<String> = rt.state.extension_buttons().into_iter().map(|b| b.id).collect();
    assert_eq!(ids.len(), 3);
    for wide in [240.0, 420.0] {
        rt.state.sidebar_width = wide;
        settle(&mut rt);
        let own: Vec<_> = ids.iter().filter(|id| rt.find(&format!("extension-{id}")).is_some()).collect();
        assert_eq!(own.len() == ids.len(), wide > 400.0, "{own:?}");
        assert_eq!(rt.find("extension-more").is_some(), own.len() < ids.len());
        let field = rt.presented("field").unwrap().0;
        for id in &ids {
            let button = crate::extensions::button_key(&rt.state, id);
            let [x, y, w, h] = rt.presented(&button).unwrap().0;
            assert!(w >= crate::design::size::BUTTON - 0.5 && x >= field[0] && x + w <= field[0] + field[2], "{button} at {x}, {w} wide in {field:?}");
            let place = rt.state.popup_place(Some(&button));
            assert!((place.0 - f64::from(x + w / 2.0)).abs() < 1.0 && (place.1 - f64::from(y + h / 2.0)).abs() < 1.0, "{place:?}");
        }
        if own.len() < ids.len() {
            let at = centre(&rt, "extension-more");
            press(&mut rt, at);
            settle(&mut rt);
            assert!(rt.find(&format!("item-{}", ids.len() - own.len() - 1)).is_some(), "the rest are listed");
            rt.state.menu = None;
        }
    }
}

#[test]
fn undo_in_a_field_takes_back_the_typing_and_brings_back_no_tab() {
    use crate::keys::Command::UndoClose;
    type Field = (&'static str, fn(&mut State, &mut rune::Tx), fn(&State) -> String);
    let undo = |rt: &mut Runtime<State>, from_menu: bool| {
        if from_menu {
            rt.update(|s, tx| crate::menu_command(s, UndoClose, tx));
        } else {
            rt.key(KeyEvent { key: Key::Command('z'), mods: rune::Mods::CMD });
        }
        settle(rt);
    };
    let fields: [Field; 5] = [
        (
            "assistant-input",
            |s, tx| {
                let (_, profile) = s.model.profile().unwrap();
                s.set_profile_ai(profile, true);
                s.show_assistant(true);
                s.poll_assistant(tx);
            },
            |s| s.assistant.input.text.to_string(),
        ),
        ("shelf-search", |s, _| s.show_shelf(crate::library::Shelf::Notes), |s| s.library.query.text.to_string()),
        ("row-name", |s, _| s.begin_rename(Subject::Tab(s.model.active.unwrap())), |s| s.bar.rename.as_ref().unwrap().1.text.to_string()),
        ("command-field", |s, _| s.open_command(), |s| s.command.as_ref().unwrap().text.to_string()),
        (
            "start-field",
            |s, _| {
                s.model.active = None;
                s.focus_start();
            },
            |s| s.start.text.to_string(),
        ),
    ];
    for (field, open, text) in fields {
        for from_menu in [false, true] {
            let mut rt = window(|s| {
                s.new_tab("https://a.test/");
                s.new_tab("https://b.test/");
                s.close_tab(s.model.active.unwrap());
            });
            rt.update(|s, tx| {
                tx.set_keymap(s.bindings.keymap());
                open(s, tx);
            });
            settle(&mut rt);
            if focused(&mut rt).as_deref() != Some(field) {
                rt.click(field);
                settle(&mut rt);
            }
            assert_eq!(focused(&mut rt).as_deref(), Some(field));
            let (before, tabs) = (text(&rt.state), rt.state.current().tabs.len());
            strike(&mut rt, Key::Text("tea".into()));
            let typed = text(&rt.state);
            assert_ne!(typed, before, "{field}");
            undo(&mut rt, from_menu);
            assert_eq!((text(&rt.state), rt.state.current().tabs.len()), (before, tabs), "{field}, from the menu bar: {from_menu}");
            rt.key(KeyEvent { key: Key::Command('z'), mods: rune::Mods { shift: true, ..rune::Mods::CMD } });
            settle(&mut rt);
            assert_eq!((text(&rt.state), rt.state.current().tabs.len()), (typed, tabs), "{field} takes it again");
        }
    }
    for from_menu in [false, true] {
        let mut rt = window(|s| {
            s.new_tab("https://a.test/");
            s.close_tab(s.model.active.unwrap());
            s.model.active = None;
        });
        rt.update(|s, tx| {
            tx.set_keymap(s.bindings.keymap());
            s.focus_start();
        });
        settle(&mut rt);
        let tabs = rt.state.current().tabs.len();
        undo(&mut rt, from_menu);
        assert_eq!(rt.state.current().tabs.len(), tabs + 1, "with nothing typed the tab comes back, from the menu bar: {from_menu}");
    }
}

#[test]
fn a_shortcut_on_a_character_that_takes_shift_answers_on_a_german_keyboard() {
    let mut rt = window(|s| s.section = crate::state::Section::General);
    rt.update(|s, tx| tx.set_keymap(s.bindings.keymap()));
    settle(&mut rt);
    let mods = rune::Mods { cmd: true, shift: true, ..Default::default() };
    rt.key_with(KeyEvent { key: Key::Command('/'), mods }, rune::PhysicalKeyCode::Digit7, Some('7'));
    settle(&mut rt);
    assert!(rt.state.section == crate::state::Section::Shortcuts);
}

#[test]
fn a_muted_site_shows_a_speaker_in_the_toolbar_that_unmutes_it() {
    for layout in [Layout::TopTabs, Layout::Sidebar] {
        let mut rt = window(|s| {
            s.layout = layout;
            s.new_tab("https://a.test/");
        });
        assert!(rt.find("site-muted").is_none());
        rt.state.mute_site();
        settle(&mut rt);
        let at = centre(&rt, "site-muted");
        press(&mut rt, at);
        settle(&mut rt);
        assert!(rt.find("site-muted").is_none() && !rt.state.shown_site_muted());
    }
}

#[test]
fn a_tab_on_top_makes_room_for_its_close_button_only_under_the_pointer() {
    let mut rt = on_top(|s| (0..8).for_each(|n| s.new_tab(&format!("https://{n}.test/"))));
    let key = rt.state.model.ephemeral_keys()[0];
    let at = centre(&rt, &top(key));
    rt.pointer_move(at.0, at.1);
    settle(&mut rt);
    assert_eq!(rt.state.bar.over_tab, Some(key));
    rt.pointer_move(at.0, 400.0);
    settle(&mut rt);
    assert_eq!(rt.state.bar.over_tab, None);
}

#[test]
fn a_typed_address_counts_its_tracking_parameters_once_and_only_when_opened() {
    let typed = "https://shop.test/one?utm_source=x&fbclid=y&keep=1";
    let mut rt = window(|_| {});
    let profile = rt.state.model.profile().unwrap().1;
    let counted = |rt: &Runtime<State>| {
        let disk = &rt.state.core.disk;
        (disk.shield_stats(profile).unwrap().tracking_params, disk.shield_sites(profile, 9).unwrap().len())
    };
    rt.update(|s, _| {
        s.open_command();
        s.command = Some(rune::TextEdit::new(typed));
    });
    settle(&mut rt);
    assert!(rt.find("command-field").is_some());
    assert_eq!(counted(&rt), (0, 0));
    rt.update(|s, _| s.run(s.results(typed)[0].clone()));
    settle(&mut rt);
    assert_eq!(counted(&rt), (2, 1));
    assert_eq!(rt.state.active_tab().unwrap().url, "https://shop.test/one?keep=1");
}

#[test]
fn the_shield_leaves_for_a_library_page_and_is_back_with_the_site() {
    use crate::library::Shelf;
    let mut rt = window(|_| {});
    let shown = rt.state.model.active.unwrap();
    let other = rt.state.model.ephemeral_keys().into_iter().find(|k| *k != shown).unwrap();
    for split in [false, true] {
        if split {
            assert!(rt.state.splits.join(shown, other));
            settle(&mut rt);
        }
        for key in if split { vec![shown, other] } else { vec![shown] } {
            rt.update(|s, _| s.select_key(key));
            settle(&mut rt);
            let marks = |rt: &Runtime<State>| ["shield", "lock", "address-history", "address-bookmark"].map(|k| rt.find(k).is_some());
            assert_eq!(marks(&rt), [true, true, false, false]);
            rt.update(|s, _| s.show_shelf(Shelf::History));
            settle(&mut rt);
            assert_eq!(marks(&rt), [false, false, true, false]);
            rt.update(|s, _| s.show_shelf(Shelf::Bookmarks));
            settle(&mut rt);
            assert_eq!(marks(&rt), [false, false, false, true]);
            rt.click("address");
            settle(&mut rt);
            assert!(rt.state.address.is_some(), "a click opens the field");
            rt.update(|s, _| {
                s.address = None;
                s.close_shelf();
            });
            settle(&mut rt);
            assert_eq!(marks(&rt), [true, true, false, false]);
            assert_eq!(rt.state.model.active, Some(key));
        }
    }
}

#[test]
fn the_shield_level_is_in_the_page_menu_without_a_tab() {
    let mut rt = window(|s| {
        s.model.active = None;
        s.show_shelf(crate::library::Shelf::History);
    });
    assert!(rt.find("shield").is_none());
    rt.click("page-menu");
    settle(&mut rt);
    rt.focus_by_role("menuitem", "Strict");
    settle(&mut rt);
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt);
    assert_eq!(rt.state.shield(), shield::ShieldLevel::Strict);
}

#[test]
fn a_tab_can_be_named_in_every_layout() {
    use crate::state::{Layout, sidebar::Subject};
    for layout in [Layout::Sidebar, Layout::TopTabs, Layout::Gestures] {
        let mut rt = window(|s| {
            s.set_layout(layout);
            s.new_tab("https://a.test/");
        });
        rt.update(|s, _| s.begin_rename(Subject::Tab(s.model.active.unwrap())));
        settle(&mut rt);
        assert!(rt.find("row-name").is_some());
        strike(&mut rt, Key::Text("Tea".into()));
        strike(&mut rt, Key::Enter);
        settle(&mut rt);
        assert_eq!((&*rt.state.active_tab().unwrap().title, rt.find("row-name").is_none()), ("Tea", true));
    }
}

#[test]
fn a_question_about_servers_keeps_tarns_own_colours_under_every_theme() {
    const CSS: &str = "@tarn-theme { name: \"Rust\"; scheme: dark; }\n:root { --tarn-page: #402510; --tarn-surface: #503018; --tarn-text: #ffd9a0; --tarn-muted: #ffc890; --tarn-accent: #ff8a50; }";
    let drawn = |css: &str| {
        let mut s = crate::state::tests::fresh();
        s.theme = crate::state::Theme::Dark;
        s.drawn_dark.set(true);
        if !css.is_empty() {
            s.add_css(crate::themes::library::Kind::Theme, Ok(css.into()));
            assert_ne!(s.palette(true).ink, crate::design::palette(true).ink, "the theme is in use");
        }
        s.demo_ask();
        let view = |s: &State, _: &mut Cx<State>| {
            rune::col().size(1280.0, 800.0).child(rune::el().key("toolbar").size(1280.0, 40.0)).children(crate::extensions::ask(s))
        };
        let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 1.0));
        settle(&mut rt);
        assert!(rt.find("servers-yes").is_some());
        rt.elements().into_iter().map(|e| (e.fill, e.text_color)).collect::<Vec<_>>()
    };
    assert_eq!(drawn(CSS), drawn(""));
}

mod bookmarks_bar {
    use super::*;
    use browser_core::prefs::{BOOKMARKS_BAR, HIDE_TOOLBAR, SIDEBAR_TOOLBAR, ToolbarDesign};

    const BAR: &str = "bookmarks-bar";

    fn marks(s: &State) -> Vec<store::Id> {
        let profile = s.model.profile().unwrap().1;
        let add = |parent, url: Option<&str>, title: &str| s.core.disk.add_bookmark(profile, parent, url, title, 0).unwrap().id;
        let folder = add(None, None, "Reading");
        let deeper = add(Some(folder), None, "Later");
        add(Some(deeper), Some("https://deep.test/"), "Deep");
        add(Some(folder), Some("https://inside.test/"), "Inside");
        let pages = (0..30).map(|n| add(None, Some(&format!("https://p{n}.test/")), &format!("Page {n}")));
        std::iter::once(folder).chain(pages).collect()
    }

    fn shown(rt: &Runtime<State>) -> bool {
        rt.find(BAR).is_some()
    }

    #[test]
    fn it_is_off_at_first_and_takes_no_room_without_bookmarks() {
        let mut rt = window(|s| s.set_toolbar(ToolbarDesign::Classic));
        let top = |rt: &Runtime<State>| rt.presented("page-area").unwrap().0[1];
        let before = top(&rt);
        rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::BookmarksBar, tx));
        settle(&mut rt);
        assert!(BOOKMARKS_BAR.on(&rt.state.core.disk) && !shown(&rt) && top(&rt) == before);
        marks(&rt.state);
        settle(&mut rt);
        assert!(shown(&rt) && top(&rt) > before);
        rt.update(|s, tx| crate::views::run_command(s, crate::keys::Command::BookmarksBar, tx));
        settle(&mut rt);
        assert!(!shown(&rt) && top(&rt) == before);
        rt.state.set_switch(BOOKMARKS_BAR, true);
        rt.update(|s, _| s.private_space());
        settle(&mut rt);
        assert!(!shown(&rt), "a private space has its own bookmarks, as in the sidebar");
    }

    #[test]
    fn it_stays_between_the_address_and_the_page_in_every_layout() {
        type Set = fn(&mut State);
        let layouts: [(&str, Set); 4] = [
            ("above", |s| s.set_toolbar(ToolbarDesign::Classic)),
            ("in the sidebar", |s| s.set_switch(SIDEBAR_TOOLBAR, true)),
            ("tabs on top", |s| s.set_layout(Layout::TopTabs)),
            ("no sidebar", |s| s.sidebar = false),
        ];
        for size in [(1280.0, 800.0), (640.0, 480.0)] {
            for (name, set) in layouts {
                let mut rt = window_of(size, |s| {
                    set(s);
                    marks(s);
                    s.set_switch(BOOKMARKS_BAR, true);
                });
                let [x, y, w, h] = rt.presented(BAR).unwrap().0;
                let field = rt.presented("field").unwrap().0;
                let page = rt.presented("page-area").unwrap().0;
                assert!(y >= field[1] + field[3] || x >= field[0] + field[2], "{name} {size:?}");
                assert!(y + h <= page[1] && x >= page[0] && x + w <= size.0, "{name} {size:?}");
                let more = rt.presented("bookmarks-bar-more").unwrap().0;
                let last = rt
                    .elements()
                    .iter()
                    .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("bar-mark-")))
                    .map(|e| e.rect[0] + e.rect[2])
                    .fold(0.0, f32::max);
                assert!(last <= more[0] && more[0] + more[2] <= x + w, "{name} {size:?}: {last} {more:?}");
                rt.click("bookmarks-bar-more");
                settle(&mut rt);
                assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Page 29")), "{name} {size:?}");
            }
        }
    }

    #[test]
    fn alone_at_the_top_it_shares_the_line_with_the_windows_own_buttons() {
        const BUTTONS: f32 = 3.0 * rune::Titlebar::CAPTION_BUTTON_WIDTH;
        for size in [(1280.0, 800.0), (640.0, 480.0)] {
            let mut s = crate::state::tests::fresh();
            s.demo_sidebar();
            marks(&s);
            s.set_switch(SIDEBAR_TOOLBAR, true);
            s.set_switch(BOOKMARKS_BAR, true);
            let mut rt = Runtime::new(s, |s: &State, cx: &mut rune::Cx<State>| crate::views::window(s, cx, (0.0, BUTTONS)), size, Env::new(true, 1.0));
            settle(&mut rt);
            let [x, y, w, h] = rt.presented(BAR).unwrap().0;
            assert!(x + w <= size.0 - BUTTONS && (2.0 * y + h - crate::design::size::HEADER).abs() < 1.0, "{size:?}");
            assert_eq!(rt.presented("page-area").unwrap().0[1], crate::design::size::HEADER);
        }
    }

    #[test]
    fn it_goes_with_a_hidden_toolbar_and_from_a_page_in_full_screen() {
        let mut rt = window(|s| {
            s.set_toolbar(ToolbarDesign::Classic);
            marks(s);
            s.set_switch(BOOKMARKS_BAR, true);
        });
        rt.pointer_move(700.0, 400.0);
        rt.state.set_switch(HIDE_TOOLBAR, true);
        settle(&mut rt);
        assert!(!shown(&rt));
        rt.pointer_move(700.0, 3.0);
        settle(&mut rt);
        assert!(shown(&rt) && rt.find("lock").is_some());
        let at = centre(&rt, BAR);
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        rt.state.poll_sidebar();
        std::thread::sleep(browser_core::hover::CLOSE_DELAY);
        rt.state.poll_sidebar();
        settle(&mut rt);
        assert!(shown(&rt) && rt.find("lock").is_some(), "both stay while the pointer is on it");
        rt.state.set_switch(HIDE_TOOLBAR, false);
        rt.state.page_fullscreen = rt.state.model.active;
        settle(&mut rt);
        assert!(!shown(&rt));
    }

    #[test]
    fn a_page_opens_in_this_tab_and_a_folder_opens_its_menu() {
        let mut ids = Vec::new();
        let mut rt = window(|s| {
            ids = marks(s);
            s.set_switch(BOOKMARKS_BAR, true);
        });
        let (folder, page) = (format!("bar-mark-{}", ids[0]), format!("bar-mark-{}", ids[1]));
        let state = |rt: &Runtime<State>| (rt.state.active_tab().unwrap().url.clone(), rt.state.model.ephemeral_keys().len());
        let tabs = state(&rt).1;
        rt.click(&page);
        settle(&mut rt);
        assert_eq!(state(&rt), ("https://p0.test/".into(), tabs));
        rt.update(|s, _| s.show_shelf(crate::library::Shelf::History));
        settle(&mut rt);
        rt.click(&page);
        settle(&mut rt);
        assert!(rt.state.library.shelf.is_none(), "the page shows");
        let says = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(words));
        rt.click(&folder);
        settle(&mut rt);
        assert!(says(&rt, "Later") && says(&rt, "Inside") && !says(&rt, "Deep"));
        rt.click("item-0");
        settle(&mut rt);
        assert!(says(&rt, "Deep"), "the folder in it opens beside it");
        rt.click("sub-item-0");
        settle(&mut rt);
        assert_eq!(state(&rt), ("https://deep.test/".into(), tabs));
        let (x, y) = centre(&rt, &page);
        rt.button_down(x, y, rune::PointerButton::Middle);
        rt.button_up(x, y, rune::PointerButton::Middle);
        settle(&mut rt);
        assert_eq!(state(&rt), ("https://p0.test/".into(), tabs + 1));
        let held = |cmd| rune::PhysicalInput::Modifiers(rune::Mods { cmd, ..rune::Mods::NONE });
        rt.physical_input(held(true));
        rt.click(&page);
        rt.physical_input(held(false));
        settle(&mut rt);
        assert_eq!(state(&rt), ("https://p0.test/".into(), tabs + 2));
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        assert!(says(&rt, "Open in New Tab") && says(&rt, "Move to Folder…"));
        rt.update(|s, tx| crate::menus::pick(s, "rename", tx));
        settle(&mut rt);
        assert!(rt.state.library.shelf == Some(crate::library::Shelf::Bookmarks) && rt.state.library.renaming.is_some(), "a name is typed where it shows");
    }

    #[test]
    fn a_name_picked_from_the_bar_is_typed_where_it_shows() {
        use crate::library::Shelf;
        type From = fn(&mut State, store::Id);
        let places: [(&str, From); 4] = [
            ("a page", |_, _| ()),
            ("its own folder", |s, _| s.show_shelf(Shelf::Bookmarks)),
            ("another folder", |s, folder| {
                s.show_shelf(Shelf::Bookmarks);
                s.open_folder(Some(folder));
            }),
            ("a search", |s, folder| {
                s.show_shelf(Shelf::Bookmarks);
                s.open_folder(Some(folder));
                s.library.query = rune::TextEdit::new("Page 0");
            }),
        ];
        for (place, go) in places {
            for picked in ["rename", "folder"] {
                let mut ids = Vec::new();
                let mut rt = window(|s| {
                    ids = marks(s);
                    s.set_switch(BOOKMARKS_BAR, true);
                });
                rt.update(|s, _| go(s, ids[0]));
                rt.update(|s, _| while s.poll_library() {});
                settle(&mut rt);
                rt.update(|s, tx| crate::menus::more::bookmark(s, ids[1], format!("bar-mark-{}", ids[1]), tx));
                rt.update(|s, tx| crate::menus::pick(s, picked, tx));
                rt.update(|s, _| while s.poll_library() {});
                settle(&mut rt);
                strike(&mut rt, Key::Text("Zed".into()));
                strike(&mut rt, Key::Enter);
                let named = rt.state.bookmarks().iter().find(|b| b.title == "Zed").cloned();
                let named = named.unwrap_or_else(|| panic!("{picked} from {place}"));
                assert_eq!((named.parent_id, named.id == ids[1]), (None, picked == "rename"), "{picked} from {place}");
            }
        }
    }

    #[test]
    fn a_search_in_the_library_leaves_the_order_of_the_bar_alone() {
        let mut ids = Vec::new();
        let mut rt = window(|s| {
            ids = marks(s);
            s.set_switch(BOOKMARKS_BAR, true);
            s.show_shelf(crate::library::Shelf::History);
            s.library.query = rune::TextEdit::new("Page");
        });
        let order = |s: &State| s.bookmarks().iter().filter(|b| b.parent_id.is_none()).map(|b| b.id).collect::<Vec<_>>();
        for (anchor, moves) in [(BAR.to_owned(), false), (crate::marks_bar::key(ids[1]), true)] {
            let mut expected = order(&rt.state);
            assert_eq!(expected[..2], ids[..2]);
            if moves {
                expected.swap(0, 1);
            }
            rt.update(|s, tx| crate::menus::more::bookmark(s, ids[1], anchor.clone(), tx));
            settle(&mut rt);
            rt.click("item-5");
            settle(&mut rt);
            assert_eq!(order(&rt.state), expected, "{anchor}: a page steps past the folder beside it");
        }
    }

    #[test]
    fn the_keyboard_goes_along_it_by_the_arrows() {
        let mut ids = Vec::new();
        let mut rt = window(|s| {
            ids = marks(s);
            s.set_switch(BOOKMARKS_BAR, true);
        });
        rt.update(|_, tx| tx.focus(format!("bar-mark-{}", ids[0]), true));
        settle(&mut rt);
        strike(&mut rt, Key::Right);
        assert_eq!(focused(&mut rt), Some(format!("bar-mark-{}", ids[1])));
        strike(&mut rt, Key::Enter);
        assert_eq!(rt.state.active_tab().unwrap().url, "https://p0.test/");
    }
}
