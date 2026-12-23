//! Two-finger swipes: over a Chromium page back and forward, with an arrow that follows the fingers
//! (WebKit has its own); over the sidebar to the next space; over the address to the next tab. And
//! the deck, every open tab as a card.

use browser_core::gesture::{DeckKey, deck_columns, deck_key};
use browser_core::sidebar::{Drag, Pan, Phase, Step, Swipe, follow, neighbour_space};
use browser_core::tabs::TabKey;
use engine::osr::SwipePhase;
use rune::{El, GesturePhase, Key, KeyEvent, ScrollSpec, Tx, WheelEvent, col, el, row, text};

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::state::State;
use crate::tools::Answer;
use crate::views::{button, favicon, key_id};
use crate::web::Msg;

/// How far the fingers move sideways before letting go steps, and the arrow is all there.
const REACH: f32 = 110.0;
const START: f32 = 12.0;

#[derive(Default)]
pub struct Swiping {
    page: Option<PageSwipe>,
    pan: Pan,
    /// Where the fingers have the sidebar's list.
    pub shift: f32,
    /// The list goes back to its place with the next frame.
    settles: bool,
    bar: Swipe,
}

struct PageSwipe {
    key: TabKey,
    dx: f32,
    dy: f32,
    /// The page's answer which way it lets go; none yet.
    ways: Option<String>,
    natural: bool,
}

impl PageSwipe {
    /// Which way the swipe goes, once it is sideways and the page and its history allow it.
    fn way(&self, s: &State) -> Option<bool> {
        let (back, sideways) = (self.dx > 0.0, self.dx.abs() > START && self.dx.abs() > 1.5 * self.dy.abs());
        let history = s.live.get(&self.key).is_some_and(|l| if back { l.back } else { l.forward });
        (sideways && history && self.ways.as_ref()?.contains(if back { 'b' } else { 'f' })).then_some(back)
    }
}

fn gestures(s: &State) -> bool {
    browser_core::prefs::GESTURES.on(&s.core.disk)
}

fn phase(w: &WheelEvent) -> Phase {
    match w.phase {
        GesturePhase::Began => Phase::Started,
        GesturePhase::Moved => Phase::Moved,
        GesturePhase::Ended => Phase::Ended,
    }
}

impl State {
    /// The fingers scroll over a Chromium page.
    pub fn page_swipe(&mut self, key: TabKey, phase: SwipePhase, dx: f32, dy: f32) {
        match phase {
            SwipePhase::Started => {
                self.tools.swipe.page = None;
                let Some(v) = self.pages.get(&key).and_then(|p| p.osr()).filter(|_| gestures(self)) else { return };
                let send = self.engine.sink(key, Msg::Tool);
                v.may_swipe(move |ways| send(Answer::Ways(ways)));
                self.tools.swipe.page = Some(PageSwipe { key, dx: 0.0, dy: 0.0, ways: None, natural: engine::menu::natural_scrolling() });
            }
            SwipePhase::Moved => {
                if let Some(p) = self.tools.swipe.page.as_mut().filter(|p| p.key == key) {
                    p.dx += if p.natural { dx } else { -dx };
                    p.dy += dy;
                }
            }
            SwipePhase::Ended => {
                let Some(p) = self.tools.swipe.page.take().filter(|p| p.key == key && p.dx.abs() >= REACH) else { return };
                if let (Some(back), Some(page)) = (p.way(self), self.pages.get(&key)) {
                    if back { page.back() } else { page.forward() }
                }
            }
        }
    }

    /// Lets the sidebar's list spring into place after a swipe; true when it does.
    pub fn poll_swipe(&mut self, tx: &mut Tx) -> bool {
        let settles = std::mem::take(&mut self.tools.swipe.settles);
        if settles {
            self.tools.swipe.shift = 0.0;
            tx.animated();
        }
        settles
    }

    pub fn heard_ways(&mut self, key: TabKey, ways: String) {
        if let Some(p) = self.tools.swipe.page.as_mut().filter(|p| p.key == key) {
            p.ways = Some(ways);
        }
    }

