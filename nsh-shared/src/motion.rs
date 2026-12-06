// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;
use nsh_core::{LayoutAnimation, LayoutCurve, LayoutTransition};

use crate::glass::Liquid;
use crate::theme::{Paint, Theme};

static REDUCED: AtomicBool = AtomicBool::new(false);
static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
static TOUCHED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Default)]
struct Woke;

pub fn touched() {
    let asleep = !browser_core::effects::awake(since_input());
    TOUCHED.store(EPOCH.elapsed().as_millis() as u64, Ordering::Relaxed);
    if asleep && let Some(woke) = try_global::<Woke>() {
        Owner::detached().run(|| drop(spawn(async move { woke.set(Woke) })));
    }
}

fn since_input() -> Duration {
    EPOCH.elapsed().saturating_sub(Duration::from_millis(TOUCHED.load(Ordering::Relaxed)))
}

thread_local! {
    static POINTER: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
}

fn pointer_moved(e: &MouseEvent) {
    let at = (e.page_position.x.0, e.page_position.y.0);
    let moved = POINTER.get().is_some_and(|from| browser_core::effects::moved(from, at));
    if moved || POINTER.get().is_none() {
        POINTER.set(Some(at));
    }
    if moved {
        touched();
    }
}

pub fn watching(view: View) -> View {
    view.on_mouse_move(pointer_moved).on_mouse_up(|_: &MouseEvent| touched()).on_wheel(|_: &WheelEvent| touched()).on_touch(|e: &nsh_core::TouchEvent| {
        if e.phase == nsh_core::TouchPhase::Start
            && let Some(p) = e.points.iter().find(|p| p.changed)
        {
            pressed_at(p.page.x.0, p.page.y.0);
        }
        touched();
    })
}

thread_local! {
    static PRESSED: Cell<Option<((f32, f32), Instant)>> = const { Cell::new(None) };
    static NEW_TAB: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// A new tab is opening: what it shows next (its page, its address field) comes up from the bottom.
pub fn opening_new_tab() {
    NEW_TAB.set(Some(Instant::now()));
}

/// Whether what shows now comes up from the bottom because a new tab opens (`opening_new_tab`), on
/// the touch clients.
pub fn new_tab_rise() -> bool {
    NEW_TAB.get().is_some_and(|at| at.elapsed() <= browser_core::motion::PRESS_FRESH) && from_origin()
}

static FROM_ORIGIN: AtomicBool = AtomicBool::new(false);

fn pressed_at(x: f32, y: f32) {
    PRESSED.set(Some(((x, y), Instant::now())));
}

/// Where the last press went down, as a point-sized rect, while it is recent enough to have opened
/// what shows now.
pub fn press_rect() -> Option<[f32; 4]> {
    PRESSED.get().filter(|(_, at)| at.elapsed() <= browser_core::motion::PRESS_FRESH).map(|((x, y), _)| [x, y, 0., 0.])
}

/// Whether pop-ups, menus and cards grow out of what opened them (`Grow`): the touch clients.
pub fn set_from_origin(on: bool) {
    FROM_ORIGIN.store(on, Ordering::Relaxed);
}

pub fn from_origin() -> bool {
    FROM_ORIGIN.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Default)]
struct Revision;

pub fn set_reduced(on: bool) {
    if REDUCED.swap(on, Ordering::Relaxed) != on
        && let Some(revision) = try_global::<Revision>()
    {
        Owner::detached().run(|| drop(spawn(async move { revision.set(Revision) })));
    }
}

pub fn reduced() -> bool {
    if let Some(revision) = try_global::<Revision>() {
        revision.with(|_| ());
    }
    reduce_motion() || REDUCED.load(Ordering::Relaxed)
}

pub fn animates(reduced: bool, lifecycle: Lifecycle) -> bool {
    !reduced && lifecycle == Lifecycle::Active
}

/// Runs `tick` every `period`, but never before the frame its last change asked for has started:
/// a `set_interval` whose tick outlasts its period fires again at once and starves the redraw.
pub fn paced(period: Duration, tick: impl Fn() + 'static) -> Spawned<()> {
    let owner = Owner::current();
    spawn(async move {
        loop {
            timer(period).await;
            next_frame().await;
            owner.run(&tick);
        }
    })
}

pub fn while_active(period: Duration, running: impl Fn() -> bool + 'static, tick: impl Fn(Duration) + Clone + 'static) {
    let timer: Rc<RefCell<Option<Spawned<()>>>> = Rc::default();
    let clock = Rc::new(RefCell::new(browser_core::effects::Clock::default()));
    let rest = signal(0u32);
    touched();
    effect(move || {
        global::<Woke>().get();
        rest.get();
        clock.borrow_mut().tick(Instant::now(), false);
        if let Some(old) = timer.borrow_mut().take() {
            old.cancel();
        }
        if animates(reduced(), lifecycle()) && running() && browser_core::effects::awake(since_input()) {
            let (clock, tick) = (clock.clone(), tick.clone());
            *timer.borrow_mut() = Some(untracked(|| {
                paced(period, move || {
                    let held = clock.borrow_mut().tick(Instant::now(), browser_core::effects::awake(since_input()));
                    match held {
                        Some(held) => tick(held),
                        None => rest.update(|n| *n += 1),
                    }
                })
            }));
        }
    });
}

pub use browser_core::motion::{
    CONFIRM, EXIT, FADE, GLIDE, GROW, KNOB_STRETCH, PAGE_SHIFT, POP, POPUP_TRAVEL, PRESS, RELOAD_SPIN, ROLL, SETTLE, SLIDE, SLIDE_TO, SPIN_TURN, STAGGER,
    SWEEP, TAB_IN, TAB_OUT, TILE_RISE,
};
pub const RISE: f32 = 5.;
pub const SCRIM: f32 = 0.45;
pub const SPRING_DAMPING: f32 = 1.;
pub const SHAKE: Duration = browser_core::palette::SHAKE;

/// Changes of colour, opacity, shadow and transform ease to their new value instead of jumping:
/// hover and press fills, a selection, a tint, a turning chevron. Reduce Motion keeps them instant.
pub trait Smooth: Styled + Sized {
    fn smooth(self) -> Self {
        // Reactive, so turning Reduce Motion on stills elements built before it.
        self.transition().duration(|| if reduced() { 0. } else { ms(browser_core::motion::HOVER_OUT) }).ease_out()
    }
}

impl<S: Styled> Smooth for S {}

/// The held state of a pressable: it goes in over `PRESS`, and the element's own transition
/// carries it back out more slowly on release.
pub fn pressed<S: Styled>(style: S) -> S {
    style.scale(|| browser_core::motion::press_scale(1., reduced())).duration(|| transition_ms(PRESS))
}

/// A right chevron that turns down while `open` over `SETTLE`, a little past and back, as its rows
/// open, and back from wherever it is when it changes again.
pub fn chevron(open: impl Fn() -> bool + 'static, size: f32) -> View {
    view()
        .child(crate::icons::icon(crate::icons::CHEVRON_RIGHT, size))
        .rotate(move || radians(if open() { std::f32::consts::FRAC_PI_2 } else { 0. }))
        .transition_transform()
        .duration(|| transition_ms(SETTLE))
        .ease_bezier(0.34, 1.56, 0.64, 1.)
}

/// One sideways shake of `palette::shake` over `SHAKE`.
pub fn shake() -> MotionSpec {
    const STEPS: u16 = 24;
    MotionSpec::new(KeyframeTiming::new(ms(SHAKE)).easing(Easing::Linear))
        .values(MotionChannel::TranslateX, (0..=STEPS).map(|i| browser_core::palette::shake(f32::from(i) / f32::from(STEPS))))
}

