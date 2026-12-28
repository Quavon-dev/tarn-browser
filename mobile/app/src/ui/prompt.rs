// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::keymap::When;
use nsh_core::prelude::*;

use browser_core::prompts::{Prompt, alarms, return_answers};
use tarn_nsh_shared::question::{self, Answers, Reply};

use super::{Screen, Ui, phone};

use crate::events::Answer;

/// Esc declines without remembering the answer; Enter, not held, accepts an alert or a confirm
/// only while neither a field nor the page has the keyboard, so typing cannot answer it.
fn keys(decline: impl Fn() + 'static, accept: Option<impl Fn() + Clone + 'static>, inside: Signal<bool>) -> Option<AnyElement> {
    on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| decline());
    accept.map(|accept| tarn_nsh_shared::confirm::return_in_card(inside, accept))
}

/// The glyph of the permission the active page asks for, which the prompt's card points at.
pub(super) fn request_mark(ui: Ui) -> AnyElement {
    let kind = computed(move || ui.read(|s| s.active_prompt().filter(|p| p.is_permission()).map(|p| p.kind.clone())));
    dynamic(move || kind.get().map(|kind| tarn_nsh_shared::request::request_mark(ui.pointer, &kind)))
}

/// The question the page in front, or an extension on it, waits on.
fn asked(ui: Ui) -> Option<(Prompt, bool)> {
    ui.read(|s| match s.active_prompt() {
        Some(p) => Some((p.prompt.clone(), s.remembers(p))),
        None => s.active_ask().map(|ask| {
            let (name, badge) = (Some(ask.name.clone()), Some(ask.badge.clone()));
            let kind = EXTENSION.to_owned();
            (Prompt { id: 0, kind, origin: ask.host.clone(), message: name, default: None, realm: badge, insecure: false, top_origin: None }, true)
        }),
    })
}

const EXTENSION: &str = "extension";

pub fn prompt_panel(ui: Ui) -> impl IntoElement {
    let external = computed(move || ui.read(|s| s.external.clone().map(|(_, url)| (url, s.external_origin.clone()))));
    let first = computed(move || (ui.read(|s| s.model.active), asked(ui)));
    let typed = Answers::default();
    effect(move || first.with(|(_, asked)| typed.start(asked.as_ref().map(|(prompt, _)| prompt))));
    let card_ref = element_ref();
    let inside = tarn_nsh_shared::confirm::focus_within(card_ref);
    dynamic(move || {
        // Where something covers the page, its question waits; what lies beside it keeps its own Esc and Enter.
        if !ui.page_screen() {
            return None;
        }
        let browsing = !ui.editing.get() && ui.screen.get() == Screen::Browse;
        let shown = |card: View| {
            Some(
                view()
                    .absolute()
                    .inset_0()
                    .z_index(3)
                    .pointer_events(PointerEvents::BoxNone)
                    .child(phone::floor(ui, move || keyboard_height().0.max(phone::BAR) + 12. + phone::SHEET_RADIUS, phone::BAR))
                    .child(phone::placed(ui, card).element_ref(&card_ref).flex_1().style_when(|| keyboard_height().0 > 0., |s| s.pb_keyboard_plus(px(12.)))),
            )
        };
        if let Some((url, origin)) = external.get() {
            let reply = move |open: bool| ui.act(|s| s.confirm_external(open));
            if browsing {
                on_key_with("escape", KeyOptions { when: When::Always, ..KeyOptions::default() }, move |_| reply(false));
            }
            return shown(phone::question(ui, false, question::external(origin.as_deref(), &url, reply)));
        }
        let (prompt, remembers) = first.get().1?;
        let extension = prompt.kind == EXTENSION;
        let reply = move |r: Reply| match extension {
            true => ui.act(|s| s.answer_ask(r.accept, r.remember, std::time::Instant::now())),
            false => {
                ui.act(|s| s.answer(Answer { accept: r.accept, text: Some(r.text), user: Some(r.user), password: Some(r.password), remember: r.remember }))
            }
        };
        let bare = move |accept: bool| move || reply(Reply { accept, ..Reply::default() });
        let simple = return_answers(&prompt.kind);
        let shortcuts = dynamic(move || (browsing && !ui.confirmations.showing()).then(|| keys(bare(false), simple.then_some(bare(true)), inside)).flatten());
        let rows = question::prompt(&prompt, typed, remembers, reply, None::<fn()>);
        let card = phone::question(ui, alarms(&prompt.kind, prompt.insecure), rows);
        let card =
            if prompt.is_permission() && !computed(move || phone::on(ui)).get() { tarn_nsh_shared::request::pointing_card(ui.pointer, card) } else { card };
        shown(card).map(|v| v.child(shortcuts))
    })
}
