// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod bar;
mod deck;
mod hint;
mod pages;

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use browser_core::gesture::{Follow, StillWait, still_bound};
use browser_core::haptics::Event;
use browser_core::tabs::TabKey;
use nsh_base::button;
use nsh_core::prelude::*;
use serde_json::Value;
use tarn_nsh_shared::haptics::play;
use tarn_nsh_shared::motion as m;

use super::{Screen, Ui, bars};
use crate::theme::{MARK_SIZE, Paint, TOUCH_TARGET, Theme, themed};

pub(super) use bar::{bottom, scrolled};
pub(super) use deck::{deck, top_of_face};
pub(super) use pages::{PageSlide, Swiping, following};

const MARK: f32 = MARK_SIZE * 1.3;
const BREATH: Duration = Duration::from_millis(3200);
const PAINTED: Duration = Duration::from_millis(600);
const RESTED: Duration = Duration::from_millis(1000);

thread_local! {
    static FOLLOW: RefCell<Follow<TabKey>> = RefCell::new(Follow::default());
    static WAIT: RefCell<StillWait<TabKey>> = RefCell::new(StillWait::default());
}

pub(super) fn spring() -> Spring {
    Spring::new(420.).damping_ratio(0.8)
}

pub(super) fn light() {
    play(Event::Press);
}

pub(super) fn page_shown(ui: Ui) -> bool {
    ui.read(|s| !s.active_url().is_empty())
}

pub(super) fn overview(ui: Ui) -> bool {
    ui.gesture.get() && ui.screen.get() == Screen::Tabs
}

pub(super) fn backdrop(ui: Ui) -> impl IntoElement {
    when(move || ui.gesture.get() && !super::phone::on(ui) && (super::start_shown(ui) || overview(ui)), move || themed(wash))
}

fn wash() -> View {
    let (accent, glow) = (Theme::accent(), Theme::surface());
    view()
        .absolute()
        .inset_0()
        .paint(Theme::backdrop())
        .bind_motion(&m::fade_in())
        .child(
            view()
                .absolute()
                .inset_0()
                .bg_linear(deg(155.))
                .gradient_from(accent.alpha(0.38))
                .gradient_via(accent.alpha(0.06))
                .gradient_to(Theme::accent_soft()),
        )
        .child(view().absolute().inset_0().bg_radial().gradient_from(glow.alpha(0.5)).gradient_to(glow.alpha(0.)))
}

fn breathing() -> MotionSpec {
    let timing = KeyframeTiming::new(m::ms(BREATH)).easing(Easing::EaseInOut).infinite().direction(PlaybackDirection::Alternate).frame_rate(30.);
    MotionSpec::new(timing).values(MotionChannel::Scale, [1., 1.04]).values(MotionChannel::TranslateY, [0., -6.])
}

fn arrive() -> Motion {
    if m::reduced() {
        return m::fade_in();
    }
    let timing = KeyframeTiming::new(420.).easing(Easing::EaseOut);
    motion().entering(MotionSpec::new(timing).values(MotionChannel::Opacity, [0., 1., 1.]).values(MotionChannel::Scale, [0.7, 1.06, 1.]))
}

pub(super) fn start(ui: Ui) -> impl IntoElement {
    let float = motion();
    effect(move || {
        if m::animates(m::reduced(), lifecycle()) {
            drop(untracked(|| float.play(breathing())));
        } else {
            float.stop();
        }
    });
    let placed = signal(browser_core::backdrop::Rect::default());
    let open = move || {
        light();
        ui.edit_address();
    };
    let open_space = view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .accessibility_elements_hidden(true)
        .child(themed(move || (!Theme::scene().takes_input(m::reduced())).then(|| button().on_press(open).absolute().inset(px(0.)))));
    view().flex_1().relative().child(tarn_nsh_shared::backdrop::backdrop(move || placed.get())).child(open_space).child(
        view().flex_1().items_center().justify_center().gap_4().pointer_events(PointerEvents::BoxNone).child(
            view()
                .items_center()
                .gap_4()
                .on_layout(move |b: &Bounds<Points>| placed.set(tarn_nsh_shared::backdrop::rect(b)))
                .child(
                    button().accessibility_label("Search or enter an address").on_press(open).child(
                        view()
                            .pointer_events(PointerEvents::None)
                            .bind_motion(&arrive())
                            .child(view().bind_motion(&float).child(image(super::logo(ui)).w(px(MARK)).h(px(MARK)))),
                    ),
                )
                .child(themed(move || bars::private_badge(ui)))
                .child(themed(move || super::quick_links::row(ui, |v| v.w_full().max_w(px(super::SEARCH_WIDTH)).px(px(super::SEARCH_SIDE)))))
                .child(themed(move || view().w_full().max_w(px(super::SEARCH_WIDTH)).px(px(super::SEARCH_SIDE)).child(super::calendar::start(ui))))
                .child(themed(move || view().w_full().max_w(px(super::SEARCH_WIDTH)).px(px(super::SEARCH_SIDE)).child(super::devtools::server_strip(ui)))),
        ),
    )
}

