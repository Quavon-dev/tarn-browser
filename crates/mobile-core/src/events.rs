// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::https_page::{Failure, HttpsPage};
use browser_core::prompts::Prompt;
use browser_core::suggest;
use browser_core::tabs::TabKey;
use engine::nav_policy::OpenedAnyway;
use serde_json::{Value, json};
use url::Url;

use crate::data::Platform;
use crate::shell::{Effect, PromptRequest, Shell, SignIn};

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

fn sign_in_refused(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    let place = url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    Some(format!("Tarn did not ask for your sign-in at {place}, because another page is still shown in this tab."))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub accept: bool,
    pub text: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub remember: bool,
}

fn same_origin(a: &str, b: &str) -> bool {
    a == b || Url::parse(a).ok().zip(Url::parse(b).ok()).is_some_and(|(a, b)| a.origin() == b.origin())
}

fn same_address(a: &str, b: &str) -> bool {
    a == b || Url::parse(a).ok().zip(Url::parse(b).ok()).is_some_and(|(a, b)| a == b)
}

impl<D: Platform> Shell<D> {
    pub fn event(&mut self, key: TabKey, name: &str, data: &Value, now: i64) -> Vec<Effect> {
        let was_loading = self.pages.get(&key).is_some_and(|p| p.loading);
        let effects = self.page_event_of(key, name, data, now);
        // iOS names the load a word is about, or none of the shell's; it may be one that was replaced since.
        let (load, awaited) = (data.get("load"), self.loads.get(&key).map(|load| load.seq));
        let own = load.is_some_and(|load| load.is_u64() && load.as_u64() == awaited);
        if let Some(page) = self.pages.get(&key)
            && match name {
                "stopped" => data["loading"] != true && (own || !page.emptied && !data["load"].is_u64()),
                browser_core::extensions::STORE_EVENT => data["loading"] != true,
                "blocked" | "external" => page.awaiting_commit && data["popup"] != true && data["loading"] != true,
                "download" => data["state"] == "started" && if load.is_some() { own } else { page.awaiting_commit },
                _ => false,
            }
        {
            self.load_ended(key, false);
        }
        if self.pages.get(&key).is_some_and(|p| p.loading) != was_loading {
            self.extension_loading_changed(key);
        }
        effects
    }

