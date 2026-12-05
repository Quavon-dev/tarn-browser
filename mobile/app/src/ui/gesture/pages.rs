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
    pub live: AnimatedValue,
    pub pin: AnimatedValue,
    pub previous: Option<TabKey>,
    pub next: Option<TabKey>,
    pub turn: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PageSlide {
    pub slide: AnimatedValue,
    back: AnimatedValue,
    ahead: AnimatedValue,
}

impl Default for PageSlide {
    fn default() -> Self {
        PageSlide { slide: animated_value(0.), back: animated_value(0.), ahead: animated_value(0.) }
    }
}

impl PageSlide {
    pub fn page(self) -> AnimatedNode {
        let reach = 100_000.;
        let right = self.slide.interpolate(&[0., reach], &[0., reach]).mul(&self.back);
        right.add(&self.slide.interpolate(&[-reach, 0.], &[-reach, 0.]).mul(&self.ahead))
    }

    pub(super) fn lead(self, previous: bool, next: bool) {
        self.back.set(moves::follow(1., previous));
        self.ahead.set(moves::follow(1., next));
    }

    pub(super) fn stay(self) {
        self.back.set(0.);
        self.ahead.set(0.);
    }
}

pub(in crate::ui) fn following(ui: Ui) -> impl IntoElement {
    dynamic(move || ui.swiping.get().filter(|_| ui.gesture.get()).map(|s| pages(ui, s)))
}

fn pages(ui: Ui, s: Swiping) -> View {
    let width = untracked(|| ui.area.get().size.width.0).max(1.);
    let (previous, next) = (s.previous.is_some(), s.next.is_some());
    let ends = [-width, 0., width].map(|dx| moves::pages(dx, width, previous, next));
    let dx = s.slide.mul(&s.live).add(&s.pin);
    let beside = [(0, s.previous), (2, s.next)].into_iter().filter(|_| !m::reduced()).filter_map(|(side, key)| {
        let at = dx.interpolate(&[-width, 0., width], &ends.map(|e| e[side]));
        Some(view().absolute().inset_0().bg(Theme::surface).child(beside(ui, key?)).bind_translate_x(&at))
    });
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .bind_opacity(&s.fade)
        .children(beside.collect::<Vec<_>>())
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
