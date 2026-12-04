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

    pub fn forget(&mut self, key: K) {
        self.kept.retain(|(k, _)| *k != key);
        self.asked.retain(|(k, _)| *k != key);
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

    #[test]
    fn a_closed_tab_takes_its_still_and_its_pending_answer_along() {
        let mut stills = Stills::default();
        let png = "data:image/png;base64,AAAA";
        stills.ask(1, 1);
        assert!(stills.answer(1, Some(1), Some(png)));
        stills.ask(1, 2);
        stills.ask(2, 3);
        assert!(stills.answer(2, Some(3), Some(png)));
        stills.forget(1);
        assert_eq!(stills.get(1), None, "a new tab that reuses the id starts without a still");
        assert!(!stills.answer(1, Some(2), Some(png)), "the closed tab's late answer is not taken");
        assert_eq!(stills.get(1), None);
        assert_eq!(stills.get(2).as_deref(), Some(png), "other tabs keep theirs");
    }
}