pub fn shake_on<E: Element>(missed: impl Fn() -> bool + 'static, element: E) -> E {
    let motion = motion();
    let was = Cell::new(browser_core::motion::Onset::default());
    effect(move || {
        let (began, reduce) = (turned_on(&was, missed()), reduced());
        if reduce {
            untracked(|| motion.reset());
        } else if began {
            drop(untracked(|| motion.play(shake())));
        }
    });
    element.bind_motion(&motion)
}

fn turned_on(was: &Cell<browser_core::motion::Onset>, now: bool) -> bool {
    let mut onset = was.get();
    let began = onset.turned_on(now);
    was.set(onset);
    began
}

pub fn fading<E: Element>(element: E) -> E {
    element.bind_motion(&fade_in())
}

pub fn popping<E: Element>(element: E) -> E {
    element.bind_motion(&pop_in())
}

pub fn popping_up<E: Element>(element: E) -> E {
    element.bind_motion(&popup_in())
}

/// `popping_up` for a pop-up kept on screen while it goes (`presence_with`): once `leaving` turns
/// on it fades and sinks `POPUP_TRAVEL` over `EXIT`, and stands in place again if it comes back
/// first. Reduce Motion keeps it still.
pub fn popping_up_while<E: Element>(element: E, leaving: impl Fn() -> bool + 'static) -> E {
    shown_until(element, popup_in(), leaving)
}

/// `popping_up_while` for a Library page turned to from another: it comes in `PAGE_SHIFT` from the
/// side it was turned to, from the left when turned back, and springs a little past its place.
pub fn turning_while<E: Element>(element: E, backward: bool, leaving: impl Fn() -> bool + 'static) -> E {
    let shift = if backward { -PAGE_SHIFT } else { PAGE_SHIFT };
    shown_until(element, entering(sprung(SETTLE, MotionChannel::TranslateX, shift, browser_core::motion::arrive)), leaving)
}

fn shown_until<E: Element>(element: E, rise: Motion, leaving: impl Fn() -> bool + 'static) -> E {
    let was = Cell::new(false);
    effect(move || {
        let now = leaving();
        if was.replace(now) == now {
            return;
        }
        untracked(|| {
            if now && !reduced() {
                drop(rise.play(sinking()));
            } else if !now {
                rise.stop();
                rise.reset();
            }
        });
    });
    element.bind_motion(&rise)
}

fn sinking() -> MotionSpec {
    eased(EXIT).values(MotionChannel::Opacity, [1., 0.]).values(MotionChannel::TranslateY, [0., POPUP_TRAVEL])
}

pub fn layout(duration: Duration) -> LayoutTransition {
    LayoutTransition::new(LayoutCurve::EaseOut, ms(duration))
}

pub fn animate_next(moving: Duration) {
    if !reduced() {
        animate_layout(LayoutAnimation { create: Some(layout(POP)), update: Some(layout(moving)), delete: Some(layout(EXIT)) });
    }
}

/// A re-sort of the tab list (Tidy, the assistant's grouping, their Undo): each row moves from
/// where it was to its new place over `REFLOW`. A row that moves into a group card is made anew
/// there, so it fades in over the same time.
pub fn resort() {
    if !reduced() {
        let reflow = layout(browser_core::motion::REFLOW);
        animate_layout(LayoutAnimation { create: Some(reflow), update: Some(reflow), delete: Some(layout(EXIT)) });
    }
}

/// A space switch: what moves springs over `SLIDE`, and a second switch picks up wherever the
/// first stands; nothing moves under Reduce Motion.
pub fn space_switch() {
    if !reduced() {
        let spring = LayoutTransition::new(LayoutCurve::FittedSpring { damping_ratio: SPRING_DAMPING }, ms(SLIDE));
        animate_layout(LayoutAnimation { create: Some(layout(POP)), update: Some(spring), delete: Some(layout(EXIT)) });
    }
}

pub fn ms(duration: Duration) -> f32 {
    duration.as_secs_f32() * 1000.
}

pub fn spin() -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(ms(SPIN_TURN)).easing(Easing::Linear).infinite()).values(MotionChannel::Rotate, [0., 360.])
}

pub fn spinner(size: f32, glyph: impl IntoElement) -> View {
    let turn = motion();
    effect(move || {
        if animates(reduced(), lifecycle()) {
            drop(untracked(|| turn.play(spin())));
        } else {
            turn.stop();
        }
    });
    view().w(px(size)).h(px(size)).items_center().justify_center().bind_motion(&turn).child(glyph)
}

fn eased(duration: Duration) -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(ms(duration)).easing(Easing::EaseOut))
}

fn entering(spec: MotionSpec) -> Motion {
    if reduced() { motion() } else { motion().entering(spec) }
}

pub fn pop_in() -> Motion {
    stagger_in(0)
}

/// `pop_in` for row `ix` of a list that rises in one row after another.
pub fn stagger_in(ix: usize) -> Motion {
    entering(staggered(ix).values(MotionChannel::Opacity, [0., 1.]).values(MotionChannel::TranslateY, [RISE, 0.]))
}

fn staggered(ix: usize) -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(ms(POP)).easing(Easing::EaseOut).delay(ms(STAGGER) * ix.min(8) as f32))
}

/// A pop-up, toast or card coming in: it rises `POPUP_TRAVEL` and springs a little past its place
/// over `SETTLE`, while it fades in on a curve that does not overshoot.
pub fn popup_in() -> Motion {
    entering(arriving())
}

fn arriving() -> MotionSpec {
    sprung(SETTLE, MotionChannel::TranslateY, POPUP_TRAVEL, browser_core::motion::arrive)
}

/// Comes in from `distance` along `channel` and lands with a small spring over `TAB_IN`: a new tab
/// row sweeping in, a tile rising.
pub fn spring_in(channel: MotionChannel, distance: f32) -> Motion {
    entering(springing(channel, distance))
}

fn springing(channel: MotionChannel, distance: f32) -> MotionSpec {
    sprung(TAB_IN, channel, distance, |t| (browser_core::motion::spring(t), 1. - browser_core::motion::bounce(t)))
}

fn sprung(duration: Duration, channel: MotionChannel, distance: f32, curve: impl Fn(f32) -> (f32, f32)) -> MotionSpec {
    const STEPS: u16 = 24;
    let frames: Vec<(f32, f32)> = (0..=STEPS).map(|i| curve(f32::from(i) / f32::from(STEPS))).collect();
    MotionSpec::new(KeyframeTiming::new(ms(duration)).easing(Easing::Linear))
        .values(channel, frames.iter().map(|(_, ahead)| distance * ahead))
        .values(MotionChannel::Opacity, frames.iter().map(|(shown, _)| *shown))
}

/// What `now` lists that `before` did not, when both belong to the same place (a space): after a
/// switch nothing is new, so a whole list does not sweep in.
pub fn arrived<P: PartialEq, T: PartialEq + Copy>(before: (P, &[T]), now: (P, &[T])) -> Vec<T> {
    if before.0 != now.0 {
        return Vec::new();
    }
    now.1.iter().filter(|t| !before.1.contains(t)).copied().collect()
}

/// The ids that changes brought to the place on screen (`arrived`), each to come in moving once:
/// when its row is first built. They add up, so a page event landing before the rows are built
/// keeps them, and what no row took by the next frame is dropped, so a later rebuild (a theme, a
/// layout) plays nothing again.
#[derive(Clone, Copy)]
pub struct Arrivals<T: 'static> {
    pending: Stored<Vec<T>>,
    owner: Owner,
}

impl<T: 'static> Default for Arrivals<T> {
    fn default() -> Self {
        Self { pending: stored(Vec::new()), owner: Owner::current() }
    }
}