    /// Over the sidebar: its list follows the fingers, and letting go far enough shows the next
    /// space. True takes the scroll from the list.
    pub fn sidebar_wheel(&mut self, w: &WheelEvent, tx: &mut Tx) -> bool {
        if w.momentum || !w.precise || !gestures(self) {
            return false;
        }
        if w.phase == GesturePhase::Began {
            self.tools.swipe.pan = Pan::new(engine::menu::natural_scrolling());
        }
        match self.tools.swipe.pan.feed(phase(w), w.dx, w.dy, self.sidebar_width) {
            Some(Drag::Follow(dx)) => {
                let step = if dx < 0.0 { Step::Next } else { Step::Previous };
                self.tools.swipe.shift = follow(dx, self.sidebar_width, neighbour_space(&self.model, step, |_| true).is_some());
                tx.instant();
                true
            }
            Some(Drag::Release(step)) => {
                if let Some((step, ix)) = step.and_then(|step| Some((step, neighbour_space(&self.model, step, |_| true)?))) {
                    // The next space's list comes in from the side the fingers pull it from.
                    let from = if step == Step::Next { self.sidebar_width } else { -self.sidebar_width };
                    self.tools.swipe.shift += from;
                    self.switch_space(ix);
                    tx.instant();
                }
                self.tools.swipe.settles = true;
                true
            }
            None => false,
        }
    }

    /// Over the toolbar: the next or previous tab.
    pub fn toolbar_wheel(&mut self, w: &WheelEvent, tx: &mut Tx) -> bool {
        if w.momentum || !w.precise || !gestures(self) {
            return false;
        }
        if w.phase == GesturePhase::Began {
            self.tools.swipe.bar = Swipe::natural(engine::menu::natural_scrolling());
        }
        let Some(step) = self.tools.swipe.bar.touch(phase(w), w.dx, w.dy) else { return false };
        let keys = self.model.visible_tab_order();
        let at = keys.iter().position(|k| Some(*k) == self.model.active);
        let next = at.and_then(|at| if step == Step::Next { at.checked_add(1) } else { at.checked_sub(1) });
        if let Some(key) = next.and_then(|ix| keys.get(ix)) {
            self.select_key(*key);
            tx.instant();
        }
        true
    }

    /// Shows every open tab of the space as a card, or the page again.
    pub fn toggle_deck(&mut self, tx: &mut Tx) {
        if self.tools.deck.take().is_some() {
            return;
        }
        self.close_overlays();
        self.close_tools();
        self.close_shelf();
        let keys = browser_core::sidebar::deck(&self.model);
        if keys.is_empty() {
            return self.show_toast("No open tabs");
        }
        self.tools.deck = Some(keys.iter().position(|k| Some(*k) == self.model.active).unwrap_or(0));
        tx.focus_when_shown("deck", false);
    }

    fn deck_pressed(&mut self, key: &str, held: bool) -> bool {
        let Some(at) = self.tools.deck else { return false };
        let keys = browser_core::sidebar::deck(&self.model);
        let columns = deck_columns(self.bar.page[2] - 2.0 * space::S7, CARD.0, space::S5);
        match deck_key(key, held, at, keys.len(), columns) {
            Some(DeckKey::Select(ix)) => self.tools.deck = Some(ix),
            Some(DeckKey::Open(ix)) => self.select_key(keys[ix]),
            Some(DeckKey::Close(ix)) => self.close_from_deck(keys[ix]),
            None => return false,
        }
        true
    }

    /// Closing a tab shows another one, which would leave the deck.
    fn close_from_deck(&mut self, key: TabKey) {
        let at = self.tools.deck;
        self.close_tab(key);
        let left = browser_core::sidebar::deck(&self.model).len();
        self.tools.deck = at.filter(|_| left > 0).map(|at| at.min(left - 1));
    }

    /// The arrow half way out, for the `--snap` scene.
    pub fn demo_swipe(&mut self) {
        self.demo_tabs();
        if let Some(key) = self.model.active {
            self.live_mut(key).back = true;
            self.tools.swipe.page = Some(PageSwipe { key, dx: REACH, dy: 0.0, ways: Some("bf".into()), natural: true });
        }
    }
}

/// The arrow that comes in from the page's edge under a swipe; full, letting go steps.
pub fn arrow(s: &State, key: TabKey, p: &Palette) -> Option<El> {
    const SIDE: f32 = 40.0;
    let swipe = s.tools.swipe.page.as_ref().filter(|w| w.key == key)?;
    let back = swipe.way(s)?;
    let share = ((swipe.dx.abs() - START) / (REACH - START)).clamp(0.0, 1.0);
    let ready = share >= 1.0;
    let at = Some(share * (SIDE + space::S5) - SIDE);
    let chip = el()
        .key("swipe-arrow")
        .size(SIDE, SIDE)
        .radius(SIDE / 2.0)
        .center()
        .fill(if ready { p.ink } else { p.float })
        .border(1.0, p.line)
        .shadow(4.0, 14.0, p.shadow)
        .child(glyph(if back { "chevron-left" } else { "chevron-right" }, 18.0, if ready { p.card } else { p.ink_muted }));
    let (left, right) = if back { (at, None) } else { (None, at) };
    Some(col().key("swipe-place").a11y_hidden().motion(motion::INSTANT).pin(left, Some(0.0), right, Some(0.0)).w(SIDE).justify_center().child(chip))
}

