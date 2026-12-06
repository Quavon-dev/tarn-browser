// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Motion shared by every shell: how long a change of state takes, the curves it follows, and
//! `Tween`, which carries a change on from where it is when the next one arrives.

pub mod migrate;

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
/// How far a Library page comes in from the side it was turned to, springing over `SETTLE`.
pub const PAGE_SHIFT: f32 = 14.;
/// A count rolling through the numbers between to its new value.
pub const ROLL: Duration = Duration::from_millis(420);
/// How long a check mark stands in for a button's glyph after its action worked.
pub const CONFIRM: Duration = Duration::from_millis(1200);

/// A highlight or pill travelling to another control.
pub const GLIDE: Duration = Duration::from_millis(420);
/// How long the trailing edge of a gliding pill follows the leading one, so it stretches toward
/// where it goes and then settles.
pub const EDGE_LAG: Duration = Duration::from_millis(45);
/// How long the pointer may cross the gap between two rows before their hover highlight goes.
pub const ROW_GAP: Duration = Duration::from_millis(80);
/// How far a held switch knob stretches toward the side it will move to.
pub const KNOB_STRETCH: f32 = 4.;
/// Toasts drawn in a stack, the newest in front; older ones peek out `STACK_PEEK` points above it,
/// each `STACK_SHRINK` smaller and `STACK_DIM` fainter, and are `STACK_GAP` apart when spread.
pub const STACK_SHOWN: usize = 3;
pub const STACK_PEEK: f32 = 9.;
pub const STACK_SHRINK: f32 = 0.05;
pub const STACK_DIM: f32 = 0.18;
pub const STACK_GAP: f32 = 8.;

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

/// The smallest a pop-up starts as it grows out of a control smaller than it, so it reads as
/// growing rather than appearing from a dot.
pub const GROW_FLOOR: f32 = 0.2;

/// How long after a press a pop-up that opens still grows out of where it was pressed.
pub const PRESS_FRESH: Duration = Duration::from_millis(1000);

/// Where something that opens starts and an exit ends, as a move and a scale about its own centre
/// away from where it rests. `IN_PLACE` is no move at all, for Reduce Motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Origin {
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
}

impl Origin {
    pub const IN_PLACE: Origin = Origin { dx: 0., dy: 0., scale: 1. };

    /// A pop-up, menu or card at `shown` that grows out of the control at `control`, both as
    /// `[x, y, width, height]` on the same screen: it starts centred on the control, about its size.
    pub fn control(control: [f32; 4], shown: [f32; 4]) -> Self {
        let centre = |r: [f32; 4]| (r[0] + r[2] / 2., r[1] + r[3] / 2.);
        let ((cx, cy), (sx, sy)) = (centre(control), centre(shown));
        let fit = |c: f32, s: f32| if s > 0. { c / s } else { 1. };
        let scale = fit(control[2], shown[2]).max(fit(control[3], shown[3])).clamp(GROW_FLOOR, 1.);
        Origin { dx: cx - sx, dy: cy - sy, scale }
    }

    /// A new tab or the address field it opens, at `shown`, coming up from the bottom edge of a
    /// screen `height` tall.
    pub fn bottom(shown: [f32; 4], height: f32) -> Self {
        Origin { dx: 0., dy: (height - shown[1]).max(0.), scale: 1. }
    }

    pub fn or_in_place(self, reduced: bool) -> Self {
        if reduced { Origin::IN_PLACE } else { self }
    }

    /// The move, scale and opacity at progress `t` of an entry: from the origin to rest, landing with
    /// `arrive`'s small swing. An exit plays the same frames backwards.
    pub fn entering(self, t: f32) -> (f32, f32, f32, f32) {
        let (shown, ahead) = arrive(t);
        (self.dx * ahead, self.dy * ahead, self.scale * ahead + (1. - ahead), if self == Origin::IN_PLACE { 1. } else { shown })
    }

