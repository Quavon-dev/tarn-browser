// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Rgba, SharedString, Styled,
    Window, div, px,
};

use crate::icon::{Icon, icon};
use crate::motion::{POPUP_TRAVEL, SETTLE, Tween, reduced};

const GLYPH: f32 = 13.;

/// A button's label that turns into a spinner while `busy` and into a check mark for `CONFIRM`
/// once the action ends `ok`: the label leaves upward, the next state comes in from below, and
/// the width springs to fit what shows.
pub fn label(id: impl Into<ElementId>, text: SharedString, busy: bool, ok: bool, color: Rgba) -> Progress {
    Progress { id: id.into(), text, busy, ok, color, element: None }
}

pub struct Progress {
    id: ElementId,
    text: SharedString,
    busy: bool,
    ok: bool,
    color: Rgba,
    element: Option<AnyElement>,
}

#[derive(Clone)]
struct State {
    label: Tween,
    spin: Tween,
    tick: Tween,
    width: Tween,
    phase: browser_core::motion::Progress,
    waking: Rc<Cell<bool>>,
}

impl IntoElement for Progress {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

fn layer(shown: f32, rise: f32) -> gpui::Div {
    let off = px(POPUP_TRAVEL * rise);
    div().absolute().left_0().right_0().top(off).bottom(-off).flex().items_center().justify_center().opacity(shown)
}

impl Element for Progress {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let now = Instant::now();
        let length = if reduced() { Duration::ZERO } else { SETTLE };
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let run = style.to_run(self.text.len());
        let text_width = f32::from(window.text_system().shape_line(self.text.clone(), size, &[run], None).width).ceil();
        let (busy, ok) = (self.busy, self.ok);
        let s = window.with_element_state(id.expect("a progress label has an id"), |state: Option<State>, _| {
            let mut s = state.unwrap_or_else(|| State {
                label: Tween::at(1., now),
                spin: Tween::at(0., now),
                tick: Tween::at(0., now),
                width: Tween::at(text_width, now),
                phase: Default::default(),
                waking: Rc::default(),
            });
            s.phase = s.phase.next(busy, ok, now);
            let done = s.phase.until().is_some();
            s.label.retarget((!busy && !done) as u8 as f32, length, now);
            s.spin.retarget(busy as u8 as f32, length, now);
            s.tick.retarget(done as u8 as f32, length, now);
            s.width.retarget(if busy || done { GLYPH } else { text_width }, length, now);
            (s.clone(), s)
        });
        let moving = [s.label, s.spin, s.tick, s.width].iter().any(|t| !t.settled(now));
        if moving {
            window.request_animation_frame();
        }
        let wake = if busy { Some(crate::controls::SPIN_STEP) } else { s.phase.until().and_then(|until| until.checked_duration_since(now)) };
        if let Some(after) = wake.filter(|_| !moving && !s.waking.replace(true)) {
            let waking = s.waking.clone();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(after).await;
                    waking.set(false);
                    cx.update(|window, _| window.refresh()).ok();
                })
                .detach();
        }
        let (label, spin, tick) = (s.label.value(now), s.spin.value(now), s.tick.value(now));
        let mut element = div()
            .relative()
            .flex_none()
            .w(px(s.width.value(now)))
            .h(px(GLYPH + 4.))
            .child(layer(label, label - 1.).whitespace_nowrap().child(self.text.clone()))
            .child(layer(spin, if busy { 1. - spin } else { spin - 1. }).child(crate::controls::spinner(GLYPH, self.color)))
            .child(layer(tick, 1. - tick).child(icon(Icon::Check, GLYPH, self.color)))
            .into_any_element();
        let layout = element.request_layout(window, cx);
        self.element = Some(element);
        (layout, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        if let Some(element) = self.element.as_mut() {
            element.prepaint(window, cx);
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
        if let Some(element) = self.element.as_mut() {
            element.paint(window, cx);
        }
    }
}
