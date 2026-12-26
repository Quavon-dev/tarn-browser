// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::https_page::{Failure, HttpsPage};
use browser_core::prompts::Prompt;
use browser_core::suggest;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};
use url::Url;

use crate::data::Platform;
use crate::shell::{Effect, PromptRequest, Shell};

pub const MAX_QUEUED_PROMPTS: usize = 8;

fn text(data: &Value, field: &str) -> Option<String> {
    data.get(field).and_then(Value::as_str).map(str::to_owned)
}

pub(crate) fn blocked_message(reason: &str) -> &'static str {
    match reason {
        "https_only" => "Shield stopped a page that is not secure (HTTPS-only).",
        "local_network" => engine::nav_policy::LOCAL_NETWORK_BLOCKED,
        "shield" => "Shield blocked this address.",
        "nav_policy" => "Tarn does not open this kind of address.",
        "resend" => engine::nav_policy::RESEND_STOPPED,
        _ => "Shield needs to open this site in a new view; open it from the address bar.",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub accept: bool,
    pub text: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub remember: bool,
}

impl<D: Platform> Shell<D> {
    pub fn event(&mut self, key: TabKey, name: &str, data: &Value, now: i64) -> Vec<Effect> {
        let was_loading = self.pages.get(&key).is_some_and(|p| p.loading);
        let effects = self.page_event_of(key, name, data, now);
        if self.pages.get(&key).is_some_and(|p| p.loading) != was_loading {
            self.extension_loading_changed(key);
        }
        effects
    }

