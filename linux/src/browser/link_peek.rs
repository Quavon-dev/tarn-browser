// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::assistant::{Origin, Pill};
use browser_core::https_page::{Failure, HttpsPage, Upgrade};
use browser_core::prompts::Prompt;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};
use shield::{Category, ShieldLevel};
use store::Id;
use url::Url;

use super::{Browser, Notice};

pub const PEEK_EVENT: &str = "peek";
pub use engine::tarn_ext::AUTH_STOP_EVENT;

#[derive(Clone, Debug, PartialEq)]
pub struct LinkPeek {
    /// The tab a peek opened from; `None` for a mini window.
    pub opener: Option<TabKey>,
    pub profile: (bool, Id),
    /// The own website data store of the opener's or the mini window's space.
    pub store: Option<String>,
    /// The space a mini window's page moves to; `None` for a peek.
    pub space: Option<Id>,
    pub url: String,
    pub title: String,
    pub load: (String, u64),
    pub level: ShieldLevel,
    /// Whether the page loads as a link, which S10 judges; a loopback address from another app
    /// loads as typed while Settings allows it (`incoming::app_link`).
    pub link: bool,
    /// For an extension's sign-in window: its request and the redirect it stops at
    /// (`router::auth_stops`) without loading it.
    pub auth: Option<(u64, String)>,
    /// The page's `alert`, `confirm` or `prompt`, asked in the peek's own card.
    pub prompt: Option<Prompt>,
    /// The read Summarise asked of the page, by its sequence number.
    pub reading: Option<u64>,
}

impl Browser {
    /// Peeks `url` of `opener`'s page; nothing while an extension's sign-in window shows.
    pub fn open_link_peek(&mut self, opener: TabKey, url: &str) {
        if self.link_peek.as_ref().is_some_and(|p| p.auth.is_some()) {
            return;
        }
        let Some((profile, store)) = self.model.space_of(&self.core, opener).map(|s| (s.space.profile_id, s.space.data_store_uuid.clone())) else { return };
        self.show_peek(Some(opener), (opener.private, profile), store, None, url, true);
    }

    /// Shows a link from another app in a mini window, in the space a routing rule names for it or
    /// the current one; false, showing nothing, while one already shows a page.
    pub fn open_mini_window(&mut self, url: &Url, typed: bool) -> bool {
        if self.mini_window() {
            return false;
        }
        let ix = self.routed_space(url).unwrap_or(self.model.space_ix);
        let Some(space) = self.model.spaces.get(ix) else { return false };
        let (profile, store, space) = ((space.private, space.space.profile_id), space.space.data_store_uuid.clone(), space.space.id);
        self.core.open_profile(profile.0, profile.1, || std::rc::Rc::new(|_| {}));
        self.show_peek(None, profile, store, Some(space), url.as_str(), !typed);
        true
    }

    pub fn mini_window(&self) -> bool {
        self.link_peek.as_ref().is_some_and(|p| p.space.is_some() || p.auth.is_some())
    }

    /// Shows an extension's sign-in page in the mini window, in the profile's persistent store, as
    /// the extension's link; false while a mini window shows a page. A peek over the page closes.
    pub fn open_auth_window(&mut self, profile: Id, request: u64, url: &Url, redirect: &str) -> bool {
        if self.mini_window() {
            return false;
        }
        self.show_peek(None, (false, profile), None, None, url.as_str(), true);
        if let Some(peek) = self.link_peek.as_mut() {
            peek.auth = Some((request, redirect.to_owned()));
        }
        true
    }

    /// Ends the sign-in window: the extension hears `redirect`, or that the user did not approve.
    fn finish_auth(&mut self, redirect: Option<&str>) {
        if let Some(LinkPeek { profile, auth: Some((request, _)), .. }) = self.link_peek.take() {
            crate::extensions::auth_done(profile.1, request, redirect.and_then(|u| Url::parse(u).ok()).as_ref());
        }
    }

    fn show_peek(&mut self, opener: Option<TabKey>, profile: (bool, Id), store: Option<String>, space: Option<Id>, url: &str, link: bool) {
        let seq = self.next_seq();
        let level = self.core.level(profile.0, profile.1, Url::parse(url).ok().as_ref()).unwrap_or_default();
        self.link_peek = Some(LinkPeek {
            opener,
            profile,
            store,
            space,
            url: url.to_owned(),
            title: String::new(),
            load: (url.to_owned(), seq),
            level,
            link,
            auth: None,
            prompt: None,
            reading: None,
        });
    }

