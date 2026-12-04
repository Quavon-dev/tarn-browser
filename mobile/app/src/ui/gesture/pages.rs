// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::gesture as moves;
use browser_core::tabs::TabKey;
use nsh_core::prelude::*;
use tarn_nsh_shared::motion as m;

use super::super::Ui;
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Swiping {
    pub slide: AnimatedValue,
    pub fade: AnimatedValue,
    pub shown: Option<TabKey>,
    pub previous: Option<TabKey>,
    pub next: Option<TabKey>,
    pub turn: u64,
}

pub(in crate::ui) fn following(ui: Ui) -> impl IntoElement {
    dynamic(move || ui.swiping.get().filter(|_| ui.gesture.get()).map(|s| pages(ui, s)))
}

fn pages(ui: Ui, s: Swiping) -> View {
    let width = untracked(|| ui.area.get().size.width.0).max(1.);
    let (previous, next) = (s.previous.is_some(), s.next.is_some());
    let ends = [-width, 0., width].map(|dx| moves::pages(dx, width, previous, next));
    let at = move |side: usize| s.slide.interpolate(&[-width, 0., width], &ends.map(|e| e[side]));
    let reduced = m::reduced();
    let place = move |pane: View, side: usize| if reduced { pane } else { pane.bind_translate_x(&at(side)) };
    let shown = s.shown.map(|key| {
        place(view().absolute().inset_0().child(dynamic(move || super::still(ui, key).map(|png| view().flex_1().bg(Theme::page).child(capture(png))))), 1)
    });
    let beside = [(0, s.previous), (2, s.next)]
        .into_iter()
        .filter(|_| !reduced)
        .filter_map(|(side, key)| Some(place(view().absolute().inset_0().bg(Theme::surface).child(beside(ui, key?)), side)));
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .bind_opacity(&s.fade)
        .children(shown.into_iter().chain(beside).collect::<Vec<_>>())
}

fn capture(png: std::sync::Arc<str>) -> impl IntoElement {
    image(SharedString::from(png)).w_full().h_full()
}

fn beside(ui: Ui, key: TabKey) -> AnyElement {
    dynamic(move || match super::still(ui, key) {
        Some(png) => capture(png).into_element(),
        None => super::deck::placeholder(ui, key, true),
    })
}
