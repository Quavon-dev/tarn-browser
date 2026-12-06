// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::theme::{Behind, DrawnGlass};
use std::cell::RefCell;
use std::collections::HashMap;

use browser_core::theme::{GlassInk, GlassPopup};
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Rgba, Styled, Window,
    WindowId, div, linear_color_stop, linear_gradient, px,
};

use crate::theme::Theme;

fn glass_backing(radius: f32, tint: Option<Rgba>, fallback: Rgba) -> impl IntoElement {
    gpui::canvas(|_, _, _| {}, move |bounds, _, window, _| window.paint_glass(bounds, px(radius), tint, Theme::is_light(), Theme::liquid_clear(), fallback))
        .absolute()
        .inset_0()
}

pub fn native_fill(g: browser_core::theme::Gradient, radius: f32, shadow: Option<(f32, f32)>) -> impl IntoElement {
    let (from, to) = (gpui::rgba(g.from), gpui::rgba(g.to));
    // One platform shadow stands for `Theme::elevation`'s layers, as strong as the theme sets them.
    let shadow = shadow.map(|(y, blur)| (y, blur, Theme::elevation(y, blur).iter().map(|s| s.color.a).sum::<f32>().min(0.9) * 0.7));
    gpui::canvas(|_, _, _| {}, move |bounds, _, window, _| window.paint_glass_backing(bounds, px(radius), from, to, g.angle, shadow)).absolute().inset_0()
}

/// A panel under Liquid Glass controls: with Liquid Glass on, its fill and its shadow (offset and
/// blur, as `Theme::elevation` takes them) move to the platform layer below the glass, so the glass
/// shows what the panel looks like.
pub trait GlassExt: Styled + ParentElement + Sized {
    fn panel_fill(self, radius: f32, fill: impl Into<gpui::Fill>, shadow: Option<(f32, f32)>, under: browser_core::theme::Gradient) -> Self {
        match (Theme::liquid(), shadow) {
            (Some(_), _) => {
                let shadows: f32 = shadow.map_or(0., |(y, blur)| Theme::elevation(y, blur).iter().map(|s| s.color.a).sum());
                self.bg(gpui::transparent_black()).child(native_fill(as_gpui_stacks(under, shadows), radius, shadow))
            }
            (None, Some((y, blur))) => self.bg(fill).shadow(Theme::elevation(y, blur)),
            (None, None) => self.bg(fill),
        }
    }

    /// `panel_fill` for a flat colour without a shadow, on an opaque window.
    fn panel(self, radius: f32, fill: Rgba) -> Self {
        self.panel_fill(radius, fill, None, flat(fill))
    }
}

impl<T: Styled + ParentElement> GlassExt for T {}

/// GPUI adds the alpha of each layer it draws (the backdrop, a shadow, the panel) rather than
/// blending it, so a translucent panel over the backdrop hides more of the desktop than the same
/// colours blended by the platform. The panel's alpha is raised to what GPUI's sum would show.
fn as_gpui_stacks(g: browser_core::theme::Gradient, shadows: f32) -> browser_core::theme::Gradient {
    let backdrop = Theme::backdrop_gradient();
    let below = (gpui::rgba(backdrop.from).a + gpui::rgba(backdrop.to).a) / 2.;
    let raise = |c: u32| {
        let c = gpui::rgba(c);
        let shown = (1. - below - c.a - shadows).max(0.);
        let a = if below >= 1. { c.a } else { (1. - shown / (1. - below)).clamp(c.a, 1.) };
        crate::theme::pack(Rgba { a, ..c })
    };
    browser_core::theme::Gradient { from: raise(g.from), to: raise(g.to), ..g }
}

fn flat(c: Rgba) -> browser_core::theme::Gradient {
    let packed = crate::theme::pack(c);
    browser_core::theme::Gradient { angle: 180., from: packed, to: packed }
}

/// A control drawn on Liquid Glass when it is on.
pub fn control<E: Styled + ParentElement>(el: E, radius: f32) -> E {
    glass(el, radius, Behind::Window)
}

/// `control` for a card over the web page, such as a pop-up or the command bar, whose drawn glass
/// keeps its text readable over a page of any colour.
pub fn floating<E: Styled + ParentElement>(el: E, radius: f32) -> E {
    glass(el, radius, Behind::Page)
}

fn glass<E: Styled + ParentElement>(el: E, radius: f32, behind: Behind) -> E {
    if behind == Behind::Page && Theme::opaque_over_page() {
        return el;
    }
    match (Theme::liquid_tint(), Theme::drawn_glass(behind)) {
        (Some(tint), _) => clear(el, edge()).child(glass_backing(radius, Some(tint), Theme::control())),
        (None, Some(g)) => drawn(el, radius, g, gpui::rgba(g.tint), edge()),
        (None, None) => el,
    }
}

/// Clears the fill, edge and shadow the glass replaces; a shadow left under the clear fill shows as a grey stain.
fn clear<E: Styled>(el: E, edge: gpui::Hsla) -> E {
    el.bg(gpui::transparent_black()).border_color(edge).shadow(Vec::new())
}