const CARD: (f32, f32) = (220.0, 132.0);

pub fn deck(s: &State, p: &Palette, dark: bool) -> Option<El> {
    let picked = s.tools.deck?;
    let keys = browser_core::sidebar::deck(&s.model);
    let cards = keys.iter().enumerate().filter_map(|(i, key)| {
        let (key, t) = (*key, s.tab(*key)?);
        let head = row()
            .h(size::BUTTON - 4.0)
            .gap(space::S3)
            .center_y()
            .child(favicon(t, size::FAVICON, p, dark))
            .child(text(t.title.clone()).font(type_::STRONG).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0))
            .child(button(format!("deck-close-{}", key_id(key)), "close", "Close tab", p).size(22.0, 22.0).focusable(false).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.close_from_deck(key);
                    tx.animated();
                },
            ));
        Some(
            col()
                .key(format!("deck-{}", key_id(key)))
                .role("option")
                .label(t.title.clone())
                .checked(i == picked)
                .size(CARD.0, CARD.1)
                .px(space::S5)
                .py(space::S4)
                .radius(radius::FLOAT)
                .fill(p.hover)
                .hover_fill(p.press)
                .border(2.0, if i == picked { p.accent } else { p.line })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.select_key(key);
                    tx.instant();
                })
                .child(head)
                .child(el().grow(1.0).center().child(favicon(t, 36.0, p, dark)))
                .child(text(t.host.clone()).font(type_::LABEL).color(p.ink_faint).truncate()),
        )
    });
    Some(
        col()
            .key("deck")
            .role("listbox")
            .label("Open tabs")
            .focusable(true)
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .fill(p.card)
            .padding(space::S7)
            .gap(space::S5)
            .scroll(ScrollSpec::default())
            .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                let name = match &ev.key {
                    Key::Left => "left",
                    Key::Right => "right",
                    Key::Up => "up",
                    Key::Down => "down",
                    Key::Home => "home",
                    Key::End => "end",
                    Key::Enter => "enter",
                    Key::Backspace => "backspace",
                    Key::Delete => "delete",
                    Key::Escape => {
                        s.tools.deck = None;
                        return true;
                    }
                    Key::Text(t) if t == " " => "space",
                    _ => return false,
                };
                tx.instant();
                ev.mods == rune::Mods::default() && s.deck_pressed(name, tx.key_repeat())
            })
            .child(row().center_y().child(text(format!("{} tabs", keys.len())).font(type_::HEADER).color(p.ink_faint)).child(rune::spacer()).child(
                crate::library::view::pill("deck-done", "Done", false, p, |s, tx| {
                    s.tools.deck = None;
                    tx.instant();
                }),
            ))
            .child(row().w_full().flex_wrap().gap(space::S5).children(cards)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_swipe_steps_only_where_the_page_and_its_history_let_go() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.live_mut(key).back = true;
        let swipe = |dx: f32, dy: f32, ways: Option<&str>| PageSwipe { key, dx, dy, ways: ways.map(str::to_owned), natural: true };
        assert_eq!(swipe(REACH, 0.0, Some("bf")).way(&s), Some(true));
        assert_eq!(swipe(REACH, 0.0, None).way(&s), None, "the page has not answered");
        assert_eq!(swipe(REACH, 0.0, Some("f")).way(&s), None, "the page scrolls that way itself");
        assert_eq!(swipe(-REACH, 0.0, Some("bf")).way(&s), None, "no page forward");
        assert_eq!(swipe(REACH, REACH, Some("bf")).way(&s), None, "a slanted scroll");
    }

    #[test]
    fn the_deck_closes_cards_and_stays_open() {
        let mut s = fresh();
        for host in ["a", "b", "c"] {
            s.new_tab(&format!("https://{host}.test/"));
        }
        s.tools.deck = Some(2);
        assert!(s.deck_pressed("backspace", false));
        assert_eq!((s.current().tabs.len(), s.tools.deck), (2, Some(1)));
        assert!(!s.deck_pressed("backspace", true), "a held key closes nothing");
        assert!(s.deck_pressed("enter", false));
        assert!(s.tools.deck.is_none());
    }
}
