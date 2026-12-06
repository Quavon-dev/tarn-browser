// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Page translation on the device: offered in the notice when a page declares a language other
//! than the user's, never under Lockdown; nothing about the page leaves the device.

use std::collections::{HashSet, VecDeque};

use browser_core::tabs::TabKey;
use engine::translation::{self, Step, TranslateError};
use serde_json::Value;
use shield::ShieldLevel;
use store::Id;
use url::Url;

use crate::data::Platform;
use crate::scripts::Script;
use crate::shell::{Effect, Shell};

/// What the notice's button does while its text shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    Translate(String),
    ShowOriginal,
}

#[derive(Default)]
pub struct Translation {
    /// Whether this device can translate on the device.
    pub available: bool,
    pub(crate) offered: HashSet<(bool, Id, String)>,
    /// The offer, its tab, page and the notice text it belongs to.
    offer: Option<(TabKey, String, String, Offer)>,
    job: Option<Job>,
}

struct Job {
    key: TabKey,
    page: String,
    source: String,
    target: String,
    batches: VecDeque<(usize, Vec<String>)>,
}

impl Translation {
    pub fn new(available: bool) -> Translation {
        Translation { available, ..Translation::default() }
    }

    /// Drops the offer or job of a tab that closed or was burned.
    pub fn forget(&mut self, key: TabKey) {
        self.offer.take_if(|(k, ..)| *k == key);
        self.job.take_if(|job| job.key == key);
    }
}

impl<D: Platform> Shell<D> {
    /// After a page finished: asks for its declared language once per host, profile and session.
    pub(crate) fn offer_translation(&mut self, key: TabKey) -> Vec<Effect> {
        let Some(page) = self.pages.get(&key).and_then(|p| p.committed.clone()) else { return Vec::new() };
        let Some(offered) = self.offer_key(key, &page) else { return Vec::new() };
        if !self.translation.available || self.translation.offered.contains(&offered) || self.lockdown(key, &page) {
            return Vec::new();
        }
        self.ask(key, Script::TranslateLanguage, "translationStep", Step::Language.args())
    }

    fn offer_key(&self, key: TabKey, page: &str) -> Option<(bool, Id, String)> {
        let host = Url::parse(page).ok()?.host_str()?.to_owned();
        Some((key.private, self.model.profile_of(&self.core, key)?, host))
    }

    fn lockdown(&self, key: TabKey, page: &str) -> bool {
        let profile = self.model.profile_of(&self.core, key);
        let url = Url::parse(page).ok();
        profile.and_then(|id| self.core.level(key.private, id, url.as_ref())).is_none_or(|l| l == ShieldLevel::Lockdown)
    }

    pub(crate) fn translation_answered(&mut self, key: TabKey, data: &Value) -> Vec<Effect> {
        let text = data.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
        if let Some(page) = self.answer_for(key, data, Script::TranslateLanguage) {
            self.language_answered(key, page, &text);
            return Vec::new();
        }
        let Some(page) = self.answer_for(key, data, Script::TranslateRead) else { return Vec::new() };
        let Some(job) = self.translation.job.as_mut().filter(|j| j.key == key && j.page == page) else { return Vec::new() };
        let texts: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
        if texts.is_empty() {
            self.translation.job = None;
            self.translation_notice(key, page, "This page could not be translated.".into(), None);
            return Vec::new();
        }
        job.batches = translation::batches(texts).into();
        self.next_batch()
    }

    fn language_answered(&mut self, key: TabKey, page: String, language: &str) {
        let Some(source) = translation::offer(language, &crate::platform::preferred_languages()) else { return };
        let Some(offered) = self.offer_key(key, &page) else { return };
        if self.notice.is_some() || !self.translation.offered.insert(offered) {
            return;
        }
        let message = format!("This page is in {}. Translate it on this device?", crate::platform::language_name(&source));
        self.translation_notice(key, page, message, Some(Offer::Translate(source)));
    }

    fn translation_notice(&mut self, key: TabKey, page: String, message: String, offer: Option<Offer>) {
        if self.model.active != Some(key) {
            return;
        }
        self.translation.offer = offer.map(|o| (key, page, message.clone(), o));
        self.notice = Some(message);
    }