impl<T: PartialEq + Copy + 'static> Arrivals<T> {
    pub fn note<P: PartialEq>(&self, before: (P, &[T]), now: (P, &[T])) {
        if self.pending.with(|p| pend(p, before, now)) {
            let pending = self.pending;
            self.owner.run(|| {
                drop(request_animation_frame(move |_| {
                    pending.try_with(Vec::clear);
                }))
            });
        }
    }

    /// Whether `id`'s row comes in moving, which is true once.
    pub fn take(&self, id: T) -> bool {
        self.pending.with(|p| take(p, id))
    }
}

fn pend<P: PartialEq, T: PartialEq + Copy>(pending: &mut Vec<T>, before: (P, &[T]), now: (P, &[T])) -> bool {
    pending.retain(|t| now.1.contains(t));
    let came = arrived(before, now);
    pending.extend(&came);
    !came.is_empty()
}

fn take<T: PartialEq>(pending: &mut Vec<T>, id: T) -> bool {
    let at = pending.iter().position(|t| *t == id);
    at.map(|ix| pending.swap_remove(ix)).is_some()
}

/// Each row of `before` whose id `gone` lists, with the place it stood: a closed row kept on
/// screen while it sweeps off, after the model already let it go.
pub fn leaving<T: Clone, K: PartialEq>(before: &[T], gone: &[K], id: impl Fn(&T) -> Option<K>) -> Vec<(usize, T)> {
    before.iter().enumerate().filter(|(_, row)| id(row).is_some_and(|k| gone.contains(&k))).map(|(ix, row)| (ix, row.clone())).collect()
}

/// `rows` with the `leaving` rows back at the places they stood, marked `true`.
pub fn with_leaving<T: Clone>(rows: &[T], leaving: &[(usize, T)]) -> Vec<(bool, T)> {
    let mut out: Vec<(bool, T)> = rows.iter().map(|row| (false, row.clone())).collect();
    let mut leaving: Vec<&(usize, T)> = leaving.iter().collect();
    leaving.sort_by_key(|(ix, _)| *ix);
    for (ix, row) in leaving {
        out.insert((*ix).min(out.len()), (true, row.clone()));
    }
    out
}

/// A leaving row sweeping `distance` along `channel` as it fades, over `TAB_OUT`.
pub fn sweep_out(channel: MotionChannel, distance: f32) -> Motion {
    entering(MotionSpec::new(KeyframeTiming::new(ms(TAB_OUT)).easing(Easing::EaseIn)).values(channel, [0., distance]).values(MotionChannel::Opacity, [1., 0.]))
}

/// Closed tabs' rows kept on screen where they stood while they sweep off (`sweep_out`), after the
/// model already let the tabs go.
pub struct Ghosts<T: 'static> {
    rows: Signal<Vec<(usize, T)>>,
    owner: Owner,
}

impl<T> Clone for Ghosts<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Ghosts<T> {}

impl<T: Clone + PartialEq + 'static> Default for Ghosts<T> {
    fn default() -> Self {
        Self { rows: signal(Vec::new()), owner: Owner::current() }
    }
}

impl<T: Clone + PartialEq + 'static> Ghosts<T> {
    /// `rows` with the ghosts back at their places, marked `true`.
    pub fn around(&self, rows: &[T]) -> Vec<(bool, T)> {
        self.rows.with(|ghosts| with_leaving(rows, ghosts))
    }

    pub fn clear(&self) {
        if self.rows.with_untracked(|r| !r.is_empty()) {
            self.rows.set(Vec::new());
        }
    }

    /// Keeps `left` on screen for `TAB_OUT`, then closes its gap over `EXIT`.
    pub fn keep(&self, left: Vec<(usize, T)>) {
        if left.is_empty() {
            return;
        }
        // The ghost takes its tab's place, so nothing in this commit moves or pops in.
        animate_layout(LayoutAnimation { create: None, update: None, delete: None });
        self.rows.update(|r| r.extend(left.iter().cloned()));
        let rows = self.rows;
        self.owner.run(|| {
            drop(set_timeout(TAB_OUT, move || {
                animate_next(EXIT);
                rows.update(|r| r.retain(|g| !left.contains(g)));
            }))
        });
    }
}

/// One opening of a list: the rows built as it opens, until the next frame, rise in one after
/// another, each once; a row built again (a keystroke, suggestions arriving) shows at once.
#[derive(Clone, Copy)]
pub struct Opening {
    state: Stored<(bool, Vec<usize>)>,
    owner: Owner,
}

impl Default for Opening {
    fn default() -> Self {
        Self { state: stored((false, Vec::new())), owner: Owner::current() }
    }
}

impl Opening {
    /// The list opens now.
    pub fn open(&self) {
        self.state.with(|s| *s = (true, Vec::new()));
        let state = self.state;
        self.owner.run(|| {
            drop(request_animation_frame(move |_| {
                state.try_with(|s| s.0 = false);
            }))
        });
    }

    /// The motion of row `ix`, built now.
    pub fn row(&self, ix: usize) -> Motion {
        if self.state.with(|s| rises(s, ix)) { stagger_in(ix) } else { motion() }
    }
}

fn rises((open, risen): &mut (bool, Vec<usize>), ix: usize) -> bool {
    let first = *open && !risen.contains(&ix);
    if first {
        risen.push(ix);
    }
    first
}

/// A value from 0 to 1 that eases to a new end frame by frame, with the page laid out by the
/// caller only where it reads it. A new end mid-way turns back from where it stands, in the share
/// of the time the distance left needs; Reduce Motion sets it at once.
#[derive(Clone, Copy)]
pub struct Tween {
    value: Signal<f32>,
    run: Stored<(u64, bool)>,
    owner: Owner,
}

impl Tween {
    pub fn new(at: f32) -> Self {
        Self { value: signal(at), run: stored((0, false)), owner: Owner::current() }
    }

    pub fn get(&self) -> f32 {
        self.value.get()
    }

    pub fn get_untracked(&self) -> f32 {
        self.value.get_untracked()
    }

    /// Whether it is on its way to an end.
    pub fn moving(&self) -> bool {
        self.run.with(|r| r.1)
    }

    pub fn to(&self, end: f32, duration: Duration) {
        let from = self.get_untracked();
        self.from_to(from, end, duration.mul_f32((end - from).abs().min(1.)));
    }

    pub fn from_to(&self, from: f32, end: f32, duration: Duration) {
        let id = self.run.with(|r| {
            r.0 += 1;
            r.0
        });
        if reduced() || duration.is_zero() {
            self.run.with(|r| r.1 = false);
            return self.value.set(end);
        }
        self.run.with(|r| r.1 = true);
        self.value.set(from);
        let leg = Leg { from, to: end, start: nsh_core::time::now(), duration };
        self.owner.run(|| self.step(leg, id));
    }

    fn step(self, leg: Leg, id: u64) {
        drop(request_animation_frame(move |now| {
            if self.run.try_with(|r| r.0) != Some(id) {
                return;
            }
            let (at, done) = leg.at(now);
            if done {
                self.run.with(|r| r.1 = false);
            }
            self.value.set(at);
            if !done {
                self.step(leg, id);
            }
        }));
    }
}

/// Steps `frame` once a frame until it reports settled, while `run` still holds `id`.
fn follow(owner: Owner, run: Stored<u64>, id: u64, frame: impl Fn(Instant) -> bool + 'static) {
    fn next(run: Stored<u64>, id: u64, frame: Rc<dyn Fn(Instant) -> bool>) {
        drop(request_animation_frame(move |now| {
            if run.try_with(|r| *r) == Some(id) && !frame(now) {
                next(run, id, frame);
            }
        }));
    }
    owner.run(|| next(run, id, Rc::new(frame)));
}

