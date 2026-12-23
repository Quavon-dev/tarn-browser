//! The window driven by pointer and keys on Rune's headless runtime: what the state's own tests
//! cannot see, such as a drag reaching the row it is let go on.

use browser_core::tabs::TabKey;
use rune::{Env, Key, KeyEvent, Runtime};
use store::TabKind;

use crate::state::State;
use crate::state::sidebar::Subject;
use crate::views::key_id;

fn window(setup: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = crate::state::tests::fresh();
    s.demo_sidebar();
    setup(&mut s);
    let mut rt = Runtime::new(s, crate::views::view, (1280.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

/// Lets motion come to rest, after telling the window that a test may have changed the state.
fn settle(rt: &mut Runtime<State>) {
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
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
    rt.pointer_move(900.0, 400.0);
    settle(&mut rt);
    std::thread::sleep(browser_core::hover::CLOSE_DELAY);
    rt.state.poll_sidebar();
    settle(&mut rt);
    assert!(!rt.state.bar.peek.open && rt.find("peek").is_none());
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
