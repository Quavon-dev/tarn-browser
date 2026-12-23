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
    let (tabs, at) = (rt.state.model.tabs.len(), centre(&rt, &row(2)));
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    assert_eq!((rt.state.model.tabs.len(), rt.state.library.shelf), (tabs + 1, None));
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
