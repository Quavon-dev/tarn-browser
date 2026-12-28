// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tip a control shows while the pointer rests on it: what it does and its shortcut. Rune shows
//! and hides it, in the one look given here, the same on every desktop.

use std::cell::Cell;

use browser_core::text::bounded_title;
use rune::el::Shadow;
use rune::{Color, Cx, El, HelpLook};

use crate::design::{radius, space, text as type_};
use crate::keys::{self, Command};
use crate::state::State;
use crate::state::safety::Slim;

/// Seconds the pointer rests before a tip shows.
const DELAY: f64 = 0.5;

thread_local! {
    /// The view being built asks about security or has a menu open, so its controls have no tips that could cover it.
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// The look and silence of the tips in the view about to be built, and its keyboard focus ring.
pub fn prepare(s: &State, cx: &mut Cx<State>, dark: bool) {
    QUIET.set(asks(s) || s.menu.is_some());
    cx.focus_ring(2.0, 1.0, focus_ink(s, dark));
    cx.help_look(look(s, dark));
}

/// The accent, or on the glass of the site card or a slim notice, which lets a page through, an ink that
/// reads over every page.
pub fn focus_ink(s: &State, dark: bool) -> Color {
    if s.safety.site_card || Slim::ALL.into_iter().any(|slim| s.slim(slim).stands.get().is_some()) { s.secure_palette().ink } else { s.palette(dark).accent }
}

/// In the fixed colours of security surfaces on an opaque fill, so it reads over glass and pages.
fn look(s: &State, dark: bool) -> HelpLook {
    let p = s.secure_palette_in(dark);
    let shadow = Shadow { x: 0.0, y: 4.0, blur: 14.0, spread: 0.0, color: p.shadow, inset: false };
    HelpLook::system(dark)
        .fill(p.float)
        .ink(p.ink)
        .ring(1.0, p.card_edge)
        .radius(radius::CONTROL)
        .padding(space::S4, space::S2)
        .font(type_::NOTE.lh(16.0))
        .margin(space::S3)
        .delay(DELAY)
        .shadows([shadow])
        .keycaps(Color::TRANSPARENT, p.ink_muted, type_::NOTE.lh(16.0), false)
        .keycap_shape(16.0, 0.0, 0.0, space::S1, space::S4)
}

/// Whether a question or warning about security waits in some window.
fn asks(s: &State) -> bool {
    s.tab_safety().is_some_and(|t| t.asks())
        || s.page_hangs()
        || s.agent_banner().is_some_and(|b| b.asking)
        || s.ext.ask.is_some()
        || s.ext.pending.is_some()
        || s.store_offer().is_some()
        || s.themes.pane.pending.is_some()
        || s.themes.pane.offer.shown().is_some()
}

/// The keys of `command` as a tip shows them.
pub fn keys(s: &State, command: Command) -> Option<String> {
    s.bindings.get(command).map(keys::label)
}

pub trait Tip {
    /// Set after the label: a screen reader hears a tip that only repeats it as the label alone.
    fn tip(self, text: impl AsRef<str>, keys: Option<String>) -> El;
    /// The whole of a text that is cut off, while it is.
    fn tip_cut(self, text: &str) -> El;
}

impl Tip for El {
    fn tip(self, text: impl AsRef<str>, keys: Option<String>) -> El {
        let text = bounded_title(text.as_ref());
        let repeats = self.label_ref().is_some_and(|label| bounded_title(label).eq_ignore_ascii_case(&text));
        let spoken = repeats.then(|| keys.clone().unwrap_or_default());
        let tipped = if QUIET.get() { self.help("") } else { self.help(text).help_keys(keys) };
        match spoken {
            Some(keys) => tipped.description(keys),
            None => tipped,
        }
    }

    fn tip_cut(self, text: &str) -> El {
        if QUIET.get() { self } else { self.help_when_truncated(bounded_title(text)) }
    }
}
