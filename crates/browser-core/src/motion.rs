//! Motion shared by every shell: how long a change of state takes, the curves it follows, and
//! `Tween`, which carries a change on from where it is when the next one arrives.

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

/// A whole number on its way to a new count, shown through the numbers between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Counter(Tween);

impl Counter {
    pub fn at(n: u64, now: Instant) -> Self {
        Self(Tween::at(n as f32, now))
    }

    /// Rolls to `n` over `duration`; a zero duration jumps there, as reduced motion asks.
    pub fn set(&mut self, n: u64, duration: Duration, now: Instant) {
        self.0.retarget(n as f32, duration, now);
    }

    pub fn shown(&self, now: Instant) -> u64 {
        rolled(self.0.value(now))
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.0.settled(now)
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_counter_rolls_through_the_numbers_between() {
        let t0 = Instant::now();
        let mut c = Counter::at(3, t0);
        c.set(13, ROLL, t0);
        assert_eq!(c.shown(t0), 3);
        let mid = c.shown(t0 + ROLL / 4);
        assert!(mid > 3 && mid < 13, "{mid}");
        assert!(c.settled(t0 + ROLL) && c.shown(t0 + ROLL) == 13);
        c.set(20, Duration::ZERO, t0 + ROLL);
        assert_eq!(c.shown(t0 + ROLL), 20, "reduced motion jumps");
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
}
