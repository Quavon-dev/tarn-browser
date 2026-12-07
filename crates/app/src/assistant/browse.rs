// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;
use std::time::Duration;

use browser_core::ai_features::{self, AiFeature};
use browser_core::assistant as core;
use browser_core::browse::{self, Browse};
use browser_core::command::ENGINES;
use engine::{DataStore, Event, WebView};
use gpui::{Context, Task};
use shield::ShieldLevel;
use store::Id;
use url::Url;

use super::provider;
use crate::browser::{Browser, IGNORED_LOAD_ERRORS, Msg};

/// The hidden view's size, so pages lay out their results as in a window.
const FRAME: (f64, f64) = (1280., 800.);

/// Browse for Me's run (S40): one hidden view at a time, in a data store of its own that ends
/// with the run. `view` comes before `data`, so the view is dropped before its store.
pub(super) struct Run {
    browse: Browse,
    profile: Id,
    page: u64,
    generation: u64,
    committed: bool,
    reading: bool,
    view: Option<WebView>,
    data: Rc<DataStore>,
    _timeout: Task<()>,
}

/// What an event of the hidden view asks for. Prompts, pop-ups and everything else are dropped,
/// which declines and refuses them.
#[derive(Debug, PartialEq)]
enum Step {
    Read(Url, String),
    Rebuild(Url),
    Skip,
    Keep,
}

fn step(event: Event, committed: bool) -> Step {
    match event {
        Event::Finished { url, title, .. } => Step::Read(url, title),
        Event::RebuildForLink(url) | Event::ShieldLevelChanged(url) => Step::Rebuild(url),
        Event::Failed { code, .. } if IGNORED_LOAD_ERRORS.contains(&code) => Step::Keep,
        Event::Failed { .. } | Event::CertificateError { .. } | Event::WebEngineOutdated | Event::ContentProcessTerminated | Event::Closed => Step::Skip,
        Event::Blocked { .. } | Event::AgentHeld(_) | Event::HttpsRefused(_) | Event::WebEngineRequired(_) if !committed => Step::Skip,
        _ => Step::Keep,
    }
}

impl Browser {
    /// Whether the chat offers Browse for Me: the assistant is allowed here and its switch is on.
    pub(super) fn browse_offered(&self) -> bool {
        self.assistant_allowed() && self.assistant.session.as_ref().is_some_and(|s| AiFeature::Browse.on(&self.core.disk, s.profile()))
    }

    /// Starts Browse for Me for the question field: the profile's search engine loads in a hidden
    /// view at the profile's own level.
    pub(super) fn browse_for_me(&mut self, cx: &mut Context<Self>) {
        self.sync_session();
        if self.assistant.session.as_ref().is_none_or(|s| !core::view(s).can_send) {
            return;
        }
        let (Some((origin, _)), Some((profile, _))) = (self.page_origin(), self.assistant_origin()) else { return };
        let question = self.assistant.input.read(cx).text().to_owned();
        let engine = &ENGINES[self.search_engine()];
        let (browse, search) = match Browse::start(&self.core.disk, origin, profile.level, engine, &question) {
            Ok(started) => started,
            Err(why) => return self.browse_status(Err(why), cx),
        };
        let Some(data) = self.browse_store(origin.profile) else { return };
        let status = browse.status();
        let run =
            Run { browse, profile: origin.profile, page: 0, generation: 0, committed: false, reading: false, view: None, data, _timeout: Task::ready(()) };
        self.assistant.browse = Some(run);
        self.assistant.input.update(cx, |i, cx| i.set_text("", cx));
        self.browse_status(Ok(Some(status)), cx);
        self.browse_load(search, true, cx);
    }

    /// Shows the run's status, ends it with `Ok(None)`, or says why it did not start.
    fn browse_status(&mut self, status: Result<Option<String>, &str>, cx: &mut Context<Self>) {
        let Some(session) = self.assistant.session.as_mut() else { return };
        let effects = match status {
            Ok(status) => session.browsing(status),
            Err(why) => session.notify(why),
        };
        self.run_effects(effects, None, cx);
    }

    /// A data store in memory for one run, with the profile's Shield rules, which follow its
    /// changes; its views refuse every download, so it never has one.
    fn browse_store(&self, profile: Id) -> Option<Rc<DataStore>> {
        let rt = self.loaded(false, profile).filter(|rt| rt.profile.ai_enabled)?;
        let data = Rc::new(DataStore::ephemeral(Rc::new(|_| {}))?);
        self.core.apply_blocking_to(&data);
        #[cfg(windows)]
        self.core.shield_store(&data, &rt);
        drop(rt);
        self.core.browse_stores.borrow_mut().push((profile, Rc::downgrade(&data)));
        Some(data)
    }