/// A pill on one axis, such as a segment's thumb or the selected tab's highlight, gliding to each
/// new item with its leading edge first (`browser_core::motion::Span`) and following the same
/// item's bounds as they change; the first place it takes and every place under Reduce Motion it
/// takes at once.
#[derive(Clone, Copy)]
pub struct Pill {
    span: Stored<Option<browser_core::motion::Span>>,
    target: Stored<Option<(f32, f32)>>,
    item: Stored<Option<u64>>,
    shown: Signal<Option<(f32, f32)>>,
    run: Stored<u64>,
    owner: Owner,
}

impl Default for Pill {
    fn default() -> Self {
        Self { span: stored(None), target: stored(None), item: stored(None), shown: signal(None), run: stored(0), owner: Owner::current() }
    }
}

impl Pill {
    /// A pill that glides to its first place from `from`, where one drawn before it stood: a
    /// control built again after the press that moved it.
    pub fn from(from: Option<(f32, f32)>) -> Self {
        let pill = Self::default();
        let now = Instant::now();
        pill.span.with(|s| *s = from.map(|(start, end)| browser_core::motion::Span::at(start, end, now)));
        pill
    }

    /// Where its two edges are drawn, once it has a place.
    pub fn get(&self) -> Option<(f32, f32)> {
        self.shown.get()
    }

    /// Heads for `item`'s edges `start` and `end`.
    pub fn to(&self, item: u64, start: f32, end: f32) {
        if self.target.with(|t| t.replace((start, end))) == Some((start, end)) {
            return;
        }
        let now = Instant::now();
        if self.item.with(|i| i.replace(item)) == Some(item) {
            let moving = self.span.with(|s| {
                s.as_mut().map(|span| {
                    span.follow(start, end);
                    !span.settled(now)
                })
            });
            match moving {
                Some(true) => return,
                Some(false) => return self.shown.set(Some((start, end))),
                None => {}
            }
        }
        let id = self.run.with(|r| {
            *r += 1;
            *r
        });
        let first = self.span.with(|s| match s {
            Some(span) => {
                span.retarget(start, end, reduced(), now);
                false
            }
            None => {
                *s = Some(browser_core::motion::Span::at(start, end, now));
                true
            }
        });
        if first || reduced() {
            return self.shown.set(Some((start, end)));
        }
        self.shown.set(self.span.with(|s| s.map(|s| s.value(now))));
        let (span, shown) = (self.span, self.shown);
        follow(self.owner, self.run, id, move |now| {
            let Some((value, settled)) = span.try_with(|s| s.map(|s| (s.value(now), s.settled(now)))).flatten() else { return true };
            shown.set(Some(value));
            settled
        });
    }
}

/// A hover highlight that glides from row to row (`browser_core::motion::Glide`):
/// `[x, y, width, height]` in its container. It appears in place, fading in, glides only while it
/// is shown and follows its row's bounds; Reduce Motion moves it at once.
#[derive(Clone, Copy)]
pub struct Ring {
    glide: Stored<Option<browser_core::motion::Glide>>,
    rect: Signal<Option<[f32; 4]>>,
    lit: Signal<bool>,
    item: Stored<Option<u64>>,
    run: Stored<u64>,
    owner: Owner,
}

impl Default for Ring {
    fn default() -> Self {
        Self { glide: stored(None), rect: signal(None), lit: signal(false), item: stored(None), run: stored(0), owner: Owner::current() }
    }
}

impl Ring {
    pub fn rect(&self) -> Option<[f32; 4]> {
        self.rect.get()
    }

    pub fn lit(&self) -> bool {
        self.lit.get()
    }

    /// Lights `item` at `rect`: the pointer is over it.
    pub fn to(&self, item: u64, rect: [f32; 4]) {
        let now = Instant::now();
        let same = self.item.with(|i| i.replace(item)) == Some(item);
        let id = self.run.with(|r| {
            *r += 1;
            *r
        });
        let jump = !self.lit.get_untracked() || reduced();
        self.glide.with(|g| match g {
            Some(glide) if !jump && same => glide.follow(rect),
            Some(glide) if !jump => glide.retarget(rect, false, now),
            _ => *g = Some(browser_core::motion::Glide::at(rect, now)),
        });
        if !self.lit.get_untracked() {
            self.lit.set(true);
        }
        if jump {
            return self.rect.set(Some(rect));
        }
        let (glide, shown) = (self.glide, self.rect);
        follow(self.owner, self.run, id, move |now| {
            let Some((value, settled)) = glide.try_with(|g| g.map(|g| (g.value(now), g.settled(now)))).flatten() else { return true };
            shown.set(Some(value));
            settled
        });
    }

    pub fn hide(&self) {
        self.item.with(|i| *i = None);
        if self.lit.get_untracked() {
            self.lit.set(false);
        }
    }

    /// The pointer left `item`: the highlight goes unless it enters another row within `ROW_GAP`.
    pub fn leave(&self, item: u64) {
        if self.item.with(|i| *i) != Some(item) {
            return;
        }
        let ring = *self;
        let run = self.run.with(|r| *r);
        self.owner.run(|| {
            drop(set_timeout(browser_core::motion::ROW_GAP, move || {
                if ring.run.try_with(|r| *r) == Some(run) && ring.item.with(|i| *i) == Some(item) {
                    ring.hide();
                }
            }))
        });
    }

    /// `item` was laid out at `rect`: a lit highlight on it follows.
    pub fn moved(&self, item: u64, rect: [f32; 4]) {
        if self.item.with(|i| *i) == Some(item) && self.lit.get_untracked() && self.rect.get_untracked() != Some(rect) {
            self.to(item, rect);
        }
    }

    /// `item` went away: a highlight on it goes too.
    pub fn gone(&self, item: u64) {
        if self.item.try_with(|i| *i) == Some(Some(item)) {
            self.hide();
        }
    }

    /// The layer drawn under the controls it highlights, filled with `fill`.
    pub fn layer(self, fill: impl IntoReactive<AdaptiveColor>, radius: f32) -> View {
        let at = move |i: usize| self.rect().map_or(0., |r| r[i]);
        view()
            .absolute()
            .left(move || px(at(0)))
            .top(move || px(at(1)))
            .w(move || px(at(2)))
            .h(move || px(at(3)))
            .rounded(px(radius))
            .bg(fill)
            .pointer_events(PointerEvents::None)
            .opacity(move || f32::from(u8::from(self.lit() && self.rect().is_some())))
            .transition_opacity()
            .duration(|| transition_ms(FADE))
            .ease_out()
    }
}

/// Rows side by side or one under another, such as tabs, whose selected highlight glides from
/// row to row (`Pill`) and whose hover highlight follows the pointer (`Ring`), drawn once under
/// them all instead of in each row.
#[derive(Clone, Copy)]
pub struct Track {
    across: bool,
    frames: Stored<std::collections::HashMap<u64, [f32; 4]>>,
    laid: Signal<u64>,
    chosen: Signal<Option<u64>>,
    selected: Pill,
    hover: Ring,
}

impl Track {
    /// A track whose rows stand side by side when `across`, else one under another.
    pub fn new(across: bool) -> Self {
        let track =
            Self { across, frames: stored(Default::default()), laid: signal(0), chosen: signal(None), selected: Pill::default(), hover: Ring::default() };
        effect(move || {
            if let Some(rect) = track.chosen_rect() {
                let (start, length) = if across { (rect[0], rect[2]) } else { (rect[1], rect[3]) };
                let item = track.chosen.get_untracked().unwrap_or_default();
                untracked(|| track.selected.to(item, start, start + length));
            }
        });
        track
    }

    fn chosen_rect(&self) -> Option<[f32; 4]> {
        self.laid.get();
        let id = self.chosen.get()?;
        self.frames.with(|f| f.get(&id).copied())
    }