    /// Loads `url` in a fresh view of the open peek or mini window: the page it shows would judge
    /// the new link's redirects (S10). `link: None` keeps how the page loaded, for a rebuild.
    fn reload_peek(&mut self, url: &str, link: Option<bool>) {
        if let Some(LinkPeek { opener, profile, store, space, link: was, auth, .. }) = self.link_peek.take() {
            self.show_peek(opener, profile, store, space, url, link.unwrap_or(was));
            if let Some(peek) = self.link_peek.as_mut() {
                peek.auth = auth;
            }
        }
    }

    /// Closes the sign-in window of `profile`, whose level moved to Lockdown or which goes.
    pub fn close_auth_of(&mut self, profile: Id) {
        if self.link_peek.as_ref().is_some_and(|p| p.auth.is_some() && p.profile == (false, profile)) {
            self.close_link_peek();
        }
    }

    /// Closes the sign-in window of `request`, whose install stopped.
    pub fn end_auth(&mut self, profile: Id, request: u64) {
        if self.link_peek.as_ref().is_some_and(|p| p.profile == (false, profile) && p.auth.as_ref().is_some_and(|(r, _)| *r == request)) {
            self.close_link_peek();
        }
    }

    /// The first load of view `tab` became a download, so it has nothing to show: closes the peek or
    /// mini window that view belongs to, or the tab if a page opened it.
    pub fn only_downloaded(&mut self, tab: &str) {
        if crate::snapshot::peek_tab(self).as_deref() == Some(tab) {
            if self.link_peek.as_ref().is_some_and(|p| p.auth.is_none()) {
                self.close_link_peek();
            }
        } else if let Some(key) = crate::snapshot::tab_key(tab).filter(|key| crate::snapshot::view_tab(*key) == tab) {
            self.close_popup(key);
        }
    }

    pub fn close_link_peek(&mut self) {
        self.finish_auth(None);
        self.link_peek = None;
    }

    /// Where Summarise may send the page the peek shows now (S39): never in a mini window or a
    /// private space, only where the window's own chat may start, at the page's own level.
    pub fn peek_summary_origin(&self) -> Option<(Origin, Url)> {
        let peek = self.link_peek.as_ref().filter(|p| !p.profile.0 && !self.mini_window())?;
        let url = Url::parse(&peek.url).ok()?;
        let window = self.assistant_origin().filter(|o| o.profile == peek.profile.1 && browser_core::assistant::allowed(*o))?;
        let level = self.core.level(false, peek.profile.1, Some(&url)).unwrap_or(ShieldLevel::Lockdown);
        let origin = Origin { level, ..window };
        browser_core::ai_features::summary_offered(&self.core.disk, origin, &url).then_some((origin, url))
    }

    /// Summarise in the peek: reads the page it shows for the chat; the text arrives in `peek_summary`.
    pub fn summarise_peek(&mut self) {
        if self.peek_summary_origin().is_none() {
            return;
        }
        let seq = self.next_seq();
        if let Some(peek) = self.link_peek.as_mut() {
            peek.reading = Some(seq);
        }
        self.peek_outbox.push(("readText", json!({ "seq": seq, "maxChars": store::MAX_HISTORY_TEXT })));
    }

    /// The text Summarise asked for, kept while the same peek still shows that address and still offers Summarise.
    fn peek_text(&mut self, data: &Value) {
        let Some(peek) = self.link_peek.as_mut().filter(|p| p.reading.is_some() && p.reading == data["seq"].as_u64()) else { return };
        peek.reading = None;
        let (url, title) = (peek.url.clone(), peek.title.clone());
        let Some((origin, _)) = self.peek_summary_origin() else { return };
        if browser_core::assistant::read_here(data["url"].as_str().unwrap_or_default(), Some(&url)) {
            let text = data["text"].as_str().unwrap_or_default().to_owned();
            self.peek_summary = Some((origin, Pill::Page { url, title, text }));
        }
    }

    /// Says why the peeked page was refused something, unless a question of the page beneath still waits.
    fn peek_notice(&mut self, message: String) {
        if matches!(self.notice, None | Some(Notice::Message(_))) {
            self.notice = Some(Notice::Message(message));
        }
    }

