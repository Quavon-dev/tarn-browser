// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub use browser_core::motion::{
    CONFIRM, EXIT, FADE, GLIDE, GROW, HOVER_IN, HOVER_OUT, KNOB_STRETCH, PAGE_SHIFT, POP, POPUP_TRAVEL, PRESS, RELOAD_SPIN, ROLL, SETTLE, SLIDE, SLIDE_TO,
    SPIN_TURN, STAGGER, SWEEP, TAB_IN, TAB_OUT, TILE_RISE, Tween, arrive, bounce, press_scale, spring,
};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Rgba, Styled, Window, div, px,
};

pub const SHAKE: Duration = browser_core::palette::SHAKE;
/// How soon after a pop-up closed a click on its button does not reopen it: the click that took
/// the focus from the pop-up has already closed it.
pub const REOPEN_GUARD: Duration = Duration::from_millis(300);

static REDUCE: AtomicBool = AtomicBool::new(false);

pub fn set_reduced(reduce: bool) {
    REDUCE.store(reduce, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCE.load(Ordering::Relaxed)
}

/// Runs `step` from 0 to 1 on the spring when the element first appears.
pub fn animate<E: IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    duration: Duration,
    reduce: bool,
    step: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    animate_linear(element, id, duration, reduce, move |e, t| step(e, spring(t)))
}

pub fn animate_linear<E: IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    duration: Duration,
    reduce: bool,
    step: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    if reduce {
        return element.into_any_element();
    }
    element.with_animation(id, Animation::new(duration), step).into_any_element()
}

pub fn phase(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}

pub fn stagger_in<E: Styled + IntoElement + 'static>(element: E, id: impl Into<ElementId>, ix: usize, reduce: bool) -> AnyElement {
    let total = stagger_length(ix);
    animate_linear(element, id, total, reduce, move |e, t| {
        let (shown, below) = staggered(total.mul_f32(t), ix);
        e.opacity(shown).relative().top(px(below))
    })
}

/// How long row `ix` of a list whose rows come in one after another takes, its wait included.
pub fn stagger_length(ix: usize) -> Duration {
    POP.mul_f32(1.4) + STAGGER * ix.min(8) as u32
}

/// Row `ix` of such a list `elapsed` into its arrival: its opacity, and how far below its place it is.
pub fn staggered(elapsed: Duration, ix: usize) -> (f32, f32) {
    let total = stagger_length(ix).as_secs_f32();
    let p = phase(elapsed.as_secs_f32() / total, (STAGGER * ix.min(8) as u32).as_secs_f32() / total, 1.);
    (spring(p), (1. - bounce(p)) * 6.)
}

pub fn pop_in<E: Styled + IntoElement + 'static>(element: E, id: impl Into<ElementId>, reduce: bool) -> AnyElement {
    rise_in(element, id, POPUP_TRAVEL, reduce)
}

pub fn rise_in<E: Styled + IntoElement + 'static>(element: E, id: impl Into<ElementId>, distance: f32, reduce: bool) -> AnyElement {
    animate_linear(element, id, SETTLE, reduce, move |e, t| {
        let (shown, ahead) = arrive(t);
        e.opacity(shown).relative().top(px(ahead * distance))
    })
}

/// Eased progress of a transition that started at `since`; 1 once `duration` has passed.
pub fn progress(since: Instant, duration: Duration) -> f32 {
    spring((since.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.))
}

/// Moves the pop-up window in `open` to `leaving` for its exit. Returns it, and the older window it
/// replaces there, which goes at once so no two exits overlap.
pub fn start_exit<H: Copy>(open: &mut Option<H>, leaving: &mut Option<H>) -> Option<(H, Option<H>)> {
    let window = open.take()?;
    Some((window, leaving.replace(window)))
}

/// The reverse of `pop_in` at progress `t`: fades out while sinking a few points.
pub fn pop_out<E: Styled>(element: E, t: f32) -> E {
    element.opacity(1. - t).relative().top(px(t * POPUP_TRAVEL))
}

pub fn popover_motion<E: Styled + IntoElement + 'static>(element: E, id: &'static str, closing: bool, reduce: bool) -> AnyElement {
    if closing {
        animate(element, (id, 1u64), EXIT, reduce, |e, t| e.opacity(1. - t).top(px(POPUP_TRAVEL * t)))
    } else {
        animate_linear(element, (id, 0u64), SETTLE, reduce, |e, t| e.opacity(arrive(t).0).top(px(POPUP_TRAVEL * (1. - spring(t)))))
    }
}

