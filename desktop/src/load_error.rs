// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tab shows in a page's place when the page could not load.

use browser_core::load_error::LoadError;
use browser_core::tabs::TabKey;
use rune::{Align, El, ScrollSpec, Transition, col, row};

use crate::design::{Palette, space};
use crate::keys::Command;
use crate::safety::{Look, action, body, head, small};
use crate::state::State;

pub fn view(s: &State, key: TabKey, p: &Palette) -> Option<El> {
    let tab = s.model.tab(key)?;
    let error = s.live.get(&key).and_then(|l| l.failed.as_ref());
    let refused = if error.is_none() { s.turned_away(key) } else { None };
    let site = browser_core::command::history_detail(&tab.url).0;
    let front = s.model.active == Some(key);
    let mut ways = row().w_full().pt(space::S4).gap(space::S3).center().flex_wrap();
    let mut card = col().gap(space::S5).w_full().max_w(520.0).px(space::S7);
    let offers = s.offers_outdated(key);
    let confirms = offers && s.asks_outdated(key);
    if let Some(error) = error {
        ways = ways.child(action("retry", "Try Again", Look::Main, false, p, move |s, _| s.retry(key)));
        card = card
            .child(head("triangle-alert", p.ink_muted, &error.heading(&site), String::new(), p))
            .child(body(error.advice().to_owned(), p).align(Align::Center))
            .children((offers && !confirms).then(|| small(browser_core::staleness::OFFER, p).align(Align::Center)));
    } else {
        let why = refused?;
        let file = tab.url.starts_with("file:");
        let heading = if file { LoadError::FILE } else { LoadError::OTHER_KIND };
        let advice = if file { "That way no page or link can open a file on its own.".to_owned() } else { why };
        card = card.child(head(if file { "file-text" } else { "globe" }, p.ink_muted, heading, String::new(), p)).child(body(advice, p).align(Align::Center));
        if file {
            ways = ways.child(action("open-file", "Open File…", Look::Main, false, p, |s, tx| s.open_file(tx)));
        }
    }
    if front {
        ways = if s.active_tab().is_some_and(|t| t.back) {
            ways.child(action("error-back", "Go Back", Look::Plain, false, p, |s, _| s.go_back()))
        } else {
            ways.child(action("error-edit", "Edit Address", Look::Plain, false, p, |s, tx| crate::views::run_command(s, Command::EditAddress, tx)))
        };
    }
    if offers {
        ways = ways.child(action("outdated-ask", "Continue Anyway…", Look::Quiet, s.guarded(), p, move |s, _| s.ask_outdated(key, true)));
    }
    if confirms {
        card = card.child(crate::outdated::confirm(s, key, p));
    } else if let Some(words) = error.and_then(LoadError::technical) {
        let open = error.is_some_and(|e| e.details);
        ways = ways.child(action("error-details", if open { "Hide Details" } else { "Details" }, Look::Quiet, false, p, move |s, _| {
            if let Some(error) = &mut s.live_mut(key).failed {
                error.details = !error.details;
            }
        }));
        card = card.child(ways).children(open.then(|| small(words.to_owned(), p).align(Align::Center)));
    } else {
        card = card.child(ways);
    }
    let alone = front && crate::views::error_alone(s);
    let above = s.size().map_or(96.0, |[_, h]| (h * 0.22).max(72.0));
    let page = col()
        .key("load-error")
        .role("status")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .pt(above)
        .pb(space::S7)
        .scroll(ScrollSpec::default())
        .transition(if s.still() { Transition::none() } else { Transition::opacity() })
        .child(card);
    Some(if alone { page } else { page.fill(p.card) })
}