pub(super) fn held(name: impl IntoReactive<SharedString>) -> View {
    view().accessible(true).role(AccessibilityRole::Button).label(name)
}

pub(super) fn round(name: impl IntoReactive<SharedString>) -> View {
    held(name).w(px(TOUCH_TARGET)).h(px(TOUCH_TARGET)).items_center().justify_center().rounded(px(Theme::radius_control(TOUCH_TARGET))).smooth_press()
}

pub(super) trait PressStyle: Interactive + Styled + Sized {
    fn smooth_press(self) -> Self {
        use tarn_nsh_shared::motion::Smooth;
        self.smooth().active(|s| s.bg(Theme::pressed()).scale(0.94))
    }
}

impl<T: Interactive + Styled> PressStyle for T {}

pub(super) fn settle(value: AnimatedValue) {
    drop(value.spring(0., spring()));
}

pub(super) fn remember(ui: Ui) {
    if untracked(|| !page_shown(ui) || !ui.browsing() || ui.read(|s| s.active_page().is_some_and(|p| p.loading))) {
        return;
    }
    let Some((key, (width, height))) = super::capture::active_page(ui) else { return };
    ui.act_on_screen(|s| s.ask_still(key, (width, height)));
}

/// WebKit reports a load finished before it paints, so the still waits for the first frames.
pub(super) fn loaded(ui: Ui, key: TabKey) {
    remember_after(ui, key, PAINTED);
}

pub(super) fn scrolling(ui: Ui, key: TabKey) {
    remember_after(ui, key, RESTED);
}

fn remember_after(ui: Ui, key: TabKey, wait: Duration) {
    let active = move || ui.read(|s| s.model.active);
    let Some(turn) = WAIT.with(|w| w.borrow_mut().wait(key, active())) else { return };
    spawn(async move {
        timer(wait).await;
        if WAIT.with(|w| w.borrow_mut().due(key, turn, active())) {
            remember(ui);
        }
    });
}

pub(super) fn answered(ui: Ui, key: TabKey, data: &Value) -> bool {
    let seq = data["seq"].as_u64();
    if !super::SHELL.with(|s| s.borrow().as_ref().is_some_and(|s| s.stills.awaits(key, seq))) {
        return false;
    }
    let png = data["png"].as_str().map(str::to_owned);
    let area = ui.area.get_untracked().size;
    let bound = still_bound(area.width.0, area.height.0);
    spawn(async move {
        let small = match png {
            Some(png) => blocking(move || engine::still::fit(&png, bound)).await.ok().flatten(),
            None => None,
        };
        if super::SHELL.with(|s| s.borrow_mut().as_mut().is_some_and(|s| s.stills.answer(key, seq, small.as_deref()))) {
            ui.stills.update(|n| *n += 1);
        }
    });
    true
}

pub(super) fn still(ui: Ui, key: TabKey) -> Option<Arc<str>> {
    ui.stills.get();
    if ui.read(|s| key.private || s.model.private()) {
        return None;
    }
    super::SHELL.with(|s| s.borrow().as_ref().and_then(|s| s.stills.get(key)))
}

pub(super) fn keep_space_stills() {
    super::SHELL.with(|s| s.borrow_mut().as_mut().map(super::AppShell::keep_space_stills));
}
