// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A link from another app in a small window of its own. Its tab lives in a temporary space, which
//! no other window lists, until Open in Tarn moves it to the space it would have opened in.

use browser_core::windows::mini_frame;
use engine::Event;
use rune::{Color, El, Key, KeyEvent, col, el, row, text};
use url::Url;

use super::*;
use crate::design::{radius, space, text as type_};
use crate::keys::Command as C;
use crate::peek::{BAR, EDGE, UNDER};
use crate::views;

/// The smallest the user can make it.
const MIN: (f32, f32) = (320.0, 240.0);

const OPENED_BEHIND: &str = "Opened in a new tab in Tarn.";
const LIGHTS: (f32, f32) = (EDGE + 16.0, UNDER / 2.0 - 7.0);

pub struct Mini {
    /// The space its page moves to.
    home: (bool, Id),
    /// The browser window that space is shown in, and with which this one closes.
    pub(super) over: String,
    /// Its page asked to go; `poll` sees to it.
    leaves: Option<Leaves>,
    /// Esc closes the window also while its page has the keyboard.
    escape: Option<crate::native::EventMonitor>,
}

#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    Close,
    Keep,
}

impl State {
    /// Shows `url` in a mini window, for the space a rule names or else the current one; false,
    /// showing nothing, while one is open. `typed` as `nav_policy::app_link_typed`.
    pub fn open_mini(&mut self, url: &str, typed: bool, tx: &mut Tx) -> bool {
        if self.mini_window().is_some() {
            return false;
        }
        let url = self.clean(url);
        let Some(home) = self.model.spaces.get(self.routed_space(&url).unwrap_or(self.model.space_ix)).cloned() else { return false };
        let beside = self.window_beside(None);
        let screens: Vec<Frame> = rune::displays().iter().map(screen).collect();
        let [x, y, width, height] = mini_frame([beside.x, beside.y, beside.width, beside.height], &screens);
        let row = SavedWindow { x, y, width, height, web_engine: self.window.web_engine, ..Default::default() };
        self.windows_opened += 1;
        let (key, over) = (format!("mini-{}", self.windows_opened), self.at.clone());
        let mut own = Own::fresh(&self.core, row);
        own.looks_like(self);
        own.mini = Some(Mini { home: (home.private, home.space.id), over: over.clone(), leaves: None, escape: None });
        self.parked.insert(key.clone(), own);
        self.show(&key);
        self.engine.size = (width as f32, height as f32 - UNDER, tx.scale());
        let opened = self.begin_mini(&url, typed, &home);
        if !opened {
            self.end_window();
        }
        self.show(&over);
        if opened {
            let spec = SharedWindowSpec::new(key, "Tarn", (width as f32, height as f32), view)
                .min_size(MIN)
                .poll(poll)
                .on_key(keys)
                .on_ime(views::page_ime)
                .on_focus(focused)
                .on_close(closed)
                .on_placement(placed)
                .titlebar(rune::Titlebar::new(UNDER).traffic_lights(LIGHTS.0, LIGHTS.1))
                .options(WindowOptions::default().transparent(views::GLASS))
                .logical_position((x, y));
            tx.open_shared_window(spec);
        }
        opened
    }

    fn begin_mini(&mut self, url: &str, typed: bool, home: &browser_core::tabs::SpaceRef) -> bool {
        let core = self.core.clone();
        self.open = true;
        let private = home.private;
        let Ok(space) = core.store(private).create_temporary_space(home.space.profile_id, store::MINI_SPACE, home.space.data_store_uuid.as_deref()) else {
            return false;
        };
        let ix = self.model.confine(&core, private, space.id);
        self.model.switch_space(&core, ix);
        let Some(key) = self.model.new_tab(&core, url, self.window.web_engine, TabPlacement::Top) else { return false };
        self.model.reload_space(&core);
        self.app_linked(key, typed);
        self.live_mut(key).typed = typed.then(|| url.to_owned());
        self.select_key(key);
        true
    }

    /// The key of the open mini window.
    pub fn mini_window(&self) -> Option<&str> {
        if self.mini.is_some() {
            return Some(&self.at);
        }
        self.parked.iter().find(|(_, w)| w.mini.is_some()).map(|(k, _)| k.as_str())
    }

