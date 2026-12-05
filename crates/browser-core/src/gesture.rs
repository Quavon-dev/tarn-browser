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

pub fn lift(dy: f32) -> f32 {
    (dy * 0.5).clamp(-MAX_LIFT, 0.)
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
const PROJECTION: f32 = 0.12;
const PNG: &str = "data:image/png;base64,";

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

impl<K: Copy + PartialEq> Stills<K> {
    pub fn ask(&mut self, key: K, seq: u64) {
        self.asked.retain(|(k, _)| *k != key);
        self.asked.push((key, seq));
    }

    pub fn answer(&mut self, key: K, seq: Option<u64>, png: Option<&str>) -> bool {
        let Some(ix) = self.asked.iter().position(|a| Some(*a) == seq.map(|s| (key, s))) else { return false };
        self.asked.remove(ix);
        if let Some(png) = png.filter(|p| p.starts_with(PNG) && p.len() > PNG.len()) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
        stills.ask(1, 5);
        assert!(!stills.answer(2, Some(5), Some(png)), "another tab's answer");
        assert!(stills.answer(1, Some(5), Some("data:text/html,<b>")), "answered, but not a PNG");
        assert_eq!(stills.get(1), None);
        stills.ask(1, 6);
        assert!(stills.answer(1, Some(6), Some(png)));
        assert_eq!(stills.get(1).as_deref(), Some(png));
        let kept = stills.get(1).unwrap();
        assert!(Arc::ptr_eq(&kept, &stills.get(1).unwrap()), "a read shares the kept still");
        stills.keep_only(&[2]);
        assert_eq!(stills.get(1), None);
        for key in 0..=STILLS_KEPT as u64 {
            stills.ask(key, key);
            stills.answer(key, Some(key), Some(png));
        }
        assert_eq!(stills.get(0), None, "the oldest goes past the limit");
        assert_eq!(stills.get(STILLS_KEPT as u64).as_deref(), Some(png));
    }
}
