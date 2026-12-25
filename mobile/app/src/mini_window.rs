// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::site::site_host;
use serde_json::{Value, json};
use store::Id;
use url::Url;

use crate::data::Platform;
use crate::shell::{Load, Shell, ViewProps};

/// The mini window's page element, whose native window shows the page with its site and title.
pub const COMPONENT: &str = "tarn.miniwebview";
/// What the mini window's buttons report: `{"action": "open"}` or `{"action": "close"}`.
pub const EVENT: &str = "mini";

/// The mini window's view, which no tab has.
const MINI_KEY: browser_core::tabs::TabKey = browser_core::tabs::TabKey { private: false, id: 0 };

/// A link from another app shown in a window of its own (`browser_core::incoming::in_mini_window`).
#[derive(Clone, Debug, PartialEq)]
pub struct MiniWindow {
    pub profile: Id,
    /// The space its page moves to with Open in Tarn.
    pub space: Id,
    /// That space's own website data store.
    pub store: Option<String>,
    pub url: String,
    pub title: String,
    pub load: Load,
}

impl<D: Platform> Shell<D> {
    /// Shows `url` in a mini window, in the space a routing rule names for it or the current one;
    /// false, showing nothing, where the device has no such window, while one shows a page, or
    /// for a private space, whose pages stay in its own window.
    pub fn open_mini_window(&mut self, url: &Url, typed: bool) -> bool {
        if !self.mini_windows || self.mini.as_ref().is_some_and(|m| self.mini_space(m).is_some()) {
            return false;
        }
        let ix = self.routed_space(url).unwrap_or(self.model.space_ix);
        let Some(space) = self.model.spaces.get(ix).filter(|s| !s.private) else { return false };
        let (profile, store, space) = (space.space.profile_id, space.space.data_store_uuid.clone(), space.space.id);
        self.core.open_profile(false, profile, crate::shell::downloads_sink);
        let url = self.core.clean_counted_url(Some((false, profile)), url.clone()).to_string();
        self.seq += 1;
        let load = Load { url: url.clone(), seq: self.seq, opener: (!typed).then(|| "about:blank".to_owned()), file: false, adopt: false };
        self.mini = Some(MiniWindow { profile, space, store, url, title: String::new(), load });
        true
    }

    /// The mini window's page, with its profile's Shield; `None` once its space is gone.
    pub fn mini_view(&self) -> Option<ViewProps> {
        let mini = self.mini.as_ref().filter(|m| self.mini_space(m).is_some())?;
        let props = self.profile_props_of(false, mini.profile)?;
        Some(ViewProps {
            key: MINI_KEY,
            born: 0,
            tab: "mini".to_owned(),
            profile: self.store_id_of(false, mini.profile, mini.store.as_deref())?,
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
            load: (!self.filters_held).then(|| mini.load.clone()),
            assistant: None,
            extension_menu: Value::Null,
        })
    }

    /// The title and site the mini window shows above its page.
    pub fn mini_heading(&self) -> Option<(String, String)> {
        let mini = self.mini.as_ref()?;
        let site = Url::parse(&mini.url).ok().and_then(|u| site_host(&u).map(str::to_owned)).unwrap_or_default();
        Some((if mini.title.is_empty() { mini.url.clone() } else { mini.title.clone() }, site))
    }

    /// The mini window's load of a plain-HTTP address failed after the upgrade to HTTPS: its tab
    /// shows the HTTPS page.
    fn mini_https_failed(&self, data: &Value) -> bool {
        use browser_core::https_page::{Failure, Upgrade};
        let text = |k: &str| data[k].as_str().unwrap_or_default();
        let (Some(mini), Ok(failed)) = (self.mini.as_ref(), Url::parse(text("url"))) else { return false };
        let Ok(asked) = Url::parse(&mini.url) else { return false };
        let level = self.core.level(false, mini.profile, Some(&failed)).unwrap_or(shield::ShieldLevel::Lockdown);
        let failure = Failure::from_event(data["domain"].as_str(), data["code"].as_i64(), text("message"));
        Upgrade::asked(&asked).failed(&failed, level, failure, "").is_some()
    }

    /// The mini window page's events; returns the commands its view gets back.
    pub fn mini_event(&mut self, name: &str, data: &Value) -> Vec<(&'static str, Value)> {
        let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        match name {
            EVENT if text("action") == "open" => self.mini_to_tab(true),
            EVENT => self.mini = None,
            // The mini window shows no warning, error or certificate page, notice or new view, so a tab
            // that does opens the address as a link.
            "failed" if self.mini_https_failed(data) => self.mini_to_tab(false),
            "blocked" | "popup" | "certificate_error" | "crashed" if data["popup"] != Value::Bool(true) => {
                if let Some(mini) = self.mini.as_mut().filter(|_| !text("url").is_empty()) {
                    mini.url = text("url");
                    mini.load.opener = Some("about:blank".to_owned());
                }
                self.mini_to_tab(false);
            }
            "download" => {
                let profile = self.mini.as_ref().map(|m| (false, m.profile));
                self.download(MINI_KEY, profile, data, browser_core::now());
            }
            "pullReload" => return vec![("reload", Value::Null)],
            "prompt" => return data["id"].as_u64().map(|id| ("answer", json!({ "id": id, "accept": false }))).into_iter().collect(),
            "committed" | "finished" if !text("url").is_empty() => {
                if let Some(mini) = self.mini.as_mut() {
                    (mini.url, mini.title) = (text("url"), text("title"));
                }
            }
            "title" => {
                if let Some(mini) = self.mini.as_mut() {
                    mini.title = text("title");
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Open in Tarn: the mini window's page moves into a new tab of its space; `live` lets the
    /// engine take over the page with its history instead of loading it again.
    pub fn mini_to_tab(&mut self, live: bool) {
        let Some(mini) = self.mini.take() else { return };
        let Some(ix) = self.mini_space(&mini) else { return };
        if ix != self.model.space_ix {
            self.switch_space(ix);
        }
        if self.model.profile() != Some((false, mini.profile)) {
            return;
        }
        if let Some(key) = self.new_tab(None) {
            self.load_in(key, &mini.url, mini.load.opener);
            if let Some(load) = self.loads.get_mut(&key) {
                load.adopt = live;
            }
        }
    }

    fn mini_space(&self, mini: &MiniWindow) -> Option<usize> {
        let home = |s: &browser_core::tabs::SpaceRef| s.space.profile_id == mini.profile && s.space.data_store_uuid == mini.store;
        self.model.spaces.iter().position(|s| !s.private && s.space.id == mini.space && home(s))
    }
}
