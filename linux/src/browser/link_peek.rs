use browser_core::tabs::TabKey;
use serde_json::{Value, json};
use shield::{Category, ShieldLevel};
use store::Id;
use url::Url;

use super::Browser;

pub const PEEK_EVENT: &str = "peek";

#[derive(Clone, Debug, PartialEq)]
pub struct LinkPeek {
    /// The tab a peek opened from; `None` for a mini window.
    pub opener: Option<TabKey>,
    pub profile: (bool, Id),
    /// The space a mini window's page moves to; `None` for a peek.
    pub space: Option<Id>,
    pub url: String,
    pub title: String,
    pub load: (String, u64),
    pub level: ShieldLevel,
    /// Whether the page loads as a link, which S10 judges; a loopback address from another app
    /// loads as typed while Settings allows it (`incoming::app_link`).
    pub link: bool,
}

impl Browser {
    pub fn open_link_peek(&mut self, opener: TabKey, url: &str) {
        let Some(profile) = self.model.profile_of(&self.core, opener) else { return };
        self.show_peek(Some(opener), (opener.private, profile), None, url, true);
    }

    /// Shows a link from another app in a mini window, in the space a routing rule names for it or
    /// the current one; false, showing nothing, while one already shows a page.
    pub fn open_mini_window(&mut self, url: &Url, typed: bool) -> bool {
        if self.mini_window() {
            return false;
        }
        let ix = self.routed_space(url).unwrap_or(self.model.space_ix);
        let Some(space) = self.model.spaces.get(ix) else { return false };
        let (profile, space) = ((space.private, space.space.profile_id), space.space.id);
        self.core.open_profile(profile.0, profile.1, || std::rc::Rc::new(|_| {}));
        self.show_peek(None, profile, Some(space), url.as_str(), !typed);
        true
    }

    pub fn mini_window(&self) -> bool {
        self.link_peek.as_ref().is_some_and(|p| p.space.is_some())
    }

    fn show_peek(&mut self, opener: Option<TabKey>, profile: (bool, Id), space: Option<Id>, url: &str, link: bool) {
        let seq = self.next_seq();
        let level = self.core.level(profile.0, profile.1, Url::parse(url).ok().as_ref()).unwrap_or_default();
        self.link_peek = Some(LinkPeek { opener, profile, space, url: url.to_owned(), title: String::new(), load: (url.to_owned(), seq), level, link });
    }

    /// Loads `url` in a fresh view of the open peek or mini window: the page it shows would judge
    /// the new link's redirects (S10). `link: None` keeps how the page loaded, for a rebuild.
    fn reload_peek(&mut self, url: &str, link: Option<bool>) {
        if let Some(LinkPeek { opener, profile, space, link: was, .. }) = self.link_peek.take() {
            self.show_peek(opener, profile, space, url, link.unwrap_or(was));
        }
    }

    pub fn close_link_peek(&mut self) {
        self.link_peek = None;
    }

    pub fn on_peek_event(&mut self, name: &str, data: &Value) {
        let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        match name {
            PEEK_EVENT => self.reload_peek(&text("url"), Some(true)),
            "blocked" if text("reason") == "rebuild" => self.reload_peek(&text("url"), None),
            // A mini window has no page to warn over, so the refused address opens as the tab that shows the warning.
            "blocked" if self.mini_window() && text("reason") == "listed" && Category::parse(&text("category")).is_some_and(Category::warns) => {
                if let Some(peek) = self.link_peek.as_mut() {
                    (peek.url, peek.link) = (text("url"), true);
                }
                self.link_peek_to_tab();
            }
            "prompt" => {
                if let Some(id) = data["id"].as_u64() {
                    self.peek_outbox.push(("answer", json!({ "id": id, "accept": false })));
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

    /// A mini window's page moves into a tab of its own space.
    pub fn link_peek_to_tab(&mut self) {
        let Some(peek) = self.link_peek.take() else { return };
        if peek.space.is_some() {
            match self.mini_space(&peek) {
                Some(ix) if ix != self.model.space_ix => self.switch_space(ix),
                Some(_) => {}
                None => return,
            }
        }
        if Some(peek.profile) != self.model.profile() {
            return;
        }
        if let Some(key) = self.new_tab(&peek.url) {
            self.pages.entry(key).or_default().link = peek.link;
        }
    }

    fn mini_space(&self, peek: &LinkPeek) -> Option<usize> {
        self.model.spaces.iter().position(|s| Some(s.space.id) == peek.space && (s.private, s.space.profile_id) == peek.profile)
    }

    pub(super) fn close_orphan_mini_window(&mut self) {
        if self.link_peek.as_ref().is_some_and(|p| p.space.is_some() && self.mini_space(p).is_none()) {
            self.link_peek = None;
        }
    }
}
