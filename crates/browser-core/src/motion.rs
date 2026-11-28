//! Motion shared by every shell: how long a change of state takes, the curves it follows, and
//! `Tween` and `Presence`, which carry a change on from where it is when the next one arrives.

use std::time::{Duration, Instant};

/// A colour or opacity change under the pointer: hover, press, focus.
pub const HOVER_IN: Duration = Duration::from_millis(90);
pub const HOVER_OUT: Duration = Duration::from_millis(160);
/// A highlight or knob moving to its new place: the selected tab, a segment, a switch.
pub const SLIDE_TO: Duration = Duration::from_millis(200);
/// Something opening or closing in place: a folder, a group, a panel.
pub const GROW: Duration = Duration::from_millis(240);
/// Something arriving or leaving: a tab, a pop-up, a toast.
pub const ENTER: Duration = Duration::from_millis(170);
pub const LEAVE: Duration = Duration::from_millis(120);

/// A critically damped spring, rescaled so it ends exactly at 1.
pub fn spring(t: f32) -> f32 {
    let curve = |t: f32| 1. - (1. + 9. * t) * (-9. * t).exp();
    (curve(t.clamp(0., 1.)) / curve(1.)).clamp(0., 1.)
}

/// A spring that overshoots a little before it settles at 1.
pub fn bounce(t: f32) -> f32 {
    let (zeta, omega) = (0.62_f32, 11.5_f32);
    let damped = omega * (1. - zeta * zeta).sqrt();
    let curve = |t: f32| 1. - (-zeta * omega * t).exp() * ((damped * t).cos() + zeta * omega / damped * (damped * t).sin());
    if t >= 1. { 1. } else { curve(t.max(0.)) / curve(1.) }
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

/// Which items are arriving, shown or leaving: an item that goes stays drawn while it leaves, and
/// one that comes back while leaving turns round from where it was.
#[derive(Clone, Debug, Default)]
pub struct Presence<K> {
    items: Vec<(K, Tween)>,
}

impl<K: PartialEq + Clone> Presence<K> {
    /// Notes the items present now. New ones enter from 0 unless `first` (the first look, which
    /// shows what is already there at once); gone ones leave towards 0. Zero durations jump.
    pub fn update(&mut self, present: &[K], enter: Duration, leave: Duration, now: Instant) {
        let first = self.items.is_empty();
        self.items.retain(|(_, t)| !(t.target() == 0. && t.settled(now)));
        for (key, tween) in &mut self.items {
            if present.contains(key) {
                tween.retarget(1., enter, now);
            } else {
                tween.retarget(0., leave, now);
            }
        }
        for key in present {
            if !self.items.iter().any(|(k, _)| k == key) {
                let mut tween = Tween::at(if first { 1. } else { 0. }, now);
                tween.retarget(1., enter, now);
                self.items.push((key.clone(), tween));
            }
        }
    }

    /// How far `key` is shown, 0 to 1; `None` once it has left.
    pub fn shown(&self, key: &K, now: Instant) -> Option<f32> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, t)| t.value(now))
    }

    /// The items still leaving, with how far each is still shown.
    pub fn leaving(&self, now: Instant) -> impl Iterator<Item = (&K, f32)> {
        self.items.iter().filter(move |(_, t)| t.target() == 0. && !t.settled(now)).map(move |(k, t)| (k, t.value(now)))
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.items.iter().all(|(_, t)| t.settled(now))
    }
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
        let peak = (0..=100).map(|i| bounce(i as f32 / 100.)).fold(0., f32::max);
        assert!((1.03..1.12).contains(&peak), "{peak}");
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
    fn a_key_readded_while_leaving_turns_round_instead_of_popping() {
        let t0 = Instant::now();
        let mut p = Presence::default();
        p.update(&["a", "b"], MS(100), MS(100), t0);
        assert_eq!(p.shown(&"a", t0), Some(1.), "what is there at first shows at once");
        p.update(&["a"], MS(100), MS(100), t0);
        let mid = t0 + MS(30);
        let leaving = p.shown(&"b", mid).unwrap();
        assert!(leaving < 1. && leaving > 0.);
        assert_eq!(p.leaving(mid).map(|(k, _)| *k).collect::<Vec<_>>(), ["b"]);
        p.update(&["a", "b"], MS(100), MS(100), mid);
        assert!((p.shown(&"b", mid).unwrap() - leaving).abs() < 1e-6);
        assert_eq!(p.shown(&"b", mid + MS(100)), Some(1.));
    }

    #[test]
    fn presence_drops_a_key_once_it_has_left_and_new_keys_enter() {
        let t0 = Instant::now();
        let mut p = Presence::default();
        p.update(&[1], MS(100), MS(50), t0);
        p.update(&[1, 2], MS(100), MS(50), t0);
        assert_eq!(p.shown(&2, t0), Some(0.));
        p.update(&[2], MS(100), MS(50), t0 + MS(100));
        p.update(&[2], MS(100), MS(50), t0 + MS(200));
        assert_eq!(p.shown(&1, t0 + MS(200)), None);
        assert!(p.settled(t0 + MS(200)));
    }
}
