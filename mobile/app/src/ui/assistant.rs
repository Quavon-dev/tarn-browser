// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::assistant::{Origin, Pill, allowed};
use browser_core::command::{ENGINES, Engine};
use browser_core::tabs::{TabChoice, TabKey};
use nsh_core::prelude::*;
use shield::ShieldLevel;
use tarn_nsh_shared::assistant::{self, BrowseStep, Platform};
use url::Url;

use super::{Screen, Ui};
use crate::theme::{Paint, Theme, themed};
use tarn_nsh_shared::sidebar::MARGIN;

const COLUMN: f32 = 340.;

#[derive(Clone, Copy)]
pub struct Host(pub Ui);

impl assistant::Host for Host {
    fn platform(self) -> &'static Platform {
        &crate::platform::ASSISTANT
    }

    fn with_store<R>(self, f: impl FnOnce(&store::Store) -> R) -> R {
        untracked(|| self.0.read(|s| f(&s.core.disk)))
    }

    fn origin(self) -> Option<Origin> {
        untracked(|| self.0.read(|s| s.assistant_origin()))
    }

    fn level_of(self, url: &Url) -> ShieldLevel {
        untracked(|| self.0.read(|s| s.model.profile().and_then(|(private, id)| s.core.level(private, id, Some(url))))).unwrap_or(ShieldLevel::Lockdown)
    }

    fn level_in(self, profile: store::Id, url: &Url) -> ShieldLevel {
        untracked(|| self.0.read(|s| s.core.level(false, profile, Some(url)))).unwrap_or(ShieldLevel::Lockdown)
    }

    fn read_page(self) {
        self.0.act_on_screen(|s| s.read_page_for_assistant());
    }

    fn tabs(self) -> Vec<TabChoice> {
        untracked(|| self.0.read(|s| s.model.assistant_tabs(&s.core, |key, _| s.tab_url(key))))
    }

    fn read_tab(self, key: TabKey) {
        self.0.act_on_screen(|s| s.read_tab_for_assistant(key));
    }

    fn open(self, url: Url) {
        self.0.act(|s| {
            s.new_tab(Some(url.as_str()));
            Vec::new()
        });
        self.0.show(Screen::Browse);
    }

    fn changed(self) {
        self.0.act(|_| Vec::new());
    }

    fn inserts(self) -> bool {
        untracked(|| self.0.read(|s| s.model.active.is_some()))
    }

    fn listens(self) -> bool {
        crate::platform::LISTENS
    }

    fn listen(self) {
        crate::platform::listen();
    }

    fn stop_listening(self) {
        crate::platform::stop_listening();
    }

    fn insert(self, text: String) {
        self.0.act_on_screen(|s| match s.snippet_target() {
            Some(_) => s.insert_snippet(&text),
            None => {
                s.notice = s.notice.take().map(|_| browser_core::snippets::NO_ANSWER_INSERT.to_owned());
                Vec::new()
            }
        });
    }

    fn search(self) -> (&'static Engine, ShieldLevel) {
        untracked(|| {
            self.0.read(|s| {
                let level = s.model.profile().and_then(|key| s.core.profiles.borrow().get(&key).map(|rt| rt.profile.shield_level));
                (&ENGINES[s.search_engine()], level.unwrap_or(ShieldLevel::Lockdown))
            })
        })
    }

    fn browse(self, step: BrowseStep) {
        super::hidden::browse(self.0, step);
    }
}

/// Hands the recogniser's reports to the chat and stops a press at 30 s or once its page or space
/// may no longer use the assistant; idle while nothing listens.
pub(super) fn watch_voice(ui: Ui) {
    if !crate::platform::LISTENS {
        return;
    }
    drop(set_interval(std::time::Duration::from_millis(200), move || {
        if !ui.chat.voice_shown() {
            return;
        }
        if ui.screen.get_untracked() != Screen::Assistant {
            ui.chat.voice_release(Host(ui));
        }
        for heard in crate::platform::take_heard() {
            ui.chat.voice_heard(heard);
        }
        ui.chat.voice_tick(Host(ui));
    }));
}

/// Shows the chat (a sheet on a phone, a column beside the page in the Mac layout), attaching the
/// page when `page` is set.
pub fn open(ui: Ui, page: bool) {
    let host = Host(ui);
    if !ui.chat.open(host) {
        let text = if assistant::Host::origin(host).is_some_and(allowed) { assistant::OFF } else { assistant::NOT_HERE };
        return ui.act_on_screen(|s| {
            s.notice = Some(text.to_owned());
            Vec::new()
        });
    }
    ui.show(Screen::Assistant);
    if page {
        assistant::Host::read_page(host);
    }
}

