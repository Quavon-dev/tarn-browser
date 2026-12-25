// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use browser_core::sidebar::SWIPE_GAP;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use tarn_nsh_shared::switcher::{Card, DECK_CARD, DECK_GAP, deck};

use super::{BROWSERS, Panel, Ui, act, focus_page, new_tab, peek, site_tile, switcher};
use crate::browser::Browser;
use crate::controls::{body, icon_button, row};
use crate::icons;
use crate::theme::{Theme, themed};

/// The keys that move the selection repeat while held; the others act once per press.
const MOVES: [&str; 6] = ["left", "right", "up", "down", "home", "end"];
const ACTS: [&str; 4] = ["enter", "space", "backspace", "delete"];

/// The gestures bar under the page: the tab deck, the active tab and a new tab. Swiping sideways
/// on it switches tabs; swiping up opens the deck.
pub(super) fn bar(ui: Ui) -> AnyElement {
    let shown = computed(move || ui.snap.with(|s| s.gestures.clone()));
    let width = signal(0f32);
    themed(move || {
        let (count, active) = shown.get()?;
        let current =
            row(Some(SharedString::from("Show All Tabs")), move || act(ui, Browser::toggle_deck))
                .flex_1()
                .min_w(px(0.))
                .h(px(Theme::tab_row()))
                .justify_center()
                .gap_2()
                .px_3()
                .children(active.map(|(_, host, title)| {
                    view().flex_row().items_center().gap_2().min_w(px(0.)).child(site_tile(ui, &host, 16.)).child(body(title).truncate())
                }));
        Some(
            view()
                .flex_row()
                .flex_none()
                .items_center()
                .gap_1()
                .pt(px(6.))
                .test_id("gestures-bar")
                .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
                .on_wheel(move |e: &WheelEvent| {
                    if let WheelDelta::Points(p) = e.delta {
                        swiped(ui, p.x.0, p.y.0, width.get_untracked());
                    }
                })
                .child(icon_button(icons::LAYOUT_GRID, &format!("Show All Tabs ({count})"), move || act(ui, Browser::toggle_deck)))
                .child(current)
                .child(icon_button(icons::PLUS, "New Tab", move || new_tab(ui))),
        )
    })
}

fn swiped(ui: Ui, dx: f32, dy: f32, width: f32) {
    paused(ui, width);
    BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window).map(|b| b.bar_swiped(dx, dy, Instant::now())));
    peek::later(ui, SWIPE_GAP, move || paused(ui, width));
}

fn paused(ui: Ui, width: f32) {
    let end = BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window).and_then(|b| b.bar_paused(Instant::now(), width)));
    if let Some(end) = end {
        act(ui, |b| b.bar_end(end));
    }
}

/// Closes the deck, as a panel or the address field opening over it does.
pub(super) fn close(ui: Ui) {
    if ui.snap.with_untracked(|s| s.deck.is_some()) {
        act(ui, |b| b.deck = None);
    }
}

/// The open deck over the page, driven by the keys of `gesture::deck_key` and Esc while no text
/// field has the keyboard.
pub(super) fn layer(ui: Ui) -> AnyElement {
    let open = computed(move || ui.snap.with(|s| s.deck.clone()));
    let keys = computed(move || open.with(|o| o.as_ref().map(|(cards, _)| cards.iter().map(|(k, ..)| *k).collect::<Vec<_>>())));
    effect(move || {
        let keys = keys.get();
        untracked(|| switcher::ask_shots(ui, keys));
    });
    // The deck takes the keyboard from the page or a field under it, so its keys reach it, and
    // gives it back to the page when it closes, unless a panel or the address field took over.
    let first = element_ref();
    let shown = computed(move || open.with(Option::is_some));
    let was = std::cell::Cell::new(false);
    effect(move || {
        let now = shown.get();
        if now {
            drop(set_timeout(Duration::ZERO, move || first.focus()));
        } else if was.get() {
            drop(set_timeout(Duration::ZERO, move || {
                if ui.panel.get_untracked() == Panel::None && !ui.editing.get_untracked() {
                    focus_page(ui);
                }
            }));
        }
        was.set(now);
    });
    themed(move || {
        let (cards, selected) = open.get()?;
        for (keys, repeat) in [(MOVES.as_slice(), true), (ACTS.as_slice(), false)] {
            let options = KeyOptions { when: When::NotEditing, repeat, for_focus: true, ..KeyOptions::default() };
            for key in keys {
                on_key_with(key, options, move |_| {
                    act(ui, |b| {
                        b.deck_key(key);
                    })
                });
            }
        }
        on_key_with("escape", KeyOptions { when: When::NotEditing, ..KeyOptions::default() }, move |_| close(ui));
        let keys: Vec<_> = cards.iter().map(|(k, ..)| *k).collect();
        let cards = cards
            .into_iter()
            .map(|(key, host, title)| Card {
                icon: ui.icons.with_untracked(|i| i.find(&host)).map(|icon| icon.to_string()),
                snapshot: ui.switcher_shots.with(|s| s.get(&key).cloned()),
                host,
                title,
            })
            .collect();
        let (pick, shut) = (keys.clone(), keys);
        Some(deck(
            cards,
            selected,
            &first,
            move |ix| act(ui, |b| b.open_from_deck(pick[ix])),
            move |ix| act(ui, |b| b.close_tab(shut[ix])),
            move || {
                close(ui);
                new_tab(ui);
            },
            move |width| {
                let columns = browser_core::gesture::deck_columns(width, DECK_CARD, DECK_GAP);
                if BROWSERS.with_borrow(|w| w.get(&ui.window).and_then(|b| b.deck).is_some_and(|d| d.columns != columns)) {
                    BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window).and_then(|b| b.deck.as_mut()).map(|d| d.columns = columns));
                }
            },
        ))
    })
}