    fn page_event_of(&mut self, key: TabKey, name: &str, data: &Value, now: i64) -> Vec<Effect> {
        if name == "download" {
            let effects = self.extension_download(data, std::time::Instant::now());
            let profile = self.model.profile_of(&self.core, key).map(|id| (key.private, id)).or(self.model.profile());
            self.download(key, profile, data, now);
            return effects;
        }
        if matches!(name, "closed" | "onlyDownloaded") && (self.close_site_popup(key) || name == "onlyDownloaded") {
            return Vec::new();
        }
        // Answers an extension waits for, also from a tab of a space no longer on screen.
        match name {
            crate::extensions::RUN_DONE => return self.extension_script_done(key, data, std::time::Instant::now()),
            crate::extensions::COOKIES => return self.extension_cookies(key, data, std::time::Instant::now()),
            _ => {}
        }
        if self.model.tab(key).is_none() {
            return Vec::new();
        }
        match name {
            "committed" | "finished" => return self.page_event(key, name == "committed", data, now),
            "started" | "stopped" | browser_core::extensions::STORE_EVENT => {
                if let Some(page) = self.pages.get_mut(&key) {
                    page.loading = name == "started";
                }
            }
            "title" => {
                let title = text(data, "title").unwrap_or_default();
                if let Some(page) = self.pages.get(&key) {
                    self.model.note_title(key, &page.title, &title, page.loading);
                }
                let committed = self.pages.get_mut(&key).and_then(|page| {
                    page.title = title.clone();
                    page.committed.clone().filter(|_| !page.awaiting_commit)
                });
                if let Some(url) = committed {
                    self.retitle(key, &url, &title);
                }
            }
            "failed" => {
                let url = text(data, "url").and_then(|u| Url::parse(&u).ok());
                let level = url.as_ref().map(|u| self.model.level_for(&self.core, key, u.as_str()));
                if let Some(page) = self.pages.get_mut(&key) {
                    page.loading = false;
                    suggest::typed_visit(&mut page.typed, &text(data, "url").unwrap_or_default());
                    let message = text(data, "message");
                    let message_text = message.as_deref().unwrap_or_default();
                    let failure = Failure::from_event(data["domain"].as_str(), data["code"].as_i64(), message_text);
                    let https = url.zip(level).and_then(|(u, l)| page.upgrade.failed(&u, l, failure, message_text));
                    page.upgrade.clear();
                    match https {
                        Some(https) => page.https = Some(https),
                        None => page.error = message,
                    }
                }
            }
            "certificate_error" => self.certificate_error(key, data),
            "blocked" if text(data, "reason").as_deref() == Some("listed") => {
                let (url, popup) = (text(data, "url").unwrap_or_default(), data.get("popup") == Some(&Value::Bool(true)));
                if !popup && let Some(page) = self.pages.get_mut(&key) {
                    suggest::typed_visit(&mut page.typed, &url);
                }
                self.listed(key, &url, &text(data, "category").unwrap_or_default(), popup);
            }
            "blocked" => {
                let url = text(data, "url").unwrap_or_default();
                if let Some(page) = self.pages.get_mut(&key) {
                    suggest::typed_visit(&mut page.typed, &url);
                }
                let reason = text(data, "reason").unwrap_or_default();
                let refused = (reason == "https_only" && data["user"].as_bool() == Some(true))
                    .then(|| Url::parse(&url).ok())
                    .flatten()
                    .and_then(|u| HttpsPage::refused(&u, self.model.level_for(&self.core, key, u.as_str())));
                if let (Some(https), Some(page)) = (refused, self.pages.get_mut(&key)) {
                    page.loading = false;
                    page.https = Some(https);
                    return Vec::new();
                }
                let offer = (reason == "local_network" && data.get("popup") != Some(&Value::Bool(true)))
                    .then(|| Url::parse(&url).ok())
                    .flatten()
                    .and_then(|u| engine::nav_policy::open_anyway_notice(&u).map(|m| (u, m)));
                self.notice = Some(match offer {
                    Some((u, message)) => {
                        self.open_offer = Some((key, u.to_string(), message.clone()));
                        message
                    }
                    None if reason == "popup_limit" => engine::nav_policy::popup_blocked_notice(Url::parse(&url).ok().as_ref()),
                    None => blocked_message(&reason).into(),
                });
            }
            "external" if self.model.active == Some(key) && self.external.is_none() => {
                self.external = text(data, "url").map(|u| (key, u));
                self.external_origin = Some(text(data, "origin").unwrap_or_default());
            }
            "popup" => {
                if let Some(url) = text(data, "url") {
                    let flag = |name: &str| data.get(name).and_then(Value::as_bool).unwrap_or(false);
                    if flag("peek") {
                        self.open_link_peek(key, &url);
                    } else {
                        self.new_popup_tab(key, &url, flag("link"), flag("split"), flag("page"));
                    }
                }
            }
            "screenshot" => self.saved_event(key, data, "Screenshot saved to Downloads"),
            "pdf" => self.saved_event(key, data, "PDF saved to Downloads"),
            "assistantSelection" => self.selection_for_assistant(key, data),
            "textInserted" => self.text_inserted(key, data),
            "prompt" => return self.prompt(key, data),
            crate::extensions::MESSAGE => return self.extension_message(key, data, std::time::Instant::now()),
            crate::extensions::MENU => return self.extension_menu_clicked(key, data, std::time::Instant::now()),
            "article" | "pageText" | "pageSource" | "iconLinks" | "iconData" | "textFound" | "picked" | "shielded" | "mediaState" | "meetChat" | "pageKeep"
            | "liveItems" | "pictureInPicture" | "translationStep" => {
                return self.script_event(key, name, data);
            }
            "found" if self.model.active == Some(key) => {
                let number = |field: &str| data.get(field).and_then(Value::as_u64).map(|n| n as usize);
                self.found = number("matched").map(|n| (n, number("current")));
            }
            "history" => {
                if let Some(page) = self.pages.get_mut(&key) {
                    page.back = data.get("canGoBack").and_then(Value::as_bool).unwrap_or(page.back);
                    page.forward = data.get("canGoForward").and_then(Value::as_bool).unwrap_or(page.forward);
                }
            }
            "pressed" if self.wide && self.model.active != Some(key) && self.shown_split().is_some_and(|s| s.panes().contains(&key)) => self.activate(key),
            "pong" => self.hang.answered(key),
            "crashed" => return self.crashed(key),
            "closed" => self.close_tab(key),
            "pullReload" => return vec![Effect::Command(key, "reload", Value::Null)],
            _ => {}
        }
        Vec::new()
    }

