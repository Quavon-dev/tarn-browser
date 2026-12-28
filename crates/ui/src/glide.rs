// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::Instant;

use browser_core::motion::{Glide, HOVER_IN, HOVER_OUT, Span, Tween};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Div, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId,
    IntoElement, LayoutId, MouseExitEvent, MouseMoveEvent, ParentElement, Pixels, Rgba, Styled, Window, div, point, prelude::FluentBuilder, px, size,
};

use crate::motion::{mix, on_pointer, reduced, state_fill};
use crate::theme::Theme;

/// Where each spot inside the track being laid out or prepainted reports itself.
#[derive(Default)]
struct Spots {
    found: Vec<Found>,
    surfaces: Vec<Rc<Layer>>,
}

struct Found {
    bounds: Bounds<Pixels>,
    mask: ContentMask<Pixels>,
    selected: bool,
    key: u64,
    opacity: f32,
}

thread_local! {
    static TRACKS: RefCell<Vec<Rc<RefCell<Spots>>>> = const { RefCell::new(Vec::new()) };
}

fn in_track<R>(spots: &Rc<RefCell<Spots>>, f: impl FnOnce() -> R) -> R {
    TRACKS.with_borrow_mut(|t| t.push(spots.clone()));
    let result = f();
    TRACKS.with_borrow_mut(|t| t.pop());
    result
}

fn current() -> Option<Rc<RefCell<Spots>>> {
    TRACKS.with_borrow(|t| t.last().cloned())
}

/// A row of controls with one selection pill and one hover highlight drawn behind them, which
/// glide from control to control instead of each control lighting up on its own. A control
/// takes part through a `spot` child. `element` brings its style; the controls are added to the
/// track, so the highlights sit above `element`'s fill and below them, and a card among them
/// with a fill of its own shows them above it through a `surface` child.
pub fn track<E: IntoElement + 'static>(id: impl Into<ElementId>, element: E) -> Track<E> {
    Track { id: id.into(), element: Some(element), children: Vec::new(), pill: None, hover: None }
}

/// The controls go in as the track's own children, the first wrapped in the slot that paints the
/// highlights before it, so each keeps its index among the children, as a scroll handle counts.
pub struct Track<E> {
    id: ElementId,
    element: Option<E>,
    children: Vec<AnyElement>,
    pill: Option<Rc<dyn Fn() -> Div>>,
    hover: Option<Rc<dyn Fn() -> Div>>,
}

impl<E> Track<E> {
    /// Draws the selected spot's pill as `pill` builds it: its fill, edge and corners.
    pub fn pill(mut self, pill: impl Fn() -> Div + 'static) -> Self {
        self.pill = Some(Rc::new(pill));
        self
    }

    /// Draws a highlight under the pointer as `hover` builds it.
    pub fn hover(mut self, hover: impl Fn() -> Div + 'static) -> Self {
        self.hover = Some(Rc::new(hover));
        self
    }

    fn inner(&mut self) -> &mut E {
        self.element.as_mut().expect("built before layout")
    }
}

impl<E: Styled> Styled for Track<E> {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.inner().style()
    }
}

impl<E> ParentElement for Track<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl<E: gpui::InteractiveElement> gpui::InteractiveElement for Track<E> {
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.inner().interactivity()
    }
}

impl<E: gpui::StatefulInteractiveElement> gpui::StatefulInteractiveElement for Track<E> {}

impl<E: IntoElement + ParentElement + 'static> IntoElement for Track<E> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

#[derive(Clone)]
struct Motion {
    pill: Option<(Span, Span)>,
    pill_key: Option<u64>,
    hover: Option<Glide>,
    hover_key: Option<u64>,
    shown: Tween,
    hovered: Rc<Cell<Option<usize>>>,
}

pub struct Laid {
    element: AnyElement,
    spots: Rc<RefCell<Spots>>,
    slot: Rc<Layer>,
}

pub struct Painted {
    hitboxes: Vec<Hitbox>,
    hovered: Rc<Cell<Option<usize>>>,
}

type Highlight = (AnyElement, ContentMask<Pixels>, f32);

/// A place the track paints its highlights: the slot before its first control, or a `surface`
/// clipped to its `mask`. `offset` is the element offset the slot is laid out under, which carries
/// the track's scrolling.
#[derive(Default)]
struct Layer {
    mask: Option<ContentMask<Pixels>>,
    offset: Cell<gpui::Point<Pixels>>,
    highlights: RefCell<Vec<Highlight>>,
}

impl Layer {
    fn paint(&self, window: &mut Window, cx: &mut App) {
        for (mut el, mask, opacity) in std::mem::take(&mut *self.highlights.borrow_mut()) {
            window.with_content_mask(Some(mask), |window| {
                window.with_element_opacity((opacity < 1.).then_some(opacity), |window| el.paint(window, cx));
            });
        }
    }
}

struct Slot(Rc<Layer>, AnyElement);

impl IntoElement for Slot {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Slot {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.1.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.0.offset.set(window.element_offset());
        self.1.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(window, cx);
        self.1.paint(window, cx);
    }
}

