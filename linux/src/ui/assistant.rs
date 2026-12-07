// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use browser_core::assistant::{Origin, Pill};
use browser_core::command::{ENGINES, Engine};
use browser_core::tabs::{TabChoice, TabKey};
use browser_core::toast::Tone;
use futures_channel::oneshot;
use nsh_core::prelude::*;
use shield::ShieldLevel;
use tarn_nsh_shared::assistant::{self, BrowseStep, Platform};
use tarn_nsh_shared::theme::{Paint, Theme};
use url::Url;

use super::{Ui, act, read};
use crate::browser::Browser;
use crate::webview::browse::{self, Rules, Seen};

pub const WIDTH: f32 = 360.;

fn transport() -> Arc<dyn ai::Transport> {
    Arc::new(ai::UreqTransport)
}

static PLATFORM: Platform =
    Platform { secrets: &ai::secrets::Keyring, transport, keyring: "the Secret Service keyring", ollama_gap: None, on_device: None, link_preview: true };

#[derive(Clone, Copy)]
pub struct Host(pub Ui);

impl assistant::Host for Host {
    fn platform(self) -> &'static Platform {
        &PLATFORM
    }

    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        f(&super::core().disk)
    }

    fn origin(self) -> Option<Origin> {
        read(self.0, Browser::assistant_origin).flatten()
    }

    fn level_of(self, url: &Url) -> ShieldLevel {
        read(self.0, |b| b.model.profile().and_then(|(private, id)| b.core.level(private, id, Some(url)))).flatten().unwrap_or(ShieldLevel::Lockdown)
    }

    fn level_in(self, profile: store::Id, url: &Url) -> ShieldLevel {
        read(self.0, |b| b.core.level(false, profile, Some(url))).flatten().unwrap_or(ShieldLevel::Lockdown)
    }

    fn read_page(self) {
        act(self.0, Browser::read_page_for_assistant);
    }

    fn tabs(self) -> Vec<TabChoice> {
        read(self.0, |b| b.model.assistant_tabs(&b.core, |key, t| b.current_url(key).unwrap_or_else(|| t.url.clone()))).unwrap_or_default()
    }

    fn read_tab(self, key: TabKey) {
        act(self.0, |b| b.read_tab_for_assistant(key));
    }

    fn open(self, url: Url) {
        act(self.0, |b| {
            b.new_tab(url.as_str());
        });
    }

    fn changed(self) {
        act(self.0, |_| ());
    }

    fn inserts(self) -> bool {
        true
    }

    fn insert(self, text: String) {
        act(self.0, |b| b.insert_answer(&text));
    }

    fn search(self) -> (&'static Engine, ShieldLevel) {
        let engines: &'static [Engine] = &ENGINES;
        let chosen = read(self.0, |b| {
            let (private, id) = b.model.profile()?;
            Some((&engines[crate::input::engine_index(b.core.store(private), private, id)], b.core.level(private, id, None)?))
        });
        chosen.flatten().unwrap_or((&engines[0], ShieldLevel::Lockdown))
    }

    fn browse(self, step: BrowseStep) {
        match step {
            BrowseStep::Load { run, url } => match read(self.0, hidden_rules).flatten() {
                Some(rules) => self.0.root.run(|| drop(spawn(browse_page(self, run, url, rules)))),
                None => self.0.chat.browse_skipped(self, run),
            },
            BrowseStep::Close { run } => drop(run_on_main_thread(move || browse::close(run))),
        }
    }
}

pub(super) fn hidden_rules(b: &Browser) -> Option<Rules> {
    let (private, id) = b.model.profile()?;
    Some(Rules {
        level: b.core.level(private, id, None)?,
        levels: b.levels_in(private, Some(id)),
        lists: b.lists(),
        blocking: b.blocking_in(private, Some(id)),
        store: None,
        shown_in: None,
    })
}

async fn browse_page(host: Host, run: u64, url: Url, rules: Rules) {
    let chat = host.0.chat;
    let (tx, rx) = oneshot::channel();
    if run_on_main_thread(move || browse::load(run, url, rules, tx)).await.is_err() {
        return chat.browse_skipped(host, run);
    }
    let shown = match rx.await {
        Ok(Seen::Shown(shown)) => shown,
        Ok(_) => return chat.browse_skipped(host, run),
        Err(_) => return,
    };
    let Some(script) = chat.browse_script(host, run, &shown) else { return };
    let (tx, rx) = oneshot::channel();
    if run_on_main_thread(move || browse::read(run, script, tx)).await.is_err() {
        return chat.browse_skipped(host, run);
    }
    match rx.await {
        Ok(Seen::Read(title, text)) => chat.browse_answered(host, run, &shown, &title, &text),
        Ok(_) => chat.browse_skipped(host, run),
        Err(_) => {}
    }
}

