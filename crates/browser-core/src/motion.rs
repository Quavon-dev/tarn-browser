// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Motion shared by every shell: how long a change of state takes, the curves it follows, and
//! `Tween`, which carries a change on from where it is when the next one arrives.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A colour or opacity change under the pointer: hover, press, focus.
pub const HOVER_IN: Duration = Duration::from_millis(90);
pub const HOVER_OUT: Duration = Duration::from_millis(160);
/// A highlight or knob moving to its new place: the selected tab, a segment, a switch.
pub const SLIDE_TO: Duration = Duration::from_millis(200);
/// Something opening or closing in place: a folder, a group, a panel.
pub const GROW: Duration = Duration::from_millis(240);
/// A pop-up, a row or a card coming in, a fade, and anything leaving.
pub const POP: Duration = Duration::from_millis(160);
pub const FADE: Duration = Duration::from_millis(130);
pub const EXIT: Duration = Duration::from_millis(110);
/// A panel, the sidebar or a pane sliding to its place.
pub const SLIDE: Duration = Duration::from_millis(280);
/// A tab row coming in from `SWEEP` points to the side, and going.
pub const TAB_IN: Duration = Duration::from_millis(340);
pub const TAB_OUT: Duration = Duration::from_millis(220);
pub const SWEEP: f32 = 14.;
/// How far a new tile rises.
pub const TILE_RISE: f32 = 8.;
/// The wait between rows of a list that come in one after another.
pub const STAGGER: Duration = Duration::from_millis(22);
/// A press deepening under the pointer.
pub const PRESS: Duration = Duration::from_millis(40);
pub const PRESS_SCALE: f32 = 0.97;
/// One turn of a spinner, and how long Reload's arrow turns at least.
pub const SPIN_TURN: Duration = Duration::from_millis(900);
pub const RELOAD_SPIN: Duration = Duration::from_millis(600);
/// A pop-up, toast or card springing into place, rising `POPUP_TRAVEL` points.
pub const SETTLE: Duration = Duration::from_millis(300);
pub const POPUP_TRAVEL: f32 = 6.;
/// A count rolling through the numbers between to its new value.
pub const ROLL: Duration = Duration::from_millis(420);
/// How long a check mark stands in for a button's glyph after its action worked.
pub const CONFIRM: Duration = Duration::from_millis(1200);

/// A critically damped spring, rescaled so it ends exactly at 1.
pub fn spring(t: f32) -> f32 {
    let curve = |t: f32| 1. - (1. + 9. * t) * (-9. * t).exp();
    (curve(t.clamp(0., 1.)) / curve(1.)).clamp(0., 1.)
}

pub fn press_scale(held: f32, reduced: bool) -> f32 {
    if reduced { 1. } else { 1. - (1. - PRESS_SCALE) * held.clamp(0., 1.) }
}

/// A spring that overshoots a little before it settles at 1.
pub fn bounce(t: f32) -> f32 {
    let (zeta, omega) = (0.62_f32, 11.5_f32);
    let damped = omega * (1. - zeta * zeta).sqrt();
    let curve = |t: f32| 1. - (-zeta * omega * t).exp() * ((damped * t).cos() + zeta * omega / damped * (damped * t).sin());
    if t >= 1. { 1. } else { curve(t.max(0.)) / curve(1.) }
}

/// A pop-up's arrival at progress `t`: its opacity, on a curve that does not overshoot, and the share
/// of its travel still ahead, which swings a little past zero before it settles.
pub fn arrive(t: f32) -> (f32, f32) {
    const SHOWN_BY: f32 = 0.45;
    (spring((t / SHOWN_BY).clamp(0., 1.)), 1. - bounce(t))
}

/// A value on its way to a target. A new target starts from wherever the value is, so a change
/// that arrives halfway turns back smoothly instead of jumping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Tween {
    /// A tween resting at `value`.
    pub fn at(value: f32, now: Instant) -> Self {
        Self { from: value, to: value, start: now, duration: Duration::ZERO }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    fn progress(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.;
        }
        (now.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32()).min(1.)
    }

    pub fn value(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * spring(self.progress(now))
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.progress(now) >= 1.
    }

    /// Heads for `to` over `duration` from the value at `now`; a zero duration jumps there, as
    /// reduced motion asks. The same target again changes nothing.
    pub fn retarget(&mut self, to: f32, duration: Duration, now: Instant) {
        if to == self.to {
            if duration.is_zero() {
                *self = Self::at(to, now);
            }
            return;
        }
        let from = if duration.is_zero() { to } else { self.value(now) };
        *self = Self { from, to, start: now, duration };
    }
}