    /// The tab a mini window shows, which nothing else lists.
    pub fn mini_tab(&self) -> Option<TabKey> {
        if self.mini.is_some() { self.model.active } else { self.parked.values().find(|w| w.mini.is_some())?.model.active }
    }

    pub fn leave_mini(&mut self) {
        if let Some(mini) = &mut self.mini {
            mini.leaves = Some(Leaves::Close);
        }
    }

    /// Whether the window it belongs to, its page's space or its own is gone.
    fn mini_orphaned(&self) -> bool {
        let Some(mini) = &self.mini else { return true };
        let home = |w: &Own| w.open && w.model.spaces.iter().any(|s| (s.private, s.space.id) == mini.home);
        !self.parked.get(&mini.over).is_some_and(home) || self.model.confined.is_none_or(|(private, id)| self.core.store(private).temporary_space(id).is_err())
    }

    fn close_mini(&mut self, tx: &mut Tx) {
        if self.mini.is_some() {
            self.end_window();
        }
        tx.close_window();
    }

    /// Open in Tarn: the live page moves with its history into a tab of the space it belongs to.
    pub fn keep_mini(&mut self, tx: &mut Tx) {
        if self.mini_orphaned() {
            return self.close_mini(tx);
        }
        let (Some(mini), Some(key)) = (self.mini.take(), self.model.active) else { return self.close_mini(tx) };
        let here = self.at.clone();
        if self.core.store(key.private).move_tab_to_space(key.id, mini.home.1).is_ok() {
            let moving = self.give_page(key);
            self.show(&mini.over);
            if let Some(ix) = self.model.spaces.iter().position(|s| (s.private, s.space.id) == mini.home) {
                self.switch_space(ix);
            }
            self.model.reload_space(&self.core);
            self.take_page(key, moving);
            self.select_key(key);
            if !self.stands_in(key)
                && let Some((url, title)) = self.model.tab(key).map(|t| (t.url.clone(), t.title.clone()))
            {
                self.record_visit(key, &url, &title);
            }
            self.front.clone_from(&mini.over);
            tx.focus_window(mini.over);
            self.show(&here);
        }
        self.end_window();
        tx.close_window();
    }

    /// The space a rule sends new tabs of `url` to, if not the one the page belongs to.
    fn routed_from_mini(&self, url: &str) -> Option<Id> {
        let mini = self.mini.as_ref().filter(|m| !m.home.0)?;
        let to = browser_core::routing::route(&self.core.disk.space_rules().ok()?, &Url::parse(url).ok()?, false)?;
        let listed = self.parked.get(&mini.over)?.model.spaces.iter().any(|s| !s.private && s.space.id == to);
        Some(to).filter(|to| listed && *to != mini.home.1)
    }

    /// A new window its page opens. A link's own goes where its rule says, without the page the engine made for it here.
    fn popup_from_mini(&mut self, key: TabKey, url: &str, link: bool, page: crate::web::Page) {
        let from = self.pages.get(&key).and_then(|p| p.committed_url());
        if link && self.routed_from_mini(url).is_some() {
            return self.open_from_mini(key, url, Some(from.and_then(|u| u.join("/").ok())), None);
        }
        self.open_from_mini(key, url, Some(from), Some(page));
    }

    /// Opens a link of its page behind the tab shown and says so, in the space the page belongs to or a rule names;
    /// `from` as for `open_peek`. `page` is the link's own page where the engine made it already, which stays with its opener.
    pub fn open_from_mini(&mut self, key: TabKey, url: &str, from: Option<Option<Url>>, page: Option<crate::web::Page>) {
        let Some((private, home)) = self.mini.as_ref().map(|m| m.home) else { return };
        let space = self.routed_from_mini(url).filter(|_| page.is_none()).unwrap_or(home);
        let mut opened = false;
        self.over_mini(|s| {
            let core = s.core.clone();
            let Ok(tab) = core.store(private).create_tab(space, TabKind::Ephemeral, None, url, "") else { return };
            let new = TabKey { private, id: tab.id };
            core.store(private).set_tab_web_engine(tab.id, page.as_ref().map(crate::web::Page::engine).or(s.window.web_engine)).ok();
            s.set_link(new, from);
            if let Some(page) = page {
                s.pages.insert(new, page);
            }
            s.model.reload_space(&core);
            s.sync();
            opened = true;
        });
        if opened {
            self.notify_passively(key, OPENED_BEHIND, None);
        }
    }