    /// The frames of an exit at progress `t`: the entry reversed, without its swing, so it ends at the origin.
    pub fn leaving(self, t: f32) -> (f32, f32, f32, f32) {
        let ahead = spring(t);
        (self.dx * ahead, self.dy * ahead, self.scale * ahead + (1. - ahead), if self == Origin::IN_PLACE { 1. } else { 1. - ahead })
    }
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

    /// Moves the target to `to` without starting over: a settled tween is there at once, and one
    /// still on its way keeps its pace and ends at `to`.
    pub fn follow(&mut self, to: f32) {
        self.to = to;
    }
}

/// One axis of a pill gliding to a new place, such as a segment's thumb or the selected tab's
/// highlight: the edge in the direction of travel leads and the other follows `EDGE_LAG` later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    start: Tween,
    end: Tween,
}

impl Span {
    pub fn at(start: f32, end: f32, now: Instant) -> Self {
        Self { start: Tween::at(start, now), end: Tween::at(end, now) }
    }

    pub fn retarget(&mut self, start: f32, end: f32, reduced: bool, now: Instant) {
        if reduced {
            *self = Self::at(start, end, now);
            return;
        }
        let forward = start > self.start.target() || end > self.end.target();
        let (lead, trail) = if forward { (&mut self.end, &mut self.start) } else { (&mut self.start, &mut self.end) };
        let (lead_to, trail_to) = if forward { (end, start) } else { (start, end) };
        lead.retarget(lead_to, GLIDE, now);
        if trail_to != trail.target() {
            *trail = Tween { from: trail.value(now), to: trail_to, start: now + EDGE_LAG, duration: GLIDE };
        }
    }

    /// The same item's bounds changed, as when it grows or the window is resized: both edges keep
    /// the motion they have and end on the new bounds, with no lag and no new start.
    pub fn follow(&mut self, start: f32, end: f32) {
        self.start.follow(start);
        self.end.follow(end);
    }

    pub fn value(&self, now: Instant) -> (f32, f32) {
        (self.start.value(now), self.end.value(now))
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.start.settled(now) && self.end.settled(now)
    }
}

/// A rectangle gliding to another control's bounds, such as a hover highlight:
/// `[x, y, width, height]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide([Tween; 4]);

impl Glide {
    pub fn at(rect: [f32; 4], now: Instant) -> Self {
        Self(rect.map(|v| Tween::at(v, now)))
    }

    pub fn retarget(&mut self, rect: [f32; 4], reduced: bool, now: Instant) {
        let duration = if reduced { Duration::ZERO } else { GLIDE };
        for (tween, to) in self.0.iter_mut().zip(rect) {
            tween.retarget(to, duration, now);
        }
    }

    /// The same control's bounds changed: the rectangle ends on them without starting over.
    pub fn follow(&mut self, rect: [f32; 4]) {
        for (tween, to) in self.0.iter_mut().zip(rect) {
            tween.follow(to);
        }
    }

    pub fn value(&self, now: Instant) -> [f32; 4] {
        self.0.map(|t| t.value(now))
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.0.iter().all(|t| t.settled(now))
    }
}

/// Where a toast `depth` places behind the newest sits: how far it is raised, its scale and its
/// opacity. Spread (under the pointer), each stands clear of the one in front; else they peek out.
pub fn stacked(depth: usize, height: f32, spread: bool) -> (f32, f32, f32) {
    let d = depth as f32;
    if depth >= STACK_SHOWN {
        return (0., 1. - STACK_SHRINK * d, 0.);
    }
    if spread { (d * (height + STACK_GAP), 1., 1.) } else { (d * STACK_PEEK, 1. - STACK_SHRINK * d, 1. - STACK_DIM * d) }
}

/// What a button whose action runs a while shows: its label, a spinner while the work runs, or a
/// check mark until the instant held once the work ended well.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    Idle,
    Busy,
    Done(Instant),
}

