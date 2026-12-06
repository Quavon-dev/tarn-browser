// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::prompts::Prompt;
use browser_core::tabs::TabKey;
use serde_json::{Value, json};
use store::Id;

use super::{Browser, ToastAction};
use tarn_nsh_shared::extensions::CommandRow;

use crate::extensions::{self, Button, Note};

pub const PROMPT_KIND: &str = "extension";
const FIRST_PROMPT: u64 = 1 << 50;

#[derive(Clone, Debug, PartialEq)]
pub struct ExtPrompt {
    pub profile: Id,
    pub install: String,
    pub host: String,
}

impl Browser {
    fn ext_profile(&self, key: TabKey) -> Option<Id> {
        (!key.private && self.model.agent_profile.is_none()).then(|| self.model.profile_of(&self.core, key)).flatten()
    }

    /// The persistent tab `tab` of `profile` if this window's space shows it.
    fn own_tab(&self, profile: Id, tab: u64) -> Option<TabKey> {
        let key = TabKey { private: false, id: tab as Id };
        (self.model.tab(key).is_some() && self.ext_profile(key) == Some(profile)).then_some(key)
    }

    pub(super) fn on_extension_message(&mut self, key: TabKey, data: &Value) {
        let (Some(profile), Some(world), Some(json)) = (self.ext_profile(key), data["world"].as_str(), data["json"].as_str()) else { return };
        extensions::message(profile, key.id as u64, world, json);
    }

    /// The tab's `extensionMenu` prop: what its persistent profile's extensions add to its page's menu.
    pub fn extension_menu(&self, key: TabKey) -> Value {
        let page = self.pages.get(&key).and_then(|p| url::Url::parse(&p.url).ok());
        self.ext_profile(key).zip(page).map_or(Value::Null, |(profile, page)| extensions::page_menu(profile, &page))
    }

    pub(super) fn on_extension_menu(&mut self, key: TabKey, data: &Value) {
        let (Some(profile), Some(install), Some(id)) = (self.ext_profile(key), data["install"].as_str(), data["id"].as_str()) else { return };
        extensions::menu_clicked(profile, install, id, &engine::tarn_ext::MenuContext::from_json(&data["ctx"]), key.id as u64);
    }

    pub(super) fn ext_navigated(&self, key: TabKey) {
        if let Some(profile) = self.ext_profile(key) {
            let held = self.core.store(false).tab(key.id).ok();
            extensions::navigated(profile, key.id as u64, held.as_ref().map_or("", |t| &t.title), held.as_ref().map(|t| t.url.as_str()));
        }
    }

    pub(super) fn ext_loading(&self, key: TabKey, on: bool) {
        if self.ext_profile(key).is_some() {
            extensions::loading(key.id as u64, on);
        }
    }

    pub(super) fn ext_tab_closed(&mut self, key: TabKey) {
        if !key.private {
            let ids: Vec<u64> = self.pages.get(&key).map(|p| p.prompts.iter().map(|p| p.id).collect()).unwrap_or_default();
            self.ext_prompts_dropped(ids);
            extensions::tab_closed(key.id as u64);
        }
    }

    pub(super) fn ext_prompts_dropped(&mut self, ids: Vec<u64>) {
        for id in ids {
            if let Some(asked) = self.ext_prompts.remove(&id) {
                extensions::prompt_dropped(asked.profile, &asked.install, &asked.host);
            }
        }
    }

    pub(super) fn ext_activated(&self, key: TabKey) {
        let space = self.model.current_space().filter(|s| !s.private && self.model.agent_profile.is_none()).map(|s| s.space.id);
        extensions::activated(self.window.id, space.and((!key.private).then_some(key.id as u64)), space);
    }