    fn page_event(&mut self, key: TabKey, committed: bool, data: &Value, now: i64) -> Vec<Effect> {
        let url = text(data, "url").unwrap_or_default();
        let title = text(data, "title").unwrap_or_default();
        let Some(page) = self.pages.get_mut(&key) else { return Vec::new() };
        if !committed && page.awaiting_commit {
            page.loading = false;
            return Vec::new();
        }
        if committed && url != "about:blank" && self.open_offer.as_ref().is_some_and(|(k, ..)| *k == key) {
            if self.can_open_anyway() {
                self.notice = None;
            }
            self.open_offer = None;
        }
        // A fragment or `history.pushState` change keeps the document: nothing loads, and
        // `webNavigation` reports it as such.
        let same_document = committed && data.get("sameDocument") == Some(&Value::Bool(true));
        if committed && !same_document {
            self.extension_navigated(key);
        }
        let Some(page) = self.pages.get_mut(&key) else { return Vec::new() };
        if committed {
            page.article = false;
            self.shielded.remove(&key);
            if self.reader.as_ref().is_some_and(|r| r.key == key) {
                self.reader = None;
            }
            if self.source.as_ref().is_some_and(|(k, _)| *k == key) {
                self.source = None;
            }
            if !same_document {
                self.json_pages.remove(&key);
            }
            if self.picking.is_some_and(|(k, _)| k == key) {
                self.picking = None;
            }
            if self.capturing.is_some_and(|(k, ..)| k == key) {
                self.capturing = None;
            }
        }
        if !committed {
            self.crashed.remove(&key);
        }
        if committed {
            engine::startup::mark("first page commit");
            self.record_visit(key, &url, &title, now);
            if self.model.note_page(&self.core, key, &url) {
                self.model.reload_space(&self.core);
            }
        }
        if let Some(page) = self.pages.get_mut(&key) {
            // Android commits its own error page at the URL that failed, whoever started the load.
            let cert_failed_here = !page.engine_error_page && page.cert.as_ref().is_some_and(|c| Url::parse(&url).ok().as_ref() == Some(&c.error.url));
            let https_failed_here = page.https.as_ref().is_some_and(|h| h.failure.is_some() && h.url.as_str() == url);
            let failed_here = page.awaiting_commit && (page.error.is_some() || page.cert.is_some()) && page.url == url;
            let error_page = committed && (failed_here || cert_failed_here || (!page.engine_error_page && https_failed_here));
            let error_page_finished = !committed && page.engine_error_page && page.committed.as_deref() == Some(url.as_str());
            if error_page_finished {
                page.loading = false;
                return Vec::new();
            }
            page.url = url.clone();
            page.title = title.clone();
            if error_page {
                page.committed = Some(url.clone());
                page.awaiting_commit = false;
                page.loading = false;
                page.engine_error_page = true;
                page.back = data.get("canGoBack").and_then(Value::as_bool).unwrap_or(false);
                page.forward = data.get("canGoForward").and_then(Value::as_bool).unwrap_or(false);
                return Vec::new();
            }
            if committed {
                page.committed = Some(url.clone());
                page.awaiting_commit = false;
            }
            page.back = data.get("canGoBack").and_then(Value::as_bool).unwrap_or(false);
            page.forward = data.get("canGoForward").and_then(Value::as_bool).unwrap_or(false);
            page.loading = if same_document { page.loading } else { committed };
            page.error = None;
            page.cert = None;
            page.https = None;
            page.blocked = None;
            page.upgrade.clear();
            page.engine_error_page = false;
        }
        let saved = if committed { Some(url) } else { self.pages.get(&key).and_then(|p| p.committed.clone()) };
        if let Some(saved) = saved {
            self.retitle(key, &saved, &title);
        }
        if committed { Vec::new() } else { self.after_finished(key) }
    }

