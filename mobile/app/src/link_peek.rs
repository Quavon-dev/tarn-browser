// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::site::site_host;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};
use shield::Category;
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
    pub url: String,
    pub title: String,
    pub load: Load,
    /// The page the peek last committed, which judges what it opens next (S10).
    pub page: Option<String>,
}

impl<D: Platform> Shell<D> {
    /// Peeks `url`, which the native view let through the pop-up checks (S10), judged from the
    /// opener's committed page as its pop-up tab would be.
    pub(crate) fn open_link_peek(&mut self, opener: TabKey, url: &str) {
        let Some(from) = self.pages.get(&opener).and_then(|p| p.committed.clone()) else {
            self.notice = Some("Tarn did not peek a link from a page that is still loading.".into());
            return;
        };
        let Some(profile) = self.model.profile_of(&self.core, opener) else { return };
        self.seq += 1;
        let load = Load { url: url.to_owned(), seq: self.seq, opener: Some(from), file: false, adopt: false };
        self.peek = Some(LinkPeek { opener, profile: (opener.private, profile), url: url.to_owned(), title: String::new(), load, page: None });
    }

    fn shown_peek(&self) -> Option<&LinkPeek> {
        self.peek.as_ref().filter(|p| self.model.tab(p.opener).is_some() && self.model.profile_of(&self.core, p.opener) == Some(p.profile.1))
    }

    /// The peek's page; `None` once its opener's tab is gone.
    pub fn peek_view(&self) -> Option<ViewProps> {
        let peek = self.shown_peek()?;
        let props = self.profile_props_of(peek.profile.0, peek.profile.1)?;
        Some(ViewProps {
            key: TabKey { private: peek.profile.0, id: 0 },
            born: 0,
            tab: "peek".to_owned(),
            profile: props.profile,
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
        if self.model.profile() != Some(peek.profile) {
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
