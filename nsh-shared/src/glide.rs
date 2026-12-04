// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::onboarding::glide::{self, Label};
use nsh_core::canvas::{CanvasTextAlign, CanvasTextBaseline};
use nsh_core::prelude::*;

use crate::backdrop::paint;
use crate::theme::Theme;

const FRAME: Duration = Duration::from_micros(16_667);

/// The first-launch glide over the whole parent, as `browser_core::onboarding::glide` lays it out,
/// from `start` to the end of `glide::DURATION`, when it calls `end`; `hint` tells how to skip it.
pub fn glide(start: Instant, hint: &'static str, end: impl Fn() + 'static) -> View {
    let size = signal((0f32, 0f32));
    let t = signal(0f32);
    let ticker: Rc<RefCell<Option<Spawned<()>>>> = Rc::default();
    let held = ticker.clone();
    *ticker.borrow_mut() = Some(set_interval(FRAME, move || {
        let now = (start.elapsed().as_secs_f32() / glide::DURATION.as_secs_f32()).min(1.);
        let gone = !t.try_set(now);
        if (gone || now >= 1.)
            && let Some(done) = held.borrow_mut().take()
        {
            done.cancel();
            if !gone {
                end();
            }
        }
    }));
    let painter = move || {
        let ((w, h), t) = (size.get(), t.get());
        let page = Theme::page();
        let scene = glide::frame(w, h, t).iter().fold(Painter::new().text_baseline(CanvasTextBaseline::Top), |p, prim| paint(p, prim, page));
        let scene = label(scene, glide::NAME, "bold", glide::name(w, h, t), glide::NAME_COLOR);
        label(scene, glide::TAGLINE, "normal", glide::tagline(w, h, t), glide::TAGLINE_COLOR)
    };
    let icon = move || {
        let (w, h) = size.get();
        let (r, _) = glide::icon(w, h, 1.);
        crate::icons::mark(r.w).absolute().left(px(r.x)).top(px(r.y))
    };
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(rgba(glide::SKY[1]))
        .opacity(move || glide::veil(t.get()))
        .on_layout(move |b: &Bounds<Points>| {
            let next = (b.size.width.0, b.size.height.0);
            if size.get_untracked() != next {
                size.set(next);
            }
        })
        .child(canvas(painter).size_full().accessibility_elements_hidden(true))
        .child(view().absolute().inset_0().pointer_events(PointerEvents::None).opacity(move || glide::icon(1., 1., t.get()).1).child(dynamic(icon)))
        .child(
            view()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(24.))
                .items_center()
                .pointer_events(PointerEvents::None)
                .opacity(move || glide::hint(t.get()))
                .child(text(hint).text_size(px(12.)).text_color(rgba(glide::HINT_COLOR))),
        )
}

fn label(p: Painter, text: &str, weight: &str, l: Label, color: u32) -> Painter {
    if l.opacity <= 0. {
        return p;
    }
    p.font(&format!("{weight} {}px system-ui", l.size))
        .text_align(CanvasTextAlign::Center)
        .global_alpha(l.opacity)
        .fill_style(rgba(color))
        .fill_text(text, l.centre_x, l.top)
        .global_alpha(1.)
        .text_align(CanvasTextAlign::Start)
}