    fn page_event_of(&mut self, key: TabKey, name: &str, data: &Value, now: i64) -> Vec<Effect> {
        if name == "download" {
            let effects = self.extension_download(data, std::time::Instant::now());
            let profile =
                self.model.profile_of(&self.core, key).map(|id| (key.private, id)).or(self.model.profile().filter(|(private, _)| *private == key.private));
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
            "started" => {
                if let Some(page) = self.pages.get_mut(&key) {
                    page.loading = true;
                    page.error = None;
                    page.failed = None;
                }
            }
            "emptied" => {
                if let Some(page) = self.pages.get_mut(&key) {
                    page.emptied = page.committed.is_some();
                    self.prompts.retain(|p| p.tab != key);
                    // One of the load that ended stays while the page before comes back.
                    if !page.comes_back() {
                        self.external.take_if(|(asker, _)| *asker == key);
                    }
                }
            }
            "title" => {
                let title = text(data, "title").unwrap_or_default();
                if self.pages.get(&key).is_some_and(|page| page.load_failed || page.https.is_some() || page.engine_error_page) {
                    return Vec::new();
                }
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
                self.note_came(key, &text(data, "url").unwrap_or_default());
                if let Some(page) = self.pages.get_mut(&key) {
                    page.not_loaded(&text(data, "url").unwrap_or_default(), data["errorPage"] == true);
                    suggest::typed_visit(&mut page.typed, &text(data, "url").unwrap_or_default());
                    let message = text(data, "message");
                    let message_text = message.as_deref().unwrap_or_default();
                    let failure = Failure::from_event(data["domain"].as_str(), data["code"].as_i64(), message_text);
                    let https = url.zip(level).and_then(|(u, l)| page.upgrade.failed(&u, l, failure, message_text));
                    page.upgrade.clear();
                    match https {
                        Some(https) => {
                            page.url = https.url.to_string();
                            page.https = Some(https);
                        }
                        None => {
                            if let Some(url) = text(data, "url").filter(|url| Url::parse(url).is_ok()) {
                                page.url = url;
                            }
                            page.error = message;
                            page.load_failed = true;
                        }
                    }
                }
            }
            "certificate_error" => self.certificate_error(key, data),
            "blocked" if text(data, "reason").as_deref() == Some("listed") => {
                let (url, popup) = (text(data, "url").unwrap_or_default(), data.get("popup") == Some(&Value::Bool(true)));
                let category = text(data, "category").unwrap_or_default();
                if !popup && data["loading"] == true {
                    self.listed_beside(key, &url, &category);
                } else {
                    if !popup {
                        self.note_came(key, &url);
                        if let Some(page) = self.pages.get_mut(&key) {
                            suggest::typed_visit(&mut page.typed, &url);
                        }
                    }
                    self.listed(key, &url, &category, popup);
                }
                self.note_refusal(key, data);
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
                    page.url = https.url.to_string();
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
                self.note_refusal(key, data);
            }
            "signInRefused" => {
                let url = text(data, "url").unwrap_or_default();
                if let Some(message) = Url::parse(&url).ok().and_then(|url| sign_in_refused(&url)) {
                    self.note_came(key, &url);
                    let from = self.link_from(key, &url);
                    if let Some(page) = self.pages.get_mut(&key) {
                        page.sign_in = Some(SignIn { url, from, message: message.clone() });
                        if self.model.active == Some(key) {
                            self.notice = Some(message);
                        }
                    }
                }
            }
            "external" if self.model.active == Some(key) && self.external.is_none() => {
                self.external = text(data, "url").map(|u| (key, u));
                self.external_origin = Some(text(data, "origin").unwrap_or_default());
            }
            "popup" => {
                if let Some(url) = text(data, "url") {
                    let flag = |name: &str| data.get(name).and_then(Value::as_bool).unwrap_or(false);
                    // Android names the page the click was in, which may have gone since.
                    let from = text(data, "from").or_else(|| self.pages.get(&key)?.committed.clone());
                    if flag("peek") {
                        self.open_link_peek(key, from, &url);
                    } else {
                        self.new_popup_tab(key, from, &url, flag("link"), flag("split"), flag("page"));
                    }
                }
            }
            "screenshot" => self.saved_event(key, data, "Screenshot saved to Downloads"),
            "siteCleared" => self.site_cleared(key, &text(data, "host").unwrap_or_default(), data["cleared"].as_bool() == Some(true)),
            "pdf" => self.saved_event(key, data, "PDF saved to Downloads"),
            "assistantSelection" => self.selection_for_assistant(key, data),
            "searchSelection" => self.search_selection(key, data),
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
            "pullReload" => return self.reload(key, "reload"),
            _ => {}
        }
        Vec::new()
    }

