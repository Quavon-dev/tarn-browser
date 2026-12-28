// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::now;
use browser_core::tabs::TabKey;
use engine::reader::{Article, Block};
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::{Counter, Id};
use url::Url;

use super::{Browser, DownloadItem};

pub const HISTORY_TEXT: &str = "history_text";
pub const SORT_DOWNLOADS: &str = "sort_downloads";

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Probe(TabKey),
    Read(TabKey),
    Text(TabKey, Id),
    Find(TabKey, String),
    Pick(TabKey),
    PickRect(TabKey, (f64, f64)),
    Media(TabKey),
    Meet(TabKey),
    Keep(TabKey),
    Insert(TabKey),
    IconLinks(TabKey, super::icons::Profile, String, engine::favicon::Ticket),
    IconData(TabKey, super::icons::Profile, String, engine::favicon::Ticket),
    Capture { key: TabKey, profile: Id, url: String, started: i64 },
    Json(TabKey),
    Source(TabKey),
    Live(TabKey),
    Assistant(TabKey, bool),
    AssistantTab(TabKey),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FindRow {
    pub key: TabKey,
    pub label: String,
    pub detail: String,
    /// A match in the page's text, which the find bar then shows; a title or address match only switches to the tab.
    pub text: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReaderView {
    pub key: TabKey,
    pub title: String,
    pub byline: String,
    pub blocks: Vec<(String, bool)>,
}

impl ReaderView {
    pub fn text(&self) -> String {
        std::iter::once(self.title.as_str()).chain(self.blocks.iter().map(|(t, _)| t.as_str())).collect::<Vec<_>>().join("\n\n")
    }
}

impl Browser {
    pub fn setting_off(&self, key: &str) -> bool {
        self.core.disk.setting(key).ok().flatten().is_none_or(|v| v != "on")
    }

    pub fn toggle_off_setting(&mut self, key: &str) {
        let on = !self.setting_off(key);
        if self.core.disk.set_setting(key, if on { "off" } else { "on" }).is_err() {
            return self.show_toast_as(browser_core::toast::Tone::Warning, browser_core::prefs::not_saved(key), None);
        }
        if key == browser_core::settings::SITE_SCRIPTS {
            browser_core::settings::enabled_site_script_hosts(&self.core.disk).iter().for_each(|host| self.reload_host(host));
        }
        if key == HISTORY_TEXT && on {
            self.core.disk.clear_history_text().ok();
            self.core.store(true).clear_history_text().ok();
            self.text_found.clear();
        }
    }

    pub fn new_shield_design(&mut self) {
        if let Some((private, id)) = self.model.profile() {
            self.core.store(private).new_shield_design(id).ok();
        }
    }

    fn text_profile(&self, query: &str) -> Option<Id> {
        let (private, id) = self.model.profile()?;
        (!private && browser_core::suggest::searches_text(query) && self.suggestions() && !self.setting_off(HISTORY_TEXT)).then_some(id)
    }

    pub fn suggestions(&self) -> bool {
        browser_core::settings::suggestions(&self.core.disk)
    }

    pub fn search_shortcuts(&self) -> bool {
        browser_core::settings::search_shortcuts(&self.core.disk)
    }

    /// The history rows and inline completion for the address field's new `value`; none while
    /// Suggestions is off.
    pub fn address_edit(
        &self,
        typed: &str,
        value: &str,
        history: &[store::HistoryEntry],
        max: usize,
    ) -> (Vec<(String, String)>, Option<browser_core::suggest::Completion>) {
        if !self.suggestions() {
            return (Vec::new(), None);
        }
        let (rows, completion) = browser_core::suggest::edit(typed, value, &self.model.tabs, history, max, now());
        (rows.into_iter().map(|h| (h.title.clone(), h.url.clone())).collect(), completion)
    }

    pub fn cached_text_matches(&self, query: &str) -> Option<Vec<store::HistoryEntry>> {
        match self.text_profile(query) {
            Some(id) => self.text_found.get(id, query).map(<[_]>::to_vec),
            None => Some(Vec::new()),
        }
    }

    pub fn search_text_matches(&mut self, query: &str, max: usize) -> Vec<store::HistoryEntry> {
        let Some(id) = self.text_profile(query) else { return Vec::new() };
        if let Some(found) = self.text_found.get(id, query) {
            return found.to_vec();
        }
        let found = self.core.disk.search_history_text(id, query, max).unwrap_or_default();
        self.text_found.put(id, query, found.clone());
        found
    }

    pub fn page_url(&self, key: TabKey) -> Option<Url> {
        self.pages.get(&key).and_then(|p| Url::parse(&p.url).ok())
    }

    pub fn unlocked(&self, key: TabKey) -> Option<Url> {
        let url = self.page_url(key).filter(|u| matches!(u.scheme(), "http" | "https"))?;
        (self.level_for(key, url.as_str()) != ShieldLevel::Lockdown).then_some(url)
    }

    pub(crate) fn ask(&mut self, key: TabKey, request: Request, name: &'static str, args: Value) {
        let seq = self.next_seq();
        self.requests.insert(seq, request);
        let mut args = args;
        args["seq"] = json!(seq);
        self.outbox.push((key, name, args));
    }

    pub(super) fn answered(&mut self, data: &Value, key: TabKey) -> Option<Request> {
        let request = self.requests.remove(&data["seq"].as_u64()?)?;
        let shown = self.pages.get(&key).map(|p| p.url.as_str());
        browser_core::assistant::read_here(data["url"].as_str().unwrap_or_default(), shown).then_some(request)
    }

    pub(super) fn on_script_event(&mut self, key: TabKey, name: &str, data: &Value) {
        let text = data["text"].as_str().unwrap_or_default();
        match (name, self.answered(data, key)) {
            ("article", Some(Request::Probe(k))) if k == key && text == "1" => {
                self.articles.insert(key);
            }
            ("article", Some(Request::Read(k))) if k == key => self.open_article(key, text),
            ("pageText", Some(Request::Text(k, visit))) if k == key => self.keep_text(key, visit, text),
            ("pageText", Some(Request::Assistant(k, summary))) if k == key => self.page_for_assistant(key, text, summary),
            ("pageText", Some(Request::AssistantTab(k))) if k == key => self.tab_for_assistant(key, text),
            ("textFound", Some(Request::Find(k, query))) if k == key && query == self.find_query => {
                let snippets: Vec<String> = data["snippets"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(str::to_owned).collect();
                self.add_text_rows(key, engine::page_scripts::find_snippets(&snippets.join("\n")));
            }
            ("picked", Some(Request::Pick(k))) if k == key => {
                let selector = data["selector"].as_str().unwrap_or_default().to_owned();
                self.zap_picked(key, &selector);
            }
            ("mediaState", Some(Request::Media(k))) if k == key => self.media_answered(key, text),
            ("meetChat", Some(Request::Meet(k))) if k == key => self.meet_answered(key, text),
            ("liveItems", Some(Request::Live(k))) if k == key => self.fill_live_folders(key, data["url"].as_str().unwrap_or_default(), text),
            ("pageKeep", Some(Request::Keep(k))) if k == key => self.keep_answered(key, text),
            ("pageSource", Some(Request::Source(k))) if k == key => self.show_source(key, data["url"].as_str().unwrap_or_default(), text),
            ("picked", Some(Request::PickRect(k, page))) if k == key => self.element_picked(key, data["rect"].as_str().unwrap_or_default(), page),
            _ => {}
        }
    }

    pub(super) fn after_load(&mut self, key: TabKey, finished: bool, url: &Url, visit: Option<Id>) {
        if !finished {
            self.forget_devtools_page(key);
            self.articles.remove(&key);
            self.counted.remove(&key);
            if self.reader.as_ref().is_some_and(|r| r.key == key) {
                self.close_reader();
            }
            return;
        }
        self.after_load_devtools(key);
        if self.unlocked(key).is_none() {
            return;
        }
        self.ask(key, Request::Probe(key), "readArticle", json!({ "probe": true }));
        if browser_core::live_folder::wanted(&self.model, &self.core, key, url) {
            self.ask(key, Request::Live(key), "readLiveItems", Value::Null);
        }
        self.request_favicon(key, url);
        let keeps = self.model.profile_of(&self.core, key).is_some_and(|p| self.core.keeps_records(key.private, p));
        if let Some(visit) = visit.filter(|_| !key.private && keeps && !self.setting_off(HISTORY_TEXT) && url.scheme() != "file") {
            self.ask(key, Request::Text(key, visit), "readText", json!({ "maxChars": store::MAX_HISTORY_TEXT }));
        }
    }

    fn keep_text(&mut self, key: TabKey, visit: Id, text: &str) {
        let (Some(profile), Some(url)) = (self.model.profile_of(&self.core, key), self.pages.get(&key).map(|p| p.url.clone())) else { return };
        if !key.private && !self.setting_off(HISTORY_TEXT) && !text.trim().is_empty() {
            self.core.disk.set_history_text(profile, visit, &url, store::clip_history_text(text)).ok();
            self.text_found.clear();
        }
    }

    /// The assistant's `Origin` for the active page, or the current space with no page.
    pub fn assistant_origin(&self) -> Option<browser_core::assistant::Origin> {
        let url = self.model.active.and_then(|k| self.pages.get(&k)).map(|p| p.url.clone());
        self.model.assistant_origin(&self.core, url.as_deref())
    }

    /// Reads the active page's text for the assistant; it arrives in `assistant_pages`.
    pub fn read_page_for_assistant(&mut self) {
        self.read_page_as(false);
    }

    /// Reads the active page for the assistant's Summarize; the page arrives with that command.
    pub fn summarise_page(&mut self) {
        self.read_page_as(true);
    }

    /// Whether a pinch on `key`'s page (`gesture::PINCH_EVENT`) asks for its summary: it closed far
    /// enough on the page on screen, where the assistant is on and may see it.
    pub fn pinch_summarises(&self, key: TabKey, data: &Value) -> bool {
        let scale = data["scale"].as_f64().unwrap_or(f64::NAN);
        self.model.active == Some(key)
            && browser_core::gesture::summarises(scale)
            && self.unlocked(key).is_some_and(|url| self.model.assistant_offered(&self.core, Some(url.as_str())))
    }

    fn read_page_as(&mut self, summary: bool) {
        let here = self.assistant_origin().is_some_and(browser_core::assistant::allowed);
        let Some(key) = self.model.active.filter(|k| here && self.unlocked(*k).is_some()) else {
            return self.show_toast("This page cannot be shared with the assistant", None);
        };
        self.ask(key, Request::Assistant(key, summary), "readText", json!({ "maxChars": store::MAX_HISTORY_TEXT }));
    }

    fn page_for_assistant(&mut self, key: TabKey, text: &str, summary: bool) {
        let Some(page) = self.pages.get(&key).filter(|_| self.model.active == Some(key)) else { return };
        let (url, title) = (page.url.clone(), page.title.clone());
        if let Some(origin) = self.model.assistant_origin(&self.core, Some(&url)) {
            let command = summary.then(|| browser_core::assistant::commands::SUMMARIZE.to_owned());
            self.assistant_pages.push((origin, browser_core::assistant::Pill::Page { url, title, text: text.to_owned() }, command));
        }
    }

    /// Reads another tab's loaded page for the assistant's tab picker; a sleeping tab is never
    /// woken for it. The text arrives in `assistant_pages`.
    pub fn read_tab_for_assistant(&mut self, key: TabKey) {
        let offered = self.unlocked(key).is_some_and(|url| self.model.assistant_offered(&self.core, Some(url.as_str())));
        if !self.model.lifecycle.live().any(|k| k == key) || !offered {
            return self.show_toast("That tab is asleep or cannot be shared. Open it to add it.", None);
        }
        self.ask(key, Request::AssistantTab(key), "readText", json!({ "maxChars": store::MAX_HISTORY_TEXT }));
    }

    fn tab_for_assistant(&mut self, key: TabKey, text: &str) {
        let Some(page) = self.pages.get(&key) else { return };
        let (url, title) = (page.url.clone(), page.title.clone());
        if let Some(origin) = self.model.assistant_origin(&self.core, Some(&url)).filter(|_| self.model.tab(key).is_some()) {
            self.assistant_pages.push((origin, browser_core::assistant::Pill::Tab { url, title, text: text.to_owned() }, None));
        }
    }

    /// The selection the page's menu sent (`assistantSelection`), where the assistant may still
    /// see that page; a command sends it once the chat attached it.
    pub fn selection_for_assistant(&mut self, key: TabKey, url: &str, raw: &str, command: Option<String>) {
        if !browser_core::assistant::read_here(url, self.pages.get(&key).map(|p| p.url.as_str())) {
            return;
        }
        let here = |o: &browser_core::assistant::Origin| {
            self.model.profile_of(&self.core, key) == Some(o.profile) && self.model.assistant_offered(&self.core, Some(url))
        };
        let Some(origin) = self.model.assistant_origin(&self.core, Some(url)).filter(here) else {
            return self.show_toast("This page cannot be shared with the assistant", None);
        };
        match browser_core::assistant::selection(url, raw) {
            Some(pill) => self.assistant_pages.push((origin, pill, command)),
            None => self.show_toast("No text that can be shared is selected", None),
        }
    }

    pub fn toggle_reader(&mut self) {
        let Some(key) = self.model.active else { return };
        if self.reader.as_ref().is_some_and(|r| r.key == key) {
            return self.close_reader();
        }
        if self.unlocked(key).is_none() {
            return self.show_toast("No article found on this page", None);
        }
        self.ask(key, Request::Read(key), "readArticle", json!({ "probe": false }));
    }

    fn open_article(&mut self, key: TabKey, text: &str) {
        if self.model.active != Some(key) {
            return;
        }
        let Some(Article { title, byline, blocks }) = Article::parse(text) else {
            return self.show_toast("No article found on this page", None);
        };
        let blocks = blocks
            .into_iter()
            .map(|b| match b {
                Block::Heading(t) => (t, true),
                Block::Paragraph(t) => (t, false),
            })
            .collect();
        self.close_reader();
        self.reader = Some(ReaderView { key, title: engine::view_policy::title(&title), byline, blocks });
    }

    pub fn close_reader(&mut self) {
        if self.reader.take().is_some() {
            crate::ui::VOICE.stop();
        }
    }

    pub fn find_in_tabs(&mut self, query: &str) {
        self.find_query = query.to_owned();
        self.requests.retain(|_, r| !matches!(r, Request::Find(..)));
        let label = |b: &Browser, key: TabKey, tab: &store::Tab| crate::snapshot::tab_label(tab, b, key);
        self.find_rows = browser_core::find::named(&self.model.tabs, query, |t| label(self, self.model.key(t), t))
            .into_iter()
            .map(|t| FindRow { key: self.model.key(t), label: label(self, self.model.key(t), t), detail: "Title or address".to_owned(), text: false })
            .collect();
        self.text_rows = 0;
        if query.is_empty() {
            return;
        }
        let awake: Vec<TabKey> = self.model.lifecycle.live().filter(|k| self.model.tab(*k).is_some() && self.unlocked(*k).is_some()).collect();
        for key in awake {
            self.ask(key, Request::Find(key, query.to_owned()), "findText", json!({ "query": query }));
        }
    }

    fn add_text_rows(&mut self, key: TabKey, snippets: Vec<String>) {
        let Some(title) = self.model.tab(key).map(|t| crate::snapshot::tab_label(t, self, key)) else { return };
        let rows = snippets.into_iter().map(|s| FindRow { key, label: engine::view_policy::title(&s), detail: title.clone(), text: true }).collect();
        let mut selected = 0;
        browser_core::find::insert_text_rows(&mut self.find_rows, &mut selected, &mut self.text_rows, rows);
    }

    pub fn open_find_row(&mut self, key: TabKey) -> String {
        let query = std::mem::take(&mut self.find_query);
        self.find_rows.clear();
        self.activate(key);
        query
    }

    pub(super) fn on_shielded(&mut self, key: TabKey, data: &Value) {
        let url = data["url"].as_str().unwrap_or_default();
        let counter = match data["kind"].as_str().unwrap_or_default() {
            "https_upgrade" => Counter::HttpsUpgrades,
            "local_network" => Counter::LocalBlocked,
            "listed" => Counter::ListedStopped,
            "popup" if Url::parse(url).is_ok_and(|u| !shield::rules::local_target(&u)) => Counter::PopupsBlocked,
            _ => return,
        };
        let kind = data["kind"].as_str().unwrap_or_default().to_owned();
        if counter == Counter::HttpsUpgrades {
            self.pages.entry(key).or_default().upgrade.record(Url::parse(url).ok().as_ref().and_then(Url::host_str));
        }
        if !self.counted.entry(key).or_default().insert(kind) {
            return;
        }
        let host = Url::parse(url).ok().and_then(|u| browser_core::site::site_host(&u).map(str::to_owned));
        if let Some(profile) = self.model.profile_of(&self.core, key).filter(|p| self.core.keeps_records(key.private, *p)) {
            self.core.store(key.private).count(profile, counter, 1, host.as_deref()).ok();
        }
    }

    #[cfg(test)]
    pub fn on_download(&mut self, key: TabKey, data: &Value, record: bool) -> bool {
        self.on_download_of(key.private, |b| b.model.profile_of(&b.core, key), data, record)
    }

    /// `owner` names the profile of the view that downloads, read once per download.
    pub fn on_download_of(&mut self, private: bool, owner: impl FnOnce(&Self) -> Option<Id>, data: &Value, record: bool) -> bool {
        let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        let id = text("id");
        let state = text("state");
        if !self.download_owners.contains_key(&id) {
            let first = (owner(self), now());
            self.download_owners.insert(id.clone(), first);
        }
        let (owner, started) = self.download_owners[&id];
        if state == "finished" || state == "failed" {
            self.download_owners.remove(&id);
        }
        let known = owner.is_some();
        if state == "progress" {
            if let Some(item) = self.downloads.iter_mut().find(|d| d.id == id) {
                item.done = data["done"].as_u64().unwrap_or(item.done);
                if item.total.is_none() && data["total"].as_u64().is_some() {
                    browser_core::prompts::restart(&mut self.downloads_moved, std::time::Instant::now());
                }
                item.total = data["total"].as_u64().or(item.total);
            }
            return known;
        }
        self.settle_downloads();
        let state_is_flagged = state == "flagged";
        if state_is_flagged && known {
            self.show_warning(engine::downloads::flagged_notice(&text("name"), &text("host")));
        }
        if state == "started"
            && let (Some(entry), Some(profile)) = (data["replaces"].as_i64(), owner)
        {
            self.core.store(private).delete_download(profile, entry).ok();
        }
        let previous = self.downloads.iter().position(|d| !id.is_empty() && d.id == id);
        let old = previous.map(|ix| self.downloads.remove(ix));
        let item = DownloadItem {
            id,
            name: Some(text("name")).filter(|n| !n.is_empty()).or_else(|| old.as_ref().map(|o| o.name.clone())).unwrap_or_default(),
            path: Some(text("path")).filter(|p| !p.is_empty()).or_else(|| old.as_ref().map(|o| o.path.clone())).unwrap_or_default(),
            state,
            message: if state_is_flagged { engine::downloads::flagged_note(&text("host")) } else { text("message") },
            done: old.as_ref().map_or(0, |o| o.done),
            total: old.as_ref().and_then(|o| o.total),
        };
        if known && item.state == "started" && old.is_none() {
            let (tone, text) = browser_core::toast::started(&item.name);
            self.show_toast_as(tone, text, None);
        } else if known && item.state == "finished" {
            match browser_core::toast::finished(&item.name, true, "") {
                (browser_core::toast::Tone::Warning, warning) => self.show_warning(warning),
                (tone, text) => self.show_toast_as(tone, text, (!item.path.is_empty()).then(|| super::ToastAction::Reveal(item.path.clone()))),
            }
        } else if known && item.state == "failed" && data["cancelled"].as_bool() != Some(true) {
            let message = browser_core::text::bounded_title(&item.message);
            self.show_warning(browser_core::toast::download("", Err(&message), "").1);
        }
        let wiped = |p: Id| self.core.wiped_at.borrow().get(&(private, p)).is_some_and(|at| started < *at);
        let keeps = owner.filter(|p| self.core.keeps_records(private, *p) && !wiped(*p));
        if record && let Some(profile) = keeps {
            let ended = if data["cancelled"].as_bool() == Some(true) { "cancelled" } else { "failed" };
            match item.state.as_str() {
                "finished" => self.core.store(private).add_download(profile, &text("url"), &item.path, "finished", now()).ok(),
                "failed" if !item.path.is_empty() => self.core.store(private).add_download(profile, &text("url"), &item.path, ended, started).ok(),
                _ => None,
            };
        }
        if !item.id.is_empty() {
            self.downloads.push(item);
        }
        known
    }

    /// Downloads a failed entry's file again through the download checks of the tab in front; the
    /// entry goes once the new download saves.
    pub fn retry_download(&mut self, d: &store::Download) {
        let Some(url) = browser_core::library::retry(d) else { return };
        let tab = self.model.active.filter(|k| !self.agent_controls(*k) && self.model.lifecycle.live().any(|l| l == *k));
        match tab {
            Some(key) => self.outbox.push((key, "download", json!({ "replaces": d.id, "url": url.as_str() }))),
            None => self.show_warning("Open a page in this profile to try the download again.".to_owned()),
        }
    }

    pub fn cancel_download(&mut self, id: &str) {
        self.cancelled_downloads.push(id.to_owned());
    }

    pub fn keep_download(&mut self, id: &str, keep: bool) {
        if keep && !browser_core::prompts::stable(self.downloads_moved, std::time::Instant::now()) {
            return;
        }
        self.kept_downloads.push((id.to_owned(), keep));
        match self.downloads.iter_mut().find(|d| d.id == id) {
            Some(item) if keep => {
                item.state = "started".to_owned();
                item.message.clear();
                self.settle_downloads();
            }
            _ => self.forget_download(id),
        }
    }

    pub fn settle_downloads(&mut self) {
        browser_core::prompts::restart(&mut self.downloads_moved, std::time::Instant::now());
    }

    pub fn forget_download(&mut self, id: &str) {
        self.settle_downloads();
        self.downloads.retain(|d| d.id != id);
        self.download_owners.remove(id);
    }
}
