// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_base::Input;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use browser_core::prompts::{meaning, return_answers};
use nsh_base::ButtonElement;
use tarn_nsh_shared::controls::{return_hint, secure_button, secure_surface, tinted_tile};
use tarn_nsh_shared::theme::Secure;

use super::{Screen, Ui};

use crate::events::Answer;
use crate::shell::PromptRequest;
use crate::theme::Theme;

const TILE: f32 = 32.;
pub(super) const RADIUS: f32 = 12.;

fn label(content: impl IntoReactive<SharedString>) -> Text {
    super::label(content).text_color(Secure::text)
}

fn caption(content: impl IntoReactive<SharedString>) -> Text {
    super::caption(content).text_color(Secure::muted)
}

fn accent_pill(name: &str, press: impl Fn() + 'static) -> ButtonElement {
    secure_button(name, press, true)
}

fn keyed_pill(name: &str, press: impl Fn() + 'static) -> ButtonElement {
    accent_pill(name, press).child(return_hint())
}

fn pill(name: &str, press: impl Fn() + 'static) -> ButtonElement {
    secure_button(name, press, false)
}

fn answer(ui: Ui, accept: bool, remember: bool, text: Option<String>, user: Option<String>, password: Option<String>) {
    ui.act(|s| s.answer(Answer { accept, text, user, password, remember }));
}

/// A prompt's answer field, in the `Secure` colours no theme reaches.
fn field(value: Signal<String>, label: &'static str, masked: bool) -> Input {
    super::text_field(label, label)
        .bg(Secure::control)
        .border_color(Secure::hairline)
        .placeholder_color(Secure::faint)
        .text_color(Secure::text)
        .value(move || value.get())
        .on_change(move |v: &str| value.set(v.to_owned()))
        .masked(masked)
        .auto_capitalize(AutoCapitalize::None)
        .test_id(label)
}

fn tile(kind: &str) -> View {
    let name = browser_core::glyphs::glyph(kind);
    let source = tarn_nsh_shared::icons::named(name).unwrap_or(tarn_nsh_shared::icons::INFO);
    let warn = name == "triangle-alert";
    tinted_tile(source, TILE, if warn { Secure::warning() } else { Secure::accent() })
}

fn head(origin: &str, asked: String, kind: &str, meaning: Option<String>) -> View {
    view().flex_row().gap_3().child(tile(kind)).child(
        view()
            .flex_1()
            .gap_1()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_1()
                    .child(label(origin.to_owned()).font_weight(FontWeight::BOLD))
                    .child(label(asked).text_color(Secure::muted)),
            )
            .child(meaning.map(|m| caption(m).number_of_lines(0))),
    )
}

fn body(ui: Ui, prompt: PromptRequest) -> AnyElement {
    let buttons = view().flex_row().flex_wrap().gap_2();
    match prompt.kind.as_str() {
        "alert" => buttons.child(keyed_pill("OK", move || answer(ui, true, false, None, None, None))).into_element(),
        "confirm" => buttons
            .child(keyed_pill("OK", move || answer(ui, true, false, None, None, None)))
            .child(pill("Cancel", move || answer(ui, false, false, None, None, None)))
            .into_element(),
        "resend form" => buttons
            .child(pill("Send Again", move || answer(ui, true, false, None, None, None)).text_color(Secure::danger))
            .child(accent_pill("Cancel", move || answer(ui, false, false, None, None, None)))
            .into_element(),
        "text" => {
            let value = signal(prompt.default.clone().unwrap_or_default());
            view()
                .gap_2()
                .child(field(value, "Answer", false).on_submit(move |v: &str| answer(ui, true, false, Some(v.to_owned()), None, None)))
                .child(
                    buttons
                        .child(accent_pill("OK", move || answer(ui, true, false, Some(value.get_untracked()), None, None)))
                        .child(pill("Cancel", move || answer(ui, false, false, None, None, None))),
                )
                .into_element()
        }
        "credentials" => {
            let (user, password) = (signal(String::new()), signal(String::new()));
            view()
                .gap_2()
                .child(prompt.realm.clone().map(|r| caption(format!("Realm: {r}"))))
                .child(prompt.insecure.then(|| caption("This connection is not secure: the password would be sent unencrypted.").text_color(Secure::warning)))
                .child(field(user, "User name", false))
                .child(
                    field(password, "Password", true).on_submit(move |v: &str| answer(ui, true, false, None, Some(user.get_untracked()), Some(v.to_owned()))),
                )
                .child(
                    buttons
                        .child(accent_pill("Sign In", move || answer(ui, true, false, None, Some(user.get_untracked()), Some(password.get_untracked()))))
                        .child(pill("Cancel", move || answer(ui, false, false, None, None, None))),
                )
                .into_element()
        }
        _ => {
            let remember = ui.read(|s| s.remembers(&prompt));
            buttons
                .justify_end()
                .child(tarn_nsh_shared::controls::secure_ghost("Deny", move || answer(ui, false, false, None, None, None)))
                .child(secure_button("Allow Once", move || answer(ui, true, false, None, None, None), !remember))
                .child(remember.then(|| accent_pill("Always Allow", move || answer(ui, true, true, None, None, None))))
                .into_element()
        }
    }
}

