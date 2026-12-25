// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use browser_core::gesture::{Axis, DeckKey, Swipe, axis, deck_key, neighbour, opens_deck, released};
use browser_core::layout::TabPlacement;
use browser_core::sidebar::SWIPE_GAP;

use super::{Browser, TabKey};

/// A two-finger swipe over the gestures bar. NSH 0.11 passes no touch phases to `on_wheel`, so a
/// pause of `SWIPE_GAP` ends it; GDK's deltas follow the content, the reverse of the fingers.
#[derive(Default)]
pub struct BarSwipe {
    travel: (f32, f32),
    last: Option<Instant>,
}

/// What a swipe on the gestures bar does once it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarEnd {
    Deck,
    Tab(TabKey),
}

/// The tab deck over the page while it is open: the selected card and how many fit on a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Deck {
    pub selected: usize,
    pub columns: usize,
}

impl Browser {
    pub fn gestures_bar(&self) -> bool {
        self.tab_placement == TabPlacement::Gestures
    }

    /// Where this window and the windows opened from now on list their tabs.
    pub fn place_tabs(&mut self, placement: TabPlacement) {
        placement.save(&self.core.disk).ok();
        self.tab_placement = placement;
        self.deck = None;
    }

    /// `placement`, or the sidebar again when this window shows it already.
    pub fn toggle_placement(&mut self, placement: TabPlacement) {
        self.tab_placement = self.tab_placement.toggled_to(placement, &self.core.disk);
        self.deck = None;
    }

    pub fn deck_order(&self) -> Vec<TabKey> {
        browser_core::sidebar::deck(&self.model)
    }

    pub fn toggle_deck(&mut self) {
        if self.deck.take().is_some() {
            return;
        }
        self.switcher = None;
        let order = self.deck_order();
        let selected = order.iter().position(|k| Some(*k) == self.model.active).unwrap_or(0);
        self.deck = Some(Deck { selected, columns: 1 });
    }

    pub fn open_from_deck(&mut self, key: TabKey) {
        self.deck = None;
        self.activate(key);
    }

    /// The open deck's answer to a press of `key`, named as `gesture::deck_key` names keys; false
    /// when the deck is closed or takes no such key. A held key's repeats never reach it.
    pub fn deck_key(&mut self, key: &str) -> bool {
        let Some(deck) = self.deck else { return false };
        let order = self.deck_order();
        let Some(answer) = deck_key(key, false, deck.selected, order.len(), deck.columns) else { return false };
        match answer {
            DeckKey::Select(ix) => self.deck = Some(Deck { selected: ix, ..deck }),
            DeckKey::Open(ix) => self.open_from_deck(order[ix]),
            DeckKey::Close(ix) => self.close_tab(order[ix]),
        }
        true
    }

    /// Feeds a scroll over the gestures bar.
    pub fn bar_swiped(&mut self, dx: f32, dy: f32, at: Instant) {
        let swipe = &mut self.bar_swipe;
        if swipe.last.is_none_or(|last| at.saturating_duration_since(last) > SWIPE_GAP) {
            swipe.travel = (0., 0.);
        }
        swipe.last = Some(at);
        swipe.travel = (swipe.travel.0 - dx, swipe.travel.1 - dy);
    }

    /// Ends the bar's swipe once scrolling has paused for `SWIPE_GAP`, `width` being the bar's:
    /// up opens the deck, sideways switches to the neighbouring tab. It only decides; `bar_end`
    /// does it, inside the shell's update, so leaving the old tab is handled as for any switch.
    pub fn bar_paused(&mut self, at: Instant, width: f32) -> Option<BarEnd> {
        if self.bar_swipe.last.is_none_or(|last| at.saturating_duration_since(last) < SWIPE_GAP) {
            return None;
        }
        self.bar_swipe.last = None;
        let travel = std::mem::take(&mut self.bar_swipe.travel);
        if !self.pref(browser_core::prefs::GESTURES) {
            return None;
        }
        if opens_deck(travel) {
            return Some(BarEnd::Deck);
        }
        if axis(travel.0, travel.1) != Some(Axis::Sideways) {
            return None;
        }
        let swipe @ (Swipe::Next | Swipe::Previous) = released(Axis::Sideways, (travel.0, 0.), (0., 0.), width, false)? else { return None };
        neighbour(&self.deck_order(), self.model.active, swipe).map(BarEnd::Tab)
    }

