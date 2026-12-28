// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The swipes of the phone's bar in the Gestures layout, and the tips that teach them.

use browser_core::gesture::{self, Across, Axis, Step, Swipe};
use browser_core::haptics::Event as Haptic;
use browser_core::hints::Gesture;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};

use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session, haptic, show, tab_name};
use crate::shell::Shell;

const SHOWN_MS: u64 = 5000;

#[derive(Default)]
pub(crate) struct Tips {
    /// The tabs open and the pages loaded when a tip was last looked for.
    looked: Option<(usize, u32)>,
    shown: Option<Gesture>,
    count: u64,
}

/// Whether the bar takes swipes: in the Gestures layout, where no sidebar has its place.
pub(crate) fn swiped<D: Platform>(session: &Session<D>) -> bool {
    !session.shell.sidebar_layout
}

/// Shows the tip that fits now, and takes it away with anything that comes over the page.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) -> Option<Value> {
    let s = &session.shell;
    let covered = session.setup.is_some() || !session.front.browsing() || session.field.is_some() || session.asked.is_some() || session.held.is_some();
    if covered || s.active_page().is_some_and(crate::state::warns) || s.notice.is_some() || s.chat.open || !swiped(session) {
        (session.tips.shown, session.tips.looked) = (None, None);
        return None;
    }
    if s.active_page().is_some_and(|page| page.loading || page.awaiting_commit) {
        return None;
    }
    let moment = (s.tab_count(), s.finished_loads);
    if session.tips.shown.is_some() || session.tips.looked.replace(moment) == Some(moment) {
        return None;
    }
    let gesture = session.shell.gesture_hint(false)?;
    session.tips.shown = Some(gesture);
    session.tips.count += 1;
    (!session.reads).then(|| json!({ "do": "later", "ms": SHOWN_MS, "call": { "do": "tip", "count": session.tips.count } }))
}

pub(crate) fn part<D: Platform>(session: &Session<D>) -> Value {
    session.tips.shown.map_or(Value::Null, |gesture| json!({ "text": gesture.text(), "call": { "do": "tip", "count": session.tips.count } }))
}

/// The tip's time is up, or the user pressed it.
pub(crate) fn gone<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    if call["count"] != session.tips.count || session.tips.shown.take().is_none() {
        return Out::default();
    }
    Out::of(Change::Screen)
}

fn neighbour<D: Platform>(s: &Shell<D>, swipe: Swipe) -> Option<TabKey> {
    gesture::neighbour(&s.model.visible_tab_order(), s.model.active, swipe)
}

/// The tabs a sideways swipe leads to.
pub(crate) fn beside<D: Platform>(s: &Shell<D>) -> Value {
    let at = |swipe| neighbour(s, swipe).map(tab_name);
    json!({ "previous": at(Swipe::Previous), "next": at(Swipe::Next) })
}

/// The same, with whether the web view of each may show while the swipe lasts.
pub(crate) fn pages_beside<D: Platform>(session: &Session<D>) -> Value {
    let s = &session.shell;
    let at = |swipe| {
        neighbour(s, swipe).map(|key| {
            let page = !s.tab_url(key).is_empty() && !s.pages.get(&key).is_some_and(crate::state::warns);
            json!({ "tab": tab_name(key), "page": page })
        })
    };
    json!({ "previous": at(Swipe::Previous), "next": at(Swipe::Next) })
}

fn learned<D: Platform>(session: &mut Session<D>, gesture: Gesture) {
    session.tips.shown.take_if(|shown| *shown == gesture);
    session.shell.gesture_learned(gesture);
}

/// A finger let go of the bar, `x` and `y` dp from where it began and `vx` and `vy` dp a second
/// fast, on the `address` or beside it, over a bar `width` wide. `x` runs with the reading order.
/// The answer names the tab to go to, which the shell activates once its page has slid away.
pub(crate) fn swipe<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let number = |name: &str| call[name].as_f64().unwrap_or_default() as f32;
    let (by, speed) = ((number("x"), number("y")), (number("vx"), number("vy")));
    let Some(axis) = gesture::axis(by.0, by.1).filter(|_| swiped(session) && session.front.browsing() && session.asked.is_none() && session.field.is_none())
    else {
        return Out::default();
    };
    let s = &session.shell;
    if axis == Axis::Sideways && !session.folded {
        let history = s.active_page().map_or((false, false), |page| (page.back, page.forward));
        return match gesture::across(call["address"] == true, (by.0, speed.0), number("width"), history) {
            Some(Across::Step(step)) => {
                learned(session, Gesture::Switch);
                let name = if step == Step::Back { "back" } else { "forward" };
                session.act(|s| s.active_command(name, Value::Null)).ask(haptic(Haptic::Press))
            }
            Some(Across::Switch(swipe)) => {
                let Some(key) = neighbour(s, swipe) else { return Out::default() };
                learned(session, Gesture::Switch);
                let mut out = Out::of(Change::Screen).ask(haptic(Haptic::Snap));
                out.result = json!(tab_name(key));
                out
            }
            None => Out::default(),
        };
    }
    match gesture::released(axis, by, speed, 0., session.folded) {
        Some(Swipe::Overview) => {
            learned(session, Gesture::Overview);
            Out::of(Change::Screen).ask(show("tabs")).ask(haptic(Haptic::Overview))
        }
        Some(Swipe::Collapse) if !crate::state::empty(s) => session.fold(),
        Some(Swipe::Restore) => session.unfold(),
        _ => Out::default(),
    }
}
