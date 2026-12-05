// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use nsh_base::ButtonElement;
use nsh_core::prelude::*;

use crate::controls::{pill_frame, pill_text};
use crate::icons;
use browser_core::motion::Progress;

use crate::motion::{FADE, RISE, SETTLE, Tween, spinner, transition_ms};

fn index(phase: Progress) -> usize {
    match phase {
        Progress::Idle => 0,
        Progress::Busy => 1,
        Progress::Done(_) => 2,
    }
}

thread_local! {
    static SHOWN: RefCell<HashMap<String, Progress>> = RefCell::default();
}

/// A pill whose action runs a while: its label leaves upward as a spinner comes in from below, the
/// width springs to fit, and a tick stands in for `CONFIRM` once the work ended well (`ok`). It
/// keeps its place under `id` when the pane around it is built again, so the change still moves;
/// `labels` are its name, what it shows while working, and what it shows when done.
pub fn progress_pill(
    id: &str,
    labels: [&str; 3],
    primary: bool,
    busy: impl Fn() -> bool + 'static,
    ok: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> ButtonElement {
    let [name, working, done] = labels;
    let key = id.to_owned();
    let last = SHOWN.with_borrow(|s| s.get(&key).copied().unwrap_or_default());
    let shown = signal(last);
    let pressed = signal(false);
    let busy = std::rc::Rc::new(busy);
    let settle: std::rc::Rc<dyn Fn()> = {
        let (key, busy) = (key.clone(), busy.clone());
        std::rc::Rc::new(move || {
            let phase = shown.get_untracked().next(busy() || pressed.get_untracked(), ok(), Instant::now());
            SHOWN.with_borrow_mut(|s| s.insert(key.clone(), phase));
            if phase != shown.get_untracked() {
                shown.set(phase);
            }
            if let Some(until) = phase.until() {
                let key = key.clone();
                drop(set_timeout(until.saturating_duration_since(Instant::now()), move || {
                    if untracked(|| shown.try_get()) == Some(phase) {
                        shown.set(Progress::Idle);
                        SHOWN.with_borrow_mut(|s| s.insert(key, Progress::Idle));
                    }
                }));
            }
        })
    };
    drop(request_animation_frame({
        let settle = settle.clone();
        move |_| settle()
    }));
    let widths = signal([None::<f32>; 3]);
    let width = Tween::new(0.);
    effect(move || {
        let Some(to) = widths.with(|w| w[index(shown.get())]) else { return };
        let from = width.get_untracked();
        untracked(|| width.from_to(if from == 0. { to } else { from }, to, if from == 0. { std::time::Duration::ZERO } else { SETTLE }));
    });
    let part = move |ix: usize, glyph: Option<AnyElement>, text: String| {
        let place = move || match index(shown.get()) {
            at if at == ix => 0.,
            at if ix < at => -RISE,
            _ => RISE,
        };
        view()
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .left(move || px(widths.with(|w| w[ix]).map_or(0., |w| (width.get() - w) / 2.)))
            .flex_row()
            .items_center()
            .gap_1p5()
            .on_layout(move |b: &Bounds<Points>| {
                if widths.with_untracked(|w| w[ix]) != Some(b.size.width.0) {
                    widths.update(|w| w[ix] = Some(b.size.width.0));
                }
            })
            .opacity(move || f32::from(u8::from(index(shown.get()) == ix)))
            .translate_y(move || px(place()))
            .transition()
            .duration(|| transition_ms(FADE))
            .ease_out()
            .children(glyph)
            .child(pill_text(text, primary).number_of_lines(1))
    };
    let tint = move || if primary { crate::theme::Theme::on_fill(crate::theme::Theme::accent()) } else { crate::theme::Theme::text() };
    let size = crate::controls::icon_size() - 3.;
    let label = view()
        .relative()
        .self_stretch()
        .w(move || px(width.get()))
        .child(part(0, None, name.to_owned()))
        .child(part(1, Some(view().text_color(tint).child(spinner(size, icons::icon(icons::RELOAD, size))).into_element()), working.to_owned()))
        .child(part(2, Some(crate::motion::popping(view().text_color(tint).child(icons::icon(icons::CHECK, size))).into_element()), done.to_owned()));
    pill_frame(
        name.to_owned(),
        move || {
            if shown.get_untracked() == Progress::Busy {
                return;
            }
            pressed.set(true);
            press();
            pressed.set(busy());
            settle();
        },
        primary,
    )
    .accessibility_label({
        let name = name.to_owned();
        move || {
            SharedString::from(match shown.get() {
                Progress::Busy => working_spoken(&name),
                _ => name.clone(),
            })
        }
    })
    .child(label)
}

fn working_spoken(name: &str) -> String {
    format!("{name}, working")
}