    /// Row `id` of the track, chosen while `chosen` holds.
    pub fn row(self, id: u64, chosen: impl Fn() -> bool + 'static, row: View) -> View {
        effect(move || {
            let on = chosen();
            let current = self.chosen.get_untracked();
            if on && current != Some(id) {
                self.chosen.set(Some(id));
            } else if !on && current == Some(id) {
                self.chosen.set(None);
            }
        });
        cleanup(move || {
            self.frames.try_with(|f| f.remove(&id));
            self.hover.gone(id);
            if untracked(|| self.chosen.try_get()).flatten() == Some(id) {
                self.chosen.set(None);
            }
        });
        let frame = move || self.frames.with(|f| f.get(&id).copied());
        row.on_layout(move |b: &Bounds<Points>| {
            let rect = [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0];
            if self.frames.with(|f| f.insert(id, rect)) != Some(rect) {
                self.laid.update(|n| *n += 1);
                self.hover.moved(id, rect);
            }
        })
        .on_mouse_enter(move |_: &MouseEvent| {
            if let Some(rect) = frame() {
                self.hover.to(id, rect);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| self.hover.leave(id))
    }

    /// `rows` over the track's highlights: the selected one filled with `fill` and edged with
    /// `edge`, the hover one with `hover`.
    pub fn around(self, fill: impl IntoReactive<AdaptiveColor>, hover: impl IntoReactive<AdaptiveColor>, radius: f32, rows: Vec<AnyElement>) -> View {
        let across = self.across;
        let rect = computed(move || self.chosen_rect());
        let edges = move || self.selected.get().unwrap_or_default();
        let side = move |i: usize| rect.get().map_or(0., |r| r[i]);
        let selected = view()
            .absolute()
            .left(move || px(if across { edges().0 } else { side(0) }))
            .top(move || px(if across { side(1) } else { edges().0 }))
            .w(move || px(if across { edges().1 - edges().0 } else { side(2) }))
            .h(move || px(if across { side(3) } else { edges().1 - edges().0 }))
            .rounded(px(radius))
            .bg(fill)
            .raised()
            .style_with(|s| if Theme::liquid().is_some() { s.bg(Theme::clear()) } else { s })
            .glass(|| Some(Theme::lifted()), || false)
            .pointer_events(PointerEvents::None)
            .opacity(move || f32::from(u8::from(rect.get().is_some())))
            .transition_opacity()
            .duration(|| transition_ms(FADE))
            .ease_out();
        view().relative().on_mouse_leave(move |_: &MouseEvent| self.hover.hide()).child(self.hover.layer(hover, radius)).child(selected).children(rows)
    }
}

/// The number to show for `count`: it rolls through the numbers between while `site` stays the
/// same, and jumps when the site changes or Reduce Motion is on.
pub fn rolling<K: PartialEq + 'static>(site: impl Fn() -> K + 'static, count: impl Fn() -> u64 + 'static) -> impl Fn() -> u64 + Copy + 'static {
    let tween = Tween::new(0.);
    let last = stored(None::<K>);
    let target = stored(None::<f32>);
    effect(move || {
        let (key, n, reduce) = (site(), count() as f32, reduced());
        let same = last.with(|l| l.replace(key)).is_some_and(|k| last.with(|l| l.as_ref() == Some(&k)));
        let moved = target.with(|t| t.replace(n)) != Some(n);
        if !same || reduce {
            tween.from_to(n, n, Duration::ZERO);
        } else if moved {
            tween.from_to(tween.get_untracked(), n, ROLL);
        }
    });
    move || browser_core::motion::rolled(tween.get())
}

/// The share to show for `share`, from 0 to 1: it eases forward and drops back at once, so it
/// never runs backwards; Reduce Motion jumps.
pub fn progressing(share: impl Fn() -> f32 + 'static) -> impl Fn() -> f32 + Copy + 'static {
    let tween = Tween::new(0.);
    let target = stored(None::<f32>);
    effect(move || {
        let (to, from) = (share(), tween.get_untracked());
        match target.with(|t| t.replace(to)) {
            _ if reduced() => tween.from_to(to, to, Duration::ZERO),
            Some(last) if last == to => {}
            Some(_) if to >= from => tween.from_to(from, to, SLIDE),
            _ => tween.from_to(to, to, Duration::ZERO),
        }
    });
    move || tween.get()
}

/// The sidebar's slide: how far it is shown, and the width the page area keeps while it moves, so
/// the page is laid out once (`browser_core::layout::sliding_width`) and takes its new width when
/// the slide ends. A toggle mid-way turns back from where the sidebar stands.
#[derive(Clone, Copy)]
pub struct Slide {
    at: Tween,
    held: Signal<Option<f32>>,
}

impl Slide {
    pub fn new(shown: bool) -> Self {
        let slide = Self { at: Tween::new(f32::from(u8::from(shown))), held: signal(None) };
        effect(move || {
            let at = slide.at.get();
            if (at == 0. || at == 1.) && !slide.at.moving() && slide.held.get_untracked().is_some() {
                slide.held.set(None);
            }
        });
        slide
    }

    /// How far the sidebar is shown, from 0 to 1.
    pub fn shown(&self) -> f32 {
        self.at.get()
    }

    pub fn held(&self) -> Option<f32> {
        self.held.get()
    }

    /// Slides to `shown`; `width` is the page area's width now, `full` what the sidebar takes of it.
    pub fn to(&self, shown: bool, width: f32, full: f32) {
        let (at, end) = (self.at.get_untracked(), f32::from(u8::from(shown)));
        if !self.at.moving() && at != end && !reduced() {
            self.held.set(Some(browser_core::layout::sliding_width(width, at, full, true)));
        }
        self.at.to(end, SLIDE);
        if !self.at.moving() && self.held.get_untracked().is_some() {
            self.held.set(None);
        }
    }

    /// Puts the sidebar at `shown` at once.
    pub fn set(&self, shown: bool) {
        if self.held.get_untracked().is_some() {
            self.held.set(None);
        }
        let end = f32::from(u8::from(shown));
        self.at.from_to(end, end, Duration::ZERO);
    }
}

pub type Shares<K> = Vec<(K, browser_core::split::Share)>;

/// The panes on screen moving from where they were drawn to their places, frame by frame
/// (`browser_core::split::tween`): a pane new to the screen grows out of its outer edge with its
/// page held back. The drawn layout is worked out once per frame.
#[derive(Clone, Copy)]
pub struct PaneMotion<K: 'static> {
    moves: Signal<Option<(Shares<K>, Shares<K>)>>,
    t: Tween,
    drawn: Memo<Option<Shares<K>>>,
}

impl<K: PartialEq + Copy + 'static> Default for PaneMotion<K> {
    fn default() -> Self {
        let (moves, t) = (signal(None::<(Shares<K>, Shares<K>)>), Tween::new(1.));
        let drawn = computed(move || {
            let t = t.get();
            (t < 1.).then(|| moves.with(|m| m.as_ref().map(|(from, to)| browser_core::split::tween(from, to, t)))).flatten()
        });
        Self { moves, t, drawn }
    }
}

impl<K: PartialEq + Copy + 'static> PaneMotion<K> {
    /// Moves the panes to `to` from where they are drawn, or from `from` when they rest.
    pub fn start(&self, from: Shares<K>, to: Shares<K>) {
        let from = self.drawn.get_untracked().unwrap_or(from);
        self.moves.set(Some((from, to)));
        self.t.from_to(0., 1., SLIDE);
    }

    /// Where `key`'s pane is drawn while the panes move.
    pub fn share(&self, key: K) -> Option<browser_core::split::Share> {
        self.drawn.with(|d| d.as_ref()?.iter().find(|(k, _)| *k == key).map(|(_, share)| *share))
    }