    /// Whether this window shows a persistent space of `profile`.
    pub fn shows_profile(&self, profile: Id) -> bool {
        self.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile)
    }

    pub fn extension_buttons(&self) -> Vec<(Id, Button)> {
        let Some(key) = self.model.active.filter(|k| !k.private) else { return Vec::new() };
        let Some(profile) = self.ext_profile(key) else { return Vec::new() };
        extensions::buttons(profile, Some(key.id as u64)).into_iter().map(|b| (profile, b)).collect()
    }

    /// The keys of the extension commands of this window's profile, each with its command; a key
    /// Tarn binds itself stays Tarn's.
    pub fn extension_keys(&self) -> Vec<(String, CommandRow)> {
        let Some(profile) = self.model.current_space().filter(|s| !s.private && self.model.agent_profile.is_none()).map(|s| s.space.profile_id) else {
            return Vec::new();
        };
        let stored = crate::shortcuts::stored(&self.core.disk);
        let mut keys: Vec<(String, CommandRow)> = Vec::new();
        for (install, _, command) in extensions::commands(profile) {
            let Some(shortcut) = command.shortcut(browser_core::tarn_ext::manifest::Platform::Linux) else { continue };
            if let Some(key) = crate::shortcuts::extension_key(shortcut, &stored).filter(|k| !keys.iter().any(|(bound, _)| bound == k)) {
                keys.push((key, CommandRow::Command(profile, install, command.name)));
            }
        }
        keys
    }

    pub fn extension_command(&mut self, profile: Id, install: &str, name: &str) {
        let tab = self.model.active.filter(|k| !k.private && self.ext_profile(*k) == Some(profile)).map(|k| k.id as u64);
        extensions::command(profile, install, name, tab);
    }

    pub fn click_extension(&mut self, profile: Id, install: &str) -> bool {
        let Some(key) = self.model.active.filter(|k| !k.private && self.ext_profile(*k) == Some(profile)) else { return false };
        extensions::clicked(profile, install, key.id as u64)
    }

    pub fn on_extension_note(&mut self, note: &Note) -> bool {
        match note {
            Note::Ask { profile, tab, install, host } => {
                let key = TabKey { private: false, id: *tab as Id };
                if !self.pages.contains_key(&key) {
                    return false;
                }
                let Some(asking) = extensions::asking(*profile, install) else { return true };
                self.ext_prompt_serial += 1;
                let id = FIRST_PROMPT + self.ext_prompt_serial;
                let prompt = Prompt {
                    id,
                    kind: PROMPT_KIND.to_owned(),
                    origin: host.clone(),
                    message: Some(asking.name),
                    default: None,
                    realm: Some(asking.badge),
                    insecure: false,
                    top_origin: None,
                };
                self.ext_prompts.insert(id, ExtPrompt { profile: *profile, install: install.clone(), host: host.clone() });
                self.pages.entry(key).or_default().prompts.push_back(prompt);
                true
            }
            Note::OpenTab { profile, url, active } => {
                if !self.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == *profile) {
                    return false;
                }
                if *active {
                    self.new_tab(url.as_str());
                } else if self.model.new_tab(&self.core, url.as_str(), None, self.tab_placement).is_some() {
                    self.model.reload_space(&self.core);
                }
                true
            }
            Note::UpdateTab { profile, tab, url, active } => self.own_tab(*profile, *tab).is_some_and(|key| {
                if let Some(url) = url {
                    self.load(key, url.as_str());
                    self.pages.entry(key).or_default().link = true;
                }
                if *active {
                    self.activate(key);
                }
                true
            }),
            Note::CloseTab { profile, tab } => self.own_tab(*profile, *tab).is_some_and(|key| {
                self.close_tab(key);
                true
            }),
            Note::ReloadTab { profile, tab } => self.own_tab(*profile, *tab).is_some_and(|key| {
                let page = self.pages.get(&key).map(|p| p.url.clone()).filter(|u| !u.is_empty());
                if let Some(url) = page.or_else(|| self.model.tab(key).map(|t| t.url.clone()).filter(|u| !u.is_empty())) {
                    self.load(key, &url);
                    self.pages.entry(key).or_default().link = true;
                }
                true
            }),
            Note::Notify { profile, install, id, text } => {
                if !self.shows_profile(*profile) {
                    return false;
                }
                self.show_toast(text.clone(), Some(ToastAction::Notification(Box::new((*profile, install.clone(), id.clone())))));
                true
            }
            Note::AuthFlow { profile, request, url, redirect } => self.shows_profile(*profile) && self.open_auth_window(*profile, *request, url, redirect),
            Note::Unnotify { profile, install, id } => self.withdraw_toast(&ToastAction::Notification(Box::new((*profile, install.clone(), id.clone())))),
            Note::Lockdown(profile) => {
                self.close_auth_of(*profile);
                false
            }
            Note::Download { profile, asked, url, name } => {
                let key = self.model.active.filter(|k| !k.private && self.shows_profile(*profile) && self.model.lifecycle.live().any(|l| l == *k));
                key.inspect(|key| self.outbox.push((*key, "download", json!({ "request": asked, "url": url.as_str(), "name": name })))).is_some()
            }
            Note::EndAuthFlow { profile, request } => {
                self.end_auth(*profile, *request);
                false
            }
            Note::Changed | Note::PageClosed(_) | Note::OpenOptions { .. } | Note::OpenSidePanel { .. } | Note::AskServers { .. } => false,
        }
    }

    pub fn answer_site_prompt(&mut self, id: u64, accept: bool, remember: bool) {
        let asked = self.model.active.and_then(|k| self.pages.get(&k)).is_some_and(|p| p.prompts.iter().any(|p| p.id == id && p.kind == PROMPT_KIND));
        if let Some((key, prompt)) = asked.then(|| self.take_prompt(id)).flatten() {
            self.answer_extension(key, &prompt, accept, remember);
        }
    }

    pub(super) fn answer_extension(&mut self, key: TabKey, prompt: &Prompt, accept: bool, remember: bool) {
        let Some(asked) = self.ext_prompts.remove(&prompt.id) else { return };
        if extensions::answer(asked.profile, &asked.install, &asked.host, accept, remember, key.id as u64) {
            let url = self.pages.get(&key).map(|p| p.url.clone()).unwrap_or_default();
            self.load(key, &url);
        }
    }
}
