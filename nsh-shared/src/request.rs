// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::prompts::{TAIL, Tail, tail};
use nsh_core::prelude::*;

use crate::icons;
use crate::theme::Secure;

pub const MARK: f32 = 24.;

/// The request mark in the address field and the permission card that points at it, measured in
/// the window each time either moves, or a view that carries the mark moves (`remeasure`).
#[derive(Clone, Copy)]
pub struct Pointer {
    mark: ElementRef,
    card: ElementRef,
    tail: Signal<Option<Tail>>,
    radius: f32,
}

/// A pointer for a card with `radius` corners.
pub fn pointer(radius: f32) -> Pointer {
    Pointer { mark: element_ref(), card: element_ref(), tail: signal(None), radius }
}

/// The glyph of the permission a site asks for (`kind`), in the address field while it asks.
pub fn request_mark(pointer: Pointer, kind: &str) -> View {
    cleanup(move || {
        pointer.tail.try_set(None);
    });
    view()
        .w(px(MARK))
        .h(px(MARK))
        .flex_none()
        .items_center()
        .justify_center()
        .accessibility_elements_hidden(true)
        .text_color(Secure::accent())
        .element_ref(&pointer.mark)
        .on_layout(move |_: &Bounds<Points>| remeasure(pointer))
        .child(icons::icon(icons::glyph(browser_core::glyphs::glyph(kind)), 14.))
}

/// `card` with a tail on the edge that faces the request mark, when the mark is above or below it.
pub fn pointing_card(pointer: Pointer, card: View) -> View {
    view()
        .relative()
        .element_ref(&pointer.card)
        .on_layout(move |_: &Bounds<Points>| remeasure(pointer))
        .child(card)
        .child(dynamic(move || pointer.tail.get().map(tail_view)))
}

/// Measures the mark and the card again: from the `on_layout` of each view that can move the mark
/// without moving it within its parent, such as the address field, the toolbar and the window.
pub fn remeasure(pointer: Pointer) {
    drop(spawn(async move {
        let (mark, card) = (pointer.mark.measure().await, pointer.card.measure().await);
        let at = match (mark, card) {
            (Some(m), Some(c)) => {
                let (left, top) = (c.page.x.0, c.page.y.0);
                let centre = m.page.x.0 + m.frame.size.width.0 / 2.;
                tail(
                    (centre, m.page.y.0, m.page.y.0 + m.frame.size.height.0),
                    (left, left + c.frame.size.width.0, top, top + c.frame.size.height.0),
                    pointer.radius,
                )
            }
            _ => None,
        };
        pointer.tail.set(at);
    }));
}

fn tail_view(at: Tail) -> View {
    let (x, up) = match at {
        Tail::Top(x) => (x, true),
        Tail::Bottom(x) => (x, false),
    };
    let colour = |c: Rgba| format!("rgba({:.0},{:.0},{:.0},{:.3})", c.r * 255., c.g * 255., c.b * 255., c.a);
    let (base, tip) = if up { (TAIL + 1., 0.5) } else { (0., TAIL + 0.5) };
    let edge = if up { TAIL + 0.5 } else { 0.5 };
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><path d="M0 {base} L{TAIL} {tip} L{w} {base} Z" fill="{fill}"/><path d="M0 {edge} L{TAIL} {tip} L{w} {edge}" fill="none" stroke="{rim}" stroke-width="1"/></svg>"#,
        w = 2. * TAIL,
        h = TAIL + 1.,
        fill = colour(Secure::surface()),
        rim = colour(Secure::ring()),
    );
    let placed = view().absolute().left(px(x - TAIL)).w(px(2. * TAIL)).h(px(TAIL + 1.)).accessibility_elements_hidden(true);
    let placed = if up { placed.top(px(-TAIL)) } else { placed.bottom(px(-TAIL)) };
    placed.child(icons::picture(&markup, 2. * TAIL, TAIL + 1.))
}