    pub fn bar_end(&mut self, end: BarEnd) {
        match end {
            BarEnd::Deck if self.deck.is_none() => self.toggle_deck(),
            BarEnd::Deck => {}
            BarEnd::Tab(key) => self.activate(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const WIDTH: f32 = 600.;

    fn swipe(b: &mut Browser, at: Instant, (dx, dy): (f32, f32)) -> bool {
        for n in 0..4 {
            b.bar_swiped(dx / 4., dy / 4., at + Duration::from_millis(n * 10));
            assert_eq!(b.bar_paused(at + Duration::from_millis(n * 10 + 5), WIDTH), None, "no end while scrolling goes on");
        }
        let end = b.bar_paused(at + Duration::from_millis(30) + SWIPE_GAP + Duration::from_millis(1), WIDTH);
        end.map(|end| b.bar_end(end)).is_some()
    }

    fn browser() -> (tempfile::TempDir, Browser, Vec<TabKey>) {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let first = b.model.active.unwrap();
        let tabs = vec![first, b.new_tab("https://b.test/").unwrap(), b.new_tab("https://c.test/").unwrap()];
        (dir, b, tabs)
    }

    #[test]
    fn the_gestures_bar_is_kept_for_new_windows_and_goes_back_to_the_sidebar() {
        let (dir, mut b, _) = browser();
        b.place_tabs(TabPlacement::Gestures);
        assert!(b.gestures_bar() && !b.tabs_on_top());
        assert!(!b.sidebar_chrome(), "the address leaves the hidden sidebar");
        assert!(Browser::open(dir.path()).gestures_bar(), "new windows start with the bar");
        b.toggle_deck();
        b.place_tabs(TabPlacement::Side);
        assert!(!b.gestures_bar() && b.deck.is_none(), "back at the side, the deck closes");
        assert!(!Browser::open(dir.path()).gestures_bar());
        b.place_tabs(TabPlacement::Top);
        assert!(b.tabs_on_top());
        b.toggle_placement(TabPlacement::Gestures);
        assert!(b.gestures_bar());
        b.toggle_placement(TabPlacement::Gestures);
        assert_eq!(b.tab_placement, TabPlacement::Side, "toggling the bar off goes back to the sidebar");
    }

    #[test]
    fn the_deck_opens_on_the_active_tab_and_the_keys_walk_open_and_close_it() {
        let (_dir, mut b, tabs) = browser();
        let order = b.deck_order();
        assert_eq!(order.len(), 3);
        b.activate(order[1]);
        assert!(!b.deck_key("right"), "a closed deck takes no key");
        b.toggle_deck();
        assert_eq!(b.deck.map(|d| d.selected), Some(1));
        b.deck.as_mut().unwrap().columns = 2;
        assert!(b.deck_key("down"));
        assert_eq!(b.deck.map(|d| d.selected), Some(1), "no card below the second of three on rows of two");
        assert!(b.deck_key("left") && b.deck_key("down"));
        assert_eq!(b.deck.map(|d| d.selected), Some(2));
        assert!(b.deck_key("delete"));
        assert_eq!(b.deck_order().len(), 2, "Delete closes the selected tab and the deck stays");
        assert!(!b.deck_order().contains(&order[2]) && b.deck.is_some());
        assert!(!b.deck_key("a"));
        assert!(b.deck_key("enter"));
        assert_eq!((b.deck, b.model.active), (None, Some(order[1])), "a stale selection clamps to the last card");
        assert!(tabs.contains(&order[1]));
        b.toggle_deck();
        b.new_tab("https://d.test/");
        assert!(b.deck.is_none(), "a new tab shows its page");
    }

    #[test]
    fn a_swipe_on_the_bar_switches_tabs_sideways_and_opens_the_deck_upwards() {
        let (_dir, mut b, _) = browser();
        let order = b.deck_order();
        b.activate(order[0]);
        let t = Instant::now();
        assert!(swipe(&mut b, t, (WIDTH / 2., 0.)), "fingers to the left: the next tab");
        assert_eq!(b.model.active, Some(order[1]));
        let t = t + Duration::from_secs(1);
        assert!(swipe(&mut b, t, (-WIDTH / 2., 0.)));
        assert_eq!(b.model.active, Some(order[0]));
        let t = t + Duration::from_secs(1);
        assert!(!swipe(&mut b, t, (-WIDTH / 2., 0.)), "no tab before the first");
        assert!(!swipe(&mut b, t + Duration::from_secs(1), (10., 0.)), "a short swipe stays");
        assert!(b.deck.is_none());
        assert!(swipe(&mut b, t + Duration::from_secs(2), (0., 80.)), "fingers up: the deck");
        assert!(b.deck.is_some());
    }

    #[test]
    fn bar_swipes_follow_the_gestures_setting() {
        let (_dir, mut b, _) = browser();
        b.set_pref(browser_core::prefs::GESTURES, false);
        assert!(!swipe(&mut b, Instant::now(), (WIDTH / 2., 0.)));
        assert!(!swipe(&mut b, Instant::now() + Duration::from_secs(1), (0., 80.)));
        assert!(b.deck.is_none());
    }
}
