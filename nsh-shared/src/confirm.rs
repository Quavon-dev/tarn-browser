// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use browser_core::prompts::stable;
use browser_core::type_scale;
use nsh_base::{AlertDialogOptions, AlertDialogRole, alert_dialog};
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use nsh_core::time::{Instant, now};

use crate::controls::{Density, accent_pill, density, key_cap_on, lit_secure_surface, pill, secure_button, secure_ghost, surface, tinted_tile, typeset};
use crate::icons;
use crate::theme::{SURFACE_LIFT, SYSTEM_FONT, Secure, Theme, glow};

const WIDTH: f32 = 380.;
const DIM: Rgba = Rgba { r: 0., g: 0., b: 0., a: 0.3 };

type Then = Rc<RefCell<Option<Box<dyn FnOnce(Option<SharedString>)>>>>;

#[derive(Clone)]
struct Ask {
    options: AlertDialogOptions,
    secure: bool,
    then: Then,
    since: Instant,
}

/// A window's place for confirmations: one shows at a time, and the rest wait their turn.
#[derive(Clone, Copy)]
pub struct Confirmations {
    shown: Signal<Option<Ask>>,
    waiting: Stored<VecDeque<Ask>>,
}

impl Confirmations {
    pub fn showing(self) -> bool {
        self.shown.with(Option::is_some)
    }
}

pub fn confirmations() -> Confirmations {
    Confirmations { shown: signal_with(None, SignalEquals::Never), waiting: stored(VecDeque::new()) }
}

/// Where `at`'s confirmations show, over a dimmed window. Make it before the views that ask, so
/// their `confirm` finds it, and put it last in the window.
pub fn layer(at: Confirmations) -> AnyElement {
    provide_context(at);
    dynamic(move || at.shown.get().map(|ask| sheet(at, ask)))
}

/// Asks before a destructive action; `then` runs only on `action`.
pub fn confirm(title: impl Into<SharedString>, description: impl Into<SharedString>, action: impl Into<SharedString>, then: impl FnOnce() + 'static) {
    let options = alert_dialog().title(title).description(description).cancel("cancel", "Cancel").destructive("confirm", action).close_on_escape(true);
    ask(options, false, move |id| {
        if id.as_deref() == Some("confirm") {
            then()
        }
    });
}

/// `confirm` before widening what a site or an extension may do: on the fixed security palette,
/// solid, and without Return.
pub fn secure_confirm(title: impl Into<SharedString>, description: impl Into<SharedString>, action: impl Into<SharedString>, then: impl FnOnce() + 'static) {
    let options = alert_dialog().title(title).description(description).cancel("cancel", "Cancel").action("confirm", action).close_on_escape(true);
    ask(options, true, move |id| {
        if id.as_deref() == Some("confirm") {
            then()
        }
    });
}

/// Shows `options` in the window that asks, on the security palette and without Return when
/// `secure`; `then` gets the chosen action's id, or `None` when it closed without one.
pub fn ask(options: AlertDialogOptions, secure: bool, then: impl FnOnce(Option<SharedString>) + 'static) {
    ask_in(use_context::<Confirmations>(), options, secure, then);
}

/// `ask` in `at`'s window, after the confirmations already there are answered. Without a window,
/// a `secure` one is refused and any other shows the system's alert.
pub fn ask_in(at: Option<Confirmations>, options: AlertDialogOptions, secure: bool, then: impl FnOnce(Option<SharedString>) + 'static) {
    let Some(at) = at else {
        if secure {
            return then(None);
        }
        let answer = options.show();
        Owner::detached().run(|| drop(spawn(async move { then(answer.await.ok().and_then(|a| a.action)) })));
        return;
    };
    let ask = Ask { options, secure, then: Rc::new(RefCell::new(Some(Box::new(then)))), since: now() };
    if at.shown.with_untracked(Option::is_some) {
        at.waiting.with(|w| w.push_back(ask));
    } else {
        at.shown.set(Some(ask));
    }
}