    fn prompt(&mut self, key: TabKey, data: &Value) -> Vec<Effect> {
        let Some(prompt) = Prompt::from_event(data) else { return Vec::new() };
        let id = prompt.id;
        let request = PromptRequest { tab: key, prompt };
        if self.prompts.iter().filter(|p| p.tab == key).count() >= MAX_QUEUED_PROMPTS || request.refused(key.private, self.prompt_level(&request)) {
            return vec![Effect::Command(key, "answer", json!({ "id": id, "accept": false }))];
        }
        if self.remembers(&request)
            && let Some(profile) = self.model.profile_of(&self.core, key)
            && let Ok(Some(decision)) = self.core.store(key.private).permission(profile, &request.origin, &request.kind)
            && decision != "ask"
        {
            return vec![Effect::Command(key, "answer", json!({ "id": id, "accept": decision == "allow" }))];
        }
        self.prompts.push(request);
        Vec::new()
    }

    pub fn answer(&mut self, answer: Answer) -> Vec<Effect> {
        let Some(at) = self.prompts.iter().position(|p| Some(p.tab) == self.model.active) else { return Vec::new() };
        let prompt = self.prompts.remove(at);
        let accept = answer.accept && !prompt.refused(prompt.tab.private, self.prompt_level(&prompt));
        if answer.remember
            && self.remembers(&prompt)
            && let Some(profile) = self.model.profile_of(&self.core, prompt.tab)
        {
            self.core.store(prompt.tab.private).set_permission(profile, &prompt.origin, &prompt.kind, if accept { "allow" } else { "deny" }).ok();
        }
        let args = prompt.answer(accept, answer.text, answer.user, answer.password);
        vec![Effect::Command(prompt.tab, "answer", args)]
    }

    pub fn remembers(&self, prompt: &PromptRequest) -> bool {
        prompt.remembered_at(self.prompt_level(prompt))
    }

    /// The stricter of the asking origin's level and its top page's, as macOS judges a prompt;
    /// Lockdown while the profile's levels are unknown.
    fn prompt_level(&self, prompt: &PromptRequest) -> shield::ShieldLevel {
        let page = prompt.top_origin.as_deref().filter(|top| !top.is_empty()).unwrap_or(&prompt.origin);
        let level = |url: &str| {
            let profile = self.model.profile_of(&self.core, prompt.tab)?;
            self.core.level(prompt.tab.private, profile, url::Url::parse(url).ok().as_ref())
        };
        level(page).zip(level(&prompt.origin)).map_or(shield::ShieldLevel::Lockdown, |(a, b)| a.max(b))
    }

    fn crashed(&mut self, key: TabKey) -> Vec<Effect> {
        if !self.crashed.insert(key) {
            if let Some(page) = self.pages.get_mut(&key) {
                page.loading = false;
                page.error = Some("This page stopped working. Reload it to try again.".into());
            }
            return Vec::new();
        }
        vec![Effect::Command(key, "reload", Value::Null)]
    }

    pub fn can_open_anyway(&self) -> bool {
        self.open_offer.as_ref().is_some_and(|(.., message)| self.notice.as_ref() == Some(message))
    }

    pub fn open_anyway(&mut self) -> bool {
        let usable = self.can_open_anyway();
        let Some((key, url, _)) = self.open_offer.take().filter(|_| usable) else { return false };
        self.notice = None;
        if self.model.tab(key).is_none() {
            return false;
        }
        if self.model.active != Some(key) {
            self.activate(key);
        }
        self.load_in(key, &url, None);
        true
    }

    pub fn confirm_external(&mut self, open: bool) -> Vec<Effect> {
        match self.external.take() {
            Some((_, url)) if open => vec![Effect::Open(url)],
            _ => Vec::new(),
        }
    }
}