/// Shakes `element` sideways once when it first appears with this `id`; a new id shakes it again.
pub fn shake<E: Styled + IntoElement + 'static>(element: E, id: impl Into<ElementId>, reduce: bool) -> AnyElement {
    animate_linear(element, id, SHAKE, reduce, |e, t| e.relative().left(px(browser_core::palette::shake(t))))
}

pub fn fade_in<E: Styled + IntoElement + 'static>(element: E, id: impl Into<ElementId>, reduce: bool) -> AnyElement {
    animate(element, id, FADE, reduce, |e, t| e.opacity(t))
}

/// How long `step` takes to carry `element` to a new `target`; reduced motion jumps.
fn length(duration: Duration) -> Duration {
    if reduced() { Duration::ZERO } else { duration }
}

/// Builds `element` with a value heading for `target`: when `target` changes, the value moves on
/// from wherever it is, so a change that arrives midway turns round instead of jumping.
pub fn transition<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    target: f32,
    duration: Duration,
    element: E,
    step: impl Fn(E, f32) -> E + 'static,
) -> Transition<E> {
    Transition { id: id.into(), target, duration, forward: false, element: Some(element), step: Box::new(step) }
}

/// `transition` for a share done: it eases forward and drops back at once, never running back.
pub fn progress_to<E: IntoElement + 'static>(id: impl Into<ElementId>, target: f32, element: E, step: impl Fn(E, f32) -> E + 'static) -> Transition<E> {
    Transition { forward: true, ..transition(id, target, SLIDE, element, step) }
}

/// `element` with a count that rolls through the numbers between when `n` changes.
pub fn rolling<E: IntoElement + 'static>(id: impl Into<ElementId>, n: u64, element: E, step: impl Fn(E, u64) -> E + 'static) -> Transition<E> {
    transition(id, n as f32, ROLL, element, move |e, v| step(e, browser_core::motion::rolled(v)))
}

pub struct Transition<E> {
    id: ElementId,
    target: f32,
    forward: bool,
    duration: Duration,
    element: Option<E>,
    step: Box<dyn Fn(E, f32) -> E>,
}

impl<E: IntoElement + 'static> IntoElement for Transition<E> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<E: IntoElement + 'static> Element for Transition<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, AnyElement) {
        let now = Instant::now();
        let (target, duration, forward) = (self.target, length(self.duration), self.forward);
        let (value, moving) = window.with_element_state(id.expect("a transition has an id"), |tween: Option<Tween>, _| {
            let mut tween = tween.unwrap_or_else(|| Tween::at(target, now));
            if forward {
                browser_core::motion::eased_progress(&mut tween, target, duration, now);
            } else {
                tween.retarget(target, duration, now);
            }
            ((tween.value(now), !tween.settled(now)), tween)
        });
        if moving {
            window.request_animation_frame();
        }
        let element = self.element.take().expect("laid out once");
        let mut element = (self.step)(element, value).into_any_element();
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

/// A fill behind its parent's content that fades in while `on` and out when it turns off, from
/// wherever it is: a selection or active state that blends instead of snapping. The parent needs
/// an id and `relative()`.
pub fn state_fill(on: bool, color: Rgba, radius: f32) -> Transition<gpui::Div> {
    transition("state-fill", on as u8 as f32, SLIDE_TO, div().absolute().inset_0().rounded(px(radius)).bg(color), |d, t| d.opacity(t))
}

/// A fill over its parent that fades in while the pointer rests on it and deepens while it is
/// pressed, and fades back out from wherever it got to. The parent needs an id and `relative()`;
/// it keeps its own click handling, since the fill takes no clicks.
pub fn hover_fill(radius: f32) -> Hover<gpui::Div> {
    hover_fill_with(radius, crate::theme::Theme::hover(), crate::theme::Theme::pressed())
}

pub fn hover_fill_with(radius: f32, hover: Rgba, pressed: Rgba) -> Hover<gpui::Div> {
    hover_fill_in(div().rounded(px(radius)), hover, pressed)
}

/// `hover_fill_with` in the shape of `fill`, such as a row with only some corners rounded.
pub fn hover_fill_in(fill: gpui::Div, hover: Rgba, pressed: Rgba) -> Hover<gpui::Div> {
    let clear = Rgba { a: 0., ..hover };
    on_pointer("hover-fill", fill.absolute().inset_0(), move |d, hovered, held| d.bg(mix(mix(clear, hover, hovered), pressed, held)))
}

pub fn press_fill(radius: f32) -> Hover<gpui::Div> {
    press_fill_with(radius, crate::theme::Theme::hover(), crate::theme::Theme::pressed())
}

pub fn press_fill_with(radius: f32, hover: Rgba, pressed: Rgba) -> Hover<gpui::Div> {
    let clear = Rgba { a: 0., ..hover };
    on_pointer("hover-fill", div().rounded(px(radius)).absolute().inset_0(), move |d, hovered, held| {
        pressed_in(d.bg(mix(mix(clear, hover, hovered), pressed, held)), held)
    })
}

pub fn press_body(body: gpui::Div) -> Hover<gpui::Div> {
    on_pointer("press-body", body.absolute().inset_0(), |d, _, held| pressed_in(d, held))
}

fn pressed_in<E: Styled>(element: E, held: f32) -> E {
    let inset = gpui::relative((1. - press_scale(held, reduced())) / 2.);
    element.top(inset).bottom(inset).left(inset).right(inset)
}

/// `element`'s text colour eases from `rest` to `hover` while the pointer is on it.
pub fn hover_text<E: Styled + IntoElement + 'static>(id: impl Into<ElementId>, element: E, rest: Rgba, hover: Rgba) -> Hover<E> {
    on_pointer(id, element, move |e, hovered, _| e.text_color(mix(rest, hover, hovered)))
}

