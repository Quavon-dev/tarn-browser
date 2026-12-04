// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod bar;
mod deck;

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use browser_core::gesture::Stills;
use browser_core::haptics::Event;
use browser_core::tabs::TabKey;
use nsh_base::button;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use tarn_nsh_shared::haptics::play;
use tarn_nsh_shared::motion as m;

use super::{Screen, Ui, bars, icons};
use crate::shell::Effect;
use crate::theme::{MARK_SIZE, Paint, TOUCH_TARGET, Theme, themed};

pub(super) use bar::bottom;
pub(super) use deck::{deck, top_of_face};

const MARK: f32 = MARK_SIZE * 1.3;
const BREATH: Duration = Duration::from_millis(3200);

thread_local! {
    static STILLS: RefCell<Stills<TabKey>> = RefCell::new(Stills::default());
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
    when(move || ui.gesture.get() && (super::start_shown(ui) || overview(ui)), move || themed(wash))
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
    view()
        .flex_1()
        .relative()
        .child(button().accessibility_label("Search or enter an address").absolute().inset(px(0.)).on_press(move || {
            light();
            ui.edit_address();
        }))
        .child(
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_4()
                .pointer_events(PointerEvents::BoxNone)
                .child(
                    view()
                        .pointer_events(PointerEvents::None)
                        .bind_motion(&arrive())
                        .child(view().bind_motion(&float).child(image(super::logo(ui)).w(px(MARK)).h(px(MARK)))),
                )
                .child(themed(move || bars::private_badge(ui))),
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

pub(super) fn menu_actions(ui: Ui) -> impl IntoElement {
    themed(move || {
        super::surface(Theme::radius_panel())
            .flex_row()
            .justify_around()
            .items_center()
            .min_h(px(TOUCH_TARGET + 8.))
            .child(bars::back(ui))
            .child(bars::forward(ui))
            .child(bars::reload(ui))
            .child(
                super::icon_button(icons::SHARE, "Share", move || ui.show(Screen::Share))
                    .disabled(move || ui.read(|s| s.share_url().is_none()))
                    .disabled_style(|s| s.opacity(0.35)),
            )
    })
}

pub(super) fn settle(value: AnimatedValue) {
    drop(value.spring(0., spring()));
}

pub(super) fn remember(ui: Ui) {
    let Some((key, (width, height))) = super::capture::active_page(ui) else { return };
    if !ui.gesture.get_untracked() || untracked(|| !page_shown(ui)) {
        return;
    }
    ui.act_on_screen(|s| {
        let seq = s.next_seq();
        STILLS.with(|stills| stills.borrow_mut().ask(key, seq));
        vec![Effect::Command(key, "snapshotRect", json!({ "seq": seq, "x": 0, "y": 0, "width": width, "height": height }))]
    });
}

pub(super) fn answered(ui: Ui, key: TabKey, data: &Value) -> bool {
    let ours = STILLS.with(|stills| stills.borrow_mut().answer(key, data["seq"].as_u64(), data["png"].as_str()));
    if ours {
        ui.stills.update(|n| *n += 1);
    }
    ours
}

pub(super) fn still(ui: Ui, key: TabKey) -> Option<Arc<str>> {
    ui.stills.get();
    STILLS.with(|stills| stills.borrow().get(key))
}

pub(super) fn keep_only(live: &[TabKey]) {
    STILLS.with(|stills| stills.borrow_mut().keep_only(live));
}
