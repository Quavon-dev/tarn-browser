// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

pub const SLOP: f32 = 10.;
pub const SWITCH_SHARE: f32 = 0.28;
pub const RISE: f32 = 44.;
pub const DROP: f32 = 24.;
pub const FLING: f32 = 550.;
pub const RESISTANCE: f32 = 0.25;
pub const MAX_LIFT: f32 = 72.;
pub const STEP: f32 = 48.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Sideways,
    Upright,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Previous,
    Next,
    Overview,
    Collapse,
    Restore,
}

pub fn axis(dx: f32, dy: f32) -> Option<Axis> {
    if dx.abs().max(dy.abs()) <= SLOP {
        None
    } else if dx.abs() > dy.abs() {
        Some(Axis::Sideways)
    } else {
        Some(Axis::Upright)
    }
}

pub fn released(axis: Axis, (dx, dy): (f32, f32), (vx, vy): (f32, f32), width: f32, collapsed: bool) -> Option<Swipe> {
    match axis {
        Axis::Sideways if collapsed => None,
        Axis::Sideways => {
            let far = dx.abs() >= width * SWITCH_SHARE;
            let flung = vx.abs() >= FLING && vx.signum() == dx.signum();
            (far || flung).then_some(if dx < 0. { Swipe::Next } else { Swipe::Previous })
        }
        Axis::Upright if dy < 0. && (-dy >= RISE || vy <= -FLING) => Some(if collapsed { Swipe::Restore } else { Swipe::Overview }),
        Axis::Upright if dy > 0. && !collapsed && (dy >= DROP || vy >= FLING) => Some(Swipe::Collapse),
        Axis::Upright => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Across {
    Switch(Swipe),
    Step(Step),
}

pub fn across(on_page: bool, (dx, vx): (f32, f32), width: f32, (back, forward): (bool, bool)) -> Option<Across> {
    if !on_page {
        return released(Axis::Sideways, (dx, 0.), (vx, 0.), width, false).map(Across::Switch);
    }
    let far = dx.abs() >= STEP || (vx.abs() >= FLING && vx.signum() == dx.signum());
    match far.then_some(if dx > 0. { Step::Back } else { Step::Forward })? {
        Step::Back if back => Some(Across::Step(Step::Back)),
        Step::Forward if forward => Some(Across::Step(Step::Forward)),
        _ => None,
    }
}

/// Whether a trackpad swipe over the desktop gestures bar opens the tab deck: mostly upwards and
/// far enough, from how far its scroll travelled (`dy` negative upwards, as content scrolls). The
/// bar's sideways swipes switch tabs as the toolbar's do.
pub fn opens_deck((dx, dy): (f32, f32)) -> bool {
    axis(dx, dy) == Some(Axis::Upright) && released(Axis::Upright, (dx, dy), (0., 0.), 0., false) == Some(Swipe::Overview)
}

/// How many cards `card` wide, `gap` apart, fit on a row `width` wide; at least one.
pub fn deck_columns(width: f32, card: f32, gap: f32) -> usize {
    (((width + gap) / (card + gap)).floor() as usize).max(1)
}

pub fn neighbour<T: Copy + PartialEq>(order: &[T], active: Option<T>, swipe: Swipe) -> Option<T> {
    let at = order.iter().position(|k| Some(*k) == active)?;
    match swipe {
        Swipe::Next => order.get(at + 1).copied(),
        Swipe::Previous => at.checked_sub(1).and_then(|ix| order.get(ix).copied()),
        Swipe::Overview | Swipe::Collapse | Swipe::Restore => None,
    }
}

pub fn follow(dx: f32, has_neighbour: bool) -> f32 {
    if has_neighbour { dx } else { dx * RESISTANCE }
}

pub fn pages(dx: f32, width: f32, previous: bool, next: bool) -> [f32; 3] {
    let shown = follow(dx, if dx < 0. { next } else { previous });
    [shown - width, shown, shown + width]
}

pub fn lift(dy: f32) -> f32 {
    (dy * 0.5).clamp(-MAX_LIFT, 0.)
}

pub const TUCK: f32 = 32.;
pub const REVEAL: f32 = 16.;
pub const AT_TOP: f32 = 4.;
pub const SCROLL_EVERY_MS: u64 = 100;
pub const FLING_GAP_MS: u64 = 100;
pub const FLING_MS: u64 = 2500;

pub fn scroll_due(last: Option<(f32, bool)>, since_ms: u64, (y, end): (f32, bool)) -> bool {
    last.is_none_or(|(last, was_end)| y != last && (since_ms >= SCROLL_EVERY_MS || (y <= AT_TOP && last > AT_TOP) || (end && !was_end)))
}

/// The event a page's web view sends for a two-finger pinch-in that began with a zoomable page at
/// its minimum zoom, with `scale`, the fingers' last spread over their first. A page that turns
/// zoom off, such as a map, never sends it, so the page keeps its own pinch.
pub const PINCH_EVENT: &str = "pinched";
pub const SUMMARY_PINCH: f64 = 0.6;

/// Whether a pinch that sent `PINCH_EVENT` closed far enough to summarise the page.
pub fn summarises(scale: f64) -> bool {
    scale.is_finite() && scale > 0. && scale <= SUMMARY_PINCH
}

/// Whether a desktop page whose pinch zoom is `page_scale` sits at its smallest zoom, so a pinch
/// that starts there may summarise it.
pub fn unzoomed(page_scale: f64) -> bool {
    page_scale.is_finite() && page_scale <= 1.01
}

pub fn by_user(dragged: bool, holding: bool, since_release_ms: u64, since_last_ms: u64) -> bool {
    dragged && (holding || (since_release_ms <= FLING_MS && since_last_ms <= FLING_GAP_MS))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene<K> {
    pub tab: Option<K>,
    pub loading: bool,
    pub typing: bool,
    pub covered: bool,
}

#[derive(Clone, Debug)]
pub struct Follow<K> {
    turn: Option<f32>,
    scene: Scene<K>,
}

impl<K> Default for Follow<K> {
    fn default() -> Self {
        Follow { turn: None, scene: Scene { tab: None, loading: false, typing: false, covered: false } }
    }
}

impl<K: Copy + PartialEq> Follow<K> {
    pub fn seen(&mut self, scene: Scene<K>) -> bool {
        let before = std::mem::replace(&mut self.scene, scene);
        let shows = scene.typing || scene.covered || before.tab != scene.tab || (scene.loading && !before.loading);
        if shows {
            self.turn = None;
        }
        shows
    }

    pub fn folded(&mut self) {
        self.turn = None;
    }

    pub fn scrolled(&mut self, y: f32, end: bool, tucked: bool) -> Option<bool> {
        if self.scene.typing || self.scene.covered {
            return None;
        }
        if y <= AT_TOP || end {
            self.turn = Some(y);
            return tucked.then_some(false);
        }
        let turn = self.turn.map_or(y, |t| if tucked { t.max(y) } else { t.min(y) });
        let flips = if tucked { turn - y >= REVEAL } else { y - turn >= TUCK };
        self.turn = Some(if flips { y } else { turn });
        flips.then_some(!tucked)
    }
}

pub const TAP_MS: f64 = 500.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    id: u32,
    at: (f32, f32),
    since: f64,
    spoiled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tap(Option<Press>);

impl Tap {
    pub fn down(&mut self, id: u32, at: (f32, f32), ms: f64, fingers: usize) {
        match &mut self.0 {
            Some(press) if press.id != id && ms - press.since <= TAP_MS => press.spoiled = true,
            _ => self.0 = Some(Press { id, at, since: ms, spoiled: fingers > 1 }),
        }
    }

    pub fn moved(&mut self, id: u32, (x, y): (f32, f32)) {
        if let Some(press) = self.0.as_mut().filter(|p| p.id == id && axis(x - p.at.0, y - p.at.1).is_some()) {
            press.spoiled = true;
        }
    }

    pub fn up(&mut self, id: u32, at: (f32, f32), ms: f64) -> Option<(f32, f32)> {
        self.moved(id, at);
        let press = self.0.filter(|p| p.id == id)?;
        self.0 = None;
        (!press.spoiled && ms - press.since <= TAP_MS).then_some(press.at)
    }

    pub fn cancel(&mut self) {
        self.0 = None;
    }
}

pub const CLOSE_SHARE: f32 = 0.3;
pub const DECK_REACH: i32 = 3;
pub const DECK_GAP: f32 = 24.;
pub const STILLS_KEPT: usize = 8;
const STILLS_ASKED: usize = 4;
const STILL_SCALE: f32 = 2.;
const PROJECTION: f32 = 0.12;
const PNG: &str = "data:image/png;base64,";

/// What a key does in the desktop tab deck: move the selection, open or close the selected card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckKey {
    Select(usize),
    Open(usize),
    Close(usize),
}

/// The deck's answer to `key` with card `selected` of `count`, laid out in rows of `columns`; a held
/// key never closes a card.
pub fn deck_key(key: &str, held: bool, selected: usize, count: usize, columns: usize) -> Option<DeckKey> {
    let last = count.checked_sub(1)?;
    let (at, columns) = (selected.min(last), columns.max(1));
    Some(match key {
        "left" => DeckKey::Select(at.saturating_sub(1)),
        "right" => DeckKey::Select((at + 1).min(last)),
        "up" => DeckKey::Select(at.checked_sub(columns).unwrap_or(at)),
        "down" => DeckKey::Select(if at + columns <= last { at + columns } else { at }),
        "home" => DeckKey::Select(0),
        "end" => DeckKey::Select(last),
        "enter" | "space" => DeckKey::Open(at),
        "backspace" | "delete" if !held => DeckKey::Close(at),
        _ => return None,
    })
}

pub fn closes(dy: f32, vy: f32, height: f32) -> bool {
    dy < 0. && (-dy >= height * CLOSE_SHARE || vy <= -FLING)
}

pub fn settle_on(position: f32, velocity: f32, count: usize) -> usize {
    let last = count.saturating_sub(1) as f32;
    (position + velocity * PROJECTION).round().clamp(0., last) as usize
}

pub fn after_close(at: usize, closed: usize, remaining: usize) -> usize {
    if closed < at { at - 1 } else { at.min(remaining.saturating_sub(1)) }
}

pub fn closed_only<K: PartialEq>(before: &[K], after: &[K], gone: K) -> bool {
    before.len() == after.len() + 1 && before.iter().filter(|k| **k != gone).eq(after)
}

pub fn placed(r: i32, step: f32) -> (f32, f32, f32, f32) {
    match r {
        0 => (0., 1., 1., 0.),
        r if r > 0 => (r as f32 * step, 1., 1., 0.),
        -1 => (-36., 0.92, 1., 0.3),
        -2 => (-62., 0.85, 1., 0.55),
        _ => (-80., 0.8, 0., 0.8),
    }
}

#[derive(Clone, Debug)]
pub struct Stills<K> {
    kept: Vec<(K, Arc<str>)>,
    asked: Vec<(K, u64)>,
}

impl<K> Default for Stills<K> {
    fn default() -> Self {
        Stills { kept: Vec::new(), asked: Vec::new() }
    }
}

pub fn still_bound(width: f32, height: f32) -> (u32, u32) {
    let side = |v: f32| (v.max(1.) * STILL_SCALE).ceil() as u32;
    (side(width), side(height))
}

impl<K: Copy + PartialEq> Stills<K> {
    pub fn ask(&mut self, key: K, seq: u64, private: bool) -> bool {
        if private {
            self.forget(key);
            return false;
        }
        if self.asked.iter().filter(|(k, _)| *k == key).count() >= STILLS_ASKED
            && let Some(oldest) = self.asked.iter().position(|(k, _)| *k == key)
        {
            self.asked.remove(oldest);
        }
        self.asked.push((key, seq));
        true
    }

    pub fn awaits(&self, key: K, seq: Option<u64>) -> bool {
        seq.is_some_and(|seq| self.asked.contains(&(key, seq)))
    }

    pub fn answer(&mut self, key: K, seq: Option<u64>, png: Option<&str>) -> bool {
        let Some(seq) = seq.filter(|s| self.asked.contains(&(key, *s))) else { return false };
        let png = png.filter(|p| p.starts_with(PNG) && p.len() > PNG.len());
        self.asked.retain(|(k, s)| *k != key || *s > seq || (png.is_none() && *s < seq));
        if let Some(png) = png {
            self.kept.retain(|(k, _)| *k != key);
            self.kept.push((key, Arc::from(png)));
            if self.kept.len() > STILLS_KEPT {
                self.kept.remove(0);
            }
        }
        true
    }

    pub fn get(&self, key: K) -> Option<Arc<str>> {
        self.kept.iter().find(|(k, _)| *k == key).map(|(_, png)| png.clone())
    }

    pub fn keep_only(&mut self, live: &[K]) {
        self.kept.retain(|(k, _)| live.contains(k));
        self.asked.retain(|(k, _)| live.contains(k));
    }

    pub fn forget(&mut self, key: K) {
        self.kept.retain(|(k, _)| *k != key);
        self.asked.retain(|(k, _)| *k != key);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StillWait<K> {
    last: Option<(K, u64)>,
    turns: u64,
}

impl<K> Default for StillWait<K> {
    fn default() -> Self {
        StillWait { last: None, turns: 0 }
    }
}

impl<K: Copy + PartialEq> StillWait<K> {
    pub fn wait(&mut self, key: K, active: Option<K>) -> Option<u64> {
        if active != Some(key) {
            return None;
        }
        self.turns += 1;
        self.last = Some((key, self.turns));
        Some(self.turns)
    }

    pub fn due(&mut self, key: K, turn: u64, active: Option<K>) -> bool {
        let due = self.last == Some((key, turn)) && active == Some(key);
        if due {
            self.last = None;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_keys_move_by_card_and_by_row_and_act_on_the_selection() {
        assert_eq!(deck_key("right", false, 0, 5, 3), Some(DeckKey::Select(1)));
        assert_eq!(deck_key("right", false, 4, 5, 3), Some(DeckKey::Select(4)), "the last card stays");
        assert_eq!(deck_key("left", false, 0, 5, 3), Some(DeckKey::Select(0)));
        assert_eq!(deck_key("down", false, 1, 5, 3), Some(DeckKey::Select(4)));
        assert_eq!(deck_key("down", false, 2, 5, 3), Some(DeckKey::Select(2)), "no card below");
        assert_eq!(deck_key("up", false, 4, 5, 3), Some(DeckKey::Select(1)));
        assert_eq!(deck_key("up", false, 1, 5, 3), Some(DeckKey::Select(1)));
        assert_eq!((deck_key("home", false, 3, 5, 3), deck_key("end", false, 0, 5, 3)), (Some(DeckKey::Select(0)), Some(DeckKey::Select(4))));
        assert_eq!(deck_key("enter", false, 9, 5, 0), Some(DeckKey::Open(4)), "a stale selection clamps");
        assert_eq!(deck_key("backspace", false, 2, 5, 3), Some(DeckKey::Close(2)));
        assert_eq!(deck_key("delete", true, 2, 5, 3), None, "a held key closes nothing");
        assert_eq!(deck_key("down", true, 1, 5, 3), Some(DeckKey::Select(4)), "a held arrow still moves");
        assert_eq!(deck_key("a", false, 2, 5, 3), None);
        assert_eq!(deck_key("enter", false, 0, 0, 3), None, "an empty deck takes no key");
    }

    #[test]
    fn the_deck_fits_as_many_cards_as_the_row_holds() {
        assert_eq!(deck_columns(0., 200., 10.), 1);
        assert_eq!(deck_columns(f32::NAN, 200., 10.), 1);
        assert_eq!(deck_columns(200., 200., 10.), 1);
        assert_eq!(deck_columns(620., 200., 10.), 3);
        assert_eq!(deck_columns(619., 200., 10.), 2);
    }

    #[test]
    fn a_trackpad_swipe_up_opens_the_deck() {
        assert!(opens_deck((2., -RISE)));
        assert!(!opens_deck((0., -RISE + 1.)), "a short swipe stays");
        assert!(!opens_deck((-80., -RISE)), "mostly sideways switches tabs instead");
        assert!(!opens_deck((0., DROP * 3.)), "down does nothing");
    }

    #[test]
    fn only_a_pinch_that_closes_far_enough_summarises() {
        assert!(summarises(0.4));
        assert!(summarises(SUMMARY_PINCH));
        assert!(!summarises(0.8), "a small pinch is not enough");
        assert!(!summarises(1.4), "a spread is not a pinch-in");
        assert!(!summarises(0.) && !summarises(f64::NAN) && !summarises(-0.5));
    }

    #[test]
    fn only_a_page_at_its_smallest_zoom_is_unzoomed() {
        assert!(unzoomed(1.) && unzoomed(1.005));
        assert!(!unzoomed(1.5), "a zoomed-in page pinches back first");
        assert!(!unzoomed(f64::NAN));
    }

    #[test]
    fn a_short_move_stays_a_tap_and_a_longer_one_locks_to_its_main_axis() {
        assert_eq!(axis(4., -6.), None);
        assert_eq!(axis(SLOP, 0.), None);
        assert_eq!(axis(-30., 12.), Some(Axis::Sideways));
        assert_eq!(axis(5., -40.), Some(Axis::Upright));
    }

    #[test]
    fn a_tap_is_one_quick_finger_that_never_leaves_the_slop() {
        let mut tap = Tap::default();
        tap.down(1, (100., 100.), 0., 1);
        tap.moved(1, (104., 97.));
        assert_eq!(tap.up(1, (103., 98.), 120.), Some((100., 100.)));
        assert_eq!(tap.up(1, (103., 98.), 130.), None);

        tap.down(1, (100., 100.), 0., 1);
        tap.moved(1, (160., 100.));
        tap.moved(1, (101., 100.));
        assert_eq!(tap.up(1, (100., 100.), 200.), None, "a drag that returns");

        tap.down(1, (100., 100.), 0., 1);
        assert_eq!(tap.up(1, (100., 100.), TAP_MS + 1.), None, "a hold");

        tap.down(1, (100., 100.), 0., 1);
        tap.down(2, (300., 400.), 40., 2);
        assert_eq!(tap.up(2, (300., 400.), 80.), None, "the second finger");
        assert_eq!(tap.up(1, (100., 100.), 90.), None, "the first of two");

        tap.down(3, (50., 50.), 0., 2);
        assert_eq!(tap.up(3, (50., 50.), 60.), None, "while another finger is down");

        tap.down(4, (50., 50.), 0., 1);
        tap.cancel();
        assert_eq!(tap.up(4, (50., 50.), 60.), None, "a cancelled touch");
    }

    #[test]
    fn a_touch_that_never_ended_does_not_spoil_later_taps() {
        let mut tap = Tap::default();
        tap.down(1, (100., 100.), 0., 1);
        tap.down(2, (200., 200.), TAP_MS + 1., 1);
        assert_eq!(tap.up(2, (200., 200.), TAP_MS + 50.), Some((200., 200.)), "a new id after the press went stale");

        tap.down(3, (100., 100.), 0., 1);
        tap.down(3, (150., 150.), 100., 1);
        assert_eq!(tap.up(3, (150., 150.), 150.), Some((150., 150.)), "the same id going down again");

        tap.down(4, (100., 100.), 0., 1);
        tap.down(5, (200., 200.), TAP_MS + 1., 2);
        assert_eq!(tap.up(5, (200., 200.), TAP_MS + 50.), None, "a stale press with its finger still down");
    }

    #[test]
    fn a_sideways_swipe_switches_once_far_or_fast_enough() {
        let width = 400.;
        assert_eq!(released(Axis::Sideways, (-120., 0.), (0., 0.), width, false), Some(Swipe::Next));
        assert_eq!(released(Axis::Sideways, (120., 0.), (0., 0.), width, false), Some(Swipe::Previous));
        assert_eq!(released(Axis::Sideways, (-60., 0.), (0., 0.), width, false), None, "short and slow springs back");
        assert_eq!(released(Axis::Sideways, (-60., 0.), (-900., 0.), width, false), Some(Swipe::Next), "a fling commits");
        assert_eq!(released(Axis::Sideways, (-60., 0.), (900., 0.), width, false), None, "turned back before lifting");
        assert_eq!(released(Axis::Sideways, (-300., 0.), (0., 0.), width, true), None, "a collapsed bar does not switch");
    }

    #[test]
    fn a_swipe_from_the_page_pill_steps_through_history_and_from_the_bar_switches_tabs() {
        let (width, both) = (400., (true, true));
        assert_eq!(across(true, (60., 0.), width, both), Some(Across::Step(Step::Back)));
        assert_eq!(across(true, (-60., 0.), width, both), Some(Across::Step(Step::Forward)));
        assert_eq!(across(true, (20., 900.), width, both), Some(Across::Step(Step::Back)), "a flick steps");
        assert_eq!(across(true, (30., 0.), width, both), None, "short and slow springs back");
        assert_eq!(across(true, (20., -900.), width, both), None, "turned back before lifting");
        assert_eq!(across(true, (60., 0.), width, (false, true)), None, "nothing to go back to");
        assert_eq!(across(true, (-300., 0.), width, (true, false)), None, "nothing ahead, and no tab switch either");
        assert_eq!(across(false, (-300., 0.), width, both), Some(Across::Switch(Swipe::Next)));
        assert_eq!(across(false, (120., 0.), width, both), Some(Across::Switch(Swipe::Previous)));
        assert_eq!(across(false, (60., 0.), width, both), None, "the bar keeps its longer switch distance");
    }

    #[test]
    fn up_opens_the_overview_or_restores_and_down_collapses() {
        assert_eq!(released(Axis::Upright, (0., -60.), (0., 0.), 400., false), Some(Swipe::Overview));
        assert_eq!(released(Axis::Upright, (0., -20.), (0., -800.), 400., false), Some(Swipe::Overview));
        assert_eq!(released(Axis::Upright, (0., -20.), (0., 0.), 400., false), None);
        assert_eq!(released(Axis::Upright, (0., -60.), (0., 0.), 400., true), Some(Swipe::Restore));
        assert_eq!(released(Axis::Upright, (0., 30.), (0., 0.), 400., false), Some(Swipe::Collapse));
        assert_eq!(released(Axis::Upright, (0., 30.), (0., 0.), 400., true), None, "already collapsed");
        assert_eq!(released(Axis::Upright, (0., 12.), (0., 0.), 400., false), None);
    }

    #[test]
    fn neighbours_follow_the_shown_order_without_wrapping() {
        let order = [3, 1, 4];
        assert_eq!(neighbour(&order, Some(1), Swipe::Next), Some(4));
        assert_eq!(neighbour(&order, Some(1), Swipe::Previous), Some(3));
        assert_eq!(neighbour(&order, Some(4), Swipe::Next), None);
        assert_eq!(neighbour(&order, Some(3), Swipe::Previous), None);
        assert_eq!(neighbour(&order, None, Swipe::Next), None);
        assert_eq!(neighbour(&order, Some(9), Swipe::Next), None);
        assert_eq!(neighbour(&order, Some(1), Swipe::Overview), None);
    }

    #[test]
    fn the_bar_resists_where_no_tab_waits_and_rises_only_so_far() {
        assert_eq!(follow(-80., true), -80.);
        assert_eq!(follow(-80., false), -20.);
        assert_eq!(lift(-40.), -20.);
        assert_eq!(lift(-400.), -MAX_LIFT);
        assert_eq!(lift(30.), 0.);
    }

    #[test]
    fn the_page_follows_the_finger_with_the_previous_tab_left_and_the_next_right() {
        assert_eq!(pages(0., 400., true, true), [-400., 0., 400.]);
        assert_eq!(pages(-100., 400., true, true), [-500., -100., 300.], "the next tab comes in from the right");
        assert_eq!(pages(100., 400., true, true), [-300., 100., 500.], "the previous tab comes in from the left");
        assert_eq!(pages(-100., 400., true, false), [-425., -25., 375.], "no next tab: the page resists");
        assert_eq!(pages(100., 400., false, true), [-375., 25., 425.], "no previous tab: the page resists");
    }

    #[test]
    fn a_card_closes_when_dragged_far_or_flicked_up() {
        assert!(closes(-200., 0., 500.));
        assert!(closes(-40., -900., 500.));
        assert!(!closes(-100., 0., 500.), "below the threshold it springs back");
        assert!(!closes(80., -900., 500.), "a flick that ends below where it started keeps the tab");
    }

    #[test]
    fn the_deck_snaps_to_the_nearest_card_and_a_flick_reaches_further() {
        assert_eq!(settle_on(1.3, 0., 4), 1);
        assert_eq!(settle_on(1.3, 8., 4), 2);
        assert_eq!(settle_on(-0.8, -5., 4), 0);
        assert_eq!(settle_on(5.2, 0., 4), 3);
        assert_eq!(settle_on(0.4, 0., 0), 0);
    }

    #[test]
    fn closing_keeps_the_focus_on_the_card_that_takes_the_place() {
        assert_eq!(after_close(2, 2, 4), 2);
        assert_eq!(after_close(3, 3, 3), 2, "the last card closed: the one before it");
        assert_eq!(after_close(2, 0, 3), 1, "a card before the focus closed");
        assert_eq!(after_close(1, 3, 3), 1);
        assert_eq!(after_close(0, 0, 0), 0);
    }

    #[test]
    fn only_the_decks_own_close_keeps_its_place() {
        assert!(closed_only(&[1, 2, 3], &[1, 3], 2));
        assert!(!closed_only(&[1, 2, 3], &[1, 2, 3], 2), "nothing closed");
        assert!(!closed_only(&[1, 2, 3], &[1, 2], 2), "another tab went");
        assert!(!closed_only(&[1, 2, 3], &[1, 3, 4], 2), "a tab opened too");
        assert!(!closed_only(&[1, 2, 3], &[7, 8], 2), "another space");
        assert!(!closed_only(&[1, 3, 2], &[3, 1], 2), "reordered");
    }

    #[test]
    fn earlier_cards_cascade_behind_and_later_ones_wait_beside() {
        let step = 300.;
        assert_eq!(placed(0, step), (0., 1., 1., 0.));
        assert_eq!(placed(1, step).0, step);
        assert_eq!(placed(2, step).0, 2. * step);
        let behind: Vec<_> = (-DECK_REACH..0).map(|r| placed(r, step)).collect();
        assert!(behind.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1 && w[0].3 > w[1].3), "smaller and dimmer the further back");
        assert_eq!(placed(-DECK_REACH, step).2, 0.);
    }

    #[test]
    fn stills_keep_only_answers_asked_for_and_drop_closed_tabs() {
        let mut stills = Stills::default();
        let png = "data:image/png;base64,AAAA";
        assert!(!stills.answer(1, Some(5), Some(png)), "never asked");
        stills.ask(1, 5, false);
        assert!(!stills.answer(2, Some(5), Some(png)), "another tab's answer");
        assert!(stills.answer(1, Some(5), Some("data:text/html,<b>")), "answered, but not a PNG");
        assert_eq!(stills.get(1), None);
        stills.ask(1, 6, false);
        assert!(stills.answer(1, Some(6), Some(png)));
        assert_eq!(stills.get(1).as_deref(), Some(png));
        let kept = stills.get(1).unwrap();
        assert!(Arc::ptr_eq(&kept, &stills.get(1).unwrap()), "a read shares the kept still");
        stills.keep_only(&[2]);
        assert_eq!(stills.get(1), None);
        for key in 0..=STILLS_KEPT as u64 {
            stills.ask(key, key, false);
            stills.answer(key, Some(key), Some(png));
        }
        assert_eq!(stills.get(0), None, "the oldest goes past the limit");
        assert_eq!(stills.get(STILLS_KEPT as u64).as_deref(), Some(png));
    }

    #[test]
    fn a_closed_tab_takes_its_still_and_its_pending_answer_along() {
        let mut stills = Stills::default();
        let png = "data:image/png;base64,AAAA";
        stills.ask(1, 1, false);
        assert!(stills.answer(1, Some(1), Some(png)));
        stills.ask(1, 2, false);
        stills.ask(2, 3, false);
        assert!(stills.answer(2, Some(3), Some(png)));
        stills.forget(1);
        assert_eq!(stills.get(1), None, "a new tab that reuses the id starts without a still");
        assert!(!stills.answer(1, Some(2), Some(png)), "the closed tab's late answer is not taken");
        assert_eq!(stills.get(1), None);
        assert_eq!(stills.get(2).as_deref(), Some(png), "other tabs keep theirs");
    }

    #[test]
    fn a_new_ask_keeps_the_answer_already_on_its_way_and_an_older_one_never_replaces_a_newer() {
        let mut stills = Stills::default();
        let (first, second) = ("data:image/png;base64,AAAA", "data:image/png;base64,BBBB");
        stills.ask(1, 1, false);
        stills.ask(1, 2, false);
        assert!(stills.awaits(1, Some(1)), "the page shown before the second ask is still wanted");
        assert!(stills.answer(1, Some(1), Some(first)));
        assert_eq!(stills.get(1).as_deref(), Some(first));
        assert!(stills.answer(1, Some(2), Some(second)));
        assert_eq!(stills.get(1).as_deref(), Some(second));
        stills.ask(1, 3, false);
        stills.ask(1, 4, false);
        assert!(stills.answer(1, Some(4), Some(second)));
        assert!(!stills.answer(1, Some(3), Some(first)), "an older picture arriving late");
        assert_eq!(stills.get(1).as_deref(), Some(second));
        for seq in 10..30 {
            stills.ask(1, seq, false);
        }
        assert!(!stills.awaits(1, Some(10)), "unanswered asks are not kept without end");
        assert!(stills.awaits(1, Some(29)));
    }

    #[test]
    fn a_failed_capture_leaves_the_one_before_it_wanted() {
        let mut stills = Stills::default();
        let png = "data:image/png;base64,AAAA";
        stills.ask(1, 1, false);
        stills.ask(1, 2, false);
        assert!(stills.answer(1, Some(2), None));
        assert!(stills.answer(1, Some(1), Some(png)), "the earlier picture still counts");
        assert_eq!(stills.get(1).as_deref(), Some(png));
    }

    #[test]
    fn only_the_latest_wait_for_the_shown_tab_takes_a_still() {
        let mut wait = StillWait::default();
        let first = wait.wait(1, Some(1)).unwrap();
        assert_eq!(wait.wait(2, Some(1)), None, "a tab loading out of sight does not wait");
        assert!(wait.due(1, first, Some(1)), "and leaves the shown tab's wait alone");
        assert!(!wait.due(1, first, Some(1)), "taken once");
        let older = wait.wait(1, Some(1)).unwrap();
        let newer = wait.wait(1, Some(1)).unwrap();
        assert!(!wait.due(1, older, Some(1)), "a newer wait replaces it");
        assert!(!wait.due(1, newer, Some(2)), "the tab is no longer shown");
    }

    #[test]
    fn a_private_tab_is_never_asked_and_keeps_no_still() {
        let mut stills = Stills::default();
        let png = "data:image/png;base64,AAAA";
        assert!(!stills.ask(1, 1, true));
        assert!(!stills.awaits(1, Some(1)));
        assert!(!stills.answer(1, Some(1), Some(png)), "an answer nobody asked for is dropped");
        assert_eq!(stills.get(1), None);
        assert!(stills.ask(2, 2, false));
        assert!(stills.awaits(2, Some(2)));
        assert!(stills.answer(2, Some(2), Some(png)));
        assert!(!stills.ask(2, 3, true), "a tab seen in a private space drops what it had");
        assert_eq!(stills.get(2), None);
    }

    #[test]
    fn a_still_is_bounded_to_twice_the_page_area() {
        assert_eq!(still_bound(390., 664.5), (780, 1329));
        assert_eq!(still_bound(0., -4.), (2, 2));
    }

    #[test]
    fn reading_on_tucks_the_bar_and_a_little_scroll_up_brings_it_back() {
        let mut follow = Follow::<u8>::default();
        let mut tucked = false;
        let mut to = |follow: &mut Follow<u8>, y: f32| {
            let flip = follow.scrolled(y, false, tucked);
            if let Some(t) = flip {
                tucked = t;
            }
            flip
        };
        assert_eq!(to(&mut follow, 0.), None, "at the top and shown");
        assert_eq!(to(&mut follow, 20.), None, "inside the dead zone");
        assert_eq!(to(&mut follow, 10.), None, "jitter does nothing");
        assert_eq!(to(&mut follow, 10. + TUCK), Some(true), "read on past the dead zone from where it turned");
        assert_eq!(to(&mut follow, 400.), None, "stays tucked");
        assert_eq!(to(&mut follow, 400. - REVEAL + 1.), None, "too little back");
        assert_eq!(to(&mut follow, 400. - REVEAL), Some(false), "a little up shows it");
        assert_eq!(to(&mut follow, 300.), None, "stays shown going up");
        assert_eq!(to(&mut follow, 300. + TUCK - 1.), None);
        assert_eq!(to(&mut follow, 300. + TUCK), Some(true));
        assert_eq!(to(&mut follow, -30.), Some(false), "the top, even bouncing past it, shows it");
        assert_eq!(to(&mut follow, AT_TOP), None);
        assert_eq!(to(&mut follow, 200.), Some(true));
        assert_eq!(follow.scrolled(900., true, true), Some(false), "the end of the page shows it");
        assert_eq!(follow.scrolled(880., false, false), None, "the taller bar pulling the page back does not tuck it");
    }

    #[test]
    fn a_load_a_switch_the_keyboard_or_a_cover_brings_the_bar_back() {
        let page = Scene { tab: Some(1), loading: false, typing: false, covered: false };
        let mut follow = Follow::default();
        assert!(follow.seen(page), "the first tab");
        assert!(!follow.seen(page), "nothing changed");
        assert!(follow.seen(Scene { loading: true, ..page }), "a load");
        assert!(!follow.seen(Scene { loading: true, ..page }), "still the same load");
        assert!(!follow.seen(page), "a load ending keeps it as it is");
        assert!(follow.seen(Scene { tab: Some(2), ..page }), "another tab");
        assert!(follow.seen(Scene { tab: Some(2), typing: true, ..page }), "the keyboard");
        assert_eq!(follow.scrolled(500., false, false), None, "no tucking while typing");
        assert!(follow.seen(Scene { tab: Some(2), covered: true, ..page }), "a menu or the deck");
        assert_eq!(follow.scrolled(500., false, false), None, "no tucking under a menu");
        assert!(!follow.seen(Scene { tab: Some(2), ..page }));
        assert_eq!(follow.scrolled(500., false, false), None, "a scroll after a reveal starts afresh");
        assert_eq!(follow.scrolled(500. + TUCK, false, false), Some(true));
        follow.folded();
        assert_eq!(follow.scrolled(520., false, false), None, "the user's own swipe up starts afresh too");
    }

    #[test]
    fn only_a_drag_and_the_fling_after_it_count_as_the_users_scroll() {
        assert!(by_user(true, true, 0, 900), "dragging the page");
        assert!(by_user(true, false, 16, 16), "its fling, frame after frame");
        assert!(!by_user(true, false, 300, FLING_GAP_MS + 1), "the fling ended: a script's scroll after it");
        assert!(!by_user(true, false, FLING_MS + 1, 16), "a page scrolling itself every frame after a drag");
        assert!(!by_user(false, true, 0, 0), "a tap that jumps to a fragment");
        assert!(!by_user(false, false, 0, 0), "find in page or a page's own scrolling");
    }

    #[test]
    fn scroll_reports_are_throttled_but_reaching_the_top_always_counts() {
        assert!(scroll_due(None, 0, (300., false)), "the first one");
        assert!(!scroll_due(Some((300., false)), 16, (340., false)), "within one interval");
        assert!(scroll_due(Some((300., false)), SCROLL_EVERY_MS, (340., false)));
        assert!(!scroll_due(Some((300., false)), SCROLL_EVERY_MS, (300., false)), "nothing moved");
        assert!(scroll_due(Some((300., false)), 16, (0., false)), "the top, at once");
        assert!(!scroll_due(Some((0., false)), 16, (-3., false)), "already at the top");
        assert!(scroll_due(Some((300., false)), 16, (340., true)), "the end, at once");
        assert!(!scroll_due(Some((340., true)), 16, (360., true)), "already at the end");
    }
}