/// Builds `element` with how far the pointer's hover and press have eased in, each 0 to 1, from
/// wherever they got to: a hover's colour or opacity blends instead of snapping. It passes styling,
/// children and handlers on to `element`, so it stands in for it.
pub fn on_pointer<E: IntoElement + 'static>(id: impl Into<ElementId>, element: E, step: impl Fn(E, f32, f32) -> E + 'static) -> Hover<E> {
    Hover { id: id.into(), element: Some(element), step: Box::new(step) }
}

pub struct Hover<E> {
    id: ElementId,
    element: Option<E>,
    step: Box<dyn Fn(E, f32, f32) -> E>,
}

impl<E> Hover<E> {
    fn inner(&mut self) -> &mut E {
        self.element.as_mut().expect("built before layout")
    }
}

impl<E: Styled> Styled for Hover<E> {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.inner().style()
    }
}

impl<E: gpui::InteractiveElement> gpui::InteractiveElement for Hover<E> {
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.inner().interactivity()
    }
}

impl<E: gpui::StatefulInteractiveElement> gpui::StatefulInteractiveElement for Hover<E> {}

impl<E: gpui::ParentElement> gpui::ParentElement for Hover<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner().extend(elements);
    }
}

#[derive(Clone)]
pub struct Pointer {
    hover: Tween,
    press: Tween,
    hovered: Rc<Cell<bool>>,
    pressed: Rc<Cell<bool>>,
}

impl<E: IntoElement + 'static> IntoElement for Hover<E> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// `to` laid over `from` at `t`, 0 to 1.
pub fn mix(from: Rgba, to: Rgba, t: f32) -> Rgba {
    let at = |a: f32, b: f32| a + (b - a) * t;
    Rgba { r: at(from.r, to.r), g: at(from.g, to.g), b: at(from.b, to.b), a: at(from.a, to.a) }
}