/// Paints the enclosing track's highlights again above the fill of the card it is the first child
/// of, clipped to the card; the card needs `relative()`.
pub fn surface() -> Surface {
    Surface { layer: None, element: None }
}

pub struct Surface {
    layer: Option<Rc<Layer>>,
    element: Option<AnyElement>,
}

impl IntoElement for Surface {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut element = div().absolute().inset_0().into_any_element();
        let layout = element.request_layout(window, cx);
        self.element = Some(element);
        (layout, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.layer = current().map(|spots| {
            let layer = Rc::new(Layer { mask: Some(ContentMask { bounds }.intersect(&window.content_mask())), ..Layer::default() });
            spots.borrow_mut().surfaces.push(layer.clone());
            layer
        });
        if let Some(el) = self.element.as_mut() {
            el.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(layer) = self.layer.take() {
            layer.paint(window, cx);
        }
    }
}

fn relative(b: Bounds<Pixels>, origin: gpui::Point<Pixels>) -> [f32; 4] {
    [f32::from(b.origin.x - origin.x), f32::from(b.origin.y - origin.y), f32::from(b.size.width), f32::from(b.size.height)]
}

fn shaped(build: &Rc<dyn Fn() -> Div>, [x, y, w, h]: [f32; 4], origin: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut el = (build.as_ref())().w(px(w.max(0.))).h(px(h.max(0.))).into_any_element();
    el.prepaint_as_root(origin + point(px(x), px(y)), size(AvailableSpace::MinContent, AvailableSpace::MinContent), window, cx);
    el
}

impl<E: IntoElement + ParentElement + 'static> Element for Track<E> {
    type RequestLayoutState = Laid;
    type PrepaintState = Painted;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Laid) {
        let spots = Rc::new(RefCell::new(Spots::default()));
        let slot = Rc::new(Layer::default());
        let mut inner = self.element.take().expect("laid out once");
        let mut children = self.children.drain(..);
        let first = children.next().map(|first| Slot(slot.clone(), first).into_any_element());
        inner.extend(first.into_iter().chain(children));
        let mut element = inner.into_any_element();
        let layout = in_track(&spots, || element.request_layout(window, cx));
        (layout, Laid { element, spots, slot })
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) -> Painted {
        let mask = window.content_mask();
        let offset = window.element_offset();
        laid.slot.offset.set(offset);
        in_track(&laid.spots, || laid.element.prepaint(window, cx));
        let found = std::mem::take(&mut laid.spots.borrow_mut().found);
        let surfaces = std::mem::take(&mut laid.spots.borrow_mut().surfaces);
        let hitboxes: Vec<Hitbox> = found.iter().map(|f| window.insert_hitbox(f.bounds.intersect(&f.mask.bounds), HitboxBehavior::Normal)).collect();
        let now = Instant::now();
        let reduce = reduced();
        let origin = bounds.origin + (laid.slot.offset.get() - offset);
        let selected = found.iter().position(|f| f.selected);
        let (pill_style, hover_style) = (self.pill.clone(), self.hover.clone());
        let motion = window.with_element_state(id.expect("a track has an id"), |motion: Option<Motion>, _| {
            let mut m = motion.unwrap_or_else(|| Motion {
                pill: None,
                pill_key: None,
                hover: None,
                hover_key: None,
                shown: Tween::at(0., now),
                hovered: Rc::default(),
            });
            let selected = selected.filter(|_| pill_style.is_some());
            m.pill = match (selected, m.pill) {
                (Some(ix), Some((mut across, mut down))) => {
                    let [x, y, w, h] = relative(found[ix].bounds, origin);
                    if m.pill_key == Some(found[ix].key) {
                        across.follow(x, x + w);
                        down.follow(y, y + h);
                    } else {
                        across.retarget(x, x + w, reduce, now);
                        down.retarget(y, y + h, reduce, now);
                    }
                    Some((across, down))
                }
                (Some(ix), None) => {
                    let [x, y, w, h] = relative(found[ix].bounds, origin);
                    Some((Span::at(x, x + w, now), Span::at(y, y + h, now)))
                }
                (None, _) => None,
            };
            m.pill_key = selected.map(|ix| found[ix].key);
            let under = m.hovered.get().filter(|ix| *ix < found.len() && Some(*ix) != selected).filter(|_| hover_style.is_some());
            match under {
                Some(ix) => {
                    let rect = relative(found[ix].bounds, origin);
                    match m.hover.as_mut() {
                        Some(glide) if m.hover_key == Some(found[ix].key) => glide.follow(rect),
                        Some(glide) if m.shown.value(now) > 0.01 => glide.retarget(rect, reduce, now),
                        _ => m.hover = Some(Glide::at(rect, now)),
                    }
                    m.hover_key = Some(found[ix].key);
                    m.shown.retarget(1., if reduce { std::time::Duration::ZERO } else { HOVER_IN }, now);
                }
                None => m.shown.retarget(0., if reduce { std::time::Duration::ZERO } else { HOVER_OUT }, now),
            }
            (m.clone(), m)
        });
        let moving =
            motion.pill.is_some_and(|(a, d)| !a.settled(now) || !d.settled(now)) || motion.hover.is_some_and(|g| !g.settled(now)) || !motion.shown.settled(now);
        if moving {
            window.request_animation_frame();
        }
        let shown = motion.shown.value(now);
        let hover = (hover_style.as_ref().zip(motion.hover).filter(|_| shown > 0.)).map(|(style, glide)| {
            let clip = motion.hovered.get().and_then(|ix| found.get(ix)).map_or(mask.clone(), |f| f.mask.intersect(&mask));
            (style, glide.value(now), clip, shown)
        });
        let pill = (pill_style.as_ref().zip(motion.pill).zip(selected)).map(|((style, (across, down)), ix)| {
            let ((x0, x1), (y0, y1)) = (across.value(now), down.value(now));
            (style, [x0, y0, x1 - x0, y1 - y0], found[ix].mask.intersect(&mask), found[ix].opacity)
        });
        for layer in std::iter::once(&laid.slot).chain(&surfaces) {
            let highlights = hover
                .iter()
                .chain(&pill)
                .map(|(style, rect, clip, opacity)| {
                    let clip = layer.mask.as_ref().map_or(clip.clone(), |m| m.intersect(clip));
                    (shaped(style, *rect, origin, window, cx), clip, *opacity)
                })
                .collect();
            *layer.highlights.borrow_mut() = highlights;
        }
        Painted { hitboxes, hovered: motion.hovered }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        laid: &mut Laid,
        painted: &mut Painted,
        window: &mut Window,
        cx: &mut App,
    ) {
        laid.element.paint(window, cx);
        if self.hover.is_none() {
            return;
        }
        let under = |hitboxes: &[Hitbox], window: &Window| hitboxes.iter().position(|h| h.is_hovered(window));
        let hovered = painted.hovered.clone();
        if under(&painted.hitboxes, window) != hovered.get() {
            hovered.set(under(&painted.hitboxes, window));
            window.request_animation_frame();
        }
        let hitboxes = painted.hitboxes.clone();
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && under(&hitboxes, window) != hovered.get() {
                hovered.set(under(&hitboxes, window));
                window.refresh();
            }
        });
        let left = painted.hovered.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, _, window, _| {
            if left.take().is_some() {
                window.refresh();
            }
        });
    }
}