    /// Runs `f` in the browser window this mini window belongs to.
    fn over_mini(&mut self, f: impl FnOnce(&mut State)) {
        let Some(over) = self.mini.as_ref().map(|m| m.over.clone()) else { return };
        let here = self.at.clone();
        self.show(&over);
        f(self);
        self.show(&here);
    }

    /// Takes what is not for a mini window's page and gives back the rest. A question needs a tab's
    /// own card, so here it is declined; the assistant has no place here (S39).
    pub fn mini_event(&mut self, key: TabKey, event: Event) -> Option<Event> {
        if self.mini.is_none() {
            return Some(event);
        }
        match event {
            Event::Prompt(_) | Event::ExternalScheme { .. } | Event::AssistantSelection(_) => {}
            Event::Popup(popup) => {
                let url = popup.url.as_ref().map(Url::to_string).unwrap_or_default();
                self.popup_from_mini(key, &url, popup.link, crate::web::popup_page(popup, self.pages.get(&key)));
            }
            Event::OpenTab { url, from, .. } => self.open_from_mini(key, url.as_str(), Some(from), None),
            Event::PeekLink(url, from) => self.follow_here(key, url.as_str(), Some(from)),
            Event::Closed => self.leave_mini(),
            Event::OnlyDownloaded => {
                if let Some(said) = self.live.get_mut(&key).and_then(|l| l.safety.notice.take()) {
                    self.over_mini(|s| s.show_toast(said.text));
                }
                self.leave_mini();
            }
            event => return Some(event),
        }
        None
    }

    fn watch_escape(&mut self) {
        let Some(key) = self.model.active else { return };
        let free = self.top_overlay().is_none();
        let send = self.engine.sink(key, crate::web::Msg::Tool);
        let slot = self.pages.get(&key).and_then(|p| p.slot()).filter(|s| s.in_window());
        let Some(mini) = &mut self.mini else { return };
        if !free {
            mini.escape = None;
        } else if let Some(slot) = slot.filter(|_| mini.escape.is_none()) {
            mini.escape = crate::native::Host::from_window(slot).and_then(|h| h.on_escape(move || send(crate::tools::Answer::Leave)));
        }
    }
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    if s.mini_orphaned() {
        s.close_mini(tx);
        return true;
    }
    let changed = s.follow_others() | crate::poll_window(s, tx) | crate::run_asked(s, tx);
    if s.mini.is_none() {
        return true;
    }
    s.watch_escape();
    // A warning needs a tab's own card and address.
    let stopped = s.tab_safety().is_some_and(|t| t.stopped.is_some());
    match s.mini.as_ref().and_then(|m| m.leaves).or(stopped.then_some(Leaves::Keep)) {
        Some(Leaves::Keep) => s.keep_mini(tx),
        Some(Leaves::Close) => s.close_mini(tx),
        None => return changed || s.others_waiting(),
    }
    true
}

/// Unless its state is gone already, which then is another window's here.
fn closed(s: &mut State, tx: &mut Tx) {
    if s.mini.is_some() {
        if rune::quitting() {
            super::closed(s, tx);
        } else {
            s.end_window();
        }
    }
}

fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape {
        return false;
    }
    match s.top_overlay() {
        Some(overlay) => s.close_overlay(overlay),
        None => s.close_mini(tx),
    }
    true
}

/// Open in Tarn, asked for in another window.
pub fn keep(s: &mut State, tx: &mut Tx) {
    if let Some(to) = s.mini_window().map(str::to_owned) {
        crate::in_window(s, to, std::sync::Arc::new(|s: &mut State, tx: &mut Tx| s.keep_mini(tx)), tx);
    }
}

