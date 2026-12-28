// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Translating a page on this Mac with the languages the system has: offered once per site when a
//! page names a language the user does not read, or asked for. Nothing leaves the device.

use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{Receiver, channel};

use browser_core::tabs::TabKey;
use engine::translation::{self, Step, TranslateError};
use rune::Waker;
use store::Id;

use crate::native;
use crate::state::State;
use crate::state::safety::Offer;
use crate::tools::{Answer, Asked, web_link};
use crate::web::{Msg, on_view};

#[derive(Default)]
pub struct Translating {
    /// The sites offered since launch, by profile.
    offered: HashSet<(bool, Id, String)>,
    job: Option<Job>,
}

type Translated = Result<Vec<String>, TranslateError>;

struct Job {
    key: TabKey,
    page: String,
    source: String,
    target: String,
    batches: VecDeque<(usize, Vec<String>)>,
    /// Where the batch at work goes, and its answer.
    waits: Option<(usize, Receiver<Translated>)>,
    written: bool,
}

impl State {
    fn step(&self, key: TabKey, step: &Step, wrap: impl Fn(String) -> Answer + 'static) {
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |answer: String| send(wrap(answer));
        if let Some(page) = self.pages.get(&key) {
            on_view!(page, v => v.translation_step(step, done));
        }
    }

    /// Asks a page that finished loading what language it is in, once per site.
    pub fn offer_translation(&mut self, key: TabKey, url: &str) {
        let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned));
        let (Some(host), Some((private, profile))) = (host.filter(|_| web_link(url)), self.profile_of(key)) else { return };
        if native::translates() && !self.locked_down(key, url) && !self.tools.translation.offered.contains(&(private, profile, host)) {
            self.ask_language(key, false);
        }
    }

    /// Forgets which sites of private spaces were offered.
    pub fn forget_private_offers(&mut self) {
        self.tools.translation.offered.retain(|(private, ..)| !*private);
    }

    fn count_offer(&mut self, key: TabKey, url: &str) {
        let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned));
        if let (Some(host), Some((private, profile))) = (host, self.profile_of(key)) {
            self.tools.translation.offered.insert((private, profile, host));
        }
    }

    /// Translates the shown page because the user asked.
    pub fn translate_page(&mut self) {
        let Some((key, asked)) = self.asked().filter(|(_, a)| web_link(&a.url)) else { return self.show_toast("Open a web page first") };
        if !native::translates() {
            return self.show_toast(if cfg!(target_os = "macos") {
                "Translating on this Mac needs macOS 26"
            } else {
                "Tarn cannot translate pages on this system yet"
            });
        }
        if self.locked_down(key, &asked.url) {
            return self.show_toast("Lockdown pages cannot be translated");
        }
        self.ask_language(key, true);
    }

    fn ask_language(&self, key: TabKey, by_user: bool) {
        let Some(asked) = self.asked_of(key) else { return };
        self.step(key, &Step::Language, move |lang| Answer::Language(asked.clone(), lang, by_user));
    }

    pub fn heard_language(&mut self, key: TabKey, asked: Asked, lang: &str, mine: &[String], by_user: bool) {
        if self.model.tab(key).is_none_or(|t| t.url != asked.url) {
            return;
        }
        match translation::offer(lang, mine) {
            Some(source) if by_user => self.start_translation(key, source, asked.url),
            Some(source) if self.live.get(&key).is_some_and(|l| l.safety.notice.is_none()) => {
                self.count_offer(key, &asked.url);
                let text = format!("This page is in {}. Translate it on {}?", native::language_name(&source), native::DEVICE);
                self.notify_passively(key, text, Some(Offer::Translate(source, asked.url)));
            }
            Some(_) => {}
            None if by_user => self.show_toast("This page names no language you do not already read"),
            None => {}
        }
    }

    pub fn start_translation(&mut self, key: TabKey, source: String, page: String) {
        let Some(target) = native::preferred_languages().into_iter().next() else { return };
        self.notify_passively(key, format!("Translating from {}…", native::language_name(&source)), None);
        self.tools.translation.job = Some(Job { key, page, source, target, batches: VecDeque::new(), waits: None, written: false });
        self.step(key, &Step::Read, Answer::Texts);
    }

    pub fn heard_texts(&mut self, key: TabKey, json: &str) {
        let texts = translation::read_texts(json);
        let Some(job) = self.tools.translation.job.as_mut().filter(|j| j.key == key) else { return };
        if texts.is_empty() {
            self.tools.translation.job = None;
            return self.notify_passively(key, "This page could not be translated.", None);
        }
        job.batches = translation::batches(texts).into();
        self.next_batch();
    }

    fn next_batch(&mut self) {
        let waker: Option<Waker> = self.engine.waker.clone();
        let Some(job) = &mut self.tools.translation.job else { return };
        let Some((start, texts)) = job.batches.pop_front() else {
            let (key, text) = (job.key, format!("Translated from {}", native::language_name(&job.source)));
            self.tools.translation.job = None;
            return self.notify_passively(key, text, Some(Offer::ShowOriginal));
        };
        let (tell, answer) = channel();
        job.waits = Some((start, answer));
        native::translate(&texts, &job.source, &job.target, move |result| {
            tell.send(result).ok();
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    /// Writes a finished batch back as text while the tab still shows the page it was read from.
    pub fn poll_translation(&mut self) {
        let Some(job) = &mut self.tools.translation.job else { return };
        let Some((start, result)) = job.waits.as_ref().and_then(|(start, answer)| Some((*start, answer.try_recv().ok()?))) else { return };
        let (key, partly) = (job.key, std::mem::replace(&mut job.written, true));
        job.waits = None;
        if self.model.tab(key).is_none_or(|t| Some(&t.url) != self.tools.translation.job.as_ref().map(|j| &j.page)) {
            self.tools.translation.job = None;
            return;
        }
        match result {
            Ok(texts) => {
                self.step(key, &Step::Write { start, texts }, |_| Answer::Done);
                self.next_batch();
            }
            Err(e) => {
                let source = self.tools.translation.job.take().map(|j| native::language_name(&j.source)).unwrap_or_default();
                let (text, offer) = match e {
                    TranslateError::NotInstalled => (
                        format!(
                            "Translating from {source} needs its language pack. Add it in System Settings › General › Language & Region › Translation Languages."
                        ),
                        None,
                    ),
                    TranslateError::Failed if partly => ("Part of this page could not be translated.".to_owned(), Some(Offer::ShowOriginal)),
                    TranslateError::Failed => ("This page could not be translated.".to_owned(), None),
                };
                self.notify_passively(key, text, offer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::state::tests::fresh;

    #[test]
    fn a_site_counts_as_offered_once_the_offer_was_seen() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.notify(key, "Something else", None);
        s.heard_language(key, s.asked_of(key).unwrap(), "ja", &["en".into()], false);
        assert!(s.tools.translation.offered.is_empty());
        s.live_mut(key).safety.notice = None;
        s.heard_language(key, s.asked_of(key).unwrap(), "ja", &["en".into()], false);
        assert_eq!(s.tools.translation.offered.len(), 1);

        s.private_space();
        s.new_tab("https://b.test/");
        s.count_offer(s.model.active.unwrap(), "https://b.test/");
        assert_eq!(s.tools.translation.offered.len(), 2);
        s.forget_private_offers();
        assert!(s.tools.translation.offered.iter().all(|(private, ..)| !private));
        assert_eq!(s.tools.translation.offered.len(), 1);
    }
}