impl<E: IntoElement + 'static> Element for Hover<E> {
    type RequestLayoutState = (AnyElement, Pointer);
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let now = Instant::now();
        let pointer = window.with_element_state(id.expect("a hover has an id"), |pointer: Option<Pointer>, _| {
            let mut p =
                pointer.unwrap_or_else(|| Pointer { hover: Tween::at(0., now), press: Tween::at(0., now), hovered: Rc::default(), pressed: Rc::default() });
            let hovered = p.hovered.get();
            p.hover.retarget(hovered as u8 as f32, length(if hovered { HOVER_IN } else { HOVER_OUT }), now);
            let pressed = p.pressed.get() && hovered;
            p.press.retarget(pressed as u8 as f32, length(if pressed { PRESS } else { SETTLE }), now);
            (p.clone(), p)
        });
        if !pointer.hover.settled(now) || !pointer.press.settled(now) {
            window.request_animation_frame();
        }
        let element = self.element.take().expect("laid out once");
        let mut element = (self.step)(element, pointer.hover.value(now), pointer.press.value(now)).into_any_element();
        (element.request_layout(window, cx), (element, pointer))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (element, _): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        element.prepaint(window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (element, pointer): &mut Self::RequestLayoutState,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
        let (hovered, pressed) = (pointer.hovered.clone(), pointer.pressed.clone());
        // A row that moved under a resting pointer counts as hovered without a move event.
        if hitbox.is_hovered(window) != hovered.get() {
            hovered.set(!hovered.get());
            // `refresh` does nothing while painting; the next frame picks the change up.
            window.request_animation_frame();
        }
        let hit = hitbox.clone();
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && hit.is_hovered(window) != hovered.get() {
                hovered.set(!hovered.get());
                window.refresh();
            }
        });
        let left = pointer.hovered.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, _, window, _| {
            if left.replace(false) {
                window.refresh();
            }
        });
        let (hit, down) = (hitbox.clone(), pressed.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && hit.is_hovered(window) {
                down.set(true);
                window.refresh();
            }
        });
        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
            if phase == DispatchPhase::Capture && pressed.replace(false) {
                window.refresh();
            }
        });
    }
}

/// `element` drawn where `reflow` says while it glides to a new place after a re-sort.
pub fn reflow<E: IntoElement + 'static>(reflow: Rc<std::cell::RefCell<browser_core::motion::Reflow>>, key: u64, fade_in: bool, element: E) -> Reflowing {
    Reflowing { reflow, key, fade_in, element: Some(element.into_any_element()), opacity: 1. }
}

thread_local! {
    static REFLOW_PARENT: Cell<(f32, f32)> = const { Cell::new((0., 0.)) };
}

pub struct Reflowing {
    reflow: Rc<std::cell::RefCell<browser_core::motion::Reflow>>,
    key: u64,
    fade_in: bool,
    element: Option<AnyElement>,
    opacity: f32,
}

impl IntoElement for Reflowing {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Reflowing {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, AnyElement) {
        let mut element = self.element.take().expect("laid out once");
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A row inside a gliding card is placed by where it sits without the card's glide.
        let parent = REFLOW_PARENT.get();
        let at = (f32::from(bounds.origin.x) - parent.0, f32::from(bounds.origin.y) - parent.1);
        let placed = self.reflow.borrow_mut().place(self.key, at, self.fade_in, Instant::now());
        if placed.moving {
            window.request_animation_frame();
        }
        self.opacity = placed.opacity;
        // The card's glide already carries the row; the row adds only what is its own. A row with
        // no earlier place travels with its card.
        let (x, y) = if placed.fresh { parent } else { placed.offset };
        REFLOW_PARENT.set((x, y));
        window.with_element_offset(gpui::point(px(x - parent.0), px(y - parent.1)), |window| element.prepaint(window, cx));
        REFLOW_PARENT.set(parent);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let opacity = (self.opacity < 1.).then_some(self.opacity);
        window.with_element_opacity(opacity, |window| element.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{phase, progress};

    #[test]
    fn a_pop_up_swings_less_than_its_window_inset() {
        let deepest = (0..=100).map(|i| super::arrive(i as f32 / 100.).1).fold(0., f32::min);
        assert!(super::POPUP_TRAVEL * (1. - deepest) < crate::controls::POPOVER_INSET);
        assert_eq!(super::arrive(1.), (1., 0.));
    }

    #[test]
    fn a_phase_runs_only_inside_its_share() {
        assert_eq!((phase(0.1, 0.2, 0.6), phase(0.4, 0.0, 0.8), phase(0.9, 0.2, 0.6)), (0., 0.5, 1.));
    }

    #[test]
    fn a_new_exit_cuts_the_one_still_playing() {
        let (mut open, mut leaving) = (Some(1), None);
        assert_eq!(super::start_exit(&mut open, &mut leaving), Some((1, None)));
        assert_eq!(super::start_exit(&mut open, &mut leaving), None);
        open = Some(2);
        assert_eq!(super::start_exit(&mut open, &mut leaving), Some((2, Some(1))));
        assert_eq!((open, leaving), (None, Some(2)));
    }

    #[test]
    fn progress_ends_at_one() {
        let since = Instant::now() - Duration::from_secs(1);
        assert_eq!(progress(since, Duration::from_millis(200)), 1.);
        assert!(progress(Instant::now(), Duration::from_secs(60)) < 0.01);
    }
}
