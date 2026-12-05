// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::onboarding::glide::{self, Label, Palette};
use nsh_core::canvas::{CanvasTextAlign, CanvasTextBaseline};
use nsh_core::prelude::*;

use crate::backdrop::paint;
use crate::theme::Theme;

const FRAME: Duration = Duration::from_micros(16_667);

/// The first-launch glide over the whole parent, as `browser_core::onboarding::glide` lays it out,
/// from `start` to the end of `glide::DURATION`, when it calls `end`; `hint` tells how to skip it.
/// It keeps the system's appearance it starts in.
pub fn glide(start: Instant, hint: &'static str, end: impl Fn() + 'static) -> View {
    let palette = Palette::of(!untracked(dark));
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
        let scene = glide::frame_in(&palette, w, h, t).iter().fold(Painter::new().text_baseline(CanvasTextBaseline::Top), |p, prim| paint(p, prim, page));
        wordmark(scene, (w, h, t), rgba(palette.name), rgba(palette.tagline))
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
        .bg(rgba(palette.sky[1]))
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
                .child(text(hint).text_size(px(12.)).text_color(rgba(palette.hint))),
        )
}

/// The name and the tagline as the glide draws them at `t` in a `w` × `h` parent, so the scene
/// after it can draw them in exactly the same place.
pub fn wordmark(p: Painter, (w, h, t): (f32, f32, f32), name: Rgba, tagline: Rgba) -> Painter {
    let p = label(p.text_baseline(CanvasTextBaseline::Top), glide::NAME, "bold", glide::name(w, h, t), name);
    label(p, glide::TAGLINE, "normal", glide::tagline(w, h, t), tagline)
}

fn label(p: Painter, text: &str, weight: &str, l: Label, color: Rgba) -> Painter {
    if l.opacity <= 0. {
        return p;
    }
    p.font(&format!("{weight} {}px system-ui", l.size))
        .text_align(CanvasTextAlign::Center)
        .global_alpha(l.opacity)
        .fill_style(color)
        .fill_text(text, l.centre_x, l.top)
        .global_alpha(1.)
        .text_align(CanvasTextAlign::Start)
}