/// Answers `ask` with `id` and shows the next one waiting. An action other than Cancel is
/// ignored until the confirmation has shown for `prompts::BYPASS_DELAY`, so what made it appear
/// cannot time a click to land on it.
fn reply(at: Confirmations, ask: &Ask, id: Option<SharedString>, now: Instant) {
    let cancels = |id: &SharedString| ask.options.actions.iter().any(|a| a.id == *id && a.role == AlertDialogRole::Cancel);
    if id.as_ref().is_some_and(|id| !cancels(id)) && !stable(ask.since, now) {
        return;
    }
    let Some(then) = ask.then.borrow_mut().take() else { return };
    let next = at.waiting.with(VecDeque::pop_front).map(|a| Ask { since: now, ..a });
    at.shown.set(next);
    then(id);
}

/// The action Return answers: the main one on the desktop, never on a secure confirmation.
fn return_answers(ask: &Ask, desktop: bool) -> Option<SharedString> {
    let main = ask.options.actions.iter().rfind(|a| a.role != AlertDialogRole::Cancel)?;
    (desktop && !ask.secure).then(|| main.id.clone())
}

fn sheet(at: Confirmations, ask: Ask) -> AnyElement {
    let asked = ask.clone();
    let answer = Rc::new(move |id: Option<SharedString>| reply(at, &asked, id, now()));
    let actions = &ask.options.actions;
    let main = actions.iter().rposition(|a| a.role != AlertDialogRole::Cancel);
    let return_id = return_answers(&ask, density() == Density::Desktop);
    let keyed = return_id.is_some();
    let row_ref = element_ref();
    let inside = focus_within(row_ref);
    let enter = return_id.map(|id| {
        let answer = answer.clone();
        return_in_card(inside, move || answer(Some(id.clone())))
    });
    let buttons = actions.iter().enumerate().map(|(ix, action)| {
        let (answer, id) = (answer.clone(), action.id.clone());
        let press = move || answer(Some(id.clone()));
        let label = action.label.to_string();
        match (ask.secure, Some(ix) == main, action.role == AlertDialogRole::Cancel) {
            (true, _, true) => secure_ghost(label, press),
            (true, primary, false) => secure_button(label, press, primary),
            (false, true, _) => accent_pill(label, press)
                .style_with(|s| s.shadow(vec![glow(Theme::accent())]))
                .children(keyed.then(|| key_cap_on("\u{21a9}", crate::glass::on_accent()))),
            (false, false, _) => pill(label, press),
        }
        .into_element()
    });
    let row = view().element_ref(&row_ref).flex_row().flex_wrap().justify_end().items_center().gap_2().children(buttons.collect::<Vec<_>>());
    let card = if ask.secure { secure_card(&ask.options) } else { themed_card(&ask.options) }.child(row);
    let dim = view().absolute().inset_0().bg(DIM).accessibility_elements_hidden(true).on_press(|| {}).bind_motion(&crate::motion::fade_in());
    let mut layer = overlay().inset_0();
    if ask.options.close_on_escape.unwrap_or(false) {
        layer = layer.on_cancel(move || answer(None));
    }
    layer
        .children(enter)
        .child(dim)
        .child(
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .p_4()
                .pointer_events(PointerEvents::BoxNone)
                .child(card.w(px(WIDTH)).max_w(relative(1.)).bind_motion(&crate::motion::popup_in())),
        )
        .into_element()
}

pub fn focus_within(card: ElementRef) -> Signal<bool> {
    let inside = signal(false);
    card.on_focus_in(move || inside.set(true));
    card.on_focus_out(move || inside.set(false));
    inside
}

pub fn return_in_card(inside: Signal<bool>, accept: impl Fn() + Clone + 'static) -> AnyElement {
    dynamic(move || {
        let (accept, for_focus) = (accept.clone(), !inside.get());
        on_key_with("enter", KeyOptions { when: When::NotEditing, for_focus, ..KeyOptions::default() }, move |_| {
            accept();
        });
        None::<View>
    })
    .into_element()
}

fn themed_card(options: &AlertDialogOptions) -> View {
    surface(Theme::radius_card()).flex_col().p_5().gap_4().text_color(Theme::text).child(head(
        options,
        tinted_tile(icons::TRIANGLE_ALERT, 32., Theme::warning()),
        Theme::text(),
        Theme::muted(),
    ))
}