    /// How far `key`'s page shows.
    pub fn alpha(&self, key: K) -> f32 {
        let t = self.t.get();
        let new = t < 1. && self.moves.with(|m| m.as_ref().is_some_and(|(from, _)| !from.iter().any(|(k, _)| *k == key)));
        if new { held_back(t) } else { 1. }
    }
}

/// How far the page of a pane new to the screen shows at progress `t` of its move: held back until
/// the pane is nearly its full size, so the page does not reflow in sight through every width.
pub fn held_back(t: f32) -> f32 {
    const LATE: f32 = 0.6;
    ((t - LATE) / (1. - LATE)).clamp(0., 1.)
}

#[derive(Clone, Copy)]
struct Leg {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Leg {
    fn at(&self, now: Instant) -> (f32, bool) {
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32();
        if t >= 1. {
            return (self.to, true);
        }
        (browser_core::layout::slide_at(self.from, self.to, browser_core::motion::spring(t)), false)
    }
}

/// What `value` holds while it is `Some`, built by `content` once each time it comes: it fades
/// in, and when `value` turns `None` it fades out, still showing what it last held, before it
/// goes. What `instant` names (a private space's) and anything under Reduce Motion comes and
/// goes at once, so nothing of it stays on screen after it is gone.
pub fn presence<T, V>(
    value: impl Fn() -> Option<T> + 'static,
    instant: impl Fn(&T) -> bool + 'static,
    content: impl Fn(ReadSignal<T>) -> V + 'static,
) -> AnyElement
where
    T: Clone + PartialEq + 'static,
    V: Element + IntoElements + 'static,
{
    presence_with(value, instant, move |current, fade| content(current).bind_motion(&fade))
}

pub fn presence_sprung<T, V>(
    value: impl Fn() -> Option<T> + 'static,
    instant: impl Fn(&T) -> bool + 'static,
    content: impl Fn(ReadSignal<T>) -> V + 'static,
) -> AnyElement
where
    T: Clone + PartialEq + 'static,
    V: Element + IntoElements + 'static,
{
    shown_while(value, instant, true, move |current, fade| content(current).bind_motion(&fade))
}

/// `presence` that hands `content` its fade to bind where it shows, for content drawn elsewhere
/// than where it is built (an overlay).
pub fn presence_with<T, V>(
    value: impl Fn() -> Option<T> + 'static,
    instant: impl Fn(&T) -> bool + 'static,
    content: impl Fn(ReadSignal<T>, Motion) -> V + 'static,
) -> AnyElement
where
    T: Clone + PartialEq + 'static,
    V: IntoElements + 'static,
{
    shown_while(value, instant, false, content)
}

fn shown_while<T, V>(
    value: impl Fn() -> Option<T> + 'static,
    instant: impl Fn(&T) -> bool + 'static,
    sprung: bool,
    content: impl Fn(ReadSignal<T>, Motion) -> V + 'static,
) -> AnyElement
where
    T: Clone + PartialEq + 'static,
    V: IntoElements + 'static,
{
    let shown = computed(value);
    let kept = signal(shown.get_untracked());
    let fade = motion();
    let going: Stored<Option<Spawned<()>>> = stored(None);
    effect(move || {
        let now = shown.get();
        untracked(|| {
            let returning = going.replace(None).map(Spawned::cancel).is_some();
            let last = kept.get_untracked();
            let quick = now.as_ref().or(last.as_ref()).is_some_and(|t| reduced() || instant(t));
            match fade_for(last.is_some(), returning, now.is_some(), quick) {
                Fade::In if sprung => drop(fade.play(arriving())),
                Fade::In => drop(fade.play(eased(FADE).values(MotionChannel::Opacity, [0., 1.]))),
                Fade::Shown => {
                    fade.stop();
                    fade.value(MotionChannel::Opacity).set(1.);
                }
                Fade::Out => {
                    drop(fade.play(eased(EXIT).values(MotionChannel::Opacity, [1., 0.])));
                    going.replace(Some(set_timeout(EXIT, move || kept.set(None))));
                    return;
                }
                Fade::Still => {}
            }
            if now.is_some() || quick {
                kept.set(now);
            }
        })
    });
    let on = computed(move || kept.with(Option::is_some));
    when(
        move || on.get(),
        move || {
            let Some(first) = kept.get_untracked() else { unreachable!("shown while kept") };
            let current = signal(first);
            effect(move || {
                if let Some(t) = kept.get() {
                    current.set(t);
                }
            });
            content(current.read_only(), fade)
        },
    )
    .into_element()
}

#[derive(Debug, PartialEq)]
enum Fade {
    In,
    /// Shown at once at full opacity, whatever an exit left.
    Shown,
    Out,
    Still,
}

fn fade_for(kept: bool, returning: bool, shown: bool, quick: bool) -> Fade {
    match (shown, quick) {
        (true, true) => Fade::Shown,
        (true, false) if returning || !kept => Fade::In,
        (false, false) if kept => Fade::Out,
        _ => Fade::Still,
    }
}

/// The selected row's fill as a layer of its own: it swells from the row's middle as `lit` turns
/// on and fades as it turns off.
pub fn highlight(lit: impl Fn() -> bool + Copy + 'static, fill: impl IntoReactive<AdaptiveColor>, radius: f32) -> View {
    view()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .bg(fill)
        .raised()
        .opacity(move || f32::from(u8::from(lit())))
        .scale_x(move || if lit() { 1. } else { 0.9_f32 })
        .scale_y(move || if lit() { 1. } else { 0.25_f32 })
        .transition()
        .duration(|| transition_ms(browser_core::motion::SLIDE_TO))
        .ease_out()
}

pub fn pop_out(shown: Motion, from: f32, then: impl FnOnce() + 'static) {
    if reduced() {
        then();
        return;
    }
    drop(shown.play(eased(EXIT).values(MotionChannel::Opacity, [from, 0.]).values(MotionChannel::TranslateY, [0., RISE])));
    drop(set_timeout(EXIT, then));
}

pub fn fade_in() -> Motion {
    entering(eased(FADE).values(MotionChannel::Opacity, [0., 1.]))
}

pub fn slide_up(distance: f32) -> Motion {
    entering(eased(SLIDE).values(MotionChannel::TranslateY, [distance, 0.]))
}

const ORIGIN_STEPS: u16 = 24;

/// The frames of an entry from `origin` to rest, or of an exit back to it, as move across, move
/// down, scale and opacity.
pub fn origin_frames(origin: browser_core::motion::Origin, leaving: bool) -> Vec<(f32, f32, f32, f32)> {
    (0..=ORIGIN_STEPS).map(|i| f32::from(i) / f32::from(ORIGIN_STEPS)).map(|t| if leaving { origin.leaving(t) } else { origin.entering(t) }).collect()
}

fn origin_spec(origin: browser_core::motion::Origin, leaving: bool) -> MotionSpec {
    let frames = origin_frames(origin, leaving);
    let column = |pick: fn(&(f32, f32, f32, f32)) -> f32| frames.iter().map(pick).collect::<Vec<_>>();
    MotionSpec::new(KeyframeTiming::new(ms(if leaving { EXIT } else { SETTLE })).easing(Easing::Linear))
        .values(MotionChannel::TranslateX, column(|f| f.0))
        .values(MotionChannel::TranslateY, column(|f| f.1))
        .values(MotionChannel::Scale, column(|f| f.2))
        .values(MotionChannel::Opacity, column(|f| f.3))
}

#[derive(Clone, Copy)]
enum From {
    Control(Option<ElementRef>, Option<[f32; 4]>),
    Bottom,
}

/// A pop-up, menu or card that grows out of the control that opened it, or a new tab that comes up
/// from the bottom, and goes back the way it came. It waits hidden until it is laid out, then plays
/// from where its origin is measured; under Reduce Motion it shows in place.
#[derive(Clone, Copy)]
pub struct Grow {
    motion: Motion,
    at: ElementRef,
    origin: Stored<browser_core::motion::Origin>,
}

impl Grow {
    /// Out of what was just pressed.
    pub fn from_press() -> Self {
        Self::start(From::Control(None, press_rect()))
    }