/// Runs `c` in the mini window, or in the browser window it belongs to; false for what acts on the
/// page as in any other window.
pub fn command(s: &mut State, c: C, tx: &mut Tx) -> bool {
    let Some(over) = s.mini.as_ref().map(|m| m.over.clone()) else { return false };
    match c {
        C::CloseTab if engine::osr::close_key_inspector() => {}
        C::CloseTab | C::CloseWindow => s.close_mini(tx),
        C::OpenFile | C::KeepPeek | C::OpenInTarn => s.keep_mini(tx),
        C::Back | C::Forward | C::Reload | C::ReloadOrigin | C::Stop | C::ZoomIn | C::ZoomOut | C::ZoomReset | C::Print | C::FullScreen => return false,
        C::Find | C::FindNext | C::FindPrevious => {}
        c => {
            tx.focus_window(over.clone());
            crate::in_window(s, over, std::sync::Arc::new(move |s: &mut State, tx: &mut Tx| views::run_command(s, c, tx)), tx);
        }
    }
    true
}

fn view(s: &State, cx: &mut rune::Cx<State>) -> El {
    views::actions(crate::outdated::over_bar(s, content(s, cx)))
}

fn content(s: &State, cx: &mut rune::Cx<State>) -> El {
    let root = col().key("window").w_full().h_full();
    let Some(t) = s.mini.as_ref().and_then(|_| s.active_tab()) else { return root };
    let dark = views::is_dark(s, cx);
    cx.press_on_return();
    s.drawn_dark.set(dark);
    crate::tip::prepare(s, cx, dark);
    let p = &s.palette(dark);
    if views::alone(s) {
        return root.fill(Color::BLACK).child(views::tab_page(s, t, p));
    }
    let ground = views::mini_ground(s, cx.system_reduced_transparency());
    let page = views::tab_page(s, t, p);
    let own = &s.secure_palette();
    let ink = s.sheet_palette(BAR, dark).ink;
    cx.caption_color(ink);
    let (taken, width) = (cx.chrome_insets(), cx.window_size().0);
    let clear = |taken: f32| if taken > 0.0 { taken - EDGE + space::S4 } else { EDGE };
    let keys = crate::tip::keys(s, C::OpenInTarn).or_else(|| crate::tip::keys(s, C::OpenFile));
    let bar = row().key("mini-bar").pin(Some(EDGE), Some(EDGE), Some(EDGE), None).h(BAR).window_drag();
    let bar = s.glass(Some("mini-bar"), bar, BAR, BAR / 2.0, dark).child(
        row()
            .key("mini-items")
            .w_full()
            .h_full()
            .pl(clear(taken.leading))
            .pr(clear(taken.trailing))
            .gap(space::S4)
            .center_y()
            .child(crate::peek::field(s, t, None, BAR, dark))
            .child(crate::peek::primary(s, "mini-open", "Open in Tarn", keys, width, |s: &mut State, tx: &mut Tx| s.keep_mini(tx))),
    );
    let said = s.live.get(&t.key).and_then(|l| l.safety.notice.as_ref()).map(|n| {
        let words = text(n.text.clone()).font(type_::BODY).color(own.ink).wrap().grow(1.0).shrink().min_w(0.0);
        let place = row().key("mini-notice").role("status").label(n.text.clone()).mx(EDGE).mb(EDGE).px(space::S5).py(space::S3);
        place.radius(radius::CONTROL).fill(s.secure_ground()).border(1.0, own.line).child(words)
    });
    let body = col().key("mini-body").w_full().h_full().child(el().h(UNDER).w_full().window_drag()).children(said).child(page);
    root.child(ground).child(body).child(bar).children(crate::menus::render(s, p, &s.at)).children(crate::toast::view(s, s.toast.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;
    use browser_core::tabs::link_opener;

    fn url(u: &str) -> Url {
        Url::parse(u).unwrap()
    }

    /// A state with one tab and a mini window, which it shows; the mini window's key and tab.
    fn with_mini() -> (State, String, TabKey) {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        assert!(s.open_mini("https://b.test/", false, &mut Tx::default()));
        let (window, tab) = (s.mini_window().unwrap().to_owned(), s.mini_tab().unwrap());
        s.show(&window);
        (s, window, tab)
    }

    #[test]
    fn a_link_gets_a_window_of_its_own_that_leaves_nothing_behind() {
        let (mut s, window, tab) = with_mini();
        assert_eq!(link_opener(&s.core, tab), Some(None), "judged as a link of no page");
        assert_eq!((s.front.as_str(), s.window.id), (MAIN, 0), "no browser window, and none the next launch opens");
        s.record_visit(tab, "https://b.test/", "B");
        assert!(!s.history().iter().any(|h| h.url == "https://b.test/"), "a visit only once kept");
        s.show(MAIN);
        assert_eq!((s.spaces.len(), s.current().tabs.len()), (1, 1), "no other window lists it");
        assert!(!s.open_mini("https://c.test/", false, &mut Tx::default()), "one at a time");
        s.show(&window);
        s.close_mini(&mut Tx::default());
        assert!(s.at == MAIN && s.parked.is_empty() && s.core.disk.tab(tab.id).is_err() && s.model.closed_tabs.is_empty());
    }

    #[test]
    fn its_page_opens_at_the_size_it_is_shown_in() {
        let (s, _, _) = with_mini();
        assert_eq!(s.engine.size, (s.window.width as f32, s.window.height as f32 - UNDER, Tx::default().scale()));
    }

    #[test]
    fn open_in_tarn_moves_the_live_page_into_a_tab() {
        let (mut s, _, tab) = with_mini();
        let page = crate::web::tests_page();
        let mark = page.here.clone();
        s.pages.insert(tab, page);
        s.keep_mini(&mut Tx::default());
        assert_eq!((s.at.as_str(), s.model.active, s.current().tabs.len()), (MAIN, Some(tab), 2));
        assert!(std::rc::Rc::ptr_eq(&s.pages[&tab].here, &mark) && s.mini_window().is_none());
        assert!(s.history().iter().any(|h| h.url == "https://b.test/"));
        let (mut s, _, tab) = with_mini();
        s.keep_mini(&mut Tx::default());
        assert_eq!(link_opener(&s.core, tab), Some(None), "a link that has not loaded yet is still judged as one");
    }

    #[test]
    fn a_mini_window_uses_the_sign_ins_of_the_space_it_opens_for() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let space = s.model.current_space().unwrap().space.id;
        s.core.disk.set_space_store(space, "own-store").unwrap();
        s.model.reload_spaces(&s.core);
        assert!(s.open_mini("https://b.test/", false, &mut Tx::default()));
        let (window, tab) = (s.mini_window().unwrap().to_owned(), s.mini_tab().unwrap());
        s.show(&window);
        assert_eq!(s.space_store(tab).as_deref(), Some("own-store"));
        s.pages.insert(tab, crate::web::tests_page());
        s.keep_mini(&mut Tx::default());
        assert!(s.model.active == Some(tab) && !s.pages.contains_key(&tab), "a page of another store does not move along");
    }

    #[test]
    fn a_kept_address_is_judged_after_a_restart_as_it_was_in_the_mini_window() {
        for (address, typed) in [("http://localhost:3000/", true), ("http://localhost:3000/", false), ("http://192.168.1.1/", false)] {
            let dir = tempfile::tempdir().unwrap();
            let mut s = State::open(dir.path());
            s.new_tab("https://a.test/");
            assert!(s.open_mini(address, typed, &mut Tx::default()));
            let (window, tab) = (s.mini_window().unwrap().to_owned(), s.mini_tab().unwrap());
            s.show(&window);
            s.keep_mini(&mut Tx::default());
            let expected = typed.then(OpenedAnyway::this_computer);
            assert_eq!((s.word(tab, &url(address)), link_opener(&s.core, tab)), (expected.clone(), Some(None)), "{address} moved");
            s.save_changes();
            drop(s);
            let s = State::open(dir.path());
            assert_eq!(s.core.disk.tab(tab.id).unwrap().url, address);
            assert_eq!((s.word(tab, &url(address)), link_opener(&s.core, tab)), (expected, Some(None)), "{address} restored");
        }
    }

    #[test]
    fn its_page_asks_nothing_and_opens_links_behind_the_tab_shown() {
        let (mut s, window, tab) = with_mini();
        s.live_mut(tab);
        let asks = Event::ExternalScheme { url: url("mailto:a@b.test"), origin: None };
        assert!(s.mini_event(tab, asks).is_none() && s.live.get(&tab).is_some_and(|l| l.safety.external.is_none()));
        let from = Some(url("https://b.test/"));
        crate::web::kit_event(&mut s, tab, Event::OpenTab { url: url("https://c.test/"), from: from.clone(), background: false, split: true });
        assert_eq!((s.at.as_str(), s.model.active, s.current().tabs.len()), (window.as_str(), Some(tab), 1));
        assert!(s.live[&tab].safety.notice.as_ref().is_some_and(|n| n.text == OPENED_BEHIND), "and says so");
        s.show(MAIN);
        let opened = s.current().tabs.iter().find(|t| t.host == "c.test").unwrap().key;
        assert!(s.model.active != Some(opened) && link_opener(&s.core, opened) == Some(from));
    }

    #[test]
    fn a_new_window_its_page_opens_is_a_tab_behind_the_one_shown_and_one_refused_is_none() {
        let says = |s: &State, tab| s.live.get(&tab).and_then(|l| l.safety.notice.as_ref()).map(|n| n.text.clone()).unwrap_or_default();
        let (mut s, window, tab) = with_mini();
        crate::web::kit_event(&mut s, tab, Event::PopupBlocked(Some(url("https://ads.test/"))));
        assert!(says(&s, tab).starts_with("Blocked a pop-up window"), "{}", says(&s, tab));
        s.show(MAIN);
        assert_eq!((s.current().tabs.len(), s.pages.len()), (1, 0));
        s.show(&window);
        let page = crate::web::tests_page();
        let (mark, from) = (page.here.clone(), Some(url("https://b.test/")));
        s.open_from_mini(tab, "https://c.test/", Some(from.clone()), Some(page));
        assert_eq!((s.at.as_str(), s.model.active, says(&s, tab).as_str()), (window.as_str(), Some(tab), OPENED_BEHIND));
        s.show(MAIN);
        let opened = s.current().tabs.iter().find(|t| t.host == "c.test").unwrap().key;
        assert!(std::rc::Rc::ptr_eq(&s.pages[&opened].here, &mark), "the page the engine made, which keeps its opener");
        assert!(s.model.active != Some(opened) && link_opener(&s.core, opened) == Some(from));
    }

    /// `with_mini`, with a rule that sends c.test to a second space, and that space.
    fn with_rule() -> (State, TabKey, Id) {
        let (mut s, window, tab) = with_mini();
        s.show(MAIN);
        let to = s.core.disk.create_space(s.model.profile().unwrap().1, "B", "").unwrap().id;
        s.core.disk.set_space_rule("c.test", to).unwrap();
        s.model.reload_spaces(&s.core.clone());
        s.show(&window);
        (s, tab, to)
    }

    fn addresses(s: &State, space: Id) -> Vec<String> {
        s.core.disk.tabs(space).unwrap().into_iter().map(|t| t.url).collect()
    }

    #[test]
    fn a_link_with_a_rule_opens_in_the_rules_space_and_any_other_beside_its_page() {
        let (mut s, tab, to) = with_rule();
        let home = s.mini.as_ref().unwrap().home.1;
        for address in ["https://c.test/", "https://d.test/"] {
            crate::web::kit_event(&mut s, tab, Event::OpenTab { url: url(address), from: Some(url("https://b.test/")), background: false, split: false });
        }
        assert_eq!((addresses(&s, to), addresses(&s, home)), (vec!["https://c.test/".into()], vec!["https://a.test/".into(), "https://d.test/".into()]));
        let opened = TabKey { private: false, id: s.core.disk.tabs(to).unwrap()[0].id };
        assert_eq!(link_opener(&s.core, opened), Some(Some(url("https://b.test/"))), "still its page's link");
        s.show(MAIN);
        assert_eq!((s.model.current_space().unwrap().space.id, s.pages.len()), (home, 0), "the window stays where it is");
    }

    #[test]
    fn a_new_window_follows_a_rule_only_as_a_link() {
        for (link, routed) in [(true, true), (false, false)] {
            let (mut s, tab, to) = with_rule();
            let home = s.mini.as_ref().unwrap().home.1;
            s.popup_from_mini(tab, "https://c.test/", link, crate::web::tests_page());
            let there = addresses(&s, if routed { to } else { home });
            assert!(there.contains(&"https://c.test/".into()), "link {link}: {there:?}");
            s.show(MAIN);
            assert_eq!(s.pages.is_empty(), routed, "only a script's window keeps its opener");
        }
    }

    #[test]
    fn a_warned_site_shows_its_warning_in_a_tab() {
        let (mut s, _, tab) = with_mini();
        let blocked = Event::Blocked { url: url("https://bad.test/"), message: String::new(), category: Some(shield::Category::Malware) };
        crate::web::kit_event(&mut s, tab, blocked);
        poll(&mut s, 0.0, &mut Tx::default());
        assert!(s.at == MAIN && s.model.active == Some(tab) && s.tab_safety().unwrap().stopped.is_some());
    }

    #[test]
    fn its_bar_keeps_the_site_and_the_button_at_any_width_and_shows_a_notice_under_it() {
        let (mut button, mut one_line) = (f32::MAX, f32::MAX);
        for width in [800.0, 460.0, MIN.0] {
            let (mut s, _, tab) = with_mini();
            s.notify(tab, "An address on your local network was blocked. Type it yourself to open it.", None);
            let mut rt = rune::Runtime::new(s, view, (width, 480.0), rune::Env::new(true, 1.0));
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            let at = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key} at {width}")).0;
            let (bar, site, open, notice) = (at("mini-bar"), at("site"), at("mini-open"), at("mini-notice"));
            assert_eq!([bar[0], bar[1], bar[2], bar[3]], [EDGE, EDGE, width - 2.0 * EDGE, BAR]);
            assert!(site[2] > 100.0 && site[0] + site[2] <= open[0] && open[0] + open[2] <= bar[0] + bar[2], "{width}: {site:?} {open:?}");
            assert!(notice[1] >= UNDER && notice[0] + notice[2] <= width - EDGE, "{width}: {notice:?}");
            assert!(width > MIN.0 || notice[3] > one_line, "{width}: it goes on in a second line, {notice:?}");
            one_line = one_line.min(notice[3]);
            assert!(open[2] < button, "{width}: the keys go first, then the words");
            button = open[2];
            assert!(rt.find_by_role("button", "Open in Tarn").is_ok());
        }
    }

    #[test]
    fn it_says_that_chromium_is_outdated_too() {
        let (mut s, _, tab) = with_mini();
        s.demo_outdated(28);
        s.core.continue_chromium(true);
        s.page_fullscreen = Some(tab);
        for full in [true, false] {
            s.page_fullscreen = s.page_fullscreen.filter(|_| full);
            let mut rt = rune::Runtime::new(s, view, (MIN.0, 480.0), rune::Env::new(true, 1.0));
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            let bar = rt.presented("outdated-bar").unwrap().0;
            assert!(bar[1] + bar[3] == 480.0 && rt.find_by_role("button", "Stop Using It").is_ok(), "{bar:?}");
            s = rt.state;
        }
    }

    #[test]
    fn it_closes_with_its_window_and_with_its_space() {
        let (mut s, window, _) = with_mini();
        s.show(MAIN);
        s.end_window();
        assert!(!s.parked.contains_key(&window) && !s.any_open());
        let mut s = fresh();
        let profile = s.model.profile().unwrap().1;
        let space = s.core.disk.create_space(profile, "B", "").unwrap();
        s.model.reload_spaces(&s.core.clone());
        s.switch_space(1);
        assert!(s.open_mini("https://b.test/", false, &mut Tx::default()));
        s.core.disk.delete_space(space.id).unwrap();
        s.follow_others();
        s.model.reload_spaces(&s.core.clone());
        let window = s.mini_window().unwrap().to_owned();
        s.show(&window);
        poll(&mut s, 0.0, &mut Tx::default());
        assert!(s.mini_window().is_none());
    }
}