fn secure_card(options: &AlertDialogOptions) -> View {
    lit_secure_surface(Theme::radius_card(), SURFACE_LIFT).flex_col().p_5().gap_4().child(head(
        options,
        tinted_tile(icons::TRIANGLE_ALERT, 32., Secure::warning()),
        Secure::text(),
        Secure::muted(),
    ))
}

fn head(options: &AlertDialogOptions, tile: View, text: Rgba, muted: Rgba) -> View {
    view().flex_row().items_start().gap_3().child(tile).child(
        view()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .pt_1()
            .gap(px(2.))
            .children(options.title.clone().map(|t| typeset(t, type_scale::TITLE).font_weight(FontWeight::SEMIBOLD).font_family(SYSTEM_FONT).text_color(text)))
            .children(options.description.clone().map(|d| typeset(d, type_scale::BODY).font_family(SYSTEM_FONT).text_color(muted))),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use browser_core::prompts::BYPASS_DELAY;
    use nsh_core::element::Runtime;

    use super::*;

    type Answers = Rc<RefCell<Vec<(&'static str, Option<SharedString>)>>>;

    fn options() -> AlertDialogOptions {
        alert_dialog().title("Allow?").cancel("cancel", "Cancel").action("confirm", "Allow")
    }

    fn asked(at: Option<Confirmations>, secure: bool, name: &'static str, answers: &Answers) {
        let answers = answers.clone();
        ask_in(at, options(), secure, move |id| answers.borrow_mut().push((name, id)));
    }

    fn shown(at: Confirmations) -> Ask {
        at.shown.get_untracked().expect("a confirmation shows")
    }

    #[test]
    fn a_second_confirmation_waits_for_the_first_and_each_is_answered_once() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let at = confirmations();
        let answers = Answers::default();
        asked(Some(at), false, "first", &answers);
        asked(Some(at), true, "second", &answers);
        let first = shown(at);
        assert!(!first.secure, "the later one does not replace the one showing");
        let later = first.since + BYPASS_DELAY;
        reply(at, &first, Some("confirm".into()), later);
        reply(at, &first, Some("confirm".into()), later + BYPASS_DELAY);
        assert_eq!(*answers.borrow(), vec![("first", Some("confirm".into()))]);
        let second = shown(at);
        assert!(second.secure);
        assert_eq!(second.since, later, "its guard starts when it shows, not when it was asked");
        reply(at, &second, None, later);
        assert_eq!(*answers.borrow(), vec![("first", Some("confirm".into())), ("second", None)]);
        assert!(at.shown.get_untracked().is_none());
    }

    #[test]
    fn a_new_confirmation_ignores_its_action_for_the_guard_delay_but_not_cancel() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let at = confirmations();
        let answers = Answers::default();
        asked(Some(at), true, "ask", &answers);
        let ask = shown(at);
        reply(at, &ask, Some("confirm".into()), ask.since + BYPASS_DELAY - Duration::from_millis(1));
        assert!(answers.borrow().is_empty(), "a click inside the guard is ignored");
        assert!(at.shown.get_untracked().is_some(), "and the confirmation stays");
        reply(at, &ask, Some("cancel".into()), ask.since);
        assert_eq!(*answers.borrow(), vec![("ask", Some("cancel".into()))]);
    }

    #[test]
    fn a_secure_confirmation_without_a_window_is_refused() {
        let answers = Answers::default();
        asked(None, true, "ask", &answers);
        assert_eq!(*answers.borrow(), vec![("ask", None)]);
    }

    #[test]
    fn return_answers_a_plain_confirmation_on_the_desktop_but_never_a_secure_one() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let at = confirmations();
        let answers = Answers::default();
        asked(Some(at), false, "plain", &answers);
        asked(Some(at), true, "secure", &answers);
        let plain = shown(at);
        assert_eq!(return_answers(&plain, true), Some("confirm".into()));
        assert_eq!(return_answers(&plain, false), None);
        reply(at, &plain, None, plain.since);
        let secure = shown(at);
        assert_eq!(return_answers(&secure, true), None);
    }
}
