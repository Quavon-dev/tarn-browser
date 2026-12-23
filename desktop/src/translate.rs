//! Translating a page on this Mac with the languages the system has: offered once per site when a
//! page names a language the user does not read, or asked for. Nothing leaves the device.

use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{Receiver, channel};

use browser_core::tabs::TabKey;
use engine::translation::{self, Step, TranslateError};
use rune::Waker;
use store::Id;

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
        if translation::supported() && !self.locked_down(key, url) && self.tools.translation.offered.insert((private, profile, host)) {
            self.ask_language(key, false);
        }
    }

    /// Translates the shown page because the user asked.
    pub fn translate_page(&mut self) {
        let Some((key, asked)) = self.asked().filter(|(_, a)| web_link(&a.url)) else { return self.show_toast("Open a web page first") };
        if !translation::supported() {
            return self.show_toast("Translating on this Mac needs macOS 26");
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

    pub fn heard_language(&mut self, key: TabKey, asked: Asked, lang: &str, by_user: bool) {
        if self.model.tab(key).is_none_or(|t| t.url != asked.url) {
            return;
        }
        match translation::offer(lang, &translation::preferred_languages()) {
            Some(source) if by_user => self.start_translation(key, source, asked.url),
            Some(source) if self.live.get(&key).is_some_and(|l| l.safety.notice.is_none()) => {
                let text = format!("This page is in {}. Translate it on this Mac?", translation::language_name(&source));
                self.notify(key, text, Some(Offer::Translate(source, asked.url)));
            }
            Some(_) => {}
            None if by_user => self.show_toast("This page names no language you do not already read"),
            None => {}
        }
    }

    pub fn start_translation(&mut self, key: TabKey, source: String, page: String) {
        let Some(target) = translation::preferred_languages().into_iter().next() else { return };
        self.notify(key, format!("Translating from {}…", translation::language_name(&source)), None);
        self.tools.translation.job = Some(Job { key, page, source, target, batches: VecDeque::new(), waits: None, written: false });
        self.step(key, &Step::Read, Answer::Texts);
    }

    pub fn heard_texts(&mut self, key: TabKey, json: &str) {
        let texts = translation::read_texts(json);
        let Some(job) = self.tools.translation.job.as_mut().filter(|j| j.key == key) else { return };
        if texts.is_empty() {
            self.tools.translation.job = None;
            return self.notify(key, "This page could not be translated.", None);
        }
        job.batches = translation::batches(texts).into();
        self.next_batch();
    }

    fn next_batch(&mut self) {
        let waker: Option<Waker> = self.engine.waker.clone();
        let Some(job) = &mut self.tools.translation.job else { return };
        let Some((start, texts)) = job.batches.pop_front() else {
            let (key, text) = (job.key, format!("Translated from {}", translation::language_name(&job.source)));
            self.tools.translation.job = None;
            return self.notify(key, text, Some(Offer::ShowOriginal));
        };
        let (tell, answer) = channel();
        job.waits = Some((start, answer));
        translation::translate(&texts, &job.source, &job.target, move |result| {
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
                let source = self.tools.translation.job.take().map(|j| translation::language_name(&j.source)).unwrap_or_default();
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
                self.notify(key, text, offer);
            }
        }
    }
}