    /// The notice's button while the offer's notice shows on its tab: "Translate" or "Show Original".
    pub fn translation_action(&self) -> Option<&'static str> {
        let (key, _, text, offer) = self.translation.offer.as_ref()?;
        (self.model.active == Some(*key) && self.notice.as_ref() == Some(text)).then_some(match offer {
            Offer::Translate(_) => "Translate",
            Offer::ShowOriginal => "Show Original",
        })
    }

    pub fn take_translation_action(&mut self) -> Vec<Effect> {
        if self.translation_action().is_none() {
            return Vec::new();
        }
        let Some((key, page, _, offer)) = self.translation.offer.take() else { return Vec::new() };
        self.notice = None;
        let Offer::Translate(source) = offer else { return vec![Effect::Command(key, "reload", Value::Null)] };
        let Some(target) = crate::platform::preferred_languages().into_iter().next() else { return Vec::new() };
        if self.pages.get(&key).and_then(|p| p.committed.as_deref()) != Some(page.as_str()) || self.lockdown(key, &page) {
            return Vec::new();
        }
        self.notice = Some(format!("Translating from {}…", crate::platform::language_name(&source)));
        self.translation.job = Some(Job { key, page, source, target, batches: VecDeque::new() });
        self.ask(key, Script::TranslateRead, "translationStep", Step::Read.args())
    }

    fn next_batch(&mut self) -> Vec<Effect> {
        let Some(job) = self.translation.job.as_mut() else { return Vec::new() };
        let Some((start, texts)) = job.batches.front().cloned() else { return Vec::new() };
        vec![Effect::Translate { key: job.key, page: job.page.clone(), start, texts, source: job.source.clone(), target: job.target.clone() }]
    }

    /// One batch came back from the device's translator; it is written into the page only while
    /// the tab still shows the page it was read from.
    pub fn translated(&mut self, key: TabKey, page: &str, start: usize, result: Result<Vec<String>, TranslateError>) -> Vec<Effect> {
        let shows = self.pages.get(&key).and_then(|p| p.committed.as_deref()) == Some(page);
        let Some(job) = self.translation.job.as_mut().filter(|j| j.key == key && j.page == page && j.batches.front().is_some_and(|b| b.0 == start)) else {
            return Vec::new();
        };
        if !shows {
            self.translation.job = None;
            return Vec::new();
        }
        let language = crate::platform::language_name(&job.source);
        let (message, offer) = match result {
            Ok(texts) => {
                job.batches.pop_front();
                let mut effects = vec![Effect::Command(key, "translationStep", Step::Write { start, texts }.args())];
                if !job.batches.is_empty() {
                    effects.extend(self.next_batch());
                    return effects;
                }
                self.translation.job = None;
                self.translation_notice(key, page.to_owned(), format!("Translated from {language}"), Some(Offer::ShowOriginal));
                return effects;
            }
            Err(TranslateError::NotInstalled) => (format!("Translating from {language} needs its language pack on this device."), None),
            Err(TranslateError::Failed) if start > 0 => ("Part of this page could not be translated.".to_owned(), Some(Offer::ShowOriginal)),
            Err(TranslateError::Failed) => ("This page could not be translated.".to_owned(), None),
        };
        self.translation.job = None;
        self.translation_notice(key, page.to_owned(), message, offer);
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_tab_takes_its_offer_and_job_along() {
        let (gone, kept) = (TabKey { private: true, id: 1 }, TabKey { private: false, id: 1 });
        let mut t = Translation::new(true);
        t.offer = Some((gone, "https://de.test/".into(), "notice".into(), Offer::ShowOriginal));
        t.job = Some(Job { key: kept, page: "https://fr.test/".into(), source: "fr".into(), target: "en".into(), batches: VecDeque::new() });
        t.forget(gone);
        assert!(t.offer.is_none());
        assert!(t.job.is_some(), "another tab's job stays");
        t.forget(kept);
        assert!(t.job.is_none());
    }
}