    pub fn on_peek_event(&mut self, name: &str, data: &Value) {
        if name == "pageText" {
            return self.peek_text(data);
        }
        let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        let auth = self.link_peek.as_ref().is_some_and(|p| p.auth.is_some());
        match name {
            AUTH_STOP_EVENT => return self.finish_auth(Some(&text("url"))),
            "blocked" if auth && text("reason") == "listed" && Category::parse(&text("category")).is_some_and(Category::warns) => {
                return self.finish_auth(None);
            }
            "blocked" if data["popup"] == true => {
                return self.peek_notice(engine::nav_policy::popup_blocked_notice(Url::parse(&text("url")).ok().as_ref()));
            }
            PEEK_EVENT => self.reload_peek(&text("url"), Some(true)),
            "blocked" if text("reason") == "rebuild" => self.reload_peek(&text("url"), None),
            // A mini window has no page to warn over, so the refused address opens as the tab that shows the warning.
            "blocked" | "failed" if self.mini_window() && self.mini_needs_tab(name, data) => {
                if let Some(peek) = self.link_peek.as_mut() {
                    if name == "blocked" {
                        peek.url = text("url");
                    }
                    peek.link = true;
                }
                self.link_peek_to_tab();
            }
            "blocked" => {
                let listed = Category::parse(&text("category")).zip(Url::parse(&text("url")).ok()).filter(|_| text("reason") == "listed");
                self.peek_notice(match listed {
                    Some((category, url)) => engine::nav_policy::blocked_message(category, &url),
                    None => super::blocked_message(&text("reason")).to_owned(),
                });
            }
            // A mini window or a burner tab declines, so a page never raises a window or replaces a tab.
            "prompt" => {
                let asks = !self.mini_window() && !self.model.burner_shown() && self.link_peek.as_ref().is_some_and(|p| p.prompt.is_none());
                match (Prompt::from_event(data).filter(|p| asks && matches!(p.kind.as_str(), "alert" | "confirm" | "text")), self.link_peek.as_mut()) {
                    (Some(prompt), Some(peek)) => peek.prompt = Some(prompt),
                    _ => {
                        if let Some(id) = data["id"].as_u64() {
                            self.peek_outbox.push(("answer", json!({ "id": id, "accept": false })));
                        }
                    }
                }
            }
            _ => {}
        }
        let Some(peek) = self.link_peek.as_mut() else { return };
        match name {
            "committed" | "finished" if !text("url").is_empty() => {
                peek.url = text("url");
                peek.title = text("title");
            }
            "title" => peek.title = text("title"),
            _ => {}
        }
    }

    /// Answers the peek's dialog, or with `silence` blocks the page's further ones.
    pub fn answer_peek_prompt(&mut self, accept: bool, text: &str, silence: bool) {
        let Some(prompt) = self.link_peek.as_mut().and_then(|p| p.prompt.take()) else { return };
        let args = if silence { prompt.silence() } else { prompt.answer(accept, Some(text.to_owned()), None, None) };
        self.peek_outbox.push(("answer", args));
    }

    /// A warning or an HTTPS page the mini window's load needs; the tab shows it.
    fn mini_needs_tab(&self, name: &str, data: &Value) -> bool {
        let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        let Some(peek) = self.link_peek.as_ref() else { return false };
        let url = Url::parse(&text("url")).ok();
        let level = |u: &Url| self.core.level(peek.profile.0, peek.profile.1, Some(u)).unwrap_or(ShieldLevel::Lockdown);
        match (name, text("reason").as_str()) {
            ("blocked", "listed") => Category::parse(&text("category")).is_some_and(Category::warns),
            ("blocked", "https_only") => url.is_some_and(|u| HttpsPage::refused(&u, level(&u)).is_some()),
            ("failed", _) => {
                let failure = Failure::from_event(data["domain"].as_str(), None, &text("message"));
                let asked = Url::parse(&peek.url).ok();
                url.zip(asked).is_some_and(|(u, asked)| Upgrade::asked(&asked).failed(&u, level(&u), failure, "").is_some())
            }
            _ => false,
        }
    }

    /// A mini window's page moves into a tab of its own space.
    pub fn link_peek_to_tab(&mut self) -> Option<TabKey> {
        let peek = self.link_peek.take_if(|p| p.auth.is_none())?;
        if peek.space.is_some() {
            match self.mini_space(&peek) {
                Some(ix) if ix != self.model.space_ix => self.switch_space(ix),
                Some(_) => {}
                None => return None,
            }
        }
        let store = self.model.current_space().and_then(|s| s.space.data_store_uuid.as_ref());
        if Some(peek.profile) != self.model.profile() || peek.store.as_ref() != store {
            return None;
        }
        let key = self.new_tab(&peek.url)?;
        self.pages.entry(key).or_default().link = peek.link;
        Some(key)
    }

    fn mini_space(&self, peek: &LinkPeek) -> Option<usize> {
        self.model
            .spaces
            .iter()
            .position(|s| Some(s.space.id) == peek.space && (s.private, s.space.profile_id) == peek.profile && s.space.data_store_uuid == peek.store)
    }

    /// Closes a mini window whose space is gone, and a peek whose opener uses another store now.
    pub(super) fn close_orphan_peek(&mut self) {
        let moved = |p: &LinkPeek| p.opener.and_then(|o| self.model.space_of(&self.core, o)).is_some_and(|s| s.space.data_store_uuid != p.store);
        if self.link_peek.as_ref().is_some_and(|p| p.space.is_some() && self.mini_space(p).is_none() || moved(p)) {
            self.link_peek = None;
        }
    }
}