/// Shows the chat beside the page, attaching the page when `page` is set.
pub fn open(ui: Ui, page: bool) {
    let host = Host(ui);
    if !ui.chat.open(host) {
        let text = if assistant::Host::origin(host).is_some_and(browser_core::assistant::allowed) { assistant::OFF } else { assistant::NOT_HERE };
        return act(ui, |b| b.show_toast(text, None));
    }
    ui.assistant.set(true);
    if page {
        assistant::Host::read_page(host);
    }
}

/// Summarise in a link peek: the chat opens beside the page in place of the peek and summarises
/// the page read for it, or says why it cannot.
pub fn summarise(ui: Ui, origin: Origin, pill: Pill) {
    match ui.chat.summarise(Host(ui), origin, pill) {
        Ok(()) => {
            ui.assistant.set(true);
            act(ui, Browser::close_link_peek);
        }
        Err(why) => {
            let tone = if why == browser_core::assistant::NOT_HERE { Tone::Warning } else { Tone::Info };
            if why == browser_core::assistant::SUMMARY_ATTACHED {
                ui.assistant.set(true);
            }
            act(ui, |b| b.show_toast_as(tone, why, None));
        }
    }
}

/// Attaches what was read for the chat; a selection opens the chat first and a selection's
/// command sends it.
pub fn attach(ui: Ui, pages: Vec<(Origin, Pill, Option<String>)>) {
    for (origin, pill, command) in pages {
        if matches!(pill, Pill::Selection { .. }) && !ui.assistant.get_untracked() {
            open(ui, false);
        }
        match (&pill, command) {
            (Pill::Page { .. }, Some(command)) => ui.chat.offer_page(Host(ui), origin, pill, &command),
            (_, command) => ui.chat.ask_selection(Host(ui), origin, pill, command.as_deref()),
        }
    }
}

/// A pinch on the page: the chat opens with the page attached and Summarize in its question field.
pub fn summarise_page(ui: Ui) {
    open(ui, false);
    if ui.assistant.get_untracked() {
        act(ui, Browser::summarise_page);
    }
}

/// A card beside the page, drawn like the sidebar so both follow the theme and its corners.
pub fn panel(ui: Ui) -> View {
    view()
        .w(px(WIDTH))
        .flex_none()
        .rounded(px(Theme::radius_tile()))
        .overflow_hidden()
        .paint(Theme::sidebar())
        .shadow(assistant::float())
        .child(assistant::card(Host(ui), ui.chat, move || ui.assistant.set(false)))
}

/// Tidy Tab Titles: sends the unnamed pinned tabs' ids, sites and titles and renames them as the
/// checked answer says, after a confirmation that lists each rename.
pub fn tidy_titles(ui: Ui) {
    let Some((space, request)) = read(ui, Browser::assistant_titles).flatten() else {
        return act(ui, |b| b.show_toast("No pinned web tab to rename", None));
    };
    act(ui, |b| b.show_toast("Asking the assistant for shorter titles…", None));
    assistant::tidy_titles(
        Host(ui),
        request,
        move || read(ui, |b| browser_core::sidebar::grouping_here(&b.model, &b.core, space)) == Some(true),
        move |renames| read(ui, |b| browser_core::sidebar::retitle_preview(&b.model.tabs, renames)).unwrap_or_default(),
        move |renames| act(ui, |b| b.apply_assistant_titles(space, &renames)),
        move |why| act(ui, |b| b.show_toast_as(browser_core::toast::Tone::Warning, why, None)),
    );
}

/// Clean Up's Group with Assistant: sends the loose tabs' ids, sites and titles and files them as
/// the checked answer says, after a confirmation.
pub fn group_tabs(ui: Ui) {
    let Some((space, request)) = read(ui, Browser::assistant_grouping).flatten() else {
        return act(ui, |b| b.show_toast("The assistant has nothing to group here", None));
    };
    act(ui, |b| b.show_toast("Asking the assistant to group the tabs…", None));
    assistant::group_tabs(
        Host(ui),
        request,
        move || read(ui, |b| browser_core::sidebar::grouping_here(&b.model, &b.core, space)) == Some(true),
        move |sent, proposal| {
            tarn_nsh_shared::motion::resort();
            act(ui, |b| b.apply_assistant_groups(space, &sent, &proposal));
        },
        move |why| act(ui, |b| b.show_toast_as(browser_core::toast::Tone::Warning, why, None)),
    );
}
