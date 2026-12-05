// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use browser_core::hints::Gesture;
use nsh_core::prelude::*;

use super::super::{Screen, Ui};
use crate::theme::{Theme, themed};

const SHOWN: Duration = Duration::from_secs(5);

pub(super) fn watch(ui: Ui) {
    let ready = computed(move || ui.setup.with(Option::is_none) && ui.screen.get() == Screen::Browse && ui.hint.with(Option::is_none));
    let moment = computed(move || ui.read(|s| (s.tab_count(), s.finished_loads, s.notice.is_none())));
    effect(move || {
        moment.get();
        let typing = ui.editing.get();
        if !ready.get() {
            return;
        }
        if let Some(gesture) = untracked(|| ui.read(|s| s.gesture_hint(typing))) {
            show(ui, gesture);
        }
    });
}

fn show(ui: Ui, gesture: Gesture) {
    if screen_reader() {
        return announce_for_accessibility(gesture.text());
    }
    ui.hint.set(Some(gesture));
    ui.root.run(|| {
        drop(set_timeout(SHOWN, move || {
            if ui.hint.get_untracked() == Some(gesture) {
                ui.hint.set(None);
            }
        }))
    });
}

pub(super) fn done(ui: Ui, gesture: Gesture) {
    if ui.hint.get_untracked() == Some(gesture) {
        ui.hint.set(None);
    }
    ui.read(|s| s.gesture_learned(gesture));
}

pub(super) fn callout(ui: Ui) -> AnyElement {
    tarn_nsh_shared::motion::presence(
        move || ui.hint.get().filter(|_| ui.screen.get() == Screen::Browse),
        |_| false,
        move |shown| {
            view().absolute().left(px(0.)).right(px(0.)).bottom(relative(1.)).pb_2().px_3().items_center().pointer_events(PointerEvents::BoxNone).child(themed(
                move || {
                    tarn_nsh_shared::controls::toast(browser_core::toast::Tone::Info)
                        .pr_4()
                        .max_w(relative(1.))
                        .shadow(Theme::elevation(4., 14.))
                        .on_press(move || ui.hint.set(None))
                        .child(text(shown.get().text()).number_of_lines(2).flex_shrink(1.).min_w_0().text_color(Theme::text()))
                },
            ))
        },
    )
}