/// The whole number a rolling count shows at `value`.
pub fn rolled(value: f32) -> u64 {
    value.round().max(0.) as u64
}

/// Eases `tween` toward `target`, a share done, and returns the share to show: a rise eases over
/// `duration`, a fall (a new transfer) jumps there, so the bar never runs backwards.
pub fn eased_progress(tween: &mut Tween, target: f32, duration: Duration, now: Instant) -> f32 {
    let back = target < tween.value(now);
    tween.retarget(target, if back { Duration::ZERO } else { duration }, now);
    tween.value(now)
}

/// Rows that change place after a re-sort (Tidy, its Undo) glide from where they were to where
/// they are. Each row reports where it was laid out every frame; while armed, a row laid out
/// somewhere new starts from its old place and the offset to draw it at runs down to nothing.
#[derive(Default)]
pub struct Reflow {
    at: HashMap<u64, ((f32, f32), Instant)>,
    moving: HashMap<u64, ((f32, f32), Instant)>,
    appearing: HashMap<u64, Instant>,
    /// When the newest row was drawn; rows drawn well before it were off screen.
    newest: Option<Instant>,
    /// Places seen before this are stale for the current re-sort.
    cutoff: Option<Instant>,
    armed_until: Option<Instant>,
}

/// Where and how to draw a row in a re-sort: offset from its laid-out place, its opacity, and
/// whether it still changes.
#[derive(Debug, PartialEq)]
pub struct Placed {
    pub offset: (f32, f32),
    /// No earlier place counts for it: inside a gliding card it travels with the card.
    pub fresh: bool,
    pub opacity: f32,
    pub moving: bool,
}

impl Reflow {
    /// Rows laid out in a new place within `REFLOW_ARM` of `now` glide there.
    pub fn arm(&mut self, now: Instant) {
        self.cutoff = self.newest.and_then(|newest| newest.checked_sub(REFLOW_STALE));
        // Rows of tabs long closed or out of sight are forgotten, measured from the last frame so
        // an idle window keeps its rows, and finished glides go.
        let newest = self.newest.unwrap_or(now);
        self.at.retain(|_, (_, seen)| newest.saturating_duration_since(*seen) < REFLOW_FORGET);
        self.moving.retain(|_, (_, since)| now.saturating_duration_since(*since) < REFLOW);
        self.appearing.retain(|_, since| now.saturating_duration_since(*since) < REFLOW);
        self.armed_until = Some(now + REFLOW_ARM);
    }

    /// Notes that `key` was laid out `at`. One new in a re-sort fades in when `fade_in`; a card
    /// whose rows glide into it would hide them, so it passes false.
    pub fn place(&mut self, key: u64, at: (f32, f32), fade_in: bool, now: Instant) -> Placed {
        let eased = |since: Instant| {
            let t = (now.saturating_duration_since(since).as_secs_f32() / REFLOW.as_secs_f32()).clamp(0., 1.);
            // Eased in and out, so a row is seen travelling rather than jumping most of the way.
            if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
        };
        let offset = |start: (f32, f32), since: Instant| {
            let left = 1. - eased(since);
            (start.0 * left, start.1 * left)
        };
        let current = self.moving.get(&key).map_or((0., 0.), |(start, since)| offset(*start, *since));
        // A place not drawn in the last frames before the re-sort (scrolled away, in a closed group) is stale:
        // the row shows at its new place without gliding or fading in.
        let seen = self.at.insert(key, (at, now));
        let before = seen.filter(|(_, seen)| self.cutoff.is_none_or(|cutoff| *seen >= cutoff)).map(|(at, _)| at);
        self.newest = Some(now);
        let armed = self.armed_until.is_some_and(|until| now < until);
        match before {
            Some(before) if armed && ((before.0 - at.0).abs() > 0.5 || (before.1 - at.1).abs() > 0.5) => {
                self.moving.insert(key, ((before.0 - at.0 + current.0, before.1 - at.1 + current.1), now));
            }
            None if armed && fade_in && seen.is_none() => {
                self.appearing.insert(key, now);
            }
            _ => {}
        }
        let opacity = match self.appearing.get(&key) {
            Some(since) if now.saturating_duration_since(*since) < REFLOW => Some(eased(*since)),
            _ => {
                self.appearing.remove(&key);
                None
            }
        };
        let offset = match self.moving.get(&key) {
            Some((start, since)) if now.saturating_duration_since(*since) < REFLOW => Some(offset(*start, *since)),
            _ => {
                self.moving.remove(&key);
                None
            }
        };
        Placed { offset: offset.unwrap_or((0., 0.)), fresh: before.is_none(), opacity: opacity.unwrap_or(1.), moving: offset.is_some() || opacity.is_some() }
    }
}