/// The edge of a control on glass: none, or the theme's outline where it keeps one.
fn edge() -> gpui::Hsla {
    if Theme::outlined() { Theme::ring().into() } else { gpui::transparent_black() }
}

/// A control on Liquid Glass tinted with `color` when it is on, such as a filled button.
pub fn tinted<E: Styled + ParentElement>(el: E, radius: f32, color: Rgba) -> E {
    tinted_with_edge(el, radius, color, edge())
}

/// `tinted` for security UI, such as the address field: its edge never takes a theme colour.
pub fn secure<E: Styled + ParentElement>(el: E, radius: f32, fill: Rgba) -> E {
    tinted_with_edge(el, radius, fill, gpui::transparent_black())
}

fn tinted_with_edge<E: Styled + ParentElement>(el: E, radius: f32, color: Rgba, edge: gpui::Hsla) -> E {
    match (Theme::liquid_tint_of(color), Theme::drawn_glass(Behind::Window)) {
        (Some(tint), _) => clear(el, edge).child(glass_backing(radius, Some(tint), color)),
        (None, Some(g)) => drawn(el, radius, g, color, edge),
        (None, None) => el,
    }
}

/// Glass where the system draws none: the tinted fill, a sheen fading down from the top, a light
/// rim along the top and a low one along the bottom.
fn drawn<E: Styled + ParentElement>(el: E, radius: f32, g: DrawnGlass, fill: Rgba, edge: gpui::Hsla) -> E {
    let layer = || div().absolute().inset_0().rounded(px(radius));
    let sheen = linear_gradient(180., linear_color_stop(gpui::rgba(g.sheen), 0.), linear_color_stop(gpui::transparent_black(), 0.6));
    el.bg(fill)
        .border_color(edge)
        .child(layer().bg(sheen))
        .child(layer().border_t_1().border_color(gpui::rgba(g.rim)))
        .child(layer().border_b_1().border_color(gpui::rgba(g.rim_low)))
}

/// A card in `fill` with an optional shadow (offset and blur): a GPUI fill, or with Liquid Glass
/// on a platform one, so controls on it show their glass.
pub fn card<E: Styled + ParentElement>(el: E, radius: f32, fill: Rgba, shadow: Option<(f32, f32)>) -> E {
    el.panel_fill(radius, fill, shadow, flat(fill))
}

thread_local! {
    static PAGES: RefCell<HashMap<WindowId, (Bounds<Pixels>, u32)>> = RefCell::new(HashMap::new());
}

/// Where `window` shows its page on screen and the page's colour, or that it shows none.
pub fn set_page(window: WindowId, page: Option<(Bounds<Pixels>, u32)>) {
    PAGES.with_borrow_mut(|pages| match page {
        Some(page) => pages.insert(window, page),
        None => pages.remove(&window),
    });
}

/// A new colour for the page `window` shows, before the window draws again, so pop-ups drawn
/// first already follow it. Returns whether it changed; a window showing no page keeps none.
pub fn set_page_colour(window: WindowId, colour: u32) -> bool {
    PAGES.with_borrow_mut(|pages| match pages.get_mut(&window) {
        Some(page) if page.1 == colour => false,
        Some(page) => {
            page.1 = colour;
            true
        }
        None => false,
    })
}

/// The colour of the page `opener` shows under `at`, both on screen.
pub fn page_under(opener: WindowId, at: Bounds<Pixels>) -> Option<u32> {
    PAGES.with_borrow(|pages| pages.get(&opener).filter(|(page, _)| page.contains(&at.center())).map(|(_, colour)| *colour))
}

/// A card on Liquid Glass over a page in `under`: its text colours follow the glass
/// (`Theme::glass_ink`) while it is built, laid out and painted.
pub fn over_page<E: IntoElement>(popup: GlassPopup, under: Option<u32>, build: impl FnOnce() -> E) -> Inked {
    let ink = Theme::glass_ink(popup, under);
    Inked { ink, element: Some(Theme::with_ink(ink, || build().into_any_element())) }
}

/// Part of such a card drawn on an opaque fill of the theme's: it keeps the theme's colours.
pub fn on_fill<E: IntoElement>(build: impl FnOnce() -> E) -> Inked {
    Inked { ink: None, element: Some(Theme::with_ink(None, || build().into_any_element())) }
}

pub struct Inked {
    ink: Option<GlassInk>,
    element: Option<AnyElement>,
}

impl IntoElement for Inked {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Inked {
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
        (Theme::with_ink(self.ink, || element.request_layout(window, cx)), element)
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
        Theme::with_ink(self.ink, || element.prepaint(window, cx));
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
        Theme::with_ink(self.ink, || element.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_colour_counts_as_changed_only_when_it_differs() {
        let window = WindowId::from(7);
        assert!(!set_page_colour(window, 0xffffffff), "a window showing no page");
        set_page(window, Some((Bounds::default(), 0xffffffff)));
        assert!(!set_page_colour(window, 0xffffffff));
        assert!(set_page_colour(window, 0x111111ff));
        assert_eq!(page_under(window, Bounds::default()), Some(0x111111ff));
        assert!(!set_page_colour(window, 0x111111ff));
    }
}
