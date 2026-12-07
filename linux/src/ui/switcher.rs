// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::time::Duration;

use browser_core::switcher::{SHOW_DELAY, Switcher};
use browser_core::tabs::TabKey;
use nsh_core::JsonValue;
use nsh_core::prelude::*;
use tarn_nsh_shared::switcher::{Card, strip};

use super::{REFS, Ui, act, peek, read};
use crate::browser::Browser;
use crate::theme::themed;

/// How often a held Ctrl is checked; NSH reports no key release, GDK reports what is held.
const POLL: Duration = Duration::from_millis(50);

pub(super) fn press(ui: Ui, forward: bool) {
    act(ui, |b| {
        b.deck = None;
        Switcher::press(&mut b.switcher, &b.model, forward, tarn_nsh_shared::switcher::PER_ROW);
    });
    let Some(at) = presses(ui) else { return };
    watch(ui, at);
    // A first press: the strip, and the page it hides, show only if Ctrl is still held after a moment.
    if read(ui, |b| b.switcher.as_ref().is_some_and(|s| s.opened == at)) == Some(true) {
        peek::later(ui, SHOW_DELAY, move || act(ui, |b| b.switcher.iter_mut().filter(|s| s.opened == at).for_each(|s| s.shown = true)));
    }
}

fn presses(ui: Ui) -> Option<u64> {
    read(ui, |b| b.switcher.as_ref().map(|s| s.presses)).flatten()
}

fn watch(ui: Ui, at: u64) {
    peek::later(ui, POLL, move || {
        if presses(ui) != Some(at) {
            return;
        }
        drop(spawn(async move {
            let held = peek::held(webkit6::gdk::ModifierType::CONTROL_MASK).await;
            if presses(ui) != Some(at) {
                return;
            }
            if held {
                watch(ui, at);
            } else {
                act(ui, Browser::commit_switcher);
            }
        }));
    });
}

/// Asks each card's page for a picture as the strip or the deck opens, and forgets them all once
/// both are closed (`None`); a tab with no live page keeps its icon.
pub(super) fn ask_shots(ui: Ui, keys: Option<Vec<TabKey>>) {
    let Some(keys) = keys else {
        if ui.snap.with_untracked(|s| s.switcher.is_none() && s.deck.is_none()) {
            ui.switcher_shots.set(HashMap::new());
        }
        return;
    };
    for key in keys {
        if ui.switcher_shots.with_untracked(|s| s.contains_key(&key)) {
            continue;
        }
        if let Some(web) = REFS.with_borrow(|refs| refs.get(&(ui.window, key)).map(|(_, r)| *r)) {
            web.command("snapshot", JsonValue::Null);
        }
    }
}

/// A page's picture for its card, while the strip is open.
pub(super) fn shot(ui: Ui, key: TabKey, png: &JsonValue) {
    let Some(png) = png.as_str().filter(|p| p.starts_with("data:image/png;base64,")) else { return };
    let carded = |cards: &Option<(Vec<crate::snapshot::SwitcherCard>, usize)>| cards.as_ref().is_some_and(|(cards, _)| cards.iter().any(|(k, ..)| *k == key));
    if ui.snap.with_untracked(|s| carded(&s.switcher) || carded(&s.deck)) {
        ui.switcher_shots.update(|s| drop(s.insert(key, png.to_owned())));
    }
}

pub(super) fn layer(ui: Ui) -> AnyElement {
    let open = computed(move || ui.snap.with(|s| s.switcher.clone()));
    let keys = computed(move || open.with(|o| o.as_ref().map(|(cards, _)| cards.iter().map(|(k, ..)| *k).collect::<Vec<_>>())));
    effect(move || {
        let keys = keys.get();
        untracked(|| ask_shots(ui, keys));
    });
    themed(move || {
        let (cards, selected) = open.get()?;
        let cards = cards
            .into_iter()
            .map(|(key, host, title)| Card {
                icon: ui.icons.with_untracked(|i| i.find(&host)).map(|icon| icon.to_string()),
                snapshot: ui.switcher_shots.with(|s| s.get(&key).cloned()),
                host,
                title,
            })
            .collect();
        let pick = move |ix| {
            act(ui, |b| {
                b.switcher.iter_mut().for_each(|s| s.select(ix));
                b.commit_switcher();
            })
        };
        Some(strip(
            cards,
            selected,
            "Tab to move · release Ctrl to switch · Esc to stay",
            pick,
            move || act(ui, Browser::commit_switcher),
            move || act(ui, |b| b.switcher = None),
        ))
    })
}
