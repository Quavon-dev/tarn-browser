// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::assistant::{Origin, Pill};
use browser_core::site::site_host;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};
use shield::{Category, ShieldLevel};
use store::Id;
use url::Url;

use crate::data::Platform;
use crate::shell::{Load, Shell, ViewProps};

/// A link the user peeks from a page's long-press menu, shown over it in a sheet with a page of
/// the opener's profile and Shield.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkPeek {
    pub opener: TabKey,
    pub profile: (bool, Id),
    /// The own website data store of the opener's space.
    pub store: Option<String>,
    pub url: String,
    pub title: String,
    pub load: Load,
    /// The page the peek last committed, which judges what it opens next (S10).
    pub page: Option<String>,
    /// The read Summarise asked for, while it runs.
    pub reading: Option<u64>,
}

impl<D: Platform> Shell<D> {
    /// Peeks `url`, which the native view let through the pop-up checks (S10), judged from the
    /// opener's committed page as its pop-up tab would be.
    pub(crate) fn open_link_peek(&mut self, opener: TabKey, url: &str) {
        let Some(from) = self.pages.get(&opener).and_then(|p| p.committed.clone()) else {
            self.notice = Some("Tarn did not peek a link from a page that is still loading.".into());
            return;
        };
        let Some((profile, store)) = self.model.space_of(&self.core, opener).map(|s| (s.space.profile_id, s.space.data_store_uuid.clone())) else { return };
        self.seq += 1;
        let load = Load { url: url.to_owned(), seq: self.seq, opener: Some(from), file: false, adopt: false };
        self.peek =
            Some(LinkPeek { opener, profile: (opener.private, profile), store, url: url.to_owned(), title: String::new(), load, page: None, reading: None });
    }

    fn shown_peek(&self) -> Option<&LinkPeek> {
        let home =
            |p: &LinkPeek| self.model.space_of(&self.core, p.opener).is_some_and(|s| s.space.profile_id == p.profile.1 && s.space.data_store_uuid == p.store);
        self.peek.as_ref().filter(|p| self.model.tab(p.opener).is_some() && home(p))
    }

    /// The peek's page; `None` once its opener's tab is gone.
    pub fn peek_view(&self) -> Option<ViewProps> {
        let peek = self.shown_peek()?;
        let props = self.profile_props_of(peek.profile.0, peek.profile.1)?;
        Some(ViewProps {
            key: TabKey { private: peek.profile.0, id: 0 },
            born: 0,
            tab: "peek".to_owned(),
            profile: self.store_id_of(peek.profile.0, peek.profile.1, peek.store.as_deref())?,
            level: props.level,
            levels: props.levels,
            lists: props.lists,
            styles: props.styles,
            theme_styles: props.theme_styles,
            site_scripts: props.site_scripts,
            zaps: props.zaps,
            sort_downloads: props.sort_downloads,
            safe_browsing: props.safe_browsing,
            inspectable: props.inspectable,
            youtube: props.youtube,
            cert_exceptions: props.cert_exceptions,
            site_exceptions: props.site_exceptions,
            load: (!self.filters_held).then(|| peek.load.clone()),
            assistant: None,
            extension_menu: Value::Null,
        })
    }

    /// The site and title the sheet shows above the page.
    pub fn peek_heading(&self) -> Option<(String, String)> {
        let peek = self.shown_peek()?;
        let shown = peek.page.as_deref().unwrap_or(&peek.load.url);
        let site = Url::parse(shown).ok().map(|u| site_host(&u).map_or_else(|| u.to_string(), str::to_owned)).unwrap_or_default();
        Some((site, peek.title.clone()))
    }

    /// Where Summarise may send the page the peek shows (S39): never in a private space, only where
    /// the space's own chat may start, at the page's own level.
    fn peek_summary_origin(&self) -> Option<(Origin, Url)> {
        let peek = self.shown_peek().filter(|p| !p.profile.0)?;
        let url = Url::parse(peek.page.as_deref()?).ok()?;
        let window = self.assistant_origin().filter(|o| o.profile == peek.profile.1 && browser_core::assistant::allowed(*o))?;
        let level = self.core.level(false, peek.profile.1, Some(&url)).unwrap_or(ShieldLevel::Lockdown);
        let origin = Origin { level, ..window };
        browser_core::ai_features::summary_offered(&self.core.disk, origin, &url).then_some((origin, url))
    }

