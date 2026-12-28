// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Browse for Me's hidden view (S40): one view, out of sight, in a temporary store of its own. It
//! is judged as a pop-up of the search page, loads only what `Browse::may_load` allows, downloads
//! nothing and refuses every question.

use std::rc::Rc;

use browser_core::assistant::{self as chat, Pill};
use browser_core::browse::{self, Browse};
use browser_core::command::ENGINES;
use serde_json::{Value, json};
use shield::ShieldLevel;
use url::Url;

use super::level_in;
use crate::data::Platform;
use crate::hidden::{self, Commands, Hidden, Seen};
use crate::shell::{BURNER_PREFIX, Shell};

/// How the hidden view's name starts, before its run's number.
pub(crate) const VIEW: &str = "browse:";

pub(crate) struct Run<D> {
    browse: Browse,
    /// Dropped with the run, which deletes what the view kept.
    _data: D,
    view: hidden::Run,
}

impl<D: Platform> Shell<D> {
    pub(super) fn browse_for_me(&mut self) {
        let Some(origin) = self.chat_ready().filter(|_| self.chat.can_send()) else { return };
        let level = self.model.profile().and_then(|key| self.core.profiles.borrow().get(&key).map(|rt| rt.profile.shield_level));
        let engine = &ENGINES[self.search_engine()];
        let started = Browse::start(&self.core.disk, origin, level.unwrap_or(ShieldLevel::Lockdown), engine, &self.chat.question);
        let (browse, url) = match started {
            Ok(started) => started,
            Err(why) => return self.chat_do(|t| t.notify(why)),
        };
        let Some(data) = D::ephemeral(Rc::new(|_| {})) else { return };
        let Some(store) = data.store_id().strip_prefix("private:").map(|id| format!("{BURNER_PREFIX}{id}")) else { return };
        let (status, ticket) = (browse.status(), self.chat.ticket());
        let view = hidden::Run::new(ticket, browse.origin().profile, store, url.to_string());
        self.chat.run = Some(Run { browse, _data: data, view });
        self.chat.place(String::new());
        self.chat_do(|t| t.browsing(Some(status)));
        self.browse_page(&url);
    }

    fn browse_page(&mut self, url: &Url) {
        if let Some(run) = &mut self.chat.run {
            run.view.turn();
        }
        self.browse_load(url);
    }

    fn browse_load(&mut self, url: &Url) {
        let seq = self.next_seq();
        let core = &self.core;
        let Some(run) = &mut self.chat.run else { return };
        if !Browse::may_load(url, |u| level_in(core, false, run.view.profile, u)) {
            return self.browse_skip();
        }
        run.view.load(url, seq);
    }

    fn browse_skip(&mut self) {
        if let Some(next) = self.chat.run.as_mut().map(|run| run.browse.skipped()) {
            self.browse_next(next);
        }
    }

    fn browse_next(&mut self, next: Option<Url>) {
        if let Some(url) = next {
            let status = self.chat.run.as_ref().map(|run| run.browse.status()).unwrap_or_default();
            self.chat_do(|t| t.browsing(Some(status)));
            return self.browse_page(&url);
        }
        let Some(run) = self.chat.run.take() else { return };
        let Some(origin) = self.chat_ready() else { return };
        let question = run.browse.question().to_owned();
        match run.browse.finish(&self.core.disk) {
            Ok(pages) => self.browse_send(origin, pages, &question),
            Err(why) => self.chat_do(|t| [t.browsing(None), t.notify(why)].concat()),
        }
        self.chat_save();
    }

    fn browse_send(&mut self, origin: chat::Origin, pages: Vec<Pill>, question: &str) {
        self.chat_do_at(|t, level| t.browse_send(pages, question, browser_core::now(), origin, true, level));
    }

    /// The page `call`'s timer belongs to had its time.
    pub(super) fn browse_late(&mut self, call: &Value) {
        if self.chat.run.as_ref().is_some_and(|run| run.view.late(call)) {
            self.browse_skip();
        }
    }

    pub(super) fn browse_timer(&mut self) -> Option<Value> {
        self.chat.run.as_mut()?.view.timer(json!({ "do": "assistant", "act": "browseLate" }))
    }

    pub(crate) fn browse_view(&self) -> Option<Hidden> {
        let run = &self.chat.run.as_ref()?.view;
        Some(run.view(VIEW, self.profile_props_of(false, run.profile)?))
    }

    /// What the hidden view named `name` reports; the commands it gets back.
    pub(crate) fn browse_event(&mut self, name: &str, event: &str, data: &Value) -> Commands {
        if let Some(refused) = hidden::refusal(event, data) {
            return refused;
        }
        let Some(run) = self.chat.run.as_mut().filter(|run| run.view.is(VIEW, name)) else { return Vec::new() };
        match run.view.seen(event, data, &["resultLinks", "pageText"]) {
            Seen::Nothing => {}
            Seen::Shown(shown) => return self.browse_read(&shown).into_iter().collect(),
            Seen::Answered => match Url::parse(data["url"].as_str().unwrap_or_default()) {
                Ok(shown) => {
                    let core = &self.core;
                    let text = data["text"].as_str().unwrap_or_default();
                    let next = run.browse.answered(&shown, &run.view.title, text, |u| level_in(core, false, run.view.profile, u));
                    self.browse_next(next);
                }
                Err(_) => self.browse_skip(),
            },
            Seen::Again(url) => self.browse_load(&url),
            Seen::Failed => self.browse_skip(),
        }
        Vec::new()
    }

    /// The read the page `shown` gets, or none where the run may not keep it, and then it goes on.
    fn browse_read(&mut self, shown: &Url) -> Option<(&'static str, Value)> {
        let seq = self.next_seq();
        let core = &self.core;
        let run = self.chat.run.as_mut()?;
        let Some(script) = run.browse.script(shown, |u| level_in(core, false, run.view.profile, u)) else {
            self.browse_skip();
            return None;
        };
        run.view.ask(seq);
        let links = engine::page_scripts::result_links_script(shown).is_some_and(|links| links == script);
        Some(if links { ("readResultLinks", json!({ "seq": seq })) } else { ("readText", json!({ "seq": seq, "maxChars": browse::MAX_PAGE_CHARS })) })
    }
}