/// A pinch at the page's minimum zoom: the chat opens with the page attached and `/Summarize`
/// ready, where the assistant may see it; Send sends it.
pub fn summarise(ui: Ui) {
    open(ui, false);
    if ui.screen.get_untracked() == Screen::Assistant {
        tarn_nsh_shared::haptics::play(browser_core::haptics::Event::LongPress);
        ui.act_on_screen(|s| s.summarise_page());
    }
}

/// Summarise in a link preview: the chat opens in place of the preview and summarises the page
/// read for it, or says why it cannot.
pub fn summarise_peek(ui: Ui, origin: Origin, pill: Pill) {
    let result = ui.chat.summarise(Host(ui), origin, pill);
    if result.is_ok() || result == Err(browser_core::assistant::SUMMARY_ATTACHED) {
        ui.show(Screen::Assistant);
    }
    ui.act_on_screen(|s| {
        match result {
            Ok(()) => s.close_link_peek(),
            Err(why) => s.notice = Some(why.to_owned()),
        }
        Vec::new()
    });
}

/// Attaches what was read for the chat; a selection opens the chat first, a selection's command
/// sends it, and a page read for a command puts that command in the question field.
pub fn attach(ui: Ui, pages: Vec<(Origin, Pill, Option<String>)>) {
    for (origin, pill, command) in pages {
        if matches!(pill, Pill::Selection { .. }) {
            open(ui, false);
        }
        match (&pill, command) {
            (Pill::Page { .. }, Some(command)) => ui.chat.offer_page(Host(ui), origin, pill, &command),
            (_, command) => ui.chat.ask_selection(Host(ui), origin, pill, command.as_deref()),
        }
    }
}

/// The chat as a card beside the page, drawn like the sidebar.
pub fn column(ui: Ui) -> View {
    let radius = move || px(Theme::radius_tile());
    view()
        .w(px(COLUMN))
        .flex_none()
        .m(px(MARGIN))
        .ml(px(0.))
        .rounded(radius)
        .shadow(assistant::float())
        .child(themed(move || view().absolute().inset_0().rounded(radius()).paint(Theme::sidebar())))
        .child(assistant::card(Host(ui), ui.chat, move || ui.show(Screen::Browse)))
}

/// Tidy Tab Titles: sends the unnamed pinned tabs' ids, sites and titles and renames them as the
/// checked answer says, after a confirmation that lists each rename.
pub fn tidy_titles(ui: Ui) {
    let notice = move |text: String| {
        ui.act_on_screen(move |s| {
            s.notice = Some(text);
            Vec::new()
        })
    };
    let Some((space, request)) = ui.read(|s| s.assistant_titles()) else {
        return notice("No pinned web tab to rename.".to_owned());
    };
    notice("Asking the assistant for shorter titles…".to_owned());
    assistant::tidy_titles(
        Host(ui),
        request,
        move || untracked(|| ui.read(|s| browser_core::sidebar::grouping_here(&s.model, &s.core, space))),
        move |renames| ui.read(|s| browser_core::sidebar::retitle_preview(&s.model.tabs, renames)),
        move |renames| {
            ui.act(|s| {
                s.retitle_as_proposed(space, &renames);
                Vec::new()
            })
        },
        notice,
    );
}

/// Clean Up's Group with Assistant: sends the loose tabs' ids, sites and titles and files them as
/// the checked answer says, after a confirmation.
pub fn group_tabs(ui: Ui) {
    let notice = move |text: String| {
        ui.act_on_screen(move |s| {
            s.notice = Some(text);
            Vec::new()
        })
    };
    let Some((space, request)) = ui.read(|s| s.assistant_grouping()) else {
        return notice("The assistant has nothing to group here.".to_owned());
    };
    notice("Asking the assistant to group the tabs…".to_owned());
    assistant::group_tabs(
        Host(ui),
        request,
        move || untracked(|| ui.read(|s| browser_core::sidebar::grouping_here(&s.model, &s.core, space))),
        move |sent, proposal| {
            tarn_nsh_shared::motion::resort();
            ui.act(|s| {
                s.group_as_proposed(space, &sent, &proposal);
                Vec::new()
            })
        },
        notice,
    );
}