    pub fn peek_summary_offered(&self) -> bool {
        self.peek_summary_origin().is_some()
    }

    /// Summarise in the peek: the read its view gets; the text arrives in `peek_summary`.
    pub fn summarise_peek(&mut self) -> Option<(&'static str, Value)> {
        self.peek_summary_origin()?;
        let seq = self.next_seq();
        self.peek.as_mut()?.reading = Some(seq);
        Some(("readText", json!({ "seq": seq, "maxChars": store::MAX_HISTORY_TEXT })))
    }

    /// The text Summarise asked for, kept while the same peek still shows that page and still offers Summarise.
    fn peek_text(&mut self, data: &Value) {
        let Some(peek) = self.peek.as_mut().filter(|p| p.reading.is_some() && p.reading == data["seq"].as_u64()) else { return };
        peek.reading = None;
        let title = peek.title.clone();
        let Some((origin, url)) = self.peek_summary_origin() else { return };
        if browser_core::assistant::read_here(data["url"].as_str().unwrap_or_default(), Some(url.as_str())) {
            let text = data["text"].as_str().unwrap_or_default().to_owned();
            self.peek_summary = Some((origin, Pill::Page { url: url.to_string(), title, text }));
        }
    }

    /// The peek page's events; returns the commands its view gets back.
    pub fn peek_event(&mut self, name: &str, data: &Value) -> Vec<(&'static str, Value)> {
        let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        let flag = |k: &str| data[k].as_bool() == Some(true);
        match name {
            // A peek from the peeked page loads in the sheet, judged from that page (S10).
            "popup" if flag("peek") => {
                if let Some(peek) = self.peek.as_mut() {
                    self.seq += 1;
                    peek.load = Load { url: text("url"), seq: self.seq, opener: peek.page.take().or(peek.load.opener.take()), file: false, adopt: false };
                    peek.url = text("url");
                }
            }
            // As on desktop, a window the peeked page opens on its own does not open.
            "popup" if flag("page") => {}
            "popup" => {
                let Some(peek) = self.peek.clone() else { return Vec::new() };
                let Some(from) = peek.page else {
                    self.notice = Some("Tarn did not open a link from a page that is still loading.".into());
                    return Vec::new();
                };
                let before = self.model.active;
                self.open_popup_tab(peek.opener, from, &text("url"), flag("link"), flag("split"), false);
                if self.model.active != before {
                    self.peek = None;
                }
            }
            "blocked" if flag("popup") => {}
            // The sheet shows no warning, certificate or HTTPS page, so a tab that does opens the
            // address as the link it was.
            "blocked" | "certificate_error" | "crashed" if name != "blocked" || self.peek_warns(data) => {
                if let Some(peek) = self.peek.as_mut().filter(|_| !text("url").is_empty()) {
                    peek.url = text("url");
                }
                self.peek_to_tab();
            }
            "blocked" => {
                let reason = text("reason");
                let listed = Category::parse(&text("category")).zip(Url::parse(&text("url")).ok()).filter(|_| reason == "listed");
                self.notice = Some(match listed {
                    Some((category, url)) => engine::nav_policy::blocked_message(category, &url),
                    None => crate::events::blocked_message(&reason).to_owned(),
                });
            }
            "download" => {
                let profile = self.peek.as_ref().map(|p| p.profile);
                self.download(TabKey { private: profile.is_some_and(|p| p.0), id: 0 }, profile, data, browser_core::now());
            }
            "pageText" => self.peek_text(data),
            "pullReload" => return vec![("reload", Value::Null)],
            "prompt" => return data["id"].as_u64().map(|id| ("answer", json!({ "id": id, "accept": false }))).into_iter().collect(),
            "closed" => self.peek = None,
            "committed" | "finished" if !text("url").is_empty() => {
                if let Some(peek) = self.peek.as_mut() {
                    (peek.url, peek.title) = (text("url"), text("title"));
                    if name == "committed" {
                        peek.page = Some(peek.url.clone());
                    }
                }
            }
            "title" => {
                if let Some(peek) = self.peek.as_mut() {
                    peek.title = text("title");
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Open in Tab: the peeked page loads again in a new tab of the opener's space, or in the
    /// burner tab it was peeked from, as a link of the page the peek showed.
    pub fn peek_to_tab(&mut self) {
        let Some(peek) = self.peek.take() else { return };
        let store = self.model.current_space().and_then(|s| s.space.data_store_uuid.as_ref());
        if self.model.profile() != Some(peek.profile) || peek.store.as_ref() != store {
            return;
        }
        if let Some(key) = self.new_tab(None) {
            self.load_in(key, &peek.url, peek.page.or(peek.load.opener));
        }
    }

    /// A block only a tab shows: a listed warning, or HTTPS-only refusing the user's own load.
    fn peek_warns(&self, data: &Value) -> bool {
        match data["reason"].as_str() {
            Some("listed") => data["category"].as_str().and_then(Category::parse).is_some_and(Category::warns),
            Some("https_only") => data["user"].as_bool() == Some(true),
            _ => false,
        }
    }

    pub fn close_link_peek(&mut self) {
        self.peek = None;
    }

    /// Closes a peek of `profile`, whose data or tabs go.
    pub(crate) fn close_link_peek_of(&mut self, profile: impl Fn((bool, Id)) -> bool) {
        if self.peek.as_ref().is_some_and(|p| profile(p.profile)) {
            self.peek = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use browser_core::ai_features::AiFeature;
    use browser_core::assistant::Pill;
    use serde_json::json;

    use crate::data::Memory;
    use crate::shell::Shell;

    #[test]
    fn summarise_in_a_peek_reads_its_page_only_when_asked_and_only_while_it_is_offered() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Shell::<Memory>::open(dir.path());
        let key = s.new_tab(Some("https://a.test/")).unwrap();
        s.event(key, "committed", &json!({ "url": "https://a.test/", "title": "A" }), 0);
        s.open_link_peek(key, "https://b.test/page");
        s.peek_event("committed", &json!({ "url": "https://b.test/page", "title": "B" }));
        let profile = s.profile_id().unwrap();
        s.core.disk.set_profile_ai(profile, true).unwrap();
        assert!(!s.peek_summary_offered() && s.summarise_peek().is_none(), "off until its own switch is on");
        assert!(AiFeature::Summary.set(&s.core.disk, profile, true));
        assert!(s.peek_summary_offered());

        let (name, args) = s.summarise_peek().unwrap();
        let seq = args["seq"].as_u64().unwrap();
        assert_eq!(name, "readText");
        s.peek_event("pageText", &json!({ "seq": seq, "url": "https://b.test/other", "text": "left" }));
        assert!(s.peek_summary.is_none(), "text from a page the peek has left is dropped");
        let seq = s.summarise_peek().unwrap().1["seq"].as_u64().unwrap();
        s.peek_event("pageText", &json!({ "seq": seq + 1, "url": "https://b.test/page", "text": "stray" }));
        assert!(s.peek_summary.is_none(), "only the read Summarise asked for");
        s.peek_event("pageText", &json!({ "seq": seq, "url": "https://b.test/page", "text": "body" }));
        let (origin, pill) = s.peek_summary.take().expect("the page reaches the chat");
        assert_eq!(pill, Pill::Page { url: "https://b.test/page".into(), title: "B".into(), text: "body".into() });
        assert_eq!(origin.profile, profile);

        let seq = s.summarise_peek().unwrap().1["seq"].as_u64().unwrap();
        assert!(AiFeature::Summary.set(&s.core.disk, profile, false));
        s.peek_event("pageText", &json!({ "seq": seq, "url": "https://b.test/page", "text": "body" }));
        assert!(s.peek_summary.is_none() && !s.peek_summary_offered(), "a switch turned off while it read sends nothing");
        assert!(AiFeature::Summary.set(&s.core.disk, profile, true));

        s.peek_event("committed", &json!({ "url": "http://192.168.1.2/", "title": "Router" }));
        assert!(!s.peek_summary_offered(), "never a home-network page");
    }
}
