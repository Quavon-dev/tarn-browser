// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tablet shows while the pointer rests: the hidden sidebar at the window's edge, and the card of a tab.

use std::time::{Duration, Instant};

use browser_core::hover::{self, Hover, Rest};
use browser_core::prefs;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};

use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session, key_of, tab_name};
use crate::shell::{Effect, Shell};
use crate::state;

#[derive(Default)]
pub(crate) struct Pointer {
    edge: Hover,
    rest: Rest,
    card: Option<TabKey>,
}

fn hides<D: Platform>(s: &Shell<D>) -> bool {
    s.sidebar_layout && !s.sidebar_open && !s.tabs_on_top() && s.switch_on(prefs::AUTO_HIDE_SIDEBAR)
}

fn later(what: &str, wait: Duration) -> Value {
    json!({ "do": "later", "ms": wait.as_millis() as u64 + 1, "call": { "do": what, "due": true } })
}

/// Whether the hidden sidebar lies over the page.
pub(crate) fn peeking<D: Platform>(session: &Session<D>) -> bool {
    session.pointer.edge.open && hides(&session.shell)
}

/// The pointer at `x` from the sidebar's edge of the window, or the end of a wait for it.
pub(crate) fn edge<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let hides = hides(&session.shell);
    let edge = &mut session.pointer.edge;
    if !hides {
        return if std::mem::take(edge).open { Out::of(Change::Screen) } else { Out::default() };
    }
    let mut out = Out::default();
    if call["due"] == true {
        match edge.next(now) {
            Some((open, Duration::ZERO)) => {
                if open {
                    edge.opened()
                } else {
                    edge.closed()
                }
                return Out::of(Change::Screen);
            }
            Some((_, wait)) => return out.ask(later("edge", wait)),
            None => return out,
        }
    }
    let at = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
    if edge.moved(at("x"), at("y"), call["pressed"] == true, at("reach") + hover::GRACE, at("top")..at("bottom"), now)
        && let Some((_, wait)) = edge.next(now)
    {
        out = out.ask(later("edge", wait));
    }
    out
}

/// The pointer came onto `tab`, left it, or has rested on it long enough.
pub(crate) fn hover<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let pointer = &mut session.pointer;
    let name = call["tab"].as_str().and_then(key_of);
    if call["due"] == true {
        return match pointer.rest.due(now) {
            Some((key, Duration::ZERO)) if pointer.card != Some(key) => {
                pointer.card = Some(key);
                Out::screen(session.shell.preview(key, session.size))
            }
            Some((_, wait)) if !wait.is_zero() => Out::default().ask(later("hover", wait)),
            _ => Out::default(),
        };
    }
    let closes = pointer.card.is_some();
    match (name, call["on"] == true) {
        (Some(key), true) if session.shell.switch_on(prefs::HOVER_CARDS) => {
            if pointer.rest.enter(key, now) {
                pointer.card = None;
            }
            let out = Out::of(if closes { Change::Screen } else { Change::Nothing });
            if let Some((_, wait)) = pointer.rest.due(now) { out.ask(later("hover", wait)) } else { out }
        }
        (Some(key), _) if pointer.rest.leave(key) => {
            pointer.card = None;
            Out::of(if closes { Change::Screen } else { Change::Nothing })
        }
        _ => Out::default(),
    }
}

/// The card of the tab the pointer rests on.
pub(crate) fn card<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let shown = session.pointer.card.filter(|_| s.switch_on(prefs::HOVER_CARDS) && session.front.browsing() && session.field.is_none());
    let Some((key, row)) = shown.and_then(|key| Some((key, state::tab_row(s, key)?))) else { return Value::Null };
    let (detail, note) = hover::card_lines(&s.tab_url(key), row["asleep"] == true, row["muted"] == true);
    let still = if s.switch_on(prefs::PAGE_PREVIEWS) { row["still"].clone() } else { Value::Null };
    json!({ "tab": tab_name(key), "title": row["title"], "detail": detail, "note": note, "still": still })
}

impl<D: Platform> Shell<D> {
    /// Asks an awake tab for the picture its card shows; a private one never gives any.
    fn preview(&mut self, key: TabKey, (width, height): (f32, f32)) -> Vec<Effect> {
        if !self.switch_on(prefs::PAGE_PREVIEWS) || self.model.active == Some(key) || !self.model.lifecycle.live().any(|live| live == key) {
            return Vec::new();
        }
        let mut effects = self.ask_still(key, (width.into(), height.into()));
        for effect in &mut effects {
            if let Effect::Command(_, _, args) = effect {
                args["uncovered"] = json!(false);
            }
        }
        effects
    }
}