    /// Out of `control`, or what was just pressed when `control` cannot be measured.
    pub fn from_control(control: ElementRef) -> Self {
        Self::start(From::Control(Some(control), press_rect()))
    }

    fn start(from: From) -> Self {
        let grow = Self::idle();
        grow.enter(from);
        grow
    }

    fn idle() -> Self {
        Grow { motion: motion(), at: element_ref(), origin: stored(browser_core::motion::Origin::IN_PLACE) }
    }

    fn enter(self, from: From) {
        self.origin.replace(browser_core::motion::Origin::IN_PLACE);
        if reduced() || matches!(from, From::Control(None, None)) {
            self.motion.reset();
            if !reduced() {
                self.motion.entering(arriving());
            }
            return;
        }
        self.motion.value(MotionChannel::Opacity).set(0.);
        drop(set_timeout(Duration::ZERO, move || drop(spawn(self.measure(from)))));
    }

    fn rest(self) {
        self.origin.replace(browser_core::motion::Origin::IN_PLACE);
        self.motion.stop();
        self.motion.reset();
    }

    async fn measure(self, from: From) {
        let rect = |m: Measurement| [m.page.x.0, m.page.y.0, m.frame.size.width.0, m.frame.size.height.0];
        let shown = self.at.measure().await.map(rect);
        let origin = match (from, shown) {
            (_, None) => None,
            (From::Bottom, Some(shown)) => Some(browser_core::motion::Origin::bottom(shown, window().height.0)),
            (From::Control(control, pressed), Some(shown)) => {
                let control = match control {
                    Some(c) => c.measure().await.map(rect).filter(|r| r[2] > 0. && r[3] > 0.).or(pressed),
                    None => pressed,
                };
                control.map(|c| browser_core::motion::Origin::control(c, shown))
            }
        };
        let origin = origin.unwrap_or(browser_core::motion::Origin::IN_PLACE).or_in_place(reduced());
        self.origin.replace(origin);
        if origin == browser_core::motion::Origin::IN_PLACE {
            self.motion.reset();
        } else {
            self.motion.entering(origin_spec(origin, false));
        }
    }

    pub fn bind<E: Element>(self, element: E) -> E {
        element.element_ref(&self.at).bind_motion(&self.motion)
    }

    /// Back into where it came from, then `then`.
    pub fn leave(self, then: impl FnOnce() + 'static) {
        drop(self.leaving(then));
    }

    fn leaving(self, then: impl FnOnce() + 'static) -> Option<Spawned<()>> {
        let origin = self.origin.get().or_in_place(reduced());
        if origin == browser_core::motion::Origin::IN_PLACE {
            then();
            return None;
        }
        drop(self.motion.play(origin_spec(origin, true)));
        Some(set_timeout(EXIT, then))
    }

    /// Plays `leave` once `leaving` turns on, for an element whose going is timed elsewhere
    /// (`presence`).
    pub fn leave_when(self, leaving: impl Fn() -> bool + 'static) -> Self {
        let was = Cell::new(browser_core::motion::Onset::default());
        effect(move || {
            if turned_on(&was, leaving()) {
                untracked(|| self.leave(|| {}));
            }
        });
        self
    }
}

/// Something that stays built and shows while `shown` holds (a field and its list, a page): each
/// time it shows for a new tab (`opening_new_tab`) it comes up from the bottom, and when it then
/// goes it sinks back down before it hides. Otherwise it shows and hides in place. `leaves` false
/// keeps it on screen once `shown` ends (a bar that stays), so only its entry moves.
#[derive(Clone, Copy)]
pub struct Rise {
    grow: Grow,
    visible: Signal<bool>,
}

impl Rise {
    pub fn new(shown: impl Fn() -> bool + 'static, leaves: bool) -> Self {
        let rise = Rise { grow: Grow::idle(), visible: signal(untracked(&shown)) };
        let was = Cell::new(browser_core::motion::Onset::default());
        let going: Stored<Option<Spawned<()>>> = stored(None);
        effect(move || {
            let now = shown();
            let began = turned_on(&was, now);
            untracked(|| {
                if let Some(old) = going.replace(None) {
                    old.cancel();
                }
                if now {
                    rise.visible.set(true);
                    if began {
                        if new_tab_rise() {
                            rise.grow.enter(From::Bottom);
                        } else {
                            rise.grow.rest();
                        }
                    }
                } else if leaves && rise.visible.get_untracked() {
                    let hide = move || {
                        rise.visible.set(false);
                        rise.grow.rest();
                    };
                    going.replace(rise.grow.leaving(hide));
                }
            })
        });
        rise
    }

    /// Whether it is on screen: while shown, and while it sinks after.
    pub fn visible(self) -> bool {
        self.visible.get()
    }

    pub fn bind<E: Element>(self, element: E) -> E {
        self.grow.bind(element)
    }
}

/// `Grow::bind` in a chain of styles.
pub trait Grows: Element {
    fn grows(self, grow: Grow) -> Self {
        grow.bind(self)
    }