    fn page_event(&mut self, key: TabKey, committed: bool, data: &Value, now: i64) -> Vec<Effect> {
        let url = text(data, "url").unwrap_or_default();
        let Some(page) = self.pages.get_mut(&key) else { return Vec::new() };
        // Until the next page names itself, the title is still the engine's error page's.
        let title = text(data, "title").filter(|_| !page.load_failed && !page.engine_error_page && page.https.is_none()).unwrap_or_default();
        if !committed && data["uncommitted"] == true {
            // Android finishes a load that ended without a page too, also one a later load replaced.
            if data["loading"] != true {
                page.load_ended();
            }
            return Vec::new();
        }
        // Android loads the page before again where a load ended without one.
        let again = page.committed.as_ref() == Some(&url);
        let elsewhere = page.committed.as_ref().is_some_and(|shown| !same_origin(shown, &url));
        if !committed && (page.awaiting_commit || elsewhere) {
            // The page on screen may finish late, and at another address of its own server.
            if page.url == url || page.committed.is_none() || elsewhere {
                page.load_ended();
            }
            return Vec::new();
        }
        if !committed && (page.stopped() || page.load_failed || page.engine_error_page) {
            page.loading = false;
            return Vec::new();
        }
        if committed && !again && !page.comes_back() && url != "about:blank" && self.open_offer.as_ref().is_some_and(|(k, ..)| *k == key) {
            if self.can_open_anyway() {
                self.notice = None;
            }
            self.open_offer = None;
        }
        if committed {
            self.forget_refusal(key);
            if self.pages.get(&key).and_then(|p| p.sign_in.as_ref()).is_some_and(|s| s.url != url) {
                self.forget_sign_in(key);
            }
        }
        // Android commits its own error page at the URL that failed, whoever started the load.
        let error_page = committed && self.pages.get_mut(&key).and_then(|p| p.failed.take_if(|failed| same_address(failed, &url))).is_some();
        // A fragment or `history.pushState` change keeps the document: nothing loads, and
        // `webNavigation` reports it as such.
        let same_document = committed && !error_page && data.get("sameDocument") == Some(&Value::Bool(true));
        if committed && !same_document {
            self.extension_navigated(key);
        }
        let Some(page) = self.pages.get_mut(&key) else { return Vec::new() };
        if committed {
            page.article = false;
            page.emptied = false;
            self.shielded.remove(&key);
            if self.reader.as_ref().is_some_and(|r| r.key == key) {
                self.reader = None;
            }
            if self.source.as_ref().is_some_and(|(k, _)| *k == key) {
                self.source = None;
            }
            if !same_document {
                self.json_pages.remove(&key);
                self.forget_page_media(key);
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
            if !error_page {
                self.record_visit(key, &url, &title, now);
            }
            if self.model.note_page(&self.core, key, &url) {
                self.model.reload_space(&self.core);
            }
        }
        if let Some(page) = self.pages.get_mut(&key) {
            page.title = title.clone();
            // Another load goes on: its state and what it was asked for stay, and its address if the shell asked for it.
            if committed && data["loading"] == true {
                if !page.awaiting_commit {
                    page.url = url.clone();
                }
                page.committed = Some(url.clone());
                page.back = data["canGoBack"] == true;
                page.forward = data["canGoForward"] == true;
                page.engine_error_page = error_page;
                page.failed = None;
                page.load_failed = false;
                self.retitle(key, &url, &title);
                return Vec::new();
            }
            page.url = url.clone();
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
                page.came = None;
                page.anyway = None;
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
            page.failed = None;
            page.load_failed = false;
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
            && let Some(accept) =
                browser_core::prompts::remembered(&request.kind, |kind| self.core.store(key.private).permission(profile, &request.origin, kind).ok().flatten())
        {
            return vec![Effect::Command(key, "answer", json!({ "id": id, "accept": accept }))];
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
        let waits = self.pages.get(&key).filter(|page| page.emptied && page.awaiting_commit).map(|page| page.loading);
        // A card already says why the address did not open.
        if waits == Some(false) {
            return Vec::new();
        }
        if !self.crashed.insert(key) {
            if let Some(page) = self.pages.get_mut(&key) {
                if waits.is_some() {
                    page.not_loaded(&page.url.clone(), false);
                    page.load_failed = true;
                }
                page.loading = false;
                page.error = Some("This page stopped working. Reload it to try again.".into());
            }
            return Vec::new();
        }
        // The address that waits, not the page before it.
        if waits.is_some()
            && let Some(load) = self.loads.get_mut(&key)
        {
            self.seq += 1;
            load.seq = self.seq;
            return Vec::new();
        }
        vec![Effect::Command(key, "reload", Value::Null)]
    }

    pub(crate) fn sign_in_shown(&self) -> bool {
        self.active_page().and_then(|p| p.sign_in.as_ref()).is_some_and(|s| self.notice.as_ref() == Some(&s.message))
    }

    pub(crate) fn forget_sign_in(&mut self, key: TabKey) {
        let forgotten = self.pages.get_mut(&key).and_then(|p| p.sign_in.take());
        self.notice.take_if(|n| forgotten.is_some_and(|s| s.message == *n));
    }

    pub fn can_open_sign_in(&self) -> bool {
        self.sign_in_shown() && !self.in_burner()
    }

    pub fn open_sign_in(&mut self) {
        if !self.can_open_sign_in() {
            return;
        }
        self.notice = None;
        let page = self.model.active.and_then(|key| self.pages.get_mut(&key));
        let Some(SignIn { url, from, .. }) = page.and_then(|p| p.sign_in.take()) else { return };
        let Some(from) = from else {
            self.new_tab(Some(&url));
            return;
        };
        if let Some(key) = self.new_tab(None) {
            self.load_in(key, &url, Some(from));
        }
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
        match Url::parse(&url).ok().filter(shield::rules::local_target) {
            Some(allowed) => {
                self.note_came(key, &url);
                self.load_anyway(key, &url, OpenedAnyway::new(allowed));
            }
            None => self.load_again(key, &url),
        }
        true
    }

    pub fn confirm_external(&mut self, open: bool) -> Vec<Effect> {
        match self.external.take() {
            Some((_, url)) if open => vec![Effect::Open(url)],
            _ => Vec::new(),
        }
    }
}
