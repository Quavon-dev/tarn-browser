//! The message at the bottom of the card: one at a time, with at most one thing to do about it.
//! A passing one runs down only while the pointer is off it; a warning stays until dismissed.

use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::toast::Countdown;
use rune::{Align, El, Side, Tx, el, row, text};

use crate::design::{radius, size, space, text as type_};
use crate::icons::glyph;
use crate::state::State;

type Act = Rc<dyn Fn(&mut State, &mut Tx)>;

pub struct Toast {
    text: String,
    action: Option<(&'static str, Act)>,
    /// `None` for a warning.
    left: Option<Countdown>,
}

#[cfg(test)]
impl Toast {
    /// What its button does.
    pub fn action(self) -> Option<Act> {
        self.action.map(|(_, act)| act)
    }
}

const PASSING: Duration = Duration::from_millis(2200);
const ACTIONABLE: Duration = Duration::from_secs(6);

impl State {
    pub fn show_toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), action: None, left: Some(Countdown::start(PASSING, Instant::now())) });
    }

    /// A message with a button, such as Undo.
    pub fn offer(&mut self, text: impl Into<String>, label: &'static str, act: impl Fn(&mut State, &mut Tx) + 'static) {
        self.toast = Some(Toast { text: text.into(), action: Some((label, Rc::new(act))), left: Some(Countdown::start(ACTIONABLE, Instant::now())) });
    }

    /// Makes the message shown wait until it is dismissed.
    pub fn hold_toast(&mut self) {
        if let Some(t) = &mut self.toast {
            t.left = None;
        }
    }

    /// Takes the message away once its time is up; how long until then otherwise.
    pub fn expire_toast(&mut self) -> Option<Duration> {
        let left = self.toast.as_ref()?.left.filter(Countdown::running)?.left(Instant::now());
        if left.is_zero() {
            self.toast = None;
        }
        Some(left)
    }
}

pub fn view(s: &State) -> Option<El> {
    let t = s.toast.as_ref()?;
    let p = &s.secure_palette();
    let mut card = row()
        .key("toast")
        .role("status")
        .label(t.text.clone())
        .min_h(36.0)
        .max_w(520.0)
        .pl(space::S6)
        .pr(if t.action.is_some() || t.left.is_none() { space::S2 } else { space::S6 })
        .py(space::S2)
        .gap(space::S4)
        .radius(18.0)
        .center_y()
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(6.0, 20.0, p.shadow)
        .transition(crate::menus::pop(Side::Top, Align::Center))
        .on_hover_change(|s: &mut State, inside: bool, _: &mut Tx| {
            if let Some(left) = s.toast.as_mut().and_then(|t| t.left.as_mut()) {
                if inside { left.hold(Instant::now()) } else { left.resume(Instant::now()) }
            }
        });
    if t.left.is_none() {
        card = card.child(glyph("triangle-alert", 14.0, p.danger));
    }
    card = card.child(text(t.text.clone()).font(type_::BODY).color(p.ink).wrap().shrink().min_w(0.0));
    if let Some((label, act)) = &t.action {
        let act = act.clone();
        card = card.child(
            row()
                .key("toast-action")
                .role("button")
                .label(*label)
                .focusable(true)
                .h(size::BUTTON)
                .px(space::S5)
                .radius(size::BUTTON / 2.0)
                .center_y()
                .fill(p.hover)
                .hover_fill(p.press)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.toast = None;
                    act(s, tx);
                })
                .child(text(*label).font(type_::LABEL).color(p.accent)),
        );
    }
    if t.left.is_none() {
        card = card.child(
            el().key("toast-close")
                .role("button")
                .label("Dismiss")
                .focusable(true)
                .size(size::BUTTON, size::BUTTON)
                .radius(radius::FLOAT)
                .center()
                .hover_fill(p.hover)
                .on_press(|s: &mut State| s.toast = None)
                .child(glyph("close", 12.0, p.ink_faint)),
        );
    }
    Some(row().key("toast-place").pin(Some(0.0), None, Some(0.0), Some(space::S6)).center().child(card))
}