impl Progress {
    /// What to show next, given whether the work runs and whether it ended well: a round that just
    /// ended well shows its check mark for `CONFIRM`.
    pub fn next(self, busy: bool, ok: bool, now: Instant) -> Self {
        match self {
            _ if busy => Self::Busy,
            Self::Busy if ok => Self::Done(now + CONFIRM),
            Self::Done(until) if now < until => self,
            _ => Self::Idle,
        }
    }

    /// When a check mark shown now is due to go.
    pub fn until(self) -> Option<Instant> {
        match self {
            Self::Done(until) => Some(until),
            _ => None,
        }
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
    fn a_span_leads_with_the_edge_it_moves_toward() {
        let t0 = Instant::now();
        let mut span = Span::at(0., 40., t0);
        span.retarget(60., 120., false, t0);
        let (start, end) = span.value(t0 + MS(40));
        assert_eq!(start, 0., "the trailing edge waits");
        assert!(end > 50., "the leading edge is already moving");
        assert!(span.value(t0 + MS(100)).1 - span.value(t0 + MS(100)).0 > 40., "stretched on the way");
        assert_eq!(span.value(t0 + GLIDE + EDGE_LAG), (60., 120.));
        assert!(span.settled(t0 + GLIDE + EDGE_LAG));

        span.retarget(0., 40., false, t0 + MS(1000));
        let (start, end) = span.value(t0 + MS(1040));
        assert!(start < 60. && end == 120., "going back, the start edge leads");

        span.retarget(10., 50., true, t0 + MS(1100));
        assert_eq!(span.value(t0 + MS(1100)), (10., 50.), "reduced motion jumps");
    }

    #[test]
    fn a_span_follows_its_own_item_without_lag_or_a_new_start() {
        let t0 = Instant::now();
        let mut span = Span::at(0., 40., t0);
        span.follow(0., 60.);
        assert_eq!(span.value(t0), (0., 60.), "settled: it is there at once");

        span.retarget(100., 140., false, t0);
        let before = span.value(t0 + MS(100));
        span.follow(100., 150.);
        let after = span.value(t0 + MS(100));
        assert!((after.0 - before.0).abs() < 1e-3, "the trailing edge keeps its place: {before:?} {after:?}");
        assert!(after.1 >= before.1 && after.1 - before.1 < 10., "the leading edge moves on smoothly: {before:?} {after:?}");
        assert_eq!(span.value(t0 + GLIDE + EDGE_LAG), (100., 150.), "it ends on the new bounds as first planned");

        let t1 = t0 + MS(2000);
        let mut growing = Span::at(0., 0., t1);
        for frame in 0..20 {
            growing.follow(0., frame as f32 * 5.);
            assert_eq!(growing.value(t1 + MS(frame * 16)), (0., frame as f32 * 5.), "a growing item is followed every frame");
        }
    }

    #[test]
    fn a_glide_follows_its_own_control() {
        let t0 = Instant::now();
        let mut ring = Glide::at([0., 0., 10., 10.], t0);
        ring.follow([0., 0., 20., 10.]);
        assert_eq!(ring.value(t0), [0., 0., 20., 10.]);
    }

    #[test]
    fn a_progress_round_that_ends_well_shows_its_tick_for_a_while() {
        let t0 = Instant::now();
        assert_eq!(Progress::Idle.next(true, true, t0), Progress::Busy);
        assert_eq!(Progress::Busy.next(false, true, t0), Progress::Done(t0 + CONFIRM));
        assert_eq!(Progress::Done(t0 + CONFIRM).next(false, true, t0 + MS(10)), Progress::Done(t0 + CONFIRM), "a rebuild keeps the tick");
        assert_eq!(Progress::Done(t0 + CONFIRM).next(false, true, t0 + CONFIRM), Progress::Idle);
        assert_eq!(Progress::Done(t0 + CONFIRM).next(true, true, t0 + MS(10)), Progress::Busy, "a new round replaces the tick");
        assert_eq!(Progress::Busy.next(false, false, t0), Progress::Idle, "a failed round goes back to the label");
        assert_eq!(Progress::Idle.next(false, true, t0), Progress::Idle, "nothing ran: no tick");
        assert_eq!((Progress::Done(t0).until(), Progress::Busy.until()), (Some(t0), None));
    }

    #[test]
    fn a_glide_carries_a_rectangle_and_jumps_when_reduced() {
        let t0 = Instant::now();
        let mut ring = Glide::at([0., 0., 10., 10.], t0);
        ring.retarget([100., 20., 30., 10.], false, t0);
        let [x, ..] = ring.value(t0 + MS(100));
        assert!(x > 0. && x < 100.);
        assert_eq!(ring.value(t0 + GLIDE), [100., 20., 30., 10.]);
        ring.retarget([5., 5., 5., 5.], true, t0 + GLIDE);
        assert_eq!(ring.value(t0 + GLIDE), [5., 5., 5., 5.]);
    }

    #[test]
    fn toasts_peek_behind_the_newest_and_spread_under_the_pointer() {
        assert_eq!(stacked(0, 46., false), (0., 1., 1.));
        let (rise, scale, opacity) = stacked(1, 46., false);
        assert!(rise == STACK_PEEK && scale < 1. && opacity < 1.);
        assert_eq!(stacked(2, 46., true), (2. * (46. + STACK_GAP), 1., 1.));
        assert_eq!(stacked(STACK_SHOWN, 46., true).2, 0., "older ones fade out");
    }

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

    #[test]
    fn a_pop_up_grows_out_of_the_centre_of_its_control_and_lands_at_rest() {
        let origin = Origin::control([300., 10., 40., 40.], [100., 60., 400., 200.]);
        assert_eq!((origin.dx, origin.dy), (20., -130.));
        assert_eq!(origin.scale, GROW_FLOOR, "a 40 pt button under a 400 pt card starts at the floor");
        assert_eq!(Origin::control([0., 0., 300., 150.], [0., 0., 400., 200.]).scale, 0.75);
        assert_eq!(Origin::control([0., 0., 500., 10.], [0., 0., 400., 200.]).scale, 1., "never starts larger than it rests");
        let (dx, dy, scale, opacity) = origin.entering(0.);
        assert_eq!((dx, dy, scale, opacity), (20., -130., GROW_FLOOR, 0.));
        let rest = origin.entering(1.);
        assert!(rest.0.abs() < 1e-3 && rest.1.abs() < 1e-3 && (rest.2 - 1.).abs() < 1e-3 && rest.3 == 1., "{rest:?}");
    }

    #[test]
    fn an_exit_reverses_the_entry_back_into_its_control() {
        let origin = Origin::control([0., 0., 20., 20.], [100., 100., 200., 100.]);
        assert_eq!(origin.leaving(0.), (0., 0., 1., 1.));
        let gone = origin.leaving(1.);
        assert_eq!((gone.0, gone.1, gone.2, gone.3), (origin.dx, origin.dy, origin.scale, 0.));
        let half = origin.leaving(0.5);
        assert!(half.1 < 0. && half.1 > origin.dy && half.2 < 1. && half.2 > origin.scale, "{half:?}");
    }

    #[test]
    fn a_new_tab_comes_up_from_the_bottom_edge() {
        let origin = Origin::bottom([0., 120., 390., 600.], 844.);
        assert_eq!(origin, Origin { dx: 0., dy: 724., scale: 1. });
        assert_eq!(origin.entering(0.).1, 724.);
        assert_eq!(Origin::bottom([0., 900., 10., 10.], 844.).dy, 0.);
    }

    #[test]
    fn reduce_motion_shows_everything_in_place() {
        let origin = Origin::control([0., 0., 10., 10.], [50., 50., 100., 100.]).or_in_place(true);
        assert_eq!(origin, Origin::IN_PLACE);
        for t in [0., 0.3, 1.] {
            assert_eq!(origin.entering(t), (0., 0., 1., 1.));
            assert_eq!(origin.leaving(t), (0., 0., 1., 1.));
        }
        assert_ne!(Origin::bottom([0., 0., 1., 1.], 10.).or_in_place(false), Origin::IN_PLACE);
    }
}