/// Esc declines without remembering the answer; Enter, not held, accepts an alert or a confirm
/// only while neither a field nor the page has the keyboard, so typing cannot answer it.
fn keys(decline: impl Fn() + 'static, accept: Option<impl Fn() + Clone + 'static>, inside: Signal<bool>) -> Option<AnyElement> {
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| decline());
    accept.map(|accept| tarn_nsh_shared::confirm::return_in_card(inside, accept))
}

fn card() -> View {
    secure_surface(RADIUS).flex_col().gap_3().p_3().shadow(Theme::elevation(4., 14.))
}

fn placed(card: View) -> View {
    view().m_3().bind_motion(&tarn_nsh_shared::motion::popup_in()).child(card)
}

/// The glyph of the permission the active page asks for, which the prompt's card points at.
pub(super) fn request_mark(ui: Ui) -> AnyElement {
    let kind = computed(move || ui.read(|s| s.active_prompt().filter(|p| p.is_permission()).map(|p| p.kind.clone())));
    dynamic(move || kind.get().map(|kind| tarn_nsh_shared::request::request_mark(ui.pointer, &kind)))
}

pub fn prompt_panel(ui: Ui) -> impl IntoElement {
    let external = signal(None);
    let first = signal(None);
    effect(move || external.set(ui.read(|s| s.external.clone())));
    effect(move || first.set(ui.read(|s| s.active_prompt().cloned())));
    let card_ref = element_ref();
    let inside = tarn_nsh_shared::confirm::focus_within(card_ref);
    dynamic(move || {
        if let Some((_, url)) = external.get() {
            let from = ui.read(|s| s.external_origin.clone());
            if !ui.editing.get() && ui.screen.get() == Screen::Browse {
                on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| ui.act(|s| s.confirm_external(false)));
            }
            let asked = if from.is_empty() { "This address opens another app:".to_owned() } else { format!("{from} wants to open:") };
            return Some(
                placed(
                    card().child(head("Open in another app?", String::new(), "external", Some(asked))).child(label(url)).child(
                        view()
                            .flex_row()
                            .gap_2()
                            .child(accent_pill("Open", move || ui.act(|s| s.confirm_external(true))))
                            .child(pill("Cancel", move || ui.act(|s| s.confirm_external(false)))),
                    ),
                )
                .into_element(),
            );
        }
        let Some(prompt) = first.get() else { return super::extensions::ask(ui).map(IntoElement::into_element) };
        let prompt: PromptRequest = prompt;
        let simple = return_answers(&prompt.kind);
        // The address field and the sheets keep their own Esc and Enter.
        let shortcuts = dynamic(move || {
            (!ui.editing.get() && ui.screen.get() == Screen::Browse && !ui.confirmations.showing())
                .then(|| keys(move || answer(ui, false, false, None, None, None), simple.then_some(move || answer(ui, true, false, None, None, None)), inside))
                .flatten()
        });
        let tailed = prompt.is_permission();
        let card = card()
            .child(head(&prompt.origin, prompt.ask(), &prompt.kind, prompt.message.clone().or_else(|| meaning(&prompt.kind).map(str::to_owned))))
            .child(body(ui, prompt));
        let card = if tailed { tarn_nsh_shared::request::pointing_card(ui.pointer, card) } else { card };
        Some(placed(card).element_ref(&card_ref).child(shortcuts).into_element())
    })
}