/// Marks its parent as one control of the enclosing `track`, selected or not; the parent needs
/// `relative()`. Outside a track it fills the parent itself: the selection fades in and out, and
/// an unselected parent lights up under the pointer, as `list_row` did on its own.
pub fn spot(selected: bool, radius: f32) -> Spot {
    Spot { selected, radius, pressed: Theme::pressed(), opacity: 1., inside: false, element: None }
}

pub struct Spot {
    selected: bool,
    radius: f32,
    pressed: Rgba,
    opacity: f32,
    inside: bool,
    element: Option<AnyElement>,
}

impl Spot {
    pub fn pressed(mut self, fill: Rgba) -> Self {
        self.pressed = fill;
        self
    }

    /// The opacity its parent is drawn at, such as a dragged row's, which the pill under it takes.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl IntoElement for Spot {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// A fill that only shows a press, for a control whose hover the track draws.
fn press_only(radius: f32, pressed: Rgba) -> impl IntoElement {
    let clear = Rgba { a: 0., ..pressed };
    on_pointer("hover-fill", div().rounded(px(radius)).absolute().inset_0(), move |d, _, held| d.bg(mix(clear, pressed, held)))
}

impl Element for Spot {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("glide-spot".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.inside = current().is_some();
        let fill = div().absolute().inset_0();
        let fill = if self.inside {
            fill.when_some((!self.selected).then(|| press_only(self.radius, self.pressed)), |d, p| d.child(p))
        } else {
            fill.child(state_fill(self.selected, Theme::selected(), self.radius))
                .when_some((!self.selected).then(|| crate::motion::press_fill(self.radius)), |d, p| d.child(p))
        };
        let mut element = fill.into_any_element();
        let layout = element.request_layout(window, cx);
        self.element = Some(element);
        (layout, ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(spots) = current().filter(|_| self.inside) {
            let mask = window.content_mask();
            if !bounds.intersect(&mask.bounds).is_empty() {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                id.hash(&mut hasher);
                spots.borrow_mut().found.push(Found { bounds, mask, selected: self.selected, key: hasher.finish(), opacity: self.opacity });
            }
        }
        if let Some(el) = self.element.as_mut() {
            el.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = self.element.as_mut() {
            el.paint(window, cx);
        }
    }
}

/// A list of `list_row`s whose selection, as the arrow keys move it, and pointer highlight glide
/// from row to row.
pub fn rows<E: IntoElement + 'static>(id: impl Into<ElementId>, list: E) -> Track<E> {
    let radius = Theme::radius_row();
    track(id, list)
        .pill(move || div().rounded(px(radius)).bg(Theme::selected()).child(crate::controls::lit_top(radius, Theme::lit())))
        .hover(move || div().rounded(px(radius)).bg(Theme::hover()))
}