    /// Loads `url` as a link of the search page in a new hidden view for its site's level, in
    /// place of the one before; every address and redirect hop must pass `Browse::may_load`.
    fn browse_load(&mut self, url: Url, new_page: bool, cx: &mut Context<Self>) {
        let Some(mut run) = self.assistant.browse.take() else { return };
        run.view = None;
        run.committed = false;
        run.reading = false;
        if new_page {
            run.page += 1;
            let page = run.page;
            run._timeout = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(browse::PAGE_TIMEOUT_MS)).await;
                this.update(cx, |b, cx| b.browse_timed_out(page, cx)).ok();
            });
        }
        let (generation, sink) = self.browse_sink();
        run.generation = generation;
        run.view = self.host.clone().and_then(|host| self.web_view_in(&host, false, run.profile, url.as_str(), Some(&*run.data), sink));
        if let Some(view) = &run.view {
            let level_of = self.level_in(run.profile);
            view.set_agent_gate(Some(Rc::new(move |u: &Url| Browse::may_load(u, &level_of))));
            view.refuse_downloads();
            view.set_passkeys(false);
            view.set_frame(0., 0., FRAME.0, FRAME.1);
            view.set_visible(false);
            view.load_link(&url, None);
        }
        let made = run.view.is_some();
        self.assistant.browse = Some(run);
        if !made {
            self.browse_skipped(cx);
        }
    }

    fn level_in(&self, profile: Id) -> impl Fn(&Url) -> ShieldLevel + use<> {
        let core = self.core.clone();
        move |u: &Url| core.level(false, profile, Some(u)).unwrap_or(ShieldLevel::Lockdown)
    }

    pub(crate) fn on_browse_event(&mut self, generation: u64, event: Event, cx: &mut Context<Self>) {
        let Some(profile) = self.assistant.browse.as_ref().filter(|r| r.generation == generation).map(|r| r.profile) else { return };
        let level_of = self.level_in(profile);
        let Some(run) = self.assistant.browse.as_mut() else { return };
        if matches!(event, Event::Committed { .. }) {
            run.committed = true;
        }
        match step(event, run.committed) {
            Step::Read(url, title) if !run.reading => match run.browse.script(&url, &level_of) {
                Some(script) => {
                    run.reading = true;
                    let events = self.events.clone();
                    if let Some(view) = &run.view {
                        view.agent(&script, move |answer| drop(events.unbounded_send(Msg::BrowseRead(generation, url.clone(), title.clone(), answer))));
                    }
                }
                None => self.browse_skipped(cx),
            },
            Step::Rebuild(url) if Browse::may_load(&url, &level_of) => self.browse_load(url, false, cx),
            Step::Rebuild(_) | Step::Skip => self.browse_skipped(cx),
            Step::Read(..) | Step::Keep => {}
        }
    }

    pub(crate) fn browse_read(&mut self, generation: u64, shown: &Url, title: &str, answer: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.assistant.browse.as_ref().filter(|r| r.generation == generation && r.reading).map(|r| r.profile) else { return };
        let level_of = self.level_in(profile);
        let Some(run) = self.assistant.browse.as_mut() else { return };
        let next = run.browse.answered(shown, title, answer, level_of);
        self.browse_next(next, cx);
    }

    fn browse_timed_out(&mut self, page: u64, cx: &mut Context<Self>) {
        if self.assistant.browse.as_ref().is_some_and(|r| r.page == page) {
            self.browse_skipped(cx);
        }
    }

    fn browse_skipped(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.assistant.browse.as_mut() else { return };
        let next = run.browse.skipped();
        self.browse_next(next, cx);
    }

    fn browse_next(&mut self, next: Option<Url>, cx: &mut Context<Self>) {
        match next {
            Some(url) => {
                let status = self.assistant.browse.as_ref().map(|r| r.browse.status());
                self.browse_status(Ok(status), cx);
                self.browse_load(url, true, cx);
            }
            None => self.browse_done(cx),
        }
    }

    /// Drops the view and its store, then sends the question with the pages read.
    fn browse_done(&mut self, cx: &mut Context<Self>) {
        let Some(Run { browse, view, data, .. }) = self.assistant.browse.take() else { return };
        drop(view);
        drop(data);
        let question = browse.question().to_owned();
        let pages = browse.finish(&self.core.disk);
        let origin = self.page_origin();
        let answer = provider(&self.core.disk, true);
        self.assistant.connect = None;
        let Some(session) = self.assistant.session.as_mut() else { return };
        let (Some((origin, on)), Ok(pages)) = (origin, pages) else {
            session.browsing(None);
            let effects = session.notify(browse::NOT_ALLOWED);
            return self.run_effects(effects, None, cx);
        };
        let (shell, profile) = (&self.core, session.profile());
        ai_features::before_send(&shell.disk, session);
        let level_of = |url: &Url| shell.level(false, profile, Some(url)).unwrap_or(ShieldLevel::Lockdown);
        let effects = session.browse_send(pages, &question, browser_core::now(), origin, on, level_of);
        self.run_effects(effects, Some((answer, false)), cx);
        self.save_chat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn the_hidden_view_reads_once_loaded_and_skips_a_page_it_cannot_show() {
        let finished = Event::Finished { url: url("https://a.test/"), title: "A".into(), can_go_back: false, can_go_forward: false };
        assert_eq!(step(finished, true), Step::Read(url("https://a.test/"), "A".into()));
        assert_eq!(step(Event::RebuildForLink(url("https://b.test/")), false), Step::Rebuild(url("https://b.test/")));
        assert_eq!(step(Event::Failed { url: None, code: -999, message: String::new() }, false), Step::Keep, "a load the next one replaced");
        assert_eq!(step(Event::Failed { url: None, code: -1003, message: String::new() }, false), Step::Skip);
        assert_eq!(step(Event::AgentHeld(url("http://192.168.1.1/")), false), Step::Skip, "a hop Browse::may_load refused");
        let blocked = || Event::Blocked { url: url("https://ads.test/"), message: String::new(), category: None };
        assert_eq!(step(blocked(), false), Step::Skip);
        assert_eq!(step(blocked(), true), Step::Keep, "the page shown stays");
        assert_eq!(step(Event::PopupBlocked(None), false), Step::Keep);
        assert_eq!(step(Event::OpenTab { url: url("https://c.test/"), from: None, background: false, split: false }, true), Step::Keep, "never opened");
    }
}