    fn rises(self, rise: Rise) -> Self {
        rise.bind(self)
    }
}

impl<E: Element> Grows for E {}

pub fn fade_to(opacity: f32) -> Motion {
    entering(eased(SLIDE).values(MotionChannel::Opacity, [0., opacity]))
}

pub fn transition_ms(duration: Duration) -> f32 {
    if reduced() { 0. } else { ms(duration) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_runs_only_in_the_foreground_without_reduce_motion() {
        assert!(animates(false, Lifecycle::Active));
        assert!(!animates(true, Lifecycle::Active));
        assert!(!animates(false, Lifecycle::Inactive));
        assert!(!animates(false, Lifecycle::Background));
    }

    #[test]
    fn touching_resets_the_time_since_input() {
        touched();
        assert!(since_input() < Duration::from_secs(1));
    }

    #[test]
    fn the_durations_match_the_gpui_motion() {
        for name in ["POP", "FADE", "EXIT", "SLIDE", "TAB_IN", "STAGGER", "SWEEP", "SETTLE", "POPUP_TRAVEL"] {
            assert!(!include_str!("../../crates/ui/src/motion.rs").contains(&format!("pub const {name}:")), "{name} has one definition, in browser-core");
        }
        assert_eq!((ms(POP), layout(SLIDE).duration_ms), (160., 280.));
    }

    #[test]
    fn the_durations_are_the_shared_motion_constants() {
        use browser_core::motion as core;
        let source = include_str!("motion.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!source.contains(": Duration = Duration::from"), "durations have one definition, in browser-core");
        let timings = [
            (staggered(0).timing.duration_ms, core::POP),
            (staggered(1).timing.delay_ms, core::STAGGER),
            (springing(MotionChannel::TranslateX, 1.).timing.duration_ms, core::TAB_IN),
            (shake().timing.duration_ms, browser_core::palette::SHAKE),
            (spin().timing.duration_ms, core::SPIN_TURN),
            (layout(SLIDE).duration_ms, core::SLIDE),
            (layout(EXIT).duration_ms, core::EXIT),
            (layout(FADE).duration_ms, core::FADE),
        ];
        for (nsh, shared) in timings {
            assert_eq!(nsh, shared.as_secs_f32() * 1000.);
        }
    }

    #[test]
    fn a_spring_in_starts_away_and_lands_in_place() {
        let spec = springing(MotionChannel::TranslateX, -SWEEP);
        let ends: Vec<_> = spec.tracks.iter().map(|(channel, frames)| (*channel, nsh_core::animation::keyframe_ends(frames, &spec.timing))).collect();
        assert_eq!(ends, [(MotionChannel::TranslateX, Some((-SWEEP, 0.))), (MotionChannel::Opacity, Some((0., 1.)))]);
        assert_eq!((staggered(2).timing.delay_ms, staggered(20).timing.delay_ms), (ms(STAGGER) * 2., ms(STAGGER) * 8.));
    }

    #[test]
    fn a_popup_rises_past_its_place_while_its_opacity_only_climbs() {
        let spec = arriving();
        let track = |channel| spec.tracks.iter().find(|(c, _)| *c == channel).map(|(_, frames)| frames.iter().map(|f| f.value).collect::<Vec<f32>>()).unwrap();
        let (rise, shown) = (track(MotionChannel::TranslateY), track(MotionChannel::Opacity));
        assert_eq!((rise[0], rise[rise.len() - 1], shown[0], shown[shown.len() - 1]), (POPUP_TRAVEL, 0., 0., 1.));
        assert!(rise.iter().any(|y| *y < 0.), "it swings past its place");
        assert!(shown.windows(2).all(|w| w[0] <= w[1] && w[1] <= 1.));
        assert_eq!(spec.timing.duration_ms, ms(SETTLE));
    }

    #[test]
    fn a_popup_fades_and_sinks_as_it_goes() {
        let spec = sinking();
        let ends: Vec<_> = spec.tracks.iter().map(|(channel, frames)| (*channel, nsh_core::animation::keyframe_ends(frames, &spec.timing))).collect();
        assert_eq!(ends, [(MotionChannel::Opacity, Some((1., 0.))), (MotionChannel::TranslateY, Some((0., POPUP_TRAVEL)))]);
        assert_eq!(spec.timing.duration_ms, ms(EXIT));
    }

    #[test]
    fn only_what_joins_the_same_place_has_arrived() {
        assert_eq!(arrived((1, &[1, 2]), (1, &[2, 3, 1])), [3]);
        assert!(arrived((1, &[1]), (2, &[2, 3])).is_empty());
    }

    #[test]
    fn an_arrival_adds_up_until_its_row_takes_it_once() {
        let mut pending = Vec::new();
        assert!(pend(&mut pending, (1, &[1][..]), (1, &[1, 2][..])));
        assert!(!pend(&mut pending, (1, &[1, 2][..]), (1, &[1, 2][..])), "a page event brings nothing new");
        assert_eq!(pending, [2], "and keeps what came before the rows were built");
        assert!(take(&mut pending, 2) && !take(&mut pending, 2), "a rebuild of the row does not play it again");
        pend(&mut pending, (1, &[1][..]), (1, &[1, 3][..]));
        assert!(!pend(&mut pending, (1, &[1, 3][..]), (2, &[4][..])) && pending.is_empty(), "a switch drops what the old place brought");
    }

    #[test]
    fn a_leaving_row_stays_where_it_stood() {
        let gone = leaving(&["a", "b", "c"], &["b"], |r| Some(*r));
        assert_eq!(gone, [(1, "b")]);
        assert_eq!(with_leaving(&["a", "c"], &gone), [(false, "a"), (true, "b"), (false, "c")]);
        assert_eq!(with_leaving(&["a"], &[(5, "z")]), [(false, "a"), (true, "z")], "past the end it goes last");
    }

    #[test]
    fn a_row_rises_once_per_opening() {
        let mut state = (true, Vec::new());
        assert!(rises(&mut state, 0) && rises(&mut state, 1));
        assert!(!rises(&mut state, 0), "a keystroke right after opening rebuilds the row without motion");
        state.0 = false;
        assert!(!rises(&mut state, 2), "rows that come after the opening frame show at once");
        assert!(!rises(&mut (false, Vec::new()), 0), "a list not opened plays nothing");
    }

    #[test]
    fn a_quick_show_after_an_exit_is_fully_visible() {
        assert_eq!(fade_for(true, true, true, true), Fade::Shown, "a private or reduced show after an exit sets opacity back to 1");
        assert_eq!(fade_for(false, false, true, true), Fade::Shown);
        assert_eq!(fade_for(true, true, true, false), Fade::In, "a show during the exit fades back in");
        assert_eq!(fade_for(false, false, true, false), Fade::In);
        assert_eq!(fade_for(true, false, true, false), Fade::Still, "new content in place does not fade again");
        assert_eq!(fade_for(true, false, false, false), Fade::Out);
        assert_eq!(fade_for(true, false, false, true), Fade::Still, "a private one goes at once");
    }

    #[test]
    fn a_new_pane_holds_its_page_back_until_late() {
        assert_eq!((held_back(0.), held_back(0.6), held_back(1.)), (0., 0., 1.));
        assert!((held_back(0.8) - 0.5).abs() < 1e-6, "it shows over the last part of the move");
    }

    #[test]
    fn a_tween_eases_to_its_end_and_lands_there() {
        let start = Instant::now();
        let leg = Leg { from: 0.2, to: 1., start, duration: SLIDE };
        assert_eq!(leg.at(start), (0.2, false));
        let (mid, done) = leg.at(start + SLIDE / 2);
        assert!(mid > 0.6 && mid < 1. && !done, "{mid}");
        assert_eq!(leg.at(start + SLIDE * 2), (1., true));
        let back = Leg { from: 0.3, to: 0., start, duration: SLIDE.mul_f32(0.3) };
        assert_eq!(back.at(start + SLIDE), (0., true), "it lands exactly on its end, which callers compare with");
    }

    #[test]
    fn the_spinner_turns_once_per_turn_time() {
        let spin = spin();
        assert_eq!((spin.timing.duration_ms, spin.timing.iterations, spin.timing.easing), (900., None, Easing::Linear));
        let [(MotionChannel::Rotate, frames)] = spin.tracks.as_slice() else { panic!("{spin:?}") };
        assert_eq!(nsh_core::animation::keyframe_ends(frames, &spin.timing), Some((0., 360.)));
    }

    #[test]
    fn origin_frames_grow_out_of_the_origin_and_go_back_into_it() {
        let origin = browser_core::motion::Origin::control([0., 0., 20., 20.], [100., 100., 200., 100.]);
        let entry = origin_frames(origin, false);
        assert_eq!(entry.len(), usize::from(ORIGIN_STEPS) + 1);
        assert_eq!(entry[0], (origin.dx, origin.dy, origin.scale, 0.));
        let rest = entry[entry.len() - 1];
        assert!(rest.0.abs() < 1e-3 && rest.1.abs() < 1e-3 && (rest.2 - 1.).abs() < 1e-3 && rest.3 == 1., "{rest:?}");
        let exit = origin_frames(origin, true);
        assert_eq!(exit[0], (0., 0., 1., 1.));
        assert_eq!(exit[exit.len() - 1], (origin.dx, origin.dy, origin.scale, 0.));
        assert!(exit.windows(2).all(|w| w[1].3 <= w[0].3), "an exit only fades out");
    }

    #[test]
    fn in_place_frames_never_move() {
        for leaving in [false, true] {
            assert!(origin_frames(browser_core::motion::Origin::IN_PLACE, leaving).iter().all(|f| *f == (0., 0., 1., 1.)));
        }
    }

    #[test]
    fn origin_motion_takes_the_shared_durations() {
        let origin = browser_core::motion::Origin::bottom([0., 100., 10., 10.], 800.);
        assert_eq!(origin_spec(origin, false).timing.duration_ms, ms(browser_core::motion::SETTLE));
        assert_eq!(origin_spec(origin, true).timing.duration_ms, ms(browser_core::motion::EXIT));
    }
}