/// How long a row glides to its new place after a re-sort.
pub const REFLOW: Duration = Duration::from_millis(420);
/// How long a row's place is kept without the row being drawn.
const REFLOW_FORGET: Duration = Duration::from_secs(600);
/// How much older than the last frame before a re-sort a row's place may be and still count.
const REFLOW_STALE: Duration = Duration::from_millis(100);
/// How long after a re-sort a row's new place still counts as part of it.
const REFLOW_ARM: Duration = Duration::from_millis(250);

/// Tracks a state such as "no matches" so its feedback plays once each time the state begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Onset(bool);

impl Onset {
    /// Records `now` and says whether the state has just begun.
    pub fn turned_on(&mut self, now: bool) -> bool {
        let before = std::mem::replace(&mut self.0, now);
        now && !before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_miss_after_a_match_shakes_again() {
        let mut miss = Onset::default();
        let seen: Vec<bool> = [true, true, false, true, false, false, true].iter().map(|&now| miss.turned_on(now)).collect();
        assert_eq!(seen, [true, false, false, true, false, false, true]);
    }

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn curves_run_from_zero_to_one() {
        assert_eq!((spring(0.), spring(1.), bounce(0.), bounce(1.)), (0., 1., 0., 1.));
        let samples: Vec<f32> = (0..=20).map(|i| spring(i as f32 / 20.)).collect();
        assert!(samples.windows(2).all(|w| w[0] <= w[1]));
        assert!(spring(0.5) > 0.9, "settles early like an ease-out");
        assert!((bounce(0.97) - 1.).abs() < 0.01, "settled by the end");
        let peak = (0..=100).map(|i| bounce(i as f32 / 100.)).fold(0., f32::max);
        assert!((1.03..1.12).contains(&peak), "{peak}");
    }

    #[test]
    fn an_arrival_overshoots_in_place_but_not_in_opacity() {
        let frames: Vec<(f32, f32)> = (0..=100).map(|i| arrive(i as f32 / 100.)).collect();
        assert_eq!((frames[0], frames[100]), ((0., 1.), (1., 0.)));
        assert!(frames.windows(2).all(|w| w[0].0 <= w[1].0 && w[1].0 <= 1.));
        assert!(frames.iter().any(|f| f.1 < 0.), "it swings past its place");
    }

    #[test]
    fn a_press_shrinks_a_little_unless_motion_is_reduced() {
        assert_eq!((press_scale(0., false), press_scale(1., false)), (1., PRESS_SCALE));
        assert!((0.95..1.).contains(&PRESS_SCALE));
        assert!((press_scale(0.5, false) - (1. + PRESS_SCALE) / 2.).abs() < 1e-6);
        assert_eq!((press_scale(1., true), press_scale(2., false), press_scale(-1., false)), (1., PRESS_SCALE, 1.));
    }

    #[test]
    fn a_retarget_midway_starts_from_the_current_value() {
        let t0 = Instant::now();
        let mut t = Tween::at(0., t0);
        t.retarget(1., MS(200), t0);
        let mid = t0 + MS(60);
        let there = t.value(mid);
        assert!(there > 0.2 && there < 1.);
        t.retarget(0., MS(200), mid);
        assert!((t.value(mid) - there).abs() < 1e-6, "no jump when it turns round");
        assert!(t.value(mid + MS(30)) < there);
        assert_eq!(t.value(mid + MS(200)), 0.);
    }

    #[test]
    fn a_settled_tween_reports_its_target() {
        let t0 = Instant::now();
        let mut t = Tween::at(2., t0);
        assert!(t.settled(t0));
        t.retarget(5., MS(100), t0);
        assert!(!t.settled(t0 + MS(50)));
        assert!(t.settled(t0 + MS(100)) && t.value(t0 + MS(100)) == 5.);
        t.retarget(5., MS(100), t0 + MS(300));
        assert!(t.settled(t0 + MS(300)), "the same target again starts nothing");
    }

    #[test]
    fn reduced_motion_jumps_to_the_target() {
        let t0 = Instant::now();
        let mut t = Tween::at(0., t0);
        t.retarget(1., MS(200), t0);
        t.retarget(1., Duration::ZERO, t0 + MS(10));
        assert_eq!(t.value(t0 + MS(10)), 1.);
        t.retarget(0., Duration::ZERO, t0 + MS(10));
        assert!(t.settled(t0 + MS(10)) && t.value(t0 + MS(10)) == 0.);
    }

    #[test]
    fn progress_eases_forward_and_never_runs_back() {
        let t0 = Instant::now();
        let mut t = Tween::at(0.2, t0);
        assert_eq!(eased_progress(&mut t, 0.6, MS(200), t0), 0.2);
        let mid = t.value(t0 + MS(50));
        assert!(mid > 0.2 && mid < 0.6);
        let samples: Vec<f32> = (0..=20).map(|i| eased_progress(&mut t, 0.6, MS(200), t0 + MS(i * 10))).collect();
        assert!(samples.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(eased_progress(&mut t, 0.1, MS(200), t0 + MS(300)), 0.1, "a new transfer starts low at once");
        assert_eq!(eased_progress(&mut t, 0.9, Duration::ZERO, t0 + MS(300)), 0.9, "reduced motion jumps");
    }

    #[test]
    fn a_row_glides_from_its_old_place_only_after_a_resort() {
        let t0 = Instant::now();
        let mut r = Reflow::default();
        assert!(!r.place(1, (0., 100.), true, t0).moving, "first seen: no motion");
        assert!(!r.place(1, (0., 140.), true, t0 + MS(10)).moving, "moved without a re-sort, as on scroll: no motion");
        r.arm(t0 + MS(20));
        assert_eq!(r.place(1, (0., 40.), true, t0 + MS(30)), Placed { offset: (0., 100.), fresh: false, opacity: 1., moving: true }, "starts at its old place");
        let mid = r.place(1, (0., 40.), true, t0 + MS(230)).offset;
        assert!(mid.1 > 0. && mid.1 < 100.);
        assert!(!r.place(1, (0., 40.), true, t0 + MS(30) + REFLOW).moving, "settles");
        assert!(!r.place(1, (0., 90.), true, t0 + MS(30) + REFLOW + MS(10)).moving, "the arming has run out");
        let new = r.place(2, (0., 0.), true, t0 + MS(30) + REFLOW + MS(20));
        assert_eq!(new.opacity, 1., "a row new outside a re-sort shows at once");
        r.arm(t0 + MS(1000));
        assert_eq!(r.place(3, (0., 0.), true, t0 + MS(1001)).opacity, 0., "one new in a re-sort fades in");
        assert_eq!(r.place(3, (0., 0.), true, t0 + MS(1001) + REFLOW).opacity, 1.);
        assert_eq!(r.place(4, (0., 0.), false, t0 + MS(1002)).opacity, 1., "a card that holds gliding rows shows at once");
    }

    #[test]
    fn a_row_moved_again_midway_turns_from_where_it_is() {
        let t0 = Instant::now();
        let mut r = Reflow::default();
        r.place(7, (0., 0.), true, t0);
        r.arm(t0);
        r.place(7, (0., 100.), true, t0 + MS(1));
        let mid = r.place(7, (0., 100.), true, t0 + MS(160)).offset;
        r.arm(t0 + MS(160));
        let turned = r.place(7, (0., 0.), true, t0 + MS(161));
        assert!(turned.moving && (turned.offset.1 - (100. + mid.1)).abs() < 2., "drawn where it was: {turned:?} vs {mid:?}");
    }

    #[test]
    fn a_place_older_than_the_last_frame_before_the_resort_does_not_glide() {
        let t0 = Instant::now();
        let mut r = Reflow::default();
        r.place(5, (0., 900.), true, t0);
        r.place(6, (0., 100.), true, t0 + MS(3000));
        r.arm(t0 + MS(5000));
        assert!(!r.place(5, (0., 40.), true, t0 + MS(5010)).moving, "scrolled away before the last frame");
        assert!(r.place(6, (0., 40.), true, t0 + MS(5010)).moving, "on screen in the last frame, however long the window was idle");
    }

    #[test]
    fn an_idle_window_keeps_its_rows_for_the_next_resort() {
        let t0 = Instant::now();
        let mut r = Reflow::default();
        r.place(8, (0., 300.), true, t0);
        r.arm(t0 + Duration::from_secs(3600));
        let placed = r.place(8, (0., 20.), true, t0 + Duration::from_secs(3600) + MS(10));
        assert!(placed.moving && placed.opacity == 1. && !placed.fresh, "glides after an hour idle: {placed:?}");
    }
}
